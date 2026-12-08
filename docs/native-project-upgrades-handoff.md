# Native project upgrades implementation handoff

**Next step: extract the iOS build helper (step 2).** The Android host extraction and its upgrade acceptance test are complete. The [design note](./native-project-upgrades.md) records the ownership and compatibility model.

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

## 2. Extract the iOS build helper

Start in [the iOS generator](../cargo-reactive/src/apple.rs). Capture the existing script's device and simulator target mapping, Debug and Release profiles, host build-script environment and multi-architecture archive output. Choose a helper distribution tied to a pinned version and document how Xcode finds it in a clean checkout. Include a diagnostic for a missing or incompatible helper.

Replace the copied implementation with a thin build phase. Exercise paths containing spaces and a workspace whose Cargo target directory differs from the crate directory. Build the same ejected project from two checkout locations using Xcode tooling. Upgrade the helper and rebuild with an app-owned entitlement and extra build phase intact. Validate simulator execution and an unsigned device build. Document migration from the copied script.

Account for XcodeGen ownership during this work. Today the CLI runs XcodeGen whenever the platform directory contains project.yml, including after ejection. Document where to edit targets when retaining the spec and verify the CLI also respects a directly maintained Xcode project after the spec is removed.

## 3. Validate a desktop consumer

Pick a concrete native GTK or Windows host that uses CMake. Build and run a minimal consumer, then upgrade the integration with its own sources and packaging settings intact. Record the required link inputs, runtime deployment and entry-point contract before publishing a shared CMake API. Keep ordinary Rust desktop builds on the existing Cargo path.
