//! `List` on GTK: a `gtk4::ListView` in a `ScrolledWindow`. Each `ListItem`
//! owns a [`ListRow`]; GTK recycles list items, and a rebind hands the row its
//! new item through the row's signal.

use super::VIEW_REGISTRY_KEY;
use super::flex::Flex;
use crate::widgets::{
    self, ListComparator, ListData, ListItems, ListOrientation, ListRow, Modifier, NativeView,
    RowFactory, WithModifier, diff, row_content, row_factory,
};
use glib::object::Cast;
use gtk4::prelude::*;
use gtk4::{
    ListView as GtkListView, NoSelection, Orientation as GtkOrientation, PolicyType,
    ScrolledWindow, Widget, gio,
};
use reactive_core::{
    Component, ComponentId, ReactiveScope, ReadStoredSignal, SetupContext, Signal,
};
use std::rc::Rc;

const ROW_KEY: &str = "reactive-list-row";
const LIST_ITEM_KEY: &str = "reactive-list-item";

type SetupFn = Box<dyn FnOnce(ListOrientation, Modifier, &mut SetupContext)>;

pub struct ListView {
    orientation: ListOrientation,
    modifier: Modifier,
    setup_fn: SetupFn,
}

impl Component for ListView {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        (self.setup_fn)(self.orientation, self.modifier, ctx)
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
    let store = gio::ListStore::new::<glib::BoxedAnyObject>();
    let item_factory = gtk4::SignalListItemFactory::new();

    item_factory.connect_bind({
        let scope = ctx.scope().downgrade();
        let list_id = ctx.component_id();
        let comparator = comparator.clone();

        move |_, list_item| {
            let Some(scope) = scope.upgrade() else {
                return;
            };
            let list_item = as_list_item(list_item);
            let object = item_object(list_item);
            let item = object.borrow::<I>().clone();
            // Lets a content change reach the row without a rebind.
            unsafe { object.set_data(LIST_ITEM_KEY, list_item.downgrade()) };

            // SAFETY: ROW_KEY only ever holds a `ListRow<Widget, I>` for this
            // factory, which serves a single list.
            match unsafe { list_item.data::<ListRow<Widget, I>>(ROW_KEY) } {
                Some(row) => {
                    unsafe { row.as_ref() }.set_item(&item, comparator.as_ref());
                }
                None => {
                    let row = new_row(&scope, list_id, item, &factory);
                    list_item.set_child(row.view().as_ref());
                    unsafe { list_item.set_data(ROW_KEY, row) };
                }
            }
        }
    });

    item_factory.connect_unbind(|_, list_item| {
        let object = item_object(as_list_item(list_item));
        drop(unsafe { object.steal_data::<glib::WeakRef<gtk4::ListItem>>(LIST_ITEM_KEY) });
    });

    item_factory.connect_teardown(|_, list_item| {
        let list_item = as_list_item(list_item);
        list_item.set_child(None::<&Widget>);
        // Dropping the row disposes its component.
        drop(unsafe { list_item.steal_data::<ListRow<Widget, I>>(ROW_KEY) });
    });

    ctx.create_effect({
        let store = store.clone();
        move |_, previous: Option<Entries<I>>| {
            let next = ListItems::new(list_data.read());
            sync_store(
                &store,
                previous.unwrap_or_default(),
                next,
                comparator.as_ref(),
            )
        }
    });

    let list_view = GtkListView::builder()
        .model(&NoSelection::new(Some(store)))
        .factory(&item_factory)
        .orientation(match orientation {
            ListOrientation::Vertical => GtkOrientation::Vertical,
            ListOrientation::Horizontal => GtkOrientation::Horizontal,
        })
        .build();

    NativeView::from_parts(
        move |_| {
            let scroll = ScrolledWindow::new();
            match orientation {
                ListOrientation::Vertical => {
                    scroll.set_policy(PolicyType::Never, PolicyType::Automatic)
                }
                ListOrientation::Horizontal => {
                    scroll.set_policy(PolicyType::Automatic, PolicyType::Never)
                }
            }
            scroll.set_child(Some(&list_view));
            scroll
        },
        |scroll| scroll.upcast(),
        |_, _| {},
        modifier,
        &VIEW_REGISTRY_KEY,
    )
    .setup_in_component(ctx);
}

/// Sets up a row, wrapping its component in a column Flex so the row always
/// has exactly one widget that stretches across the list.
fn new_row<I: 'static>(
    scope: &ReactiveScope,
    list_id: ComponentId,
    item: I,
    factory: &RowFactory<I>,
) -> ListRow<Widget, I> {
    ListRow::new(scope, list_id, &VIEW_REGISTRY_KEY, item, |item| {
        row_content::<Flex>(factory.borrow_mut()(item))
    })
}

fn as_list_item(object: &glib::Object) -> &gtk4::ListItem {
    object
        .downcast_ref::<gtk4::ListItem>()
        .expect("SignalListItemFactory hands out gtk4::ListItem")
}

fn item_object(list_item: &gtk4::ListItem) -> glib::BoxedAnyObject {
    list_item
        .item()
        .and_then(|item| item.downcast::<glib::BoxedAnyObject>().ok())
        .expect("GTK list rows are backed by BoxedAnyObject")
}

/// The items the store holds, and the store object for each. An item keeps its
/// object while it stays in the list, moved or not: GTK keeps the row of an
/// object it sees again, so rows survive moves and content changes.
struct Entries<I> {
    items: ListItems<I>,
    objects: Vec<glib::BoxedAnyObject>,
}

impl<I: 'static> Default for Entries<I> {
    fn default() -> Self {
        Self {
            items: ListItems::default(),
            objects: Vec::new(),
        }
    }
}

/// Brings the store from `previous` to `next`, reusing the objects of items
/// that stayed, and splices only the range that differs.
fn sync_store<I, Comp>(
    store: &gio::ListStore,
    previous: Entries<I>,
    next: ListItems<I>,
    comparator: &Comp,
) -> Entries<I>
where
    I: Clone + 'static,
    Comp: ListComparator<I>,
{
    let sources = diff(&previous.items, &next, comparator)
        .old_index_for_new(previous.items.len(), next.len());
    let objects: Vec<_> = next
        .iter()
        .zip(sources)
        .map(|(item, source)| match source {
            Some(old) => {
                let object = previous.objects[old].clone();
                if !comparator.are_content_the_same(&previous.items[old], item) {
                    *object.borrow_mut::<I>() = item.clone();
                    notify_bound_row(&object, item, comparator);
                }
                object
            }
            None => glib::BoxedAnyObject::new(item.clone()),
        })
        .collect();

    let same = |a: &glib::BoxedAnyObject, b: &glib::BoxedAnyObject| a == b;
    let prefix = previous
        .objects
        .iter()
        .zip(&objects)
        .take_while(|(a, b)| same(a, b))
        .count();
    let max_suffix = previous.objects.len().min(objects.len()) - prefix;
    let suffix = previous
        .objects
        .iter()
        .rev()
        .zip(objects.iter().rev())
        .take(max_suffix)
        .take_while(|(a, b)| same(a, b))
        .count();

    let removed = previous.objects.len() - prefix - suffix;
    let added = &objects[prefix..objects.len() - suffix];
    if removed > 0 || !added.is_empty() {
        store.splice(prefix as u32, removed as u32, added);
    }

    Entries {
        items: next,
        objects,
    }
}

/// GTK does not rebind a row whose object stays: hand the bound row its new
/// item directly.
fn notify_bound_row<I, Comp>(object: &glib::BoxedAnyObject, item: &I, comparator: &Comp)
where
    I: Clone + 'static,
    Comp: ListComparator<I>,
{
    let Some(list_item) = (unsafe { object.data::<glib::WeakRef<gtk4::ListItem>>(LIST_ITEM_KEY) })
        .and_then(|weak| unsafe { weak.as_ref() }.upgrade())
    else {
        return;
    };
    if let Some(row) = unsafe { list_item.data::<ListRow<Widget, I>>(ROW_KEY) } {
        unsafe { row.as_ref() }.set_item(item, comparator);
    }
}
