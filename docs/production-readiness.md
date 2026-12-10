# Production Readiness: Lifecycle, Accessibility, Core Scaling, Packaging and Testing

Research captured 2026-12-06. See the [roadmap](./roadmap.md) for implementation status and [Getting Started](./getting-started.md) for the lifecycle and embedding APIs shipped in Phase 3.

## Problem

Beyond widgets and layout, shipping a production app to the App Store, Play Store, macOS, and Linux requires operational and runtime guarantees that demos can skip:

1. **App lifecycle & state survival** (foreground/background, Android Activity recreation, iOS scene reconnection, desktop window close).
2. **Accessibility & localization** (VoiceOver, TalkBack, AT-SPI, RTL/locale).
3. **Reactive runtime scaling** (avoiding full-tree walks on every signal write).
4. **Diagnostics, crash safety & release packaging** (`tracing` routing, panic reporting, signing, bundling `resources/`).
5. **App-level testing** (testing app components without booting a simulator or display server).

## 1. App lifecycle and state survival

### Lifecycle signals

Provide a reactive `APP_LIFECYCLE` context signal (or event hook) from the root `Platform` runner:

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppLifecycle {
    Active,     // foreground, receiving input
    Inactive,   // transitioning / multitasking switcher / desktop unfocused
    Background, // hidden; flush state, pause timers and network streams
}
```

- **UIKit:** `UISceneDelegate` (`sceneDidBecomeActive:`, `sceneWillResignActive:`, `sceneDidEnterBackground:`) in `ui-core/src/uikit/`.
- **AppKit:** `NSApplicationDelegate` (`applicationDidBecomeActive:`, `applicationDidResignActive:`, `applicationWillTerminate:`).
- **Android:** `ReactiveActivity` (`onResume`, `onPause`, `onStop`) forwarding to Rust via JNI.
- **GTK4:** `GtkWindow::notify::is-active` / `GtkApplication::shutdown`.

### Android Activity recreation and iOS scene reconnection

This is already tracked in Phase 3 of [roadmap.md](./roadmap.md) for Android and partially handled on iOS (`run_app_reconnectable` in `reactive/src/lib.rs`).

Two complementary layers are needed:

1. **Retain the Rust app state across UI rebuilds.**
   - On Android, configuration changes (rotation, dark-mode toggle, foldables, font-scale change) destroy and recreate the `Activity` and all its `View`s, while the process stays alive.
   - Keeping the `ReactiveScope` alive across Activity recreation is tricky if native `JavaObject` view references live inside effects/closures bound to the old `Activity`. A cleaner split:
     - **Short-term:** allow apps to opt into `android:configChanges="orientation|screenSize|screenLayout|keyboardHidden|uiMode"` in `cargo-reactive` templates (covers the common rotation/dark-mode case without rebuilding views, as long as `onConfigurationChanged` updates `COLOR_SCHEME` and layout re-measures).
     - **Long-term:** separate an **app-lifetime root scope** (holding signals, `NavStack`, `TextEditor`, `ListState`, async resources) from a **view/scene child scope** that is disposed and rebuilt when an Android `Activity` recreates or an iOS `UIWindowScene` reconnects. That single design solves both Android recreation and iOS `run_app_reconnectable` consistently.
2. **Process-death state restoration (mobile).** For OS kills in the background, apps persist serializable state (e.g. `NavStack` routes, draft text) via standard Rust serialization to the platform app-data directory on `AppLifecycle::Background`.

## 2. Accessibility and localization

Phase 1 already fixed native sibling ordering (`FlexTaffyContainer::insert_child` places views in component order), so screen-reader traversal order matches visual order on all four backends. What's missing is semantic metadata.

### Accessibility metadata

```rust
pub struct Accessibility {
    pub label: Option<String>,
    pub hint: Option<String>,
    pub role: Option<AccessibilityRole>, // Button, Header, Image, Link, StaticText, ...
    pub hidden: bool,                    // decorative views ignored by screen readers
}
```

Bind via `NativeView` (just like surface props, no layout invalidation):

| Platform | Mapping |
|---|---|
| **AppKit** | `setAccessibilityLabel:`, `setAccessibilityHelp:`, `setAccessibilityRole:`, `setAccessibilityElement:` |
| **UIKit** | `setAccessibilityLabel:`, `setAccessibilityHint:`, `setAccessibilityTraits:`, `setAccessibilityElementsHidden:` / `setIsAccessibilityElement:` |
| **Android** | `setContentDescription`, `setImportantForAccessibility`, and a small `AccessibilityDelegate` helper in `android-lib` for heading/role/hint |
| **GTK4** | `gtk4::Accessible` (`update_property(&[AccessibleProperty::Label(...)])`, `AccessibleRole`, `accessible_tristate`) |

### Localization and RTL

- `TextAlignment` (`Leading` / `Trailing`) already respects RTL in spirit.
- Expose `LOCALE` (`String`, e.g. `"en-US"`) and `LAYOUT_DIRECTION` (`Ltr | Rtl`) signals from the platform root.
- Pass `LAYOUT_DIRECTION` into Taffy (`Style` / `Direction`) and `FlexTaffyContainer` so `FlexDirection::Row` and `EdgeInsets` (once `start`/`end` logical insets are added alongside `left`/`right`) mirror automatically in RTL locales.

## 3. Core runtime scaling: per-signal subscriber tracking

As documented in [list-scroll-state.md](./list-scroll-state.md#no-cost-for-a-signal-nobody-reads), `core/src/reactive_scope/tick.rs` currently does a full DFS over every `ComponentScope` in the tree on every tick, intersecting each effect's `signal_accessed` with `dirty_signals`.

That is simple and fast for small demos, but becomes O(total components × effects) per signal write in a production app — especially with high-frequency signals like `ListState::scroll_offset`, timers, sliders, or live streams.

### Integration plan for `core/`

1. Maintain a reverse index in `ReactiveScopeData`:
   `subscribers: HashMap<SignalId, SmallVec<SubscriberId>>` where `SubscriberId` identifies an `Effect` or `FnTracking` (using a stable slot or `(ComponentId, EffectId)`).
2. When an effect or `FnTracking` runs and produces its new `SortedVec<SignalId>`, diff old vs. new dependencies to add/remove entries in `subscribers`. Remove all entries when a `ComponentScope` is disposed.
3. In `DirtySignalSet::mark_dirty(id)`: if `subscribers` has no listeners for `id`, skip waking the platform scheduler completely (this also eliminates the temporary `wanted` flag in `ListState`).
4. In `tick()`: instead of traversing the entire component tree, look up only the subscribers of the dirty `SignalId`s (plus any effects with woken `in_flight` futures), sort/deduplicate in component tree order (preserving parent-before-child execution so disposed children don't run), and execute only those.

This preserves SolidJS semantics and existing `core/` APIs with zero changes to app code.

## 4. Diagnostics, crash safety and release packaging

### Logging and panic reporting (Phase 3)

- Wire `tracing` subscribers in `reactive::__private::init()`:
  - **Android:** `tracing-android` (or direct `__android_log_write` layer) to logcat.
  - **Apple (macOS/iOS):** `tracing-oslog` to Unified Logging (`os_log`), with
    an info-level default. Set `RUST_LOG` to a level or target filter such as
    `RUST_LOG=ui_core::appkit=debug` to enable detailed diagnostics.
  - **Linux/Desktop:** `tracing-subscriber` fmt layer to stderr.
- Install a panic hook on mobile (Android already logs panics to logcat in `ui-core/src/android/app.rs`; add an equivalent hook on iOS writing to `os_log`) and consider exposing a `Result`-returning JNI/FFI boundary for recoverable platform errors instead of unconditional `panic!` on Java exceptions in `ui-core/src/android/java.rs`.

### Release packaging in `cargo-reactive`

`cargo-reactive/src/project.rs` already reads `name`, `identifier`, `icon`, `android.{min_sdk, target_sdk, compile_sdk, version_code, permissions, abis}`, and `ios.{deployment_target, development_team, build_number}`. To ship to stores, the remaining gaps are:

- **Android release builds:** AAB output (`bundleRelease`), keystore signing configuration (env vars / gradle properties, never committed secrets), ProGuard/R8 keep rules for `io.cloudwalkerlabs.reactive.*` JNI callbacks in `android-lib/consumer-rules.pro`.
- **iOS release builds:** `xcodebuild archive` + export IPA, provisioning profile / signing config, launch screen / splash config, and real-device run verification (`cargo reactive run --target ios --device`).
- **macOS bundling:** `.app` bundle generation with `Info.plist`, app icon (`.icns`), and codesign/notarization hooks (currently desktop builds a raw binary).
- **`resources/` bundling:** ensure build-time assets from `resources/` are copied into Android `assets/`, iOS/macOS app bundles, and Linux data dirs, and resolved uniformly at runtime.

## 5. App-level testing (`MockPlatform`)

`core/` and `FlexTaffyContainer` (`ui-core/src/widgets/taffy_tests.rs`) already have fast headless tests, and `list-demo`/`text-demo` are tested in-process on AppKit/GTK. App authors still lack a fast, cross-platform way to unit-test their own screens in `cargo test`.

### Integration plan

- Add a headless `MockPlatform` (behind a `test-utils` feature in `ui-core` / `reactive`) implementing `Platform` with in-memory fake views (`MockLabel`, `MockButton`, `MockTextInput`, `MockList`, `MockFlex`, etc.).
- Provide a small `TestHarness` wrapping `ReactiveScope` + synchronous `tick()` + queries (`find_label_text()`, `tap_button("Save")`, `type_text(...)`).
- Because components can be generic over `P: Platform` (or run against `MockPlatform` under `#[cfg(test)]`), apps can test complex reactive flows, form validation (`TextEditor` filters), navigation (`NavStack`), and async `Resource` states in milliseconds on any CI runner without a GUI.

## Open questions

- **Android R8/ProGuard consumer rules.** Should `android-lib` ship `consumer-rules.pro` keeping `io.cloudwalkerlabs.reactive.**` native entry points now, before release builds are tested? (Yes — otherwise the first `minifyEnabled true` build will strip methods called from Rust via JNI.)
- **Tree-order sorting for targeted ticks.** If `core/` switches to subscriber-indexed ticks, how should parent-before-child ordering be maintained cheaply? Assigning each `ComponentScope` a monotonic depth (or lazily maintaining DFS order on structural changes) makes sorting dirty effects O(k log k) in the number of dirty effects rather than O(N) in tree size.
- **Concrete vs. generic app components for testing.** `reactive::prelude::*` aliases `DefaultPlatform` concrete types (`Label`, `Button`, …) for ergonomics. For `MockPlatform` to test real app code without forcing `<P: Platform>` everywhere, `reactive` could offer a `mock` Cargo feature that swaps `DefaultPlatform` to `MockPlatform` during `cargo test`.
