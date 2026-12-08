# NavigationStack & TabView

Reactive provides two built-in navigation containers backed by native platform patterns:

- **`NavigationStack`** — Push/pop screen stack driven by a reactive `NavStack<R>`.
- **`TabView`** — Multi-tab container driven by a `StoredSignal<usize>`.

---

## Concept & Trade-Offs

```mermaid
flowchart LR
    State["NavStack<Route>\n[Home, Detail(42)]"] --> Stack["NavigationStack"]
    Stack --> R1["Home (kept mounted)"]
    Stack --> R2["Detail(42) (active top screen)"]
    Pop["nav.pop() / Back button"] --> State
    State -.->|"disposes popped screen"| R2
```

### Pros
- **State-driven navigation.** Your route stack is a plain Rust `enum` inside `NavStack<R>` — deep links, programmatic resets, and unit tests in [`TestHarness`](../05-app/testing.md) manipulate it without touching native view controllers.
- **Native back navigation.** Platform back buttons (iOS swipe-back/nav bar, Android system back button, desktop back controls) stay in sync with `NavStack<R>`.
- **Automatic screen disposal.** Popping a route disposes its `ComponentScope`, cancelling any screen-local resources and effects.

### Cons & Gotchas
- **Route enums should be lightweight.** `NavStack` stores `Rc<[Rc<R>]>`. Pass IDs (e.g., `Route::Detail(u64)`) rather than huge structs, and look up or load full data inside the screen.
- **All `TabView` tabs stay mounted.** Switching tabs preserves each tab's scroll position and local state — which is great for UX, but means heavy work inside inactive tabs should gate itself on whether its tab is selected if needed.

---

## `NavigationStack` and `NavStack`

1. Define a route enum.
2. Create a `NavStack::new(ctx, Route::Home)`.
3. Render `NavigationStack::new(nav, |route| ...)` with an optional `.title(|route| ...)`.

```rust
use std::rc::Rc;
use reactive::prelude::*;

#[derive(Clone, Debug, PartialEq)]
enum Route {
    Home,
    Detail(u64),
}

fn app_navigation(ctx: &mut SetupContext) {
    let nav = NavStack::new(ctx, Route::Home);
    let nav_for_screens = nav.clone();

    ctx.child(
        NavigationStack::new(nav, move |route: Rc<Route>| {
            let nav = nav_for_screens.clone();
            match route.as_ref() {
                Route::Home => Box::new(move |ctx: &mut SetupContext| {
                    ctx.child(Button::new("Open Item #42", move || {
                        nav.push(Route::Detail(42));
                    }));
                }),
                Route::Detail(id) => {
                    let id = *id;
                    Box::new(move |ctx: &mut SetupContext| {
                        // Screen-local state: lives as long as this route is on the stack
                        let likes = ctx.create_signal(0_u32);
                        let likes_label = likes.clone();

                        ctx.child(
                            Flex::new(
                                FlexProps {
                                    direction: FlexDirection::Column,
                                    gap: FlexUnit::Absolute(12),
                                    ..Default::default()
                                }
                                .into_signal(),
                            )
                            .modifier(Modifier::new().paddings(EdgeInsets::all(16)))
                            .with_child(move |_| {
                                Label::new(move || format!("Item #{id} — {} likes", likes_label.read()))
                            })
                            .with_child(move |_| {
                                Button::new("Like", move || likes.update(likes.read() + 1))
                            })
                            .with_child(move |_| {
                                Button::new("Back", move || {
                                    nav.pop();
                                })
                            }),
                        );
                    })
                }
            }
        })
        .title(|route| match route {
            Route::Home => "Home".to_string(),
            Route::Detail(id) => format!("Item #{id}"),
        }),
    );
}
```

### `NavStack<R>` API Summary
- `nav.push(route)` — Push a new screen onto the stack.
- `nav.pop() -> Option<Rc<R>>` — Pop the top screen (never pops the root route; returns `None` if already at root).
- `nav.replace_top(route)` — Replace the current top screen without adding to history.
- `nav.routes() -> ReadStoredSignal<Rc<[Rc<R>]>>` — Reactive snapshot of the full stack.
- `nav.top() -> impl Signal<Value = Rc<R>>` — Reactive current top route.
- `nav.can_pop() -> impl Signal<Value = bool>` — `true` when stack depth > 1.

---

## `TabView`

`TabView` takes a `StoredSignal<usize>` for the active tab index and chains `.tab(title, content)` calls:

```rust
fn main_tabs(ctx: &mut SetupContext) {
    let selected_tab = ctx.create_signal(0_usize);

    ctx.child(
        TabView::new(selected_tab)
            .tab("Home", |ctx| {
                // You can nest a NavigationStack inside a tab!
                app_navigation(ctx);
            })
            .tab("Search", |_ctx| Label::new("Search tab"))
            .tab("Profile", |_ctx| Label::new("Profile tab")),
    );
}
```

Because `selected_tab` is a normal `StoredSignal<usize>`, you can switch tabs programmatically from anywhere (`selected_tab.update_if_changes(2)`) or observe the active tab in other widgets.

---

**See Also:** [`examples/navigation-demo`](../../../examples/navigation-demo/src/lib.rs) combines `TabView`, `NavigationStack`, `Sheet`, `Alert`, and `ContextMenu`.

**Next:** [Sheets, Alerts & Context Menus →](./modals-and-menus.md)
