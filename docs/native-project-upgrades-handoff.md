# Native project upgrades implementation handoff

**All three initial validation steps are complete.** Android standalone host extraction, iOS build helper extraction, and desktop CMake consumer validation have finished with their upgrade acceptance checks. The [design note](./native-project-upgrades.md) records the ownership, compatibility, and CMake contract findings.

## 1. Android standalone host — complete

Generated apps apply `com.reactive.android.application`. The convention composes the existing embedding plugin, sets overridable SDK and Java defaults, and pulls in the [standalone host manifest](../android-lib/standalone-host/src/main/AndroidManifest.xml) at the plugin version. The app owns its identity, resources, permissions and flavors. Previously ejected apps can [adopt the convention](./getting-started.md#android-standalone-host-migration).

### Android upgrade acceptance results

Validated with AGP 9.3.3, the Gradle 9.8.0 wrapper and an arm64 emulator.

| Check | Observed result |
| --- | --- |
| Maven upgrade | Published two disposable test releases to an isolated Maven local repository. Only the second host AAR declared the activity metadata `com.reactive.upgrade_probe=second`. The entry appeared in the merged manifest after the upgrade. |
| Ejected project ownership | Ejected once with `--use-maven`, added a `qa` flavor, a deep link and explicit SDK settings, then built `assembleQaDebug` with the wrapper before and after the bump. Comparing the ejected sources and wrapper against the fixture baseline showed only the plugin version line changed. |
| Manifest and packaging | Both APK builds kept application ID `com.reactive.upgradefixture.qa`, min SDK 28, target SDK 35, one launcher and the `hostfixture://open` filter. Both packaged `lib/arm64-v8a/libcounter_native.so` for Cargo package `host-fixture`. |
| Runtime | Cold-launched the upgraded flavor through its deep link. Tapping the Rust counter changed its label to one. |
| Other consumers | Built and launched a generated app with checkout-based resolution using `cargo reactive run`. Built a separate base-plugin app whose merged manifest contained only its own launcher and whose APK contained the Rust library. |
| Test suites | The Gradle plugin tests and `cargo test -p cargo-reactive` passed. |

## 2. Extract the iOS build helper — complete

[The iOS generator](../cargo-reactive/src/apple.rs) and [XcodeGen template](../cargo-reactive/templates/ios/project.yml) no longer copy `build-rust.sh` or embed machine-local paths. Instead, the `Build Rust` phase invokes `cargo-reactive reactive ios-build` using `REACTIVE_IOS_HELPER_VERSION`, project-relative `REACTIVE_CRATE_DIR` and `REACTIVE_PACKAGE`. The helper checks the pinned version, maps Xcode platform/arch/configuration settings to Cargo targets, clears `SDKROOT` for host build scripts, discovers the Cargo target directory via `cargo metadata`, and writes the `lipo`-merged archive to `$(DERIVED_FILE_DIR)/rust/lib<lib_name>.a`. Previously ejected apps can [migrate from `build-rust.sh`](./getting-started.md#ios-build-helper-migration), and `prepare_ios` skips XcodeGen whenever `ios/project.yml` is removed in favor of a directly maintained `.xcodeproj`.

### iOS upgrade acceptance results

Validated with Xcode 27.2, XcodeGen 2.49.0 and the iOS 26.4 Simulator (`iPhone 17`).

| Check | Observed result |
| --- | --- |
| Helper diagnostics | Running `xcodebuild` with a missing `REACTIVE_IOS_HELPER` and with a mismatched helper (`0.2.0-upgrade-test` against a `0.1.0` project) both failed with exit code 65 and `error:` diagnostics naming the required version and `REACTIVE_IOS_HELPER`. |
| Paths with spaces and custom target dir | Built an ejected workspace fixture whose checkout path, Cargo `target-dir` (`custom target`), `derivedDataPath` and helper path all contained spaces. Multi-arch simulator Debug (`ARCHS="arm64 x86_64"`) produced a universal `x86_64 arm64` static library from `custom target/{aarch64-apple-ios-sim,x86_64-apple-ios}/debug/libios_fixture.a`. |
| Unsigned device build | Built the same ejected project for `generic/platform=iOS` (`Release`, `CODE_SIGNING_ALLOWED=NO`), producing `custom target/aarch64-apple-ios/release/libios_fixture.a` and `Release-iphoneos/IOSFixture.app`. |
| Two checkout locations | Copied the ejected workspace to a second path containing spaces, removed `custom target`, and built directly with `xcodebuild` (no `cargo reactive`) without re-ejecting or editing any files. |
| Helper upgrade and app ownership | Built a disposable `0.2.0-upgrade-test` helper writing a probe file to `DERIVED_FILE_DIR/rust`, bumped only `REACTIVE_IOS_HELPER_VERSION` in `project.yml`, regenerated with XcodeGen, and rebuilt. The probe appeared while the app-owned `IOSFixture.entitlements` (`com.example.fixture-entitlement` in `IOSFixture.app-Simulated.xcent`) and extra `App Extra Phase` (`extra-phase.txt`) stayed intact. |
| Simulator execution | Installed and launched the upgraded `IOSFixture.app` (`com.example.ios_fixture`) on the booted iPhone 17 simulator; the process stayed running and terminated cleanly. |
| XcodeGen ownership | Deleted `ios/project.yml`, added a marker to `IOSFixture.xcodeproj/project.pbxproj`, and ran `cargo-reactive reactive generate ios -p ios-fixture`. The CLI did not recreate `project.yml`, preserved `project.pbxproj`, and `xcodebuild` built the direct `.xcodeproj`. |
| Test suite | `cargo test -p cargo-reactive` passed (9 tests, including target mapping, version mismatch, relative generation and direct `.xcodeproj` handling). |

## 3. Validate a desktop consumer — complete

Extended [`reactive::app!`](../reactive/src/lib.rs) to export `extern "C" fn reactive_main() -> c_int` on desktop targets as well as iOS (`#[cfg(not(target_os = "android"))]`), while keeping ordinary Rust desktop builds on [the existing Cargo path](../cargo-reactive/src/desktop.rs). Validated a concrete native C + GTK4 host driven by CMake consuming a versioned `Reactive` CMake config package (`ReactiveConfig.cmake`, `ReactiveConfigVersion.cmake`, and `reactive.h`) across two disposable package versions (`0.1.0` -> `0.2.0`).

### Desktop consumer acceptance results

Validated on macOS arm64 with CMake, AppleClang 21, `pkg-config`, and GTK 4.24.2 (`--features gtk`).

| Check | Observed result |
| --- | --- |
| Minimal CMake GTK4 consumer (`0.1.0`) | Built a C host (`src/main.c`, `src/host_banner.c`) linking `PkgConfig::GTK4` and an `IMPORTED SHARED` Reactive crate target (`libcmake_gtk_ui.dylib`) via `find_package(Reactive 0.1.0 CONFIG REQUIRED)`. Installed to a staging prefix with `bin/cmake-gtk-host`, `lib/libcmake_gtk_ui.dylib`, `share/applications/com.example.cmakegtkhost.desktop`, and `share/cmake-gtk-host/host-config.json`. |
| Version mismatch diagnostic | Configuring the `0.1.0` consumer against the `0.2.0` package prefix failed cleanly at configure time via `ReactiveConfigVersion.cmake` (`The version found is not compatible with the version requested`). |
| Upgrade with host ownership intact | Bumped only `find_package(Reactive 0.2.0 CONFIG REQUIRED)` in `CMakeLists.txt` (verified by `diff -ru` against the baseline). Rebuilt and reinstalled: both C compile definitions (`REACTIVE_INTEGRATION_VERSION="0.2.0"`, `REACTIVE_UPGRADE_PROBE="second"`) and Cargo build environment (`REACTIVE_CMAKE_INTEGRATION_VERSION`, `REACTIVE_UPGRADE_PROBE`) updated while host C sources, `HOST_APP_BRANDING`, `.desktop` file, and `host-config.json` remained untouched. |
| Relocation and runtime execution | Removed the build-tree staged libraries and moved the `0.2.0` install prefix to a new directory. `otool -L` / `otool -l` confirmed `@rpath/libcmake_gtk_ui.dylib` and `LC_RPATH @loader_path/../lib` with zero build-tree references. Running the relocated binary printed `host=Acme GTK Host gtk=4.24.2 reactive_integration=0.2.0 probe=second` and rendered the upgraded GTK4 window cleanly. |
| `cdylib` vs `staticlib` link probe | Linking `libcmake_gtk_ui.a` directly against `pkg-config --libs gtk4` failed with undefined `CoreFoundation`/`ImageIO`/`CoreGraphics` symbols (because `rustc` does not embed transitive native link flags in `.a` archives and `reactive` enables `ui-core/appkit` on macOS). Linking the `cdylib` encapsulated all Rust-side native and `std` link dependencies cleanly. |
| Ordinary Cargo desktop path | `cargo build -p flex-demo`, `cargo build -p flex-demo --features gtk --lib`, and `cargo test -p cargo-reactive -p reactive` passed without CMake. |

### Contract findings before publishing a shared CMake API

- **Entry-point contract:** Standalone native hosts call `int reactive_main(void);` (declared in `reactive.h`, exported by `reactive::app!`). `REACTIVE_APP_ID` is passed to Cargo at build time. Because `ui_core::gtk::run_app_with_id` delegates process `argv` to `GtkApplication::run`, hosts with custom CLI flags must handle or strip them before calling `reactive_main()`. Hosts that own their own `GtkApplication`/`GtkWindow` or WinUI `Window` will additionally need a `mount_view` C ABI entry point (matching AppKit/UIKit/Android).
- **Link inputs:** Publish a `cdylib` (`IMPORTED SHARED`) target, not a `staticlib`. Supply `reactive.h` via `INTERFACE_INCLUDE_DIRECTORIES`. On macOS, rewrite `rustc`'s absolute `LC_ID_DYLIB` build path to `@rpath/lib<stem>.dylib` (`install_name_tool -id`); on Linux, set `-Wl,-soname,lib<stem>.so`; on Windows (MSVC), populate both `IMPORTED_IMPLIB` (`<stem>.dll.lib`) and `IMPORTED_LOCATION` (`<stem>.dll`). Produce the staged library via `add_custom_command(OUTPUT ...)` attached to a build target (rather than `add_custom_target` `BYPRODUCTS` alone) so CMake's `install_prep` rules work without warnings.
- **Runtime deployment:** Set `BUILD_RPATH` for in-tree runs and `INSTALL_RPATH` (`@loader_path/../lib` on macOS, `$ORIGIN/../lib` on Linux) for installed binaries, and provide an install helper (`reactive_install_crate`) that installs the shared library to `lib/` on Unix and `bin/` (next to the `.exe`) on Windows. GTK hosts rely on system/bundled GTK4 shared libraries; Windows hosts also require Windows App SDK runtime deployment (or installed Windows App Runtime for `PackageDependency` bootstrap).
- **Sharing between GTK and Windows:** The consumer-facing CMake API (`find_package(Reactive <ver> CONFIG REQUIRED)`, `reactive_add_crate(...)`, `reactive_install_crate(...)`, and `reactive.h`) can be shared across GTK (Linux/macOS) and Windows, with platform differences isolated inside `ReactiveConfig.cmake`.
