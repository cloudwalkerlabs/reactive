//! A list declared section by section, in the style of Compose's `LazyColumn`:
//! single items, items from a data signal, and counted items, mixed freely.
//!
//! ```ignore
//! LazyList::new(|list| {
//!     list.item(|| Label::new("Today"));
//!     list.items_keyed(tasks, |task: &Task| task.id, task_row);
//!     list.item_when(move || has_done.read(), || Label::new("Done"));
//!     list.items_count(move || pages.read(), |page| page_row(page));
//! })
//! ```
//!
//! The builder runs once, when the list is set up: the list's structure is
//! fixed, and every change comes through the sections' signals.
//!
//! A `LazyList` is built on the platform's [`List`] alone, so every backend
//! has it. The sections are flattened into one list of entries, each pointing
//! at an item of a section's data. Entries of different sections are never the
//! same item, so the shared diff sees a section's changes as changes at its
//! position. A row component shows one section's content and rebuilds it
//! when the platform reuses the row for an entry of another section.

use super::list::{EqualComparator, ROW_ITEM_HOOK};
use crate::widgets::{
    List, ListComparator, ListData, ListItems, ListOrientation, ListState, Modifier, RowFactory,
    WithModifier, row_factory,
};
use reactive_core::{
    Component, ComponentId, ReactiveScope, ReadStoredSignal, SetupContext, Signal,
};
use std::any::Any;
use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::marker::PhantomData;
use std::rc::Rc;

/// A list of sections over the platform list `L`.
pub struct LazyList<L> {
    sections: Vec<Box<dyn ErasedSection>>,
    orientation: ListOrientation,
    modifier: Modifier,
    state: Option<ListState>,
    _list: PhantomData<fn() -> L>,
}

impl<L: List> LazyList<L> {
    /// Declares the list's sections, in order.
    pub fn new(build: impl FnOnce(&mut LazyListBuilder)) -> Self {
        let mut builder = LazyListBuilder {
            sections: Vec::new(),
        };
        build(&mut builder);
        Self {
            sections: builder.sections,
            orientation: ListOrientation::Vertical,
            modifier: Modifier::default(),
            state: None,
            _list: PhantomData,
        }
    }

    /// Binds app-owned scroll state. Indices refer to the flattened list.
    pub fn state(mut self, state: ListState) -> Self {
        self.state = Some(state);
        self
    }

    pub fn orientation(mut self, orientation: ListOrientation) -> Self {
        self.orientation = orientation;
        self
    }
}

impl<L> WithModifier for LazyList<L> {
    fn modifier(mut self, modifier: Modifier) -> Self {
        self.modifier = modifier;
        self
    }
}

impl<L: List> Component for LazyList<L> {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        let sections: Rc<[Box<dyn ErasedSection>]> = self.sections.into();

        let entries = {
            let sections = sections.clone();
            move || flatten(&sections)
        };
        let rows = {
            let sections = sections.clone();
            move |entry: ReadStoredSignal<LazyEntry>| SectionRow {
                sections: sections.clone(),
                entry,
            }
        };

        let mut list = L::new_with_comparator(entries, rows, EntryComparator(sections))
            .orientation(self.orientation)
            .modifier(self.modifier);
        if let Some(state) = self.state {
            list = list.state(state);
        }
        Box::new(list).setup(ctx);
    }
}

/// Declares the sections of a [`LazyList`]. Each method adds one section
/// after the ones before it.
pub struct LazyListBuilder {
    sections: Vec<Box<dyn ErasedSection>>,
}

impl LazyListBuilder {
    /// One row.
    pub fn item<C: Component + 'static>(
        &mut self,
        mut factory: impl FnMut() -> C + 'static,
    ) -> &mut Self {
        self.push(
            || Count(1),
            EqualComparator,
            move |_: ReadStoredSignal<()>| factory(),
        )
    }

    /// One row, shown while `condition` is true.
    pub fn item_when<C: Component + 'static>(
        &mut self,
        condition: impl Signal<Value = bool> + 'static,
        mut factory: impl FnMut() -> C + 'static,
    ) -> &mut Self {
        self.push(
            move || Count(usize::from(condition.read())),
            EqualComparator,
            move |_: ReadStoredSignal<()>| factory(),
        )
    }

    /// A row for each index below `count`. A row keeps its index: the item at
    /// an index is always the same item.
    pub fn items_count<C: Component + 'static>(
        &mut self,
        count: impl Signal<Value = usize> + 'static,
        factory: impl FnMut(ReadStoredSignal<usize>) -> C + 'static,
    ) -> &mut Self {
        self.push(move || Count(count.read()), EqualComparator, factory)
    }

    /// A row for each item of `data`; items are compared with `==`. List
    /// data should be cheap to clone, such as `Rc<[T]>`.
    pub fn items<D, I, C>(
        &mut self,
        data: impl Signal<Value = D> + 'static,
        factory: impl FnMut(ReadStoredSignal<I>) -> C + 'static,
    ) -> &mut Self
    where
        D: ListData<I> + 'static,
        I: Clone + PartialEq + 'static,
        C: Component + 'static,
    {
        self.items_with_comparator(data, EqualComparator, factory)
    }

    /// A row for each item of `data`. Items with the same key are the same
    /// item; one whose value changed keeps its row and takes the new value.
    pub fn items_keyed<D, I, K, C>(
        &mut self,
        data: impl Signal<Value = D> + 'static,
        key: impl Fn(&I) -> K + 'static,
        factory: impl FnMut(ReadStoredSignal<I>) -> C + 'static,
    ) -> &mut Self
    where
        D: ListData<I> + 'static,
        I: Clone + PartialEq + 'static,
        K: PartialEq,
        C: Component + 'static,
    {
        self.items_with_comparator(data, KeyComparator(key), factory)
    }

    /// A row for each item of `data`, compared with `comparator`.
    pub fn items_with_comparator<D, I, Comp, C>(
        &mut self,
        data: impl Signal<Value = D> + 'static,
        comparator: Comp,
        factory: impl FnMut(ReadStoredSignal<I>) -> C + 'static,
    ) -> &mut Self
    where
        D: ListData<I> + 'static,
        I: Clone + 'static,
        Comp: ListComparator<I> + 'static,
        C: Component + 'static,
    {
        self.push(move || ListItems::new(data.read()), comparator, factory)
    }

    fn push<I, D, Comp, C>(
        &mut self,
        read: impl Fn() -> D + 'static,
        comparator: Comp,
        factory: impl FnMut(ReadStoredSignal<I>) -> C + 'static,
    ) -> &mut Self
    where
        I: Clone + 'static,
        D: SectionData<I> + 'static,
        Comp: ListComparator<I> + 'static,
        C: Component + 'static,
    {
        self.sections.push(Box::new(Section {
            read: Box::new(move || -> Box<dyn SectionData<I>> { Box::new(read()) }),
            comparator,
            factory: row_factory(factory),
        }));
        self
    }
}

/// A row of the flattened list: the item at `index` of a section's data, as
/// the section last read it.
#[derive(Clone)]
struct LazyEntry {
    section: usize,
    index: usize,
    /// The section's `Snapshot<I>`.
    snapshot: Rc<dyn Any>,
}

/// A section's data as it was read: owned items or items made from an index.
trait SectionData<I: Clone> {
    fn len(&self) -> usize;
    fn get(&self, index: usize) -> Cow<'_, I>;
}

impl<I: Clone + 'static> SectionData<I> for ListItems<I> {
    fn len(&self) -> usize {
        ListItems::len(self)
    }

    fn get(&self, index: usize) -> Cow<'_, I> {
        Cow::Borrowed(&self[index])
    }
}

/// `n` rows whose items are their indices, or `()` for single items.
struct Count(usize);

impl SectionData<usize> for Count {
    fn len(&self) -> usize {
        self.0
    }

    fn get(&self, index: usize) -> Cow<'_, usize> {
        Cow::Owned(index)
    }
}

impl SectionData<()> for Count {
    fn len(&self) -> usize {
        self.0
    }

    fn get(&self, _index: usize) -> Cow<'_, ()> {
        Cow::Owned(())
    }
}

type Snapshot<I> = Box<dyn SectionData<I>>;

struct Section<I, Comp> {
    read: Box<dyn Fn() -> Snapshot<I>>,
    comparator: Comp,
    factory: RowFactory<I>,
}

impl<I: Clone + 'static, Comp> Section<I, Comp> {
    fn item(entry: &LazyEntry) -> Cow<'_, I> {
        entry
            .snapshot
            .downcast_ref::<Snapshot<I>>()
            .expect("an entry's snapshot belongs to its section")
            .get(entry.index)
    }
}

/// Hands a row's content a later entry of its section.
type SetEntry = Box<dyn Fn(&LazyEntry)>;

/// What the list needs from a section, with its item type erased.
trait ErasedSection {
    /// Reads the section's data, tracked by the caller's effect.
    fn read(&self) -> (usize, Rc<dyn Any>);
    fn is_same_item(&self, a: &LazyEntry, b: &LazyEntry) -> bool;
    fn are_content_the_same(&self, a: &LazyEntry, b: &LazyEntry) -> bool;
    /// Sets up the content of a row showing `entry`, as a child of `parent`;
    /// returns it and a function that hands it later entries of this section.
    fn build_row(
        &self,
        scope: &ReactiveScope,
        parent: ComponentId,
        entry: &LazyEntry,
    ) -> (ComponentId, SetEntry);
}

impl<I: Clone + 'static, Comp: ListComparator<I>> ErasedSection for Section<I, Comp> {
    fn read(&self) -> (usize, Rc<dyn Any>) {
        let snapshot = (self.read)();
        (snapshot.len(), Rc::new(snapshot))
    }

    fn is_same_item(&self, a: &LazyEntry, b: &LazyEntry) -> bool {
        self.comparator.is_same_item(&Self::item(a), &Self::item(b))
    }

    fn are_content_the_same(&self, a: &LazyEntry, b: &LazyEntry) -> bool {
        self.comparator
            .are_content_the_same(&Self::item(a), &Self::item(b))
    }

    fn build_row(
        &self,
        scope: &ReactiveScope,
        parent: ComponentId,
        entry: &LazyEntry,
    ) -> (ComponentId, SetEntry) {
        let item = scope.create_signal(Self::item(entry).into_owned());
        let content = self.factory.borrow_mut()(item.clone().read_only());
        let (id, ()) = scope.setup_child(parent, |ctx| content.setup(ctx));
        (
            id,
            Box::new(move |entry| item.update(Self::item(entry).into_owned())),
        )
    }
}

fn flatten(sections: &[Box<dyn ErasedSection>]) -> Vec<LazyEntry> {
    let reads: Vec<_> = sections.iter().map(|section| section.read()).collect();
    let mut entries = Vec::with_capacity(reads.iter().map(|(len, _)| len).sum());
    for (section, (len, snapshot)) in reads.into_iter().enumerate() {
        entries.extend((0..len).map(|index| LazyEntry {
            section,
            index,
            snapshot: snapshot.clone(),
        }));
    }
    entries
}

/// Entries of different sections are never the same item; within a section,
/// the section's comparator decides.
struct EntryComparator(Rc<[Box<dyn ErasedSection>]>);

impl ListComparator<LazyEntry> for EntryComparator {
    fn is_same_item(&self, a: &LazyEntry, b: &LazyEntry) -> bool {
        a.section == b.section && self.0[a.section].is_same_item(a, b)
    }

    fn are_content_the_same(&self, a: &LazyEntry, b: &LazyEntry) -> bool {
        a.section == b.section && self.0[a.section].are_content_the_same(a, b)
    }
}

struct KeyComparator<F>(F);

impl<I: PartialEq, K: PartialEq, F: Fn(&I) -> K> ListComparator<I> for KeyComparator<F> {
    fn is_same_item(&self, a: &I, b: &I) -> bool {
        (self.0)(a) == (self.0)(b)
    }

    fn are_content_the_same(&self, a: &I, b: &I) -> bool {
        a == b
    }
}

/// A row of the platform list: shows its entry with its section's content,
/// rebuilt only when the row moves to an entry of another section.
struct SectionRow {
    sections: Rc<[Box<dyn ErasedSection>]>,
    entry: ReadStoredSignal<LazyEntry>,
}

struct ShownSection {
    section: usize,
    content: ComponentId,
    set_entry: SetEntry,
}

impl Component for SectionRow {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        let Self { sections, entry } = *self;
        let row = ctx.component_id();
        let shown: Rc<RefCell<Option<ShownSection>>> = Rc::new(RefCell::new(None));
        let delivered_by_hook = Rc::new(Cell::new(false));

        // Update the active section's typed signal inside `ListRow::set_item`,
        // before the backend's synchronous tick, so same-section recycling
        // settles the row's props and measured size in one pass.
        if let Some(hook_slot) = ctx.use_context(&ROW_ITEM_HOOK) {
            let hook_slot = hook_slot.read();
            let shown = shown.clone();
            let delivered_by_hook = delivered_by_hook.clone();
            *hook_slot.borrow_mut() = Some(Box::new(move |item| {
                let Some(entry) = item.downcast_ref::<LazyEntry>() else {
                    return;
                };
                let shown = shown.borrow();
                if let Some(shown) = shown.as_ref()
                    && shown.section == entry.section
                {
                    (shown.set_entry)(entry);
                    delivered_by_hook.set(true);
                } else {
                    delivered_by_hook.set(false);
                }
            }));
            ctx.on_cleanup(move || {
                *hook_slot.borrow_mut() = None;
            });
        }

        ctx.create_effect(move |scope, _: Option<()>| {
            let entry = entry.read();
            let already_delivered = delivered_by_hook.replace(false);
            let same_section = shown
                .borrow()
                .as_ref()
                .is_some_and(|shown| shown.section == entry.section);
            if same_section {
                if !already_delivered && let Some(shown) = shown.borrow().as_ref() {
                    (shown.set_entry)(&entry);
                }
                return;
            }

            let previous = shown.borrow_mut().take();
            if let Some(previous) = previous {
                scope.dispose_component(previous.content);
            }
            let (content, set_entry) = sections[entry.section].build_row(scope, row, &entry);
            *shown.borrow_mut() = Some(ShownSection {
                section: entry.section,
                content,
                set_entry,
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widgets::{ListRow, NativeView, NativeViewRegistry};
    use reactive_core::{ContextKey, StoredSignal};
    use std::cell::{Cell, RefCell};
    use std::task::{Context, Waker};

    #[derive(Clone)]
    struct View(Rc<RefCell<String>>);

    impl crate::widgets::NativeAccessibility for View {}

    static KEY: ContextKey<Rc<dyn NativeViewRegistry<View>>> = ContextKey::new();

    /// Reads the text of each row the fake list shows, in order.
    type Shown = Rc<dyn Fn() -> Vec<String>>;

    thread_local! {
        static SHOWN: RefCell<Option<Shown>> = RefCell::new(None);
    }

    /// A platform list that keeps one row per position and hands it the entry
    /// now at that position, as a native list reusing rows in place would. A
    /// row can so move to an entry of another section.
    struct FakeList(Box<dyn FnOnce(&mut SetupContext)>);

    impl Component for FakeList {
        fn setup(self: Box<Self>, ctx: &mut SetupContext) {
            (self.0)(ctx)
        }
    }

    impl WithModifier for FakeList {
        fn modifier(self, _modifier: Modifier) -> Self {
            self
        }
    }

    impl List for FakeList {
        fn new_with_comparator<D, I, C, Comp>(
            list_data: impl Signal<Value = D> + 'static,
            mut component_factory: impl FnMut(ReadStoredSignal<I>) -> C + 'static,
            list_comparator: Comp,
        ) -> Self
        where
            D: ListData<I> + 'static,
            C: Component + 'static,
            I: Clone + 'static,
            Comp: ListComparator<I> + 'static,
        {
            Self(Box::new(move |ctx| {
                let list = ctx.component_id();
                let rows: Rc<RefCell<Vec<ListRow<View, I>>>> = Default::default();
                ctx.create_effect({
                    let rows = rows.clone();
                    move |scope, _: Option<()>| {
                        let items = ListItems::new(list_data.read());
                        let mut rows = rows.borrow_mut();
                        rows.truncate(items.len());
                        for (index, item) in items.iter().enumerate() {
                            if let Some(row) = rows.get(index) {
                                row.set_item(item, &list_comparator);
                            } else {
                                rows.push(ListRow::new(scope, list, &KEY, item.clone(), |item| {
                                    Box::new(component_factory(item))
                                }));
                            }
                        }
                    }
                });
                SHOWN.set(Some(Rc::new(move || {
                    rows.borrow()
                        .iter()
                        .map(|row| row.view().map(|view| view.0.borrow().clone()))
                        .map(Option::unwrap_or_default)
                        .collect()
                })));
            }))
        }

        fn state(self, _state: ListState) -> Self {
            self
        }

        fn orientation(self, _orientation: ListOrientation) -> Self {
            self
        }
    }

    fn text(f: impl Fn() -> String + 'static) -> impl Component {
        let view = View(Rc::new(RefCell::new(String::new())));
        NativeView::from_parts(
            move |_| view,
            |view| view,
            move |view: &mut View, _| *view.0.borrow_mut() = f(),
            Modifier::default(),
            &KEY,
        )
    }

    fn label(s: &'static str) -> impl Component {
        text(move || s.to_string())
    }

    fn set_up(scope: &ReactiveScope, build: impl FnOnce(&mut LazyListBuilder)) {
        let mut ctx = SetupContext::new_root(scope);
        Box::new(LazyList::<FakeList>::new(build)).setup(&mut ctx);
    }

    fn shown(scope: &ReactiveScope) -> Vec<String> {
        for _ in 0..3 {
            scope.tick(&mut Context::from_waker(Waker::noop()));
        }
        SHOWN.with_borrow(|shown| shown.as_ref().expect("a list is set up")())
    }

    fn words(words: &[&'static str]) -> Rc<[&'static str]> {
        words.into()
    }

    #[test]
    fn sections_show_in_order() {
        let scope = ReactiveScope::new();
        let fruit = scope.create_signal(words(&["apple", "pear"]));
        set_up(&scope, |list| {
            list.item(|| label("Fruit"))
                .items(fruit, |fruit: ReadStoredSignal<&'static str>| {
                    text(move || fruit.read().to_string())
                })
                .item_when(|| false, || label("Hidden"))
                .items_count(2usize, |page: ReadStoredSignal<usize>| {
                    text(move || format!("page {}", page.read()))
                });
        });

        assert_eq!(
            shown(&scope),
            ["Fruit", "apple", "pear", "page 0", "page 1"]
        );
    }

    #[test]
    fn sections_change_on_their_own() {
        let scope = ReactiveScope::new();
        let fruit = scope.create_signal(words(&["apple"]));
        let footer = scope.create_signal(false);
        let pages = scope.create_signal(1usize);
        set_up(&scope, {
            let (fruit, footer, pages) = (fruit.clone(), footer.clone(), pages.clone());
            move |list| {
                list.item(|| label("Fruit"))
                    .items(fruit, |fruit: ReadStoredSignal<&'static str>| {
                        text(move || fruit.read().to_string())
                    })
                    .items_count(pages, |page: ReadStoredSignal<usize>| {
                        text(move || format!("page {}", page.read()))
                    })
                    .item_when(footer, || label("The end"));
            }
        });
        assert_eq!(shown(&scope), ["Fruit", "apple", "page 0"]);

        footer.update(true);
        assert_eq!(shown(&scope), ["Fruit", "apple", "page 0", "The end"]);

        // Rows after the insert move to entries of other sections.
        fruit.update(words(&["fig", "apple", "pear"]));
        assert_eq!(
            shown(&scope),
            ["Fruit", "fig", "apple", "pear", "page 0", "The end"]
        );

        pages.update(3usize);
        fruit.update(words(&[]));
        assert_eq!(
            shown(&scope),
            ["Fruit", "page 0", "page 1", "page 2", "The end"]
        );

        footer.update(false);
        pages.update(0usize);
        assert_eq!(shown(&scope), ["Fruit"]);
    }

    #[test]
    fn rows_of_other_sections_stay_untouched() {
        let scope = ReactiveScope::new();
        let fruit = scope.create_signal(words(&["apple"]));
        let headers_built = Rc::new(Cell::new(0));
        let fruit_reads = Rc::new(Cell::new(0));
        set_up(&scope, {
            let (fruit, headers_built, fruit_reads) =
                (fruit.clone(), headers_built.clone(), fruit_reads.clone());
            move |list| {
                list.item(move || {
                    headers_built.set(headers_built.get() + 1);
                    label("Fruit")
                })
                .items(fruit, move |fruit: ReadStoredSignal<&'static str>| {
                    let fruit_reads = fruit_reads.clone();
                    text(move || {
                        fruit_reads.set(fruit_reads.get() + 1);
                        fruit.read().to_string()
                    })
                });
            }
        });
        assert_eq!(shown(&scope), ["Fruit", "apple"]);
        assert_eq!((headers_built.get(), fruit_reads.get()), (1, 1));

        // The first fruit row keeps its item, so only the new row reads.
        fruit.update(words(&["apple", "pear"]));
        assert_eq!(shown(&scope), ["Fruit", "apple", "pear"]);
        assert_eq!((headers_built.get(), fruit_reads.get()), (1, 2));
    }

    #[derive(Clone, PartialEq, Debug)]
    struct Task {
        id: u32,
        title: &'static str,
    }

    #[test]
    fn keyed_items_are_the_same_item_across_edits() {
        let scope = ReactiveScope::new();
        let tasks: StoredSignal<Rc<[Task]>> = scope.create_signal(
            [
                Task {
                    id: 1,
                    title: "Shop",
                },
                Task {
                    id: 2,
                    title: "Cook",
                },
            ]
            .into(),
        );
        let mut builder = LazyListBuilder {
            sections: Vec::new(),
        };
        builder
            .items_keyed(tasks.clone(), |task: &Task| task.id, |_| label("task"))
            .items(|| words(&["Shop"]), |_| label("word"));
        let sections: Rc<[Box<dyn ErasedSection>]> = builder.sections.into();
        let comparator = EntryComparator(sections.clone());

        let before = flatten(&sections);
        tasks.update(Rc::<[Task]>::from([Task {
            id: 1,
            title: "Shop!",
        }]));
        let after = flatten(&sections);

        // Task 1 is the same item with new content.
        assert!(comparator.is_same_item(&before[0], &after[0]));
        assert!(!comparator.are_content_the_same(&before[0], &after[0]));
        // Task 2 is not task 1.
        assert!(!comparator.is_same_item(&before[1], &after[0]));
        // Entries of different sections never match.
        assert!(!comparator.is_same_item(&before[2], &after[0]));
        assert!(comparator.is_same_item(&before[2], &after[1]));
    }

    #[test]
    fn same_section_recycle_settles_in_one_tick() {
        let scope = ReactiveScope::new();
        let list = SetupContext::new_root(&scope).component_id();
        let items: StoredSignal<Rc<[&'static str]>> =
            scope.create_signal(words(&["short", "tall\nsecond\nthird"]));
        let prop_runs = Rc::new(Cell::new(0));

        let mut builder = LazyListBuilder {
            sections: Vec::new(),
        };
        builder
            .items(items, {
                let prop_runs = prop_runs.clone();
                move |item: ReadStoredSignal<&'static str>| {
                    let prop_runs = prop_runs.clone();
                    text(move || {
                        prop_runs.set(prop_runs.get() + 1);
                        item.read().to_string()
                    })
                }
            })
            .item(|| label("header"));

        let sections: Rc<[Box<dyn ErasedSection>]> = builder.sections.into();
        let comparator = EntryComparator(sections.clone());
        let entries = flatten(&sections);

        // A view whose height comes from its line count, like a wrapping label.
        let measure_height = |row: &ListRow<View, LazyEntry>| {
            let view = row.view().expect("row registered a view");
            let text = view.0.borrow();
            text.lines().count() * 20
        };

        let row = ListRow::new(&scope, list, &KEY, entries[0].clone(), {
            let sections = sections.clone();
            move |entry| Box::new(SectionRow { sections, entry })
        });
        assert_eq!(measure_height(&row), 20);
        assert_eq!(prop_runs.get(), 1);

        // Recycle to a taller item in the same section: one synchronous tick
        // must update the view before the backend measures it.
        assert!(row.set_item(&entries[1], &comparator));
        scope.tick(&mut Context::from_waker(Waker::noop()));
        assert_eq!(
            row.view().unwrap().0.borrow().as_str(),
            "tall\nsecond\nthird"
        );
        assert_eq!(measure_height(&row), 60);
        assert_eq!(prop_runs.get(), 2);

        // No stray second update on the next tick.
        scope.tick(&mut Context::from_waker(Waker::noop()));
        assert_eq!(prop_runs.get(), 2);

        // Cross-section recycle and back also settle in one tick each.
        assert!(row.set_item(&entries[2], &comparator));
        scope.tick(&mut Context::from_waker(Waker::noop()));
        assert_eq!(row.view().unwrap().0.borrow().as_str(), "header");
        assert_eq!(measure_height(&row), 20);

        assert!(row.set_item(&entries[0], &comparator));
        scope.tick(&mut Context::from_waker(Waker::noop()));
        assert_eq!(measure_height(&row), 20);

        assert!(row.set_item(&entries[1], &comparator));
        scope.tick(&mut Context::from_waker(Waker::noop()));
        assert_eq!(measure_height(&row), 60);
    }
}
