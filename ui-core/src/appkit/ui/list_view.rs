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
//! collection view's animator, so inserts, removes and moves animate and the
//! items of entries that stay are kept. Content changes reach visible rows
//! through their signals.

use super::VIEW_REGISTRY_KEY;
use super::flex::{Flex, measure_view};
use crate::apple::app_loop::{TICK_WAKER, tick_now};
use crate::widgets::{
    self, DiffOp, ListComparator, ListData, ListOrientation, ListRow, Modifier, NativeView,
    RowFactory, WithModifier, diff, row_content, row_factory, snapshot_items,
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
    NSCollectionViewScrollDirection, NSColor, NSIndexPathNSCollectionViewAdditions, NSScrollView,
    NSView,
};
use objc2_foundation::{
    NSArray, NSIndexPath, NSInteger, NSObject, NSObjectProtocol, NSSet, NSSize, NSString,
};
use reactive_core::{
    Component, ComponentId, ReadStoredSignal, SetupContext, Signal, WeakReactiveScope,
};
use std::any::Any;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::task::Waker;
use taffy::{AvailableSpace, Size};

const ITEM_IDENTIFIER: &str = "ReactiveListItem";

/// A first guess at a row's extent along the scroll axis, before it measures.
const ESTIMATED_EXTENT: f64 = 44.0;

// ---------------------------------------------------------------------------
// ReactiveListItemView: the item's view, which owns its row
// ---------------------------------------------------------------------------

#[derive(Default)]
struct ItemViewIvars {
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
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(ItemViewIvars::default());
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
        let mut current = unsafe { self.superview() };
        while let Some(view) = current {
            if let Some(collection_view) = view.downcast_ref::<NSCollectionView>() {
                resize_visible_items(collection_view);
                return;
            }
            current = unsafe { view.superview() };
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
            self.setView(&ReactiveListItemView::new(self.mtm()));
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

type SetupFn = Box<dyn FnOnce(ListOrientation, Modifier, &mut SetupContext)>;

pub struct ListView {
    orientation: ListOrientation,
    modifier: Modifier,
    setup_fn: SetupFn,
}

impl Component for ListView {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        (self.setup_fn)(self.orientation, self.modifier, ctx);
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
            setup_fn: Box::new(move |orientation, modifier, ctx| {
                setup_list(
                    ctx,
                    orientation,
                    modifier,
                    list_data,
                    factory,
                    Rc::new(list_comparator),
                );
            }),
        }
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
    let Some(layout) = collection_view.collectionViewLayout() else {
        return;
    };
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
        if view.fitting_size(frame.size) == Some(frame.size) {
            continue;
        }
        let Some(original) = layout.layoutAttributesForItemAtIndexPath(&path) else {
            continue;
        };
        // What is on screen, which the layout's own record may not match.
        original.setFrame(frame);
        let preferred: Retained<NSCollectionViewLayoutAttributes> =
            unsafe { msg_send![list_item, preferredLayoutAttributesFittingAttributes: &*original] };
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
}

fn index_path(index: usize) -> Retained<NSIndexPath> {
    NSIndexPath::indexPathForItem_inSection(index as NSInteger, 0)
}

fn index_paths(indices: impl IntoIterator<Item = usize>) -> Retained<NSSet<NSIndexPath>> {
    let paths: Vec<_> = indices.into_iter().map(index_path).collect();
    NSSet::from_retained_slice(&paths)
}

fn setup_list<I, L, Comp>(
    ctx: &mut SetupContext,
    orientation: ListOrientation,
    modifier: Modifier,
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
    let items: Rc<RefCell<Vec<I>>> = Default::default();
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
                snapshot_items(&data),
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

    NativeView::from_parts(
        move |_| {
            let scroll_view = NSScrollView::new(mtm);
            scroll_view.setDocumentView(Some(&collection_view));
            scroll_view.setDrawsBackground(false);
            scroll_view.setHasVerticalScroller(!horizontal);
            scroll_view.setHasHorizontalScroller(horizontal);
            scroll_view.setAutohidesScrollers(true);
            scroll_view
        },
        |scroll_view| scroll_view.into_super(),
        |_, _| {},
        modifier,
        &VIEW_REGISTRY_KEY,
    )
    .setup_in_component(ctx);
}

/// Moves the collection view to `next`: a reload before it is on screen, an
/// animated batch of inserts, removes and moves after. Rows of items whose
/// content changed take it through their signals.
fn update<I: Clone + 'static, Comp: ListComparator<I>>(
    collection_view: &NSCollectionView,
    items: &RefCell<Vec<I>>,
    next: Vec<I>,
    comparator: &Comp,
) {
    if collection_view.window().is_none() {
        *items.borrow_mut() = next;
        collection_view.reloadData();
        return;
    }

    let ops = diff(&items.borrow().as_slice(), &next.as_slice(), comparator).ops;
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
    let animator: Retained<NSCollectionView> = unsafe { msg_send![collection_view, animator] };
    animator.performBatchUpdates_completionHandler(Some(&batch), Some(&completion));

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
    items: Rc<RefCell<Vec<I>>>,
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
