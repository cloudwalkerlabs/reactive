# Reactive User Manual

Welcome to the **Reactive** manual — a guide to building cross-platform native apps in Rust with fine-grained reactivity.

Reactive combines a **SolidJS-style reactive runtime** with **direct native views** across macOS (AppKit), iOS (UIKit), Android (View system), Linux (GTK 4), and Windows (WinUI 3). There is no Virtual DOM, no shadow layout tree, and no custom pixel renderer: your components run once to wire signals straight into real platform widgets.

If you are new to Reactive, read [Part 1](./01-welcome/README.md) and [Part 2](./02-reactivity/signals.md) in order. Part 1 introduces the mental model and core trade-offs; later chapters focus directly on building with each primitive and widget.

---

## Table of Contents

### 1. Introduction & Getting Started
- [What is Reactive?](./01-welcome/README.md) — Overview, supported platforms, and how to read this manual
- [Thinking in Fine-Grained Reactivity](./01-welcome/thinking-in-reactive.md) — The mental model, direct native views vs. VDOM/custom renderers, and key trade-offs
- [Quick Start](./01-welcome/getting-started.md) — Installing `cargo reactive`, creating a project, and building your first interactive app

### 2. Core Reactivity
- [Signals](./02-reactivity/signals.md) — `StoredSignal`, `ReadStoredSignal`, `Signal`, `IntoSignal`, and `.map_value()`
- [Derived State & Memos](./02-reactivity/derived-state.md) — Computed closures vs. `create_memo` and when to cache
- [Effects & Lifecycle](./02-reactivity/effects-and-lifecycle.md) — `create_effect`, `on_cleanup`, component ownership, and the tick loop
- [Components & Composition](./02-reactivity/components-and-composition.md) — `SetupContext`, `Component`, reusable helpers, and platform-generic components
- [Control Flow](./02-reactivity/control-flow.md) — `Show`, `Switch`, `Match`, and `extract!`
- [Context](./02-reactivity/context.md) — `ContextKey`, `provide_context`, `set_context`, and `use_context`
- [Async: Resources & Streams](./02-reactivity/async.md) — `create_resource`, `ResourceState`, `create_stream`, and Tokio integration

### 3. Building UI: Layout, Styling & Widgets
- [Everyday Widgets](./03-ui/widgets-overview.md) — `Window`, `Label`, `Button`, `Pressable`, `Image`, `Divider`, `Toggle`, `Slider`, `Picker`, `ProgressIndicator`
- [Layout: Flex, Stack & ScrollView](./03-ui/layout.md) — Flexbox with Taffy, `Stack` overlays, `ScrollView`, and reactive layout invalidation
- [Modifiers, Styling & Theming](./03-ui/modifiers-and-styling.md) — `Modifier`, `CommonModifiers`, `SurfaceStyle`, `Color`, dark mode (`COLOR_SCHEME`), `ThemeProvider` / `Theme`, and safe areas (`CONTENT_INSETS`)
- [Text Editing & Forms](./03-ui/text-input.md) — `TextInput`, `SecureInput`, `TextEditor`, edit filtering, selection, IME composition, and `FocusHandle`
- [Lists & LazyList](./03-ui/lists.md) — Virtualized lists, `LazyList` sections, `ListData` (`Rc<[T]>`), diffing, row recycling, and `ListState`

### 4. Navigation & Overlays
- [NavigationStack & TabView](./04-navigation/navigation-and-tabs.md) — Multi-screen navigation, route-scoped state, and tab bars
- [Sheets, Alerts & Context Menus](./04-navigation/modals-and-menus.md) — Modal sheets, native alerts, and context menus

### 5. Production App Concerns
- [App Lifecycle & State Survival](./05-app/app-lifecycle.md) — `app!(state = ..., view = ...)`, Android/iOS host recreation, and `APP_LIFECYCLE`
- [Assets & Resources](./05-app/resources-and-assets.md) — Bundling and loading static assets with `resources` and `resources-build`
- [Accessibility & Localization](./05-app/accessibility-and-i18n.md) — `Accessibility`, `AccessibilityRole`, RTL (`LAYOUT_DIRECTION`), and `LOCALE`
- [Testing Components](./05-app/testing.md) — Headless UI testing with `MockPlatform` and `TestHarness`

### 6. Native Escape Hatches & Platform Guides
- [Native Escape Hatches](./06-native/native-views.md) — Dropping down to `reactive::platform`, `NativeView`, and embedding Reactive inside existing native apps (`mount_view`)
- [Building, Ejecting & Platform Setup](./06-native/ejecting-and-packaging.md) — `cargo reactive` workflows, `Cargo.toml` metadata, ejecting native projects, and platform notes

### 7. Reference
- [Common Pitfalls & FAQ](./07-reference/pitfalls.md) — Losing reactivity, borrow rules, list cloning, and platform quirks
- [Glossary & Framework Comparison](./07-reference/glossary.md) — Concept mapping from SolidJS, React, SwiftUI, and Jetpack Compose

---

## Companion Examples & Progressive Demos

### Progressive Documentation Demos (`demos/` standalone workspace)

A standalone Cargo workspace in [`demos/`](../../demos/README.md) walks through Reactive from a minimal starter app to an async-loading endless `LazyList` and headless testing:

- [`demos/counter-demo`](../../demos/counter-demo/src/lib.rs) — Minimal starter app: `reactive::app!`, `StoredSignal`, computed closures vs. `create_memo`, `Show`, and `SurfaceStyle`
- [`demos/form-demo`](../../demos/form-demo/src/lib.rs) — Account setup form: `TextInput`, `SecureInput`, `FocusHandle`, `Picker`, `Toggle`, `ScrollView`, `Alert`, `ContextKey`, `COLOR_SCHEME`, and `Accessibility`
- [`demos/async-search-demo`](../../demos/async-search-demo/src/lib.rs) — Live Hacker News Algolia search: `create_resource` + `ResourceState` stale-while-revalidate, `create_stream`, Tokio integration, and `Match` + `extract!`
- [`demos/endless-feed-demo`](../../demos/endless-feed-demo/src/lib.rs) — Async-loading endless `LazyList` backed by the live Hacker News Algolia API: `LazyList` sections (`item`, `items_keyed`, `item_when`), `ListState::visible_range()` infinite scroll, `NavigationStack`, `ContextMenu`, and `app!(state = ..., view = ...)`
- [`demos/notes-demo`](../../demos/notes-demo/src/lib.rs) — Platform-generic `fn<P: Platform>` components, `ContextKey` store, `APP_LIFECYCLE`/`LOCALE`/`LAYOUT_DIRECTION`, and headless `MockPlatform` + `TestHarness` tests

### Focused Widget Showcases (`examples/`)

- [`examples/flex-demo`](../../examples/flex-demo/src/lib.rs) — Flexbox layout, responsive modifiers, and `Show`
- [`examples/widgets-demo`](../../examples/widgets-demo/src/lib.rs) — Everyday controls, `Stack` alignment, `SurfaceStyle`, `COLOR_SCHEME`, `CONTENT_INSETS`, and a themed Settings reference screen (`ThemeProvider`, palette switching, nested overrides)
- [`examples/text-demo`](../../examples/text-demo/src/lib.rs) — `TextEditor`, edit filtering, app-side edits, and live selection/composition inspection
- [`examples/list-demo`](../../examples/list-demo/src/lib.rs) — Vertical/horizontal `List`, `LazyList`, `ListComparator`, `ListState` scrolling, and memos
- [`examples/navigation-demo`](../../examples/navigation-demo/src/lib.rs) — `NavigationStack`, `TabView`, `Sheet`, `Alert`, and `ContextMenu`

For internal design notes, architecture principles, and the project roadmap, see [`docs/README.md`](../README.md).
