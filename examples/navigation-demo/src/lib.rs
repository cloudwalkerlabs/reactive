use reactive::prelude::*;

reactive::app!(app);

enum Route {
    Home,
    Details,
}

fn app(ctx: &mut SetupContext) {
    let nav = NavStack::new(ctx, Route::Home);
    let content = NavigationStack::new(nav.clone(), move |route| match &*route {
        Route::Home => {
            let nav = nav.clone();
            Box::new(move |ctx: &mut SetupContext| {
                let visits = ctx.create_signal(0usize);
                ctx.child(
                    screen()
                        .with_child({
                            let visits = visits.clone();
                            move |_| Label::new(move || format!("Home counter · {}", visits.read()))
                        })
                        .with_child(move |_| {
                            Button::new("Increment counter", move || {
                                visits.update(visits.read() + 1)
                            })
                        })
                        .with_child(move |_| {
                            Button::new("Open details", move || nav.push(Route::Details))
                                .role(ButtonRole::Primary)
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
    });
    ctx.child(Window::new("Navigation demo", content, 360.0, 320.0));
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
