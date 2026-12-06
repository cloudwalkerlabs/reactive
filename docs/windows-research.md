# Windows Backend Research: WinUI 3 (Windows App SDK)

Status: implemented in `ui-core/src/winui/` (2026-12-06); see the [roadmap](./roadmap.md).

## Implementation Progress

- [x] Core runtime (`naui-winui3`, dynamic Windows App SDK bootstrap, STA apartment, `DispatcherQueue` tick loop, `IXamlMetadataProvider` via `XamlControlsXamlMetaDataProvider` for Fluent 2 styles)
- [x] `Window` (`AppWindow` DPI-aware sizing, `ApplicationPageBackgroundThemeBrush` root)
- [x] `Flex` (custom `Panel` subclass via `Compose` + `IFrameworkElementOverrides`, `FlexTaffyContainer`, `FunctionTracker`, component-order children, `measure_as_leaf` for nested Flexes)
- [x] `Label` (`TextBlock`), `Button` (`Button`), `Image` + `ImageCodec` (`BitmapImage` via `InMemoryRandomAccessStream`) — verified with `flex-demo`
- [x] `Stack` (custom `Panel` running shared `StackLayout`), `Slider`, `ProgressIndicator` (`ProgressBar` / `ProgressRing`) — verified with `widgets-demo`
- [x] `TextInput` (`TextBox` with `TextEditor` contract: UTF-16 offset conversion, edit/selection filters, range-edit replay, IME composition handling) — verified with `text-demo`
- [x] `List` (`ScrollViewer` + custom `Panel` managing `ListRow`s via `list_diff`, vertical & horizontal orientation, `ListState` scroll reporting & `scroll_to`) — verified with `list-demo` (zero placeholders remaining)
- [x] `windows-latest` CI job and documentation updates

### Implementation notes & findings

- **Pure Rust WinUI 3 subclassing via `naui-winui3::Compose`:** No C++/WinRT shim was needed. Both `Application` (`IApplicationOverrides` + `IXamlMetadataProvider`) and our shared `ReactivePanel` (`Panel` + `IFrameworkElementOverrides`) compose directly in Rust.
- **Fluent 2 styles:** Implementing `IXamlMetadataProvider` on `ReactiveApp` (forwarding to `XamlControlsXamlMetaDataProvider`) and merging `XamlControlsResources` into `Application.Resources().MergedDictionaries()` enables full Windows 11 Fluent 2 control templates.
- **XAML `ArrangeOverride` rule:** XAML forbids calling `UIElement::Measure` inside `ArrangeOverride` (doing so re-dirties layout and triggers a layout cycle crash `0xC000027B`). `panel.rs` maintains a thread-local `IN_ARRANGE` guard shared across nested `Flex` and `Stack` containers, and `Flex` caches its `MeasureOverride` placements (with recursive `prepare_arrange` for nested `Flex`es) so `ArrangeOverride` only calls `Arrange`.
- **Follow-ups:** Row virtualization via `ItemsRepeater` (or viewport-windowed recycling in `ListPanel`), `DesktopWindowXamlSource` (XAML Islands) embedding support, and `cargo reactive build --target windows` self-contained/MSIX packaging.

## Problem

`reactive` currently targets macOS (AppKit), Linux (GTK4), iOS (UIKit), and Android (View system). Windows is the remaining major desktop platform.

While `ui-core/src/gtk/` can technically run on Windows via MSYS2/vcpkg as an interim stopgap, GTK4 does not look or feel native on Windows (non-native fonts, scrollbars, menus, IME behavior, and accessibility integration). A production desktop framework needs a native Windows backend that respects [architecture-principles.md](./architecture-principles.md): direct native view ownership, parent-driven Taffy/Stack layout, no shadow tree, no custom canvas renderer, and no .NET/CLR runtime dependency.

## Recommendation: WinUI 3 via `DesktopWindowXamlSource` (XAML Islands)

**WinUI 3** (part of the Windows App SDK) is Microsoft's modern native Fluent 2 UI framework. It exposes a native WinRT/COM ABI (C++ underneath, no .NET required) and can be driven directly from Rust via Microsoft's official `windows` crate (`windows-rs`) plus generated WinUI bindings (`windows-bindgen` over the Windows App SDK `.winmd` files).

Hosting WinUI 3 inside a plain Win32 `HWND` using **`DesktopWindowXamlSource` (XAML Islands)** is preferable to `Microsoft.UI.Xaml.Application::Start` because:

1. **Standard Win32 window & message loop.** Full control over `WM_CLOSE` (unsaved-changes prompts), multi-window creation/destruction, tray icons, and Win32 escape hatches.
2. **Embedding comes for free.** Hosting a reactive tree inside an existing Win32/C++/Rust desktop app (Phase 3's embedding goal) uses the exact same `DesktopWindowXamlSource` entry point.
3. **Proven in production.** Microsoft's own Windows Terminal, PowerToys, and React Native for Windows use this architecture.

### Why not the alternatives?

| Alternative | Trade-off |
|---|---|
| **Win32 (`comctl32` / `HWND`s)** | Zero external dependencies and tiny `.exe`, but dated Windows 7 look, no real Dark Mode (only undocumented `uxtheme` hacks), painful per-monitor DPI, and no modern `Toggle`, `ScrollView`, or arbitrary-widget virtualized `List` without owner-drawing everything. |
| **GTK4 on Windows** | Already works in principle via `ui-core/src/gtk/`, useful only as a temporary fallback; non-native UX and large DLL bundle. |
| **WPF / WinUI via .NET (MAUI)** | Requires hosting the .NET CLR inside Rust — heavy, awkward FFI, poor fit for a native Rust framework. |
| **Qt / Slint / Skia-based** | Either duplicates a full C++ framework (Qt) or replaces native views with a custom renderer, breaking direct native view ownership and native escape hatches. |

## Mapping `reactive` onto WinUI 3

| `reactive` concept | WinUI 3 counterpart | Notes |
|---|---|---|
| **Base native handle** | `Microsoft.UI.Xaml.UIElement` (or `FrameworkElement`) | Reference-counted COM/WinRT pointer (`Clone` is `AddRef`). |
| **Tick loop** | `DispatcherQueue::TryEnqueue` | Direct equivalent of Apple's GCD main queue (`apple/app_loop.rs`) and Android's `ALooper` pipe (`android/app.rs`). Safe to wake from any thread. |
| **Flex & Stack layout** | Subclass `Microsoft.UI.Xaml.Controls.Panel` | Override `MeasureOverride(Size)` and `ArrangeOverride(Size)`. Exact two-pass match for `FlexTaffyContainer` and `StackLayout`. `InvalidateMeasure()` / `InvalidateArrange()` map directly to `flex::invalidate_layout`. |
| **Child ordering** | `Panel.Children().InsertAt(index, view)` | Matches `FlexTaffyContainer::insert_child` component-order z-order and UI Automation order. |
| **Window** | Win32 `HWND` + `DesktopWindowXamlSource` | Supports multi-window, `WM_CLOSE` interception, and Mica/Acrylic backdrops (`MicaController`). |
| **Label** | `TextBlock` | Supports `Text`, `FontSize`, `TextAlignment`, `Foreground`, `FontWeight`, `MaxLines`, `TextTrimming::CharacterEllipsis`. |
| **Button** | `Button` | Supports text or arbitrary child `UIElement` (`Content`), `Click` event, `IsEnabled`, Fluent accent/standard styles. |
| **Image** | `Image` + `SoftwareBitmapSource` / `BitmapImage` | `Stretch` (`Uniform`, `UniformToFill`, `Fill`) maps cleanly to `ContentFit`. |
| **Slider / Progress** | `Slider`, `ProgressBar`, `ProgressRing` | Suppress programmatic `ValueChanged` echo just like GTK/AppKit. |
| **Toggle / Picker / ScrollView** | `ToggleSwitch`, `ComboBox`, `ScrollViewer` | Native Fluent controls with built-in touch, pen, and keyboard support. |
| **TextInput (`TextEditor`)** | `TextBox` (plain/single/multi-line), `PasswordBox` (secure) | `TextBox.BeforeTextChanging` fires synchronously before text lands and can cancel (`Cancel = true`). See constraints below. |
| **Virtualized `List`** | `ItemsRepeater` inside `ScrollViewer` | Uses `StackLayout` (vertical or horizontal) + custom `IElementFactory` (`GetElement`/`RecycleElement`) hosting `ListRow`, fed by an `IObservableVector` / `INotifyCollectionChanged` adapter driven by `list_diff`. |
| **Navigation & Modals** | `Frame` / `NavigationView`, `ContentDialog`, `MenuFlyout`, `TeachingTip` | Native dialogs, flyouts, and Fluent transitions. |
| **Theming & Accessibility** | `ActualThemeChanged` (`ElementTheme::Light/Dark`), `Application.Resources` theme brushes, `AutomationProperties` | First-class UI Automation (Narrator, NVDA, JAWS) and High Contrast themes out of the box. |

## Integration into this repo

1. **Crate & feature layout:**
   - Add `ui-core/src/winui/` behind a `winui` feature (default on `target_os = "windows"` in `reactive/src/lib.rs`, with `gtk` remaining an optional feature override, mirroring macOS's `appkit` vs. `gtk`).
   - Add `pub type DefaultPlatform = ui_core::winui::platform::WinUI;` under `#[cfg(all(target_os = "windows", not(feature = "gtk")))]`.
2. **WinRT subclassing: pure Rust vs. tiny C++/WinRT shim (`windows-lib`):**
   - WinUI `Panel` (`MeasureOverride`/`ArrangeOverride`) and `IElementFactory` (`GetElement`/`RecycleElement`) require implementing WinRT composable overrides / interfaces.
   - `windows-rs` (`#[implement(...)]`) can implement WinRT interfaces directly in Rust, while composable class derivation (`Panel` subclassing) in Rust has historically been verbose or fragile across `windows-rs` versions.
   - **Recommended fallback:** mirror `android-lib/` with a tiny C++/WinRT helper (`windows-lib/`) exposing two thin classes (`ReactivePanel` forwarding `MeasureOverride`/`ArrangeOverride` to Rust function pointers, and `ReactiveElementFactory` forwarding `GetElement`/`RecycleElement`), built via `build.rs` or prebuilt. Start by prototyping pure `windows-rs` first and drop to the tiny shim only if composable overrides fight the compiler.
3. **Tooling & CI:**
   - Add a `windows-latest` job to `.github/workflows/` running `cargo check` (and unit tests) for `ui-core --features winui`.
   - Extend `cargo-reactive` (`cargo-reactive/src/desktop.rs` or a new `windows.rs`) to handle Windows App SDK bootstrapper initialization, self-contained DLL copying or MSIX packaging, and `.ico` embedding.

## Constraints and open questions

- **TextInput & IME composition on `TextBox`:** `TextBox.BeforeTextChanging` fires synchronously and supports cancellation (`args.SetCancel(true)`), which fits `TextEditor::propose_edit` well, but its interaction with CJK IME composition (`TextCompositionStarted`/`Changed`/`Completed`) and programmatic `SelectionStart`/`SelectionLength` updates needs hands-on testing on Windows (same discipline as `text-editing-research.md`). UTF-16 offset conversion already exists in `ui-core/src/encoding.rs`.
- **Deployment footprint:** Unpackaged self-contained WinUI 3 apps ship ~40–60 MB of Windows App SDK DLLs alongside the `.exe`. Framework-dependent apps are tiny but require the Windows App Runtime to be installed (or MSIX distribution, which installs it automatically). `cargo reactive build --target windows` should support both modes.
- **WinUI 3 initialization order:** `DesktopWindowXamlSource` requires calling `WindowsXamlManager::InitializeForCurrentThread()` on an STA thread with a `DispatcherQueueController` before creating any `UIElement`s, and tearing it down cleanly on exit.
- **Minimum OS version:** Windows App SDK 1.5+ targets Windows 10 1809+ and Windows 11, which covers essentially all supported Windows installations today.
