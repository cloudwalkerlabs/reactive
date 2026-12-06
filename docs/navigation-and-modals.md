# Navigation, Modals and Multi-Screen Flows

Status: research, captured 2026-12-06. Not built yet; see the [roadmap](./roadmap.md).

## Problem

Today `Window` (`ui-core/src/widgets/window.rs`) hosts a single root child. There is no shared API for moving between screens, hosting tabs, presenting sheets or alerts, or opening secondary desktop windows, and `Platform::register_back_handler` is a no-op on Android.

Without these, an app can only be a single-screen view unless the author drops down to native controllers on every platform.

## Architectural fit

Per [architecture-principles.md](./architecture-principles.md), navigation should stay true to direct native ownership and SolidJS-style reactivity:

- **App-owned navigation state.** Follow the `TextEditor` and `ListState` pattern: the app owns a `NavStack<R>` (or `TabState`) backed by signals, pushes/pops routes in Rust, and can serialize or survive view teardown (Android Activity recreation, iOS scene reconnect).
- **Keep pushed screens alive.** Pushing screen B onto screen A must not dispose screen A's `ComponentScope` or native view subtree; popping B should reveal A with its scroll position, focus, and local state intact. Only popping a route disposes its `ComponentScope`.
- **Use native presentation containers where users expect native ergonomics.** On iOS, swipe-back and navigation bar transitions come from `UINavigationController`; on Android, predictive back comes from `OnBackInvokedCallback` / `OnBackPressedDispatcher`; on all platforms, alerts and sheets should be real native dialogs/sheets rather than fake overlays drawn inside a `Stack`.
- **No hidden router magic.** Routes are plain Rust data (`enum Route`), not string-parsed global singletons; deep links can parse into the same `Route` type and mutate the stack.

## Proposed surfaces

### 1. Stack navigation (`NavigationStack`)

```rust
let nav = NavStack::new(ctx, Route::Home);
// nav.push(Route::Detail(id));
// nav.pop();
// nav.replace_top(Route::Edit(id));
// nav.can_pop() -> ReadSignal<bool>

NavigationStack::new(nav.clone(), |ctx, route: Route| match route {
    Route::Home => Box::new(home_screen(ctx, nav.clone())),
    Route::Detail(id) => Box::new(detail_screen(ctx, id)),
})
```

Each entry on the stack gets its own child `ComponentScope` and private `NativeViewRegistry` (just like `ListRow` in `ui-core/src/widgets/list.rs` captures a row's root native view).

- **Pushing** creates a new child component, captures its root native view, and pushes it onto the platform container.
- **Popping** (whether initiated by Rust `nav.pop()`, the iOS swipe-back gesture, or the Android back button) removes the top view and disposes its `ComponentScope`.
- **Platform-initiated pops** must synchronize back into `NavStack` synchronously so the model never disagrees with the visible stack.

### 2. Tabs (`TabView`)

```rust
let selected = ctx.create_signal(0usize);

TabView::new(selected)
    .tab("Tasks", icon_tasks, |ctx| tasks_screen(ctx))
    .tab("Settings", icon_settings, |ctx| settings_screen(ctx))
```

Each tab owns a persistent child `ComponentScope` created lazily on first visit (or eagerly for small tab sets) and kept alive across tab switches so scroll state and form inputs survive.

### 3. Transient surfaces: Alerts, Sheets, Menus

- **Alerts / confirmation dialogs:** declarative or imperative API backed by native system dialogs, taking title, message, and typed actions (`Default`, `Cancel`, `Destructive`).
- **Sheets / modals:** a reactive `Sheet::new(open_signal, |ctx| content)` component. Setting `open` to `true` creates a child `ComponentScope` hosted in a native modal/bottom sheet; user dismissal (swipe down, Escape, scrim tap) writes `false` back to the signal and disposes the child scope.
- **Context menus / popovers:** attached to a view or triggered from a button, mapping to native menus.

### 4. Secondary windows (Desktop)

On AppKit and GTK, `Window` is already a `Component`: mounting a `Window` inside a `Show` (or `ForEach` over open documents) can open and close native windows reactively, provided `Window` exposes an `on_close_request: impl Fn() -> bool` hook so the app can intercept unsaved changes or update its signal when the user clicks the close button.

## Per-platform mapping

| Feature | AppKit | UIKit | Android | GTK4 |
|---|---|---|---|---|
| **Back handling** | Escape / window toolbar back button | `UINavigationController` swipe-back & back bar item | `OnBackInvokedCallback` (API 33+) / `OnBackPressedDispatcher` via `ReactiveActivity` | Escape / `GtkHeaderBar` back button |
| **NavigationStack** | `NSView` container or `NSPageController` + optional `NSToolbar` | `UINavigationController` with one `UIViewController` per route; delegate intercepts interactive pop | Custom `ReactiveLayout` stack (or `Fragment`-less View stack in `FrameLayout`) + transition animation + back callback | `GtkStack` (with slide transitions) + optional `GtkHeaderBar` |
| **TabView** | `NSTabView` / `NSSegmentedControl` toolbar | `UITabBarController` | `LinearLayout` + bottom tab bar (or Material `BottomNavigationView` / custom bar) + View container | `GtkStack` + `GtkStackSwitcher` (or `GtkNotebook`) |
| **Sheet / Modal** | `NSWindow.beginSheet:` (window-modal sheet) | `UIViewController.presentViewController:` with `UISheetPresentationController` (detents) | `Dialog` / `BottomSheetDialog` (or full-screen `Dialog` hosting a `FrameLayout`) | Modal `GtkWindow` (`set_transient_for`, `set_modal(true)`) |
| **Alert** | `NSAlert` (`beginSheetModalForWindow:`) | `UIAlertController` (`.alert` / `.actionSheet`) | `AlertDialog.Builder` | `gtk4::AlertDialog` (GTK 4.10+) |
| **Context menu** | `NSMenu` | `UIContextMenuInteraction` / `UIMenu` | `PopupMenu` | `GtkPopoverMenu` |

## Integration into this repo

1. **Back handling first (Phase 3 prerequisite).** Wire `Platform::register_back_handler` in `ui-core/src/android/app.rs` and `android-lib/.../ReactiveActivity.java` to `OnBackInvokedDispatcher` (API 33+) with an `onBackPressed` fallback for older APIs. Maintain a stack of handlers in Rust so the topmost active modal or `NavigationStack` consumes back first.
2. **Shared host helper (like `ListRow`).** Add a `HostedView` (or reuse the private-registry pattern from `ListRow` in `ui-core/src/widgets/list.rs`) that sets up an arbitrary `BoxedComponent` under a parent `ComponentId`, captures its single root native view (wrapping in a column `Flex` if needed), and disposes its `ComponentScope` on drop. `NavigationStack`, `TabView`, and `Sheet` all need this exact primitive.
3. **UIKit `UINavigationController` integration.** `ui-core/src/uikit/ui/window.rs` currently sets a plain `UIViewController` with `ReactiveRootView` as `window.rootViewController`. When a `NavigationStack` is at the root (or embedded), each route wraps its `HostedView` in a lightweight `UIViewController` whose `viewDidDisappear` / `UINavigationControllerDelegate` notifies Rust when an interactive swipe-back finishes.
4. **Android Activity recreation.** Because `NavStack<R>` holds plain Rust route values (not views), retaining the `ReactiveScope` or replaying `NavStack` routes on recreate restores the entire screen stack cleanly.

## Constraints and open questions

- **UIKit interactive swipe-back cancellation.** A user can start swiping back and cancel halfway. `NavigationStack` must not dispose the top `ComponentScope` until the transition coordinator commits (`!context.isCancelled`).
- **Navigation bar chrome vs. custom headers.** UIKit's `UINavigationBar` expects per-screen title and bar button items, while Android (without AppCompat/Material toolbar) and GTK/AppKit vary widely. Decide whether `NavigationStack` owns a minimal cross-platform title/back-bar API or leaves headers to the screen with a native-bar escape hatch on UIKit.
- **Android dependencies.** `android-lib` currently depends only on `androidx.recyclerview` (no Material Components or AppCompat). Using platform `Dialog` / `AlertDialog` keeps the dependency footprint tiny; a native-feeling bottom sheet either uses a small custom `Dialog` with drag-to-dismiss or opts into `com.google.android.material`.
- **GTK minimum version.** `gtk4::AlertDialog` requires GTK 4.10 (`list-scroll-state.md` already leans toward bumping the minimum to GTK 4.12 for `ListView::scroll_to`).
