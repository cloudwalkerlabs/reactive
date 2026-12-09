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

## Reactive Theme Provider (`Theme` & `ThemeProvider`)

To share a brand palette, typography scale, spacing scale, and card radius across screens, wrap window content in [`ThemeProvider`](../../../ui-core/src/widgets/theme.rs). `ThemeProvider` is a logical component (it adds no native view) that installs a reactive `Signal<Value = Theme>` into context so descendants can read it via `use_theme(ctx)` (or `ctx.use_context(&THEME)`).

### 1. Window-Content Provider

Mount `ThemeProvider` inside each window's content so it can read that window's `COLOR_SCHEME` while keeping the user's palette preference (`System`, `Light`, `Dark`) in app state:

```rust
#[derive(Clone, Copy, PartialEq, Eq)]
enum ThemePreference { System, Light, Dark }

fn settings_window(ctx: &mut SetupContext, pref: StoredSignal<ThemePreference>) {
    let scheme = ctx.use_context(&COLOR_SCHEME);
    let theme = move || {
        let dark = match pref.read() {
            ThemePreference::Light => false,
            ThemePreference::Dark => true,
            ThemePreference::System => matches!(scheme.as_ref().map(Signal::read), Some(ColorScheme::Dark)),
        };
        if dark { brand_dark_theme() } else { brand_light_theme() }
    };

    ctx.child(ThemeProvider::new(theme, |_| settings_screen));
}
```

### 2. Stock Control Theme Defaults & Precedence

Inside a `ThemeProvider`, stock controls automatically inherit theme tokens for any property not explicitly set on the widget. Resolution order is always **explicit widget prop → nearest `ThemeProvider` role → native platform default**. Outside a `ThemeProvider`, unset props retain their native defaults.

| Widget | Property | Theme Role |
| --- | --- | --- |
| `Label` | `color` | `theme.colors.text_primary` |
| `Label` | `font_size` | `theme.typography.body.font_size` |
| `Label` | `font_weight` | `theme.typography.body.font_weight` |
| `Button` (`ButtonRole::Primary`) | `accent` | `theme.colors.accent` |
| `TextInput` | `color` | `theme.colors.text_primary` |
| `TextInput` | `placeholder_color` | `theme.colors.text_secondary` |

Opt into the heading style or override a single property without repeating the inherited roles:

```rust
// Inherits body font_size, body font_weight, and colors.text_primary:
Label::new("Body copy")

// Opts into heading typography; still inherits colors.text_primary:
Label::new("Settings")
    .font_size(move || theme.read().typography.heading.font_size)
    .font_weight(move || theme.read().typography.heading.font_weight)

// Overrides only color; still inherits body typography:
Label::new("Muted caption")
    .color(move || theme.read().colors.text_secondary)

// Primary button inherits theme.colors.accent; explicit .accent(...) wins:
Button::new("Save", on_save).role(ButtonRole::Primary)
```

### 3. Reusable Components Projecting Theme Tokens

Reusable components read `use_theme(ctx)` once during setup and project tokens into existing widget props so palette changes update live views in place without rebuilding the component tree:

```rust
fn themed_card<C: Component + 'static>(
    content: impl FnOnce(&mut SetupContext) -> C + 'static,
) -> impl Component + 'static {
    move |ctx: &mut SetupContext| {
        let theme = use_theme(ctx).expect("themed_card requires ThemeProvider");
        let pad = theme.clone();
        ctx.child(
            Flex::new(FlexProps { direction: FlexDirection::Column, ..Default::default() }.into_signal())
                .modifier(Modifier::new().paddings(move || EdgeInsets::all(pad.read().spacing.md)))
                .surface_style(move || theme.read().surface_style())
                .with_child(move |_| move |ctx: &mut SetupContext| {
                    let child = content(ctx);
                    ctx.child(child);
                }),
        );
    }
}
```

### 4. Nested Overrides

Each `ThemeProvider` supplies a complete `Theme`, and the closest provider wins. To override specific roles while staying reactive to outer theme changes, derive a signal from `use_theme(ctx)`:

```rust
fn promo_section(ctx: &mut SetupContext) {
    let outer = use_theme(ctx).expect("outer ThemeProvider");
    ctx.child(ThemeProvider::new(
        move || {
            let mut t = outer.read();
            t.colors.accent = Color::rgba(0.85, 0.36, 0.18, 1.0);
            t
        },
        |_| promo_card,
    ));
}
```

### 5. App-Specific Roles via Your Own Context

Keep `Theme` focused on shared cross-platform tokens. For domain-specific roles (such as a status badge color or chart palette), define your own `ContextKey<T>` and install it alongside `ThemeProvider`:

```rust
use reactive::core::ContextKey;

#[derive(Clone, Copy)]
struct StatusColors {
    success: Color,
    warning: Color,
}

static STATUS_COLORS: ContextKey<StatusColors> = ContextKey::new();
```

Install a reactive `Signal<Value = StatusColors>` with `ctx.set_context(&STATUS_COLORS, ...)` in the same scope as `ThemeProvider`, and read it with `ctx.use_context(&STATUS_COLORS)`. See [`examples/widgets-demo`](../../../examples/widgets-demo/src/lib.rs) for a complete runnable Settings screen with palette switching and nested overrides.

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
