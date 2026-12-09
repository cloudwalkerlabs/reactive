# Reactive theme provider

**Status** — Milestone 1 (provider, tokens, reference screen, and manual) implemented on this branch; Milestones 2–3 remain planned follow-up PRs.

An app should be able to define its visual identity once and use it across AppKit, UIKit, Android, GTK, and WinUI. The first release should make a settings screen recognizable across all five backends through its palette, type hierarchy, spacing, card surfaces, and primary action. Controls continue to own their native editing, focus, and accessibility behavior.

## Starting point

Reactive already has platform semantic and explicit sRGB colors, the host's reactive `COLOR_SCHEME`, text styling on `Label`, and `SurfaceStyle` on `Flex` and `Stack`. Buttons expose native emphasis through `ButtonRole`. `Pressable` hosts custom content with native button behavior. These are sufficient for app-defined headings and cards. The gaps are a shared way to supply theme values and portable styling for stock controls.

See the [current styling manual](manual/03-ui/modifiers-and-styling.md) and [architecture principles](architecture-principles.md).

## Proposed contract

- Expose a cloneable `Theme` value, a logical `ThemeProvider` component, and a typed context accessor through the facade. The provider accepts a `Signal<Value = Theme>` and a child factory. It installs the signal with `SetupContext::set_context` before building its child. It adds no native view and uses existing context inheritance and cleanup.
- Start with semantic color roles for background, surface, primary and secondary text, accent, and outline. Add body and heading text styles with size and weight, a small spacing scale, and a surface corner radius. Use existing `Color` and `FontWeight` types. Allow explicit sRGB for brand colors and platform semantic colors where the host should choose the value.
- Mount the provider inside each window's content when the palette follows that window's `COLOR_SCHEME`. Apps may keep the preference or brand palettes in shared app state. A preference such as System, Light, or Dark selects the app palette. `COLOR_SCHEME` continues to report the native host's effective scheme. Window chrome, system dialogs, and forced OS appearance stay under native host control.
- Each provider supplies a complete theme. The closest provider wins. To override a few roles, derive a theme signal from the outer context before installing the nested provider. This keeps inherited roles reactive and makes the scope of the override explicit.
- Each participating widget property resolves in this order. An explicit widget prop wins, followed by its theme role, followed by its existing native default. Without a provider, existing app behavior is preserved. Document the role mapping for every participating widget. Reusable components explicitly apply spacing and surface tokens, since their meaning depends on the layout.
- Bind resolved properties to live views through the existing `Prop` and `NativeView` setup paths. Theme changes update mounted views in place. Route size-affecting changes through each backend's existing layout invalidation. Paint-only changes use the native paint path. Keep native interaction states visible when applying a theme color.

## Implementation milestones

### 1. Provider, tokens, and reference screen — **Done**

1. [x] Add the theme types (`Theme`, `ThemeColors`, `ThemeTypography`, `TextStyle`, `ThemeSpacing`, `THEME`, `use_theme`, `ThemeProvider`) under [`ui-core/src/widgets/theme.rs`](../ui-core/src/widgets/theme.rs) and export them from the [facade](../reactive/src/lib.rs). Uses the same context path for real backends and `MockPlatform`.
2. [x] Extend [widgets-demo](../examples/widgets-demo/src/lib.rs) with one shared settings screen (`TabView` with the existing providerless `Widgets` tab preserved alongside the themed `Settings` tab). Includes a heading, cards, primary action (`Pressable`), editable field (`TextInput`), System/Light/Dark palette selector, and a nested accent override card.
3. [x] Add a manual example in [modifiers-and-styling.md](manual/03-ui/modifiers-and-styling.md) showing the window-content provider, reusable components that project theme values into widget props, a nested override, and how to add an app-specific role through a custom `ContextKey`.

**Milestone 1 verification recorded:**
- **Provider & Hosted content (headless `MockPlatform` / `TestHarness`)**: Added 5 unit tests in `ui-core/src/widgets/theme.rs` covering missing provider, closest-provider lookup, live outer and nested updates with single-setup assertion, disposal cleanup, themed `NavigationStack` routes and recycled `List` rows, independent multi-window palettes, and window recreation with shared app preference. All 5 pass on macOS (`aarch64-apple-darwin`) and Windows (`x86_64-pc-windows-msvc`).
- **Builds**: `cargo fmt --all --check`, `cargo test --workspace` (macOS 27.2), `cargo check` for `widgets-demo` on `aarch64-apple-darwin`, `aarch64-apple-ios`, `aarch64-linux-android`, and macOS `gtk`, plus full `cargo build -p widgets-demo` on Windows 11 (`10.0.26300`, WinUI 3), Android APK build (`./gradlew installDebug`), and iOS Simulator build (`iOS 26.4`, iPhone 17).
- **Native visuals**: Verified Light and Dark Settings screens plus providerless Widgets tab on iOS 26.4 Simulator (screenshots attached to PR #51). AppKit (`macOS 27.2`) and WinUI 3 (`Windows 11 10.0.26300`) binaries launched cleanly; headless CLI capture was unavailable due to macOS Screen Recording permissions and a disconnected Windows RDP session, and `emulator-5554` had insufficient `/data` space for APK install.

### 2. Theme defaults for stock controls

1. Apply theme body typography and primary text color to `Label` when the corresponding props are absent. Include examples of opting into the heading style and overriding a single property.
2. Prototype the accent for `ButtonRole::Primary` and foreground and placeholder colors for `TextInput` on all five backends before finalizing the shared props. Record which native properties or scoped styles apply and which interaction states they affect. Keep destructive roles on their native treatment in this milestone.
3. Ship each shared style across all backends together. If a backend cannot apply it while preserving essential interaction states, document the gap in the prototype and narrow the shared contract before merging. Verify that style updates on the editable field preserve focus, selection, and IME composition.

**Ready to merge when** explicit props win in every backend, unset values retain native behavior, and pressed, focused, and disabled controls remain distinguishable in both demo palettes. Verify system high contrast where available.

### 3. Document the supported surface

Record the supported properties and their theme mappings in the manual. Include light and dark screenshots of the same reference screen on all five backends. Use the demo to decide whether the next set should cover toggle and slider accent, font-family registration, or native navigation chrome. These are follow-up decisions with their own platform work.

## Verification and handoff

| Area | Evidence to record |
| --- | --- |
| Provider | Headless tests for no provider, closest-provider lookup, live outer and nested theme updates, and disposal. Assert the child sets up once when the palette changes. |
| Hosted content | Verify a themed navigation screen and a recycled list row inherit from the expected scope. Verify windows with independent palettes and Android Activity recreation or iOS scene reconnection with a shared app preference. |
| Widget binding | Exercise explicit prop precedence per property. Verify a color update keeps widget identity and a font-size update remeasures wrapping text. |
| Native visuals | On AppKit, UIKit, Android, GTK, and WinUI, check the same screen in both palettes and switch while the input has focus. Compare consistency of the intended tokens and verify native keyboard focus, disabled appearance, and accessibility behavior. Record the platform and OS for screenshots and checks. |
| Builds | Run formatting and workspace tests and cover each backend with its existing CI check. Native visual checks accompany the build results. |

Start the implementation with milestone 1. Keep native control styling in separate PRs so backend limitations and any changes to the public style contract can be reviewed independently. Defer a shared rendering engine and pixel-identical native chrome. The initial acceptance target is a cohesive app screen with native controls and a clear path for app-level customization.
