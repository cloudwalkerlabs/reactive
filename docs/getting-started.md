# Getting Started

An app that needs to keep signals or resources across Android Activity recreation or iOS scene reconnection can declare `reactive::app!(state = setup_state, view = setup_view)`. Put long-lived state in contexts provided by `setup_state` and build native views in `setup_view`. Read `APP_LIFECYCLE` from the prelude for `Active`, `Inactive`, and `Background` transitions. On mobile, the view sees its own host's state and shared app state sees the most active host.

To embed a subtree, use `reactive::platform::appkit::mount_view` with an `NSView`, `reactive::platform::uikit::mount_view` with a `UIView` (including an existing controller's view), or `reactive::platform::android::mount_view` with the host Activity and a `ContentFrame` around its `FrameLayout`. Call from the native main thread and keep the returned `MountedView` until the host removes the content. Embedded hosts can forward their lifecycle with `MountedView::set_lifecycle`.

An app is one Rust library crate. `cargo reactive` builds it for desktop, Android and iOS. The Gradle and Xcode projects are generated for you and kept out of the way.

## Install

```bash
cargo install --path cargo-reactive     # from a checkout of this repository
cargo reactive doctor                   # checks toolchains and says how to fix what's missing
```

Until the crates and Android artifacts are published, apps depend on the framework checkout by path. `cargo reactive new` sets that up when the CLI is installed from a checkout.

## Create and run

```bash
cargo reactive new my-app
cd my-app
cargo reactive run                    # this machine: GTK on Linux, AppKit on macOS
cargo reactive run --target android   # connected device or emulator (--device <serial> to pick)
cargo reactive run --target ios       # simulator, macOS only (--device <name|udid> to pick)
cargo reactive build --target android --release
```

A new app looks like this:

```
my-app/
  Cargo.toml     # crate-type = ["rlib", "cdylib", "staticlib"] + [package.metadata.reactive]
  src/lib.rs     # the app
  src/main.rs    # desktop entry: fn main() { my_app::run() }
  gen/           # generated platform projects (gitignored)
```

```rust
use reactive::prelude::*;

reactive::app!(app);

fn app(ctx: &mut SetupContext) {
    ctx.child(Window::new("My App", |ctx: &mut SetupContext| {
        ctx.child(Label::new("Hello"));
    }, 400.0, 300.0));
}
```

## The `reactive` crate

- **Backend from the target.** macOS uses AppKit, Linux GTK, iOS UIKit and Android the View system. The `gtk` feature selects GTK on macOS. The GTK backend requires GTK 4.12 or newer.
- **`reactive::prelude`.** It holds the runtime types plus the current platform's concrete widget types (`Window`, `Flex`, `Label`, …), so app code needn't be generic over `Platform`. Reusable components can still be written against `reactive::widgets::Platform`. Native views are under `reactive::platform`.
- **`reactive::app!(setup)`.** This generates:
  - `pub fn run()`, which desktop `main` calls
  - `JNI_OnLoad` on Android
  - `reactive_main` on iOS and desktop targets, which a native host's `main` (such as the generated Xcode `main.m` on iOS or a CMake host on desktop) can call
- **The `tokio` feature.** It enters a multi-threaded tokio runtime on the main thread before setup, so timers and IO work inside resources.

## Configuration

Everything platform-specific lives in `Cargo.toml`:

```toml
[package.metadata.reactive]
name = "My App"                     # display name (default: package name)
identifier = "com.example.my_app"   # Android application ID, bundle ID, GTK app ID
icon = "assets/icon.png"            # square PNG, 1024x1024

[package.metadata.reactive.android]
min_sdk = 26
target_sdk = 36
compile_sdk = 36
version_code = 1                    # default: derived from the crate version
permissions = ["android.permission.INTERNET"]
abis = ["arm64-v8a", "x86_64"]      # release builds; debug runs build only the device's ABI

[package.metadata.reactive.ios]
deployment_target = "16.0"
development_team = "ABCDE12345"     # needed for device builds
build_number = "1"
```

## Platform projects

`gen/android` and `gen/ios` are regenerated on every run, so editing them is pointless. When you need something the metadata doesn't cover, such as a signing config, extra Gradle dependencies or an entitlement, take ownership of the project:

```bash
cargo reactive eject android    # moves it to ./android, never regenerated again
cargo reactive eject ios        # moves it to ./ios
```

`cargo reactive generate <platform>` regenerates a project without building it. `cargo reactive open <platform>` opens it in Android Studio or Xcode.

**Android.** Generated apps use `io.cloudwalkerlabs.reactive.android.application`. It applies the base integration, builds the Rust library with cargo-ndk for each variant, and adds the matching runtime and standalone-host AARs. The host AAR contributes the standard launcher through Android's manifest merger.

An existing Android app or library with its own host can keep using the base plugin alongside its Android plugin:

```kotlin
plugins { id("io.cloudwalkerlabs.reactive.android") version "0.1.0" }
reactive {
    crateDir.set(file("../rust"))
    packageName.set("my-app")
}
```

**Where the plugin comes from.** When the app depends on a framework checkout, the generated project uses the plugin and library from source through `includeBuild`. With `--use-maven`, or once the framework is published, it resolves them from Maven repositories, `mavenLocal()` first. To publish locally:

```bash
cargo-reactive/templates/android/gradlew -p android-lib publishToMavenLocal
cargo-reactive/templates/android/gradlew -p reactive-gradle-plugin publishToMavenLocal
```

**iOS.** The generated project is an [XcodeGen](https://github.com/yonaskolb/XcodeGen) spec (`brew install xcodegen`):
- A thin pre-build phase invokes `cargo-reactive reactive ios-build` using the target build settings `REACTIVE_IOS_HELPER_VERSION`, `REACTIVE_CRATE_DIR` (relative to `$(PROJECT_DIR)`), and `REACTIVE_PACKAGE`. The helper maps Xcode's platform, architectures and configuration to Cargo targets, unsets `SDKROOT` for host build scripts, and merges the static libraries into `$(DERIVED_FILE_DIR)/rust/lib<lib_name>.a` with `lipo`.
- In a clean checkout or CI job, the build phase adds `${CARGO_HOME:-$HOME/.cargo}/bin` to `PATH` and resolves `cargo-reactive` (or `REACTIVE_IOS_HELPER` when set, which `cargo reactive run`/`build` sets to the running CLI if unset). If the helper is missing or does not match `REACTIVE_IOS_HELPER_VERSION`, Xcode stops with an error naming the required version and `REACTIVE_IOS_HELPER`.
- `main.m` calls `reactive_main`.
- The Info.plist declares the scene manifest that the UIKit backend's `ReactiveSceneDelegate` needs.
- **XcodeGen ownership after ejection.** While `ios/project.yml` exists, `cargo reactive` runs XcodeGen before building or opening the project, overwriting direct edits to `<Name>.xcodeproj`. Edit `ios/project.yml` if you keep the spec. If you prefer to maintain `<Name>.xcodeproj` directly in Xcode, generate it once (`cargo reactive generate ios` or `xcodegen generate`), commit `<Name>.xcodeproj`, and delete `ios/project.yml`; `cargo reactive` then skips XcodeGen and uses the `.xcodeproj` directly.

**macOS.** `cargo reactive run` wraps the binary in `target/reactive/macos/<Name>.app`, so the app gets a proper bundle identity, name and icon.

### Android standalone host migration

Keep your Android application plugin and replace the Reactive plugin ID in the app module. Point the extension at your Cargo crate or workspace. Use the Cargo package name for `packageName` and the compiled library stem for `libraryName` (for example, `my_ui` for `libmy_ui.so`).

```kotlin
plugins {
    id("com.android.application") version "9.3.3"
    id("io.cloudwalkerlabs.reactive.android.application") version "0.1.0"
}

reactive {
    crateDir.set(file(".."))
    packageName.set("my-app")
    libraryName.set("my_ui")
}
```

Remove the stock `ReactiveActivity` declaration from the app manifest, including its lifecycle flags, `io.cloudwalkerlabs.reactive.lib_name` metadata and `MAIN`/`LAUNCHER` filter. Keep the application label, icon, theme, permissions and other app components. If the activity has custom filters, keep an entry with the same fully qualified name under `<application>`. The manifest merger adds those filters to the standard activity.

```xml
<activity android:name="io.cloudwalkerlabs.reactive.ReactiveActivity">
    <intent-filter>
        <action android:name="android.intent.action.VIEW" />
        <category android:name="android.intent.category.DEFAULT" />
        <category android:name="android.intent.category.BROWSABLE" />
        <data android:scheme="myapp" android:host="open" />
    </intent-filter>
</activity>
```

The convention defaults to compile and target SDK 36, minimum SDK 26 and Java 17 source and target compatibility. Keep explicit overrides in the app's `android` block, or remove copied defaults to follow the plugin. Generated projects translate explicit Cargo SDK settings into the same block. For a Maven-based ejected project, update the Reactive plugin version to upgrade both AARs. For a composite build, update the included framework checkout.

### iOS build helper migration

Previously ejected iOS projects copied a `build-rust.sh` script with absolute machine paths. To migrate to the versioned helper:

1. Add the helper build settings to your app target (in `ios/project.yml` if you keep XcodeGen, or in your target's Build Settings in Xcode) and quote `LIBRARY_SEARCH_PATHS` so paths with spaces work:

```yaml
REACTIVE_IOS_HELPER_VERSION: "0.1.0"
REACTIVE_CRATE_DIR: "$(PROJECT_DIR)/.."
REACTIVE_PACKAGE: "my-app"
LIBRARY_SEARCH_PATHS: '"$(DERIVED_FILE_DIR)/rust"'
```

2. Replace the `Build Rust` run script phase with the thin helper invocation and declare its archive output:

```sh
set -eu
export PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH"
helper="${REACTIVE_IOS_HELPER:-cargo-reactive}"
if ! command -v "$helper" >/dev/null || ! "$helper" reactive ios-build --help >/dev/null 2>&1; then
  echo "error: Install cargo-reactive $REACTIVE_IOS_HELPER_VERSION with the iOS build helper, or set REACTIVE_IOS_HELPER to its executable." >&2
  exit 1
fi
cd "$REACTIVE_CRATE_DIR"
exec "$helper" reactive ios-build --helper-version "$REACTIVE_IOS_HELPER_VERSION" --package "$REACTIVE_PACKAGE"
```

Set the phase's Output Files to `$(DERIVED_FILE_DIR)/rust/lib<lib_name>.a` (matching `-l<lib_name>` in `OTHER_LDFLAGS`).

3. Delete `ios/build-rust.sh`. If you retain `ios/project.yml`, regenerate `<Name>.xcodeproj` with `xcodegen generate`.

To upgrade the iOS build integration later, install the new `cargo-reactive` version (or point `REACTIVE_IOS_HELPER` at it) and bump `REACTIVE_IOS_HELPER_VERSION` in your project. Your targets, signing, entitlements and extra build phases stay untouched.
