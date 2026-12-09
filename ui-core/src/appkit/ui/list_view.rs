//! `List` on AppKit: an `NSCollectionView` with a one-item-wide compositional
//! layout, vertical or horizontal, in an `NSScrollView`. It follows the UIKit
//! backend (`uikit/ui/list.rs`) closely.
//!
//! Each item's view owns a [`ListRow`]. An item's first use sets its row up; a
//! reused item hands the row its new item and ticks at once, so it never shows
//! the old item. Items size themselves: `preferredLayoutAttributesFittingAttributes:`
//! measures the row's Flex at the width (or, horizontally, the height) the
//! layout gives it, so text in a row wraps. A row whose content changes size
//! reaches its item view through `invalidate_layout`; unlike UIKit, AppKit
//! doesn't re-query self-sizing items on its own, so the item view invalidates
//! the collection view's layout itself when its row no longer fits.
//!
//! List changes go through the shared diff into `performBatchUpdates:` on the
//! collection view, using its animator for edits within the list. The
//! items of entries that stay are kept. Content changes reach visible rows
//! through their signals.

use super::VIEW_REGISTRY_KEY;
use super::flex::{Flex, measure_view};
use crate::apple::app_loop::{TICK_WAKER, after_native_callback, tick_now};
use crate::widgets::list_state::{ListScroll, ScrollRequest, VisibleRows};
use crate::widgets::{
    self, DiffOp, ListComparator, ListData, ListItems, ListOrientation, ListRow, ListState,
    Modifier, NativeView, RowFactory, WithModifier, diff, row_content, row_factory,
};
use block2::RcBlock;
use objc2::rc::{Retained, Weak};
use objc2::runtime::{Bool, ProtocolObject};
use objc2::{ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSCollectionLayoutDimension, NSCollectionLayoutGroup, NSCollectionLayoutItem,
    NSCollectionLayoutSection, NSCollectionLayoutSize, NSCollectionView,
    NSCollectionViewCompositionalLayout, NSCollectionViewCompositionalLayoutConfiguration,
    NSCollectionViewDataSource, NSCollectionViewItem, NSCollectionViewLayoutAttributes,
    NSCollectionViewScrollDirection, NSCollectionViewScrollPosition, NSColor,
    NSIndexPathNSCollectionViewAdditions, NSScrollView, NSScrollViewDidEndLiveScrollNotification,
    NSScrollViewWillStartLiveScrollNotification, NSView, NSViewBoundsDidChangeNotification,
    NSViewFrameDidChangeNotification,
};
use objc2_foundation::{
    NSArray, NSIndexPath, NSInteger, NSNotification, NSNotificationCenter, NSObject,
    NSObjectProtocol, NSPoint, NSRect, NSSet, NSSize, NSString, NSTimer,
};
use reactive_core::{
    Component, ComponentId, ReadStoredSignal, SetupContext, Signal, WeakReactiveScope,
};
use std::any::Any;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::task::Waker;
use std::time::Instant;
use taffy::{AvailableSpace, Size};

const ITEM_IDENTIFIER: &str = "ReactiveListItem";

/// A first guess at a row's extent along the scroll axis, before it measures.
const ESTIMATED_EXTENT: f64 = 44.0;

// ---------------------------------------------------------------------------
// ReactiveListItemView: the item's view, which owns its row
// ---------------------------------------------------------------------------

#[derive(Default)]
struct ItemViewIvars {
    item: Weak<ReactiveListItem>,
    /// A `ListRow<Retained<NSView>, I>`; dropped, and so disposed, with the view.
    row: RefCell<Option<Box<dyn Any>>>,
    /// The row's view, the only subview.
    view: RefCell<Option<Retained<NSView>>>,
    horizontal: Cell<bool>,
}

define_class!(
    // SAFETY: NSView has no subclassing requirements and this class does not
    // implement Drop.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "ReactiveListItemView"]
    #[ivars = ItemViewIvars]
    struct ReactiveListItemView;

    unsafe impl NSObjectProtocol for ReactiveListItemView {}

    impl ReactiveListItemView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(layout))]
        fn layout(&self) {
            unsafe {
                let _: () = msg_send![super(self), layout];
            }
            if let Some(view) = self.ivars().view.borrow().as_ref() {
                view.setFrame(self.bounds());
            }
        }

        /// `invalidate_layout` ends here when the row's content changes size.
        #[unsafe(method(invalidateIntrinsicContentSize))]
        fn invalidate_intrinsic_content_size(&self) {
            unsafe {
                let _: () = msg_send![super(self), invalidateIntrinsicContentSize];
            }
            self.resize_if_needed();
        }
    }
);

impl ReactiveListItemView {
    fn new(item: &ReactiveListItem) -> Retained<Self> {
        let this = Self::alloc(item.mtm()).set_ivars(ItemViewIvars {
            item: Weak::new(item),
            ..Default::default()
        });
        unsafe { msg_send![super(this), init] }
    }

    /// The row's size with its cross-axis extent fixed to `proposed`'s.
    fn fitting_size(&self, proposed: NSSize) -> Option<NSSize> {
        let view = self.ivars().view.borrow().clone()?;
        let size = if self.ivars().horizontal.get() {
            let height = proposed.height as f32;
            let measured = measure_view(
                &view,
                Size {
                    width: None,
                    height: Some(height),
                },
                Size {
                    width: AvailableSpace::MaxContent,
                    height: AvailableSpace::Definite(height),
                },
            );
            NSSize::new(measured.width.ceil() as f64, proposed.height)
        } else {
            let width = proposed.width as f32;
            let measured = measure_view(
                &view,
                Size {
                    width: Some(width),
                    height: None,
                },
                Size {
                    width: AvailableSpace::Definite(width),
                    height: AvailableSpace::MaxContent,
                },
            );
            NSSize::new(proposed.width, measured.height.ceil() as f64)
        };
        Some(size)
    }

    /// Asks the collection view to lay out again if the row no longer fits
    /// this view, which happens when its content changes size.
    fn resize_if_needed(&self) {
        let size = self.frame().size;
        let Some(fitting) = self.fitting_size(size) else {
            return;
        };
        if fitting == size {
            return;
        }
        if let Some(item) = self.ivars().item.load()
            && let Some(collection) = item.collectionView()
            && let Some(path) = collection.indexPathForItem(&item)
        {
            resize_item(&collection, &path, self.frame(), fitting);
        }
    }

    /// Puts the row in this view.
    fn set_row<I: 'static>(&self, row: ListRow<Retained<NSView>, I>) {
        if let Some(view) = row.view() {
            // The row's Flex turns this off; its frame is set by `layout`.
            view.setTranslatesAutoresizingMaskIntoConstraints(true);
            view.setFrame(self.bounds());
            self.addSubview(&view);
            self.ivars().view.replace(Some(view));
        }
        self.ivars().row.replace(Some(Box::new(row)));
    }

    /// Runs `f` on the view's row; `false` if it has none yet.
    fn with_row<I: 'static>(&self, f: impl FnOnce(&ListRow<Retained<NSView>, I>)) -> bool {
        let row = self.ivars().row.borrow();
        match row.as_ref().and_then(|row| row.downcast_ref()) {
            Some(row) => {
                f(row);
                true
            }
            None => false,
        }
    }
}

// ---------------------------------------------------------------------------
// ReactiveListItem: the collection view item, a thin view controller
// ---------------------------------------------------------------------------

define_class!(
    // SAFETY: NSCollectionViewItem has no subclassing requirements and this
    // class does not implement Drop.
    #[unsafe(super(NSCollectionViewItem))]
    #[thread_kind = MainThreadOnly]
    #[name = "ReactiveListItem"]
    struct ReactiveListItem;

    unsafe impl NSObjectProtocol for ReactiveListItem {}

    impl ReactiveListItem {
        #[unsafe(method(loadView))]
        fn load_view(&self) {
            self.setView(&ReactiveListItemView::new(self));
        }

        /// Overrides `NSCollectionViewElement`'s method, which
        /// NSCollectionViewItem implements.
        #[unsafe(method_id(preferredLayoutAttributesFittingAttributes:))]
        fn preferred_layout_attributes(
            &self,
            attributes: &NSCollectionViewLayoutAttributes,
        ) -> Retained<NSCollectionViewLayoutAttributes> {
            let attributes: Retained<NSCollectionViewLayoutAttributes> =
                unsafe { msg_send![attributes, copy] };
            if let Some(size) = self
                .item_view()
                .and_then(|view| view.fitting_size(attributes.size()))
            {
                attributes.setSize(size);
            }
            attributes
        }
    }
);

impl ReactiveListItem {
    fn item_view(&self) -> Option<Retained<ReactiveListItemView>> {
        self.view().downcast::<ReactiveListItemView>().ok()
    }
}

// ---------------------------------------------------------------------------
// ReactiveListDataSource
// ---------------------------------------------------------------------------

struct DataSourceIvars {
    item_count: Box<dyn Fn() -> usize>,
    configure_item: Box<dyn Fn(&ReactiveListItemView, usize)>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ReactiveListDataSource"]
    #[ivars = DataSourceIvars]
    struct ReactiveListDataSource;

    unsafe impl NSObjectProtocol for ReactiveListDataSource {}

    unsafe impl NSCollectionViewDataSource for ReactiveListDataSource {
        #[unsafe(method(collectionView:numberOfItemsInSection:))]
        fn number_of_items(&self, _view: &NSCollectionView, _section: NSInteger) -> NSInteger {
            (self.ivars().item_count)() as NSInteger
        }

        #[unsafe(method_id(collectionView:itemForRepresentedObjectAtIndexPath:))]
        fn item_for_index_path(
            &self,
            view: &NSCollectionView,
            index_path: &NSIndexPath,
        ) -> Retained<NSCollectionViewItem> {
            let item = view.makeItemWithIdentifier_forIndexPath(
                &NSString::from_str(ITEM_IDENTIFIER),
                index_path,
            );
            if let Some(view) = item
                .downcast_ref::<ReactiveListItem>()
                .and_then(|item| item.item_view())
            {
                (self.ivars().configure_item)(&view, index_path.item() as usize);
            }
            item
        }
    }
);

impl ReactiveListDataSource {
    fn new(mtm: MainThreadMarker, ivars: DataSourceIvars) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(ivars);
        unsafe { msg_send![super(this), init] }
    }
}

// ---------------------------------------------------------------------------
// ListView
// ---------------------------------------------------------------------------

type SetupFn = Box<dyn FnOnce(ListOrientation, Modifier, Option<ListState>, &mut SetupContext)>;

pub struct ListView {
    orientation: ListOrientation,
    modifier: Modifier,
    state: Option<ListState>,
    setup_fn: SetupFn,
}

impl Component for ListView {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        (self.setup_fn)(self.orientation, self.modifier, self.state, ctx);
    }
}

impl WithModifier for ListView {
    fn modifier(mut self, modifier: Modifier) -> Self {
        self.modifier = modifier;
        self
    }
}

impl widgets::List for ListView {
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
            orientation: ListOrientation::Vertical,
            modifier: Modifier::default(),
            state: None,
            setup_fn: Box::new(move |orientation, modifier, state, ctx| {
                setup_list(
                    ctx,
                    orientation,
                    modifier,
                    state,
                    list_data,
                    factory,
                    Rc::new(list_comparator),
                );
            }),
        }
    }

    fn state(mut self, state: ListState) -> Self {
        self.state = Some(state);
        self
    }

    fn orientation(mut self, orientation: ListOrientation) -> Self {
        self.orientation = orientation;
        self
    }
}

/// One item per line along the scroll axis, filling the cross axis, with an
/// estimated extent the items then correct.
fn new_layout(
    mtm: MainThreadMarker,
    horizontal: bool,
) -> Retained<NSCollectionViewCompositionalLayout> {
    let (width, height) = if horizontal {
        (
            NSCollectionLayoutDimension::estimatedDimension(ESTIMATED_EXTENT, mtm),
            NSCollectionLayoutDimension::fractionalHeightDimension(1.0, mtm),
        )
    } else {
        (
            NSCollectionLayoutDimension::fractionalWidthDimension(1.0, mtm),
            NSCollectionLayoutDimension::estimatedDimension(ESTIMATED_EXTENT, mtm),
        )
    };
    let size = NSCollectionLayoutSize::sizeWithWidthDimension_heightDimension(&width, &height);
    let item = NSCollectionLayoutItem::itemWithLayoutSize(&size);
    let subitems = NSArray::from_retained_slice(&[item]);
    let group = if horizontal {
        NSCollectionLayoutGroup::verticalGroupWithLayoutSize_subitems(&size, &subitems)
    } else {
        NSCollectionLayoutGroup::horizontalGroupWithLayoutSize_subitems(&size, &subitems)
    };
    let section = NSCollectionLayoutSection::sectionWithGroup(&group);

    let configuration = NSCollectionViewCompositionalLayoutConfiguration::new(mtm);
    configuration.setScrollDirection(if horizontal {
        NSCollectionViewScrollDirection::Horizontal
    } else {
        NSCollectionViewScrollDirection::Vertical
    });
    NSCollectionViewCompositionalLayout::initWithSection_configuration(
        NSCollectionViewCompositionalLayout::alloc(mtm),
        &section,
        &configuration,
    )
}

/// Runs AppKit's self-sizing for each visible item whose row doesn't fit it,
/// as the collection view does for the items it sizes itself: the item's
/// preferred attributes go back to the layout as an invalidation.
fn resize_visible_items(collection_view: &NSCollectionView) {
    for item in collection_view.visibleItems() {
        let (Some(list_item), Some(path)) = (
            item.downcast_ref::<ReactiveListItem>(),
            collection_view.indexPathForItem(&item),
        ) else {
            continue;
        };
        let Some(view) = list_item.item_view() else {
            continue;
        };
        let frame = view.frame();
        if let Some(size) = view.fitting_size(frame.size)
            && size != frame.size
        {
            resize_item(collection_view, &path, frame, size);
        }
    }
}

fn resize_item(
    collection_view: &NSCollectionView,
    path: &NSIndexPath,
    frame: NSRect,
    size: NSSize,
) {
    let Some(layout) = collection_view.collectionViewLayout() else {
        return;
    };
    let Some(original) = layout.layoutAttributesForItemAtIndexPath(path) else {
        return;
    };
    original.setFrame(frame);
    let preferred: Retained<NSCollectionViewLayoutAttributes> =
        unsafe { msg_send![&*original, copy] };
    preferred.setSize(size);
    if layout.shouldInvalidateLayoutForPreferredLayoutAttributes_withOriginalAttributes(
        &preferred, &original,
    ) {
        let context = layout
            .invalidationContextForPreferredLayoutAttributes_withOriginalAttributes(
                &preferred, &original,
            );
        layout.invalidateLayoutWithContext(&context);
    }
}

fn index_path(index: usize) -> Retained<NSIndexPath> {
    NSIndexPath::indexPathForItem_inSection(index as NSInteger, 0)
}

fn index_paths(indices: impl IntoIterator<Item = usize>) -> Retained<NSSet<NSIndexPath>> {
    let paths: Vec<_> = indices.into_iter().map(index_path).collect();
    NSSet::from_retained_slice(&paths)
}

define_class!(
    #[unsafe(super(NSScrollView))]
    #[thread_kind = MainThreadOnly]
    #[name = "ReactiveListScrollView"]
    #[ivars = RefCell<Option<Rc<dyn Fn()>>>]
    struct ReactiveListScrollView;

    impl ReactiveListScrollView {
        #[unsafe(method(layout))]
        fn layout(&self) {
            unsafe { msg_send![super(self), layout] }
            self.schedule_scroll();
        }

        #[unsafe(method(viewDidMoveToWindow))]
        fn moved_to_window(&self) {
            unsafe { msg_send![super(self), viewDidMoveToWindow] }
            self.schedule_scroll();
        }
    }
);

impl ReactiveListScrollView {
    fn schedule_scroll(&self) {
        if let Some(schedule) = &*self.ivars().borrow() {
            schedule();
        }
    }
}

fn attach_scroll(
    ctx: &SetupContext,
    scroll: &ReactiveListScrollView,
    view: &NSCollectionView,
    state: Rc<ListScroll>,
    horizontal: bool,
    mtm: MainThreadMarker,
) {
    let live = Rc::new(Cell::new(false));
    let correction = RefCell::new(None);
    let schedule = after_native_callback(mtm, {
        let view = Weak::new(view);
        let state = state.clone();
        let live = live.clone();
        let scroll = Weak::new(scroll);
        move || {
            if let (Some(view), Some(scroll)) =
                (view.load().filter(|_| state.active()), scroll.load())
            {
                update_scroll(&scroll, &view, &state, horizontal, live.get(), &correction);
            }
        }
    });
    *scroll.ivars().borrow_mut() = Some(schedule.clone());

    let clip = scroll.contentView();
    clip.setPostsBoundsChangedNotifications(true);
    view.setPostsFrameChangedNotifications(true);
    let center = NSNotificationCenter::defaultCenter();
    let mut observers = Vec::new();
    // These view notifications are posted on the main thread. The observers
    // are scoped to this view and removed before the component is released.
    unsafe {
        for (name, object, live_value) in [
            (
                NSViewBoundsDidChangeNotification,
                clip.as_ref() as &objc2::runtime::AnyObject,
                None,
            ),
            (NSViewFrameDidChangeNotification, view.as_ref(), None),
            (
                NSScrollViewWillStartLiveScrollNotification,
                scroll.as_ref(),
                Some(true),
            ),
            (
                NSScrollViewDidEndLiveScrollNotification,
                scroll.as_ref(),
                Some(false),
            ),
        ] {
            let schedule = schedule.clone();
            let live = live.clone();
            let block = RcBlock::new(move |_: std::ptr::NonNull<NSNotification>| {
                if let Some(value) = live_value {
                    live.set(value);
                }
                schedule();
            });
            observers.push(center.addObserverForName_object_queue_usingBlock(
                Some(name),
                Some(object),
                None,
                &block,
            ));
        }
    }
    ctx.on_cleanup(move || {
        for observer in observers {
            unsafe { center.removeObserver(observer.as_ref()) };
        }
    });
    ctx.create_effect(move |_, _: Option<()>| {
        state.watch();
        schedule();
    });
}

struct ScrollCorrection {
    request: ScrollRequest,
    ready: Cell<bool>,
    attempts: Cell<u8>,
}

fn animate_clip(
    scroll: &ReactiveListScrollView,
    correction: &Rc<ScrollCorrection>,
    from: NSPoint,
    to: NSPoint,
) {
    let correction = Rc::downgrade(correction);
    let scroll = Weak::new(scroll);
    let start = Instant::now();
    let tick = RcBlock::new(move |timer: std::ptr::NonNull<NSTimer>| {
        let timer = unsafe { timer.as_ref() };
        let (Some(correction), Some(scroll)) = (correction.upgrade(), scroll.load()) else {
            timer.invalidate();
            return;
        };
        let progress = (start.elapsed().as_secs_f64() / 0.24).min(1.0);
        let eased = 1.0 - (1.0 - progress).powi(3);
        let clip = scroll.contentView();
        clip.scrollToPoint(NSPoint::new(
            from.x + (to.x - from.x) * eased,
            from.y + (to.y - from.y) * eased,
        ));
        scroll.reflectScrolledClipView(&clip);
        if progress == 1.0 {
            timer.invalidate();
            correction.ready.set(true);
            scroll.schedule_scroll();
        }
    });
    // This timer is created on the main run loop and invokes the block there.
    unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(1.0 / 60.0, true, &tick) };
}

fn update_scroll(
    scroll: &ReactiveListScrollView,
    view: &NSCollectionView,
    state: &ListScroll,
    horizontal: bool,
    live: bool,
    pending: &RefCell<Option<Rc<ScrollCorrection>>>,
) {
    let viewport = view.visibleRect();
    if view.window().is_none() || viewport.size.width <= 0.0 || viewport.size.height <= 0.0 {
        return;
    }
    let axis = |rect: NSRect| {
        if horizontal {
            (rect.origin.x, rect.size.width)
        } else {
            (rect.origin.y, rect.size.height)
        }
    };
    let count = view.numberOfItemsInSection(0) as usize;
    let correction = pending.borrow().clone();
    if let Some(request) = state.take_request(count) {
        let paths = index_paths([request.index]);
        let align = match (horizontal, request.align) {
            (false, widgets::ScrollAlign::Start) => NSCollectionViewScrollPosition::Top,
            (false, widgets::ScrollAlign::Center) => {
                NSCollectionViewScrollPosition::CenteredVertically
            }
            (false, widgets::ScrollAlign::End) => NSCollectionViewScrollPosition::Bottom,
            (true, widgets::ScrollAlign::Start) => NSCollectionViewScrollPosition::Left,
            (true, widgets::ScrollAlign::Center) => {
                NSCollectionViewScrollPosition::CenteredHorizontally
            }
            (true, widgets::ScrollAlign::End) => NSCollectionViewScrollPosition::Right,
        };
        let clip = scroll.contentView();
        let (leading, extent) = axis(viewport);
        let destination = if request.animated {
            view.layoutAttributesForItemAtIndexPath(&index_path(request.index))
                .map(|attrs| {
                    let (start, size) = axis(attrs.frame());
                    let delta = start - request.align.leading_space(extent, size) - leading;
                    let mut bounds = clip.bounds();
                    if horizontal {
                        bounds.origin.x += delta;
                    } else {
                        bounds.origin.y += delta;
                    }
                    clip.constrainBoundsRect(bounds).origin
                })
        } else {
            None
        };
        let from = clip.bounds().origin;
        let animation = destination.filter(|to| {
            let distance = if horizontal {
                to.x - from.x
            } else {
                to.y - from.y
            };
            distance.abs() > 0.5
        });
        let correction = Rc::new(ScrollCorrection {
            request,
            ready: Cell::new(animation.is_none()),
            attempts: Cell::new(0),
        });
        pending.replace(Some(correction.clone()));
        if let Some(to) = animation {
            animate_clip(scroll, &correction, from, to);
        } else {
            if destination.is_none() {
                view.scrollToItemsAtIndexPaths_scrollPosition(&paths, align);
            }
            scroll.schedule_scroll();
        }
    } else if live || count == 0 {
        pending.take();
    } else if let Some(correction) = correction.filter(|correction| correction.ready.get()) {
        // A destination reached with estimated item sizes can shift when its
        // rows get measured. Align to the final item frame and apply the
        // saved intra-item offset on a restore.
        view.layoutSubtreeIfNeeded();
        resize_visible_items(view);
        view.layoutSubtreeIfNeeded();
        let viewport = view.visibleRect();
        let (leading, extent) = axis(viewport);
        let (minimum, content) = axis(view.bounds());
        let maximum = (minimum + content - extent).max(minimum);
        let request = correction.request;
        // Recheck the count after layout. Data can change between the original
        // request and correction, and laying out rows can run a reactive tick.
        let count = view.numberOfItemsInSection(0) as usize;
        let target = count
            .checked_sub(1)
            .and_then(|last| {
                view.layoutAttributesForItemAtIndexPath(&index_path(request.index.min(last)))
            })
            .map(|attrs| {
                let (start, size) = axis(attrs.frame());
                (start + f64::from(request.offset) - request.align.leading_space(extent, size))
                    .clamp(minimum, maximum)
            });
        if let Some(target) = target.filter(|target| (target - leading).abs() > 0.25) {
            let mut point = viewport.origin;
            if horizontal {
                point.x = target;
            } else {
                point.y = target;
            }
            view.scrollPoint(point);
            correction.attempts.set(correction.attempts.get() + 1);
            if correction.attempts.get() < 3 {
                scroll.schedule_scroll();
            } else {
                pending.take();
            }
        } else {
            pending.take();
        }
    }

    let (leading, extent) = axis(view.visibleRect());
    let trailing = leading + extent;
    let (content_start, content_size) = axis(view.bounds());
    let mut rows = VisibleRows::default();
    let count = view.numberOfItemsInSection(0) as usize;
    for path in view.indexPathsForVisibleItems() {
        let index = path.item() as usize;
        if index < count
            && let Some(attrs) = view.layoutAttributesForItemAtIndexPath(&path)
        {
            let (start, size) = axis(attrs.frame());
            rows.add(index, start, start + size, leading, trailing);
        }
    }
    let (range, offset) = rows.finish();
    state.report(
        range,
        offset,
        live || pending
            .borrow()
            .as_ref()
            .is_some_and(|correction| !correction.ready.get()),
        leading > content_start + 0.5,
        trailing < content_start + content_size - 0.5,
    );
}

fn setup_list<I, L, Comp>(
    ctx: &mut SetupContext,
    orientation: ListOrientation,
    modifier: Modifier,
    state: Option<ListState>,
    list_data: impl Signal<Value = L> + 'static,
    factory: RowFactory<I>,
    comparator: Rc<Comp>,
) where
    I: Clone + 'static,
    L: ListData<I> + 'static,
    Comp: ListComparator<I> + 'static,
{
    let mtm = MainThreadMarker::new().expect("List must be set up on the main thread");
    let horizontal = orientation == ListOrientation::Horizontal;
    let waker = ctx
        .use_context(&TICK_WAKER)
        .expect("List must be set up under an AppKit app")
        .read();

    let collection_view = NSCollectionView::new(mtm);
    collection_view.setCollectionViewLayout(Some(&new_layout(mtm, horizontal)));
    collection_view.setBackgroundColors(Some(&NSArray::from_retained_slice(&[
        NSColor::clearColor(),
    ])));
    // SAFETY: ReactiveListItem is an NSCollectionViewItem subclass.
    unsafe {
        collection_view.registerClass_forItemWithIdentifier(
            Some(ReactiveListItem::class()),
            &NSString::from_str(ITEM_IDENTIFIER),
        );
    }

    // The items the collection view shows: written by the effect below and
    // read by the data source, which AppKit calls outside of any effect.
    let items: Rc<RefCell<ListItems<I>>> = Default::default();
    // Set while the data source ticks, so the list's update waits.
    let in_callback = Rc::new(Cell::new(false));

    let data_source = ReactiveListDataSource::new(
        mtm,
        DataSourceIvars {
            item_count: {
                let items = items.clone();
                Box::new(move || items.borrow().len())
            },
            configure_item: Box::new(configure_item(
                ctx.scope().downgrade(),
                ctx.component_id(),
                waker,
                horizontal,
                items.clone(),
                factory,
                comparator.clone(),
                in_callback.clone(),
            )),
        },
    );
    // The collection view holds its data source weakly: the cleanup below
    // keeps it alive with the component and detaches it before it goes.
    collection_view.setDataSource(Some(ProtocolObject::from_ref(&*data_source)));

    // Bumped to run the update again when it had to wait.
    let retry = ctx.create_signal(());
    ctx.create_effect({
        let collection_view = collection_view.clone();
        move |_, _: Option<()>| {
            retry.read();
            let data = list_data.read();
            if in_callback.get() {
                // The data source ticked: changing the collection view now
                // would reenter AppKit. Try again on the next tick.
                retry.update(());
                return;
            }
            update(
                &collection_view,
                &items,
                ListItems::new(data),
                comparator.as_ref(),
            );
        }
    });

    ctx.on_cleanup({
        let collection_view = collection_view.clone();
        move || {
            collection_view.setDataSource(None);
            drop(data_source);
        }
    });

    let scroll = ReactiveListScrollView::alloc(mtm).set_ivars(RefCell::new(None));
    let scroll: Retained<ReactiveListScrollView> = unsafe { msg_send![super(scroll), init] };
    scroll.setDocumentView(Some(&collection_view));
    scroll.setDrawsBackground(false);
    scroll.setHasVerticalScroller(!horizontal);
    scroll.setHasHorizontalScroller(horizontal);
    scroll.setAutohidesScrollers(true);
    if let Some(state) = state.and_then(|state| state.bind(ctx)) {
        attach_scroll(ctx, &scroll, &collection_view, state, horizontal, mtm);
    }

    NativeView::from_parts(
        move |_| scroll,
        |scroll| scroll.into_super().into_super(),
        |_, _| {},
        modifier,
        &VIEW_REGISTRY_KEY,
    )
    .setup_in_component(ctx);
}

/// Reloads an offscreen collection view or applies a batch update on screen. Rows of items whose
/// content changed take it through their signals.
fn update<I: Clone + 'static, Comp: ListComparator<I>>(
    collection_view: &NSCollectionView,
    items: &RefCell<ListItems<I>>,
    next: ListItems<I>,
    comparator: &Comp,
) {
    if collection_view.window().is_none() {
        *items.borrow_mut() = next;
        collection_view.reloadData();
        return;
    }

    let ops = diff(&*items.borrow(), &next, comparator).ops;
    let old_len = items.borrow().len();
    let new_len = next.len();
    // AppKit animates from estimated positions before self-sizing settles.
    // When replacing a loading footer with a page, those positions can put
    // new rows on top of stories that stayed in place.
    let tail_update = ops.iter().all(|op| match *op {
        DiffOp::Insert { index, count } => index + count == new_len,
        DiffOp::Remove { index, count } => index + count == old_len,
        DiffOp::Change { .. } => true,
        DiffOp::Move { .. } => false,
    });
    let next = RefCell::new(Some(next));
    let batch = RcBlock::new(|| {
        // AppKit asks for the new count when the batch ends: swap the items in
        // within the batch, as it expects.
        if let Some(next) = next.borrow_mut().take() {
            *items.borrow_mut() = next;
        }
        for op in &ops {
            match *op {
                DiffOp::Remove { index, count } => {
                    collection_view.deleteItemsAtIndexPaths(&index_paths(index..index + count))
                }
                DiffOp::Insert { index, count } => {
                    collection_view.insertItemsAtIndexPaths(&index_paths(index..index + count))
                }
                DiffOp::Move {
                    old_index,
                    new_index,
                    ..
                } => collection_view.moveItemAtIndexPath_toIndexPath(
                    &index_path(old_index),
                    &index_path(new_index),
                ),
                DiffOp::Change { .. } => {}
            }
        }
    });
    // Items an animated batch moves in from off screen keep their estimated
    // size: AppKit doesn't ask them to size themselves. Size them once it ends.
    let weak = Weak::new(collection_view);
    let completion = RcBlock::new(move |_finished: Bool| {
        if let Some(collection_view) = weak.load() {
            resize_visible_items(&collection_view);
        }
    });
    // Batch updates animate only when sent through the animator proxy.
    if tail_update {
        collection_view.performBatchUpdates_completionHandler(Some(&batch), Some(&completion));
    } else {
        let animator: Retained<NSCollectionView> = unsafe { msg_send![collection_view, animator] };
        animator.performBatchUpdates_completionHandler(Some(&batch), Some(&completion));
    }

    // Visible items keep their rows through the batch; hand each the item now
    // at its position. Unchanged rows stay quiet.
    let items = items.borrow();
    for item in collection_view.visibleItems() {
        let (Some(view), Some(path)) = (
            item.downcast_ref::<ReactiveListItem>()
                .and_then(|item| item.item_view()),
            collection_view.indexPathForItem(&item),
        ) else {
            continue;
        };
        if let Some(entry) = items.get(path.item() as usize) {
            view.with_row::<I>(|row| {
                row.set_item(entry, comparator);
            });
        }
    }
}

fn configure_item<I, Comp>(
    scope: WeakReactiveScope,
    list_id: ComponentId,
    waker: Waker,
    horizontal: bool,
    items: Rc<RefCell<ListItems<I>>>,
    factory: RowFactory<I>,
    comparator: Rc<Comp>,
    in_callback: Rc<Cell<bool>>,
) -> impl Fn(&ReactiveListItemView, usize)
where
    I: Clone + 'static,
    Comp: ListComparator<I> + 'static,
{
    move |view, index| {
        let (Some(scope), Some(item)) = (scope.upgrade(), items.borrow().get(index).cloned())
        else {
            return;
        };
        view.ivars().horizontal.set(horizontal);

        let mut changed = false;
        let reused = view.with_row::<I>(|row| changed = row.set_item(&item, comparator.as_ref()));
        if reused {
            if changed {
                // Bring the row up to date before the item is measured and drawn.
                let was = in_callback.replace(true);
                tick_now(&scope, &waker);
                in_callback.set(was);
            }
            return;
        }

        view.set_row(ListRow::new(
            &scope,
            list_id,
            &VIEW_REGISTRY_KEY,
            item,
            |item| row_content::<Flex>(factory.borrow_mut()(item)),
        ));
    }
}
