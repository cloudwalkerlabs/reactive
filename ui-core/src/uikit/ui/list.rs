//! `List` on UIKit: a `UICollectionView` with a one-item-wide compositional
//! layout, vertical or horizontal.
//!
//! Each cell owns a [`ListRow`]. A cell's first use sets its row up; a reused
//! cell hands the row its new item and ticks at once, so it never shows the
//! old item. Cells size themselves: `preferredLayoutAttributesFittingAttributes:`
//! measures the row's Flex at the width (or, horizontally, the height) the
//! layout gives it, so text in a row wraps. A row whose content changes size
//! invalidates its cell through `invalidate_layout`, which ends at the cell's
//! `contentView`; the collection view's self-sizing invalidation resizes it.
//!
//! List changes go through the shared diff into `performBatchUpdates:`, so the
//! collection view animates inserts, removes and moves and keeps the cells of
//! items that stay. Content changes reach visible rows through their signals;
//! a cell UIKit prepared offscreen takes its item again in `willDisplayCell:`.
//!
//! The data source and delegate tick synchronously, which may run the list's
//! own update. UIKit must not be asked to change the collection view from
//! inside one of its callbacks, so the update waits for the next tick then.

use super::VIEW_REGISTRY_KEY;
use super::flex::{Flex, measure_view};
use crate::apple::app_loop::{TICK_WAKER, after_native_callback, tick_now};
use crate::widgets::list_state::{ListScroll, VisibleRows};
use crate::widgets::{
    self, DiffOp, ListComparator, ListData, ListItems, ListOrientation, ListRow, ListState,
    Modifier, NativeView, RowFactory, WithModifier, diff, row_content, row_factory,
};
use block2::RcBlock;
use objc2::rc::{Allocated, Retained, Weak};
use objc2::runtime::ProtocolObject;
use objc2::{ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_core_foundation::{CGRect, CGSize};
use objc2_foundation::{NSArray, NSIndexPath, NSInteger, NSObject, NSObjectProtocol, NSString};
use objc2_ui_kit::{
    NSCollectionLayoutDimension, NSCollectionLayoutGroup, NSCollectionLayoutItem,
    NSCollectionLayoutSection, NSCollectionLayoutSize, NSIndexPathUIKitAdditions, UICollectionView,
    UICollectionViewCell, UICollectionViewCompositionalLayout,
    UICollectionViewCompositionalLayoutConfiguration, UICollectionViewDataSource,
    UICollectionViewDelegate, UICollectionViewLayoutAttributes, UICollectionViewScrollDirection,
    UICollectionViewScrollPosition, UIColor, UIScrollView, UIScrollViewDelegate, UIView,
};
use reactive_core::{
    Component, ComponentId, ReactiveScope, ReadStoredSignal, SetupContext, Signal,
    WeakReactiveScope,
};
use std::any::Any;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::task::Waker;
use taffy::{AvailableSpace, Size};

const CELL_IDENTIFIER: &str = "ReactiveListCell";

/// A first guess at a row's extent along the scroll axis, before it measures.
const ESTIMATED_EXTENT: f64 = 44.0;

// ---------------------------------------------------------------------------
// ReactiveListCell: a collection view cell that owns its row
// ---------------------------------------------------------------------------

#[derive(Default)]
struct CellIvars {
    /// A `ListRow<Retained<UIView>, I>`; dropped, and so disposed, with the cell.
    row: RefCell<Option<Box<dyn Any>>>,
    /// The row's view, a subview of the `contentView`.
    view: RefCell<Option<Retained<UIView>>>,
    horizontal: Cell<bool>,
}

define_class!(
    // SAFETY: UICollectionViewCell has no subclassing requirements and this
    // class does not implement Drop.
    #[unsafe(super(UICollectionViewCell))]
    #[thread_kind = MainThreadOnly]
    #[name = "ReactiveListCell"]
    #[ivars = CellIvars]
    struct ReactiveListCell;

    unsafe impl NSObjectProtocol for ReactiveListCell {}

    impl ReactiveListCell {
        /// The collection view creates cells itself, from the registered class.
        #[unsafe(method_id(initWithFrame:))]
        fn init_with_frame(this: Allocated<Self>, frame: CGRect) -> Retained<Self> {
            let this = this.set_ivars(CellIvars::default());
            unsafe { msg_send![super(this), initWithFrame: frame] }
        }

        #[unsafe(method(layoutSubviews))]
        fn layout_subviews(&self) {
            unsafe {
                let _: () = msg_send![super(self), layoutSubviews];
            }
            if let Some(view) = self.ivars().view.borrow().as_ref() {
                view.setFrame(self.contentView().bounds());
            }
        }

        #[unsafe(method_id(preferredLayoutAttributesFittingAttributes:))]
        fn preferred_layout_attributes(
            &self,
            attributes: &UICollectionViewLayoutAttributes,
        ) -> Retained<UICollectionViewLayoutAttributes> {
            let attributes: Retained<UICollectionViewLayoutAttributes> = unsafe {
                msg_send![super(self), preferredLayoutAttributesFittingAttributes: attributes]
            };
            if let Some(size) = self.fitting_size(attributes.size()) {
                attributes.setSize(size);
            }
            attributes
        }
    }
);

impl ReactiveListCell {
    /// The row's size with its cross-axis extent fixed to the layout's.
    fn fitting_size(&self, proposed: CGSize) -> Option<CGSize> {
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
            CGSize::new(measured.width.ceil() as f64, proposed.height)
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
            CGSize::new(proposed.width, measured.height.ceil() as f64)
        };
        Some(size)
    }

    /// Puts the row in the cell's `contentView`.
    fn set_row<I: 'static>(&self, row: ListRow<Retained<UIView>, I>) {
        if let Some(view) = row.view() {
            let content = self.contentView();
            view.setFrame(content.bounds());
            content.addSubview(&view);
            self.ivars().view.replace(Some(view));
        }
        self.ivars().row.replace(Some(Box::new(row)));
    }

    /// Runs `f` on the cell's row; `false` if the cell has none yet.
    fn with_row<I: 'static>(&self, f: impl FnOnce(&ListRow<Retained<UIView>, I>)) -> bool {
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
// ReactiveListDataSource: data source and delegate
// ---------------------------------------------------------------------------

struct DataSourceIvars {
    item_count: Box<dyn Fn() -> usize>,
    cell_for_item: Box<dyn Fn(&ReactiveListCell, usize)>,
    will_display: Box<dyn Fn(&ReactiveListCell, usize)>,
    scroll: Option<Rc<CollectionScroll>>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ReactiveListDataSource"]
    #[ivars = DataSourceIvars]
    struct ReactiveListDataSource;

    unsafe impl NSObjectProtocol for ReactiveListDataSource {}

    unsafe impl UICollectionViewDataSource for ReactiveListDataSource {
        #[unsafe(method(collectionView:numberOfItemsInSection:))]
        fn number_of_items(&self, _view: &UICollectionView, _section: NSInteger) -> NSInteger {
            (self.ivars().item_count)() as NSInteger
        }

        #[unsafe(method_id(collectionView:cellForItemAtIndexPath:))]
        fn cell_for_item(
            &self,
            view: &UICollectionView,
            index_path: &NSIndexPath,
        ) -> Retained<UICollectionViewCell> {
            let cell = view.dequeueReusableCellWithReuseIdentifier_forIndexPath(
                &NSString::from_str(CELL_IDENTIFIER),
                index_path,
            );
            if let Some(list_cell) = cell.downcast_ref::<ReactiveListCell>() {
                (self.ivars().cell_for_item)(list_cell, index_path.item() as usize);
            }
            cell
        }
    }

    unsafe impl UIScrollViewDelegate for ReactiveListDataSource {
        #[unsafe(method(scrollViewDidScroll:))]
        fn did_scroll(&self, _view: &UIScrollView) {
            self.schedule_scroll();
        }

        #[unsafe(method(scrollViewWillBeginDragging:))]
        fn will_begin_dragging(&self, _view: &UIScrollView) {
            if let Some(scroll) = &self.ivars().scroll {
                scroll.animated.set(false);
            }
            self.schedule_scroll();
        }

        #[unsafe(method(scrollViewDidEndDragging:willDecelerate:))]
        fn did_end_dragging(&self, _view: &UIScrollView, _decelerate: bool) {
            self.schedule_scroll();
        }

        #[unsafe(method(scrollViewDidEndDecelerating:))]
        fn did_end_decelerating(&self, _view: &UIScrollView) {
            self.schedule_scroll();
        }

        #[unsafe(method(scrollViewDidEndScrollingAnimation:))]
        fn did_end_animation(&self, _view: &UIScrollView) {
            if let Some(scroll) = &self.ivars().scroll {
                scroll.animated.set(false);
            }
            self.schedule_scroll();
        }
    }

    unsafe impl UICollectionViewDelegate for ReactiveListDataSource {
        #[unsafe(method(collectionView:willDisplayCell:forItemAtIndexPath:))]
        fn will_display_cell(
            &self,
            _view: &UICollectionView,
            cell: &UICollectionViewCell,
            index_path: &NSIndexPath,
        ) {
            if let Some(list_cell) = cell.downcast_ref::<ReactiveListCell>() {
                (self.ivars().will_display)(list_cell, index_path.item() as usize);
            }
        }
    }
);

impl ReactiveListDataSource {
    fn schedule_scroll(&self) {
        if let Some(scroll) = &self.ivars().scroll {
            (scroll.schedule)();
        }
    }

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
/// estimated extent the cells then correct.
fn new_layout(
    mtm: MainThreadMarker,
    horizontal: bool,
) -> Retained<UICollectionViewCompositionalLayout> {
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

    let configuration = UICollectionViewCompositionalLayoutConfiguration::new(mtm);
    configuration.setScrollDirection(if horizontal {
        UICollectionViewScrollDirection::Horizontal
    } else {
        UICollectionViewScrollDirection::Vertical
    });
    UICollectionViewCompositionalLayout::initWithSection_configuration(
        UICollectionViewCompositionalLayout::alloc(mtm),
        &section,
        &configuration,
    )
}

fn index_paths(indices: impl IntoIterator<Item = usize>) -> Retained<NSArray<NSIndexPath>> {
    let paths: Vec<_> = indices
        .into_iter()
        .map(|index| NSIndexPath::indexPathForItem_inSection(index as NSInteger, 0))
        .collect();
    NSArray::from_retained_slice(&paths)
}

define_class!(
    #[unsafe(super(UICollectionView))]
    #[thread_kind = MainThreadOnly]
    #[name = "ReactiveListCollectionView"]
    #[ivars = RefCell<Option<Rc<dyn Fn()>>>]
    struct ReactiveListCollectionView;

    impl ReactiveListCollectionView {
        #[unsafe(method(layoutSubviews))]
        fn layout_subviews(&self) {
            unsafe { msg_send![super(self), layoutSubviews] }
            if let Some(schedule) = &*self.ivars().borrow() {
                schedule();
            }
        }
    }
);

struct CollectionScroll {
    animated: Rc<Cell<bool>>,
    schedule: Rc<dyn Fn()>,
}

fn attach_scroll(
    ctx: &SetupContext,
    view: &ReactiveListCollectionView,
    state: Rc<ListScroll>,
    horizontal: bool,
    mtm: MainThreadMarker,
) -> Rc<CollectionScroll> {
    let animated = Rc::new(Cell::new(false));
    let schedule = after_native_callback(mtm, {
        let view = Weak::new(view);
        let state = state.clone();
        let animated = animated.clone();
        move || {
            if let Some(view) = view.load().filter(|_| state.active()) {
                update_scroll(&view, &state, &animated, horizontal);
            }
        }
    });
    *view.ivars().borrow_mut() = Some(schedule.clone());
    ctx.create_effect({
        let schedule = schedule.clone();
        move |_, _: Option<()>| {
            state.watch();
            schedule();
        }
    });
    Rc::new(CollectionScroll { animated, schedule })
}

fn update_scroll(
    view: &UICollectionView,
    state: &ListScroll,
    animated: &Cell<bool>,
    horizontal: bool,
) {
    let bounds = view.bounds();
    if view.window().is_none() || bounds.size.width <= 0.0 || bounds.size.height <= 0.0 {
        return;
    }
    let count = view.numberOfItemsInSection(0) as usize;
    let axis = |rect: CGRect| {
        if horizontal {
            (rect.origin.x, rect.size.width)
        } else {
            (rect.origin.y, rect.size.height)
        }
    };
    let insets = || {
        let inset = view.adjustedContentInset();
        if horizontal {
            (inset.left, inset.right)
        } else {
            (inset.top, inset.bottom)
        }
    };
    let limits = |extent: f64, before: f64, after: f64| {
        let content = view.contentSize();
        let size = if horizontal {
            content.width
        } else {
            content.height
        };
        let minimum = -before;
        let maximum = (size + after - extent).max(minimum);
        (minimum, maximum)
    };
    if let Some(request) = state.take_request(count) {
        let path = NSIndexPath::indexPathForItem_inSection(request.index as NSInteger, 0);
        let align = match (horizontal, request.align) {
            (false, widgets::ScrollAlign::Start) => UICollectionViewScrollPosition::Top,
            (false, widgets::ScrollAlign::Center) => {
                UICollectionViewScrollPosition::CenteredVertically
            }
            (false, widgets::ScrollAlign::End) => UICollectionViewScrollPosition::Bottom,
            (true, widgets::ScrollAlign::Start) => UICollectionViewScrollPosition::Left,
            (true, widgets::ScrollAlign::Center) => {
                UICollectionViewScrollPosition::CenteredHorizontally
            }
            (true, widgets::ScrollAlign::End) => UICollectionViewScrollPosition::Right,
        };
        // UIKit may skip the animation completion callback if the destination
        // is already visible at the requested alignment.
        let moves = request.animated
            && view
                .layoutAttributesForItemAtIndexPath(&path)
                .is_some_and(|attrs| {
                    let (origin, extent) = axis(view.bounds());
                    let (before, after) = insets();
                    let (minimum, maximum) = limits(extent, before, after);
                    let (start, size) = axis(attrs.frame());
                    let target =
                        start - before - request.align.leading_space(extent - before - after, size);
                    (origin - target.clamp(minimum, maximum)).abs() > 0.5
                });
        animated.set(moves);
        view.scrollToItemAtIndexPath_atScrollPosition_animated(&path, align, request.animated);
        if request.offset > 0.0 {
            // The jump may have measured self-sizing rows at the destination.
            let (_, extent) = axis(view.bounds());
            let (before, after) = insets();
            let (minimum, maximum) = limits(extent, before, after);
            let mut point = view.contentOffset();
            let value = if horizontal {
                &mut point.x
            } else {
                &mut point.y
            };
            *value = (*value + f64::from(request.offset)).clamp(minimum, maximum);
            view.setContentOffset(point);
        }
    }

    let (origin, extent) = axis(view.bounds());
    let (before, after) = insets();
    let (minimum, maximum) = limits(extent, before, after);
    let mut rows = VisibleRows::default();
    for path in view.indexPathsForVisibleItems() {
        if let Some(attrs) = view.layoutAttributesForItemAtIndexPath(&path) {
            let (start, size) = axis(attrs.frame());
            rows.add(
                path.item() as usize,
                start,
                start + size,
                origin + before,
                origin + extent - after,
            );
        }
    }
    let (range, offset) = rows.finish();
    state.report(
        range,
        offset,
        animated.get() || view.isDragging() || view.isDecelerating(),
        origin > minimum + 0.5,
        origin < maximum - 0.5,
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
        .expect("List must be set up under a UIKit app")
        .read();

    let layout = new_layout(mtm, horizontal);
    let view = ReactiveListCollectionView::alloc(mtm).set_ivars(RefCell::new(None));
    let view: Retained<ReactiveListCollectionView> = unsafe {
        msg_send![super(view), initWithFrame: CGRect::default(), collectionViewLayout: &*layout]
    };
    let scroll = state
        .and_then(|state| state.bind(ctx))
        .map(|state| attach_scroll(ctx, &view, state, horizontal, mtm));
    let collection_view: Retained<UICollectionView> = view.into_super();
    collection_view.setBackgroundColor(Some(&UIColor::clearColor()));
    collection_view.setShowsHorizontalScrollIndicator(false);
    // SAFETY: ReactiveListCell is a UICollectionViewCell subclass.
    unsafe {
        collection_view.registerClass_forCellWithReuseIdentifier(
            Some(ReactiveListCell::class()),
            &NSString::from_str(CELL_IDENTIFIER),
        );
    }

    // The items the collection view shows: written by the effect below and
    // read by the data source, which UIKit calls outside of any effect.
    let items: Rc<RefCell<ListItems<I>>> = Default::default();
    let binder = Rc::new(CellBinder {
        scope: ctx.scope().downgrade(),
        list_id: ctx.component_id(),
        waker,
        horizontal,
        items: items.clone(),
        factory,
        comparator: comparator.clone(),
        in_callback: Cell::new(false),
    });

    let data_source = ReactiveListDataSource::new(
        mtm,
        DataSourceIvars {
            scroll,
            item_count: {
                let items = items.clone();
                Box::new(move || items.borrow().len())
            },
            cell_for_item: {
                let binder = binder.clone();
                Box::new(move |cell, index| binder.cell_for_item(cell, index))
            },
            will_display: {
                let binder = binder.clone();
                Box::new(move |cell, index| binder.will_display(cell, index))
            },
        },
    );
    // The collection view holds its data source and delegate weakly: the
    // cleanup below keeps them alive with the component and detaches them
    // before they go.
    collection_view.setDataSource(Some(ProtocolObject::from_ref(&*data_source)));
    // SAFETY: the delegate outlives its use: the cleanup clears it first.
    unsafe { collection_view.setDelegate(Some(ProtocolObject::from_ref(&*data_source))) };

    // Bumped to run the update again when it had to wait.
    let retry = ctx.create_signal(());
    ctx.create_effect({
        let collection_view = collection_view.clone();
        move |_, _: Option<()>| {
            retry.read();
            let data = list_data.read();
            if binder.in_callback.get() {
                // A cell callback ticked: changing the collection view now
                // would reenter UIKit. Try again on the next tick.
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
            // SAFETY: clearing the delegate.
            unsafe { collection_view.setDelegate(None) };
            collection_view.setDataSource(None);
            drop(data_source);
        }
    });

    NativeView::from_parts(
        move |_| collection_view,
        |view: Retained<UICollectionView>| view.into_super().into_super(),
        |_, _| {},
        orientation.viewport_modifier(modifier),
        &VIEW_REGISTRY_KEY,
    )
    .setup_in_component(ctx);
}

/// Moves the collection view to `next`: a reload before it is on screen, an
/// animated batch of inserts, removes and moves after. Rows of items whose
/// content changed take it through their signals.
fn update<I: Clone + 'static, Comp: ListComparator<I>>(
    collection_view: &UICollectionView,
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
    let next = RefCell::new(Some(next));
    let batch = RcBlock::new(|| {
        // UIKit asks for the new count when the batch ends: swap the items in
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
                    &NSIndexPath::indexPathForItem_inSection(old_index as NSInteger, 0),
                    &NSIndexPath::indexPathForItem_inSection(new_index as NSInteger, 0),
                ),
                DiffOp::Change { .. } => {}
            }
        }
    });
    collection_view.performBatchUpdates_completion(Some(&batch), None);

    // Visible cells keep their rows through the batch; hand each the item now
    // at its position. Unchanged rows stay quiet.
    let items = items.borrow();
    for cell in collection_view.visibleCells() {
        let (Some(cell), Some(path)) = (
            cell.downcast_ref::<ReactiveListCell>(),
            collection_view.indexPathForCell(&cell),
        ) else {
            continue;
        };
        if let Some(item) = items.get(path.item() as usize) {
            cell.with_row::<I>(|row| {
                row.set_item(item, comparator);
            });
        }
    }
}

/// Binds rows to cells for the data source and delegate.
struct CellBinder<I, Comp> {
    scope: WeakReactiveScope,
    list_id: ComponentId,
    waker: Waker,
    horizontal: bool,
    items: Rc<RefCell<ListItems<I>>>,
    factory: RowFactory<I>,
    comparator: Rc<Comp>,
    /// Set while a callback ticks, so the list's update waits.
    in_callback: Cell<bool>,
}

impl<I, Comp> CellBinder<I, Comp>
where
    I: Clone + 'static,
    Comp: ListComparator<I> + 'static,
{
    fn cell_for_item(&self, cell: &ReactiveListCell, index: usize) {
        let (Some(scope), Some(item)) = (self.scope.upgrade(), self.item(index)) else {
            return;
        };
        cell.ivars().horizontal.set(self.horizontal);

        let mut changed = false;
        let reused =
            cell.with_row::<I>(|row| changed = row.set_item(&item, self.comparator.as_ref()));
        if reused {
            if changed {
                // Bring the row up to date before the cell is measured and drawn.
                self.tick(&scope);
            }
            return;
        }

        cell.set_row(ListRow::new(
            &scope,
            self.list_id,
            &VIEW_REGISTRY_KEY,
            item,
            |item| row_content::<Flex>(self.factory.borrow_mut()(item)),
        ));
    }

    /// UIKit may prepare a cell ahead of time and show it later without asking
    /// for it again; an item that changed meanwhile reaches the row here.
    fn will_display(&self, cell: &ReactiveListCell, index: usize) {
        let (Some(scope), Some(item)) = (self.scope.upgrade(), self.item(index)) else {
            return;
        };
        let mut changed = false;
        cell.with_row::<I>(|row| changed = row.set_item(&item, self.comparator.as_ref()));
        if changed {
            self.tick(&scope);
        }
    }

    fn item(&self, index: usize) -> Option<I> {
        self.items.borrow().get(index).cloned()
    }

    fn tick(&self, scope: &ReactiveScope) {
        let was = self.in_callback.replace(true);
        tick_now(scope, &self.waker);
        self.in_callback.set(was);
    }
}
