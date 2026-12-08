# Quick Start

This guide gets you from zero to a running cross-platform Reactive app in a few minutes.

## 1. Install `cargo reactive`

`cargo reactive` is the CLI that scaffolds apps, generates platform projects (Gradle for Android, XcodeGen for iOS, `.app` bundles for macOS), and runs them on desktop, simulators, or devices.

From a checkout of this repository:

```bash
cargo install --path cargo-reactive
cargo reactive doctor
```

`cargo reactive doctor` checks your installed toolchains (Rust targets, `cargo-ndk`, Android SDK/NDK, `xcodegen`, GTK 4 on Linux) and tells you how to install anything missing for the platforms you want to target.

> **Note:** Until the crates and Android artifacts are published to crates.io / Maven Central, `cargo reactive new` points new apps at your local framework checkout automatically.

## 2. Create a New App

```bash
cargo reactive new hello-reactive
cd hello-reactive
```

A new project has a minimal layout:

```text
hello-reactive/
  Cargo.toml     # crate-type = ["rlib", "cdylib", "staticlib"] + [package.metadata.reactive]
  src/lib.rs     # your app code (shared by every platform)
  src/main.rs    # tiny desktop entry point: fn main() { hello_reactive::run() }
  gen/           # generated Android/iOS host projects (gitignored)
```

## 3. Run It

```bash
cargo reactive run                    # current desktop: AppKit on macOS, GTK on Linux, WinUI on Windows
cargo reactive run --target android   # connected Android device or emulator
cargo reactive run --target ios       # iOS Simulator (macOS only)
```

Pass `--device <serial-or-name>` if you have multiple devices or simulators attached.

## 4. Build Your First Interactive App

Open `src/lib.rs` and replace it with a small counter that demonstrates signals, derived closures, layout, and conditional rendering:

```rust
use reactive::prelude::*;

reactive::app!(app);

fn app(ctx: &mut SetupContext) {
    let count = ctx.create_signal(0_i32);

    ctx.child(Window::new(
        "Counter",
        move |ctx: &mut SetupContext| {
            let count_label = count.clone();
            let count_inc = count.clone();
            let count_reset = count.clone();
            let count_show = count.clone();

            ctx.child(
                Flex::new(
                    FlexProps {
                        direction: FlexDirection::Column,
                        gap: FlexUnit::Absolute(12),
                        align_items: AlignItems::Center,
                        ..Default::default()
                    }
                    .into_signal(),
                )
                .modifier(Modifier::new().paddings(EdgeInsets::all(24)))
                .with_child(move |_| {
                    Label::new(move || format!("Count: {}", count_label.read()))
                        .font_size(24.0)
                        .font_weight(FontWeight::Bold.into_signal())
                })
                .with_child(move |_| {
                    Flex::new(
                        FlexProps {
                            direction: FlexDirection::Row,
                            gap: FlexUnit::Absolute(8),
                            ..Default::default()
                        }
                        .into_signal(),
                    )
                    .with_child(move |_| {
                        Button::new("+1", move || {
                            count_inc.update(count_inc.read() + 1);
                        })
                        .role(ButtonRole::Primary)
                    })
                    .with_child(move |_| {
                        Button::new("Reset", move || {
                            count_reset.update_if_changes(0);
                        })
                    })
                })
                .with_child(move |_| {
                    Show::new(
                        move || count_show.read() >= 5,
                        || Box::new(Label::new("You reached 5!")),
                        || Box::new(()),
                    )
                }),
            );
        },
        360.0,
        220.0,
    ));
}
```

### Walking Through the Code

1. **`use reactive::prelude::*;`** imports the core reactive types (`SetupContext`, `StoredSignal`, `Signal`, `Show`, …), the current target's concrete widgets (`Window`, `Flex`, `Label`, `Button`, …), and the widget traits so builder methods resolve automatically.
2. **`reactive::app!(app);`** generates the platform entry points: `pub fn run()` for desktop, `JNI_OnLoad` for Android, and `reactive_main` for iOS/native hosts.
3. **`let count = ctx.create_signal(0_i32);`** allocates a reactive signal owned by the runtime. Cloning `count` is cheap (an `Rc` clone).
4. **`Label::new(move || format!(...))`** passes a closure that implements `Signal<Value = String>`. Whenever `count` updates, only this label's text updates.
5. **`count_reset.update_if_changes(0)`** skips notifying subscribers if `count` is already `0`.
6. **`Show::new(...)`** mounts the congratulatory label only while `count >= 5` and disposes it when `count` drops back below `5`.

## 5. App Metadata in `Cargo.toml`

Platform metadata lives under `[package.metadata.reactive]` in `Cargo.toml`:

```toml
[package.metadata.reactive]
name = "Hello Reactive"
identifier = "com.example.hello_reactive"
icon = "assets/icon.png"

[package.metadata.reactive.android]
min_sdk = 26
target_sdk = 36
permissions = ["android.permission.INTERNET"]

[package.metadata.reactive.ios]
deployment_target = "16.0"
```

See [Building, Ejecting & Platform Setup](../06-native/ejecting-and-packaging.md) for the full configuration reference and instructions on ejecting native projects when you need custom Gradle/Xcode setup.

---

**Next:** [Part 2: Signals →](../02-reactivity/signals.md)
