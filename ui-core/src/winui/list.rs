//! `List` on WinUI 3: a `ScrollViewer` hosting a custom `Panel` whose rows are
//! managed by [`ListRow`] and updated in-place through [`diff`], with full
//! [`ListState`] scroll reporting and programmatic scrolling.

use super::flex::Flex;
use super::panel::{PanelLayout, create_panel};
use crate::widgets::list_state::{ListScroll, VisibleRows};
use crate::widgets::{
    self, ListComparator, ListData, ListItems, ListOrientation, ListRow, ListState, Modifier,
    NativeView, RowFactory, WithModifier, diff, row_content, row_factory,
};
use naui_winui3::Microsoft::UI::Xaml::Controls::{
    Panel, ScrollBarVisibility, ScrollMode, ScrollViewer, ScrollViewerViewChangedEventArgs,
};
use naui_winui3::Microsoft::UI::Xaml::FrameworkElement;
use reactive_core::{
    Component, ComponentId, ReactiveScope, ReadStoredSignal, SetupContext, Signal,
};
use std::cell::RefCell;
use std::rc::Rc;
use windows::Foundation::{EventHandler, IReference, PropertyValue, Rect, Size as WinSize};
use windows_core::{IInspectable, Interface, Ref};

type SetupFn = Box<dyn FnOnce(&mut SetupContext, Modifier, ListOrientation, Option<ListState>)>;

pub struct List {
    setup: SetupFn,
    modifier: Modifier,
    orientation: ListOrientation,
    state: Option<ListState>,
}

impl WithModifier for List {
    fn modifier(mut self, modifier: Modifier) -> Self {
        self.modifier = modifier;
        self
    }
}

impl widgets::List for List {
    fn new_with_comparator<L, I, C, Comp>(
        list_data: impl Signal<Value = L> + 'static,
        component_factory: impl FnMut(ReadStoredSignal<I>) -> C + 'static,
        list_comparator: Comp,
    ) -> Self
    where
        L: ListData<I> + 'static,
        C: Component + 'static,
        I: Clone + 'static,
        Comp: ListComparator<I> + 'static,
    {
        let factory = row_factory(component_factory);
        Self {
            setup: Box::new(move |ctx, modifier, orientation, state| {
                setup_list(
                    ctx,
                    list_data,
                    factory,
                    list_comparator,
                    modifier,
                    orientation,
                    state,
                );
            }),
            modifier: Modifier::default(),
            orientation: ListOrientation::default(),
            state: None,
        }
    }

    fn orientation(mut self, orientation: ListOrientation) -> Self {
        self.orientation = orientation;
        self
    }

    fn state(mut self, state: ListState) -> Self {
        self.state = Some(state);
        self
    }
}

impl Component for List {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        (self.setup)(ctx, self.modifier, self.orientation, self.state);
    }
}

struct RowSlot<I: 'static> {
    row: ListRow<super::NativeViewHandle, I>,
    view: Option<super::NativeViewHandle>,
}

struct ListPanelState<I: 'static> {
    orientation: ListOrientation,
    scroll_viewer: ScrollViewer,
    panel: RefCell<Option<Panel>>,
    rows: RefCell<Vec<RowSlot<I>>>,
    /// Per-row `(start, end)` extents along the scroll axis, updated during
    /// `MeasureOverride` and reused during `ArrangeOverride` and scroll
    /// reporting.
    extents: RefCell<Vec<(f32, f32)>>,
    scroll: Option<Rc<ListScroll>>,
}

impl<I: 'static> ListPanelState<I> {
    fn apply_scroll_request(&self) {
        let Some(scroll) = &self.scroll else {
            return;
        };
        let extents = self.extents.borrow();
        let count = extents.len();
        if count == 0 {
            return;
        }
        let viewport = match self.orientation {
            ListOrientation::Vertical => self.scroll_viewer.ViewportHeight().unwrap_or(0.0),
            ListOrientation::Horizontal => self.scroll_viewer.ViewportWidth().unwrap_or(0.0),
        };
        if viewport <= 0.0 {
            return;
        }
        let Some(req) = scroll.take_request(count) else {
            return;
        };
        let (start, end) = extents[req.index];
        let item_size = (end - start).max(0.0) as f64;
        let leading = req.align.leading_space(viewport, item_size);
        let max_offset = match self.orientation {
            ListOrientation::Vertical => self.scroll_viewer.ScrollableHeight().unwrap_or(0.0),
            ListOrientation::Horizontal => self.scroll_viewer.ScrollableWidth().unwrap_or(0.0),
        };
        let target = ((start as f64 + req.offset as f64) - leading).clamp(0.0, max_offset.max(0.0));
        drop(extents);

        let Ok(boxed) =
            PropertyValue::CreateDouble(target).and_then(|v| v.cast::<IReference<f64>>())
        else {
            return;
        };
        let disable_animation = !req.animated;
        match self.orientation {
            ListOrientation::Vertical => {
                let _ = self.scroll_viewer.ChangeViewWithOptionalAnimation(
                    None,
                    &boxed,
                    None,
                    disable_animation,
                );
            }
            ListOrientation::Horizontal => {
                let _ = self.scroll_viewer.ChangeViewWithOptionalAnimation(
                    &boxed,
                    None,
                    None,
                    disable_animation,
                );
            }
        }
    }

    fn report_scroll(&self, is_scrolling: bool) {
        let Some(scroll) = &self.scroll else {
            return;
        };
        if !scroll.active() {
            return;
        }
        let (offset, viewport, scrollable) = match self.orientation {
            ListOrientation::Vertical => (
                self.scroll_viewer.VerticalOffset().unwrap_or(0.0),
                self.scroll_viewer.ViewportHeight().unwrap_or(0.0),
                self.scroll_viewer.ScrollableHeight().unwrap_or(0.0),
            ),
            ListOrientation::Horizontal => (
                self.scroll_viewer.HorizontalOffset().unwrap_or(0.0),
                self.scroll_viewer.ViewportWidth().unwrap_or(0.0),
                self.scroll_viewer.ScrollableWidth().unwrap_or(0.0),
            ),
        };
        let mut visible = VisibleRows::default();
        if viewport > 0.0 {
            let leading = offset;
            let trailing = offset + viewport;
            for (index, &(start, end)) in self.extents.borrow().iter().enumerate() {
                visible.add(index, start as f64, end as f64, leading, trailing);
            }
        }
        let (range, item_offset) = visible.finish();
        let back = offset > 0.5;
        let forward = scrollable > 0.5 && offset < scrollable - 0.5;
        scroll.report(range, item_offset, is_scrolling, back, forward);
    }
}

impl<I: 'static> PanelLayout for ListPanelState<I> {
    fn measure(&self, available: WinSize) -> WinSize {
        let rows = self.rows.borrow();
        let mut extents = Vec::with_capacity(rows.len());
        let mut cursor = 0.0f32;
        let mut max_cross = 0.0f32;

        match self.orientation {
            ListOrientation::Vertical => {
                let cross = if available.Width.is_finite() {
                    available.Width.max(0.0)
                } else {
                    self.scroll_viewer.ViewportWidth().unwrap_or(0.0) as f32
                };
                let constraint_w = if cross > 0.0 { cross } else { f32::INFINITY };
                for slot in rows.iter() {
                    let h = if let Some(view) = &slot.view {
                        if constraint_w.is_finite()
                            && let Ok(fe) = view.cast::<FrameworkElement>()
                        {
                            let _ = fe.SetWidth(constraint_w as f64);
                        }
                        super::ignore_error(view.Measure(WinSize {
                            Width: constraint_w,
                            Height: f32::INFINITY,
                        }));
                        let d = view.DesiredSize().unwrap_or_default();
                        max_cross = max_cross.max(d.Width);
                        d.Height.max(0.0)
                    } else {
                        0.0
                    };
                    extents.push((cursor, cursor + h));
                    cursor += h;
                }
                *self.extents.borrow_mut() = extents;
                let width = if available.Width.is_finite() {
                    available.Width.max(0.0)
                } else {
                    max_cross
                };
                WinSize {
                    Width: width.ceil(),
                    Height: cursor.ceil(),
                }
            }
            ListOrientation::Horizontal => {
                let cross = if available.Height.is_finite() {
                    available.Height.max(0.0)
                } else {
                    self.scroll_viewer.ViewportHeight().unwrap_or(0.0) as f32
                };
                let constraint_h = if cross > 0.0 { cross } else { f32::INFINITY };
                for slot in rows.iter() {
                    let w = if let Some(view) = &slot.view {
                        if constraint_h.is_finite()
                            && let Ok(fe) = view.cast::<FrameworkElement>()
                        {
                            let _ = fe.SetHeight(constraint_h as f64);
                        }
                        super::ignore_error(view.Measure(WinSize {
                            Width: f32::INFINITY,
                            Height: constraint_h,
                        }));
                        let d = view.DesiredSize().unwrap_or_default();
                        max_cross = max_cross.max(d.Height);
                        d.Width.max(0.0)
                    } else {
                        0.0
                    };
                    extents.push((cursor, cursor + w));
                    cursor += w;
                }
                *self.extents.borrow_mut() = extents;
                let height = if available.Height.is_finite() {
                    available.Height.max(0.0)
                } else {
                    max_cross
                };
                WinSize {
                    Width: cursor.ceil(),
                    Height: height.ceil(),
                }
            }
        }
    }

    fn arrange(&self, final_size: WinSize) -> WinSize {
        let placements: Vec<_> = {
            let rows = self.rows.borrow();
            let extents = self.extents.borrow();
            rows.iter()
                .zip(extents.iter())
                .filter_map(|(slot, &(start, end))| {
                    let view = slot.view.as_ref()?.clone();
                    let extent = (end - start).max(0.0);
                    let rect = match self.orientation {
                        ListOrientation::Vertical => Rect {
                            X: 0.0,
                            Y: start,
                            Width: final_size.Width.max(0.0),
                            Height: extent,
                        },
                        ListOrientation::Horizontal => Rect {
                            X: start,
                            Y: 0.0,
                            Width: extent,
                            Height: final_size.Height.max(0.0),
                        },
                    };
                    Some((view, rect))
                })
                .collect()
        };

        for (view, rect) in placements {
            super::ignore_error(view.Arrange(rect));
        }

        self.apply_scroll_request();
        self.report_scroll(false);
        final_size
    }
}

thread_local! {
    static SCROLL_CALLBACKS: RefCell<Vec<Option<Box<dyn Fn(bool)>>>> =
        const { RefCell::new(Vec::new()) };
}

fn insert_scroll_callback(cb: impl Fn(bool) + 'static) -> usize {
    SCROLL_CALLBACKS.with(|slots| {
        let mut slots = slots.borrow_mut();
        if let Some((idx, slot)) = slots.iter_mut().enumerate().find(|(_, s)| s.is_none()) {
            *slot = Some(Box::new(cb));
            idx
        } else {
            slots.push(Some(Box::new(cb)));
            slots.len() - 1
        }
    })
}

fn call_scroll_callback(id: usize, is_intermediate: bool) {
    SCROLL_CALLBACKS.with(|slots| {
        if let Some(Some(cb)) = slots.borrow().get(id) {
            cb(is_intermediate);
        }
    });
}

fn remove_scroll_callback(id: usize) {
    SCROLL_CALLBACKS.with(|slots| {
        if let Some(slot) = slots.borrow_mut().get_mut(id) {
            slot.take();
        }
    });
}

fn make_row<I: Clone + 'static>(
    scope: &ReactiveScope,
    list_id: ComponentId,
    item: I,
    factory: &RowFactory<I>,
) -> RowSlot<I> {
    let row = ListRow::new(scope, list_id, &super::VIEW_REGISTRY_KEY, item, |item| {
        let content = (factory.borrow_mut())(item);
        row_content::<Flex>(content)
    });
    let view = row.view();
    RowSlot { row, view }
}

fn sync_panel_children<I: 'static>(panel: &Panel, rows: &[RowSlot<I>]) {
    let Ok(children) = panel.Children() else {
        return;
    };
    super::ignore_error(children.Clear());
    for slot in rows {
        if let Some(view) = &slot.view {
            super::ignore_error(children.Append(view));
        }
    }
    super::ignore_error(panel.InvalidateMeasure());
}

fn setup_list<L, I, Comp>(
    ctx: &mut SetupContext,
    list_data: impl Signal<Value = L> + 'static,
    factory: RowFactory<I>,
    comparator: Comp,
    modifier: Modifier,
    orientation: ListOrientation,
    state: Option<ListState>,
) where
    L: ListData<I> + 'static,
    I: Clone + 'static,
    Comp: ListComparator<I> + 'static,
{
    let scroll = state.and_then(|s| s.bind(ctx));

    let scroll_viewer = ScrollViewer::new().expect("failed to create WinUI ScrollViewer");
    match orientation {
        ListOrientation::Vertical => {
            super::ignore_error(scroll_viewer.SetVerticalScrollMode(ScrollMode::Auto));
            super::ignore_error(
                scroll_viewer.SetVerticalScrollBarVisibility(ScrollBarVisibility::Auto),
            );
            super::ignore_error(scroll_viewer.SetHorizontalScrollMode(ScrollMode::Disabled));
            super::ignore_error(
                scroll_viewer.SetHorizontalScrollBarVisibility(ScrollBarVisibility::Disabled),
            );
        }
        ListOrientation::Horizontal => {
            super::ignore_error(scroll_viewer.SetHorizontalScrollMode(ScrollMode::Auto));
            super::ignore_error(
                scroll_viewer.SetHorizontalScrollBarVisibility(ScrollBarVisibility::Auto),
            );
            super::ignore_error(scroll_viewer.SetVerticalScrollMode(ScrollMode::Disabled));
            super::ignore_error(
                scroll_viewer.SetVerticalScrollBarVisibility(ScrollBarVisibility::Disabled),
            );
        }
    }

    let panel_state = Rc::new(ListPanelState::<I> {
        orientation,
        scroll_viewer: scroll_viewer.clone(),
        panel: RefCell::new(None),
        rows: RefCell::new(Vec::new()),
        extents: RefCell::new(Vec::new()),
        scroll: scroll.clone(),
    });

    let panel = create_panel(ctx, panel_state.clone());
    *panel_state.panel.borrow_mut() = Some(panel.clone());
    super::ignore_error(scroll_viewer.SetContent(&panel));

    let cb_id = insert_scroll_callback({
        let panel_state = Rc::clone(&panel_state);
        move |is_intermediate| panel_state.report_scroll(is_intermediate)
    });
    let view_changed_token = scroll_viewer
        .ViewChanged(&EventHandler::new(
            move |_: Ref<IInspectable>, args: Ref<ScrollViewerViewChangedEventArgs>| {
                let is_intermediate = args
                    .as_ref()
                    .and_then(|a| a.IsIntermediate().ok())
                    .unwrap_or(false);
                call_scroll_callback(cb_id, is_intermediate);
                Ok(())
            },
        ))
        .ok();

    let sv_cleanup = scroll_viewer.clone();
    ctx.on_cleanup(move || {
        if let Some(token) = view_changed_token {
            super::ignore_error(sv_cleanup.RemoveViewChanged(token));
        }
        remove_scroll_callback(cb_id);
    });

    NativeView::from_parts(
        {
            let scroll_viewer = scroll_viewer.clone();
            move |_| scroll_viewer
        },
        |sv| super::to_element(&sv),
        |_, _| {},
        modifier,
        &super::VIEW_REGISTRY_KEY,
    )
    .setup_in_component(ctx);

    if let Some(scroll) = &scroll {
        let scroll = Rc::clone(scroll);
        let panel_state = Rc::clone(&panel_state);
        ctx.create_effect(move |_, _| {
            scroll.watch();
            panel_state.apply_scroll_request();
        });
    }

    let scope = ctx.scope();
    let list_id = ctx.component_id();
    let previous_items: RefCell<ListItems<I>> = RefCell::new(ListItems::default());

    ctx.create_effect({
        let panel_state = Rc::clone(&panel_state);
        let panel = panel.clone();
        move |_, _| {
            let new_items = ListItems::new(list_data.read());
            let old_items = previous_items.replace(new_items);
            let new_items = previous_items.borrow();

            let result = diff(&old_items, &*new_items, &comparator);
            let old_indices = result.old_index_for_new(old_items.len(), new_items.len());
            let mut old_rows: Vec<Option<RowSlot<I>>> =
                panel_state.rows.borrow_mut().drain(..).map(Some).collect();

            let mut next_rows = Vec::with_capacity(new_items.len());
            let mut any_reused_changed = false;

            for new_idx in 0..new_items.len() {
                let item = &new_items[new_idx];
                if let Some(old_idx) = old_indices[new_idx]
                    && let Some(slot) = old_rows.get_mut(old_idx).and_then(Option::take)
                {
                    if slot.row.set_item(item, &comparator) {
                        any_reused_changed = true;
                    }
                    next_rows.push(slot);
                } else {
                    next_rows.push(make_row(&scope, list_id, item.clone(), &factory));
                }
            }

            // Dropping remaining `old_rows` disposes removed row components.
            drop(old_rows);

            sync_panel_children(&panel, &next_rows);
            *panel_state.rows.borrow_mut() = next_rows;

            if any_reused_changed {
                super::tick_now();
            }
        }
    });
}
