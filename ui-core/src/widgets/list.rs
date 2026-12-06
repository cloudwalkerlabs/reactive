use crate::widgets::{
    AlignItems, Flex, FlexDirection, FlexProps, ListState, NativeViewRegistry, WithModifier,
};
use reactive_core::{
    BoxedComponent, Component, ComponentId, ContextKey, IntoSignal, ReactiveScope,
    ReadStoredSignal, SetupContext, Signal, StoredSignal, WeakReactiveScope,
};
use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;

/// An indexed sequence of items for a [`List`].
///
/// Indices must be dense: every index in `0..self.count()` must return `Some`
/// from [`ListData::get_item`]. [`ListItems::new`] checks this before a
/// backend uses the data.
pub trait ListData<T> {
    fn count(&self) -> usize;
    fn get_item(&self, index: usize) -> Option<&T>;
}

impl<T, A> ListData<T> for A
where
    A: AsRef<[T]>,
{
    fn count(&self) -> usize {
        self.as_ref().len()
    }

    fn get_item(&self, index: usize) -> Option<&T> {
        self.as_ref().get(index)
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub enum ListOrientation {
    #[default]
    Vertical,
    Horizontal,
}

pub trait ListComparator<T> {
    fn are_content_the_same(&self, a: &T, b: &T) -> bool;
    fn is_same_item(&self, a: &T, b: &T) -> bool;
}

pub(crate) struct EqualComparator;

impl<T: PartialEq> ListComparator<T> for EqualComparator {
    fn are_content_the_same(&self, a: &T, b: &T) -> bool {
        a == b
    }

    fn is_same_item(&self, a: &T, b: &T) -> bool {
        a == b
    }
}

/// A scrolling list that builds a component per item. Only the rows a
/// platform shows (plus whatever it keeps for reuse) are set up; a recycled
/// row keeps its component and receives the new item through its signal.
///
/// The list reads its data signal on every change and keeps the value it
/// gets, to diff the next one against, so list data should be cheap to
/// clone: `Rc<[T]>` rather than `Vec<T>`.
pub trait List: Component + WithModifier + Sized + 'static {
    fn new<L, I, C>(
        list_data: impl Signal<Value = L> + 'static,
        component_factory: impl FnMut(ReadStoredSignal<I>) -> C + 'static,
    ) -> Self
    where
        L: ListData<I> + 'static,
        C: Component + 'static,
        I: Clone + PartialEq + 'static,
    {
        Self::new_with_comparator(list_data, component_factory, EqualComparator)
    }

    fn new_with_comparator<L, I, C, Comp>(
        list_data: impl Signal<Value = L> + 'static,
        component_factory: impl FnMut(ReadStoredSignal<I>) -> C + 'static,
        list_comparator: Comp,
    ) -> Self
    where
        L: ListData<I> + 'static,
        C: Component + 'static,
        I: Clone + 'static,
        Comp: ListComparator<I> + 'static;

    fn orientation(self, orientation: ListOrientation) -> Self;

    /// Binds app-owned scroll state to this list.
    fn state(self, state: ListState) -> Self;
}

/// Builds a row's component from the signal carrying its item.
pub type RowFactory<I> = Rc<RefCell<dyn FnMut(ReadStoredSignal<I>) -> BoxedComponent>>;

/// Boxes a [`List`] component factory so backends can share it between rows.
pub fn row_factory<I, C>(
    mut component_factory: impl FnMut(ReadStoredSignal<I>) -> C + 'static,
) -> RowFactory<I>
where
    I: 'static,
    C: Component + 'static,
{
    Rc::new(RefCell::new(move |item| -> BoxedComponent {
        Box::new(component_factory(item))
    }))
}

/// The registry a row provides to its component: it keeps the one native
/// view the component registers. Backends wrap row components in a Flex, so
/// there is exactly one.
struct RowRegistry<V> {
    view: RefCell<Option<(ComponentId, V)>>,
}

impl<V: Clone> NativeViewRegistry<V> for RowRegistry<V> {
    fn update_view(&self, component_id: ComponentId, view: V, _modifier: crate::widgets::Modifier) {
        let mut slot = self.view.borrow_mut();
        if slot.as_ref().is_some_and(|(id, _)| *id != component_id) {
            tracing::warn!("A list row registered more than one native view; keeping the last");
        }
        *slot = Some((component_id, view));
    }

    fn clear_view(&self, component_id: ComponentId, _view: V) {
        let mut slot = self.view.borrow_mut();
        if slot.as_ref().is_some_and(|(id, _)| *id == component_id) {
            *slot = None;
        }
    }
}

/// Synchronous notification from [`ListRow::set_item`] to its row component,
/// before the backend ticks. [`crate::widgets::LazyList`] uses this to update
/// the active section's typed item signal ahead of the single synchronous tick
/// so recycled rows settle before the native list measures them.
pub(crate) type RowItemHook = Rc<RefCell<Option<Box<dyn Fn(&dyn Any)>>>>;

pub(crate) static ROW_ITEM_HOOK: ContextKey<RowItemHook> = ContextKey::new();

/// One row of a platform list: a component set up under the list, the native
/// view it produced, and the signal that carries its item. Dropping the row
/// disposes the component.
pub struct ListRow<V: 'static, I: 'static> {
    scope: WeakReactiveScope,
    component_id: ComponentId,
    item: StoredSignal<I>,
    registry: Rc<RowRegistry<V>>,
    on_item: RowItemHook,
}

impl<V: Clone + 'static, I: 'static> ListRow<V, I> {
    /// Sets up a row component as a child of `list`, with `registry_key`
    /// pointing at a registry that captures the row's native view.
    pub fn new(
        scope: &ReactiveScope,
        list: ComponentId,
        registry_key: &'static ContextKey<Rc<dyn NativeViewRegistry<V>>>,
        item: I,
        factory: impl FnOnce(ReadStoredSignal<I>) -> BoxedComponent,
    ) -> Self {
        let item = scope.create_signal(item);
        let registry = Rc::new(RowRegistry {
            view: RefCell::new(None),
        });
        let on_item: RowItemHook = Rc::new(RefCell::new(None));

        let (component_id, ()) = scope.setup_child(list, |ctx| {
            let as_dyn: Rc<dyn NativeViewRegistry<V>> = registry.clone();
            ctx.set_context(registry_key, as_dyn.into_signal());
            ctx.set_static_context(&ROW_ITEM_HOOK, on_item.clone());
            factory(item.clone().read_only()).setup(ctx);
        });

        Self {
            scope: scope.downgrade(),
            component_id,
            item,
            registry,
            on_item,
        }
    }

    /// The row's native view, if its component registered one.
    pub fn view(&self) -> Option<V> {
        self.registry
            .view
            .borrow()
            .as_ref()
            .map(|(_, view)| view.clone())
    }

    /// Hands the row a new item; the signal only stays quiet if `comparator`
    /// says it is the same item with the same content. A recycled row that
    /// moves to another item always takes it, even if the content compares
    /// equal, so the row never acts on the old item's identity. Returns whether
    /// the row took the item.
    pub fn set_item(&self, item: &I, comparator: &impl ListComparator<I>) -> bool
    where
        I: Clone,
    {
        let mut changed = false;
        self.item.update_with(|current| {
            changed = !(comparator.is_same_item(current, item)
                && comparator.are_content_the_same(current, item));
            if changed {
                *current = item.clone();
            }
            changed
        });
        if changed {
            if let Some(hook) = self.on_item.borrow().as_ref() {
                hook(item);
            }
        }
        changed
    }
}

impl<V: 'static, I: 'static> Drop for ListRow<V, I> {
    fn drop(&mut self) {
        if let Some(scope) = self.scope.upgrade() {
            scope.dispose_component(self.component_id);
        }
    }
}

/// Wraps a row's component in a column `F`, so the row has exactly one native
/// view and its content stretches across the list.
pub fn row_content<F: Flex>(content: BoxedComponent) -> BoxedComponent {
    let props = FlexProps {
        direction: FlexDirection::Column,
        align_items: AlignItems::Stretch,
        ..Default::default()
    };
    Box::new(
        F::new(props.into_signal())
            .with_child(move |_| move |ctx: &mut SetupContext| content.setup(ctx)),
    )
}

/// The items a platform list shows: the value its data signal last gave, kept
/// as is rather than copied out item by item. Backends diff the next value
/// against it and read items from it when the native list asks for one,
/// outside of any effect.
///
/// Reading the data signal clones its value, so lists should hold data that
/// is cheap to clone, such as `Rc<[T]>`.
pub struct ListItems<I>(Box<dyn ListData<I>>);

impl<I: 'static> ListItems<I> {
    /// Wraps `data` after checking that every index below `data.count()`
    /// resolves, so backends and [`crate::widgets::diff`] never see a sparse
    /// sequence whose length disagrees with its items.
    pub fn new(data: impl ListData<I> + 'static) -> Self {
        let count = data.count();
        for index in 0..count {
            assert!(
                data.get_item(index).is_some(),
                "ListData::get_item({index}) returned None for count {count}"
            );
        }
        Self(Box::new(data))
    }

    pub fn len(&self) -> usize {
        self.0.count()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn get(&self, index: usize) -> Option<&I> {
        self.0.get_item(index)
    }

    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &I> + ExactSizeIterator + '_ {
        (0..self.len()).map(|index| &self[index])
    }
}

impl<I: 'static> Default for ListItems<I> {
    fn default() -> Self {
        Self::new([] as [I; 0])
    }
}

impl<I: 'static> std::ops::Index<usize> for ListItems<I> {
    type Output = I;

    fn index(&self, index: usize) -> &I {
        self.get(index).expect("list index in bounds")
    }
}

impl<I: 'static> ListData<I> for ListItems<I> {
    fn count(&self) -> usize {
        self.len()
    }

    fn get_item(&self, index: usize) -> Option<&I> {
        self.get(index)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widgets::{Modifier, NativeView};
    use std::task::{Context, Waker};

    fn tick(scope: &ReactiveScope) {
        scope.tick(&mut Context::from_waker(Waker::noop()));
    }

    static KEY: ContextKey<Rc<dyn NativeViewRegistry<FakeView>>> = ContextKey::new();

    #[derive(Clone, Debug, PartialEq)]
    struct FakeView(Rc<RefCell<String>>);

    fn fake_row(item: ReadStoredSignal<String>) -> BoxedComponent {
        let view = FakeView(Rc::new(RefCell::new(String::new())));
        Box::new(NativeView::from_parts(
            move |_| view,
            |v| v,
            move |v: &mut FakeView, _| *v.0.borrow_mut() = item.read(),
            Modifier::default(),
            &KEY,
        ))
    }

    fn list_component(scope: &ReactiveScope) -> ComponentId {
        SetupContext::new_root(scope).component_id()
    }

    #[test]
    fn row_captures_view_and_follows_item() {
        let scope = ReactiveScope::new();
        let list = list_component(&scope);

        let row = ListRow::new(&scope, list, &KEY, "a".to_string(), fake_row);
        let view = row.view().expect("row registers its view");
        assert_eq!(*view.0.borrow(), "a");

        row.set_item(&"b".to_string(), &EqualComparator);
        tick(&scope);
        assert_eq!(*view.0.borrow(), "b");
    }

    #[test]
    fn dropping_row_disposes_component() {
        let scope = ReactiveScope::new();
        let list = list_component(&scope);
        let cleaned = Rc::new(RefCell::new(false));

        let row = ListRow::new(&scope, list, &KEY, "a".to_string(), {
            let cleaned = cleaned.clone();
            move |item| {
                Box::new(move |ctx: &mut SetupContext| {
                    ctx.on_cleanup(move || *cleaned.borrow_mut() = true);
                    fake_row(item).setup(ctx);
                })
            }
        });
        assert!(row.view().is_some());

        drop(row);
        assert!(*cleaned.borrow());
    }

    #[test]
    fn unchanged_content_does_not_rerun_row() {
        let scope = ReactiveScope::new();
        let list = list_component(&scope);
        let runs = Rc::new(RefCell::new(0));

        let row = ListRow::new(&scope, list, &KEY, "a".to_string(), {
            let runs = runs.clone();
            move |item| {
                Box::new(move |ctx: &mut SetupContext| {
                    ctx.create_effect(move |_, _: Option<()>| {
                        item.read();
                        *runs.borrow_mut() += 1;
                    });
                })
            }
        });
        assert_eq!(*runs.borrow(), 1);

        row.set_item(&"a".to_string(), &EqualComparator);
        tick(&scope);
        assert_eq!(*runs.borrow(), 1);

        row.set_item(&"c".to_string(), &EqualComparator);
        tick(&scope);
        assert_eq!(*runs.borrow(), 2);
    }

    #[test]
    fn recycling_to_another_item_with_equal_content_updates_row() {
        #[derive(Clone)]
        struct Entry {
            id: u32,
            label: &'static str,
        }

        struct ByLabel;
        impl ListComparator<Entry> for ByLabel {
            fn are_content_the_same(&self, a: &Entry, b: &Entry) -> bool {
                a.label == b.label
            }
            fn is_same_item(&self, a: &Entry, b: &Entry) -> bool {
                a.id == b.id
            }
        }

        let scope = ReactiveScope::new();
        let list = list_component(&scope);
        let seen_id = Rc::new(RefCell::new(0));

        let entry = |id| Entry { id, label: "Open" };
        let row = ListRow::new(&scope, list, &KEY, entry(1), {
            let seen_id = seen_id.clone();
            move |item| {
                Box::new(move |ctx: &mut SetupContext| {
                    ctx.create_effect(move |_, _: Option<()>| {
                        *seen_id.borrow_mut() = item.read().id;
                    });
                })
            }
        });
        assert_eq!(*seen_id.borrow(), 1);

        row.set_item(&entry(2), &ByLabel);
        tick(&scope);
        assert_eq!(*seen_id.borrow(), 2);
    }

    #[test]
    fn list_items_hold_the_data_without_copying_it() {
        let data: Rc<[String]> = ["a", "b", "c"].map(String::from).into();
        let items = ListItems::new(data.clone());

        assert_eq!(Rc::strong_count(&data), 2);
        assert_eq!(items.len(), 3);
        assert_eq!(items[1], "b");
        assert_eq!(items.get(3), None);
        assert_eq!(items.iter().len(), 3);
        assert_eq!(items.iter().rev().collect::<Vec<_>>(), ["c", "b", "a"]);
        assert!(ListItems::<String>::default().is_empty());
    }

    #[test]
    #[should_panic(expected = "ListData::get_item(1) returned None for count 3")]
    fn sparse_list_data_is_rejected() {
        struct Sparse([Option<&'static str>; 3]);
        impl ListData<&'static str> for Sparse {
            fn count(&self) -> usize {
                self.0.len()
            }
            fn get_item(&self, index: usize) -> Option<&&'static str> {
                self.0.get(index).and_then(Option::as_ref)
            }
        }

        let _ = ListItems::new(Sparse([Some("a"), None, Some("c")]));
    }
}
