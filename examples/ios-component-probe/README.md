# iOS native component packaging probe

A Kale app depends on a Rust widget crate and adds its companion Swift package to the Xcode app target. The widget wraps a Swift-created `UIButton` in Kale's existing `NativeView`. Swift transfers a retained reference through a C-callable factory and receives a Rust function pointer for its button action. It reads the title prefix from the package's `Bundle.module` resource bundle.

Xcode links the Swift product and copies its resource bundle. Kale's existing iOS build phase compiles the Rust archive. The spike uses a local package and an explicit XcodeGen overlay, with no changes to Kale's runtime or CLI.

## Reproduce

Use Xcode with a booted iOS simulator, XcodeGen, and Rust's `aarch64-apple-ios-sim` and `aarch64-apple-ios` targets. The commands below assume an arm64 Mac and run from the repository root.

```sh
cargo build --locked -p cargo-kale
export KALE_IOS_HELPER="$PWD/target/debug/cargo-kale"
cd examples/ios-component-probe
build_dir=$(mktemp -d)
```

Generate the host with Kale, then apply the overlay to add the companion product. Kale regenerates its base spec when preparing a generated project, so build the overlaid project directly with Xcode.

```sh
"$KALE_IOS_HELPER" kale generate ios
cp component.yml gen/ios/component.yml
(
  cd gen/ios
  KALE_PROBE_PACKAGE_PATH=../../companion xcodegen generate --spec component.yml
  xcodebuild -scheme KaleiOSComponentProbe -destination 'generic/platform=iOS Simulator' \
    -derivedDataPath "$build_dir/generated" ARCHS=arm64 build
)
./smoke.sh booted "$build_dir/generated/Build/Products/Debug-iphonesimulator/KaleiOSComponentProbe.app"
```

For an ejected app, the host owns its Swift package dependency. The overlay below adds that dependency to the ejected host. An existing, hand-maintained Xcode project can add the local package and its product directly to its application target instead.

```sh
"$KALE_IOS_HELPER" kale eject ios
cp component.yml ios/component.yml
(
  cd ios
  KALE_PROBE_PACKAGE_PATH=../companion xcodegen generate --spec component.yml
  xcodebuild -scheme KaleiOSComponentProbe -destination 'generic/platform=iOS Simulator' \
    -derivedDataPath "$build_dir/ejected" ARCHS=arm64 build
)
./smoke.sh booted "$build_dir/ejected/Build/Products/Debug-iphonesimulator/KaleiOSComponentProbe.app"
```

To check device compilation and packaging, archive the ejected app with signing disabled.

```sh
(
  cd ios
  xcodebuild -scheme KaleiOSComponentProbe -destination 'generic/platform=iOS' \
    -derivedDataPath "$build_dir/ejected" -archivePath "$build_dir/Probe.xcarchive" \
    CODE_SIGNING_ALLOWED=NO archive
)
```

## Findings

- The generated and ejected hosts passed the smoke test on an arm64 iOS 26.4 simulator using Xcode 27.3 and XcodeGen 2.49.1. The ejected host also produced an unsigned arm64 device archive containing the package resource bundle. Device installation and signing were outside the probe.
- The simulator smoke test asks the mounted button to send its UIKit action and checks both titles. `Swift package resource: 42` verifies bundle lookup and the initial Rust callback. `Swift package resource: 43` verifies the action called back into Rust.
- A future Cargo schema can describe the Swift product alongside the Android companion. The iOS fields need the package source (crate-relative path or URL with a version requirement) and product name. Adding fields requires a coordinated resolver update. This probe leaves that format open and uses an explicit XcodeGen overlay.
- Generated Xcode projects can declare companion products before generation. Ejected hosts can add products in their own Xcode spec or project. Device signing and provisioning stay with the host.
