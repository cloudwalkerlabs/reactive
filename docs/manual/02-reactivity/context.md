# Context

When deeply nested components need shared state — like a theme, the current user, a navigation controller, or platform environment values (`COLOR_SCHEME`, `CONTENT_INSETS`, `APP_LIFECYCLE`, `LOCALE`) — passing signals through every intermediate function becomes noisy.

**Context** lets a parent component provide a signal that any descendant component can look up by key.

---

## How Context Lookup Works

```mermaid
flowchart TD
    Root["App Root\nprovide_context(&AUTH, user)"] --> Nav["NavigationStack"]
    Nav --> Screen["ProfileScreen"]
    Screen --> Header["AvatarHeader\nuse_context(&AUTH) → walks up to Root"]
```

Context lookup walks up the component ownership tree from the current `SetupContext` to the root and returns the nearest matching provider as `Option<Rc<dyn Signal<Value = T>>>`. A subtree can override a `ContextKey` locally without affecting siblings or parents.

> **Tip:** Use context for cross-cutting state (auth, theme, app services, navigation). For local parent-to-child data, passing signals explicitly as function parameters keeps dependencies visible in the function signature.

---

## Defining and Providing a Context

Define a static `ContextKey<T>` (imported from `reactive::core::ContextKey`). Its memory address is its unique identity:

```rust
use reactive::core::ContextKey;
use reactive::prelude::*;

#[derive(Clone, PartialEq)]
struct AppSettings {
    compact_mode: bool,
}

static APP_SETTINGS: ContextKey<AppSettings> = ContextKey::new();
```

A parent component can provide a value in three ways:

```rust
// 1. Mutable signal owned by this component (returns StoredSignal<T>)
let settings: StoredSignal<AppSettings> = ctx.provide_context(
    &APP_SETTINGS,
    AppSettings { compact_mode: false },
);

// 2. Any existing Signal<Value = T> (e.g., a memo or derived closure)
ctx.set_context(&APP_SETTINGS, derived_settings_signal);

// 3. Static non-changing value (e.g., a service handle or NavStack)
ctx.set_static_context(&MY_SERVICE, service_handle);
```

---

## Consuming a Context

Any descendant calls `ctx.use_context(&KEY)`:

```rust
fn settings_banner(ctx: &mut SetupContext) {
    let settings = ctx
        .use_context(&APP_SETTINGS)
        .expect("APP_SETTINGS must be provided by an ancestor");

    ctx.child(Label::new(move || {
        if settings.read().compact_mode {
            "Compact layout enabled".to_string()
        } else {
            "Standard layout".to_string()
        }
    }));
}
```

Because `use_context` returns `Option<Rc<dyn Signal<Value = T>>>`, you can `.clone()` the `Rc` freely into multiple child closures and call `.read()` inside any reactive scope.

---

## Built-In Framework Contexts

Reactive automatically provides several system contexts at the app/window root (all re-exported in `reactive::prelude`):

| Context Key | Type | What it provides |
|---|---|---|
| `COLOR_SCHEME` | `ColorScheme` (`Light` \| `Dark`) | Current OS appearance ([Theming](../03-ui/modifiers-and-styling.md)) |
| `CONTENT_INSETS` | `WindowInsets` (`safe_area`, `ime`) | Remaining overlap in the nearest content viewport ([Safe Areas](../03-ui/modifiers-and-styling.md#safe-areas--keyboard-insets)) |
| `WINDOW_INSETS` | `WindowInsets` (`safe_area`, `ime`) | Insets measured from the window edges |
| `APP_LIFECYCLE` | `AppLifecycle` (`Active` \| `Inactive` \| `Background`) | Foreground/background state ([App Lifecycle](../05-app/app-lifecycle.md)) |
| `LOCALE` | `String` | Active BCP-47 locale tag, e.g. `"en-US"` ([i18n](../05-app/accessibility-and-i18n.md)) |
| `LAYOUT_DIRECTION` | `LayoutDirection` (`Ltr` \| `Rtl`) | Text/layout direction ([i18n](../05-app/accessibility-and-i18n.md)) |

---

## Surviving Mobile Host Recreation

When using [`app!(state = setup_state, view = setup_view)`](../05-app/app-lifecycle.md), contexts provided in `setup_state` live above the view tree and **survive** Android Activity recreation and iOS scene reconnection. Put long-lived app state there, and keep view-specific contexts inside `setup_view`.

---

**Next:** [Async: Resources & Streams →](./async.md)
