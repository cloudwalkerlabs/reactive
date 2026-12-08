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

The existing [Gradle plugin](../reactive-gradle-plugin/src/main/kotlin/com/reactive/gradle/ReactivePlugin.kt) already compiles each variant, registers its JNI libraries and adds the matching Android runtime. Preserve that plugin for app and library modules embedding Reactive. The [app manifest template](../cargo-reactive/templates/android/AndroidManifest.xml) still copies the standard activity declaration into each ejected project.

Add an opt-in standalone application convention, with the proposed ID `com.reactive.android.application`. It composes the existing integration and supplies the standard host declaration from a versioned input to Android's manifest merger. The standalone convention supplies the Rust library name explicitly so a flavor's application ID suffix cannot change the library it loads. Keep app identity, labels, icon, permissions and additional components in the app. Expose ordinary manifest merging and Gradle DSL overrides for customization. Keep the embedding plugin usable in a host that already declares its own launcher.

## iOS

The [XcodeGen spec](../cargo-reactive/templates/ios/project.yml) installs a build phase that runs a [copied shell script](../cargo-reactive/templates/ios/build-rust.sh). The script contains target selection and archive assembly, and the generator substitutes absolute paths from the machine that ejected the app.

Give the build phase a small, stable invocation of a versioned helper. Pass a project-relative crate location and an explicit Cargo package. The helper reads the Xcode build environment, discovers Cargo outputs, and delivers the archive at an agreed location for linking. The app owns its targets, signing, capabilities and additional phases. The version and installation method must work from Xcode and CI, including builds started without the Reactive CLI. Resolve helper distribution before settling the invocation.

## GTK and Windows

Both currently use the [Cargo desktop build path](../cargo-reactive/src/desktop.rs). Keep it for Rust applications. For a native project already driven by CMake, the candidate interface is a versioned CMake package that exposes a target the host can link. Establish the Rust entry point, runtime ownership and packaging requirements with a real GTK or Windows host first. Those findings determine what the include needs to supply and whether the two platforms can share it.

See the [implementation handoff](./native-project-upgrades-handoff.md) for the first change and its upgrade test.
