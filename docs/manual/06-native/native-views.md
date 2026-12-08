# Native Escape Hatches

Cross-platform abstractions cover the common 80% of an app. For the remaining 20% — a native map (`MKMapView` / Google Maps), a WebView, a video player, a Metal/Vulkan canvas, or adopting Reactive incrementally inside an existing native app — Reactive provides **two first-class escape hatches**:

1. **Native inside Reactive:** Embed any platform-native view inside a Reactive `Flex` or `Stack` via `NativeView` and `reactive::platform::*`.
2. **Reactive inside Native:** Mount a Reactive subtree inside an existing AppKit, UIKit, or Android view hierarchy via `mount_view`.

---

## Concept & Trade-Offs

```mermaid
flowchart LR
    subgraph InReactive["1. Native inside Reactive"]
        RFlex["Reactive Flex"] --> NView["NativeView<Base, MyNativeView>\nregisters with NativeViewRegistry"]
        NView --> Sig["Reactive Props bound via Prop::bind"]
    end

    subgraph InNative["2. Reactive inside Native"]
        Host["Existing AppKit / UIKit / Android View"] --> MV["mount_view(parent, setup)\n→ MountedView (disposes on Drop)"]
        MV --> RTree["Reactive Component Subtree"]
    end
```

### Pros
- **Zero bridge overhead.** Your native view is a real child of the native container and participates directly in the platform's layout, focus, and hit-testing passes.
- **Gradual adoption.** You can rewrite one screen or panel of an existing native app in Reactive without rewriting the whole app.

### Cons & Trade-Offs
- **Platform-specific `#[cfg(target_os = ...)]` code.** Anything using `reactive::platform::*` is tied to that OS and requires separate implementations (or a fallback) on other targets.
- **Not directly unit-testable in `MockPlatform`.** Wrap your native escape hatch behind a small Rust trait or component boundary so the rest of your screen stays testable.

---

## 1. Embedding a Native View Inside Reactive (`NativeView`)

Every Reactive container (`Flex`, `Stack`, `Window`) provides a `NativeViewRegistry<BaseView>` in context under `DefaultPlatform::native_view_registry_key()`.

Use `NativeView::from_parts(...)` to wrap any native view so it:
1. Creates the native view during `setup`.
2. Registers itself (with its `Modifier`) into the nearest parent `NativeViewRegistry`.
3. Binds reactive signals directly to native setters via `.bind(prop, signal)`.
4. Automatically removes itself from the parent view on component disposal.

Conceptual sketch (macOS AppKit example):

```rust
#[cfg(all(target_os = "macos", not(feature = "gtk")))]
pub fn custom_nsview(
    tooltip: impl Signal<Value = String> + 'static,
) -> impl Component {
    use reactive::platform::appkit::platform::AppKit;
    use reactive::widgets::{Modifier, NativeView, Platform};

    // Define a native view component using AppKit's registry key
    NativeView::from_parts(
        |_ctx| create_my_custom_nsview(),        // creates N (Retained<MyNSView>)
        |v| v.into_super(),                      // converts N -> Retained<NSView>
        |_view, _scope| {},                      // optional post-update hook
        Modifier::new(),
        AppKit::native_view_registry_key(),
    )
    // Optionally bind reactive props with `.bind(MY_PROP, tooltip)`
}
```

Because `NativeView` implements `WithModifier` and `Component`, you can drop `custom_nsview(...)` straight into any `Flex::with_child(...)` or `Stack::child(...)`, apply `.modifier(Modifier::new().sized(300, 200))`, and toggle it with `Show` — just like a built-in widget.

### Accessing Platform Backends
`reactive::platform` exposes the active backend module based on your compile target:
- `reactive::platform::appkit` (macOS, default)
- `reactive::platform::uikit` (iOS)
- `reactive::platform::android` (Android)
- `reactive::platform::gtk` (Linux, or macOS with `gtk` feature)
- `reactive::platform::winui` (Windows)

---

## 2. Embedding Reactive Inside an Existing Native App (`mount_view`)

If you already have a native macOS, iOS, or Android app and want to host a Reactive UI subtree inside one of your existing views, call `mount_view` on the native main thread:

| Platform | Function | Parent argument |
|---|---|---|
| **macOS (AppKit)** | `reactive::platform::appkit::mount_view(parent, setup)` | `&NSView` |
| **iOS (UIKit)** | `reactive::platform::uikit::mount_view(parent, setup)` | `&UIView` (e.g., a `UIViewController`'s `.view`) |
| **Android** | `reactive::platform::android::mount_view(activity, parent, setup)` | `JavaObject` (`Activity`) + `ContentFrame` (around a `FrameLayout`) |

`mount_view` returns a **`MountedView`** handle:
- **Keep `MountedView` alive** for as long as the hosted UI should remain on screen. Dropping it disposes the reactive scope and removes the mounted views from the parent cleanly.
- **Forward lifecycle events** from your native host using `mounted.set_lifecycle(AppLifecycle::Active | Inactive | Background)` (and `mounted.set_color_scheme(...)` on Android).

---

**Next:** [Building, Ejecting & Platform Setup →](./ejecting-and-packaging.md)
