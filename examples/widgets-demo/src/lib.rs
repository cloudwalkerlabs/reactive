//! The smaller widgets: a slider driving a progress bar, a spinner, and a
//! stack whose badge moves through every alignment. The labels show the
//! values the app holds, so they can be compared with what the views show.

use reactive::prelude::*;

reactive::app!(app);

const ALIGNMENTS: [Alignment; 9] = [
    Alignment::TopLeading,
    Alignment::Top,
    Alignment::TopTrailing,
    Alignment::Leading,
    Alignment::Center,
    Alignment::Trailing,
    Alignment::BottomLeading,
    Alignment::Bottom,
    Alignment::BottomTrailing,
];

fn app(ctx: &mut SetupContext) {
    ctx.child(Window::new("Widgets demo", widgets_demo, 420.0, 480.0).edge_to_edge(true));
}

fn widgets_demo(ctx: &mut SetupContext) {
    let value = ctx.create_signal(30usize);
    let alignment = ctx.create_signal(4usize);
    let checked = ctx.create_signal(false);
    let toggle_events = ctx.create_signal(0usize);
    let color_scheme = ctx.use_context(&COLOR_SCHEME);
    let insets = ctx
        .use_context(&CONTENT_INSETS)
        .expect("widgets demo window");

    let column = FlexProps {
        direction: FlexDirection::Column,
        align_items: AlignItems::Stretch,
        gap: FlexUnit::Absolute(12),
        ..Default::default()
    };
    let row = FlexProps {
        direction: FlexDirection::Row,
        align_items: AlignItems::Center,
        gap: FlexUnit::Absolute(12),
        ..Default::default()
    };

    ctx.child(Flex::new(column.into_signal()).with_child(move |_| {
        Flex::new(column.into_signal())
            .modifier(Modifier::new().paddings(move || {
                let safe = insets.read().safe_area;
                EdgeInsets {
                    left: safe.left + 16,
                    top: safe.top + 16,
                    right: safe.right + 16,
                    bottom: safe.bottom + 16,
                }
            }))
            .with_child({
                let value = value.clone();
                move |_| {
                    Label::new(move || {
                        let appearance = match color_scheme.as_ref().map(Signal::read) {
                            Some(ColorScheme::Dark) => "Dark",
                            _ => "Light",
                        };
                        format!("Slider value: {} · {appearance}", value.read())
                    })
                    .font_size(15.0)
                    .font_weight(FontWeight::Semibold.into_signal())
                    .color(Color::Accent.into_signal())
                }
            })
            .with_child({
                let value = value.clone();
                move |_| {
                    let on_change = value.clone();
                    Slider::new(value, (0..100).into_signal(), move |v| on_change.update(v))
                }
            })
            .with_child({
                let value = value.clone();
                move |_| ProgressIndicator::new_bar(value)
            })
            .with_child(move |_| {
                Flex::new(row.into_signal())
                    .with_child({
                        let checked = checked.clone();
                        let toggle_events = toggle_events.clone();
                        move |_| {
                            Toggle::new(checked.clone(), move |value| {
                                checked.update(value);
                                toggle_events.update(toggle_events.read() + 1);
                            })
                        }
                    })
                    .with_child(|_| {
                        Divider::new(DividerOrientation::Vertical)
                            .modifier(Modifier::new().height(24usize))
                    })
                    .with_child({
                        let checked = checked.clone();
                        move |_| {
                            Button::new("Flip from app", move || checked.update(!checked.read()))
                                .role(ButtonRole::Primary)
                        }
                    })
                    .with_child(move |_| {
                        Label::new(move || {
                            let state = if checked.read() { "On" } else { "Off" };
                            format!("{state} · {} user changes", toggle_events.read())
                        })
                    })
            })
            .with_child({
                let value = value.clone();
                move |_| {
                    Flex::new(row.into_signal())
                        .with_child(|_| ProgressIndicator::new_spinner())
                        .with_child({
                            let value = value.clone();
                            move |_| {
                                Button::new("−10", move || {
                                    value.update(value.read().saturating_sub(10))
                                })
                            }
                        })
                        .with_child(move |_| {
                            Button::new("+10", move || value.update((value.read() + 10).min(100)))
                        })
                }
            })
            .with_child(|_| Divider::new(DividerOrientation::Horizontal))
            .with_child({
                let alignment = alignment.clone();
                move |_| {
                    let next = alignment.clone();
                    Flex::new(row.into_signal())
                        .with_child(move |_| {
                            Pressable::new(
                                move |_| {
                                    Flex::new(row.into_signal())
                                        .modifier(Modifier::new().paddings(EdgeInsets::all(6)))
                                        .with_child(|_| Label::new("Next alignment"))
                                        .with_child(|_| Label::new("›"))
                                },
                                move || next.update((next.read() + 1) % ALIGNMENTS.len()),
                            )
                        })
                        .with_child(move |_| {
                            let selection = alignment.clone().map_value(Some);
                            Picker::new(
                                ALIGNMENTS
                                    .iter()
                                    .map(|choice| format!("{choice:?}"))
                                    .collect::<Vec<_>>()
                                    .into_signal(),
                                selection,
                                move |index| alignment.update(index),
                            )
                        })
                }
            })
            .with_child(move |_| {
                ScrollView::new(ScrollDirection::Vertical, move |_| {
                    Flex::new(column.into_signal())
                        .with_child(|_| {
                            Label::new("Scroll to see the current alignment.")
                                .max_lines(Some(2).into_signal())
                        })
                        .with_child(move |_| {
                            Flex::new(row.into_signal())
                                .modifier(Modifier::new().paddings(EdgeInsets::all(8)))
                                .surface_style(
                                    SurfaceStyle {
                                        background: Some(Color::SecondaryBackground),
                                        corner_radius: 10.0,
                                        border: Some((1.0, Color::Separator)),
                                        ..Default::default()
                                    }
                                    .into_signal(),
                                )
                                .with_child({
                                    let alignment = alignment.clone();
                                    move |_| {
                                        let backdrop = ImageCodec::decode_static(include_bytes!(
                                            "../assets/backdrop.png"
                                        ))
                                        .expect("decode backdrop");
                                        let badge = ImageCodec::decode_static(include_bytes!(
                                            "../assets/badge.png"
                                        ))
                                        .expect("decode badge");
                                        Stack::new()
                                            .alignment(move || ALIGNMENTS[alignment.read()])
                                            .child(
                                                Image::new(
                                                    backdrop.into_signal(),
                                                    Some("Backdrop"),
                                                )
                                                .content_fit(ContentFit::Cover.into_signal())
                                                .modifier(
                                                    Modifier::new().sized(240usize, 120usize),
                                                ),
                                            )
                                            .child(
                                                Image::new(badge.into_signal(), Some("Badge"))
                                                    .modifier(
                                                        Modifier::new().sized(40usize, 40usize),
                                                    ),
                                            )
                                    }
                                })
                        })
                })
                .modifier(Modifier::new().height(120usize))
            })
    }));
}
