//! `List` on WinUI 3: a `ScrollViewer` hosting a custom virtualized `Panel`
//! that realizes only rows within the visible viewport plus a small overscan
//! buffer, recycles off-screen [`ListRow`]s through a bounded pool, diffs
//! updates via [`diff`], and integrates [`ListState`].

use super::flex::Flex;
use super::panel::{PanelLayout, create_panel};
use crate::widgets::list_state::{ListScroll, VisibleRows};
use crate::widgets::{
    self, ListComparator, ListData, ListItems, ListOrientation, ListRow, ListState, Modifier,
    NativeView, RowFactory, WithModifier, diff, row_content, row_factory,
};
use naui_winui3::Microsoft::UI::Dispatching::{DispatcherQueue, DispatcherQueueHandler};
use naui_winui3::Microsoft::UI::Xaml::Controls::{
    Panel, ScrollBarVisibility, ScrollMode, ScrollViewer, ScrollViewerViewChangedEventArgs,
};
use naui_winui3::Microsoft::UI::Xaml::FrameworkElement;
use reactive_core::{
    Component, ComponentId, ReactiveScope, ReadStoredSignal, SetupContext, Signal,
};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::ops::Range;
use std::rc::Rc;
use windows::Foundation::{EventHandler, IReference, PropertyValue, Rect, Size as WinSize};
use windows_core::{IInspectable, Interface, Ref};

/// Extra rows kept realized above and below the viewport so scrolling is smooth
/// without realizing the whole list.
const OVERSCAN_ITEMS: usize = 4;

/// Maximum number of detached `ListRow`s kept for reuse when scrolling.
const MAX_RECYCLE_POOL: usize = 16;

/// Initial height/width estimate (in DIPs) for items that have not been
/// measured yet.
const DEFAULT_ITEM_EXTENT: f32 = 48.0;

/// Fallback viewport extent used on the very first measure pass before
/// `ScrollViewer` has reported a non-zero viewport.
const FALLBACK_VIEWPORT: f32 = 600.0;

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

/// Computes the index range of rows to realize for a viewport spanning
/// `[viewport_start, viewport_start + viewport_size)`, expanded by
/// [`OVERSCAN_ITEMS`] on both sides.
fn visible_window(
    extents: &[Option<f32>],
    estimated: f32,
    viewport_start: f32,
    viewport_size: f32,
) -> Range<usize> {
    let count = extents.len();
    if count == 0 {
        return 0..0;
    }
    let est = estimated.max(1.0);
    let leading = viewport_start.max(0.0);
    let trailing = leading
        + if viewport_size > 0.0 {
            viewport_size
        } else {
            FALLBACK_VIEWPORT
        };

    let mut cursor = 0.0f32;
    let mut first = None;
    let mut last = 0usize;
    for (idx, ext) in extents.iter().enumerate() {
        let size = ext.unwrap_or(est).max(1.0);
        let end = cursor + size;
        if end > leading && cursor < trailing {
            if first.is_none() {
                first = Some(idx);
            }
            last = idx;
        } else if cursor >= trailing && first.is_some() {
            break;
        }
        cursor = end;
    }

    let Some(first) = first else {
        // Scrolled past the end (e.g. after shrinking the list): realize the tail.
        let tail_start = count.saturating_sub(OVERSCAN_ITEMS + 1);
        return tail_start..count;
    };

    let start = first.saturating_sub(OVERSCAN_ITEMS);
    let end = (last + 1 + OVERSCAN_ITEMS).min(count);
    start..end
}

/// Returns `(start, end)` along the scroll axis for `index` using measured
/// extents where available and `estimated` elsewhere.
fn item_span(extents: &[Option<f32>], estimated: f32, index: usize) -> (f32, f32) {
    let est = estimated.max(1.0);
    let mut cursor = 0.0f32;
    for ext in extents.iter().take(index) {
        cursor += ext.unwrap_or(est).max(0.0);
    }
    let size = extents
        .get(index)
        .copied()
        .flatten()
        .unwrap_or(est)
        .max(0.0);
    (cursor, cursor + size)
}

struct RowSlot<I: 'static> {
    row: ListRow<super::NativeViewHandle, I>,
    view: Option<super::NativeViewHandle>,
}

struct ListPanelState<I: 'static, Comp: ListComparator<I> + 'static> {
    scope: ReactiveScope,
    list_id: ComponentId,
    orientation: ListOrientation,
    factory: RowFactory<I>,
    comparator: Comp,
    scroll_viewer: RefCell<Option<ScrollViewer>>,
    panel: RefCell<Option<Panel>>,
    items: RefCell<ListItems<I>>,
    /// Measured extent along the scroll axis per item (`None` = unmeasured).
    measured_extents: RefCell<Vec<Option<f32>>>,
    /// Running average extent used for unmeasured items.
    estimated_extent: Cell<f32>,
    /// Currently realized rows, keyed by item index.
    active_rows: RefCell<BTreeMap<usize, RowSlot<I>>>,
    /// Detached rows available for reuse when scrolling.
    recycle_pool: RefCell<Vec<RowSlot<I>>>,
    scroll: Option<Rc<ListScroll>>,
    /// `true` after a data change until `ArrangeOverride` lays out the updated
    /// items, so scroll requests are not consumed against stale extents.
    layout_dirty: Cell<bool>,
    /// `true` while a scroll/restore request is waiting to be applied after
    /// `ScrollViewer` publishes its updated scrollable extent.
    pending_scroll_flush: Cell<bool>,
    scroll_flush_scheduled: Cell<bool>,
    flush_cb_id: Cell<Option<usize>>,
}

impl<I: Clone + 'static, Comp: ListComparator<I> + 'static> ListPanelState<I, Comp> {
    fn scroll_metrics(&self) -> (f64, f64, f64) {
        let sv = self.scroll_viewer.borrow();
        let Some(sv) = sv.as_ref() else {
            return (0.0, 0.0, 0.0);
        };
        match self.orientation {
            ListOrientation::Vertical => (
                sv.VerticalOffset().unwrap_or(0.0),
                sv.ViewportHeight().unwrap_or(0.0),
                sv.ScrollableHeight().unwrap_or(0.0),
            ),
            ListOrientation::Horizontal => (
                sv.HorizontalOffset().unwrap_or(0.0),
                sv.ViewportWidth().unwrap_or(0.0),
                sv.ScrollableWidth().unwrap_or(0.0),
            ),
        }
    }

    fn detach_view(&self, view: &super::NativeViewHandle) {
        if let Some(panel) = self.panel.borrow().as_ref()
            && let Ok(children) = panel.Children()
        {
            let mut idx = 0;
            if children.IndexOf(view, &mut idx).unwrap_or(false) {
                super::ignore_error(children.RemoveAt(idx));
            }
        }
    }

    fn attach_view(&self, view: &super::NativeViewHandle) {
        if let Some(panel) = self.panel.borrow().as_ref()
            && let Ok(children) = panel.Children()
        {
            let mut idx = 0;
            if !children.IndexOf(view, &mut idx).unwrap_or(false) {
                super::ignore_error(children.Append(view));
            }
        }
    }

    fn recycle_slot(&self, slot: RowSlot<I>) {
        if let Some(view) = &slot.view {
            self.detach_view(view);
        }
        let mut pool = self.recycle_pool.borrow_mut();
        if pool.len() < MAX_RECYCLE_POOL {
            pool.push(slot);
        }
        // Otherwise `slot` drops here, disposing its `ListRow` component.
    }

    /// Realizes rows in `window` and recycles any active rows outside it.
    /// Returns `true` if the set of active rows changed.
    fn realize_window(&self, window: Range<usize>) -> bool {
        let mut changed = false;
        let mut any_reused_changed = false;

        // 1. Recycle active rows outside the window.
        let to_remove: Vec<usize> = self
            .active_rows
            .borrow()
            .keys()
            .copied()
            .filter(|idx| *idx < window.start || *idx >= window.end)
            .collect();
        for idx in to_remove {
            if let Some(slot) = self.active_rows.borrow_mut().remove(&idx) {
                self.recycle_slot(slot);
                changed = true;
            }
        }

        // 2. Realize missing rows inside the window (reusing from pool first).
        for idx in window {
            if self.active_rows.borrow().contains_key(&idx) {
                continue;
            }
            let item = {
                let items = self.items.borrow();
                let Some(item) = items.get(idx) else {
                    continue;
                };
                item.clone()
            };

            let recycled = self.recycle_pool.borrow_mut().pop();
            let slot = if let Some(slot) = recycled {
                if slot.row.set_item(&item, &self.comparator) {
                    any_reused_changed = true;
                }
                slot
            } else {
                make_row(&self.scope, self.list_id, item, &self.factory)
            };

            if let Some(view) = &slot.view {
                self.attach_view(view);
            }
            self.active_rows.borrow_mut().insert(idx, slot);
            changed = true;
        }

        if any_reused_changed {
            super::tick_now();
        }
        changed
    }

    fn schedule_post_layout_scroll(&self) {
        if !self.pending_scroll_flush.get() || self.scroll_flush_scheduled.replace(true) {
            return;
        }
        let Some(cb_id) = self.flush_cb_id.get() else {
            self.scroll_flush_scheduled.set(false);
            return;
        };
        let Ok(dispatcher) = DispatcherQueue::GetForCurrentThread() else {
            self.scroll_flush_scheduled.set(false);
            return;
        };
        let handler = DispatcherQueueHandler::new(move || {
            call_flush_callback(cb_id);
            Ok(())
        });
        if dispatcher.TryEnqueue(&handler).is_err() {
            self.scroll_flush_scheduled.set(false);
        }
    }

    fn flush_scroll_request(&self) {
        self.scroll_flush_scheduled.set(false);
        if self.layout_dirty.get() {
            // Another data update arrived before this callback ran; wait for
            // the new layout pass to finish.
            return;
        }
        self.apply_scroll_request();
    }

    fn apply_scroll_request(&self) {
        let Some(scroll) = &self.scroll else {
            self.pending_scroll_flush.set(false);
            return;
        };
        if self.layout_dirty.get() {
            return;
        }
        let extents = self.measured_extents.borrow();
        let count = extents.len();
        if count == 0 {
            return;
        }
        let (_, viewport, max_offset) = self.scroll_metrics();
        if viewport <= 0.0 {
            return;
        }
        let Some(req) = scroll.take_request(count) else {
            self.pending_scroll_flush.set(false);
            return;
        };
        self.pending_scroll_flush.set(false);

        let (start, end) = item_span(&extents, self.estimated_extent.get(), req.index);
        let item_size = (end - start).max(0.0) as f64;
        let leading = req.align.leading_space(viewport, item_size);
        let target = ((start as f64 + req.offset as f64) - leading).clamp(0.0, max_offset.max(0.0));
        drop(extents);

        let Ok(boxed) =
            PropertyValue::CreateDouble(target).and_then(|v| v.cast::<IReference<f64>>())
        else {
            return;
        };
        let disable_animation = !req.animated;
        let sv = self.scroll_viewer.borrow();
        let Some(sv) = sv.as_ref() else {
            return;
        };
        match self.orientation {
            ListOrientation::Vertical => {
                let _ = sv.ChangeViewWithOptionalAnimation(None, &boxed, None, disable_animation);
            }
            ListOrientation::Horizontal => {
                let _ = sv.ChangeViewWithOptionalAnimation(&boxed, None, None, disable_animation);
            }
        }
    }

    fn on_view_changed(&self, is_intermediate: bool) {
        let (offset, viewport, _) = self.scroll_metrics();
        let window = visible_window(
            &self.measured_extents.borrow(),
            self.estimated_extent.get(),
            offset as f32,
            viewport as f32,
        );
        if self.realize_window(window)
            && let Some(panel) = self.panel.borrow().as_ref()
        {
            super::ignore_error(panel.InvalidateMeasure());
        }
        self.report_scroll(is_intermediate);
    }

    fn report_scroll(&self, is_scrolling: bool) {
        let Some(scroll) = &self.scroll else {
            return;
        };
        if !scroll.active() {
            return;
        }
        let (offset, viewport, scrollable) = self.scroll_metrics();
        let mut visible = VisibleRows::default();
        if viewport > 0.0 {
            let leading = offset;
            let trailing = offset + viewport;
            let extents = self.measured_extents.borrow();
            let est = self.estimated_extent.get().max(1.0);
            let mut cursor = 0.0f64;
            for (index, ext) in extents.iter().enumerate() {
                let size = ext.unwrap_or(est).max(0.0) as f64;
                let end = cursor + size;
                visible.add(index, cursor, end, leading, trailing);
                cursor = end;
                if cursor >= trailing {
                    break;
                }
            }
        }
        let (range, item_offset) = visible.finish();
        let back = offset > 0.5;
        let forward = scrollable > 0.5 && offset < scrollable - 0.5;
        scroll.report(range, item_offset, is_scrolling, back, forward);
    }

    fn dispose(&self) {
        self.active_rows.borrow_mut().clear();
        self.recycle_pool.borrow_mut().clear();
        if let Some(panel) = self.panel.borrow_mut().take()
            && let Ok(children) = panel.Children()
        {
            super::ignore_error(children.Clear());
        }
        if let Some(sv) = self.scroll_viewer.borrow_mut().take() {
            super::ignore_error(sv.SetContent(None));
        }
    }
}

impl<I: Clone + 'static, Comp: ListComparator<I> + 'static> PanelLayout
    for ListPanelState<I, Comp>
{
    fn measure(&self, available: WinSize) -> WinSize {
        let (offset, viewport, _) = self.scroll_metrics();
        let window = visible_window(
            &self.measured_extents.borrow(),
            self.estimated_extent.get(),
            offset as f32,
            viewport as f32,
        );
        self.realize_window(window);

        let mut measured_sum = 0.0f32;
        let mut measured_count = 0usize;
        let mut max_cross = 0.0f32;

        match self.orientation {
            ListOrientation::Vertical => {
                let cross = if available.Width.is_finite() {
                    available.Width.max(0.0)
                } else {
                    self.scroll_viewer
                        .borrow()
                        .as_ref()
                        .and_then(|sv| sv.ViewportWidth().ok())
                        .unwrap_or(0.0) as f32
                };
                let constraint_w = if cross > 0.0 { cross } else { f32::INFINITY };

                let active = self.active_rows.borrow();
                let mut extents = self.measured_extents.borrow_mut();
                for (&idx, slot) in active.iter() {
                    if let Some(view) = &slot.view {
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
                        let h = d.Height.max(0.0);
                        if let Some(slot_ext) = extents.get_mut(idx) {
                            *slot_ext = Some(h);
                        }
                        measured_sum += h;
                        measured_count += 1;
                    }
                }
                if measured_count > 0 {
                    let avg = (measured_sum / measured_count as f32).max(1.0);
                    self.estimated_extent.set(avg);
                }
                let est = self.estimated_extent.get();
                let total_h: f32 = extents.iter().map(|e| e.unwrap_or(est)).sum();
                let width = if available.Width.is_finite() {
                    available.Width.max(0.0)
                } else {
                    max_cross
                };
                WinSize {
                    Width: width.ceil(),
                    Height: total_h.ceil(),
                }
            }
            ListOrientation::Horizontal => {
                let cross = if available.Height.is_finite() {
                    available.Height.max(0.0)
                } else {
                    self.scroll_viewer
                        .borrow()
                        .as_ref()
                        .and_then(|sv| sv.ViewportHeight().ok())
                        .unwrap_or(0.0) as f32
                };
                let constraint_h = if cross > 0.0 { cross } else { f32::INFINITY };

                let active = self.active_rows.borrow();
                let mut extents = self.measured_extents.borrow_mut();
                for (&idx, slot) in active.iter() {
                    if let Some(view) = &slot.view {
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
                        let w = d.Width.max(0.0);
                        if let Some(slot_ext) = extents.get_mut(idx) {
                            *slot_ext = Some(w);
                        }
                        measured_sum += w;
                        measured_count += 1;
                    }
                }
                if measured_count > 0 {
                    let avg = (measured_sum / measured_count as f32).max(1.0);
                    self.estimated_extent.set(avg);
                }
                let est = self.estimated_extent.get();
                let total_w: f32 = extents.iter().map(|e| e.unwrap_or(est)).sum();
                let height = if available.Height.is_finite() {
                    available.Height.max(0.0)
                } else {
                    max_cross
                };
                WinSize {
                    Width: total_w.ceil(),
                    Height: height.ceil(),
                }
            }
        }
    }

    fn arrange(&self, final_size: WinSize) -> WinSize {
        let placements: Vec<_> = {
            let active = self.active_rows.borrow();
            let extents = self.measured_extents.borrow();
            let est = self.estimated_extent.get();
            active
                .iter()
                .filter_map(|(&idx, slot)| {
                    let view = slot.view.as_ref()?.clone();
                    let (start, end) = item_span(&extents, est, idx);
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

        self.layout_dirty.set(false);
        self.report_scroll(false);
        // Defer applying any pending scroll/restore request until after
        // `ScrollViewer` finishes its own Arrange pass and publishes the new
        // `ScrollableHeight` / `ScrollableWidth`.
        if self.pending_scroll_flush.get() {
            self.schedule_post_layout_scroll();
        }
        final_size
    }
}

thread_local! {
    static SCROLL_CALLBACKS: RefCell<Vec<Option<Box<dyn Fn(bool)>>>> =
        const { RefCell::new(Vec::new()) };
    static FLUSH_CALLBACKS: RefCell<Vec<Option<Box<dyn Fn()>>>> =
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

fn insert_flush_callback(cb: impl Fn() + 'static) -> usize {
    FLUSH_CALLBACKS.with(|slots| {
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

fn call_flush_callback(id: usize) {
    FLUSH_CALLBACKS.with(|slots| {
        if let Some(Some(cb)) = slots.borrow().get(id) {
            cb();
        }
    });
}

fn remove_flush_callback(id: usize) {
    FLUSH_CALLBACKS.with(|slots| {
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
    let has_scroll = scroll.is_some();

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

    let panel_state = Rc::new(ListPanelState::<I, Comp> {
        scope: ctx.scope(),
        list_id: ctx.component_id(),
        orientation,
        factory,
        comparator,
        scroll_viewer: RefCell::new(Some(scroll_viewer.clone())),
        panel: RefCell::new(None),
        items: RefCell::new(ListItems::default()),
        measured_extents: RefCell::new(Vec::new()),
        estimated_extent: Cell::new(DEFAULT_ITEM_EXTENT),
        active_rows: RefCell::new(BTreeMap::new()),
        recycle_pool: RefCell::new(Vec::new()),
        scroll: scroll.clone(),
        layout_dirty: Cell::new(true),
        // Mark pending when a ListState is bound so initial restore requests
        // run once the first layout pass completes.
        pending_scroll_flush: Cell::new(has_scroll),
        scroll_flush_scheduled: Cell::new(false),
        flush_cb_id: Cell::new(None),
    });

    let panel = create_panel(ctx, panel_state.clone());
    *panel_state.panel.borrow_mut() = Some(panel.clone());
    super::ignore_error(scroll_viewer.SetContent(&panel));

    let flush_id = insert_flush_callback({
        let panel_state = Rc::clone(&panel_state);
        move || panel_state.flush_scroll_request()
    });
    panel_state.flush_cb_id.set(Some(flush_id));

    let cb_id = insert_scroll_callback({
        let panel_state = Rc::clone(&panel_state);
        move |is_intermediate| panel_state.on_view_changed(is_intermediate)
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
    let state_cleanup = Rc::clone(&panel_state);
    ctx.on_cleanup(move || {
        if let Some(token) = view_changed_token {
            super::ignore_error(sv_cleanup.RemoveViewChanged(token));
        }
        remove_scroll_callback(cb_id);
        remove_flush_callback(flush_id);
        state_cleanup.dispose();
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

    // Data effect runs before scroll request consumption so simultaneous
    // list mutations and `scroll_to` calls mark `layout_dirty` first and defer
    // applying the request until the updated items are laid out.
    ctx.create_effect({
        let panel_state = Rc::clone(&panel_state);
        let panel = panel.clone();
        move |_, _| {
            let new_items = ListItems::new(list_data.read());
            let old_items = panel_state.items.replace(new_items);
            let new_items = panel_state.items.borrow();

            let result = diff(&old_items, &*new_items, &panel_state.comparator);
            let old_indices = result.old_index_for_new(old_items.len(), new_items.len());

            // Remap measured extents and currently realized rows to their new
            // indices without realizing off-screen items.
            let old_extents = std::mem::take(&mut *panel_state.measured_extents.borrow_mut());
            let mut next_extents = vec![None; new_items.len()];
            let mut old_active = std::mem::take(&mut *panel_state.active_rows.borrow_mut());
            let mut next_active = BTreeMap::new();
            let mut any_reused_changed = false;

            for (new_idx, old_idx) in old_indices.into_iter().enumerate() {
                if let Some(old_idx) = old_idx {
                    if let Some(&ext) = old_extents.get(old_idx) {
                        next_extents[new_idx] = ext;
                    }
                    if let Some(slot) = old_active.remove(&old_idx) {
                        if slot
                            .row
                            .set_item(&new_items[new_idx], &panel_state.comparator)
                        {
                            any_reused_changed = true;
                            // Content changed: re-measure its extent on the next pass.
                            next_extents[new_idx] = None;
                        }
                        next_active.insert(new_idx, slot);
                    }
                }
            }

            // Any remaining old active rows were removed from the list: move
            // them to the recycle pool (or drop if full).
            for (_, slot) in old_active {
                panel_state.recycle_slot(slot);
            }

            *panel_state.measured_extents.borrow_mut() = next_extents;
            *panel_state.active_rows.borrow_mut() = next_active;
            panel_state.layout_dirty.set(true);
            drop(new_items);

            super::ignore_error(panel.InvalidateMeasure());

            if any_reused_changed {
                super::tick_now();
            }
        }
    });

    if let Some(scroll) = &scroll {
        let scroll = Rc::clone(scroll);
        let panel_state = Rc::clone(&panel_state);
        ctx.create_effect(move |_, _| {
            scroll.watch();
            panel_state.pending_scroll_flush.set(true);
            if !panel_state.layout_dirty.get() {
                panel_state.schedule_post_layout_scroll();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visible_window_bounds_realization_for_large_lists() {
        let extents = vec![None; 10_000];
        let initial = visible_window(&extents, DEFAULT_ITEM_EXTENT, 0.0, 480.0);
        assert_eq!(initial.start, 0);
        // 10 visible rows (480 / 48) + 4 overscan = 14 rows, nowhere near 10,000.
        assert_eq!(initial.len(), 10 + OVERSCAN_ITEMS);

        let middle = visible_window(&extents, DEFAULT_ITEM_EXTENT, 48_000.0, 480.0);
        assert_eq!(middle, (1000 - OVERSCAN_ITEMS)..(1010 + OVERSCAN_ITEMS));
        assert_eq!(middle.len(), 10 + 2 * OVERSCAN_ITEMS);
    }

    #[test]
    fn visible_window_handles_empty_and_tail_offsets() {
        assert_eq!(visible_window(&[], DEFAULT_ITEM_EXTENT, 0.0, 480.0), 0..0);

        let extents = vec![Some(50.0); 20];
        let past_end = visible_window(&extents, 50.0, 5_000.0, 300.0);
        assert_eq!(past_end, (20 - OVERSCAN_ITEMS - 1)..20);
    }
}
