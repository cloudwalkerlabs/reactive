# Components & Composition

In Reactive, a component is simply anything that sets up reactive state and child components inside a `SetupContext`:

```rust
pub trait Component {
    fn setup(self: Box<Self>, ctx: &mut SetupContext);
}
```

Because `FnOnce(&mut SetupContext) + 'static` implements `Component` automatically, you rarely need to implement the trait by hand.

---

## Two Ways to Write Reusable Components

### 1. Functions Returning `impl Component` (Pure UI Builders)

When a component doesn't need to create its own signals or read context — it just composes widgets from parameters — return `impl Component`:

```rust
fn stat_badge(title: &'static str, value: impl Signal<Value = String> + 'static) -> impl Component {
    Flex::new(
        FlexProps {
            direction: FlexDirection::Column,
            gap: FlexUnit::Absolute(4),
            ..Default::default()
        }
        .into_signal(),
    )
    .modifier(Modifier::new().paddings(EdgeInsets::all(12)))
    .with_child(move |_| Label::new(title).font_size(12.0))
    .with_child(move |_| {
        Label::new(value)
            .font_size(20.0)
            .font_weight(FontWeight::Bold.into_signal())
    })
}
```

Use it inside any container:

```rust
Flex::new(
    FlexProps {
        direction: FlexDirection::Row,
        gap: FlexUnit::Absolute(12),
        ..Default::default()
    }
    .into_signal(),
)
.with_child(move |_| stat_badge("Total", total_text))
.with_child(move |_| stat_badge("Active", active_text))
```

### 2. Functions Taking `&mut SetupContext` (Stateful Components)

When a component needs local signals, memos, effects, context, or cleanup, accept `ctx: &mut SetupContext` (or return a `move |ctx: &mut SetupContext| { ... }` closure):

```rust
fn counter_card(title: &'static str) -> impl Component {
    move |ctx: &mut SetupContext| {
        let count = ctx.create_signal(0_i32);
        let count_for_label = count.clone();

        ctx.child(
            Flex::new(
                FlexProps {
                    direction: FlexDirection::Row,
                    gap: FlexUnit::Absolute(8),
                    ..Default::default()
                }
                .into_signal(),
            )
            .with_child(move |_| Label::new(title))
            .with_child(move |_| Label::new(move || format!("{}", count_for_label.read())))
            .with_child(move |_| {
                Button::new("+1", move || count.update(count.read() + 1))
            }),
        );
    }
}
```

Notice the lifecycle guarantee: `count` is scoped to `counter_card`'s component node. If `counter_card` is mounted inside a `Show`, each time it mounts it gets a fresh `count`, and when unmounted its effects and views are disposed cleanly.

---

## Understanding `ctx.child()` and `with_child()`

- **`ctx.child(component)`** creates a child `ComponentScope` under `ctx` and runs `component.setup(...)` in it.
- **Container builders** like `Flex::with_child(|ctx| ...)` and `Stack::with_child(|ctx| ...)` call `ctx.child(...)` for you in order, ensuring every child registers its native view with the container's `NativeViewRegistry` in the exact order written.
- **`()`** implements `Component` as a no-op (renders nothing), which is handy for empty branches.
- **`Vec<BoxedComponent>`** also implements `Component`, setting up each element as a child in sequence.

---

## Concrete vs. Platform-Generic Components

By default, `use reactive::prelude::*;` binds `Label`, `Button`, `Flex`, etc. to `DefaultPlatform` (AppKit on macOS, UIKit on iOS, Android on Android, GTK on Linux, WinUI on Windows).

**For application code**, concrete prelude types are the simplest choice:
```rust
use reactive::prelude::*;

fn greeting(name: impl Signal<Value = String> + 'static) -> impl Component {
    Label::new(name)
}
```

**For shared component libraries or headless unit tests** using [`MockPlatform`](../05-app/testing.md), you can make a component generic over `P: Platform`:

```rust
use reactive::core::{Component, IntoSignal, SetupContext, Signal};
use reactive::widgets::{Button, Flex, FlexProps, Label, Platform};

pub fn generic_counter<P: Platform>() -> impl Component {
    move |ctx: &mut SetupContext| {
        let count = ctx.create_signal(0_i32);
        let label_count = count.clone();

        ctx.child(
            P::Flex::new(
                FlexProps {
                    direction: FlexDirection::Row,
                    gap: FlexUnit::Absolute(8),
                    ..Default::default()
                }
                .into_signal(),
            )
            .with_child(move |_| {
                P::Label::new(move || format!("Count: {}", label_count.read()))
            })
            .with_child(move |_| {
                P::Button::new("+", move || count.update(count.read() + 1))
            }),
        );
    }
}
```

### Trade-Offs

| Style | Pros | Cons |
|---|---|---|
| **Concrete (`reactive::prelude::*`)** | Clean signatures, zero turbofish, fast to write | Tied to `DefaultPlatform` (can't instantiate directly with `MockPlatform`) |
| **Generic (`<P: Platform>`)** | Headless unit-testable with `MockPlatform`; reusable across crates | Extra `<P: Platform>` type parameter and `P::Widget` prefixes |

A common pattern is to write core screens or reusable widgets generically over `P: Platform` (so they can be unit-tested with `TestHarness`), and wire them to `DefaultPlatform` at the app's `app!` entry point.

---

**Next:** [Control Flow →](./control-flow.md)
