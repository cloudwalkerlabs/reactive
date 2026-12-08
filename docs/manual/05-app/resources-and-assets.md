# Assets & Resources

Reactive includes two companion crates — **`resources`** (runtime) and **`resources-build`** (compile-time codegen) — for bundling density-aware images, dark-mode asset variants, and localized strings into your Rust binary with compile-time type safety.

---

## Concept & Trade-Offs

### Pros
- **Compile-time checked asset paths & translation parameters.** Misspelling an asset name or forgetting a `{ $count }` placeholder is a Rust compiler error, not a runtime crash.
- **Qualifier-based resolution.** Automatically picks the best variant for the user's current `locale`, screen `density` (`ldpi`..`xxxhdpi`), and `color_scheme` (`Light` / `Dark`).
- **Reactive switching.** With the `reactive` feature enabled on `resources`, changing locale or dark mode updates resolved assets and translations automatically.

### Cons & Trade-Offs
- **Embedded via `include_bytes!`.** Great for icons, UI illustrations, and translations; for very large media files (videos, multi-megabyte bundles), prefer loading from disk or platform app bundles instead of compiling them into the binary.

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

---

**Next:** [Accessibility & Localization →](./accessibility-and-i18n.md)
