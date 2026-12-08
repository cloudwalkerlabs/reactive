# Sheets, Alerts & Context Menus

Modal overlays and contextual actions in Reactive are declarative components driven by `StoredSignal<bool>` (or attached directly to a child widget for `ContextMenu`).

---

## `Sheet`

A `Sheet` presents modal content when its `open: StoredSignal<bool>` becomes `true`. When the user dismisses the sheet natively (e.g., swiping down on iOS or pressing Back on Android), Reactive sets `open` back to `false` automatically.

```rust
fn settings_trigger(ctx: &mut SetupContext) {
    let sheet_open = ctx.create_signal(false);
    let open_for_btn = sheet_open.clone();
    let open_for_close = sheet_open.clone();

    ctx.child(
        Flex::new(FlexProps::default().into_signal())
            .with_child(move |_| {
                Button::new("Open Sheet", move || open_for_btn.update_if_changes(true))
            })
            .with_child(move |_| {
                Sheet::new(sheet_open, move |_ctx| {
                    let close = open_for_close.clone();
                    Flex::new(
                        FlexProps {
                            direction: FlexDirection::Column,
                            gap: FlexUnit::Absolute(12),
                            ..Default::default()
                        }
                        .into_signal(),
                    )
                    .modifier(Modifier::new().paddings(EdgeInsets::all(20)))
                    .with_child(|_| Label::new("Modal Sheet").font_size(20.0))
                    .with_child(move |_| {
                        Button::new("Done", move || close.update_if_changes(false))
                            .role(ButtonRole::Primary)
                    })
                })
            }),
    );
}
```

> **Note:** The `Sheet` content closure runs each time `open` transitions to `true`, and its component scope is disposed when the sheet closes.

---

## `Alert`

`Alert` presents a native confirmation or information dialog when `open: StoredSignal<bool>` is `true`:

```rust
let confirm_delete = ctx.create_signal(false);
let trigger = confirm_delete.clone();

ctx.child(
    Flex::new(FlexProps::default().into_signal())
        .with_child(move |_| {
            Button::new("Delete Account", move || trigger.update_if_changes(true))
                .role(ButtonRole::Destructive)
        })
        .with_child(move |_| {
            Alert::new(
                confirm_delete,
                "Delete Account?",
                "This action cannot be undone.",
            )
            .action("Cancel", AlertActionRole::Cancel, || {})
            .action("Delete", AlertActionRole::Destructive, || {
                println!("Account deleted");
            })
        }),
);
```

- `title` and `message` accept any `Signal<Value = String>`.
- `AlertActionRole`: `Default`, `Cancel`, or `Destructive` (styled according to each OS's conventions).
- If you add no `.action(...)` calls, `Alert` automatically provides a default `"OK"` button.
- Pressing any action automatically resets `open` to `false`.

---

## `ContextMenu`

`ContextMenu` attaches a native right-click (desktop) or long-press (mobile) menu to any child component:

```rust
ContextMenu::new(
    Label::new("Right-click or long-press me")
        .modifier(Modifier::new().paddings(EdgeInsets::all(12))),
)
.item("Duplicate", || println!("Duplicated"))
.item("Share…", || println!("Sharing"))
.item_with_role("Delete", MenuItemRole::Destructive, || {
    println!("Deleted");
})
```

- `MenuItemRole::Default` or `MenuItemRole::Destructive`.
- `ContextMenu` implements `WithModifier`, so it participates naturally in `Flex` and `Stack` layouts.

---

**See Also:** [`examples/navigation-demo`](../../../examples/navigation-demo/src/lib.rs) for a complete runnable demo of `Sheet`, `Alert`, and `ContextMenu`.

**Next:** [Part 5: App Lifecycle & State Survival →](../05-app/app-lifecycle.md)
