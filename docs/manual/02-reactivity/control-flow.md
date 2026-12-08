# Control Flow

Because component setup runs **once**, plain Rust `if` and `match` statements only choose a branch at setup time — they will not react when a signal changes later.

To conditionally mount and unmount subtrees reactively, Reactive provides three control-flow components: **`Show`**, **`Switch`**, and **`Match`**.

---

## Concept & Trade-Offs

```mermaid
flowchart TD
    Sig["Signal changes"] --> CF["Show / Switch / Match"]
    CF -->|"Same branch"| Keep["Keep mounted subtree\n(Match updates inner signal!)"]
    CF -->|"Different branch"| Swap["Dispose old ComponentScope\n& mount new branch"]
```

### Pros
- **Automatic teardown.** Switching away from a branch disposes its `ComponentScope`, stopping its effects, cancelling its async resources, and removing its native views.
- **No unnecessary rebuilds.** If a condition stays `true` (or `Match` stays on the same enum variant), the mounted subtree is **not** torn down or recreated.

### Cons & Gotchas
- **Local state inside a branch resets on unmount.** If a hidden panel contains `ctx.create_signal(...)`, toggling it off and back on creates a fresh signal with its initial value. Lift state to a parent component if it must survive hide/show cycles.
- **Branch factories run lazily.** `Show` and `Switch` take `FnMut() -> BoxedComponent`, so wrap returned components in `Box::new(...)` (use `|| Box::new(())` for an empty branch). `Match` is generic over `C: Component`, so no `Box::new` is required.

---

## `Show`

Use `Show` for a boolean condition (`then` vs. `otherwise`):

```rust
let show_help = ctx.create_signal(false);

ctx.child(Show::new(
    move || show_help.read(),
    || Box::new(Label::new("Tip: Press Cmd+K to search.")),
    || Box::new(()),
));
```

If you have an else branch:

```rust
let logged_in = ctx.create_signal(false);

ctx.child(Show::new(
    move || logged_in.read(),
    || Box::new(Label::new("Welcome back!")),
    || Box::new(Button::new("Sign In", || { /* ... */ })),
));
```

---

## `Switch`

Use `Switch` when you have multiple mutually exclusive boolean conditions, evaluated in order, with a fallback:

```rust
let status = ctx.create_signal(0_u8);

ctx.child(
    Switch::new(|| Box::new(Label::new("Unknown status")))
        .case(
            {
                let s = status.clone();
                move || s.read() == 0
            },
            || Box::new(Label::new("Idle")),
        )
        .case(
            {
                let s = status.clone();
                move || s.read() == 1
            },
            || Box::new(ProgressIndicator::new_spinner()),
        )
        .case(
            {
                let s = status.clone();
                move || s.read() == 2
            },
            || Box::new(Label::new("Complete!")),
        ),
);
```

---

## `Match` and `extract!`

When branching on a Rust `enum` that carries data (like `ResourceState<T>` or a custom view state), `Show`/`Switch` would force you to rebuild the branch every time the inner payload changes — or re-read the enum inside the branch.

**`Match`** solves this cleanly:
1. It takes a `Signal` (e.g., `StoredSignal<MyState>` or `ReadStoredSignal<ResourceState<T>>`).
2. Each `.case(extractor, factory)` matches a variant and extracts its payload `E`.
3. **If the active variant stays the same** and only `E` changes, `Match` updates the `ReadStoredSignal<E>` passed to `factory` (via `update_if_changes`) **without** rebuilding the native views!
4. Only when the active case actually changes does `Match` dispose the old branch and mount the new one.

Use the `extract!` macro from `reactive::core::extract` to write extractors concisely:

```rust
use reactive::core::extract;
use reactive::prelude::*;

#[derive(Clone, PartialEq)]
enum LoadState {
    Idle,
    Loading(String),
    Loaded(Vec<String>),
    Error(String),
}

fn status_view(state: ReadStoredSignal<LoadState>) -> impl Component {
    Match::new(state, || Label::new("Idle"))
        .case(
            extract!(LoadState::Loading(msg) => msg),
            |msg: ReadStoredSignal<String>| {
                Flex::new(FlexProps::default().into_signal())
                    .with_child(|_| ProgressIndicator::new_spinner())
                    .with_child(move |_| Label::new(msg))
            },
        )
        .case(
            extract!(LoadState::Loaded(items) => items),
            |items: ReadStoredSignal<Vec<String>>| {
                Label::new(move || format!("Loaded {} items", items.read().len()))
            },
        )
        .case(
            extract!(LoadState::Error(err) => err),
            |err: ReadStoredSignal<String>| {
                Label::new(err).color(Color::Destructive.into_signal())
            },
        )
}
```

### How `extract!` Works Under the Hood
`extract!(Pat => expr)` expands to a closure `|v| match v { Pat => Ok(expr), v => Err(v) }`. Because it moves the enum value through each case in order, it avoids cloning payloads on non-matching branches.

---

## Which One Should I Use?

| Component | Best for | Rebuilds when payload changes? |
|---|---|---|
| `Show` | Simple `bool` toggle | N/A (boolean only) |
| `Switch` | 3+ independent boolean predicates | N/A (booleans only) |
| `Match` | Rust `enum` with associated data (e.g. `ResourceState<T>`) | **No** — updates inner `ReadStoredSignal<E>` in place |

---

**Next:** [Context →](./context.md)
