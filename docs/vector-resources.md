# Native Vector Resources

**Status** — Implemented across Milestones 1–4 (`resources`, `resources-build`, `reactive-gradle-plugin`, `cargo-reactive`, all five `ui-core` backends, `examples/widgets-demo`, and User Manual).

Apps should be able to drop standard `.svg` files into `res/` once and render them as crisp, theme-aware **native vector assets** across AppKit, UIKit, Android, GTK 4, and WinUI 3 — without shipping a Rust bitmap rasterizer and without making developers run manual conversion tools or touch platform project files.

## Developer experience contract

Developer ergonomics is the primary constraint. Adding and rendering a vector icon should take two steps:

1. **Drop an `.svg` file in `res/default/`** (and optionally `res/night/` when dark mode needs a different illustration; monochrome icons should use `.tint(...)` instead of duplicating files):
   ```text
   my-app/
   └── res/
       ├── default/
       │   └── icons/
       │       ├── settings.svg
       │       └── star.svg
       └── night/
           └── illustrations/
               └── empty-state.svg
   ```
2. **Use the generated constant directly in `Image`:**
   ```rust
   Image::vector(assets::icons::SETTINGS, Some("Settings"))
       .tint(move || Some(theme.read().colors.text_primary))
       .modifier(Modifier::new().size(24.0, 24.0))
   ```
   Reactive icon switching works the same way:
   ```rust
   Image::vector(
       move || if starred.read() { assets::icons::STAR_FILLED } else { assets::icons::STAR },
       Some("Favorite"),
   )
   .tint(move || Some(theme.read().colors.accent))
   ```

What developers must **not** have to do:
- No manual CLI conversions (`vd-tool`, Android Studio Vector Asset Studio, Inkscape, or Xcode Asset Catalog GUI).
- No density folders (`mdpi`/`xhdpi`/`xxhdpi`, `@2x`/`@3x`) for vector assets.
- No extra toolchain installs beyond what the target already requires (Gradle on Android, Xcode on Apple).
- No `ImageCodec::decode_static(...).unwrap()` boilerplate or manual `ResourceContext` plumbing just to display a bundled icon.
- No breakage in plain `cargo run` (unbundled desktop development) or `cargo test` (`MockPlatform`).

## Starting point

The workspace already has the pieces needed to wire this cleanly:

- [`resources`](../resources/src/assets.rs) and [`resources-build`](../resources-build/src/assets.rs) scan `res/<qualifier>/...` and generate typed constants in `$OUT_DIR/resources.rs`, currently emitting `BinaryData::Image` (via `imagesize`) or `BinaryData::Unknown` with `include_bytes!`.
- [`reactive-gradle-plugin`](../reactive-gradle-plugin/src/main/kotlin/io/cloudwalkerlabs/reactive/gradle/ReactivePlugin.kt) already hooks `androidComponents.onVariants` and registers generated directories via `variant.sources.jniLibs?.addGeneratedSourceDirectory(...)`; AGP's `variant.sources.res?.addGeneratedSourceDirectory(...)` is the direct sibling for generated Android resources.
- [`cargo-reactive/src/apple.rs`](../cargo-reactive/src/apple.rs) already generates `Assets.xcassets` for iOS (`xcodegen`) and builds macOS `.app` bundles (`bundle_macos`).
- [`ui-core`](../ui-core/src/widgets/image.rs) has `Image` and `ImageCodec` across all five backends plus `MockPlatform`, and reactive theming (`ThemeProvider`, `THEME`, `COLOR_SCHEME`) is in place.

The gaps are:
1. `resources-build` treats `.svg` files as opaque `BinaryData::Unknown`.
2. Neither `reactive-gradle-plugin` nor `cargo-reactive` packages app SVGs into native Android `VectorDrawable` or Apple `.xcassets` catalogs.
3. Backend `Image::NativeHandle` types are currently raster-only on four of the five platforms (`CGImage`, `Bitmap`, `gdk::Texture`, `BitmapImage`), and `Image` has no `vector` constructor or `tint` prop.

See [architecture principles](architecture-principles.md) and [reactive theme provider](theme-provider-handoff.md).

## Proposed architecture

### 1. Native vector format per platform

Every target backend renders vectors through its own native graphics stack:

| Backend | Build-time packaging | Runtime loading | Vector representation |
| --- | --- | --- | --- |
| **Android** | `reactive-gradle-plugin` runs Google's `Svg2Vector` (`com.android.tools:sdk-common`) to emit `drawable/<name>.xml` and `drawable-night/<name>.xml`; `aapt2` compiles them into the APK | `Resources.getIdentifier` + `Resources.getDrawable(id, theme)` | `android.graphics.drawable.VectorDrawable` (`Drawable`) |
| **UIKit (iOS)** | `cargo-reactive` emits `Assets.xcassets/<name>.imageset/` with the `.svg` and `Contents.json` (`preserves-vector-representation: true`); Xcode `actool` compiles `Assets.car` | `UIImage::imageNamed:` | `UIImage` (native vector) |
| **AppKit (macOS)** | `cargo-reactive` (`bundle_macos`) compiles `Assets.xcassets` with `xcrun actool` into `Contents/Resources/Assets.car`. For unbundled `cargo run`, `resources-build` embeds PDF bytes via `svg2pdf` | `NSImage::imageNamed:` (bundle) with fallback to `NSImage::initWithData:` (PDF `NSPDFImageRep`) | `NSImage` (native vector) |
| **GTK 4** | Raw `.svg` bytes embedded via `#[cfg(...)] include_bytes!` (no extra build step) | `librsvg` → scalable `gdk::Paintable` (or `gtk4::Svg` when available) | `gdk::Paintable` |
| **WinUI 3** | Raw `.svg` bytes embedded via `#[cfg(...)] include_bytes!` (no extra build step) | `SvgImageSource::SetSourceAsync` via `InMemoryRandomAccessStream` | `Microsoft.UI.Xaml.Media.ImageSource` |

Why this avoids the usual pitfalls:
- **Zero Rust rasterization** on every platform.
- **No duplicated bytes in mobile binaries:** Android and iOS load from their native compiled resource packages (`resources.arsc` / `Assets.car`) and do not embed raw `.svg` bytes in the Rust library.
- **Plain `cargo run` still works on macOS:** Unbundled dev binaries fall back to embedded CoreGraphics PDF data (`svg2pdf`, pure Rust) instead of silently failing `NSImage(named:)`.

### 2. Resource descriptor and codegen (`resources` + `resources-build`)

Add a dedicated `VectorAsset` type in [`resources/src/assets.rs`](../resources/src/assets.rs):

```rust
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VectorAsset {
    /// Canonical native resource identifier (e.g. `"reactive_icons_settings"`).
    /// Matches Android `[a-z0-9_]` rules and Apple `.imageset` names.
    pub name: &'static str,
    /// Intrinsic logical size parsed from the SVG `viewBox` (or `width`/`height`).
    pub width: f32,
    pub height: f32,
    /// Embedded payload on targets that load vectors from bytes (WinUI, GTK,
    /// and unbundled macOS PDF fallback). `None` on Android and iOS.
    pub light_bytes: Option<&'static [u8]>,
    pub dark_bytes: Option<&'static [u8]>,
}
```

Key rules for [`resources-build/src/assets.rs`](../resources-build/src/assets.rs):
- **Detection:** Any `.svg` file under `res/<qualifier>/...` emits a `pub const <NAME>: ::resources::VectorAsset` (rather than `AssetDescriptor<BinaryData>`).
- **Canonical naming:** Relative path `icons/arrow-left.svg` maps to Rust constant `assets::icons::ARROW_LEFT` and native name `"reactive_icons_arrow_left"` (lowercased, non-`[a-z0-9]` replaced with `_`, prefixed with `reactive_` so it never collides with host app resources or `AppIcon`). Fail the build immediately if two paths normalize to the same canonical name.
- **Intrinsic dimensions:** Parse `viewBox` (falling back to `width`/`height` attributes) at build time. Fail the build with a clear message if an SVG has no determinable dimensions.
- **Qualifiers:** Support `default/` and `night/` in v1 (matching `drawable/` + `drawable-night/` on Android and universal + `luminosity: dark` in Apple `.xcassets`). Reject density-qualified `.svg` files (`xhdpi/foo.svg`) with a helpful build error explaining that vectors belong in `default/` or `night/`.
- **Early Android compatibility lint:** Android's `VectorDrawable` does not support `<filter>`, `<mask>`, `<text>`, `<foreignObject>`, or embedded raster `<image>` elements. `resources-build` inspects SVGs during `cargo check` on *every* host OS and emits a `cargo:warning=` (or opt-in error) pointing to the exact file and element so macOS/Linux/Windows developers don't discover incompatibilities only during an Android CI build.
- **Target-gated embedding:** Emit `#[cfg(...)]` around `include_bytes!` so Android and iOS binaries do not pay for unused raw SVG bytes, while WinUI and GTK embed the `.svg` directly and macOS embeds a build-time `svg2pdf`-converted PDF (cached in `OUT_DIR`) for unbundled `cargo run`.

### 3. Shared widget API (`ui-core` + `reactive`)

Extend [`Image`](../ui-core/src/widgets/image.rs) without breaking existing raster `Image::new`:

```rust
pub trait Image: Component + WithModifier + Sized + 'static {
    type NativeHandle;

    /// Existing raster / custom handle constructor.
    fn new<S: Into<String>>(
        image: impl Signal<Value = Self::NativeHandle> + 'static,
        desc: Option<impl Signal<Value = S> + 'static>,
    ) -> Self;

    /// Render a bundled native vector resource.
    fn vector<S: Into<String>>(
        asset: impl Signal<Value = VectorAsset> + 'static,
        desc: Option<impl Signal<Value = S> + 'static>,
    ) -> Self;

    fn content_fit(self, fit: impl Signal<Value = ContentFit> + 'static) -> Self;

    /// Optional template tint color (typically bound to a `Theme` color role).
    /// `None` renders the vector's original colors.
    fn tint(self, color: impl Signal<Value = Option<Color>> + 'static) -> Self;
}
```

Design notes:
- `VectorAsset` implements `Copy`, `PartialEq`, and `Signal<Value = VectorAsset>` (via `reactive_core` constant-signal semantics, just like primitives), so both `Image::vector(assets::icons::SETTINGS, ...)` and `Image::vector(move || ..., ...)` work ergonomically with no `.into_signal()` call.
- Re-export `VectorAsset` from `reactive::prelude` so apps using `reactive` don't have to import it separately.
- **Intrinsic sizing:** When no explicit `.size(...)` modifier is provided, the native `Image` reports the vector's logical `(width, height)` from `viewBox`. When `.size(w, h)` or flex constraints are provided, the vector scales natively according to `ContentFit` (default `Contain`).
- **Dark mode switching:**
  - Android (`drawable-night/`) and Apple (`.xcassets` dark appearance) switch automatically with system appearance; when an app uses a custom `ThemeProvider` palette, `.tint(move || Some(theme.read().colors.text_primary))` updates the native view in place without reloading.
  - WinUI, GTK, and unbundled macOS read `COLOR_SCHEME` (already in context) to pick `dark_bytes` vs `light_bytes` when a `night/` variant exists.
- **Native escape hatches:** Existing `Image::new` continues to accept platform `NativeHandle`s, so platform-specific helpers (SF Symbols on Apple, `Drawable` resource IDs on Android, GTK icon theme names, WinUI `SymbolIcon` / `FontIcon`) remain first-class.

### 4. Backend `Image` handle upgrades and tinting

Each backend widens `Image::NativeHandle` to its vector-capable native image type (keeping `ImageCodec::decode_static` / `decode_owned` working unchanged for PNG/JPEG/WebP):

| Backend | `NativeHandle` change | Vector loading | `Image::tint(Option<Color>)` |
| --- | --- | --- | --- |
| **Android** | `Bitmap` → `Drawable` (`BitmapDrawable` for decoded bitmaps, `VectorDrawable` for vectors) | `Resources.getIdentifier(name, "drawable", pkg)` + `Resources.getDrawable(id, theme)` → `ImageView.setImageDrawable` | `ImageView.setImageTintList(ColorStateList.valueOf(argb))` (clear with `null` when `None`) |
| **UIKit** | `UIImage` (unchanged) | `UIImage::imageNamed:` | Toggle `UIImageRenderingMode::AlwaysTemplate` vs `AlwaysOriginal` + `UIImageView::setTintColor` |
| **AppKit** | `CGImage` → `NSImage` | `NSImage::imageNamed:` (`.app` bundle), falling back to `NSImage::initWithData:` (PDF) | `NSImage::setTemplate(color.is_some())` + `NSImageView::setContentTintColor` |
| **GTK 4** | `gdk::Texture` → `gdk::Paintable` | `librsvg`-backed `gdk::Paintable` (re-renders vector into Cairo/GSK snapshot at actual widget size and scale factor) | Render with `currentColor` / symbolic recoloring or GSK color-matrix node in the paintable's `snapshot` |
| **WinUI 3** | `WinImage` enum (`Raster(Arc<[u8]>)` \| `Svg(Arc<[u8]>)`) → `ImageSource` | `SvgImageSource::SetSourceAsync` on `XamlImage::SetSource` | Rewrite `currentColor` / monochrome fill or apply a WinUI `Tint` effect when `Some(color)` (evaluate `LoadedImageSurface` vs SVG `fill` override during Milestone 3) |

### 5. Build pipeline integration

#### Android (`reactive-gradle-plugin`)
- Add `implementation("com.android.tools:sdk-common:<agp-matched-version>")` to [`reactive-gradle-plugin/build.gradle.kts`](../reactive-gradle-plugin/build.gradle.kts).
- Add a cacheable Gradle task `ConvertReactiveVectors`:
  - `@InputDirectory` pointing to `<crateDir>/<resDir>` (default `res`, configurable on `ReactiveExtension` if overridden).
  - `@OutputDirectory` at `build/reactive/vectorRes/<variant>`.
  - Walks `default/**/*.svg` → `drawable/reactive_<path>.xml` and `night/**/*.svg` → `drawable-night/reactive_<path>.xml` using `Svg2Vector.parseSvgToXml(svgFile, outStream)`.
  - Fails the Gradle task with the SVG path and `Svg2Vector` error message if conversion fails.
- Wire it in [`ReactivePlugin.kt`](../reactive-gradle-plugin/src/main/kotlin/io/cloudwalkerlabs/reactive/gradle/ReactivePlugin.kt) inside `androidComponents.onVariants`:
  ```kotlin
  variant.sources.res?.addGeneratedSourceDirectory(vectorTask, ConvertReactiveVectors::outputDir)
  ```
- Because this lives inside the Gradle plugin, **both managed (`cargo reactive run --target android`) and ejected Android projects** get automatic SVG → `VectorDrawable` conversion with zero manual config.

#### iOS and macOS (`cargo-reactive`)
- In [`cargo-reactive/src/apple.rs`](../cargo-reactive/src/apple.rs), add a shared helper `stage_vector_xcassets(project, assets_dir)`:
  - Scans `<crate_dir>/res/default/**/*.svg` and `<crate_dir>/res/night/**/*.svg` using the exact same canonical naming rules as `resources-build` (share the naming logic in a small helper or `resources-build` crate so they can never drift).
  - Emits `<assets_dir>/<canonical_name>.imageset/` with the `.svg` file(s) and `Contents.json` (`"preserves-vector-representation": true`, `"scales": "single"`, plus `"appearances": [{ "appearance": "luminosity", "value": "dark" }]` when a `night/` variant exists).
  - Preserves existing `AppIcon.appiconset` inside the same `Assets.xcassets`.
- **iOS:** Always include `Assets.xcassets` in `project.yml` whenever either `icon` or any vector asset is present.
- **macOS (`bundle_macos`):** If any vector assets exist, stage `Assets.xcassets` in `target/reactive/macos/` and run `xcrun actool --compile <app>/Contents/Resources --platform macosx --minimum-deployment-target 11.0 <assets_dir>` to produce `Assets.car`.
- **Ejected iOS projects:** Expose a subcommand (e.g. `cargo reactive sync-assets --target ios`) or Xcode pre-build script phase so ejected Xcode projects also stay in sync when a dev adds a new `.svg`.

#### New project template (`cargo reactive new`)
- Ensure `cargo reactive new` includes a `build.rs` calling `resources_build::generate("res", "strings")` (no-op when `res/` doesn't exist yet) and `include!(concat!(env!("OUT_DIR"), "/resources.rs"));` (or a macro/re-export) so a brand-new app can create `res/default/icons/home.svg` and immediately reference `assets::icons::HOME` without touching `Cargo.toml` or `build.rs`.

## Implementation milestones

Keep each milestone in its own reviewable PR so build tooling and backend runtime changes can be verified independently.

### 1. Resource model, SVG codegen, and `MockPlatform` API
1. [x] Add `VectorAsset` to [`resources/src/assets.rs`](../resources/src/assets.rs) (with `Signal` impl under the `reactive` feature).
2. [x] Update [`resources-build/src/assets.rs`](../resources-build/src/assets.rs) to recognize `.svg`, parse `viewBox` / `width` / `height`, compute canonical `reactive_*` names, reject density-qualified SVGs and name collisions, and emit early Android-subset lint warnings.
3. [x] Extract canonical naming rules into a shared helper used by both `resources-build` and `cargo-reactive`.
4. [x] Add `Image::vector` and `Image::tint` to [`ui-core/src/widgets/image.rs`](../ui-core/src/widgets/image.rs), re-export `VectorAsset` in [`reactive/src/lib.rs`](../reactive/src/lib.rs), and implement them in [`MockPlatform`](../ui-core/src/mock/mod.rs) with headless unit tests (static asset, reactive asset switch, tint precedence, intrinsic size).

### 2. Android and Apple build pipelines
1. [x] Add `com.android.tools:sdk-common` and the `ConvertReactiveVectors` task to `reactive-gradle-plugin`, wired to `variant.sources.res?.addGeneratedSourceDirectory(...)`. Add Gradle unit tests covering `default/`, `night/`, nested subdirectories, and invalid SVG failure diagnostics.
2. [x] Add `Assets.xcassets` vector staging to `cargo-reactive/src/apple.rs` for iOS (`xcodegen`) and macOS (`xcrun actool` in `bundle_macos`), plus unit tests for `Contents.json` generation and dark-mode pairing.
3. [x] Add `svg2pdf` build-time PDF generation in `resources-build` for macOS so unbundled `cargo run` renders native vectors without an `.app` bundle.
4. [x] Update `cargo reactive new` template so `resources-build` is wired out of the box.

### 3. Native backend `Image` implementations
1. [x] **Android:** Upgrade `Image::NativeHandle` to `Drawable`, load vectors via `Resources.getIdentifier` + `getDrawable`, implement `setImageTintList`.
2. [x] **UIKit:** Load vectors via `UIImage::imageNamed:`, implement template rendering mode + `tintColor`.
3. [x] **AppKit:** Upgrade `Image::NativeHandle` to `NSImage`, load via `NSImage::imageNamed:` with PDF `NSImage::initWithData:` fallback, implement `setTemplate` + `contentTintColor`.
4. [x] **GTK 4:** Add a `librsvg`-backed `VectorPaintable` (`gdk::Paintable`) that renders at live widget bounds and DPI scale, implement reactive tinting and `COLOR_SCHEME` dark-variant selection.
5. [x] **WinUI 3:** Upgrade `WinImage` to `Raster` / `Svg`, load via `SvgImageSource::SetSourceAsync`, implement reactive tinting and `COLOR_SCHEME` dark-variant selection.

### 4. Demo, manual, and visual verification
1. [x] Add vector icons (monochrome themed icons + a multi-color illustration + a `night/` variant + a reactive toggleable icon) to [`examples/widgets-demo`](../examples/widgets-demo/src/lib.rs).
2. [x] Document vector resources, supported SVG subset, tinting, and ejected-project behavior in the [User Manual](./manual/README.md) and update [`docs/README.md`](./README.md).
3. [x] Verify crisp vector rendering (including zoomed / HiDPI sizes, light/dark switching, and live tint updates) across all five backends and attach screenshots to the PR.

## Open questions and risks

- **Android `VectorDrawable` SVG subset:** Designers often export SVGs with `<mask>`, `<filter>`, or `<style>` CSS blocks that `Svg2Vector` rejects or misrenders. The build-time lint in Milestone 1 mitigates surprises early; if needed later, `resources-build` can optionally run a normalization pass (e.g., `usvg` simplification) before emitting the SVG to Android/Apple.
- **WinUI 3 tinting on `SvgImageSource`:** Unlike `BitmapIcon` or `UIImageView.tintColor`, `XamlImage` with `SvgImageSource` does not have a single `TintColor` property. During Milestone 3, compare (a) lightweight `currentColor` / root `fill` injection on the SVG XML stream before passing to `SvgImageSource::SetSourceAsync` (simple, works for monochrome icons, zero extra Win2D dependency) vs (b) Composition `ColorMatrixEffect`.
- **GTK 4 `librsvg` availability:** Linux desktops with GTK 4 almost always ship `librsvg`, and Homebrew `gtk4` on macOS pulls it in as well; confirm linkage and CI package lists on Linux and macOS GTK jobs in Milestone 3.
- **Multi-crate workspaces (library crates with their own `res/`):** In v1, `reactive-gradle-plugin` and `cargo-reactive` scan the app crate's `res/` directory. If reusable UI library crates need bundled SVGs later, `cargo metadata` can collect `res/` directories from workspace dependencies that opt in.

## Verification and handoff

| Area | Evidence to record |
| --- | --- |
| Resource codegen | Unit tests in `resources-build` for `.svg` discovery, `viewBox` parsing, canonical naming, collision errors, density-qualifier rejection, and Android-subset lint warnings. |
| Headless widget API | `MockPlatform` / `TestHarness` tests for `Image::vector`, reactive asset switching, `Image::tint`, and `ThemeProvider` integration. |
| Android Gradle plugin | Gradle TestKit tests verifying `ConvertReactiveVectors` outputs valid `drawable/` and `drawable-night/` XMLs via `Svg2Vector` and fails cleanly on broken SVGs. |
| Apple asset catalog | Unit tests in `cargo-reactive` verifying `Assets.xcassets/<name>.imageset/Contents.json` (universal + dark appearance, `preserves-vector-representation: true`) and `bundle_macos` `Assets.car` output. |
| Native visuals (all 5 backends) | Screenshots on AppKit (both `cargo run` and `cargo reactive run`), UIKit Simulator, Android Emulator, GTK 4, and WinUI 3 showing: (1) monochrome icon tinted by `Theme`, (2) crisp scaling at 24px and 96px without pixelation, (3) live light/dark + tint change, and (4) multi-color vector without tint. |
| Builds | `cargo fmt --all --check`, `cargo test --workspace`, `./gradlew -p reactive-gradle-plugin test`, and target checks for `aarch64-apple-darwin`, `aarch64-apple-ios`, `aarch64-linux-android`, `gtk`, and Windows WinUI 3. |

Start with Milestone 1 so the Rust-facing DX (`assets::icons::*`, `Image::vector`, `Image::tint`) is locked down and tested before wiring the Gradle, Xcode, and backend implementations.
