# Derived State & Memos

Derived state is any value computed from one or more signals. Reactive gives you two tools for this:

1. **Derived closures** (`move || ...`) — lazy, uncached computations.
2. **Memos** (`ctx.create_memo(...)`) — cached computations backed by a `ReadStoredSignal<T>`.

Knowing when to use each is one of the highest-leverage habits in fine-grained reactivity.

---

## Concept & Trade-Offs

```mermaid
flowchart LR
    subgraph Derived["Derived Closure (Uncached)"]
        S1["items signal"] --> C1["Subscriber A runs filter()"]
        S1 --> C2["Subscriber B runs filter()"]
    end

    subgraph Memo["create_memo (Cached)"]
        S2["items signal"] --> M["Memo runs filter() once"]
        M -->|"ReadStoredSignal"| A2["Subscriber A reads cache"]
        M -->|"ReadStoredSignal"| B2["Subscriber B reads cache"]
    end
```

### Derived Closures (`Fn() -> T`)

A plain closure that reads signals is already a `Signal`:

```rust
let count = ctx.create_signal(3_i32);
let doubled = move || count.read() * 2;
```

- **Pros:** Zero allocation, zero effect overhead, no stale cache, dead simple.
- **Cons:** Re-evaluates every time `.read()` is called. If three widgets read it, it runs three times per update. Also not `Clone` unless wrapped.

### Memos (`ctx.create_memo`)

A memo creates an internal effect and a `ReadStoredSignal<T>`. It runs immediately, tracks the signals read inside, and re-runs only when one of those dependencies changes:

```rust
use std::rc::Rc;

let tasks: StoredSignal<Rc<[Task]>> = ctx.create_signal(Rc::from([]));
let show_done = ctx.create_signal(true);

let visible_tasks: ReadStoredSignal<Rc<[Task]>> = ctx.create_memo({
    let tasks = tasks.clone();
    let show_done = show_done.clone();
    move || {
        let all = tasks.read();
        if show_done.read() {
            all
        } else {
            all.iter().filter(|t| !t.done).cloned().collect::<Rc<[Task]>>()
        }
    }
});
```

- **Pros:**
  - Computes **once** per upstream change, no matter how many subscribers read `visible_tasks`.
  - Returns a `ReadStoredSignal<T>`, which is `Clone` and can be passed freely to multiple child widgets (e.g., a `List` and a count `Label`).
  - Integrates cleanly with [`List`](../03-ui/lists.md) and [`Match`](../02-reactivity/control-flow.md#match-and-extract).
- **Cons:**
  - Allocates a signal + an effect in the owning component.
  - Runs eagerly when dependencies change (even if nobody is currently reading the memo).

---

## Rule of Thumb: Closure vs. Memo

| Situation | Prefer |
|---|---|
| Cheap formatting (`format!("Count: {}", n.read())`) read in one place | **Derived closure** or `.map_value()` |
| Simple boolean/math (`count.read() > 0`) | **Derived closure** |
| Filtering, sorting, or transforming a list (`Rc<[T]>`) | **`create_memo`** |
| Expensive computation shared by 2+ widgets or effects | **`create_memo`** |
| Derived state you need to `.clone()` and pass into multiple children | **`create_memo`** |

---

## Chaining Memos

Memos can read other memos seamlessly, forming a clean DAG of derived state:

```rust
let visible_tasks = ctx.create_memo(move || /* filter */);

let remaining_count = ctx.create_memo({
    let visible = visible_tasks.clone();
    move || visible.read().iter().filter(|t| !t.done).count()
});

ctx.child(Label::new(move || format!("{} remaining", remaining_count.read())));
```

When `tasks` updates, Reactive executes effects in tree order during the next tick, updating `visible_tasks`, then `remaining_count`, then the `Label`.

---

**See Also:** [`examples/list-demo`](../../../examples/list-demo/src/lib.rs) uses `create_memo` to derive filtered `Rc<[Task]>` slices for a `List`.

**Next:** [Effects & Lifecycle →](./effects-and-lifecycle.md)
