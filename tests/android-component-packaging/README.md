# Android component packaging fixture

A Rust widget crate declares a companion AAR in `[package.metadata.kale.component]`. The AAR provides a native button, a string resource, a manifest entry and R8 consumer rules. The button calls a JNI symbol in the Rust widget crate. A reactive signal mounts and removes the view.

Run from the repository root with Python 3, JDK 21, Android SDK 36, build-tools, the NDK, cargo-ndk and Rust's `aarch64-linux-android` target installed.

```sh
python3 tests/android-component-packaging/check.py
```

The script publishes the AAR to a temporary local Maven repository and configures the generated and ejected native projects to read it. It checks a generated debug APK, rebuilds it with default Cargo features disabled and checks for removal, then checks an ejected R8-minified release APK signed with the debug key. The check inspects DEX, the Rust library, merged manifest and packaged resources.

To also exercise the generated and ejected apps on a disposable arm64 emulator, pass its serial. The test installs and uninstalls its fixture app, taps the companion, and verifies its removal and remount.

```sh
python3 tests/android-component-packaging/check.py --serial emulator-5554
```
