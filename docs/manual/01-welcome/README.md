# What is Reactive?

**Reactive** is a cross-platform native UI framework written in Rust. You write your app once in a single Rust crate, and it compiles to real native platform widgets on every target:

| Target | Native Backend |
|---|---|
| **macOS** | AppKit (`NSView`, `NSCollectionView`, `NSTextView`, …) — or GTK 4 with the `gtk` feature |
| **iOS** | UIKit (`UIView`, `UICollectionView`, `UITextView`, …) |
| **Android** | Android View system (`View`, `RecyclerView`, `EditText`, …) via JNI |
| **Linux** | GTK 4 (4.12+) |
| **Windows** | WinUI 3 (Windows App SDK) |

## Design Philosophy

Reactive is built on three core ideas (see [Architecture Principles](../../architecture-principles.md) for the full design rationale):

1. **Fine-grained reactivity, no Virtual DOM.** Inspired by [SolidJS](https://www.solidjs.com/), a component's setup function runs **once**. Signals wire directly to individual native view properties, so updating a counter updates only that label's text — never diffing a tree of widget descriptions.
2. **A shared cross-platform vocabulary for the common 80%.** Layout (`Flex`, `Stack`, `ScrollView`), controls (`Label`, `Button`, `TextInput`, `Toggle`, `Slider`, `Picker`), virtualized `List`/`LazyList`, navigation (`NavigationStack`, `TabView`), and modals (`Sheet`, `Alert`, `ContextMenu`) work across every backend through one API.
3. **First-class native escape hatches.** Because every widget is a real native view participating in the platform's own layout pass, you can embed a native `MKMapView`, `SurfaceView`, or custom `NSView` inside a Reactive `Flex` — or mount a Reactive subtree inside an existing iOS, Android, or macOS app.

## What Makes a Reactive App Look Like?

```rust
use reactive::prelude::*;

reactive::app!(app);

fn app(ctx: &mut SetupContext) {
    let count = ctx.create_signal(0_i32);

    ctx.child(Window::new(
        "Counter",
        move |ctx: &mut SetupContext| {
            let count_for_label = count.clone();
            let count_for_btn = count.clone();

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
                    Label::new(move || format!("Count: {}", count_for_label.read()))
                })
                .with_child(move |_| {
                    Button::new("Increment", move || {
                        count_for_btn.update(count_for_btn.read() + 1);
                    })
                }),
            );
        },
        360.0,
        200.0,
    ));
}
```

Notice what happens when you click **Increment**:
- `app` does **not** run again.
- `Window`, `Flex`, and `Button` are **not** recreated or diffed.
- Only the `Label`'s text effect re-runs and calls the platform's native text setter.

## How to Read This Manual

- **Start with the mental model:** [Thinking in Fine-Grained Reactivity](./thinking-in-reactive.md) explains *why* Reactive works this way, what it gives you, and what trade-offs it makes.
- **Get hands-on:** [Quick Start](./getting-started.md) walks through `cargo reactive` and running your first app.
- **Learn the runtime:** [Part 2: Core Reactivity](../02-reactivity/signals.md) covers signals, memos, effects, control flow, context, and async resources.
- **Build real interfaces:** [Part 3: Building UI](../03-ui/widgets-overview.md) and [Part 4: Navigation & Overlays](../04-navigation/navigation-and-tabs.md) cover widgets, layout, forms, lists, and multi-screen flows.

---

**Next:** [Thinking in Fine-Grained Reactivity →](./thinking-in-reactive.md)
