//! Minimal starter app demonstrating signals, derived closures, memos, `Show`,
//! and basic flexbox layout.

use reactive::prelude::*;

reactive::app!(app);

fn app(ctx: &mut SetupContext) {
    let count = ctx.create_signal(0_i32);
    let step = ctx.create_signal(1_i32);
    let clicks = ctx.create_signal(0_u32);

    // Cached derived value: only recomputes when `count` changes.
    let parity = ctx.create_memo({
        let count = count.clone();
        move || {
            let n = count.read();
            if n == 0 {
                "Zero".to_string()
            } else if n % 2 == 0 {
                "Even".to_string()
            } else {
                "Odd".to_string()
            }
        }
    });

    // Conditional milestone banner when |count| reaches 10 or more.
    let is_milestone = {
        let count = count.clone();
        move || count.read().abs() >= 10
    };

    ctx.child(Window::new(
        "Counter Demo",
        move |ctx: &mut SetupContext| {
            let root = Flex::new(
                FlexProps {
                    direction: FlexDirection::Column,
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::Center,
                    gap: FlexUnit::Absolute(16),
                    ..Default::default()
                }
                .into_signal(),
            )
            .modifier(Modifier::new().paddings(EdgeInsets::all(24)))
            .with_child(|_| {
                Label::new("Counter Demo")
                    .font_size(22.0)
                    .font_weight(FontWeight::Bold.into_signal())
            })
            .with_child({
                let count = count.clone();
                move |_| {
                    Label::new(move || count.read().to_string())
                        .font_size(48.0)
                        .font_weight(FontWeight::Bold.into_signal())
                        .color(Color::Accent.into_signal())
                }
            })
            .with_child({
                let parity = parity.clone();
                let clicks = clicks.clone();
                move |_| {
                    Label::new(move || {
                        format!("{}  ·  {} total clicks", parity.read(), clicks.read())
                    })
                    .color(Color::SecondaryLabel.into_signal())
                }
            })
            .with_child(move |_| {
                Show::new(
                    is_milestone,
                    || {
                        Box::new(
                            Flex::new(FlexProps::default().into_signal())
                                .modifier(Modifier::new().paddings(EdgeInsets::all(10)))
                                .surface_style(
                                    SurfaceStyle {
                                        background: Some(Color::SecondaryBackground),
                                        corner_radius: 8.0,
                                        border: Some((1.0, Color::Accent)),
                                        opacity: 1.0,
                                    }
                                    .into_signal(),
                                )
                                .with_child(|_| {
                                    Label::new("Milestone reached! (|count| >= 10)")
                                        .font_weight(FontWeight::Semibold.into_signal())
                                        .color(Color::Accent.into_signal())
                                }),
                        )
                    },
                    || Box::new(()),
                )
            })
            .with_child({
                let count = count.clone();
                let step = step.clone();
                let clicks = clicks.clone();
                move |_| {
                    Flex::new(
                        FlexProps {
                            direction: FlexDirection::Row,
                            gap: FlexUnit::Absolute(10),
                            ..Default::default()
                        }
                        .into_signal(),
                    )
                    .with_child({
                        let count = count.clone();
                        let step = step.clone();
                        let clicks = clicks.clone();
                        move |_| {
                            let label_step = step.clone();
                            Button::new(
                                move || format!("− {}", label_step.read()),
                                move || {
                                    count.update(count.read() - step.read());
                                    clicks.update(clicks.read() + 1);
                                },
                            )
                        }
                    })
                    .with_child({
                        let count = count.clone();
                        let step = step.clone();
                        let clicks = clicks.clone();
                        move |_| {
                            let label_step = step.clone();
                            Button::new(
                                move || format!("+ {}", label_step.read()),
                                move || {
                                    count.update(count.read() + step.read());
                                    clicks.update(clicks.read() + 1);
                                },
                            )
                            .role(ButtonRole::Primary)
                        }
                    })
                    .with_child({
                        let count = count.clone();
                        let clicks = clicks.clone();
                        move |_| {
                            Button::new("Reset", move || {
                                count.update(0);
                                clicks.update(0_u32);
                            })
                            .role(ButtonRole::Destructive)
                        }
                    })
                }
            })
            .with_child({
                let step = step.clone();
                move |_| {
                    Flex::new(
                        FlexProps {
                            direction: FlexDirection::Row,
                            align_items: AlignItems::Center,
                            gap: FlexUnit::Absolute(8),
                            ..Default::default()
                        }
                        .into_signal(),
                    )
                    .with_child(|_| Label::new("Step:").color(Color::SecondaryLabel.into_signal()))
                    .with_child({
                        let step = step.clone();
                        move |_| step_button(step, 1)
                    })
                    .with_child({
                        let step = step.clone();
                        move |_| step_button(step, 5)
                    })
                    .with_child(move |_| step_button(step, 10))
                }
            });

            ctx.child(root);
        },
        420.0,
        360.0,
    ));
}

fn step_button(step: StoredSignal<i32>, value: i32) -> Button {
    let label_step = step.clone();
    let enabled_step = step.clone();
    Button::new(
        move || {
            if label_step.read() == value {
                format!("• {value}")
            } else {
                format!("{value}")
            }
        },
        move || step.update(value),
    )
    .enabled(move || enabled_step.read() != value)
}
