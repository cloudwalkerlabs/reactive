# Reactive theme provider

**Status** — Milestones 1–3 (provider, tokens, reference screen, stock-control theme defaults, manual documentation, all-five-backend visual verification, and follow-up prioritization) implemented and verified on this branch.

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

### 2. Theme defaults for stock controls — **Done**

1. [x] Apply theme body typography (`typography.body.font_size`, `typography.body.font_weight`) and primary text color (`colors.text_primary`) to `Label` when the corresponding props are absent, across all five backends and `MockPlatform`. Explicit widget props override individual theme roles via keyed `NativeView` binders; providerless labels retain native defaults. Updated [widgets-demo](../examples/widgets-demo/src/lib.rs) and [modifiers-and-styling.md](manual/03-ui/modifiers-and-styling.md) with plain body, heading opt-in, and single-property override examples.
2. [x] Implemented `Button::accent` (for `ButtonRole::Primary`, defaulting to `theme.colors.accent`) and `TextInput::color` / `TextInput::placeholder_color` (defaulting to `theme.colors.text_primary` / `theme.colors.text_secondary`) across all five backends and `MockPlatform`, keeping `ButtonRole::Destructive` on its native treatment:

| Backend | `Label` | `ButtonRole::Primary` accent | `TextInput` foreground & placeholder | Preserved interaction states |
| --- | --- | --- | --- | --- |
| AppKit (`macOS`) | `NSTextField` `setTextColor`, `setFont` (`invalidate_layout`) | `NSButton::setBezelColor` | `NSTextView` `setTextColor`, `setInsertionPointColor`, `setDrawsBackground(false)`, custom `placeholder_color` in `drawRect:` | Native bezel pressed/hover/focus/disabled states; paint-only text updates preserve first responder, selection, and marked text |
| UIKit (`iOS`) | `UILabel` `setTextColor`, `setFont` (`invalidate_layout`) | `UIButton` `setBackgroundColor`, contrasting `setTitleColor_forState` (`Normal`/`Highlighted`/`Disabled`), disabled alpha | `UITextView` `setTextColor`, `setBackgroundColor(clearColor)`, placeholder `UILabel::setTextColor` | Highlighted/disabled title and alpha dimming; paint-only updates preserve first responder, selection, and marked text |
| Android (`View`) | `TextView` `setTextColor`, `setTextSize`, `setTypeface` | `Button` 2-state `ColorStateList` (`-state_enabled`, default) on `setBackgroundTintList` and contrasting `setTextColor` | `ReactiveEditText` 2-state `ColorStateList` on `setTextColor`, `setHintTextColor` | Native ripple on press/focus, dimmed disabled state, and paint-only updates preserving focus, selection, and `SPAN_COMPOSING` |
| GTK 4 | `gtk4::Label` scoped `CssProvider` + Pango `AttrList` | `button.suggested-action` scoped `CssProvider` (hover/active shaded, disabled opacity; `Color::Accent` keeps native CSS) | `gtk4::TextView` scoped `CssProvider` (`background-color: transparent`, `color`, `caret-color`, `:disabled` opacity) + placeholder `gtk4::Label` `CssProvider` | Native `:focus-visible` outline, hover/active/disabled states; CSS updates preserve buffer, focus, and IME preedit |
| WinUI 3 (`Windows`) | `TextBlock` `SetForeground`, `SetFontSize`, `SetFontWeight` (`InvalidateMeasure`) | `AccentButtonStyle` + per-control `Resources` (`AccentButtonBackground*` / `AccentButtonForeground*` for rest/hover/pressed) + `SetBackground`/`SetForeground`; `Color::Accent` keeps native style | `TextBox` `SetForeground`/`SetPlaceholderForeground` + per-control `Resources` (`TextControlForeground*`, `TextControlPlaceholderForeground*`, transparent `TextControlBackground*`) | Native Fluent focus visual, hover/pressed transitions, and native `AccentButtonBackgroundDisabled` / `TextControlForegroundDisabled`; resource updates preserve focus, selection, and IME composition |

3. [x] Verified across all backends together, including live palette switching while `TextInput` has focus and contrasting background handling when an app Dark palette runs on a Light OS host.

**Milestone 2 verification recorded:**
- **Widget binding (headless `MockPlatform` / `TestHarness`)**: Added 3 unit tests in `ui-core/src/widgets/theme.rs` (8 total) covering `Label` defaults, heading opt-in, single-property overrides, widget identity preservation on color updates, layout invalidation on font-size updates, `ButtonRole::Primary` accent precedence (both `.role().accent()` and `.accent().role()` orderings) with destructive/default untouched, and `TextInput` color/placeholder precedence preserving selection and active IME composition across theme updates. All 8 pass on macOS (`aarch64-apple-darwin`) and Windows (`x86_64-pc-windows-msvc`).
- **Builds**: `cargo fmt --all --check`, `cargo test --workspace` (macOS 27.2 — 107 `ui-core`, 39 `core`, 9 `cargo-reactive`, all doc-tests pass), `cargo check -p widgets-demo` across `aarch64-apple-darwin`, `aarch64-apple-ios`, `aarch64-linux-android`, and macOS `gtk`, plus full `cargo test -p ui-core theme` and `cargo build -p widgets-demo` on Windows 11 (`10.0.26300`, WinUI 3).
- **Native visuals (all five backends)**: Captured and attached Light and Dark Settings screenshots to PR #51 for **iOS 26.4 Simulator (UIKit)**, **Android 17 / API 37 Emulator (`emulator-5554`)**, **Windows 11 (`10.0.26300`, WinUI 3 via `REACTIVE_WINUI_SCREENSHOT`)**, **GTK 4 (macOS 27.2 via `REACTIVE_GTK_SCREENSHOT`)**, and **AppKit (macOS 27.2 via `REACTIVE_APPKIT_SCREENSHOT`)**, plus live Windows 11 UIAutomation verification (`Disabled` button `IsEnabled=False`, `TextInput` focus/edit/save, `Clear` destructive action, `Trigger nested action` tap, and live palette switch to Dark).

### 3. Document the supported surface — **Done**

1. [x] Documented the complete supported theme surface in [modifiers-and-styling.md](manual/03-ui/modifiers-and-styling.md) (all `Theme` token types and defaults, stock-control theme mappings, explicit-prop precedence, paint-only vs. layout-invalidating update paths, per-backend native behavior and preserved interaction states, and boundaries for explicit layout/surface tokens and host chrome). Cross-linked theme defaults and new builder methods (`Button::accent`, `TextInput::color`, `TextInput::placeholder_color`) in [widgets-overview.md](manual/03-ui/widgets-overview.md), [text-input.md](manual/03-ui/text-input.md), [docs/manual/README.md](manual/README.md), and [docs/README.md](README.md).
2. [x] Recorded Light and Dark screenshots of the shared Settings reference screen across all five backends on PR #51 (not committed to git):
   - **AppKit (macOS 27.2)** via `REACTIVE_APPKIT_SCREENSHOT`
   - **UIKit (iOS 26.4 Simulator, iPhone 17)** via `xcrun simctl io booted screenshot`
   - **Android (Android 17 / API 37 Emulator, `emulator-5554`)** via `adb screencap`
   - **GTK 4 (macOS 27.2)** via `REACTIVE_GTK_SCREENSHOT`
   - **WinUI 3 (Windows 11 10.0.26300 on `fanchao-win11`)** via `REACTIVE_WINUI_SCREENSHOT` (`RenderTargetBitmap`) + live UIAutomation checks
3. [x] **Follow-up prioritization based on the demo:**
   - **Next (recommended): `Toggle` and `Slider` accent.** Settings and form screens rely heavily on switches and sliders alongside buttons and text inputs. Adding `.accent(...)` with a `theme.colors.accent` default follows the exact keyed-binder + per-property-precedence pattern established in Milestone 2 with low architectural risk across all five backends.
   - **Second (separate host-level PR): Native navigation & tab chrome appearance.** The Dark-on-Light captures show the Settings body switching cleanly while host chrome (e.g., the WinUI `TabView` strip and mobile status/tab bars) remains in the OS appearance. Supporting per-window/host appearance overrides (`NSWindow.appearance`, `overrideUserInterfaceStyle`, `RequestedTheme`, etc.) is valuable for apps offering an explicit Light/Dark toggle, but touches host lifecycle and should be designed independently.
   - **Defer: Custom font-family registration.** Portable custom fonts depend on cross-platform font asset bundling in `resources/` (Phase 5) and per-OS font registration APIs; keep `TextStyle` scoped to `(font_size, font_weight)` until mobile/desktop asset packaging is complete.

## Verification and handoff

| Area | Evidence to record |
| --- | --- |
| Provider | Headless tests for no provider, closest-provider lookup, live outer and nested theme updates, and disposal. Assert the child sets up once when the palette changes. |
| Hosted content | Verify a themed navigation screen and a recycled list row inherit from the expected scope. Verify windows with independent palettes and Android Activity recreation or iOS scene reconnection with a shared app preference. |
| Widget binding | Exercise explicit prop precedence per property. Verify a color update keeps widget identity and a font-size update remeasures wrapping text. |
| Native visuals | On AppKit, UIKit, Android, GTK, and WinUI, check the same screen in both palettes and switch while the input has focus. Compare consistency of the intended tokens and verify native keyboard focus, disabled appearance, and accessibility behavior. Record the platform and OS for screenshots and checks. |
| Builds | Run formatting and workspace tests and cover each backend with its existing CI check. Native visual checks accompany the build results. |

Start the implementation with milestone 1. Keep native control styling in separate PRs so backend limitations and any changes to the public style contract can be reviewed independently. Defer a shared rendering engine and pixel-identical native chrome. The initial acceptance target is a cohesive app screen with native controls and a clear path for app-level customization.
