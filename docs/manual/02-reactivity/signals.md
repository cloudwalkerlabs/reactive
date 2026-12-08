# Signals

A **signal** is the smallest unit of reactive state in Reactive. It holds a value, tracks who reads it, and notifies only those subscribers when the value changes.

## Concept & Trade-Offs

In Reactive, every reactive value implements the `Signal` trait:

```rust
pub trait Signal: Any {
    type Value: 'static;
    fn read(&self) -> Self::Value;
}
```

When `.read()` is called inside an effect, memo, or layout pass, the runtime records that signal as a dependency automatically — no manual subscription lists or dependency arrays.

### Pros
- **Automatic, exact dependency tracking.** Even dynamic branches (`if a.read() { b.read() } else { c.read() }`) subscribe only to the signals actually read on the latest run.
- **Unified static + reactive API.** Because primitives, `&'static str`, `String`, closures `Fn() -> T`, and `StoredSignal<T>` all implement `Signal`, widgets accept static and reactive inputs through the exact same parameter.
- **Zero-cost static props.** Passing `"Submit"` or `16.0` to a widget creates a zero-dependency effect that runs once and never subscribes to anything.

### Cons & Gotchas
- **`.read()` clones `T`.** `StoredSignal<T>` implements `Signal` when `T: Clone + 'static`. For large collections or strings, wrap them in `Rc<[T]>` or `Rc<T>` (see [Lists](../03-ui/lists.md)) so `.read()` is just a pointer clone.
- **Eager reads break reactivity.** Calling `sig.read()` directly in a component's setup function captures a one-time snapshot instead of subscribing. Always read inside a closure, memo, or effect.

---

## Creating and Updating a `StoredSignal`

Create a mutable signal with `ctx.create_signal(initial)`:

```rust
fn counter(ctx: &mut SetupContext) {
    let count: StoredSignal<i32> = ctx.create_signal(0);

    // Read the current value (tracks dependency if inside a reactive scope)
    let current = count.read();

    // Replace the value and always notify subscribers
    count.update(current + 1);

    // Replace and notify ONLY if the new value != the current value (requires PartialEq)
    count.update_if_changes(0);

    // Mutate in place; return `true` to notify subscribers, `false` to skip notification
    count.update_with(|val| {
        if *val < 10 {
            *val += 1;
            true
        } else {
            false
        }
    });
}
```

### Choosing an Update Method

| Method | When to use |
|---|---|
| `update(value)` | You know the value changed, or `T` doesn't implement `PartialEq`. |
| `update_if_changes(value)` | Avoids redundant downstream effects/layouts when setting the same value (e.g., resetting a form or syncing slider state). |
| `update_with(\|v\| -> bool)` | Mutate a struct or `Vec` in place without cloning the old value first; return `true` if subscribers should be notified. |

---

## Read-Only Handles (`ReadStoredSignal<T>`)

When exposing state from a helper or component, convert a `StoredSignal<T>` into a `ReadStoredSignal<T>` so consumers can read and subscribe without mutating it:

```rust
let count = ctx.create_signal(0_i32);
let read_count: ReadStoredSignal<i32> = count.clone().read_only();
```

`create_memo`, `create_resource`, and `create_stream` all return `ReadStoredSignal<T>`. Both `StoredSignal<T>` and `ReadStoredSignal<T>` are cheap `Rc`-backed handles, so `.clone()` is fast and idiomatic.

---

## Transforming Signals

You have two ways to pass a transformed signal to a widget:

### 1. Closures (`Fn() -> T`)
Any `'static` closure returning `T` implements `Signal<Value = T>`:

```rust
let first = ctx.create_signal("Ada".to_string());
let last = ctx.create_signal("Lovelace".to_string());

Label::new(move || format!("{} {}", first.read(), last.read()))
```

Use closures whenever you combine multiple signals or format text.

### 2. `.map_value(...)` (`SignalExt`)
When transforming a single signal without writing a `move ||` wrapper around a clone, `SignalExt::map_value` maps its value directly:

```rust
let expanded = ctx.create_signal(false);

Button::new(
    expanded
        .clone()
        .map_value(|open| if open { "Hide Details" } else { "Show Details" }.to_string()),
    move || expanded.update(!expanded.read()),
)
```

---

## Static Constants (`IntoSignal`)

Primitives (`i32`, `f32`, `bool`, …), `String`, and `&'static str` implement `Signal` directly. For structs and enums like `FlexProps`, `TextAlignment`, `Color`, or `ButtonRole`, call `.into_signal()` to wrap them in a `ConstantSignal<T>`:

```rust
Flex::new(
    FlexProps {
        direction: FlexDirection::Column,
        gap: FlexUnit::Absolute(8),
        ..Default::default()
    }
    .into_signal(),
)
.with_child(|_| {
    Label::new("Heading")
        .alignment(TextAlignment::Center.into_signal())
        .color(Color::Accent.into_signal())
})
```

---

## Common Pitfalls

### Reading outside a reactive closure

```rust
// WRONG: `count.read()` runs once during setup; the label never updates!
let text = format!("Count: {}", count.read());
ctx.child(Label::new(text));

// RIGHT: the closure is a Signal; the label's effect re-runs whenever `count` changes.
ctx.child(Label::new(move || format!("Count: {}", count.read())));
```

### Nested `update_with` borrows
`StoredSignal` stores its value in a `RefCell<T>`. Never call `.read()` or `.update()` on the **same** signal from inside its own `.update_with(|val| ...)` closure — that will panic with a `RefCell` borrow error.

---

**Next:** [Derived State & Memos →](./derived-state.md)
