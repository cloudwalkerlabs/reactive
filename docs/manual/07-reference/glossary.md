# Glossary & Framework Comparison

Coming from SolidJS, React, SwiftUI, or Jetpack Compose? This table maps familiar concepts to their Reactive equivalents.

---

## Concept Mapping

| Concept | Reactive (Rust) | SolidJS | React | SwiftUI | Jetpack Compose |
|---|---|---|---|---|---|
| **Mutable state** | `ctx.create_signal(v)` → `StoredSignal<T>` | `createSignal(v)` | `useState(v)` | `@State` | `remember { mutableStateOf(v) }` |
| **Read-only handle** | `ReadStoredSignal<T>` (`.read_only()`) | Getter `count()` | value | `let` / read-only binding | `State<T>` |
| **Derived (uncached)** | `move \|\| a.read() + b.read()` | `() => a() + b()` | inline expression | computed var | inline expression |
| **Derived (cached)** | `ctx.create_memo(\|\| ...)` | `createMemo(() => ...)` | `useMemo(...)` | — | `derivedStateOf { ... }` |
| **Side effect** | `ctx.create_effect(...)` | `createEffect(...)` | `useEffect(...)` | `.onChange(of:)` | `LaunchedEffect` / `SideEffect` |
| **Cleanup hook** | `ctx.on_cleanup(\|\| ...)` | `onCleanup(...)` | return fn from `useEffect` | `.onDisappear` | `DisposableEffect` |
| **Conditional branch** | `Show`, `Switch`, `Match` + `extract!` | `<Show>`, `<Switch>/<Match>` | `cond && <A/>` | `if` / `switch` | `if` / `when` |
| **Virtualized list** | `List`, `LazyList` | `<For>` (DOM) | FlatList / virtualizer | `List` / `LazyVStack` | `LazyColumn` / `LazyRow` |
| **Scoped DI / Context** | `ContextKey` + `provide_context` / `use_context` | `createContext` / `useContext` | `createContext` / `useContext` | `@Environment` | `CompositionLocal` |
| **Async data** | `ctx.create_resource(...)` (`ResourceState`) | `createResource(...)` | Suspense / TanStack Query | `.task { ... }` | `produceState` |
| **Layout metadata** | `Modifier` + `CommonModifiers` | CSS / style | style / className | View modifiers | `Modifier` |
| **Overlay layout** | `Stack` + `Alignment` | CSS position | View absolute | `ZStack` | `Box` |
| **Linear layout** | `Flex` (`FlexProps`) | Flexbox | Flexbox | `HStack` / `VStack` | `Row` / `Column` |
| **Navigation** | `NavigationStack` + `NavStack<R>` | Router | React Navigation | `NavigationStack` | NavHost / NavController |

---

## Core Reactive Terms

- **Component (`Component` trait)** — Anything that sets up state and child components inside a `SetupContext`. Runs **once** when mounted.
- **`ComponentScope`** — The ownership node in the component tree that holds a component's signals, effects, contexts, cleanup hooks, and child list. Disposing a `ComponentScope` tears down everything beneath it.
- **`ReactiveScope`** — The single runtime owner of all components, dirty signals, and the tick scheduler.
- **Tick** — A single batched execution pass on the platform's main thread that runs dirty effects in tree order and polls woken async futures.
- **`Signal`** — Any type with `.read() -> Value` that participates in automatic dependency tracking.
- **`StoredSignal<T>`** — A mutable, `Rc`-backed signal created with `ctx.create_signal(v)`.
- **`ReadStoredSignal<T>`** — A read-only view of a `StoredSignal<T>`, returned by `.read_only()`, `create_memo`, `create_resource`, `create_stream`, and list row factories.
- **`FunctionTracker`** — Tracks signals read outside of effects (used by `Flex` and `Stack` during native layout passes so layout invalidates automatically when modifiers change).
- **`NativeViewRegistry`** — Context provided by native container widgets (`Flex`, `Stack`, `Window`) so child `NativeView`s can insert and remove themselves from the real platform view hierarchy.
- **`TextEditor`** — The single source of truth for `TextInput` / `SecureInput`, owning UTF-8 text, selection, IME composition, and synchronous edit filters.
- **`MockPlatform` / `TestHarness`** — Headless in-memory backend (`test-utils` feature) for unit testing components with `cargo test`.

---

**Back to:** [Table of Contents](../README.md)
