//! `List` on AppKit: a single-column, view-based `NSTableView` in an
//! `NSScrollView`. Each cell owns a [`ListRow`]; when the table recycles a
//! cell, the row receives its new item through the row's signal.
//!
//! Rows are sized by Auto Layout from the row Flex's intrinsic content size,
//! which is measured at max-content width, so text that should wrap within a
//! row measures as one line for now.

use super::VIEW_REGISTRY_KEY;
use super::flex::Flex;
use crate::widgets::{
    self, ListComparator, ListData, ListOrientation, ListRow, Modifier, NativeView, RowFactory,
    WithModifier, row_content, row_factory, snapshot_items,
};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSControlTextEditingDelegate, NSScrollView, NSTableColumn, NSTableView,
    NSTableViewColumnAutoresizingStyle, NSTableViewDataSource, NSTableViewDelegate,
    NSTableViewSelectionHighlightStyle, NSUserInterfaceItemIdentification, NSView,
};
use objc2_foundation::{NSInteger, NSObject, NSObjectProtocol, NSSize, NSString};
use reactive_core::{Component, ComponentId, ReadStoredSignal, SetupContext, Signal};
use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;

const CELL_IDENTIFIER: &str = "ReactiveListCell";

// ---------------------------------------------------------------------------
// ReactiveListCellView: a table cell that owns its row
// ---------------------------------------------------------------------------

#[derive(Default)]
struct CellViewIvars {
    /// A `ListRow<Retained<NSView>, I>`; dropped, and so disposed, with the cell.
    row: RefCell<Option<Box<dyn Any>>>,
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "ReactiveListCellView"]
    #[ivars = CellViewIvars]
    struct ReactiveListCellView;

    unsafe impl NSObjectProtocol for ReactiveListCellView {}

    impl ReactiveListCellView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }
    }
);

impl ReactiveListCellView {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(CellViewIvars::default());
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        this.setIdentifier(Some(&NSString::from_str(CELL_IDENTIFIER)));
        this
    }

    /// Puts the row in the cell and pins its view to the cell's edges.
    fn set_row<I: 'static>(&self, row: ListRow<Retained<NSView>, I>) {
        if let Some(view) = row.view() {
            view.setTranslatesAutoresizingMaskIntoConstraints(false);
            self.addSubview(&view);
            for constraint in [
                view.leadingAnchor()
                    .constraintEqualToAnchor(&self.leadingAnchor()),
                view.trailingAnchor()
                    .constraintEqualToAnchor(&self.trailingAnchor()),
                view.topAnchor().constraintEqualToAnchor(&self.topAnchor()),
                view.bottomAnchor()
                    .constraintEqualToAnchor(&self.bottomAnchor()),
            ] {
                constraint.setActive(true);
            }
        }
        self.ivars().row.replace(Some(Box::new(row)));
    }

    fn with_row<I: 'static>(&self, f: impl FnOnce(&ListRow<Retained<NSView>, I>)) {
        if let Some(row) = self
            .ivars()
            .row
            .borrow()
            .as_ref()
            .and_then(|row| row.downcast_ref())
        {
            f(row);
        }
    }
}

// ---------------------------------------------------------------------------
// ReactiveListDataSource: the table's data source and delegate
// ---------------------------------------------------------------------------

struct DataSourceIvars {
    row_count: Box<dyn Fn() -> usize>,
    view_for_row: Box<dyn Fn(&NSTableView, usize) -> Retained<NSView>>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ReactiveListDataSource"]
    #[ivars = DataSourceIvars]
    struct ReactiveListDataSource;

    unsafe impl NSObjectProtocol for ReactiveListDataSource {}

    unsafe impl NSTableViewDataSource for ReactiveListDataSource {
        #[unsafe(method(numberOfRowsInTableView:))]
        fn number_of_rows(&self, _table_view: &NSTableView) -> NSInteger {
            (self.ivars().row_count)() as NSInteger
        }
    }

    unsafe impl NSControlTextEditingDelegate for ReactiveListDataSource {}

    unsafe impl NSTableViewDelegate for ReactiveListDataSource {
        #[unsafe(method_id(tableView:viewForTableColumn:row:))]
        fn view_for_row(
            &self,
            table_view: &NSTableView,
            _column: Option<&NSTableColumn>,
            row: NSInteger,
        ) -> Option<Retained<NSView>> {
            Some((self.ivars().view_for_row)(table_view, row as usize))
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
    if orientation == ListOrientation::Horizontal {
        tracing::warn!("Horizontal lists are not implemented on AppKit yet; laying out vertically");
    }

    let mtm = MainThreadMarker::new().expect("List must be set up on the main thread");
    let table_view = new_table_view(mtm);

    // Snapshot of the items: written by the effect below and read by the data
    // source, which AppKit calls outside of any effect.
    let items: Rc<RefCell<Vec<I>>> = Default::default();

    let data_source = ReactiveListDataSource::new(
        mtm,
        DataSourceIvars {
            row_count: {
                let items = items.clone();
                Box::new(move || items.borrow().len())
            },
            view_for_row: Box::new(view_for_row(
                ctx.scope().downgrade(),
                ctx.component_id(),
                items.clone(),
                factory,
                comparator,
            )),
        },
    );
    // SAFETY: the data source outlives its registration: the cleanup below
    // detaches it before releasing it.
    unsafe {
        table_view.setDataSource(Some(ProtocolObject::from_ref(&*data_source)));
        table_view.setDelegate(Some(ProtocolObject::from_ref(&*data_source)));
    }

    ctx.create_effect({
        let table_view = table_view.clone();
        move |_, _: Option<()>| {
            *items.borrow_mut() = snapshot_items(&list_data.read());
            // Visible cells are recycled, and each recycled row gets its new
            // item, so only rows whose content changed re-run.
            table_view.reloadData();
        }
    });

    // The table holds its data source and delegate weakly: keep the data
    // source alive with the component, and detach it before it goes.
    ctx.on_cleanup({
        let table_view = table_view.clone();
        move || {
            // SAFETY: clearing the table's unretained references.
            unsafe {
                table_view.setDelegate(None);
                table_view.setDataSource(None);
            }
            drop(data_source);
        }
    });

    NativeView::from_parts(
        move |_| {
            let scroll_view = NSScrollView::new(mtm);
            scroll_view.setDocumentView(Some(&table_view));
            scroll_view.setHasVerticalScroller(true);
            scroll_view
        },
        |scroll_view| scroll_view.into_super(),
        |_, _| {},
        modifier,
        &VIEW_REGISTRY_KEY,
    )
    .setup_in_component(ctx);
}

/// A plain list look: one column filling the width, no header, no selection
/// highlight, no spacing between rows.
fn new_table_view(mtm: MainThreadMarker) -> Retained<NSTableView> {
    let table_view = NSTableView::new(mtm);
    unsafe {
        let _: () = msg_send![&*table_view, setHeaderView: std::ptr::null::<AnyObject>()];
    }
    table_view.setSelectionHighlightStyle(NSTableViewSelectionHighlightStyle::None);
    table_view.setUsesAutomaticRowHeights(true);
    table_view.setIntercellSpacing(NSSize::new(0.0, 0.0));

    let column =
        NSTableColumn::initWithIdentifier(NSTableColumn::alloc(mtm), &NSString::from_str("main"));
    column.setMinWidth(0.0);
    column.setMaxWidth(f64::MAX);
    table_view.addTableColumn(&column);
    table_view.setColumnAutoresizingStyle(
        NSTableViewColumnAutoresizingStyle::LastColumnOnlyAutoresizingStyle,
    );
    table_view
}

fn view_for_row<I, Comp>(
    scope: reactive_core::WeakReactiveScope,
    list_id: ComponentId,
    items: Rc<RefCell<Vec<I>>>,
    factory: RowFactory<I>,
    comparator: Rc<Comp>,
) -> impl Fn(&NSTableView, usize) -> Retained<NSView>
where
    I: Clone + 'static,
    Comp: ListComparator<I> + 'static,
{
    move |table_view, index| {
        let mtm = MainThreadMarker::from(table_view);
        let identifier = NSString::from_str(CELL_IDENTIFIER);
        let item = items.borrow().get(index).cloned();

        let recycled = unsafe { table_view.makeViewWithIdentifier_owner(&identifier, None) }
            .and_then(|view| view.downcast::<ReactiveListCellView>().ok());

        let (Some(item), Some(scope)) = (item, scope.upgrade()) else {
            return NSView::new(mtm);
        };

        if let Some(cell) = recycled {
            cell.with_row::<I>(|row| {
                row.set_item(&item, comparator.as_ref());
            });
            return cell.into_super();
        }

        let cell = ReactiveListCellView::new(mtm);
        cell.set_row(ListRow::new(
            &scope,
            list_id,
            &VIEW_REGISTRY_KEY,
            item,
            |item| row_content::<Flex>(factory.borrow_mut()(item)),
        ));
        cell.into_super()
    }
}
