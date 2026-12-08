# Common Pitfalls & FAQ

Most surprises when learning Reactive come from bringing Virtual DOM habits into a fine-grained reactive runtime, or from Rust's ownership rules. Here are the most frequent pitfalls and how to avoid them.

---

## 1. "My UI isn't updating when I change a signal!"

**Cause:** You called `.read()` eagerly inside a component's setup function instead of inside a reactive closure.

```rust
// WRONG — `count.read()` runs once during setup; `Label` gets a static String
let text = format!("Count: {}", count.read());
ctx.child(Label::new(text));

// RIGHT — the closure implements Signal<Value = String>
ctx.child(Label::new(move || format!("Count: {}", count.read())));
```

Same thing happens with `if` / `match` in setup:

```rust
// WRONG — only checked once during setup
if is_loading.read() {
    ctx.child(ProgressIndicator::new_spinner());
}

// RIGHT — reactive control flow
ctx.child(Show::new(
    move || is_loading.read(),
    || Box::new(ProgressIndicator::new_spinner()),
    || Box::new(()),
));
```

---

## 2. "My `List` rows show the wrong item after scrolling!"

**Cause:** Native lists recycle rows. Your row factory receives a `ReadStoredSignal<I>` whose value changes whenever that row is reused for a different item.

```rust
// WRONG — reads the initial item once when the row is first created
List::new(items, |item: ReadStoredSignal<Task>| {
    let title = item.read().title; // frozen forever!
    Label::new(title)
})

// RIGHT — reads `item` reactively so recycled rows update in place
List::new(items, |item: ReadStoredSignal<Task>| {
    Label::new(move || item.read().title)
})
```

For the same reason, don't store item-specific UI state (like `is_expanded`) in a local `ctx.create_signal(false)` inside a recycled row; store it in your model or a signal keyed by item ID.

---

## 3. "My `List` is slow when updating or filtering"

**Cause:** Storing a `Vec<T>` directly in a `StoredSignal<Vec<T>>`. Every `.read()` clones the entire `Vec`.

**Fix:** Store `Rc<[T]>` in your signal (and return `Rc<[T]>` from `create_memo`). `Rc<[T]>` implements `ListData<T>` and cloning it on `.read()` is O(1).

---

## 4. "Why does `update_with` panic with `already mutably borrowed`?"

**Cause:** `StoredSignal<T>` uses a `RefCell<T>` internally. Reading or updating the *same* signal inside its own `.update_with(|val| ...)` closure creates overlapping borrows.

```rust
// WRONG
sig.update_with(|val| {
    let current = sig.read(); // panics!
    *val = current + 1;
    true
});

// RIGHT — use `val` directly
sig.update_with(|val| {
    *val += 1;
    true
});
```

---

## 5. "I called `sig.update(5)`, why didn't my effect run on the very next line?"

**Cause:** Reactive batches signal notifications into a **tick** scheduled on the platform main loop. `sig.read()` immediately returns `5`, but downstream effects execute on the upcoming tick.

In unit tests using [`TestHarness`](../05-app/testing.md), call `harness.tick()` after mutating a signal directly (interaction helpers like `harness.tap_button(...)` tick automatically).

---

## 6. "My state disappeared when I rotated my Android device!"

**Cause:** You used `reactive::app!(my_app)` and created long-lived signals inside `my_app`. Android recreates the `Activity` on rotation, re-running the view setup.

**Fix:** Switch to `reactive::app!(state = setup_state, view = setup_view)` and provide long-lived state via context in `setup_state`. See [App Lifecycle & State Survival](../05-app/app-lifecycle.md).

---

## 7. "Tokio timers / `reqwest` panic with 'no reactor running'"

**Cause:** The `tokio` feature on the `reactive` crate isn't enabled.

**Fix:** Enable it in `Cargo.toml`:
```toml
reactive = { version = "...", features = ["tokio"] }
```
Reactive will enter a multi-threaded Tokio runtime before `setup` runs.

---

## 8. "Why do I have to call `.into_signal()` on `FlexProps` or `Color`, but not on `&str` or `f64`?"

Primitives (`i32`, `f64`, `bool`, `usize`, …), `String`, `&'static str`, `EdgeInsets`, `Alignment`, and `Accessibility` implement `Signal` directly. Other structs/enums like `FlexProps`, `Color`, `FontWeight`, `TextAlignment`, and `SurfaceStyle` use `IntoSignal::into_signal()` to wrap themselves in a zero-overhead `ConstantSignal<T>` when passed as static props.

---

**Next:** [Glossary & Framework Comparison →](./glossary.md)
