# Native project upgrades implementation handoff

**Next step: validate a desktop consumer (step 3).** The Android host extraction and the iOS build helper extraction are complete with their upgrade acceptance tests. The [design note](./native-project-upgrades.md) records the ownership and compatibility model.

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

## 3. Validate a desktop consumer

Pick a concrete native GTK or Windows host that uses CMake. Build and run a minimal consumer, then upgrade the integration with its own sources and packaging settings intact. Record the required link inputs, runtime deployment and entry-point contract before publishing a shared CMake API. Keep ordinary Rust desktop builds on the existing Cargo path.
