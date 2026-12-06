use reactive_core::{ReadStoredSignal, SetupContext, Signal, StoredSignal};
use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

/// Where to place an item within the viewport, subject to the list's bounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollAlign {
    Start,
    Center,
    End,
}

#[cfg(any(
    feature = "appkit",
    feature = "gtk",
    feature = "uikit",
    feature = "winui"
))]
impl ScrollAlign {
    pub(crate) fn leading_space(self, viewport: f64, item: f64) -> f64 {
        match self {
            Self::Start => 0.0,
            Self::Center => (viewport - item) / 2.0,
            Self::End => viewport - item,
        }
    }
}

/// App-owned scroll state for a single List or LazyList. Keep it outside the
/// list's component to restore the last position when the list is recreated.
/// LazyList indices refer to the flattened list, including headers and footers.
#[derive(Clone)]
pub struct ListState(Rc<State>);

struct State {
    visible_range: StoredSignal<Range<usize>>,
    first_visible: StoredSignal<usize>,
    offset: Cell<f32>,
    offset_changed: StoredSignal<()>,
    is_scrolling: StoredSignal<bool>,
    can_scroll_back: StoredSignal<bool>,
    can_scroll_forward: StoredSignal<bool>,
    offset_wanted: Cell<bool>,
    position: Cell<Option<(usize, f32)>>,
    request: Cell<Option<ScrollRequest>>,
    requested: StoredSignal<()>,
    bound: Cell<bool>,
}

#[derive(Clone, Copy)]
pub(crate) struct ScrollRequest {
    pub index: usize,
    pub align: ScrollAlign,
    pub animated: bool,
    /// Offset into the first item when restoring a previous position.
    pub offset: f32,
}

impl ListState {
    pub fn new(ctx: &SetupContext) -> Self {
        Self(Rc::new(State {
            visible_range: ctx.create_signal(0..0),
            first_visible: ctx.create_signal(0),
            offset: Cell::new(0.0),
            offset_changed: ctx.create_signal(()),
            is_scrolling: ctx.create_signal(false),
            can_scroll_back: ctx.create_signal(false),
            can_scroll_forward: ctx.create_signal(false),
            offset_wanted: Cell::new(false),
            position: Cell::new(None),
            request: Cell::new(None),
            requested: ctx.create_signal(()),
            bound: Cell::new(false),
        }))
    }

    pub fn first_visible(&self) -> ReadStoredSignal<usize> {
        self.0.first_visible.clone().read_only()
    }

    /// Distance scrolled into the first visible item, in platform layout units.
    pub fn scroll_offset(&self) -> impl Signal<Value = f32> + Clone + 'static {
        let state = self.clone();
        move || {
            state.0.offset_wanted.set(true);
            // The native snapshot is kept even before the signal has readers.
            state.0.offset_changed.read();
            state.0.offset.get()
        }
    }

    pub fn visible_range(&self) -> ReadStoredSignal<Range<usize>> {
        self.0.visible_range.clone().read_only()
    }

    pub fn is_scrolling(&self) -> ReadStoredSignal<bool> {
        self.0.is_scrolling.clone().read_only()
    }

    pub fn can_scroll_back(&self) -> ReadStoredSignal<bool> {
        self.0.can_scroll_back.clone().read_only()
    }

    pub fn can_scroll_forward(&self) -> ReadStoredSignal<bool> {
        self.0.can_scroll_forward.clone().read_only()
    }

    /// Queues the latest request until a bound list has items and a viewport.
    /// An index beyond the end is clamped to the last item.
    pub fn scroll_to(&self, index: usize, align: ScrollAlign, animated: bool) {
        self.0.request.set(Some(ScrollRequest {
            index,
            align,
            animated,
            offset: 0.0,
        }));
        self.0.requested.update(());
    }

    pub(crate) fn bind(self, ctx: &SetupContext) -> Option<Rc<ListScroll>> {
        if self.0.bound.replace(true) {
            tracing::warn!("ListState is already bound to a list");
            return None;
        }
        let binding = Rc::new(ListScroll {
            restore: Cell::new(self.0.position.get()),
            state: self,
            active: Cell::new(true),
        });
        ctx.on_cleanup({
            let binding = binding.clone();
            move || {
                binding.active.set(false);
                binding.state.0.bound.set(false);
                binding.state.0.is_scrolling.update_if_changes(false);
            }
        });
        Some(binding)
    }
}

/// One binding to a native view. Late callbacks become inert after cleanup.
pub(crate) struct ListScroll {
    state: ListState,
    restore: Cell<Option<(usize, f32)>>,
    active: Cell<bool>,
}

impl ListScroll {
    #[cfg(any(
        test,
        feature = "android",
        feature = "appkit",
        feature = "gtk",
        feature = "uikit",
        feature = "winui"
    ))]
    pub fn watch(&self) {
        self.state.0.requested.read();
    }

    pub fn active(&self) -> bool {
        self.active.get()
    }

    pub fn take_request(&self, count: usize) -> Option<ScrollRequest> {
        if !self.active() || count == 0 {
            return None;
        }
        let restore = self.restore.take();
        let mut request = self.state.0.request.take().or_else(|| {
            restore.map(|(index, offset)| ScrollRequest {
                index,
                align: ScrollAlign::Start,
                animated: false,
                offset,
            })
        })?;
        request.index = request.index.min(count - 1);
        Some(request)
    }

    pub fn report(
        &self,
        range: Range<usize>,
        offset: f32,
        scrolling: bool,
        back: bool,
        forward: bool,
    ) {
        if !self.active() {
            return;
        }
        let state = &self.state.0;
        if !range.is_empty() {
            state.position.set(Some((range.start, offset)));
        }
        let offset = if range.is_empty() { 0.0 } else { offset };
        if state.offset.replace(offset) != offset && state.offset_wanted.get() {
            state.offset_changed.update(());
        }
        state.first_visible.update_if_changes(range.start);
        state.visible_range.update_if_changes(range);
        state.is_scrolling.update_if_changes(scrolling);
        state.can_scroll_back.update_if_changes(back);
        state.can_scroll_forward.update_if_changes(forward);
    }
}

/// Accumulates the visible indices and the leading item's offset from native
/// row geometry. Native APIs can return rows in an arbitrary order.
#[cfg(any(
    feature = "appkit",
    feature = "gtk",
    feature = "uikit",
    feature = "winui"
))]
#[derive(Default)]
pub(crate) struct VisibleRows {
    first: Option<usize>,
    last: usize,
    offset: f32,
}

#[cfg(any(
    feature = "appkit",
    feature = "gtk",
    feature = "uikit",
    feature = "winui"
))]
impl VisibleRows {
    pub fn add(&mut self, index: usize, start: f64, end: f64, leading: f64, trailing: f64) {
        if end <= leading || start >= trailing || start >= end {
            return;
        }
        self.last = self.last.max(index);
        if self.first.is_none_or(|first| index < first) {
            self.first = Some(index);
            self.offset = (leading - start).max(0.0) as f32;
        }
    }

    pub fn finish(self) -> (Range<usize>, f32) {
        (
            self.first.map_or(0..0, |first| first..self.last + 1),
            self.offset,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use reactive_core::ReactiveScope;
    use std::cell::RefCell;
    use std::task::{Context, Waker};

    #[test]
    fn late_offset_reader_sees_current_position_and_subsequent_zero() {
        let scope = ReactiveScope::new();
        let ctx = SetupContext::new_root(&scope);
        let state = ListState::new(&ctx);
        let list = state.clone().bind(&ctx).unwrap();
        list.report(3..7, 16.0, false, true, true);

        let seen = Rc::new(RefCell::new(Vec::new()));
        ctx.create_effect({
            let offset = state.scroll_offset();
            let seen = seen.clone();
            move |_, _: Option<()>| seen.borrow_mut().push(offset.read())
        });
        list.report(3..7, 0.0, false, true, true);
        scope.tick(&mut Context::from_waker(Waker::noop()));
        assert_eq!(*seen.borrow(), [16.0, 0.0]);
    }

    #[test]
    fn requests_wait_for_items_and_restore_survives_unbinding() {
        let scope = ReactiveScope::new();
        let ctx = SetupContext::new_root(&scope);
        let state = ListState::new(&ctx);
        state.scroll_to(50, ScrollAlign::End, true);
        let (list_id, list) =
            scope.setup_child(ctx.component_id(), |ctx| state.clone().bind(ctx).unwrap());
        assert!(list.take_request(0).is_none());
        assert!(state.clone().bind(&ctx).is_none());

        let request = list.take_request(12).unwrap();
        assert_eq!(
            (request.index, request.align, request.animated),
            (11, ScrollAlign::End, true)
        );
        assert!(list.take_request(12).is_none());
        ctx.create_effect({
            let list = list.clone();
            move |_, _: Option<()>| list.watch()
        });
        state.scroll_to(50, ScrollAlign::End, true);
        assert_eq!(list.take_request(12).unwrap().index, 11);

        list.report(4..8, 12.0, true, true, true);
        scope.dispose_component(list_id);
        assert!(!state.is_scrolling().read());
        list.report(0..3, 0.0, false, false, true);
        let new_list = state.clone().bind(&ctx).unwrap();
        let restore = new_list.take_request(12).unwrap();
        assert_eq!((restore.index, restore.offset), (4, 12.0));
        assert!(!restore.animated);
    }
}
