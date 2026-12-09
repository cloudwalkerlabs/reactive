# Everyday Widgets

Reactive ships a shared vocabulary of native widgets. Each widget maps directly to a real platform control — `NSTextField`/`UILabel`/`TextView`/`gtk::Label`/`TextBlock` for `Label`, `NSButton`/`UIButton`/`android.widget.Button`/`gtk::Button`/`WinUI Button` for `Button`, and so on.

All examples below assume `use reactive::prelude::*;`.

---

## `Window`

The top-level container for your UI:

```rust
Window::new("My App", root_view, 480.0, 360.0)
    .edge_to_edge(true) // mobile: extend behind system bars (pair with CONTENT_INSETS)
    .on_close_request(|| {
        // desktop: return `true` to allow closing, `false` to veto (e.g. unsaved changes)
        true
    })
```

- `title` is a `Signal<Value = String>` (it can update dynamically, e.g., to show an unsaved indicator).
- `width` and `height` set the initial window size on desktop; on mobile they are ignored in favor of the screen size.

---

## `Label`

Displays static or reactive text:

```rust
Label::new(move || format!("Hello, {}", name.read()))
    .font_size(18.0)                                // Signal<Value = f64>
    .font_weight(FontWeight::Semibold.into_signal()) // Regular | Medium | Semibold | Bold
    .color(Color::Label.into_signal())              // Semantic or Rgba color
    .alignment(TextAlignment::Leading.into_signal()) // Leading | Center | Trailing
    .max_lines(Some(2).into_signal())               // None = unlimited
```

Every builder method takes a `Signal`, so font size, color, weight, alignment, and line limit can all react to state or `COLOR_SCHEME`. Inside a [`ThemeProvider`](./modifiers-and-styling.md#reactive-theme-provider-theme--themeprovider), unset `color`, `font_size`, and `font_weight` automatically inherit `theme.colors.text_primary`, `theme.typography.body.font_size`, and `theme.typography.body.font_weight`.

---

## `Button` and `Pressable`

### `Button`
A native clickable button with semantic styling roles:

```rust
Button::new("Save Changes", move || save_form())
    .role(ButtonRole::Primary)     // Default | Primary | Destructive | Plain
    .accent(Color::Accent.into_signal()) // Optional Signal<Value = Color> for ButtonRole::Primary
    .enabled(can_save.clone())     // Signal<Value = bool>
```

Note that `role(...)` takes a `ButtonRole` directly (not a signal), while `title`, `accent`, and `enabled` are reactive signals. Inside a [`ThemeProvider`](./modifiers-and-styling.md#reactive-theme-provider-theme--themeprovider), `ButtonRole::Primary` inherits `theme.colors.accent` when `.accent(...)` is unset; other roles retain their native platform treatments.

### `Pressable`
When you want an arbitrary layout — such as a rich card or list row with an icon, title, and subtitle — to respond to taps/clicks, wrap it in `Pressable`:

```rust
Pressable::new(
    move |_ctx| {
        Flex::new(
            FlexProps {
                direction: FlexDirection::Row,
                gap: FlexUnit::Absolute(12),
                align_items: AlignItems::Center,
                ..Default::default()
            }
            .into_signal(),
        )
        .modifier(Modifier::new().paddings(EdgeInsets::all(12)))
        .with_child(|_| Label::new("Account Settings"))
        .with_child(|_| Label::new("›"))
    },
    move || open_settings(),
)
```

> **Tip:** Prefer `Button` for standard actions so you get native button styling, keyboard focus, and accessibility roles automatically. Use `Pressable` for custom tappable surfaces, and pair it with [`.accessibility(...)`](../05-app/accessibility-and-i18n.md) when needed.

---

## `Image` and `ImageCodec`

Decode image bytes once using `ImageCodec` into a cheap, cloneable `NativeHandle`, then pass it to `Image::new`:

```rust
static LOGO_BYTES: &[u8] = include_bytes!("../assets/logo.png");

let logo = ImageCodec::decode_static(LOGO_BYTES).expect("valid PNG");
// Or for runtime-loaded bytes: ImageCodec::decode_owned(vec_of_bytes)

Image::new(logo.into_signal(), Some("App logo"))
    .content_fit(ContentFit::Contain.into_signal()) // Contain | Cover | Fill
    .modifier(Modifier::new().sized(120, 120))
```

- The second argument to `Image::new` is an optional accessibility description (`Option<impl Signal<Value = S>>`). Pass `None::<&str>` for decorative images.
- For density-aware and dark-mode image variants, see [Assets & Resources](../05-app/resources-and-assets.md).

---

## `Toggle`, `Slider`, and `Picker`

These three controls follow a **controlled signal** pattern: you pass a reactive signal for the current value and a callback that updates it.

### `Toggle`
```rust
let dark_mode = ctx.create_signal(false);
let dark_for_cb = dark_mode.clone();

Toggle::new(dark_mode, move |checked| {
    dark_for_cb.update_if_changes(checked);
})
.enabled(true)
```

### `Slider`
`Slider` operates on `usize` values within a `Range<usize>`:

```rust
let volume = ctx.create_signal(50_usize);
let vol_for_cb = volume.clone();

Slider::new(volume, (0..101).into_signal(), move |v| {
    vol_for_cb.update_if_changes(v);
})
```

### `Picker`
`Picker` lets the user select one item from a `Vec<String>`:

```rust
let options = vec!["Small".to_string(), "Medium".to_string(), "Large".to_string()];
let selected = ctx.create_signal(Some(1_usize));
let sel_for_cb = selected.clone();

Picker::new(options.into_signal(), selected, move |index| {
    sel_for_cb.update_if_changes(Some(index));
})
```

---

## `ProgressIndicator` and `Divider`

### `ProgressIndicator`
Supports both determinate progress bars (0–100) and indeterminate spinners:

```rust
// Determinate bar driven by a `Signal<Value = usize>`
ProgressIndicator::new_bar(progress.clone())

// Indeterminate activity spinner
ProgressIndicator::new_spinner()
```

### `Divider`
A thin native separator line (defaults to 1-unit thickness on its cross axis):

```rust
Divider::new(DividerOrientation::Horizontal)
// or DividerOrientation::Vertical
```

---

**See Also:** [`examples/widgets-demo`](../../../examples/widgets-demo/src/lib.rs) demonstrates all of these controls together.

**Next:** [Layout: Flex, Stack & ScrollView →](./layout.md)
