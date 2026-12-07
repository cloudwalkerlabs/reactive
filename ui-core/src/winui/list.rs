//! `List` on WinUI 3: a `ScrollViewer` hosting a custom virtualized `Panel`
//! backed by a unified [`ViewportModel`] that owns viewport anchoring for
//! ordinary scrolling, programmatic `scroll_to` (immediate and animated),
//! saved-position restoration, and data diffs.

use super::flex::Flex;
use super::panel::{PanelLayout, create_panel};
use crate::widgets::list_state::{ListScroll, ScrollRequest, VisibleRows};
use crate::widgets::{
    self, ListComparator, ListData, ListItems, ListOrientation, ListRow, ListState, Modifier,
    NativeView, RowFactory, ScrollAlign, WithModifier, diff, row_content, row_factory,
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

/// Maximum number of post-move reconciliation corrections before settling.
const MAX_RECONCILE_CORRECTIONS: u8 = 3;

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

// --- Unified viewport & anchoring model --------------------------------------

/// Shared extent calculation used by realization, layout, scroll targeting,
/// and scroll reporting. Measured zero-height rows stay zero; the 1-DIP
/// minimum applies only to unmeasured estimates so collapsed rows never drift
/// realization away from placement.
fn row_extent(measured: Option<f32>, estimated: f32) -> f32 {
    match measured {
        Some(size) => size.max(0.0),
        None => estimated.max(1.0),
    }
}

/// What the viewport is currently anchored to.
#[derive(Clone, Copy, Debug, PartialEq)]
enum AnchorKind {
    /// Keep `index` pinned at `offset_in_item` DIPs past the viewport's
    /// leading edge. Used for ordinary scrolling and after data edits so
    /// measuring a newly realized window never jumps the viewport to a
    /// different item when estimates change.
    KeepPosition { offset_in_item: f32 },
    /// Align `index` per a programmatic `scroll_to` or restore request.
    /// `moved` distinguishes preparing/measuring the destination window from
    /// issuing the first `ChangeView` (which preserves `animated`) and any
    /// subsequent silent correction (`animated = false`).
    Request {
        align: ScrollAlign,
        offset: f32,
        animated: bool,
        moved: bool,
        corrections: u8,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct ViewportAnchor {
    index: usize,
    kind: AnchorKind,
}

/// Action returned by [`ViewportModel::reconcile`] telling the native
/// `ScrollViewer` what to do next.
#[derive(Clone, Copy, Debug, PartialEq)]
enum ReconcileAction {
    /// No native scroll adjustment needed; viewport is settled.
    Settled,
    /// Destination rows are not yet measured: realize & measure the returned
    /// window first without issuing a `ChangeView`.
    MeasureDestination,
    /// Move the native `ScrollViewer` to `target` (preserving animation on the
    /// first move of an animated request, silent otherwise).
    ScrollTo { target: f64, animated: bool },
}

/// One or two index ranges of rows that should be kept realized.
///
/// Normally this is a single range (`primary`) around the live viewport.
/// While preparing an unmeasured `scroll_to` destination before the move
/// begins, `secondary` holds the destination probe window so source rows stay
/// visible until the move actually starts.
#[derive(Clone, Debug, PartialEq, Eq)]
struct RealizationSet {
    primary: Range<usize>,
    secondary: Option<Range<usize>>,
}

impl RealizationSet {
    fn single(range: Range<usize>) -> Self {
        Self {
            primary: range,
            secondary: None,
        }
    }

    fn contains(&self, idx: usize) -> bool {
        self.primary.contains(&idx) || self.secondary.as_ref().is_some_and(|r| r.contains(&idx))
    }

    fn iter(&self) -> impl Iterator<Item = usize> + '_ {
        let secondary = self.secondary.clone().into_iter().flatten();
        self.primary.clone().chain(secondary)
    }
}

/// Pure, platform-independent geometry and anchoring state machine for
/// [`ListPanelState`].
struct ViewportModel {
    extents: Vec<Option<f32>>,
    estimated: f32,
    anchor: Option<ViewportAnchor>,
}

impl ViewportModel {
    fn new() -> Self {
        Self {
            extents: Vec::new(),
            estimated: DEFAULT_ITEM_EXTENT,
            anchor: None,
        }
    }

    fn len(&self) -> usize {
        self.extents.len()
    }

    fn total_extent(&self) -> f32 {
        self.extents
            .iter()
            .map(|&ext| row_extent(ext, self.estimated))
            .sum()
    }

    fn item_span(&self, index: usize) -> (f32, f32) {
        let mut cursor = 0.0f32;
        for &ext in self.extents.iter().take(index) {
            cursor += row_extent(ext, self.estimated);
        }
        let size = row_extent(self.extents.get(index).copied().flatten(), self.estimated);
        (cursor, cursor + size)
    }

    fn visible_rows(&self, scroll_offset: f64, viewport: f64) -> (Range<usize>, f32) {
        let mut visible = VisibleRows::default();
        if viewport > 0.0 {
            let leading = scroll_offset;
            let trailing = scroll_offset + viewport;
            let mut cursor = 0.0f64;
            for (index, &ext) in self.extents.iter().enumerate() {
                let size = row_extent(ext, self.estimated) as f64;
                let end = cursor + size;
                visible.add(index, cursor, end, leading, trailing);
                cursor = end;
                if cursor >= trailing {
                    break;
                }
            }
        }
        visible.finish()
    }

    /// Computes the index range of rows to realize for a viewport spanning
    /// `[viewport_start, viewport_start + viewport_size)`, expanded by
    /// [`OVERSCAN_ITEMS`] on both sides.
    fn window_for_offset(&self, viewport_start: f32, viewport_size: f32) -> Range<usize> {
        let count = self.extents.len();
        if count == 0 {
            return 0..0;
        }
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
        for (idx, &ext) in self.extents.iter().enumerate() {
            let size = row_extent(ext, self.estimated);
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
            let tail_start = count.saturating_sub(OVERSCAN_ITEMS + 1);
            return tail_start..count;
        };

        let start = first.saturating_sub(OVERSCAN_ITEMS);
        let end = (last + 1 + OVERSCAN_ITEMS).min(count);
        start..end
    }

    /// Target scroll offset for `anchor` given `viewport` and `max_offset`.
    fn anchor_target_offset(&self, anchor: ViewportAnchor, viewport: f64, max_offset: f64) -> f64 {
        let idx = anchor.index.min(self.extents.len().saturating_sub(1));
        let (start, end) = self.item_span(idx);
        let raw = match anchor.kind {
            AnchorKind::KeepPosition { offset_in_item } => start as f64 + offset_in_item as f64,
            AnchorKind::Request { align, offset, .. } => {
                let item_size = (end - start).max(0.0) as f64;
                let leading = align.leading_space(viewport, item_size);
                (start as f64 + offset as f64) - leading
            }
        };
        raw.clamp(0.0, max_offset.max(0.0))
    }

    /// Realization ranges to keep attached for the next measure pass:
    /// - `KeepPosition`: anchored around `anchor.index` so re-estimation never
    ///   drops the anchored row out of the realized set.
    /// - `Request { moved: false, .. }` (pre-measuring destination): keeps the
    ///   live viewport's source rows attached (`primary`) AND adds the
    ///   destination window (`secondary`) so source rows are not recycled
    ///   before the move begins.
    /// - `Request { moved: true, .. }` (native scroll animation in flight):
    ///   driven strictly by `current_offset` so intermediate frames paint the
    ///   rows actually passing through the viewport.
    fn realization_set(&self, current_offset: f32, viewport_size: f32) -> RealizationSet {
        let count = self.extents.len();
        if count == 0 {
            return RealizationSet::single(0..0);
        }
        let vp = if viewport_size > 0.0 {
            viewport_size
        } else {
            FALLBACK_VIEWPORT
        };
        let live = self.window_for_offset(current_offset, vp);
        match self.anchor {
            Some(
                anchor @ ViewportAnchor {
                    kind: AnchorKind::KeepPosition { .. },
                    ..
                },
            ) => {
                let idx = anchor.index.min(count - 1);
                let max_offset = (self.total_extent() - vp).max(0.0) as f64;
                let target = self.anchor_target_offset(anchor, vp as f64, max_offset) as f32;
                let window = self.window_for_offset(target, vp);
                let start = window.start.min(idx.saturating_sub(OVERSCAN_ITEMS));
                let end = window.end.max((idx + 1 + OVERSCAN_ITEMS).min(count));
                RealizationSet::single(start..end)
            }
            Some(
                anchor @ ViewportAnchor {
                    kind: AnchorKind::Request { moved: false, .. },
                    ..
                },
            ) => {
                let idx = anchor.index.min(count - 1);
                let max_offset = (self.total_extent() - vp).max(0.0) as f64;
                let target = self.anchor_target_offset(anchor, vp as f64, max_offset) as f32;
                let dest = self.window_for_offset(target, vp);
                let start = dest.start.min(idx.saturating_sub(OVERSCAN_ITEMS));
                let end = dest.end.max((idx + 1 + OVERSCAN_ITEMS).min(count));
                let dest = start..end;
                if dest == live {
                    RealizationSet::single(live)
                } else {
                    RealizationSet {
                        primary: live,
                        secondary: Some(dest),
                    }
                }
            }
            Some(ViewportAnchor {
                kind: AnchorKind::Request { moved: true, .. },
                ..
            })
            | None => RealizationSet::single(live),
        }
    }

    /// Records an interactive user scroll to `scroll_offset`, anchoring the
    /// viewport to the item currently at the leading edge.
    fn on_user_scroll(&mut self, scroll_offset: f64, viewport: f64) {
        if self.extents.is_empty() {
            self.anchor = None;
            return;
        }
        let (range, offset_in_item) = self.visible_rows(scroll_offset, viewport);
        if !range.is_empty() {
            self.anchor = Some(ViewportAnchor {
                index: range.start,
                kind: AnchorKind::KeepPosition { offset_in_item },
            });
        }
    }

    /// Installs a programmatic `scroll_to` or restore request as the active
    /// anchor. Does not move yet; `reconcile` prepares/measures the destination
    /// first and preserves `req.animated` for the first actual move.
    fn set_request(&mut self, req: ScrollRequest) {
        if self.extents.is_empty() {
            self.anchor = None;
            return;
        }
        self.anchor = Some(ViewportAnchor {
            index: req.index.min(self.extents.len() - 1),
            kind: AnchorKind::Request {
                align: req.align,
                offset: req.offset,
                animated: req.animated,
                moved: false,
                corrections: 0,
            },
        });
    }

    /// Records fresh measurements for realized rows and updates `estimated`
    /// from the measured window.
    fn record_measurements(&mut self, measured: &[(usize, f32)]) {
        let mut sum = 0.0f32;
        let mut count = 0usize;
        for &(idx, extent) in measured {
            let extent = extent.max(0.0);
            if let Some(slot) = self.extents.get_mut(idx) {
                *slot = Some(extent);
            }
            sum += extent;
            count += 1;
        }
        if count > 0 {
            self.estimated = (sum / count as f32).max(1.0);
        }
    }

    /// Remaps `extents` and any active `anchor` across a list diff.
    fn remap(&mut self, old_indices: &[Option<usize>], content_changed: &[bool]) {
        let old_extents = std::mem::take(&mut self.extents);
        let mut next_extents = vec![None; old_indices.len()];
        let old_anchor = self.anchor;
        let mut remapped_anchor_index = None;

        for (new_idx, &old_idx) in old_indices.iter().enumerate() {
            if let Some(old_idx) = old_idx {
                if !content_changed.get(new_idx).copied().unwrap_or(false)
                    && let Some(&ext) = old_extents.get(old_idx)
                {
                    next_extents[new_idx] = ext;
                }
                if old_anchor.is_some_and(|a| a.index == old_idx) {
                    remapped_anchor_index = Some(new_idx);
                }
            }
        }

        self.extents = next_extents;
        if let Some(mut anchor) = self.anchor {
            if self.extents.is_empty() {
                self.anchor = None;
            } else {
                anchor.index = remapped_anchor_index
                    .unwrap_or_else(|| anchor.index.min(self.extents.len() - 1));
                self.anchor = Some(anchor);
            }
        }
    }

    /// Decides whether to prepare/measure the destination window, issue a
    /// `ScrollTo` (preserving `animated` on the first move of a `Request`),
    /// or settle.
    fn reconcile(
        &mut self,
        current_offset: f64,
        viewport: f64,
        max_offset: f64,
    ) -> ReconcileAction {
        let Some(anchor) = self.anchor else {
            return ReconcileAction::Settled;
        };
        if self.extents.is_empty() || viewport <= 0.0 {
            return ReconcileAction::Settled;
        }

        let idx = anchor.index.min(self.extents.len() - 1);
        let destination_measured = self.extents.get(idx).copied().flatten().is_some();

        match anchor.kind {
            AnchorKind::KeepPosition { offset_in_item } => {
                if !destination_measured {
                    return ReconcileAction::MeasureDestination;
                }
                let target = self.anchor_target_offset(
                    ViewportAnchor {
                        index: idx,
                        kind: AnchorKind::KeepPosition { offset_in_item },
                    },
                    viewport,
                    max_offset,
                );
                if (current_offset - target).abs() > 1.0 {
                    ReconcileAction::ScrollTo {
                        target,
                        animated: false,
                    }
                } else {
                    ReconcileAction::Settled
                }
            }
            AnchorKind::Request {
                align,
                offset,
                animated,
                moved,
                corrections,
            } => {
                if !destination_measured && corrections < MAX_RECONCILE_CORRECTIONS {
                    // Prepare and measure the destination BEFORE issuing the
                    // first move so `moved` remains `false` and `animated` is
                    // preserved when the actual move happens.
                    self.anchor = Some(ViewportAnchor {
                        index: idx,
                        kind: AnchorKind::Request {
                            align,
                            offset,
                            animated,
                            moved,
                            corrections: corrections + 1,
                        },
                    });
                    return ReconcileAction::MeasureDestination;
                }

                let target = self.anchor_target_offset(
                    ViewportAnchor {
                        index: idx,
                        kind: AnchorKind::Request {
                            align,
                            offset,
                            animated,
                            moved,
                            corrections,
                        },
                    },
                    viewport,
                    max_offset,
                );

                let needs_move = (current_offset - target).abs() > 1.0;
                if !moved {
                    // First actual move: preserve `animated` and transition to
                    // `moved = true`.
                    self.anchor = Some(ViewportAnchor {
                        index: idx,
                        kind: AnchorKind::Request {
                            align,
                            offset,
                            animated,
                            moved: true,
                            corrections: 0,
                        },
                    });
                    if needs_move {
                        return ReconcileAction::ScrollTo { target, animated };
                    }
                    // Already at target: keep pinned to this item without moving.
                    self.transition_anchor_to_keep_position(idx, target);
                    return ReconcileAction::Settled;
                }

                if needs_move && corrections < MAX_RECONCILE_CORRECTIONS {
                    self.anchor = Some(ViewportAnchor {
                        index: idx,
                        kind: AnchorKind::Request {
                            align,
                            offset,
                            animated,
                            moved: true,
                            corrections: corrections + 1,
                        },
                    });
                    ReconcileAction::ScrollTo {
                        target,
                        animated: false,
                    }
                } else {
                    self.transition_anchor_to_keep_position(idx, current_offset);
                    ReconcileAction::Settled
                }
            }
        }
    }

    fn transition_anchor_to_keep_position(&mut self, index: usize, scroll_offset: f64) {
        let (start, _) = self.item_span(index);
        let offset_in_item = (scroll_offset - start as f64) as f32;
        self.anchor = Some(ViewportAnchor {
            index,
            kind: AnchorKind::KeepPosition { offset_in_item },
        });
    }

    fn has_active_request(&self) -> bool {
        matches!(
            self.anchor,
            Some(ViewportAnchor {
                kind: AnchorKind::Request { .. },
                ..
            })
        )
    }
}

// --- Native WinUI Panel host -------------------------------------------------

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
    model: RefCell<ViewportModel>,
    /// Currently realized rows, keyed by item index.
    active_rows: RefCell<BTreeMap<usize, RowSlot<I>>>,
    /// Detached rows available for reuse when scrolling.
    recycle_pool: RefCell<Vec<RowSlot<I>>>,
    scroll: Option<Rc<ListScroll>>,
    /// `true` after a data change until `ArrangeOverride` lays out the updated
    /// items, so scroll requests are not consumed against stale extents.
    layout_dirty: Cell<bool>,
    /// `true` while a post-layout reconciliation is needed once `ScrollViewer`
    /// publishes its updated scrollable extent.
    pending_reconcile: Cell<bool>,
    reconcile_scheduled: Cell<bool>,
    flush_cb_id: Cell<Option<usize>>,
    /// Non-`None` while a programmatic `ChangeView` we initiated is in flight,
    /// so its `ViewChanged` callbacks don't overwrite the anchor as user input.
    programmatic_target: Cell<Option<f64>>,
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
    }

    /// Realizes rows in `ranges` and recycles any active rows outside it.
    /// Returns `true` if the set of active rows changed.
    fn realize_set(&self, ranges: &RealizationSet) -> bool {
        let mut changed = false;
        let mut any_reused_changed = false;

        let to_remove: Vec<usize> = self
            .active_rows
            .borrow()
            .keys()
            .copied()
            .filter(|&idx| !ranges.contains(idx))
            .collect();
        for idx in to_remove {
            if let Some(slot) = self.active_rows.borrow_mut().remove(&idx) {
                self.recycle_slot(slot);
                changed = true;
            }
        }

        for idx in ranges.iter() {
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

    fn schedule_reconcile(&self) {
        self.pending_reconcile.set(true);
        if self.reconcile_scheduled.replace(true) {
            return;
        }
        let Some(cb_id) = self.flush_cb_id.get() else {
            self.reconcile_scheduled.set(false);
            return;
        };
        let Ok(dispatcher) = DispatcherQueue::GetForCurrentThread() else {
            self.reconcile_scheduled.set(false);
            return;
        };
        let handler = DispatcherQueueHandler::new(move || {
            call_flush_callback(cb_id);
            Ok(())
        });
        if dispatcher.TryEnqueue(&handler).is_err() {
            self.reconcile_scheduled.set(false);
        }
    }

    fn flush_reconcile(&self) {
        self.reconcile_scheduled.set(false);
        if self.layout_dirty.get() {
            return;
        }
        self.reconcile_viewport();
    }

    fn reconcile_viewport(&self) {
        if self.layout_dirty.get() {
            return;
        }
        let count = self.model.borrow().len();
        if count == 0 {
            self.pending_reconcile.set(false);
            return;
        }
        let (current_offset, viewport, max_offset) = self.scroll_metrics();
        if viewport <= 0.0 {
            return;
        }

        // Consume any newly queued `scroll_to` / restore request into the
        // unified anchor model before reconciling.
        if let Some(scroll) = &self.scroll
            && let Some(req) = scroll.take_request(count)
        {
            self.programmatic_target.set(None);
            self.model.borrow_mut().set_request(req);
        }

        let action = self
            .model
            .borrow_mut()
            .reconcile(current_offset, viewport, max_offset);

        match action {
            ReconcileAction::Settled => {
                self.pending_reconcile.set(false);
            }
            ReconcileAction::MeasureDestination => {
                let ranges = self
                    .model
                    .borrow()
                    .realization_set(current_offset as f32, viewport as f32);
                self.realize_set(&ranges);
                self.layout_dirty.set(true);
                self.pending_reconcile.set(true);
                if let Some(panel) = self.panel.borrow().as_ref() {
                    super::ignore_error(panel.InvalidateMeasure());
                }
            }
            ReconcileAction::ScrollTo { target, animated } => {
                self.programmatic_target.set(Some(target));
                if let Ok(boxed) =
                    PropertyValue::CreateDouble(target).and_then(|v| v.cast::<IReference<f64>>())
                {
                    let sv = self.scroll_viewer.borrow();
                    if let Some(sv) = sv.as_ref() {
                        match self.orientation {
                            ListOrientation::Vertical => {
                                let _ = sv
                                    .ChangeViewWithOptionalAnimation(None, &boxed, None, !animated);
                            }
                            ListOrientation::Horizontal => {
                                let _ = sv
                                    .ChangeViewWithOptionalAnimation(&boxed, None, None, !animated);
                            }
                        }
                    }
                }
                if !self.model.borrow().has_active_request() {
                    self.pending_reconcile.set(false);
                }
            }
        }
    }

    fn on_view_changed(&self, is_intermediate: bool) {
        let (offset, viewport, _) = self.scroll_metrics();

        let is_programmatic = self.programmatic_target.get().is_some_and(|target| {
            if !is_intermediate || (offset - target).abs() <= 1.0 {
                self.programmatic_target.set(None);
                true
            } else {
                // Still animating towards our programmatic target.
                true
            }
        });

        if !is_programmatic {
            // Genuine user scroll: anchor the viewport to the item currently at
            // the leading edge so measuring newly realized rows cannot jump the
            // viewport to a different item when estimates shift.
            self.model.borrow_mut().on_user_scroll(offset, viewport);
        }

        let ranges = self
            .model
            .borrow()
            .realization_set(offset as f32, viewport as f32);
        if self.realize_set(&ranges) {
            // Do not interrupt an in-flight animated scroll with a reconcile
            // mid-flight; wait until `!is_intermediate`.
            if !is_intermediate || !self.model.borrow().has_active_request() {
                self.pending_reconcile.set(true);
            }
            if let Some(panel) = self.panel.borrow().as_ref() {
                super::ignore_error(panel.InvalidateMeasure());
            }
        } else if !is_intermediate && self.model.borrow().has_active_request() {
            self.schedule_reconcile();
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
        let (range, item_offset) = self.model.borrow().visible_rows(offset, viewport);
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
        let ranges = self
            .model
            .borrow()
            .realization_set(offset as f32, viewport as f32);
        self.realize_set(&ranges);

        let mut max_cross = 0.0f32;
        let mut measured = Vec::new();
        let prev_estimate = self.model.borrow().estimated;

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

                for (&idx, slot) in self.active_rows.borrow().iter() {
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
                        measured.push((idx, d.Height.max(0.0)));
                    }
                }

                let mut model = self.model.borrow_mut();
                model.record_measurements(&measured);
                if (model.estimated - prev_estimate).abs() > 0.5
                    && model.anchor.is_some()
                    && self.programmatic_target.get().is_none()
                {
                    self.pending_reconcile.set(true);
                }
                let total_h = model.total_extent();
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

                for (&idx, slot) in self.active_rows.borrow().iter() {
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
                        measured.push((idx, d.Width.max(0.0)));
                    }
                }

                let mut model = self.model.borrow_mut();
                model.record_measurements(&measured);
                if (model.estimated - prev_estimate).abs() > 0.5
                    && model.anchor.is_some()
                    && self.programmatic_target.get().is_none()
                {
                    self.pending_reconcile.set(true);
                }
                let total_w = model.total_extent();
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
            let model = self.model.borrow();
            active
                .iter()
                .filter_map(|(&idx, slot)| {
                    let view = slot.view.as_ref()?.clone();
                    let (start, end) = model.item_span(idx);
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
        // Reconcile the anchored viewport offset after `ScrollViewer` finishes
        // its own Arrange pass and publishes the new scrollable extent.
        if self.pending_reconcile.get() {
            self.schedule_reconcile();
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
        model: RefCell::new(ViewportModel::new()),
        active_rows: RefCell::new(BTreeMap::new()),
        recycle_pool: RefCell::new(Vec::new()),
        scroll: scroll.clone(),
        layout_dirty: Cell::new(true),
        pending_reconcile: Cell::new(has_scroll),
        reconcile_scheduled: Cell::new(false),
        flush_cb_id: Cell::new(None),
        programmatic_target: Cell::new(None),
    });

    let panel = create_panel(ctx, panel_state.clone());
    *panel_state.panel.borrow_mut() = Some(panel.clone());
    super::ignore_error(scroll_viewer.SetContent(&panel));

    let flush_id = insert_flush_callback({
        let panel_state = Rc::clone(&panel_state);
        move || panel_state.flush_reconcile()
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
    // reconciliation until the updated items are laid out.
    ctx.create_effect({
        let panel_state = Rc::clone(&panel_state);
        let panel = panel.clone();
        move |_, _| {
            let new_items = ListItems::new(list_data.read());
            let old_items = panel_state.items.replace(new_items);
            let new_items = panel_state.items.borrow();

            let result = diff(&old_items, &*new_items, &panel_state.comparator);
            let old_indices = result.old_index_for_new(old_items.len(), new_items.len());

            let mut old_active = std::mem::take(&mut *panel_state.active_rows.borrow_mut());
            let mut next_active = BTreeMap::new();
            let mut content_changed = vec![false; new_items.len()];
            let mut any_reused_changed = false;

            for (new_idx, &old_idx) in old_indices.iter().enumerate() {
                if let Some(old_idx) = old_idx
                    && let Some(slot) = old_active.remove(&old_idx)
                {
                    if slot
                        .row
                        .set_item(&new_items[new_idx], &panel_state.comparator)
                    {
                        any_reused_changed = true;
                        content_changed[new_idx] = true;
                    }
                    next_active.insert(new_idx, slot);
                }
            }

            for (_, slot) in old_active {
                panel_state.recycle_slot(slot);
            }

            panel_state
                .model
                .borrow_mut()
                .remap(&old_indices, &content_changed);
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
            panel_state.pending_reconcile.set(true);
            if !panel_state.layout_dirty.get() {
                panel_state.schedule_reconcile();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model_with(extents: Vec<Option<f32>>, estimated: f32) -> ViewportModel {
        ViewportModel {
            extents,
            estimated,
            anchor: None,
        }
    }

    #[test]
    fn realization_window_bounds_large_lists() {
        let model = model_with(vec![None; 10_000], DEFAULT_ITEM_EXTENT);
        let initial = model.realization_set(0.0, 480.0);
        assert_eq!(initial.primary.start, 0);
        assert_eq!(initial.primary.len(), 10 + OVERSCAN_ITEMS);
        assert!(initial.secondary.is_none());

        let middle = model.realization_set(48_000.0, 480.0);
        assert_eq!(
            middle.primary,
            (1000 - OVERSCAN_ITEMS)..(1010 + OVERSCAN_ITEMS)
        );
    }

    #[test]
    fn realization_window_matches_placement_across_zero_height_rows() {
        let mut extents = vec![Some(0.0); 200];
        extents.extend(std::iter::repeat_n(Some(20.0), 100));
        let model = model_with(extents, 20.0);

        assert_eq!(model.item_span(225), (500.0, 520.0));
        let set = model.realization_set(500.0, 100.0);
        assert!(
            set.contains(225) && set.contains(229),
            "expected set {set:?} to cover visible rows 225..230"
        );
    }

    #[test]
    fn ordinary_scrollbar_scroll_anchors_row_across_estimate_shift() {
        let mut model = model_with(vec![None; 2_000], 40.0);
        let viewport = 480.0;
        let mut native_offset = 40_000.0;

        model.on_user_scroll(native_offset, viewport);
        let set = model.realization_set(native_offset as f32, viewport as f32);
        assert!(set.contains(1_000));

        let measured: Vec<_> = set.iter().map(|idx| (idx, 200.0)).collect();
        model.record_measurements(&measured);

        let max_offset = (model.total_extent() as f64 - viewport).max(0.0);
        match model.reconcile(native_offset, viewport, max_offset) {
            ReconcileAction::ScrollTo { target, animated } => {
                assert!(!animated, "estimate-shift anchor correction must be silent");
                native_offset = target;
            }
            other => panic!("expected ScrollTo reconciliation, got {other:?}"),
        }

        let (visible, offset_in_first) = model.visible_rows(native_offset, viewport);
        assert_eq!(visible.start, 1_000);
        assert!(offset_in_first.abs() < 1.0);

        let post_set = model.realization_set(native_offset as f32, viewport as f32);
        assert!(post_set.contains(1_000));
        assert_eq!(
            model.reconcile(native_offset, viewport, max_offset),
            ReconcileAction::Settled
        );
    }

    #[test]
    fn animated_scroll_to_keeps_source_and_intermediate_rows_realized() {
        let mut model = model_with(vec![None; 2_000], 40.0);
        let viewport = 480.0;
        let mut native_offset = 0.0;

        model.set_request(ScrollRequest {
            index: 1_000,
            align: ScrollAlign::Start,
            animated: true,
            offset: 0.0,
        });

        // Pass 1: destination is unmeasured -> prepare & measure destination
        // while keeping the currently visible source rows (0..12) attached.
        let max_offset = (model.total_extent() as f64 - viewport).max(0.0);
        assert_eq!(
            model.reconcile(native_offset, viewport, max_offset),
            ReconcileAction::MeasureDestination
        );

        let prep_set = model.realization_set(native_offset as f32, viewport as f32);
        assert!(
            prep_set.contains(0) && prep_set.contains(11),
            "source rows must remain realized before the animated move starts: {prep_set:?}"
        );
        assert!(
            prep_set.contains(1_000),
            "destination row must be realized for measurement: {prep_set:?}"
        );
        let measured: Vec<_> = prep_set.iter().map(|idx| (idx, 40.0)).collect();
        model.record_measurements(&measured);

        // Pass 2: destination is measured -> first actual move preserves animated=true.
        let max_offset = (model.total_extent() as f64 - viewport).max(0.0);
        let (expected_start, _) = model.item_span(1_000);
        assert_eq!(
            model.reconcile(native_offset, viewport, max_offset),
            ReconcileAction::ScrollTo {
                target: expected_start as f64,
                animated: true,
            }
        );

        // Mid-animation intermediate frame at offset 20,000 DIP (rows 500..512):
        // realization MUST follow the live offset so rows passing through the
        // viewport stay attached instead of only holding rows 996..1016.
        let mid_offset = 20_000.0;
        let mid_set = model.realization_set(mid_offset as f32, viewport as f32);
        assert!(
            mid_set.contains(500) && mid_set.contains(511),
            "intermediate animation frame must realize visible rows 500..512: {mid_set:?}"
        );
        assert!(
            !mid_set.contains(1_000),
            "mid-animation window should track live offset, not pin only destination: {mid_set:?}"
        );

        // Animation completes at destination offset.
        native_offset = expected_start as f64;
        let end_set = model.realization_set(native_offset as f32, viewport as f32);
        assert!(end_set.contains(1_000));

        // If a tiny post-move drift occurs, follow-up correction is silent.
        assert_eq!(
            model.reconcile(native_offset - 10.0, viewport, max_offset),
            ReconcileAction::ScrollTo {
                target: expected_start as f64,
                animated: false,
            }
        );

        // Once at target, it settles and transitions to KeepPosition on row 1,000.
        assert_eq!(
            model.reconcile(native_offset, viewport, max_offset),
            ReconcileAction::Settled
        );
        assert!(!model.has_active_request());
        let (visible, _) = model.visible_rows(native_offset, viewport);
        assert_eq!(visible.start, 1_000);
    }

    #[test]
    fn saved_position_restore_lands_at_measured_destination() {
        let mut model = model_with(vec![None; 2_000], 40.0);
        let viewport = 480.0;

        model.set_request(ScrollRequest {
            index: 1_000,
            align: ScrollAlign::Start,
            animated: false,
            offset: 12.0,
        });

        let max_offset = (model.total_extent() as f64 - viewport).max(0.0);
        assert_eq!(
            model.reconcile(0.0, viewport, max_offset),
            ReconcileAction::MeasureDestination
        );

        let set = model.realization_set(0.0, viewport as f32);
        let measured: Vec<_> = set.iter().map(|idx| (idx, 200.0)).collect();
        model.record_measurements(&measured);

        let max_offset = (model.total_extent() as f64 - viewport).max(0.0);
        let (expected_start, _) = model.item_span(1_000);
        assert_eq!(
            model.reconcile(0.0, viewport, max_offset),
            ReconcileAction::ScrollTo {
                target: expected_start as f64 + 12.0,
                animated: false,
            }
        );
    }
}
