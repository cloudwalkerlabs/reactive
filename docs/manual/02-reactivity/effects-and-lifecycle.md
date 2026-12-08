# Effects & Lifecycle

Signals hold data; **effects** are how data changes cause side effects in the outside world — updating a native view property, logging, saving preferences, or syncing with an external API.

Most of the time you won't write `create_effect` directly for UI because widgets bind their props with effects internally. Understanding how effects, cleanup, and the tick loop work will help you whenever you write custom side effects or debug update timing.

---

## Creating an Effect

`ctx.create_effect` takes a closure `FnMut(&ReactiveScope, Option<T>) -> T`:

```rust
let query = ctx.create_signal(String::new());

ctx.create_effect(move |_scope, prev: Option<String>| {
    let current = query.read();
    if prev.as_deref() != Some(current.as_str()) {
        println!("Search query changed to: {current}");
    }
    current
});
```

Key behaviors:
1. **Runs immediately on creation.** The first run receives `prev = None`, executes the body, and records every signal `.read()` during that run.
2. **Carries state between runs.** Whatever `T` you return is passed back as `Some(prev)` on the next run. If you don't need previous state, simply return `()`.
3. **Dynamic dependencies.** Dependencies are re-captured on every run. If a branch stops reading a signal, the effect automatically unsubscribes from it.
4. **Zero-dependency optimization.** If an effect reads *no* signals on its first run, the runtime moves it to an inert list so it never runs again (it is kept only until component cleanup).

### Trade-Offs: Effects vs. Derived State

> **Rule of thumb:** Never use `create_effect` to copy one signal into another signal (`effect: b.update(a.read() * 2)`). Use a derived closure or [`create_memo`](./derived-state.md) instead.

Writing to a signal inside an effect creates extra tick cycles and makes dataflow harder to trace. Reserve `create_effect` for genuine side effects (I/O, native API calls, logging, imperative controllers like `ListState::scroll_to`).

---

## Cleanup with `on_cleanup`

Register teardown logic on the current component with `ctx.on_cleanup`:

```rust
fn timer_listener(ctx: &mut SetupContext) {
    let handle = subscribe_external_events();
    ctx.on_cleanup(move || {
        handle.unsubscribe();
    });
}
```

When a component is disposed (for example, a [`Show`](./control-flow.md#show) branch flips to `false`, a [`NavigationStack`](../04-navigation/navigation-and-tabs.md) route is popped, or a recycled list row is dropped):
1. All child components are disposed recursively.
2. Active and inert effects are dropped.
3. Registered `on_cleanup` callbacks run.
4. Native views owned by those components unregister and remove themselves from their parent native container.

---

## How the Tick Loop Works

Updating a signal does **not** run subscriber effects synchronously inside `.update()`. Instead, Reactive batches updates into a **tick** scheduled on the platform's main thread (GCD on macOS/iOS, `ALooper` on Android, GLib main loop on GTK, `DispatcherQueue` on WinUI):

```mermaid
sequenceDiagram
    participant App as Event Handler (e.g. Button click)
    participant Sig as DirtySignalSet
    participant Loop as Platform Main Loop
    participant Tick as ReactiveScope::tick()

    App->>Sig: a.update(1)
    Sig->>Loop: schedule tick (once)
    App->>Sig: b.update(2)
    Note over App,Sig: Already scheduled — batched!
    Loop->>Tick: run tick on main thread
    Tick->>Tick: Phase 1: Collect subscribed components in tree order
    Tick->>Tick: Phase 2: Run dirty effects & poll woken futures
```

### Why Batched Ticks?

**Pros:**
- **Automatic batching.** Updating three signals in a button click handler triggers **one** tick, not three intermediate inconsistent UI states.
- **No re-entrant `RefCell` panics.** Because effects don't execute synchronously inside `.update()`, your event handler finishes cleanly before effects run.
- **Idle-free.** Writing to a signal with no active subscribers doesn't even wake the platform scheduler.

**Cons:**
- **Effects are asynchronous to the current call stack.** Immediately after `count.update(5)`, `count.read()` returns `5`, but downstream effects (and native view updates) will run on the upcoming tick — not on the very next line of your click handler. (In tests, [`TestHarness::tick()`](../05-app/testing.md) advances the tick explicitly.)

---

## Layout Tracking (`FunctionTracker`)

Unlike widget props (which use `create_effect`), layout modifiers on `Flex` and `Stack` are read lazily during the platform's own measure/layout pass via `ctx.create_fn_tracking`. When any signal read during layout changes, the tick invalidates the native container's layout so the platform re-measures it on the next frame. You only need `create_fn_tracking` directly if you are building a custom native container view.

---

**Next:** [Components & Composition →](./components-and-composition.md)
