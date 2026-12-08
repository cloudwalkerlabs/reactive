# Thinking in Fine-Grained Reactivity

Before learning individual APIs, it helps to understand the mental model behind Reactive. If you have used React, SwiftUI, Flutter, or Jetpack Compose, one shift matters above all else:

> **Components run once to build a reactive graph. Signals — not components — re-run when state changes.**

---

## Setup Once, Update Directly

In Virtual DOM and declarative-rebuild frameworks (React, SwiftUI, Flutter), state changes re-execute your component function to produce a new description of the UI, which the framework then diffs against the previous one to figure out what changed.

In Reactive (just like SolidJS), a component's setup function runs **once**. Inside setup, you create signals and bind them to native views. When a signal changes later, only the specific effects or layout passes that read that signal execute:

```mermaid
flowchart LR
    subgraph VDOM["Tree-Diffing Model (React / Flutter)"]
        direction TB
        S1["State changes"] --> R1["Re-run component tree"]
        R1 --> D1["Diff old vs. new tree"]
        D1 --> P1["Patch native views"]
    end

    subgraph FineGrained["Fine-Grained Model (Reactive / SolidJS)"]
        direction TB
        S2["Signal updated"] --> E2["Notify subscribed effects"]
        E2 --> P2["Update native view property directly"]
    end
```

### Pros of Fine-Grained Reactivity

- **O(subscribers) updates, not O(subtree).** Updating a progress bar inside a complex screen touches only the progress bar, regardless of how deep the component tree is.
- **Predictable lifecycles.** Because setup runs once, creating a signal, spawning an async resource, or attaching a native callback never needs dependency arrays (`useEffect(..., [a, b])`) or `remember {}` caches to survive re-renders.
- **Native view identity is naturally stable.** A `TextInput` or `List` is created once and stays alive until its enclosing `Show` / `Switch` / `Match` branch or screen is actually removed.

### Cons and Trade-Offs

- **You must keep reads inside reactive scopes.** If you write `let n = count.read(); Label::new(format!("Count: {n}"))`, `count.read()` runs once during setup and produces a static `String` — the label will **never** update. You must pass a reactive closure `Label::new(move || format!("Count: {}", count.read()))` instead.
- **Control flow needs explicit components.** Plain Rust `if count.read() > 0 { ... }` runs only during setup. Dynamic branches use [`Show`](../02-reactivity/control-flow.md#show), [`Switch`](../02-reactivity/control-flow.md#switch), or [`Match`](../02-reactivity/control-flow.md#match-and-extract).
- **Cloning handles in Rust.** Rust closures take ownership of captured values (`move || ...`). Because `StoredSignal<T>` and `ReadStoredSignal<T>` are cheap reference-counted (`Rc`) handles, you will often clone a signal handle before moving it into a closure. This is idiomatic and costs only a pointer increment.

---

## Direct Native Views vs. Custom Renderers

Most cross-platform UI frameworks fall into one of three architectures:

| Approach | Examples | How UI is rendered |
|---|---|---|
| **Custom pixel renderer** | Flutter, iced, egui | Draws every pixel with Skia/Impeller/wgpu; reimplements text editing, scrolling, accessibility |
| **Shadow tree + native bridge** | React Native | Maintains a separate JS/C++ shadow tree and syncs diffs across a bridge to native views |
| **Direct native ownership** | **Reactive** | Rust components own real platform views directly (`NSView`, `UIView`, `android.view.View`, `gtk4::Widget`, WinUI `UIElement`) |

### Why Reactive Chooses Direct Native Views

**Pros:**
- **Authentic platform feel for free.** Native text selection, IME composition, spellcheck, scroll physics, VoiceOver/TalkBack/Narrator accessibility, system fonts, and dark mode work out of the box because the views *are* native.
- **Small binary & low overhead.** No bundled 2D rendering engine, no JavaScript runtime, and no shadow-tree diffing layer.
- **Seamless native interop.** Native views live in the same view hierarchy and layout pass as Reactive widgets, so embedding a platform-specific view (or embedding Reactive in an existing app) requires no bridge or texture sharing.

**Cons:**
- **Not pixel-identical across platforms.** A `Button`, `Slider`, or `Picker` looks like macOS on macOS, iOS on iOS, Android on Android, GTK on Linux, and WinUI on Windows. If your design requires identical custom chrome on every OS, a custom renderer gives you more control.
- **Platform constraints leak through.** Native platforms have real quirks (e.g., Android Activity recreation, iOS scene reconnection, AppKit vs. UIKit text delegates). Reactive smooths over the common 80%, while exposing explicit tools (`app!(state = ..., view = ...)`, `WINDOW_INSETS`, `TextEditor`) where platform semantics matter.
- **Layout lives in real container views.** Modifiers compile down to layout metadata (like Taffy flexbox properties) or native view properties rather than arbitrary shader/gesture layers on every node.

---

## The Ownership Tree

Every component you create via `ctx.child(...)` registers a node in Reactive's **component ownership tree**. Signals, effects, memos, resources, contexts, and native views created inside a `SetupContext` are owned by that component:

```mermaid
flowchart TD
    Root["App Root (State Scope)"] --> Win["Window"]
    Win --> Flex["Flex Container"]
    Flex --> Show["Show (conditional)"]
    Show -->|"when true"| Panel["Details Panel"]
    Panel --> Eff["Effect: bind label text"]
    Panel --> Res["Resource: fetch profile"]
    Panel --> Native["Native Label View"]
```

When `Show` switches from `true` to `false`:
1. The `Details Panel` component scope is **disposed**.
2. Its `Effect`s stop tracking and are dropped.
3. Its in-flight `Resource` future is cancelled/dropped.
4. Its `on_cleanup` callbacks run — which unregisters and removes the native `Label` view from its parent container.

You rarely have to manually unsubscribe from signals or tear down views: tying reactive state to the component tree handles cleanup automatically.

---

## Passing Signals, Not Values

In Reactive, widget props accept any type implementing [`Signal`](../02-reactivity/signals.md) rather than a plain value. That means the **same** API accepts:

1. **Static literals & primitives** — `Label::new("Hello")`, `.font_size(16.0)`
2. **Stored signals** — `Toggle::new(enabled.clone(), ...)`
3. **Computed closures** — `Label::new(move || format!("Total: {}", total.read()))`
4. **Mapped signals** — `enabled.clone().map_value(|on| if on { "On" } else { "Off" }.into())`
5. **Constant structs/enums via `.into_signal()`** — `Flex::new(FlexProps::default().into_signal())`

This unified `Signal` trait is what lets static and reactive UI share one clean syntax without macros or code generation.

---

**Next:** [Quick Start →](./getting-started.md)
