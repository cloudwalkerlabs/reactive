# AGENTS.md

This file provides guidance to coding agents (Codex, Claude Code) working in this repository. `CLAUDE.md` imports it.

## Design Intent

Before making API-shaping or runtime-architecture changes, read [docs/architecture-principles.md](docs/architecture-principles.md).

That document captures the intended direction for:
- SolidJS-style fine-grained reactivity without a virtual DOM
- shared cross-platform widget APIs
- first-class native-view escape hatches
- why the project should prefer direct native view ownership over a React Native-style shadow tree

## Build & Test Commands

```bash
cargo build                          # Build all
cargo test                           # Run all tests
cargo test <test_name>               # Run a single test
cargo test --lib                     # Library tests only
```

Format code with `cargo fmt` after changes.

## Workspace Structure

Rust workspace crates plus Android Gradle support:

```
core/                     — Core reactive framework (primary logic)
ui-core/                  — Cross-platform widget traits plus platform backends
resources/                — Runtime resource loading infrastructure
resources-build/          — Build-time resource utilities
reactive/                 — App-facing facade: re-exports, DefaultPlatform, prelude, `app!` entry macro
cargo-reactive/           — `cargo reactive` CLI: new/run/build/eject; Gradle and Xcode project templates
examples/flex-demo/       — Shared flex demo app (desktop, Android, iOS) built with `cargo reactive`
examples/list-demo/       — Shared list demo app: vertical and horizontal lists with inserts, removes, moves and content changes
examples/text-demo/       — Shared text input demo: a TextEditor with an edit filter, app-side edits and the model shown beside the view
examples/widgets-demo/    — Shared demo of the smaller widgets: a slider driving a progress bar, a spinner, and a Stack stepping through every alignment
android-lib/              — Java support classes for the Android backend
reactive-gradle-plugin/   — `io.cloudwalkerlabs.reactive.android` Gradle plugin: cargo-ndk per variant, adds android-lib
```

`ui-core` owns the platform-specific UI modules behind feature gates:

```
ui-core/src/widgets/      — Shared widget traits, modifiers, list diffing, Taffy bridge
ui-core/src/apple/        — Shared Apple helpers such as action targets
ui-core/src/appkit/       — macOS AppKit backend
ui-core/src/uikit/        — iOS UIKit backend
ui-core/src/android/      — Android View-system backend (JNI)
ui-core/src/gtk/          — GTK backend
ui-core/src/winui/        — Windows WinUI 3 backend (Windows App SDK)
```

## Core Architecture (`core/`)

This is a fine-grained reactive component framework in Rust, inspired by SolidJS.

### Signal System

**Signal trait** (`signal/mod.rs`) — Object-safe trait with `read(&self) -> Self::Value`.

Implementations:
- **Primitive/String types** — implement `Signal` directly (no allocation)
- **`StoredSignal<T>`** (`signal/stored.rs`) — Mutable heap-allocated signal. Wraps `Rc<SignalInner<T>>` where `SignalInner` holds `RefCell<T>` + `WeakReactiveScope`. Pointer address is the stable `SignalId`. `update()` / `set_and_notify_changes()` / `update_if_changes()` mark dirty.
- **`ReadSignal<T>`** — Read-only handle wrapping `StoredSignal<T>`; returned from effects/resources/memos
- **`Fn() -> T`** — Any function is a computed signal (lazily re-evaluated)
- **`ConstantSignal<T>`** — Wrapper for constants; `into_signal()` converts any `Clone` type
- **`SignalExt`** (`signal/ext.rs`) — Adds `.map()` for transformation, `.boxed()` for type erasure

### ReactiveScope

`ReactiveScope` is `Rc<RefCell<ReactiveScopeData>>` (cheap to clone). Single owner of all reactive state.

**`ReactiveScopeData` fields**:
- `components: SlotMap<ComponentId, ComponentScope>` — Flattened tree
- `root: Vec<ComponentId>`
- `dirty_signals: DirtySignalSet` — Sorted dirty signal IDs + scheduler waker
- `active_signal_tracker: ActiveSignalTracker` — Automatic dependency capture

**Key methods**: `create_signal()`, `create_child_component()`, `dispose_component()`, `tick()`, `setup_child()`

### Component System

**`Component` trait** (`component.rs`):
- `fn setup(self: Box<Self>, ctx: &mut SetupContext)` — Consuming setup with object safety
- Blanket impls: `FnOnce(&mut SetupContext)` is a component; `()` is no-op; `Vec<BoxedComponent>` sets up each child

**`SetupContext`** — Wraps `(ReactiveScope, ComponentId)`. Public API for component setup. All methods take `&self`. Provides:
- `create_signal()`, `create_effect()`, `create_memo()`, `create_resource()`, `create_stream()`
- `provide_context()`, `use_context()`
- `new_child()`, `child()`, `on_cleanup()`, `scope()`

**`ComponentScope`** (`component_scope.rs`) — Stored in the SlotMap:
- `parent: Option<ComponentId>`, `children: Vec<ComponentId>`
- `active_effects: Vec<Effect>` — Effects with dependencies or in-flight futures
- `inert_effects: Vec<BoxedEffectFn>` — Zero-dependency effects (run once, kept for cleanup)
- `cleanup: Vec<Box<dyn FnOnce()>>`
- `context: HashMap<ContextKeyId, BoxedStoredSignal>`

### Effects, Memos, Resources

**Effects** (`reactive_scope/effects.rs`):
- Closure: `FnMut(&ReactiveScope, Option<T>) -> T` (receives prior value)
- Dependencies auto-tracked via `ActiveSignalTracker`; runs immediately on creation

**Memos**: `create_memo(ctx, fn)` → `ReadSignal<T>`. Derived cached signal, re-runs when dependencies change.

**Resources** (`reactive_scope/resources.rs`):
- `create_resource(ctx, input_signal, async_fn)` → `ReadSignal<ResourceState<T>>`
- `ResourceState<T> = Loading(Option<T>) | Ready(T)` — carries last value during loads
- Input change during in-flight future immediately resets to `Loading`

**Streams**: `create_stream(ctx, initial, input, stream_fn)` → `ReadSignal<T>`. Integrates `Stream<Item=T>`.

### Tick Loop (`reactive_scope/tick.rs`)

Two-phase execution to avoid nested borrows:

1. **Collect** — Look up components subscribed to dirty signals, add components with woken futures, and visit these components in tree order
2. **Execute** — Run dirty effects with `&ReactiveScope` available; poll in-flight futures via custom `Waker`; push effects back

Effects are physically moved out of `ComponentScope.active_effects` via `extract_if` during tick, executed, then pushed back. No `Option`-wrapping needed.

**Waker**: Each future gets a `FutureWaker` that sets an `Arc<AtomicBool>` flag, queues the owning component, and calls the scheduler waker (e.g., GCD on macOS).

### Dependency Tracking (`reactive_scope/trackers.rs`)

**`FunctionTracker`** (`reactive_scope/effects.rs`, from `SetupContext::create_fn_tracking`) — tracks signals read by code outside any effect (platform layout passes) via `run_tracking(f)`. Reads accumulate across runs; when one changes, the tick clears the set and calls the callback once. State lives in `ComponentScope.fn_trackings` and dies with the component.

**`DirtySignalSet`** holds dirty signal IDs, the scheduler waker, and a reverse index from each signal to its subscribed components. Writes with no subscribers skip the scheduler wake.

**`ActiveSignalTracker`**: Stack of `SortedVec<SignalId>` tracking contexts. `on_accessed(id)` records accesses. `run_tracking(f)` push/run/pop, returns accessed signals.

**`SortedVec`** (`sorted_vec.rs`): Sorted for O(n+m) intersection. `intersects()` uses binary search for small sets, two-pointer merge otherwise.

### Context System (`reactive_scope/context.rs`)

- `ContextKey<T>` — Zero-size static type marker; pointer address is identity
- `provide_context(key, value)` → `StoredSignal<T>` — Stored in component's context HashMap
- `use_context(key)` → `Option<ReadSignal<T>>` — Walks parent chain

### Built-in Components (`components/`)

- **`Switch`** — Multi-branch conditional rendering; tracks `ActiveBranch = Case(usize) | Fallback`; disposes old branch on switch
- **`Show`** — Thin wrapper over Switch for boolean conditions
- **`Match`** (`match_component.rs`) — Pattern-matching over enum values. Per-case extractor `&mut T → Option<E>` (uses `std::mem::take`); per-case factory `ReadSignal<E> → BoxedComponent`. Rebuilds only on branch change; extracted value propagates through signal otherwise. `extract!` macro simplifies extractor syntax.

## UI Core (`ui-core/`)

`ui-core` provides the shared widget API and all current platform backends. Platform modules are feature- and target-gated in `ui-core/src/lib.rs`.

### Shared Widgets (`ui-core/src/widgets/`)

- **Widget traits** — `Button`, `Label`, `TextInput`, `Image`, `Slider`, `ProgressIndicator`, `Stack`, `Flex`, `List`, `Window`, and `Platform`
- **`NativeView<BN, N>`** (`widgets/native.rs`) — Generic component wrapper. Creates a platform view, registers it with the nearest `NativeViewRegistry`, binds reactive props, and unregisters on cleanup.
- **`Prop<FrameworkType, Target, ValueType>`** (`prop.rs`) — Static prop descriptor wrapping a setter function. `bind()` creates an effect that applies the signal value to the native target.
- **Modifiers** — `Modifier` / `ModifierKey` plus common size and padding modifiers. `SizeSpec::Fixed` maps to Taffy `Dimension::length`; unspecified maps to `auto`.
- **Flex layout** — Shared `FlexProps` and item modifier keys (`flex_grow`, `flex_shrink`, `flex_basis`, `align_self`) feed into the Taffy-backed layout bridge.
- **Stack** (`stack.rs`) — `StackLayout<V>` is the layout every native Stack shares: children in component order (drawing order), each at its fixed size or measured size (at most the stack's), the stack as large as its largest child, children placed by `Alignment::offset`. Backends host it in a container view and run it under a `FunctionTracker`.
- **Lists** (`list.rs`, `list_diff.rs`) — the `List` trait (data signal + per-item factory taking a `ReadStoredSignal<I>`, optional `ListComparator`). Backends keep the data signal's value as `ListItems` (no per-item copy; list data should be cheap to clone, e.g. `Rc<[T]>`) to diff against and to serve binds. They share `ListRow` (sets up one row component under the list, captures its native view through a private registry, disposes on drop, and takes recycled items through `set_item`) and `row_content::<Flex>` (wraps a row in a column Flex so it has exactly one view). `diff()` returns `DiffOp`s; `DiffResult::old_index_for_new` maps each new item to the old one it continues, and `sequential_updates()` turns that into in-order remove/insert/move/change steps (what `RecyclerView` notifications need).
- **`LazyList`** (`lazy_list.rs`) — Compose-style sections over any `List`: `LazyList::new(|list| { list.item(..).items(..).items_keyed(..).items_count(..).item_when(..); })`. The builder runs once; sections change through their signals. Built only on the `List` trait (no backend code): sections flatten into `LazyEntry`s (section, index, the section's held snapshot), entries of different sections never compare as the same item, and each row is a `SectionRow` that rebuilds its content only when a reused row moves to another section. The facade exports `LazyList` for the default platform.
- **Text editing** (`text_editor.rs`, `text_input.rs`) — `TextInput::new(TextEditor)`. `TextEditor` owns the text, selection and IME composition (UTF-8 byte offsets) and is the source of truth: backends call `propose_edit` / `propose_selection` synchronously from native callbacks and apply the answer, and replay app edits from `changes_since(revision)` as range edits. Compositions are accepted while marked and filtered as a whole by `end_composition`. Background: [docs/text-editing-research.md](docs/text-editing-research.md).
- **Encoding** (`encoding.rs`) — Helpers for platform text offset conversions between UTF-8 bytes (the editor's unit), UTF-16 code units (Apple/Android) and Unicode codepoints (GTK).

### Taffy Layout (`ui-core/src/widgets/taffy.rs`)

`FlexTaffyContainer<N>` adapts native child views to Taffy:
- Stores root and child native views with `Modifier`, `ComponentId`, cached layout, and Taffy `NodeId`
- Maintains child order by comparing component positions in `ReactiveScope`
- Uses `compute_flexbox_layout` for the root and `compute_leaf_layout` for native leaves
- Delegates leaf measurement to the platform backend via `child_measurer`
- A nested Flex is a leaf of its parent's tree, and both trees apply its padding. Measure it with `measure_as_leaf` (inside its padding), as every backend's child measurer does. A container that isn't a Flex, such as a list cell, measures the row's whole size instead (`measure_view` on Apple)
- Modifiers are read during layout, not bound to effects: each backend's Flex wraps measure/layout in a `FunctionTracker` and invalidates its native layout when a read signal changes

### Apple Helpers (`ui-core/src/apple/`)

- **`ActionTarget`** — Custom NSObject subclass wrapping `Box<dyn Fn(&AnyObject)>`; attached via associated objects; implements action selector.

### AppKit Backend (`ui-core/src/appkit/`)

- **`apple/app_loop.rs`** — GCD `dispatch_async_f()` integration. `AppState` holds `ReactiveScope` + `AtomicBool tick_scheduled`; custom `Waker` routes signals to the macOS main queue.
- **`ReactiveFlexView`** (`appkit/ui/flex.rs`) — Owns a Taffy view tree and performs layout by setting native child frames directly. Implements `intrinsicContentSize` and `sizeThatFits:` by running Taffy measurements.
- **Leaf measurement** — AppKit controls use `sizeThatFits(NSSize)`, other views use `fittingSize()`.
- **Size changes** — a prop that changes a view's natural size (label text, font, button title) calls `flex::invalidate_layout`, which dirties every enclosing Flex up to and including the first non-Flex view (a list item, say).
- **Widgets** — `Window`, `Button`, `Label`, `TextView`, `Flex`, `ImageView`, `ProgressIndicator`, `Slider`, and `ListView` (`list_view.rs`: an `NSCollectionView` with a one-item-wide compositional layout, vertical or horizontal, in an `NSScrollView`; it follows the UIKit list). Each `ReactiveListItemView` owns a `ListRow` and sizes itself in `preferredLayoutAttributesFittingAttributes:` by measuring the row Flex at the layout's cross-axis extent. Updates are the shared `diff` ops in `performBatchUpdates:` on the collection view's animator. AppKit doesn't re-size items itself after an animated batch or a content change, so the list feeds mis-sized visible items back through the layout's `invalidationContextForPreferredLayoutAttributes:`. `TextInput` (`text_view.rs`) is a `ReactiveTextView` (`NSTextView` subclass, its own delegate) that vetoes edits in `shouldChangeTextInRange:` and transforms selections in `willChangeSelection…`. `Stack` (`stack.rs`) is a `ReactiveStackView` (`NSControl` subclass, like Flex) running the shared `StackLayout`; `invalidate_layout` walks up through stacks as well as Flexes.
- **View registry** — AppKit `Flex` provides a `NativeViewRegistry<Retained<NSView>>` context so child `NativeView`s can insert/remove themselves from the flex tree.

### UIKit Backend (`ui-core/src/uikit/`)

- `ui_core::uikit::platform::UIKit` implements `Platform`: Label, Button, Image, Slider, ProgressIndicator, Flex (Taffy in a `UIView` subclass), List, TextInput, Stack (`ReactiveStackView` running the shared `StackLayout`) and Window are real; there are no placeholders.
- **TextInput** (`uikit/ui/text_view.rs`) — a `ReactiveTextView` (`UITextView` subclass, its own delegate) that vetoes edits in `textView:shouldChangeTextInRange:replacementText:` and corrects the selection in `textViewDidChangeSelection:`. `setMarkedText:selectedRange:` is overridden so marked text the delegate never saw is still proposed (`Edit::between`); app edits are wrapped in `inputDelegate` will/did-change calls. No undo manager.
- **List** (`uikit/ui/list.rs`) — `UICollectionView` with a one-item-wide compositional layout (vertical or horizontal). Each `ReactiveListCell` owns a `ListRow` and sizes itself in `preferredLayoutAttributesFittingAttributes:` by measuring the row Flex at the layout's cross-axis extent. Updates are the shared `diff` ops applied in `performBatchUpdates:`; visible rows then get their items through `set_item`, and cells prepared offscreen get theirs in `willDisplayCell:`. A reused cell whose item changed calls `tick_now` so it is current before it is measured; while such a callback ticks, the list's own update waits for the next tick rather than reenter UIKit.
- Scene lifecycle: `run_app`/`run_app_reconnectable` call `UIApplicationMain` with Rust-defined `ReactiveAppDelegate` and `ReactiveSceneDelegate`; setup runs per connected scene, which is provided via the `WINDOW_SCENE` context key. The Info.plist needs the `UIApplicationSceneManifest` that `cargo reactive` generates.
- The GCD tick loop in `ui-core/src/apple/app_loop.rs` is shared with AppKit. Its waker is provided at the root as `TICK_WAKER`, and `tick_now(scope, waker)` ticks synchronously (a no-op when already inside a tick).
- Run on the iOS simulator (`cargo reactive run --target ios -p list-demo`, needs `brew install xcodegen`); not yet on a device.
- Uses the same shared widget traits and `NativeView`/registry pattern as other backends.

### Android Backend (`ui-core/src/android/`, `android-lib/`)

Classic `android.view.View` backend; Rust owns real views via JNI (`jni` crate, no codegen). Design, findings and TODOs: [docs/android.md](docs/android.md).

- **Entry point** — `ui_core::android_main!(setup_fn)` expands to `JNI_OnLoad`, which registers native methods and stores the setup fn. `io.cloudwalkerlabs.reactive.ReactiveActivity` (named by `io.cloudwalkerlabs.reactive.lib_name` manifest meta-data) calls `nativeCreate`/`nativeDestroy`; the activity is provided via the `ACTIVITY` context key.
- **Tick loop** (`app.rs`) — a pipe registered on the main thread's `ALooper`; wakers (any thread) write one byte, the looper callback ticks the scope inside a JNI local frame.
- **`java.rs`** — `JavaObject` (`GlobalRef` wrapper) and call helpers; Java exceptions are described and cleared before panicking. Panics are logged to logcat (tag `reactive`).
- **Widgets** (`ui/`) — `Label` (TextView), `Image` (ImageView, `BitmapCodec` via `BitmapFactory`), `Button` (click via `NativeCallback`), `Flex`, `List` (see below), `Window` (activity content `FrameLayout` with `fitsSystemWindows`, title), `TextInput` (see below), `Slider` (`SeekBar`), `ProgressIndicator` (`ProgressBar`) and `Stack` (a `ReactiveLayout` running the shared `StackLayout`). No placeholders are left.
- **TextInput** (`ui/text_input.rs`) — `io.cloudwalkerlabs.reactive.ReactiveEditText`. Its `Editable` (a `SpannableStringBuilder` from `setEditableFactory`) calls `nativeReplace` before each `replace()` and lands it only if Rust accepts it unchanged; Rust writes rejections' replacements back through `applyEdit`. Selection is proposed from `onSelectionChanged` and corrected at once; compositions end in `onEndBatchEdit` once no `SPAN_COMPOSING` span is left.
- **List** (`ui/list.rs`) — a `RecyclerView` whose `io.cloudwalkerlabs.reactive.ReactiveListAdapter` hosts one shared `ListRow` per view holder. List changes become `notifyItem*` calls via `sequential_updates`. A recycled row ticks at once through `app::tick_now`, and the adapter's pool reports dropped holders so their rows are disposed.
- **Custom layouts** — `io.cloudwalkerlabs.reactive.ReactiveLayout` (ViewGroup) forwards `onMeasure`/`onLayout` to any Rust `ViewGroupLayout` installed with `layout::attach` (`ui-core/src/android/ui/layout.rs`).
- **Flex** — a `ViewGroupLayout` that runs `FlexTaffyContainer` in dp and measures children with `View.measure` (min-content approximated as `AT_MOST 0`).
- **`android-lib/`** — Java only (`ReactiveActivity`, `ReactiveLayout`, `ReactiveListAdapter`, `ReactiveEditText`, `NativeCallback`); no Kotlin plugin needed. Its one dependency, `androidx.recyclerview`, is `api`, so apps get it too.
- **Demo** — `cargo reactive run --target android -p flex-demo`; requires `cargo-ndk`. See docs/getting-started.md.

### GTK Backend (`ui-core/src/gtk/`)

- GTK backend for macOS/Linux with widgets for button, flex, image view/codec, label, list view, progress indicator, slider, stack (a `ReactiveStackView` widget subclass running the shared `StackLayout`), text input, and window.
- **List** (`ui/list_view.rs`) — `gtk4::ListView` over a `gio::ListStore` of `BoxedAnyObject`s in a `ScrolledWindow`. Each `ListItem` owns a `ListRow`. An item keeps its store object while it stays in the list (moved or changed), and only the differing range is spliced, so GTK keeps those rows; a content change is pushed to the bound row directly.
- **TextInput** (`ui/text_input.rs`) — `gtk4::TextView` whose buffer's `insert-text` / `delete-range` are proposed to the `TextEditor` before the default handlers (emission stopped to reject or replace); selection reconciled after `mark-set` and `changed`.
- Uses `NativeViewRegistry<gtk4::Widget>` and the shared widget traits.

### WinUI 3 Backend (`ui-core/src/winui/`)

- Native Windows backend on WinUI 3 (Windows App SDK) via `naui-winui3` + `windows`, default on `target_os = "windows"`.
- **Runtime** (`mod.rs`) — dynamically attaches an installed Windows App Runtime (`bootstrap::PackageDependency`), initializes an STA WinRT apartment, starts `Application` composed with `IApplicationOverrides` + `IXamlMetadataProvider` (`XamlControlsXamlMetaDataProvider`) + `XamlControlsResources` for Fluent 2 styles, and runs the reactive tick loop on `DispatcherQueue::TryEnqueue`.
- **Custom `Panel`** (`panel.rs`) — composes `Microsoft.UI.Xaml.Controls.Panel` via `naui_winui3::Compose` + `IFrameworkElementOverrides` (`MeasureOverride` / `ArrangeOverride`), with a shared thread-local `IN_ARRANGE` guard so nested containers never call `UIElement::Measure` inside `ArrangeOverride`.
- **Widgets** — `Window` (DPI-aware `AppWindow` sizing + `ApplicationPageBackgroundThemeBrush` root), `Flex` (`FlexTaffyContainer` + `FunctionTracker` + `measure_as_leaf`), `Stack` (shared `StackLayout`), `Label` (`TextBlock`), `Button`, `Image` (`BitmapImage` via `InMemoryRandomAccessStream`), `Slider`, `ProgressIndicator` (`ProgressBar` / `ProgressRing`), `TextInput` (`TextBox` with `TextEditor` contract + UTF-16 offset conversion), and `List` (`ScrollViewer` + custom `Panel` managing `ListRow`s via `list_diff` + `ListState`). Zero placeholders.

## Android Build Support

- **`reactive-gradle-plugin/`** — `io.cloudwalkerlabs.reactive.android` plugin (`reactive { crateDir; packageName }`); `gradlew -p reactive-gradle-plugin test publishToMavenLocal`.
- The unused `dexer`, `dexer-macros` and `android-macros` crates were removed; they are preserved at the `archive/dexer` tag.
