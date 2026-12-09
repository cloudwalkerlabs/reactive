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
    // Fenwick tree of measured size sums and measured counts. Unknown rows
    // use the current estimate, so changing that estimate needs no rebuild.
    prefix: Vec<(f64, usize)>,
    estimated: f32,
    anchor: Option<ViewportAnchor>,
}

impl ViewportModel {
    fn new() -> Self {
        Self {
            extents: Vec::new(),
            prefix: Vec::new(),
            estimated: DEFAULT_ITEM_EXTENT,
            anchor: None,
        }
    }

    fn len(&self) -> usize {
        self.extents.len()
    }

    fn rebuild_prefix(&mut self) {
        self.prefix = self
            .extents
            .iter()
            .map(|extent| match extent {
                Some(size) => (f64::from(size.max(0.0)), 1),
                None => (0.0, 0),
            })
            .collect();
        for i in 0..self.prefix.len() {
            let (sum, count) = self.prefix[i];
            if let Some(parent) = self.prefix.get_mut(i | (i + 1)) {
                parent.0 += sum;
                parent.1 += count;
            }
        }
    }

    fn offset(&self, end: usize) -> f64 {
        let mut i = end;
        let mut sum = 0.0;
        let mut unknown = end;
        while i > 0 {
            let (size, measured) = self.prefix[i - 1];
            sum += size;
            unknown -= measured;
            i &= i - 1;
        }
        sum + unknown as f64 * f64::from(self.estimated.max(1.0))
    }

    fn first_at(&self, offset: f64) -> usize {
        // Walk the prefix tree from its largest block to its smallest.
        let mut end = 0;
        let mut position = 0.0;
        let mut step = self.len().checked_ilog2().map_or(0, |bit| 1usize << bit);
        while step > 0 {
            let next = end + step;
            if let Some(&(sum, measured)) = self.prefix.get(next - 1) {
                let size = sum + (step - measured) as f64 * f64::from(self.estimated.max(1.0));
                if position + size <= offset {
                    end = next;
                    position += size;
                }
            }
            step >>= 1;
        }
        end
    }

    fn total_extent(&self) -> f32 {
        self.offset(self.len()) as f32
    }

    fn item_span(&self, index: usize) -> (f32, f32) {
        let cursor = self.offset(index.min(self.len())) as f32;
        let size = row_extent(self.extents.get(index).copied().flatten(), self.estimated);
        (cursor, cursor + size)
    }

    fn visible_rows(&self, scroll_offset: f64, viewport: f64) -> (Range<usize>, f32) {
        let mut visible = VisibleRows::default();
        if viewport > 0.0 {
            let leading = scroll_offset;
            let trailing = scroll_offset + viewport;
            let first = self.first_at(leading);
            let mut cursor = self.offset(first);
            for (index, &ext) in self.extents.iter().enumerate().skip(first) {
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
        let viewport = if viewport_size > 0.0 {
            viewport_size
        } else {
            FALLBACK_VIEWPORT
        };

        let (visible, _) = self.visible_rows(f64::from(leading), f64::from(viewport));
        if visible.is_empty() {
            return count.saturating_sub(OVERSCAN_ITEMS + 1)..count;
        }
        let first = visible.start;
        let last = visible.end - 1;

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
                if *slot != Some(extent) {
                    let old = slot.replace(extent);
                    let mut i = idx;
                    while let Some(node) = self.prefix.get_mut(i) {
                        node.0 += f64::from(extent) - f64::from(old.unwrap_or_default());
                        node.1 += usize::from(old.is_none());
                        i |= i + 1;
                    }
                }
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
        self.rebuild_prefix();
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

    fn anchor_span(&self) -> Option<(f32, f32)> {
        let anchor = self.anchor?;
        if self.extents.is_empty() {
            return None;
        }
        Some(self.item_span(anchor.index.min(self.extents.len() - 1)))
    }
}

fn span_shifted(prev: Option<(f32, f32)>, next: Option<(f32, f32)>) -> bool {
    match (prev, next) {
        (Some((ps, pe)), Some((ns, ne))) => (ns - ps).abs() > 0.5 || (ne - pe).abs() > 0.5,
        _ => false,
    }
}

/// Coordinates [`ViewportModel`] with the host's layout passes, `ViewChanged`
/// events, and post-layout `DispatcherQueue` flushes.
///
/// Kept pure (no WinUI handles) so the full host lifecycle—including
/// intermediate `ViewChanged` → measure/arrange → dispatcher flush during an
/// animated `ChangeView`—is directly unit-testable.
#[derive(Clone, Copy, Debug, PartialEq)]
struct ProgrammaticMove {
    target: f64,
    animated: bool,
}

#[derive(Clone, Debug, PartialEq)]
struct ViewChangedEffect {
    ranges: RealizationSet,
    schedule_reconcile: bool,
}

struct ScrollCoordinator {
    model: ViewportModel,
    layout_dirty: bool,
    pending_reconcile: bool,
    /// Set while a native `ChangeView` we initiated is in flight. While an
    /// animated move is awaiting its final `ViewChanged(is_intermediate=false)`,
    /// intermediate layout passes and flushes do not issue a second move.
    programmatic_move: Option<ProgrammaticMove>,
}

impl ScrollCoordinator {
    fn new(initial_reconcile: bool) -> Self {
        Self {
            model: ViewportModel::new(),
            layout_dirty: true,
            pending_reconcile: initial_reconcile,
            programmatic_move: None,
        }
    }

    fn on_data_updated(&mut self, old_indices: &[Option<usize>], content_changed: &[bool]) {
        let prev_span = self.model.anchor_span();
        self.model.remap(old_indices, content_changed);
        self.layout_dirty = true;
        if span_shifted(prev_span, self.model.anchor_span()) {
            self.pending_reconcile = true;
        }
    }

    fn on_scroll_signal(&mut self) -> bool {
        self.pending_reconcile = true;
        !self.layout_dirty
    }

    fn on_measure_begin(&self, offset: f32, viewport: f32) -> RealizationSet {
        self.model.realization_set(offset, viewport)
    }

    fn on_measure_end(&mut self, measured: &[(usize, f32)]) -> f32 {
        let prev_span = self.model.anchor_span();
        self.model.record_measurements(measured);
        if span_shifted(prev_span, self.model.anchor_span()) && self.programmatic_move.is_none() {
            self.pending_reconcile = true;
        }
        self.model.total_extent()
    }

    fn on_arrange_end(&mut self) -> bool {
        self.layout_dirty = false;
        self.pending_reconcile && !self.awaiting_animation_completion()
    }

    fn awaiting_animation_completion(&self) -> bool {
        self.programmatic_move.is_some_and(|m| m.animated)
    }

    fn on_view_changed(
        &mut self,
        offset: f64,
        viewport: f64,
        is_intermediate: bool,
    ) -> ViewChangedEffect {
        let was_programmatic = self.programmatic_move.is_some();
        if let Some(mv) = self.programmatic_move {
            if !is_intermediate || (!mv.animated && (offset - mv.target).abs() <= 1.0) {
                self.programmatic_move = None;
            }
        }

        if !was_programmatic {
            self.model.on_user_scroll(offset, viewport);
        }

        let ranges = self.model.realization_set(offset as f32, viewport as f32);
        let schedule_reconcile = if is_intermediate {
            false
        } else if self.model.has_active_request() {
            self.pending_reconcile = true;
            true
        } else {
            self.pending_reconcile
        };

        ViewChangedEffect {
            ranges,
            schedule_reconcile,
        }
    }

    /// Feeds the outcome of the native `ChangeViewWithOptionalAnimation` call
    /// back into the coordinator. If the view rejected the move (returned
    /// `false` or an error), no `ViewChanged` completion is owed, so clear the
    /// in-flight move and re-anchor to the live viewport offset so ordinary
    /// anchoring and future reconciliations are not suppressed.
    fn on_scroll_result(&mut self, started: bool, current_offset: f64, viewport: f64) {
        if !started {
            self.programmatic_move = None;
            self.pending_reconcile = false;
            self.model.on_user_scroll(current_offset, viewport);
        }
    }

    fn on_flush(
        &mut self,
        current_offset: f64,
        viewport: f64,
        max_offset: f64,
        new_request: Option<ScrollRequest>,
    ) -> ReconcileAction {
        if self.layout_dirty {
            return ReconcileAction::Settled;
        }
        if self.model.len() == 0 {
            self.pending_reconcile = false;
            self.programmatic_move = None;
            return ReconcileAction::Settled;
        }
        if viewport <= 0.0 {
            return ReconcileAction::Settled;
        }

        if let Some(req) = new_request {
            self.programmatic_move = None;
            self.model.set_request(req);
        } else if self.awaiting_animation_completion() {
            // An animated native `ChangeView` is still in flight; wait for its
            // final `ViewChanged(is_intermediate = false)` before reconciling.
            return ReconcileAction::Settled;
        }

        let action = self.model.reconcile(current_offset, viewport, max_offset);
        match action {
            ReconcileAction::Settled => {
                self.pending_reconcile = false;
            }
            ReconcileAction::MeasureDestination => {
                self.layout_dirty = true;
                self.pending_reconcile = true;
            }
            ReconcileAction::ScrollTo { target, animated } => {
                // Clear `pending_reconcile` once the move is issued; any
                // follow-up reconciliation waits until native `ViewChanged`
                // finishes (`!is_intermediate`).
                self.pending_reconcile = false;
                self.programmatic_move = Some(ProgrammaticMove { target, animated });
            }
        }
        action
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
    coord: RefCell<ScrollCoordinator>,
    /// Currently realized rows, keyed by item index.
    active_rows: RefCell<BTreeMap<usize, RowSlot<I>>>,
    /// Detached rows available for reuse when scrolling.
    recycle_pool: RefCell<Vec<RowSlot<I>>>,
    scroll: Option<Rc<ListScroll>>,
    reconcile_scheduled: Cell<bool>,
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
        self.reconcile_viewport();
    }

    fn reconcile_viewport(&self) {
        let (current_offset, viewport, max_offset) = self.scroll_metrics();
        let count = self.coord.borrow().model.len();
        let new_request = if count > 0 && viewport > 0.0 && !self.coord.borrow().layout_dirty {
            self.scroll
                .as_ref()
                .and_then(|scroll| scroll.take_request(count))
        } else {
            None
        };

        let action =
            self.coord
                .borrow_mut()
                .on_flush(current_offset, viewport, max_offset, new_request);

        match action {
            ReconcileAction::Settled => {}
            ReconcileAction::MeasureDestination => {
                let ranges = self
                    .coord
                    .borrow()
                    .on_measure_begin(current_offset as f32, viewport as f32);
                self.realize_set(&ranges);
                if let Some(panel) = self.panel.borrow().as_ref() {
                    super::ignore_error(panel.InvalidateMeasure());
                }
            }
            ReconcileAction::ScrollTo { target, animated } => {
                let started = PropertyValue::CreateDouble(target)
                    .and_then(|v| v.cast::<IReference<f64>>())
                    .ok()
                    .and_then(|boxed| {
                        let sv = self.scroll_viewer.borrow();
                        let sv = sv.as_ref()?;
                        let res =
                            match self.orientation {
                                ListOrientation::Vertical => sv
                                    .ChangeViewWithOptionalAnimation(None, &boxed, None, !animated),
                                ListOrientation::Horizontal => sv
                                    .ChangeViewWithOptionalAnimation(&boxed, None, None, !animated),
                            };
                        res.ok()
                    })
                    .unwrap_or(false);
                self.coord
                    .borrow_mut()
                    .on_scroll_result(started, current_offset, viewport);
            }
        }
    }

    fn on_view_changed(&self, is_intermediate: bool) {
        let (offset, viewport, _) = self.scroll_metrics();
        let effect = self
            .coord
            .borrow_mut()
            .on_view_changed(offset, viewport, is_intermediate);

        if self.realize_set(&effect.ranges) {
            if let Some(panel) = self.panel.borrow().as_ref() {
                super::ignore_error(panel.InvalidateMeasure());
            }
        } else if effect.schedule_reconcile {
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
        let (range, item_offset) = self.coord.borrow().model.visible_rows(offset, viewport);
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
            .coord
            .borrow()
            .on_measure_begin(offset as f32, viewport as f32);
        self.realize_set(&ranges);

        let mut max_cross = 0.0f32;
        let mut measured = Vec::new();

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

                let total_h = self.coord.borrow_mut().on_measure_end(&measured);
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

                let total_w = self.coord.borrow_mut().on_measure_end(&measured);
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
            let coord = self.coord.borrow();
            active
                .iter()
                .filter_map(|(&idx, slot)| {
                    let view = slot.view.as_ref()?.clone();
                    let (start, end) = coord.model.item_span(idx);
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

        let should_reconcile = self.coord.borrow_mut().on_arrange_end();
        self.report_scroll(false);
        if should_reconcile {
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
        coord: RefCell::new(ScrollCoordinator::new(has_scroll)),
        active_rows: RefCell::new(BTreeMap::new()),
        recycle_pool: RefCell::new(Vec::new()),
        scroll: scroll.clone(),
        reconcile_scheduled: Cell::new(false),
        flush_cb_id: Cell::new(None),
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
                .coord
                .borrow_mut()
                .on_data_updated(&old_indices, &content_changed);
            *panel_state.active_rows.borrow_mut() = next_active;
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
            if panel_state.coord.borrow_mut().on_scroll_signal() {
                panel_state.schedule_reconcile();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model_with(extents: Vec<Option<f32>>, estimated: f32) -> ViewportModel {
        let mut model = ViewportModel {
            extents,
            estimated,
            ..ViewportModel::new()
        };
        model.rebuild_prefix();
        model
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
    fn prefix_offsets_follow_measurements_and_remaps() {
        let mut model = model_with(vec![None, Some(10.0), Some(0.0), None], 20.0);
        model.record_measurements(&[(0, 8.0), (1, 4.0)]);
        assert_eq!(model.total_extent(), 18.0);
        assert_eq!(model.visible_rows(12.0, 3.0), (3..4, 0.0));
        model.remap(
            &[Some(3), Some(0), Some(2), Some(1)],
            &[false, true, false, false],
        );
        assert_eq!(model.total_extent(), 16.0);
        assert_eq!(model.visible_rows(7.0, 6.0), (1..4, 1.0));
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

    #[test]
    fn coordinator_waits_for_animation_completion_across_intermediate_layout_and_flush() {
        let mut coord = ScrollCoordinator::new(false);
        let viewport = 480.0;
        let row_h = 40.0;

        // Initial 2,000-row mount + first layout pass.
        let initial_indices = vec![None; 2_000];
        let unchanged = vec![false; 2_000];
        coord.on_data_updated(&initial_indices, &unchanged);
        let ranges = coord.on_measure_begin(0.0, viewport as f32);
        let measured: Vec<_> = ranges.iter().map(|i| (i, row_h)).collect();
        coord.on_measure_end(&measured);
        assert!(!coord.on_arrange_end());

        // App calls scroll_to(1000, Start, animated = true).
        assert!(coord.on_scroll_signal());
        let req = ScrollRequest {
            index: 1_000,
            align: ScrollAlign::Start,
            animated: true,
            offset: 0.0,
        };
        let max_offset = (coord.model.total_extent() as f64 - viewport).max(0.0);
        assert_eq!(
            coord.on_flush(0.0, viewport, max_offset, Some(req)),
            ReconcileAction::MeasureDestination
        );

        // Destination pre-measurement pass (keeps source rows + probes destination).
        let prep_ranges = coord.on_measure_begin(0.0, viewport as f32);
        assert!(prep_ranges.contains(0) && prep_ranges.contains(1_000));
        let measured: Vec<_> = prep_ranges.iter().map(|i| (i, row_h)).collect();
        coord.on_measure_end(&measured);
        assert!(coord.on_arrange_end());

        // Flush issues the first actual animated move to 40,000 DIP.
        let max_offset = (coord.model.total_extent() as f64 - viewport).max(0.0);
        let target = coord.model.item_span(1_000).0 as f64;
        assert_eq!(
            coord.on_flush(0.0, viewport, max_offset, None),
            ReconcileAction::ScrollTo {
                target,
                animated: true,
            }
        );

        // Intermediate ViewChanged at 20,000 DIP realizes rows 500..512 and
        // triggers a measure/arrange pass. Neither arrange nor a dispatcher
        // flush may issue a second native move while the animation is in flight.
        let mid_offset = 20_000.0;
        let mid_effect = coord.on_view_changed(mid_offset, viewport, true);
        assert!(mid_effect.ranges.contains(500) && mid_effect.ranges.contains(511));
        assert!(!mid_effect.schedule_reconcile);

        let mid_ranges = coord.on_measure_begin(mid_offset as f32, viewport as f32);
        let mid_measured: Vec<_> = mid_ranges.iter().map(|i| (i, row_h)).collect();
        coord.on_measure_end(&mid_measured);
        assert!(
            !coord.on_arrange_end(),
            "arrange during in-flight animation must not schedule a reconcile"
        );
        assert_eq!(
            coord.on_flush(mid_offset, viewport, max_offset, None),
            ReconcileAction::Settled,
            "flush during in-flight animation must not snap with a second ChangeView"
        );

        // Final ViewChanged(is_intermediate = false) arrives when animation lands.
        let final_effect = coord.on_view_changed(target, viewport, false);
        assert!(final_effect.ranges.contains(1_000));
        assert!(final_effect.schedule_reconcile);
        assert_eq!(
            coord.on_flush(target, viewport, max_offset, None),
            ReconcileAction::Settled
        );
        assert!(!coord.model.has_active_request());
    }

    #[test]
    fn coordinator_recovers_when_native_scroll_is_rejected() {
        let mut coord = ScrollCoordinator::new(false);
        let viewport = 480.0;
        let row_h = 40.0;

        let initial_indices = vec![None; 2_000];
        let unchanged = vec![false; 2_000];
        coord.on_data_updated(&initial_indices, &unchanged);
        let ranges = coord.on_measure_begin(0.0, viewport as f32);
        let measured: Vec<_> = ranges.iter().map(|i| (i, row_h)).collect();
        coord.on_measure_end(&measured);
        assert!(!coord.on_arrange_end());

        // App requests an animated scroll_to(1000).
        assert!(coord.on_scroll_signal());
        let req = ScrollRequest {
            index: 1_000,
            align: ScrollAlign::Start,
            animated: true,
            offset: 0.0,
        };
        let max_offset = (coord.model.total_extent() as f64 - viewport).max(0.0);
        assert_eq!(
            coord.on_flush(0.0, viewport, max_offset, Some(req)),
            ReconcileAction::MeasureDestination
        );

        let prep_ranges = coord.on_measure_begin(0.0, viewport as f32);
        let measured: Vec<_> = prep_ranges.iter().map(|i| (i, row_h)).collect();
        coord.on_measure_end(&measured);
        assert!(coord.on_arrange_end());

        let max_offset = (coord.model.total_extent() as f64 - viewport).max(0.0);
        let target = coord.model.item_span(1_000).0 as f64;
        assert_eq!(
            coord.on_flush(0.0, viewport, max_offset, None),
            ReconcileAction::ScrollTo {
                target,
                animated: true,
            }
        );

        // Native ChangeView rejects the move (returns false or Err) — no
        // ViewChanged callback will ever arrive.
        coord.on_scroll_result(false, 0.0, viewport);
        assert!(!coord.awaiting_animation_completion());
        assert!(!coord.model.has_active_request());

        // Ordinary user scrolling and estimate-shift anchoring must work
        // immediately without being suppressed by the rejected move.
        let user_offset = 20_000.0;
        let scroll_effect = coord.on_view_changed(user_offset, viewport, false);
        assert!(scroll_effect.ranges.contains(500));
        let user_ranges = coord.on_measure_begin(user_offset as f32, viewport as f32);
        let taller: Vec<_> = user_ranges.iter().map(|i| (i, 120.0)).collect();
        coord.on_measure_end(&taller);
        assert!(
            coord.on_arrange_end(),
            "ordinary viewport anchoring must schedule reconciliation after a rejected move"
        );
        let new_max = (coord.model.total_extent() as f64 - viewport).max(0.0);
        let expected_anchor_offset = coord.model.item_span(500).0 as f64;
        assert_eq!(
            coord.on_flush(user_offset, viewport, new_max, None),
            ReconcileAction::ScrollTo {
                target: expected_anchor_offset,
                animated: false,
            }
        );
    }

    #[test]
    fn coordinator_reconciles_remapped_anchor_after_data_prepend_with_unchanged_estimate() {
        let mut coord = ScrollCoordinator::new(false);
        let viewport = 480.0;
        let row_h = 40.0;

        // Initial 2,000 uniform 40-DIP rows.
        let initial_indices = vec![None; 2_000];
        let unchanged = vec![false; 2_000];
        coord.on_data_updated(&initial_indices, &unchanged);
        let ranges = coord.on_measure_begin(0.0, viewport as f32);
        let measured: Vec<_> = ranges.iter().map(|i| (i, row_h)).collect();
        coord.on_measure_end(&measured);
        assert!(!coord.on_arrange_end());

        // User scrolls to index 500 (20,000 DIP).
        let native_offset = 500.0 * row_h as f64;
        let effect = coord.on_view_changed(native_offset, viewport, false);
        assert!(effect.ranges.contains(500));
        let ranges = coord.on_measure_begin(native_offset as f32, viewport as f32);
        let measured: Vec<_> = ranges.iter().map(|i| (i, row_h)).collect();
        coord.on_measure_end(&measured);
        assert!(!coord.on_arrange_end());

        // Prepend 100 uniform 40-DIP rows: index 500 remaps to index 600,
        // while the row-size estimate stays 40.0 DIP.
        let mut prepend_indices = vec![None; 100];
        prepend_indices.extend((0..2_000).map(Some));
        let prepend_changed = vec![false; 2_100];
        coord.on_data_updated(&prepend_indices, &prepend_changed);

        // Next measure & arrange run at the unchanged native offset (20,000 DIP),
        // realizing 596..616 around the remapped anchor (index 600).
        let ranges = coord.on_measure_begin(native_offset as f32, viewport as f32);
        assert!(ranges.contains(600));
        let measured: Vec<_> = ranges.iter().map(|i| (i, row_h)).collect();
        coord.on_measure_end(&measured);
        assert!(
            coord.on_arrange_end(),
            "arrange must schedule reconciliation when the remapped anchor's coordinate shifted"
        );

        let max_offset = (coord.model.total_extent() as f64 - viewport).max(0.0);
        assert_eq!(
            coord.on_flush(native_offset, viewport, max_offset, None),
            ReconcileAction::ScrollTo {
                target: 600.0 * row_h as f64,
                animated: false,
            }
        );
    }
}
