# Modifiers, Styling & Theming

Reactive separates **layout metadata** (`Modifier`), **container surface chrome** (`SurfaceStyle`), and **semantic theming** (`Color`, `COLOR_SCHEME`, `CONTENT_INSETS`).

---

## Modifiers (`Modifier` & `CommonModifiers`)

A `Modifier` is a lightweight map of typed keys to reactive signals attached to a widget via `.modifier(...)`.

### Common Modifiers

Imported automatically via `reactive::prelude::*` (`CommonModifiers`):

```rust
Modifier::new()
    .paddings(EdgeInsets::all(16))                    // or EdgeInsets::symmetric(vertical, horizontal)
    .width(200)                                       // fixed width
    .height(44)                                       // fixed height
    .sized(200, 44)                                   // fixed width and height
    .accessibility(Accessibility::new().label("Save")) // see Accessibility guide
```

Because every modifier method takes a `Signal`, padding and size can react to state or system insets without rebuilding the widget:

```rust
let compact = ctx.create_signal(false);

Modifier::new().paddings(move || {
    if compact.read() {
        EdgeInsets::all(8)
    } else {
        EdgeInsets::all(20)
    }
})
```

### Combining Modifiers
Use `.then(other)` to merge two modifiers:

```rust
let base = Modifier::new().paddings(EdgeInsets::all(12));
let stretched = base.then(Modifier::new().with(scope.flex_grow(), 1.0));
```

### Scope of Modifiers
Modifiers in Reactive carry layout metadata and native view properties (padding, size, flex item props, accessibility). Visual backgrounds, borders, and rounded corners live on container surfaces (`SurfaceStyle`) so widgets remain thin wrappers around real native views.

---

## Surface Styling (`SurfaceStyle`)

Both `Flex` and `Stack` accept `.surface_style(impl Signal<Value = SurfaceStyle>)` to style cards, badges, banners, and panels:

```rust
Flex::new(
    FlexProps {
        direction: FlexDirection::Column,
        gap: FlexUnit::Absolute(8),
        ..Default::default()
    }
    .into_signal(),
)
.modifier(Modifier::new().paddings(EdgeInsets::all(16)))
.surface_style(
    SurfaceStyle {
        background: Some(Color::SecondaryBackground),
        corner_radius: 12.0,
        border: Some((1.0, Color::Separator)),
        opacity: 1.0,
    }
    .into_signal(),
)
.with_child(|_| Label::new("Card Title").font_weight(FontWeight::Bold.into_signal()))
.with_child(|_| Label::new("Adapts automatically to light and dark mode.").color(Color::SecondaryLabel.into_signal()))
```

`SurfaceStyle` fields:
- `background: Option<Color>` (default `None`)
- `corner_radius: f32` (default `0.0`)
- `border: Option<(f32, Color)>` — `(width, color)` (default `None`)
- `opacity: f32` (default `1.0`)

---

## Semantic Colors & Dark Mode (`Color` & `COLOR_SCHEME`)

### Prefer Semantic `Color` Variants

`Color` provides platform-native semantic tokens alongside explicit RGBA:

| Variant | Meaning |
|---|---|
| `Color::Label` | Primary foreground text |
| `Color::SecondaryLabel` | Muted/secondary text |
| `Color::Background` | Primary window/page background |
| `Color::SecondaryBackground` | Grouped card/surface background |
| `Color::Accent` | System accent / tint color |
| `Color::Destructive` | Error / destructive action color |
| `Color::Separator` | Hairline borders and dividers |
| `Color::rgba(r, g, b, a)` | Explicit linear/sRGB `0.0..=1.0` color |

**Why semantic colors?** On every OS (macOS, iOS, Android, GTK, WinUI), semantic `Color` variants automatically resolve to the platform's real light/dark palette and adapt immediately when the user toggles system dark mode — no manual theme switching required.

### Reacting to `COLOR_SCHEME`

When you *do* need custom logic based on light vs. dark mode (such as choosing a custom `Color::rgba` or switching an illustration), read the built-in `COLOR_SCHEME` context:

```rust
let scheme = ctx.use_context(&COLOR_SCHEME);

let badge_color = move || match scheme.as_ref().map(|s| s.read()) {
    Some(ColorScheme::Dark) => Color::rgba(0.25, 0.45, 0.95, 1.0),
    _ => Color::rgba(0.10, 0.30, 0.80, 1.0),
};
```

---

## Safe Areas & Keyboard Insets

Windows, navigation screens, and tab pages fit their content inside the safe area by default. Give a screen its usual spacing, such as 16 points of padding, and the native host accounts for system bars and cutouts.

Use `.edge_to_edge(true)` on [`Window`](./widgets-overview.md#window), `NavigationStack`, or `TabView` to let that host's content extend under system bars where its parent offers that space. Read `CONTENT_INSETS` to keep particular controls clear of the remaining overlap:

```rust
fn root_view(ctx: &mut SetupContext) {
    let insets = ctx.use_context(&CONTENT_INSETS);

    ctx.child(
        Flex::new(
            FlexProps {
                direction: FlexDirection::Column,
                gap: FlexUnit::Absolute(12),
                ..Default::default()
            }
            .into_signal(),
        )
        .modifier(Modifier::new().paddings(move || {
            let base = EdgeInsets::all(16);
            match insets.as_ref().map(|s| s.read()) {
                Some(insets) => base.plus(&EdgeInsets {
                    top: insets.safe_area.top.max(insets.ime.top),
                    right: insets.safe_area.right.max(insets.ime.right),
                    bottom: insets.safe_area.bottom.max(insets.ime.bottom),
                    left: insets.safe_area.left.max(insets.ime.left),
                }),
                None => base,
            }
        }))
        .with_child(|_| Label::new("Always clear of notches and the keyboard!")),
    );
}
```

`CONTENT_INSETS` is relative to the nearest host's content viewport in logical pixels. Edges already handled by the native hosts are zero. The `safe_area` field reports overlap from system bars, cutouts, or native navigation chrome. The `ime` field reports keyboard overlap, which can change independently. `WINDOW_INSETS` still reports the window-relative values.

---

**Next:** [Text Editing & Forms →](./text-input.md)
