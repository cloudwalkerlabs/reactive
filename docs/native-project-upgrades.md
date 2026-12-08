# Upgrading an ejected native project

Proposed design. Ejecting gives an app ownership of its native project. A compatible framework upgrade should still deliver fixes to the build and runtime integration through a dependency update. For example, an Android app with a custom product flavor should receive a fix to the standard activity declaration by upgrading its Reactive plugin and rebuilding that flavor.

## Ownership after ejection

| Owner | Examples | How changes reach the build |
| --- | --- | --- |
| App | Application ID, signing, entitlements, permissions, flavors, extra targets, choice of launcher | The developer edits ordinary native project files |
| Framework | Cargo invocation per variant or architecture, artifact discovery and packaging, implementation of the standard host | The app upgrades a versioned plugin, library, or build helper |
| Shared interface | Plugin ID, crate location, selected Cargo package, helper invocation, documented override points | Compatible releases preserve these inputs. Breaking changes include migration instructions |

Generated and ejected projects should consume the same integration. The generator sets up the consumer and translates app metadata into native configuration. Ejection materializes those choices once. From then on the native project is authoritative for those settings. Explicit app values take precedence over framework defaults. A deliberately replaced host belongs to the app.

Gradle wrappers, Android Gradle Plugin (AGP) versions and Xcode project formats can still need maintenance. Each framework integration release should identify its supported toolchain range so a developer can distinguish a routine dependency bump from a toolchain migration.

## Android

Generated and ejected apps use `com.reactive.android.application`. The convention composes the base Gradle plugin and adds a matching standalone-host AAR. Android merges the AAR's activity declaration into the app manifest. The Rust library name comes from the Cargo library target, so a flavor can change the application ID independently. Applications and libraries with a custom host can continue to apply `com.reactive.android`. See the [migration and manifest example](./getting-started.md#android-standalone-host-migration).

## iOS

Generated and ejected apps invoke the versioned `cargo-reactive reactive ios-build` helper from a thin `Build Rust` Xcode phase rather than copying a shell script with absolute paths. The target sets `REACTIVE_IOS_HELPER_VERSION`, a project-relative `REACTIVE_CRATE_DIR` (`$(PROJECT_DIR)/..` when ejected), and an explicit `REACTIVE_PACKAGE`. In Xcode and CI builds started without the Reactive CLI, the phase resolves `cargo-reactive` from `${CARGO_HOME:-$HOME/.cargo}/bin` on `PATH` (or `REACTIVE_IOS_HELPER` when set) and fails with a clear diagnostic if the helper is missing or mismatched. The helper reads the Xcode build environment, discovers the Cargo workspace target directory, unsets `SDKROOT` for host build scripts, and writes the merged archive to `$(DERIVED_FILE_DIR)/rust/lib<lib_name>.a`.

The app owns its targets, signing, entitlements, capabilities and additional phases. Projects that keep `ios/project.yml` edit the spec; projects that delete `ios/project.yml` maintain `<Name>.xcodeproj` directly and `cargo reactive` leaves it untouched. See [iOS build helper migration](./getting-started.md#ios-build-helper-migration).

## GTK and Windows

Both currently use the [Cargo desktop build path](../cargo-reactive/src/desktop.rs). Keep it for Rust applications. For a native project already driven by CMake, the candidate interface is a versioned CMake package that exposes a target the host can link. Establish the Rust entry point, runtime ownership and packaging requirements with a real GTK or Windows host first. Those findings determine what the include needs to supply and whether the two platforms can share it.

See the [implementation handoff](./native-project-upgrades-handoff.md) for the first change and its upgrade test.
