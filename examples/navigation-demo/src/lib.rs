use reactive::prelude::*;

reactive::app!(app);

enum Route {
    Home,
    Details,
}

fn app(ctx: &mut SetupContext) {
    let tab = ctx.create_signal(0usize);
    let nav = NavStack::new(ctx, Route::Home);
    let tabs = TabView::new(tab.clone())
        .tab("Browse", {
            let nav = nav.clone();
            let tab = tab.clone();
            move |_| {
                NavigationStack::new(nav.clone(), move |route| match &*route {
                    Route::Home => {
                        let nav = nav.clone();
                        let tab = tab.clone();
                        Box::new(move |ctx: &mut SetupContext| {
                            let visits = ctx.create_signal(0usize);
                            ctx.child(
                                screen()
                                    .with_child({
                                        let visits = visits.clone();
                                        move |_| {
                                            Label::new(move || {
                                                format!("Home counter · {}", visits.read())
                                            })
                                        }
                                    })
                                    .with_child(move |_| {
                                        Button::new("Increment counter", move || {
                                            visits.update(visits.read() + 1)
                                        })
                                    })
                                    .with_child(move |_| {
                                        Button::new("Open details", move || {
                                            nav.push(Route::Details)
                                        })
                                        .role(ButtonRole::Primary)
                                    })
                                    .with_child(move |_| {
                                        Button::new("Go to settings tab", move || {
                                            tab.update(1usize)
                                        })
                                    }),
                            );
                        })
                    }
                    Route::Details => {
                        let nav = nav.clone();
                        Box::new(move |ctx: &mut SetupContext| {
                            ctx.child(
                                screen()
                                    .with_child(|_| Label::new("Details screen"))
                                    .with_child(move |_| {
                                        Button::new("Return home", move || {
                                            nav.pop();
                                        })
                                    }),
                            );
                        })
                    }
                })
                .title(|route| match route {
                    Route::Home => "Home".into(),
                    Route::Details => "Details".into(),
                })
            }
        })
        .tab("Settings", {
            let tab = tab.clone();
            move |ctx| {
                let taps = ctx.create_signal(0usize);
                let show_alert = ctx.create_signal(false);
                let show_sheet = ctx.create_signal(false);
                let last_action = ctx.create_signal(String::from("None"));
                screen()
                    .with_child({
                        let taps = taps.clone();
                        move |_| Label::new(move || format!("Settings counter · {}", taps.read()))
                    })
                    .with_child({
                        let last_action = last_action.clone();
                        move |_| {
                            Label::new(move || {
                                format!("Last overlay action · {}", last_action.read())
                            })
                        }
                    })
                    .with_child(move |_| {
                        Button::new("Increment settings", move || taps.update(taps.read() + 1))
                    })
                    .with_child({
                        let show_alert = show_alert.clone();
                        move |_| Button::new("Open alert", move || show_alert.update(true))
                    })
                    .with_child({
                        let show_sheet = show_sheet.clone();
                        move |_| Button::new("Open sheet", move || show_sheet.update(true))
                    })
                    .with_child({
                        let last_action = last_action.clone();
                        move |_| {
                            let a1 = last_action.clone();
                            let a2 = last_action.clone();
                            ContextMenu::new(Label::new("Right-click or long-press for menu"))
                                .item("Copy summary", move || a1.update("Copied".to_string()))
                                .item_with_role(
                                    "Reset counter",
                                    MenuItemRole::Destructive,
                                    move || a2.update("Reset requested".to_string()),
                                )
                        }
                    })
                    .with_child(move |_| {
                        Button::new("Back to browse tab", move || tab.update(0usize))
                    })
                    .with_child({
                        let last_action = last_action.clone();
                        move |_| {
                            let confirmed = last_action.clone();
                            let cancelled = last_action.clone();
                            Alert::new(
                                show_alert.clone(),
                                "Confirm reset?",
                                "This tests native alert actions.",
                            )
                            .action("Cancel", AlertActionRole::Cancel, move || {
                                cancelled.update("Alert cancelled".to_string());
                            })
                            .action(
                                "Confirm",
                                AlertActionRole::Destructive,
                                move || {
                                    confirmed.update("Alert confirmed".to_string());
                                },
                            )
                        }
                    })
                    .with_child({
                        let show_sheet = show_sheet.clone();
                        let last_action = last_action.clone();
                        move |_| {
                            let dismiss = show_sheet.clone();
                            let action = last_action.clone();
                            Sheet::new(show_sheet.clone(), move |_| {
                                let dismiss = dismiss.clone();
                                let action = action.clone();
                                screen()
                                    .with_child(|_| Label::new("Native modal sheet"))
                                    .with_child(move |_| {
                                        Button::new("Done", move || {
                                            action.update("Sheet closed".to_string());
                                            dismiss.update(false);
                                        })
                                        .role(ButtonRole::Primary)
                                    })
                            })
                        }
                    })
            }
        });
    ctx.child(Window::new("Navigation demo", tabs, 420.0, 360.0));
}

fn screen() -> Flex {
    Flex::new(
        FlexProps {
            direction: FlexDirection::Column,
            align_items: AlignItems::Start,
            gap: FlexUnit::Absolute(12),
            ..Default::default()
        }
        .into_signal(),
    )
    .modifier(Modifier::new().paddings(EdgeInsets::all(16)))
}
