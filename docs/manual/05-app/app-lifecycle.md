# App Lifecycle & State Survival

Desktop apps typically create one window at startup and keep it alive until exit. Mobile platforms are different:

- **Android** destroys and recreates your `Activity` on configuration changes (screen rotation, dark mode toggle, font scaling, multi-window resize) while keeping the process alive.
- **iOS** can disconnect a `UIWindowScene` in the background to reclaim memory and reconnect it later.

If your signals and async resources were created inside the view tree, they would be wiped out every time the OS recreates the host view!

---

## Concept & Trade-Offs: Splitting `state` and `view`

Reactive's `app!` macro supports an explicit two-tier root:

```rust
reactive::app!(state = setup_state, view = setup_view);
```

```mermaid
flowchart TD
    State["setup_state(ctx)\nRuns ONCE per process\n(Auth, stores, NavStack, Resources,\nprovide_context(&APP_STATE, ...))"]
    State --> View1["setup_view(ctx) #1\nNative views & Window"]
    View1 -.->|"Android Activity recreated\nor iOS scene reconnected"| View2["setup_view(ctx) #2\nFresh native views,\nsame shared state!"]
    State --> View2
```

### Pros
- **Survives Activity recreation & scene reconnection cleanly.** Anything provided via `provide_context` / `set_static_context` in `setup_state` remains alive and accessible to every newly built `setup_view`.
- **Clean separation of concerns.** App-level domain state (repositories, auth tokens, navigation state, long-lived resources) is decoupled from view-level UI state (open tooltips, temporary animations).

### Cons & Gotchas
- **Never create native views inside `setup_state`.** On mobile, there is no `Activity` or `UIWindowScene` yet when `setup_state` runs. Put only signals, memos, resources, and contexts in `setup_state`; build `Window` and widgets in `setup_view`.

---

## Example: State-Preserving App

```rust
use reactive::core::ContextKey;
use reactive::prelude::*;

#[derive(Clone)]
struct AppState {
    counter: StoredSignal<i32>,
}

static APP_STATE: ContextKey<AppState> = ContextKey::new();

reactive::app!(state = setup_state, view = setup_view);

fn setup_state(ctx: &mut SetupContext) {
    let counter = ctx.create_signal(0_i32);
    ctx.set_static_context(&APP_STATE, AppState { counter });
}

fn setup_view(ctx: &mut SetupContext) {
    let state = ctx
        .use_context(&APP_STATE)
        .expect("APP_STATE provided in setup_state")
        .read();

    let count_label = state.counter.clone();
    let count_btn = state.counter.clone();

    ctx.child(Window::new(
        "Resilient Counter",
        move |ctx: &mut SetupContext| {
            ctx.child(
                Flex::new(
                    FlexProps {
                        direction: FlexDirection::Column,
                        gap: FlexUnit::Absolute(12),
                        ..Default::default()
                    }
                    .into_signal(),
                )
                .modifier(Modifier::new().paddings(EdgeInsets::all(24)))
                .with_child(move |_| {
                    Label::new(move || format!("Count: {}", count_label.read()))
                })
                .with_child(move |_| {
                    Button::new("Increment", move || {
                        count_btn.update(count_btn.read() + 1);
                    })
                }),
            );
        },
        360.0,
        200.0,
    ));
}
```

Rotate your Android emulator or reconnect an iOS scene: `setup_view` rebuilds the native views, and `Count` stays right where you left it.

---

## Observing `APP_LIFECYCLE`

Reactive provides `APP_LIFECYCLE: ContextKey<AppLifecycle>` automatically:

```rust
pub enum AppLifecycle {
    Active,     // Foreground and interactive
    Inactive,   // Transitioning / covered by system overlay (e.g., app switcher, phone call)
    Background, // Not visible; pause timers, flush drafts to disk
}
```

Read it from context in `setup_state` or `setup_view`:

```rust
if let Some(lifecycle) = ctx.use_context(&APP_LIFECYCLE) {
    ctx.create_effect(move |_scope, prev: Option<AppLifecycle>| {
        let current = lifecycle.read();
        if prev != Some(current) && current == AppLifecycle::Background {
            flush_unsaved_drafts();
        }
        current
    });
}
```

- Inside `setup_view`, `APP_LIFECYCLE` reflects that specific host window/scene's state.
- Inside `setup_state`, `APP_LIFECYCLE` reflects the most active host across the app.

---

**Next:** [Assets & Resources →](./resources-and-assets.md)
