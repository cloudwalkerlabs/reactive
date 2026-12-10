# Assets & Resources

Reactive includes two companion crates — **`resources`** (runtime) and **`resources-build`** (compile-time codegen) — for bundling density-aware images, dark-mode asset variants, and localized strings into your Rust binary with compile-time type safety.

---

## Overview

`resources-build` scans your asset and `.ftl` string directories at compile time and generates typed Rust descriptors embedded via `include_bytes!`. At runtime, `resources` resolves the best variant for the active `locale`, screen `density` (`ldpi`..`xxxhdpi`), and `color_scheme` (`Light` / `Dark`), and updates reactively when the `reactive` feature is enabled.

> **Tip:** Because assets are embedded in the binary, this is ideal for icons, UI illustrations, and translations. For large media files (such as videos), load them from disk or platform app bundles instead.

---

## 1. Setup `build.rs`

Add `resources` (with the `reactive` feature) to `[dependencies]` and `resources-build` to `[build-dependencies]` in `Cargo.toml`, then create `build.rs`:

```rust
fn main() {
    resources_build::generate("res", "strings").expect("generate resources");
}
```

Include the generated module in `src/lib.rs`:

```rust
mod generated_resources {
    include!(concat!(env!("OUT_DIR"), "/resources.rs"));
}
```

---

## 2. Organize Assets & Strings

### Binary Assets (`res/`)

Place assets in qualifier subdirectories (`default/`, `xhdpi/`, `night/`, `en-US-hdpi/`, `fr-night/`, etc.):

```text
res/
  default/
    icons/
      logo.png
  night/
    icons/
      logo.png          # automatically chosen in Dark mode
  xhdpi/
    icons/
      logo.png          # chosen on high-density displays
```

This generates:
```rust
generated_resources::assets::icons::LOGO // &'static AssetDescriptor<BinaryData>
```

### Localized Strings (`strings/`)

Use Fluent-style `.ftl` files in either flat (`strings/en-US.ftl`) or directory (`strings/en-US/home.ftl`) layout:

```ftl
# strings/en-US.ftl
welcome = Welcome to Reactive!
items_left = You have { $count } items remaining.
```

```ftl
# strings/fr.ftl
welcome = Bienvenue dans Reactive !
items_left = Il vous reste { $count } éléments.
```

This generates:
- `generated_resources::strings::WELCOME` (no parameters)
- `generated_resources::strings::ITEMS_LEFT` + a typed struct `ItemsLeft { pub count: String }`

---

## 3. Using Resources Reactively

Provide a `ResourceContext` near your app root, then resolve assets and translations inside any component:

```rust
use resources::reactive::{provide_resource_context, use_resource_context};
use resources::{ColorScheme as ResColorScheme, Density, LanguageIdentifier, ResourceContext};

fn app(ctx: &mut SetupContext) {
    let res_ctx = provide_resource_context(
        ctx,
        ResourceContext {
            locale: "en-US".parse::<LanguageIdentifier>().unwrap(),
            density: Density::Xhdpi,
            color_scheme: ResColorScheme::Light,
        },
    );

    // Optional: sync ResourceContext with Reactive's COLOR_SCHEME and LOCALE contexts!
    if let Some(scheme) = ctx.use_context(&COLOR_SCHEME) {
        let res_ctx = res_ctx.clone();
        ctx.create_effect(move |_, _| {
            let is_dark = scheme.read() == ColorScheme::Dark;
            res_ctx.update_with(|rc| {
                let next = if is_dark { ResColorScheme::Dark } else { ResColorScheme::Light };
                if rc.color_scheme != next {
                    rc.color_scheme = next;
                    true
                } else {
                    false
                }
            });
        });
    }

    ctx.child(Window::new("Resources Demo", content_view, 400.0, 300.0));
}

fn content_view(ctx: &mut SetupContext) {
    let res = use_resource_context(ctx);
    let remaining = ctx.create_signal(3_usize);

    // Reactive static translation
    let welcome = res.resolve_translation(ctx, generated_resources::strings::WELCOME);

    // Reactive parameterized translation
    let status = res.translate_with(ctx, generated_resources::strings::ITEMS_LEFT, move || {
        generated_resources::strings::ItemsLeft {
            count: remaining.read().to_string(),
        }
    });

    // Reactive image asset
    let logo_data = res.resolve_asset(ctx, generated_resources::assets::icons::LOGO);
    let logo_img = ctx.create_memo(move || {
        ImageCodec::decode_static(logo_data.read().data()).expect("valid PNG")
    });

    ctx.child(
        Flex::new(
            FlexProps {
                direction: FlexDirection::Column,
                gap: FlexUnit::Absolute(12),
                ..Default::default()
            }
            .into_signal(),
        )
        .with_child(move |_| Image::new(logo_img, Some("Logo")).modifier(Modifier::new().sized(64, 64)))
        .with_child(move |_| Label::new(move || welcome.read().to_string()))
        .with_child(move |_| Label::new(status)),
    );
}
```

## 4. Native Vector Resources (`.svg`)

Drop `.svg` files into `res/default/` (and optionally `res/night/` for dark-mode illustrations) and render them directly with `Image::vector` — no manual conversion tools, no density folders, and no `ImageCodec` boilerplate:

```text
res/
  default/
    icons/
      settings.svg
      star.svg
    illustrations/
      sky-badge.svg
  night/
    illustrations/
      sky-badge.svg     # automatically used in Dark mode
```

`resources-build` emits typed `VectorAsset` constants (re-exported from `reactive::prelude::*`) that implement `Signal`:

```rust
// Theme-tinted monochrome icon
Image::vector(assets::icons::SETTINGS, Some("Settings"))
    .tint(move || Some(theme.read().colors.accent))
    .modifier(Modifier::new().sized(24usize, 24usize))

// Reactive icon switching
Image::vector(
    move || if starred.read() { assets::icons::STAR_FILLED } else { assets::icons::STAR },
    Some("Favorite"),
)
.tint(move || Some(theme.read().colors.accent))

// Multi-color illustration (omit `.tint(...)` or pass `None` to keep original colors)
Image::vector(assets::illustrations::SKY_BADGE, Some("Sky"))
    .modifier(Modifier::new().sized(72usize, 72usize))
```

### How each platform renders vectors

- **Android:** `reactive-gradle-plugin` converts `res/default/**/*.svg` and `res/night/**/*.svg` into `drawable/` and `drawable-night/` `VectorDrawable` XMLs via `Svg2Vector`. Raw SVG bytes are not embedded in the `.so`. Both managed and ejected Android Gradle projects get this automatically.
- **iOS (UIKit):** `cargo-reactive` stages `Assets.xcassets/<name>.imageset/` with `preserves-vector-representation: true` and compiles `Assets.car` via Xcode `actool`. Raw SVG bytes are not embedded in the static library.
- **macOS (AppKit):** `cargo reactive build/run --target macos` compiles `Assets.xcassets` into `Contents/Resources/Assets.car`. Plain `cargo run` (unbundled) falls back to build-time `svg2pdf`-generated PDF data rendered natively by `NSImage`.
- **Linux (GTK 4):** Embedded SVG bytes are rendered natively at live widget bounds and DPI scale through a `librsvg`-backed `gdk::Paintable` with GSK color-matrix tinting.
- **Windows (WinUI 3):** Embedded SVG bytes are loaded into `SvgImageSource` with reactive tinting and `COLOR_SCHEME` dark-variant selection.

### Supported SVG subset & lints

- Every `.svg` must define a positive `viewBox` (or numeric `width`/`height` attributes).
- Density/locale qualifiers (e.g. `xhdpi/icon.svg`) and canonical name collisions (e.g. `star-filled.svg` and `star_filled.svg`) fail the build immediately.
- Android `VectorDrawable` does not support `<filter>`, `<mask>`, `<text>`, `<foreignObject>`, or embedded `<image>` elements. `resources-build` emits early `cargo:warning=` diagnostics on every host OS when these appear.

---

**Next:** [Accessibility & Localization →](./accessibility-and-i18n.md)
