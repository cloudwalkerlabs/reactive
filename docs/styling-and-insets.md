# Styling, Theming, Safe Areas and Keyboard Insets

The [roadmap](./roadmap.md) tracks implementation. The design research below
was captured on 2026-12-06.

## Window insets in an app

Read `ctx.use_context(&WINDOW_INSETS)` within a `Window` subtree. The signal
reports whole Android dp or UIKit points. A desktop window reports zero.

The default mobile window places its content within the safe area. Use
`Window::new(...).edge_to_edge(true)` to draw behind system bars and apply
safe-area padding where the content needs it. For a bottom control in an
edge-to-edge window, use the larger of `safe_area.bottom` and `ime.bottom`
because both are measured from the same edge. The widgets demo opts into
edge-to-edge and pads its controls using the signal. The text demo displays
the current keyboard overlap.

## Problem

Real apps need to look intentional, adapt to dark and light mode, distinguish primary from destructive actions, truncate long text, and keep interactive content clear of notches, home indicators, and the on-screen keyboard.

Right now:
- `Label` (`ui-core/src/widgets/label.rs`) exposes only `text`, `font_size`, and `alignment` (no color, weight, or line limit).
- `Button` (`ui-core/src/widgets/button.rs`) takes only a plain `String` title and `enabled`.
- `Image` (`ui-core/src/widgets/image.rs`) has no content-fit mode.
- There is no color type, color-scheme signal, or container background/corner-radius/border support.
- Safe areas are applied unconditionally at the window root (`ReactiveRootView` in `ui-core/src/uikit/ui/window.rs` and `setFitsSystemWindows(true)` in `ui-core/src/android/ui/window.rs`), so apps cannot draw edge-to-edge backgrounds or react to the on-screen keyboard.

## Architectural fit

[architecture-principles.md](./architecture-principles.md) explicitly warns against turning `Modifier` into a generic custom-drawing or wrapper-view system. We should stay within two boundaries:

1. **Prefer direct native view properties over wrapper views.** Background color, corner radius, border, opacity, text color, and font weight are native properties on `NSView`/`CALayer`, `UIView.layer`, Android `View`/`GradientDrawable`, and `GtkWidget` CSS. Applying them directly on the widget's native view adds zero extra views and zero shadow-tree machinery.
2. **Semantic colors first, explicit RGBA second.** Native platforms have system semantic colors (label, secondary label, background, grouped surface, accent, destructive) that automatically adapt to Light/Dark mode and high-contrast settings. Exposing a `Color` enum with semantic variants plus `Color::rgba(...)` gives apps native appearance by default.

## Proposed surfaces

### 1. Color and ColorScheme

```rust
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Color {
    // Semantic (resolved by the platform for the current appearance)
    Label,
    SecondaryLabel,
    Background,
    SecondaryBackground,
    Accent,
    Destructive,
    Separator,
    // Explicit sRGB
    Rgba { r: f32, g: f32, b: f32, a: f32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorScheme {
    Light,
    Dark,
}
```

Each backend provides a `COLOR_SCHEME: ContextKey<ColorScheme>` (or a read-only signal on `SetupContext`) updated whenever the OS switches between light and dark mode.

### 2. Extending existing widgets

- **`Label`:**
  - `color(impl Signal<Value = Color>)`
  - `font_weight(impl Signal<Value = FontWeight>)` (`Regular`, `Medium`, `Semibold`, `Bold`)
  - `max_lines(impl Signal<Value = Option<usize>>)` (with tail ellipsis truncation when exceeded)
- **`Button`:**
  - `role(ButtonRole)` (`Default`, `Primary`, `Destructive`, `Plain`) — maps to native button styles (`NSBezelStyle`/tint, `UIButtonConfiguration`, Android tint/borderless style, GTK `.suggested-action` / `.destructive-action` / `.flat`).
  - Long-term: consider `Button::with_content(child, on_click)` or icon support for toolbar/card buttons.
- **`Image`:**
  - `content_fit(impl Signal<Value = ContentFit>)` (`Contain`, `Cover`, `Fill`) — maps to `NSImageScaling`, `UIViewContentMode`, `ImageView.ScaleType`, `gtk4::ContentFit`.
- **Container surface styling (on `Flex` and `Stack`, or via `NativeView` props rather than layout modifiers):**
  - `background(impl Signal<Value = Option<Color>>)`
  - `corner_radius(impl Signal<Value = f32>)`
  - `border(impl Signal<Value = Option<(f32, Color)>>)`
  - `opacity(impl Signal<Value = f32>)`
  - Keeping these as props on container/view types (or a small `SurfaceStyle` bound in `NativeView`) avoids mixing visual drawing into the Taffy layout `Modifier` and avoids triggering relayouts when a color changes.

### 3. Safe areas and keyboard (IME) insets

Replace the hard-coded root-only safe area clamping with a reactive insets context provided by `Window`:

```rust
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WindowInsets {
    pub safe_area: EdgeInsets, // status bar, notch, home indicator, nav bar
    pub ime: EdgeInsets,       // on-screen keyboard overlap
}
```

- `Window` provides `WINDOW_INSETS` as a `ReadSignal<WindowInsets>` in context.
- By default, `Window` can keep today's safe-by-default behavior (insetting the root by `safe_area`), with an opt-in `.edge_to_edge(true)` on `Window` for apps that want full-bleed backgrounds and apply `safe_area` / `ime` padding selectively via `Modifier::new().paddings(...)` (which already triggers relayout via `FunctionTracker`).
- Combined with `ime` insets, a form screen or chat composer simply adds `insets.read().ime.bottom` (or `max(safe_area.bottom, ime.bottom)`) to its bottom padding, and Taffy reflows smoothly when the keyboard opens or closes.

## Per-platform mapping

| Feature | AppKit | UIKit | Android | GTK4 |
|---|---|---|---|---|
| **ColorScheme** | `NSApp.effectiveAppearance` KVO (`NSAppearanceNameDarkAqua`) | `UITraitCollection.userInterfaceStyle` via `traitCollectionDidChange:` / `registerForTraitChanges:` | `Configuration.uiMode & UI_MODE_NIGHT_MASK` in `onConfigurationChanged` | `GtkSettings::gtk-application-prefer-dark-theme` / `xdg-desktop-portal` color-scheme |
| **Semantic colors** | `NSColor.labelColor`, `controlAccentColor`, `windowBackgroundColor`, `systemRedColor` | `UIColor.labelColor`, `tintColor`, `systemBackgroundColor`, `systemRedColor` | Theme attributes (`android.R.attr.textColorPrimary`, `colorAccent`, `colorBackground`) resolved via `TypedValue` | GTK CSS named colors (`@theme_fg_color`, `@theme_bg_color`, `@accent_bg_color`, `@destructive_bg_color`) |
| **Background / radius / border** | `view.setWantsLayer(true)` + `CALayer` (`backgroundColor`, `cornerRadius`, `borderWidth`, `borderColor`) | `view.layer()` (`backgroundColor`, `cornerRadius`, `borderWidth`, `borderColor`) | `GradientDrawable` (`setColor`, `setCornerRadius`, `setStroke`) + `ViewOutlineProvider` for clipping | Per-widget `gtk4::CssProvider` (or shared dynamic stylesheet with unique class name) |
| **Label truncation** | `NSTextField.setMaximumNumberOfLines:` + `NSLineBreakByTruncatingTail` | `UILabel.setNumberOfLines:` + `NSLineBreakByTruncatingTail` | `TextView.setMaxLines:` + `TextUtils.TruncateAt.END` | `gtk4::Label::set_lines` + `PangoEllipsizeMode::End` |
| **Safe area insets** | `NSWindow.contentLayoutRect` / `view.safeAreaInsets` (macOS 11+) | `UIView.safeAreaInsets` in `safeAreaInsetsDidChange` | `View.setOnApplyWindowInsetsListener` (`WindowInsets.Type.systemBars() \| displayCutout()` on API 30+, `getSystemWindowInset*` fallback) | Always zero |
| **Keyboard (IME) insets** | Always zero | `UIKeyboardWillChangeFrameNotification` converted into the window's coordinate space | `WindowInsets.Type.ime()` (API 30+) + `WindowInsetsAnimation.Callback` for smooth tracking | Always zero (or Wayland/OSK if needed later) |

## Integration into this repo

1. **No layout thrash on color changes.** `Label::color`, `background`, and `opacity` should bind via `NativeView::bind` (`Prop`), *not* call `flex::invalidate_layout`. Only `font_weight` and `max_lines` affect intrinsic size and need layout invalidation.
2. **AppKit `CALayer` dark-mode gotcha.** `CALayer.backgroundColor` and `borderColor` store resolved `CGColor`s, which do *not* automatically update when the user toggles macOS Dark Mode. Either re-apply semantic colors in `viewDidChangeEffectiveAppearance` on `ReactiveFlexView`/`ReactiveStackView` or bind them to the `COLOR_SCHEME` signal. (The same applies to `UIView.layer.borderColor` on UIKit.)
3. **Android `EdgeToEdge` and `fitsSystemWindows`.** `ui-core/src/android/ui/window.rs` currently calls `frame.setFitsSystemWindows(true)`. Replacing that with an `OnApplyWindowInsetsListener` on the root `FrameLayout` (via a small helper in `android-lib`) lets Rust receive both `systemBars` and `ime` insets in dp and update the `WINDOW_INSETS` signal.
4. **GTK CSS provider overhead.** Creating a separate `CssProvider` per widget is fine for tens of widgets but slow inside a `ListView` with hundreds of rows. Keep a lightweight per-widget provider only for views that actually set dynamic surface styling, and prefer built-in CSS classes (`.suggested-action`, `.destructive-action`, `.flat`) for `ButtonRole`.

## Open questions

- **Unit type for `EdgeInsets` and sizes.** `EdgeInsets` in `ui-core/src/widgets/common_modifiers.rs` currently uses `usize`, while `font_size` uses `f64` and `Window` uses `f32`. Before exposing `WindowInsets` and `corner_radius` publicly, standardize on `f32` (matching Taffy and `ListState`'s `scroll_offset`) or keep integer dp/pt explicitly.
- **Custom fonts.** Should `font_family` load bundled font assets through `resources/` in the same phase, or defer custom font loading until `resources/` mobile bundling is wired up?
- **Keyboard animation frames.** On iOS and Android API 30+, the keyboard animates in over ~250ms. Reporting only the target end frame (with native animation) vs. per-frame `WindowInsetsAnimation` progress has very different CPU/tick cost — start with target end frame until core has per-signal subscriber tracking.
