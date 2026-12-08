# Upgrading an ejected native project

Ejecting gives an app ownership of its native project. A compatible framework upgrade should still deliver fixes to the build and runtime integration through a dependency update. For example, an Android app with a custom product flavor should receive a fix to the standard activity declaration by upgrading its Reactive plugin and rebuilding that flavor.

## Ownership after ejection

| Owner | Examples | How changes reach the build |
| --- | --- | --- |
| App | Application ID, signing, entitlements, permissions, flavors, extra targets, choice of launcher | The developer edits ordinary native project files |
| Framework | Cargo invocation per variant or architecture, artifact discovery and packaging, implementation of the standard host | The app upgrades a versioned plugin, library, or build helper |
| Shared interface | Plugin ID, crate location, selected Cargo package, helper invocation, documented override points | Compatible releases preserve these inputs. Breaking changes include migration instructions |

Generated and ejected projects should consume the same integration. The generator sets up the consumer and translates app metadata into native configuration. Ejection materializes those choices once. From then on the native project is authoritative for those settings. Explicit app values take precedence over framework defaults. A deliberately replaced host belongs to the app.

Gradle wrappers, Android Gradle Plugin (AGP) versions and Xcode project formats can still need maintenance. Each framework integration release should identify its supported toolchain range so a developer can distinguish a routine dependency bump from a toolchain migration.

## Android

Generated and ejected apps use `io.cloudwalkerlabs.reactive.android.application`. The convention composes the base Gradle plugin and adds a matching standalone-host AAR. Android merges the AAR's activity declaration into the app manifest. The Rust library name comes from the Cargo library target, so a flavor can change the application ID independently. Applications and libraries with a custom host can continue to apply `io.cloudwalkerlabs.reactive.android`. See the [migration and manifest example](./getting-started.md#android-standalone-host-migration).

## iOS

Generated and ejected apps invoke the versioned `cargo-reactive reactive ios-build` helper from a thin `Build Rust` Xcode phase rather than copying a shell script with absolute paths. The target sets `REACTIVE_IOS_HELPER_VERSION`, a project-relative `REACTIVE_CRATE_DIR` (`$(PROJECT_DIR)/..` when ejected), and an explicit `REACTIVE_PACKAGE`. In Xcode and CI builds started without the Reactive CLI, the phase resolves `cargo-reactive` from `${CARGO_HOME:-$HOME/.cargo}/bin` on `PATH` (or `REACTIVE_IOS_HELPER` when set) and fails with a clear diagnostic if the helper is missing or mismatched. The helper reads the Xcode build environment, discovers the Cargo workspace target directory, unsets `SDKROOT` for host build scripts, and writes the merged archive to `$(DERIVED_FILE_DIR)/rust/lib<lib_name>.a`.

The app owns its targets, signing, entitlements, capabilities and additional phases. Projects that keep `ios/project.yml` edit the spec; projects that delete `ios/project.yml` maintain `<Name>.xcodeproj` directly and `cargo reactive` leaves it untouched. See [iOS build helper migration](./getting-started.md#ios-build-helper-migration).

## GTK and Windows

Both keep the [Cargo desktop build path](../cargo-reactive/src/desktop.rs) for ordinary Rust applications. For a native host already driven by CMake, `reactive::app!` exports `extern "C" fn reactive_main() -> c_int` on desktop targets as well as iOS, and a versioned CMake config package (`find_package(Reactive <ver> CONFIG REQUIRED)`) can expose a shared-library (`cdylib`) imported target plus `reactive.h`.

Validating a native C + GTK4 CMake host across a package version bump (`0.1.0` -> `0.2.0`) established the contract needed before publishing a shared CMake API:

- **Artifact type:** consume the crate's `cdylib` (`IMPORTED SHARED`), not `staticlib`, so `rustc` encapsulates transitive GTK/OS/Rust-`std` link dependencies.
- **Relocatable linkage:** rewrite the macOS `cdylib` install name from Cargo's absolute build path to `@rpath/lib<stem>.dylib`, set `SONAME` on Linux, populate both `IMPORTED_IMPLIB` and `IMPORTED_LOCATION` on Windows, and configure `INSTALL_RPATH` (`@loader_path/../lib` on macOS, `$ORIGIN/../lib` on Linux) or co-locate `<stem>.dll` next to the `.exe` on Windows.
- **Shared surface:** GTK and Windows can share the top-level CMake package interface (`reactive_add_crate`, `reactive_install_crate`, `reactive.h`, and `REACTIVE_APP_ID`), keeping RPATH/DLL-placement and Windows App SDK runtime deployment details behind platform branches in the CMake package.

Validation results for Android, iOS, and the CMake GTK4 consumer are recorded in PRs #37, #38, and #39. Publishing the shared `Reactive` CMake package is tracked in [roadmap.md](./roadmap.md#phase-5-distribution).
