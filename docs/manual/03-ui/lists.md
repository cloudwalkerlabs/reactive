# Lists & LazyList

Whenever you display a dynamic or scrollable collection of items, Reactive provides two virtualized list APIs backed by real native recycling containers (`NSCollectionView`, `UICollectionView`, Android `RecyclerView`, `gtk4::ListView`, WinUI virtualized `ScrollViewer` panel):

- **`List`** — Homogeneous list of items `I` from a single `ListData<I>` signal.
- **`LazyList`** — Compose-style heterogeneous list built from multiple sections (headers, conditional banners, keyed item groups, footers) layered directly on top of `List`.

---

## How Row Recycling Works

```mermaid
flowchart LR
    Data["Signal<Rc<[Task]>>"] --> Diff["Diff old vs. new\n(ListComparator)"]
    Diff -->|"insert / remove / move / change"| Native["Native Recycling List\n(RecyclerView / CollectionView / ListView)"]
    Native -->|"reuses offscreen row"| Row["ListRow\nupdates ReadStoredSignal<Task>\n(no view rebuild!)"]
```

1. Native lists only allocate enough rows to fill the visible viewport (plus a small prefetch buffer).
2. Each row owns a `ListRow` component whose factory receives a **`ReadStoredSignal<I>`** — not a static `I`.
3. When a row is recycled for a different item (or an item's content changes), Reactive updates that row's `ReadStoredSignal<I>` and runs a tick, reusing the existing native views.

**Important rules for recycled rows:**
- **Use `Rc<[T]>` for list data, not `Vec<T>`.** `List` reads the data signal to diff old vs. new snapshots; with `Rc<[T]>`, `.read()` is an O(1) pointer clone.
- **Read `item.read()` inside reactive closures.** Reading `item.read()` eagerly inside the row factory freezes the initial item when the row is later recycled.
- **Keep item state in your model, not local row signals.** A local `ctx.create_signal(false)` inside a row will travel with the recycled row view to other items.

---

## `List`

### Basic Example

```rust
use std::rc::Rc;
use reactive::prelude::*;

#[derive(Clone, PartialEq)]
struct Task {
    id: u64,
    title: String,
    done: bool,
}

fn task_list(ctx: &mut SetupContext) {
    let tasks: StoredSignal<Rc<[Task]>> = ctx.create_signal(Rc::from([
        Task { id: 1, title: "Write docs".into(), done: false },
        Task { id: 2, title: "Ship v1".into(), done: false },
    ]));

    ctx.child(
        List::new(tasks, |item: ReadStoredSignal<Task>| {
            Flex::new(
                FlexProps {
                    direction: FlexDirection::Row,
                    gap: FlexUnit::Absolute(8),
                    ..Default::default()
                }
                .into_signal(),
            )
            .modifier(Modifier::new().paddings(EdgeInsets::symmetric(8, 12)))
            .with_child(move |_| Label::new(move || item.read().title))
        })
        .orientation(ListOrientation::Vertical), // or Horizontal
    );
}
```

### Stable Identity with `ListComparator`

By default, `List::new` compares items with `PartialEq` for both identity and content — meaning editing a task's title looks like a remove + insert instead of an in-place update.

Implement `ListComparator<T>` to separate **identity** (`is_same_item`) from **content equality** (`are_content_the_same`):

```rust
struct TaskComparator;

impl ListComparator<Task> for TaskComparator {
    fn is_same_item(&self, a: &Task, b: &Task) -> bool {
        a.id == b.id
    }

    fn are_content_the_same(&self, a: &Task, b: &Task) -> bool {
        a == b
    }
}

List::new_with_comparator(tasks, row_factory, TaskComparator)
```

With a comparator, renaming a task updates the existing row smoothly in place, and reordering tasks animates as a move.

---

## `LazyList` (Heterogeneous Sections)

Real screens rarely contain just one uniform list — they have a header, a conditional empty-state banner, one or more item sections, and a footer.

`LazyList` lets you declare sections in a single builder closure. The builder runs **once**; each section reacts dynamically through its own signals:

```rust
LazyList::new(|list| {
    // 1. Static single item (header)
    list.item(|| {
        Label::new("My Tasks")
            .font_size(22.0)
            .font_weight(FontWeight::Bold.into_signal())
            .modifier(Modifier::new().paddings(EdgeInsets::all(16)))
    });

    // 2. Conditional item
    list.item_when(
        {
            let tasks = tasks.clone();
            move || tasks.read().is_empty()
        },
        || Label::new("All caught up!").modifier(Modifier::new().paddings(EdgeInsets::all(16))),
    );

    // 3. Keyed dynamic items (built-in identity comparator!)
    list.items_keyed(
        tasks.clone(),
        |task: &Task| task.id,
        |task: ReadStoredSignal<Task>| {
            Label::new(move || task.read().title)
                .modifier(Modifier::new().paddings(EdgeInsets::symmetric(8, 16)))
        },
    );

    // 4. Count-based section (e.g. skeleton placeholders)
    list.items_count(placeholder_count, |index: ReadStoredSignal<usize>| {
        Label::new(move || format!("Placeholder #{}", index.read()))
    });
})
```

### Why `LazyList` Is Usually the Best Default
- **Keyed identity in one line** (`items_keyed(data, |x| x.id, factory)`) — no boilerplate `ListComparator` struct needed.
- **Zero extra backend cost.** `LazyList` compiles down to a single `List` under the hood and only rebuilds a recycled row's content when that row moves to a *different* section.

---

## Controlling & Observing Scroll with `ListState`

Attach a `ListState` to any `List` or `LazyList` to observe scroll position and jump to items programmatically:

```rust
let list_state = ListState::new(ctx);
let state_for_btn = list_state.clone();
let first_visible = list_state.first_visible();
let is_scrolling = list_state.is_scrolling();

// Attach to List or LazyList:
LazyList::new(|list| { /* ... */ })
    .state(list_state)

// Scroll programmatically:
Button::new("Jump to Top", move || {
    state_for_btn.scroll_to(0, ScrollAlign::Start, true); // Start | Center | End; animated: bool
})
```

Reactive readers on `ListState`:
- `first_visible() -> ReadStoredSignal<usize>`
- `visible_range() -> ReadStoredSignal<Range<usize>>`
- `scroll_offset() -> impl Signal<Value = f32> + Clone + 'static`
- `is_scrolling() -> ReadStoredSignal<bool>`
- `can_scroll_back() -> ReadStoredSignal<bool>`
- `can_scroll_forward() -> ReadStoredSignal<bool>`

---

**See Also:** [`examples/list-demo`](../../../examples/list-demo/src/lib.rs) demonstrates vertical/horizontal lists, `LazyList`, `ListComparator`, `create_memo` filtering, and `ListState`.

**Next:** [Part 4: NavigationStack & TabView →](../04-navigation/navigation-and-tabs.md)
