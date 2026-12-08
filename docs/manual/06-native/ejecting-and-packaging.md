# Building, Ejecting & Platform Setup

`cargo reactive` keeps native build tooling out of your way during day-to-day development, while letting you take full ownership of the native Gradle/Xcode projects whenever your app outgrows metadata configuration.

---

## Everyday `cargo reactive` Commands

```bash
cargo reactive doctor                      # verify Rust targets & platform SDKs
cargo reactive new my-app                  # scaffold a new cross-platform app
cargo reactive run                         # run on current desktop OS
cargo reactive run --target android        # run on connected Android device/emulator
cargo reactive run --target ios            # run on iOS Simulator (macOS only)
cargo reactive build --target android --release
cargo reactive generate android            # regenerate gen/android without building
cargo reactive open ios                    # open generated or ejected project in Xcode
```

Pass `--device <serial|name|udid>` to target a specific device or simulator.

---

## App Configuration in `Cargo.toml`

All standard app settings live under `[package.metadata.reactive]`:

```toml
[package.metadata.reactive]
name = "My App"                     # display name (defaults to crate name)
identifier = "com.example.my_app"   # Android applicationId, iOS bundle ID, GTK app ID
icon = "assets/icon.png"            # square PNG, 1024x1024

[package.metadata.reactive.android]
min_sdk = 26
target_sdk = 36
compile_sdk = 36
version_code = 1                    # defaults to a value derived from crate version
permissions = ["android.permission.INTERNET"]
abis = ["arm64-v8a", "x86_64"]      # release builds; debug runs build only the device ABI

[package.metadata.reactive.ios]
deployment_target = "16.0"
development_team = "ABCDE12345"     # required for physical device builds
build_number = "1"
```

---

## Ejecting Native Projects

Generated projects live in `gen/android` and `gen/ios` (gitignored) and are regenerated on every run. When you need custom Gradle plugins, signing configs, Firebase/SDK integrations, iOS entitlements, or custom native code, **eject** the platform project:

```bash
cargo reactive eject android    # moves project to ./android (never overwritten again)
cargo reactive eject ios        # moves project to ./ios (never overwritten again)
```

Commit `./android` or `./ios` to your repository and customize them freely.

### Ownership & Upgrades After Ejecting

- **Android:** Ejected apps apply the `io.cloudwalkerlabs.reactive.android.application` Gradle plugin (which builds the Rust library with `cargo-ndk` per variant and bundles the runtime + standard `ReactiveActivity` AARs). Upgrading Reactive later is a matter of bumping the plugin version in Gradle.
- **iOS:** Generated via [XcodeGen](https://github.com/yonaskolb/XcodeGen) (`ios/project.yml`).
  - While `ios/project.yml` exists, `cargo reactive` runs XcodeGen before building — so edit `ios/project.yml`, not `<Name>.xcodeproj`.
  - If you prefer editing `<Name>.xcodeproj` directly in Xcode, generate it once (`cargo reactive generate ios`), commit `<Name>.xcodeproj`, and delete `ios/project.yml`.
  - The Xcode pre-build phase delegates to `cargo-reactive reactive ios-build` using `REACTIVE_IOS_HELPER_VERSION`, keeping your targets, signing, and entitlements separate from the Rust build logic.

For detailed upgrade and migration guidance (including CMake desktop hosts), see [Upgrading an Ejected Native Project](../../native-project-upgrades.md) and [Getting Started (Platform Details)](../../getting-started.md).

---

## Platform Notes

| Platform | Backend | Key Requirements & Notes |
|---|---|---|
| **macOS** | AppKit (default) | `cargo reactive run` wraps the binary in `target/reactive/macos/<Name>.app` so it gets a real bundle ID, name, and icon. Enable the `gtk` feature to test GTK on macOS. |
| **iOS** | UIKit | Requires Xcode and `xcodegen` (`brew install xcodegen`). Uses `UIApplicationSceneManifest` and `ReactiveSceneDelegate`. |
| **Android** | Android View system | Requires Android SDK, NDK, and `cargo-ndk`. Uses `ReactiveActivity` and `RecyclerView`. |
| **Linux** | GTK 4 | Requires **GTK 4.12 or newer** (`libgtk-4-dev`). |
| **Windows** | WinUI 3 | Requires Windows App SDK runtime; dynamically attaches the installed Windows App Runtime on startup. |

---

**Next:** [Part 7: Common Pitfalls & FAQ →](../07-reference/pitfalls.md)
