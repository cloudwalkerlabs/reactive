use kale::prelude::*;

kale::app!(app);

fn app(ctx: &mut SetupContext) {
    ctx.child(Window::new("Packaging probe", screen, 400.0, 300.0));
}

fn screen(ctx: &mut SetupContext) {
    let content = Flex::new(
        FlexProps {
            direction: FlexDirection::Column,
            ..Default::default()
        }
        .into_signal(),
    )
    .with_child(|_| Label::new("Rust host"));
    #[cfg(all(target_os = "android", feature = "native-widget"))]
    let content = {
        let visible = ctx.create_signal(false);
        content
            .with_child({
                let visible = visible.clone();
                move |_| {
                    Button::new("Toggle companion", move || {
                        visible.update(!visible.read());
                    })
                }
            })
            .with_child(move |_| {
                Show::new(
                    move || visible.read(),
                    || Box::new(probe_widget::button()),
                    || Box::new(()),
                )
            })
    };
    ctx.child(content);
}
