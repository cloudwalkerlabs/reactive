# Native project upgrades implementation handoff

Start with Android. The first deliverable is an ejected app that picks up a change to the standard host by upgrading its Gradle plugin. The [design note](./native-project-upgrades.md) records the ownership and compatibility model.

## 1. Extract the Android standalone host

1. Register the application convention alongside the existing plugin in [the plugin build](../reactive-gradle-plugin/build.gradle.kts). Compose the base plugin once. Keep the current app and library embedding entry points working.
2. Package the standard activity, lifecycle flags, launcher intent filter and Rust library metadata together. One implementation is a small standalone-host Android library with manifest placeholders, added only by the convention at its own version. Keep the [shared runtime manifest](../android-lib/src/main/AndroidManifest.xml) suitable for embedded hosts. If adding an artifact, wire it into both composite builds and Maven resolution.
3. Update the [Android generator](../cargo-reactive/src/android.rs) and [Gradle template](../cargo-reactive/templates/android/build.gradle.kts) to apply the convention. Emit the app's settings and resources and remove the duplicate host declaration. Supply SDK and Java defaults as overridable conventions. Preserve explicit Cargo metadata settings in generated builds and native DSL settings after ejection.
4. Document adoption for previously ejected projects. Show the plugin change, how to pass the crate and library names, and which stock manifest entries can be removed. Show how to keep custom intent filters on the same activity through manifest merging. Keep existing projects on the base plugin working throughout migration.

## Android acceptance test

Use Gradle TestKit or a disposable consumer project and a local artifact repository. The existing [plugin test](../reactive-gradle-plugin/src/test/kotlin/com/reactive/gradle/ReactivePluginTest.kt) checks extension creation. The upgrade case needs a built consumer.

- Publish two distinguishable test releases of the integration. Give the second a benign, observable manifest metadata change in the framework-owned host declaration.
- Eject a fixture once against the first release. Add a product flavor with an application ID suffix, a custom deep-link intent filter and an explicit SDK override. Build its debug variant with the ejected Gradle wrapper. Record the merged manifest and packaged Rust library.
- Change only the Reactive plugin version. Build the same variant directly with Gradle. Verify the new framework metadata, custom deep link, SDK override, exactly one launcher and the expected library name and ABI. Launch the flavored app on an emulator and check that Rust setup runs. Compare tracked files with the fixture baseline to catch any project rewrite.
- Also build a generated app through the CLI using checkout-based plugin resolution. Build an embedding fixture with the base plugin and verify that its original launcher is the only one. Run the plugin tests and the CLI's Cargo tests.

## 2. Extract the iOS build helper

Start in [the iOS generator](../cargo-reactive/src/apple.rs). Capture the existing script's device and simulator target mapping, Debug and Release profiles, host build-script environment and multi-architecture archive output. Choose a helper distribution tied to a pinned version and document how Xcode finds it in a clean checkout. Include a diagnostic for a missing or incompatible helper.

Replace the copied implementation with a thin build phase. Exercise paths containing spaces and a workspace whose Cargo target directory differs from the crate directory. Build the same ejected project from two checkout locations using Xcode tooling. Upgrade the helper and rebuild with an app-owned entitlement and extra build phase intact. Validate simulator execution and an unsigned device build. Document migration from the copied script.

Account for XcodeGen ownership during this work. Today the CLI runs XcodeGen whenever the platform directory contains project.yml, including after ejection. Document where to edit targets when retaining the spec and verify the CLI also respects a directly maintained Xcode project after the spec is removed.

## 3. Validate a desktop consumer

Pick a concrete native GTK or Windows host that uses CMake. Build and run a minimal consumer, then upgrade the integration with its own sources and packaging settings intact. Record the required link inputs, runtime deployment and entry-point contract before publishing a shared CMake API. Keep ordinary Rust desktop builds on the existing Cargo path.
