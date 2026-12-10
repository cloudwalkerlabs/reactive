//! The smaller widgets: a slider driving a progress bar, a spinner, and a
//! stack whose badge moves through every alignment, plus a themed settings
//! reference screen demonstrating `ThemeProvider`, palette switching, and
//! nested theme overrides.

use reactive::core::ContextKey;
use reactive::prelude::*;

include!(concat!(env!("OUT_DIR"), "/resources.rs"));

reactive::app!(state = setup_state, view = app);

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

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum ThemePreference {
    #[default]
    System,
    Light,
    Dark,
}

impl ThemePreference {
    const ALL: [Self; 3] = [Self::System, Self::Light, Self::Dark];

    fn label(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Light => "Light",
            Self::Dark => "Dark",
        }
    }
}

static THEME_PREFERENCE: ContextKey<StoredSignal<ThemePreference>> = ContextKey::new();

fn initial_preference() -> ThemePreference {
    match std::env::var("REACTIVE_DEMO_PALETTE").as_deref() {
        Ok("light") => ThemePreference::Light,
        Ok("dark") => ThemePreference::Dark,
        _ => ThemePreference::System,
    }
}

fn initial_tab() -> usize {
    match std::env::var("REACTIVE_DEMO_TAB").as_deref() {
        Ok("settings") => 1,
        Ok("vectors") => 2,
        _ => 0,
    }
}

fn setup_state(ctx: &mut SetupContext) {
    let pref = ctx.create_signal(initial_preference());
    ctx.set_static_context(&THEME_PREFERENCE, pref);
}

fn brand_light_theme() -> Theme {
    Theme {
        colors: ThemeColors {
            background: Color::rgba(0.95, 0.96, 0.98, 1.0),
            surface: Color::rgba(1.0, 1.0, 1.0, 1.0),
            text_primary: Color::rgba(0.09, 0.12, 0.18, 1.0),
            text_secondary: Color::rgba(0.36, 0.42, 0.51, 1.0),
            accent: Color::rgba(0.11, 0.42, 0.88, 1.0),
            outline: Color::rgba(0.82, 0.86, 0.91, 1.0),
        },
        typography: ThemeTypography {
            body: TextStyle {
                font_size: 14.0,
                font_weight: FontWeight::Regular,
            },
            heading: TextStyle {
                font_size: 22.0,
                font_weight: FontWeight::Bold,
            },
        },
        spacing: ThemeSpacing {
            xs: 4,
            sm: 10,
            md: 16,
            lg: 24,
        },
        corner_radius: 12.0,
    }
}

fn brand_dark_theme() -> Theme {
    Theme {
        colors: ThemeColors {
            background: Color::rgba(0.08, 0.10, 0.14, 1.0),
            surface: Color::rgba(0.13, 0.16, 0.22, 1.0),
            text_primary: Color::rgba(0.94, 0.96, 0.99, 1.0),
            text_secondary: Color::rgba(0.65, 0.71, 0.80, 1.0),
            accent: Color::rgba(0.35, 0.65, 1.0, 1.0),
            outline: Color::rgba(0.24, 0.29, 0.38, 1.0),
        },
        typography: ThemeTypography {
            body: TextStyle {
                font_size: 14.0,
                font_weight: FontWeight::Regular,
            },
            heading: TextStyle {
                font_size: 22.0,
                font_weight: FontWeight::Bold,
            },
        },
        spacing: ThemeSpacing {
            xs: 4,
            sm: 10,
            md: 16,
            lg: 24,
        },
        corner_radius: 12.0,
    }
}

fn app(ctx: &mut SetupContext) {
    let selected_tab = ctx.create_signal(initial_tab());
    ctx.child(
        Window::new(
            "Widgets demo",
            move |ctx: &mut SetupContext| {
                ctx.child(
                    TabView::new(selected_tab)
                        .tab("Widgets", |ctx| {
                            widgets_demo(ctx);
                        })
                        .tab("Settings", |ctx| {
                            themed_settings_screen(ctx);
                        })
                        .tab("Vectors", |ctx| {
                            vectors_showcase_screen(ctx);
                        }),
                );
            },
            460.0,
            780.0,
        )
        .edge_to_edge(false),
    );
}

fn widgets_demo(ctx: &mut SetupContext) {
    let value = ctx.create_signal(30usize);
    let alignment = ctx.create_signal(4usize);
    let checked = ctx.create_signal(false);
    let toggle_events = ctx.create_signal(0usize);
    let color_scheme = ctx.use_context(&COLOR_SCHEME);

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
            .modifier(Modifier::new().paddings(EdgeInsets::all(16)))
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

fn themed_settings_screen(ctx: &mut SetupContext) {
    let preference = ctx
        .use_context(&THEME_PREFERENCE)
        .map(|s| s.read())
        .unwrap_or_else(|| ctx.create_signal(ThemePreference::System));
    let color_scheme = ctx.use_context(&COLOR_SCHEME);

    let effective_scheme = {
        let preference = preference.clone();
        let color_scheme = color_scheme.clone();
        move || match preference.read() {
            ThemePreference::Light => ColorScheme::Light,
            ThemePreference::Dark => ColorScheme::Dark,
            ThemePreference::System => color_scheme
                .as_ref()
                .map(Signal::read)
                .unwrap_or(ColorScheme::Light),
        }
    };

    let theme_signal = {
        let effective_scheme = effective_scheme.clone();
        move || match effective_scheme() {
            ColorScheme::Light => brand_light_theme(),
            ColorScheme::Dark => brand_dark_theme(),
        }
    };

    ctx.child(ThemeProvider::new(theme_signal, move |ctx| {
        let theme = use_theme(ctx).expect("settings theme");
        let name_editor = TextEditor::new(ctx, "Alex Rivera");
        let saved_name = ctx.create_signal("Alex Rivera".to_string());
        let nested_count = ctx.create_signal(0usize);

        let bg_theme = theme.clone();
        let pad_theme = theme.clone();
        let gap_theme = theme.clone();

        ScrollView::new(ScrollDirection::Vertical, move |_| {
            Flex::new(move || FlexProps {
                direction: FlexDirection::Column,
                align_items: AlignItems::Stretch,
                gap: FlexUnit::Absolute(gap_theme.read().spacing.md),
                ..Default::default()
            })
            .modifier(Modifier::new().paddings(move || EdgeInsets::all(pad_theme.read().spacing.md)))
            .surface_style(move || SurfaceStyle {
                background: Some(bg_theme.read().colors.background),
                ..Default::default()
            })
            .with_child({
                let preference = preference.clone();
                let effective_scheme = effective_scheme.clone();
                move |_| {
                    move |ctx: &mut SetupContext| {
                        let theme = use_theme(ctx).expect("header theme");
                        let gap_t = theme.clone();
                        ctx.child(
                            Flex::new(move || FlexProps {
                                direction: FlexDirection::Column,
                                align_items: AlignItems::Stretch,
                                gap: FlexUnit::Absolute(gap_t.read().spacing.xs),
                                ..Default::default()
                            })
                            .with_child(|_| themed_heading("Settings"))
                            .with_child(move |_| {
                                let preference = preference.clone();
                                let effective_scheme = effective_scheme.clone();
                                themed_body(move || {
                                    let scheme_name = match effective_scheme() {
                                        ColorScheme::Light => "Light",
                                        ColorScheme::Dark => "Dark",
                                    };
                                    format!(
                                        "Palette: {} (effective: {scheme_name})",
                                        preference.read().label()
                                    )
                                })
                            }),
                        );
                    }
                }
            })
            .with_child({
                let preference = preference.clone();
                move |_| {
                    themed_card(move |ctx| {
                        let theme = use_theme(ctx).expect("appearance card theme");
                        let row_gap = theme.clone();
                        Flex::new(move || FlexProps {
                            direction: FlexDirection::Column,
                            align_items: AlignItems::Stretch,
                            gap: FlexUnit::Absolute(row_gap.read().spacing.sm),
                            ..Default::default()
                        })
                        .with_child(|_| themed_card_title("Appearance"))
                        .with_child(|_| {
                            themed_body(
                                "Switch palettes in place without losing text input focus.",
                            )
                        })
                        .with_child(move |_| {
                            move |ctx: &mut SetupContext| {
                                let theme = use_theme(ctx).expect("selector row theme");
                                let gap_t = theme.clone();
                                let mut row = Flex::new(move || FlexProps {
                                    direction: FlexDirection::Row,
                                    align_items: AlignItems::Center,
                                    gap: FlexUnit::Absolute(gap_t.read().spacing.sm),
                                    ..Default::default()
                                });
                                for option in ThemePreference::ALL {
                                    let preference = preference.clone();
                                    row = row.with_child(move |_| palette_choice(option, preference));
                                }
                                ctx.child(row);
                            }
                        })
                    })
                }
            })
            .with_child({
                let name_editor = name_editor.clone();
                let saved_name = saved_name.clone();
                move |_| {
                    themed_card(move |ctx| {
                        let theme = use_theme(ctx).expect("profile card theme");
                        let gap_t = theme.clone();
                        let save_editor = name_editor.clone();
                        let save_target = saved_name.clone();
                        Flex::new(move || FlexProps {
                            direction: FlexDirection::Column,
                            align_items: AlignItems::Stretch,
                            gap: FlexUnit::Absolute(gap_t.read().spacing.sm),
                            ..Default::default()
                        })
                        .with_child(|_| themed_card_title("Profile"))
                        .with_child(|_| {
                            themed_body(
                                "Display name (native TextInput keeps focus across palette changes):",
                            )
                        })
                        .with_child(move |_| {
                            move |ctx: &mut SetupContext| {
                                let theme = use_theme(ctx).expect("input wrapper theme");
                                ctx.child(
                                    Flex::new(
                                        FlexProps {
                                            direction: FlexDirection::Column,
                                            align_items: AlignItems::Stretch,
                                            ..Default::default()
                                        }
                                        .into_signal(),
                                    )
                                    .modifier(
                                        Modifier::new().paddings(EdgeInsets::symmetric(4, 8)),
                                    )
                                    .surface_style(move || {
                                        let t = theme.read();
                                        SurfaceStyle {
                                            background: Some(t.colors.background),
                                            corner_radius: 8.0,
                                            border: Some((1.0, t.colors.outline)),
                                            opacity: 1.0,
                                        }
                                    })
                                    .with_child(move |_| {
                                        TextInput::new(name_editor)
                                            .placeholder("Enter display name")
                                            .modifier(Modifier::new().height(36usize))
                                    }),
                                );
                            }
                        })
                        .with_child(move |_| {
                            let save_editor = save_editor.clone();
                            let reset_editor = save_editor.clone();
                            let save_target = save_target.clone();
                            let reset_target = save_target.clone();
                            Flex::new(
                                FlexProps {
                                    direction: FlexDirection::Row,
                                    align_items: AlignItems::Center,
                                    gap: FlexUnit::Absolute(10),
                                    ..Default::default()
                                }
                                .into_signal(),
                            )
                            .with_child(move |_| {
                                Button::new("Save profile", move || {
                                    let text = save_editor.text();
                                    let trimmed = text.trim();
                                    save_target.update(if trimmed.is_empty() {
                                        "(empty)".to_string()
                                    } else {
                                        trimmed.to_string()
                                    });
                                })
                                .role(ButtonRole::Primary)
                            })
                            .with_child(|_| {
                                Button::new("Disabled", || {})
                                    .role(ButtonRole::Primary)
                                    .enabled(false)
                            })
                            .with_child(move |_| {
                                Button::new("Clear", move || {
                                    reset_editor.set_text("");
                                    reset_target.update("(empty)".to_string());
                                })
                                .role(ButtonRole::Destructive)
                            })
                        })
                        .with_child(move |_| {
                            // Plain Label inherits body typography and text_primary from ThemeProvider.
                            Label::new(move || format!("Saved: {}", saved_name.read()))
                        })
                    })
                }
            })
            .with_child(move |_| {
                // Nested ThemeProvider deriving from the outer theme: overrides
                // only `colors.accent`, while background, surface, text, and
                // spacing stay reactive to the outer Light/Dark palette.
                move |ctx: &mut SetupContext| {
                    let outer = use_theme(ctx).expect("outer theme for nested override");
                    ctx.child(ThemeProvider::new(
                        move || {
                            let mut t = outer.read();
                            t.colors.accent = Color::rgba(0.85, 0.36, 0.18, 1.0);
                            t
                        },
                        move |_| {
                            themed_card(move |ctx| {
                                let theme = use_theme(ctx).expect("nested card theme");
                                let gap_t = theme.clone();
                                let count_action = nested_count.clone();
                                Flex::new(move || FlexProps {
                                    direction: FlexDirection::Column,
                                    align_items: AlignItems::Stretch,
                                    gap: FlexUnit::Absolute(gap_t.read().spacing.sm),
                                    ..Default::default()
                                })
                                .with_child(|_| themed_card_title("Nested Accent Override"))
                                .with_child(|_| {
                                    themed_body(
                                        "Overrides only accent; surface and text still follow the outer palette.",
                                    )
                                })
                                .with_child(move |_| {
                                    // Native ButtonRole::Primary inherits the nested ThemeProvider's accent.
                                    Button::new("Trigger nested action", move || {
                                        count_action.update(count_action.read() + 1);
                                    })
                                    .role(ButtonRole::Primary)
                                })
                                .with_child(move |_| {
                                    themed_body(move || {
                                        format!("Nested action taps: {}", nested_count.read())
                                    })
                                })
                            })
                        },
                    ));
                }
            })
        })
    }));
}

/// Opts into the theme's heading typography while inheriting `colors.text_primary`.
fn themed_heading(text: impl Signal<Value = String> + 'static) -> impl Component + 'static {
    move |ctx: &mut SetupContext| {
        let theme = use_theme(ctx).expect("themed_heading requires ThemeProvider");
        let size_t = theme.clone();
        let weight_t = theme;
        ctx.child(
            Label::new(text)
                .font_size(move || size_t.read().typography.heading.font_size)
                .font_weight(move || weight_t.read().typography.heading.font_weight),
        );
    }
}

/// Overrides size and weight while inheriting `colors.text_primary`.
fn themed_card_title(text: impl Signal<Value = String> + 'static) -> impl Component + 'static {
    move |ctx: &mut SetupContext| {
        let theme = use_theme(ctx).expect("themed_card_title requires ThemeProvider");
        ctx.child(
            Label::new(text)
                .font_size(move || theme.read().typography.body.font_size + 2.0)
                .font_weight(FontWeight::Semibold.into_signal()),
        );
    }
}

/// Single-property override: sets secondary text color while inheriting body typography.
fn themed_body(text: impl Signal<Value = String> + 'static) -> impl Component + 'static {
    move |ctx: &mut SetupContext| {
        let theme = use_theme(ctx).expect("themed_body requires ThemeProvider");
        ctx.child(Label::new(text).color(move || theme.read().colors.text_secondary));
    }
}

fn themed_card<C: Component + 'static>(
    content: impl FnOnce(&mut SetupContext) -> C + 'static,
) -> impl Component + 'static {
    move |ctx: &mut SetupContext| {
        let theme = use_theme(ctx).expect("themed_card requires ThemeProvider");
        let pad_t = theme.clone();
        let surface_t = theme;
        ctx.child(
            Flex::new(
                FlexProps {
                    direction: FlexDirection::Column,
                    align_items: AlignItems::Stretch,
                    ..Default::default()
                }
                .into_signal(),
            )
            .modifier(Modifier::new().paddings(move || EdgeInsets::all(pad_t.read().spacing.md)))
            .surface_style(move || surface_t.read().surface_style())
            .with_child(move |_| {
                move |ctx: &mut SetupContext| {
                    let child = content(ctx);
                    ctx.child(child);
                }
            }),
        );
    }
}

fn palette_choice(
    option: ThemePreference,
    preference: StoredSignal<ThemePreference>,
) -> impl Component + 'static {
    move |ctx: &mut SetupContext| {
        let theme = use_theme(ctx).expect("palette_choice requires ThemeProvider");
        let surface_t = theme.clone();
        let pad_t = theme.clone();
        let size_t = theme.clone();
        let color_t = theme;
        let pref_surface = preference.clone();
        let pref_text = preference.clone();
        let pref_click = preference;

        ctx.child(Pressable::new(
            move |_| {
                Flex::new(
                    FlexProps {
                        direction: FlexDirection::Row,
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        ..Default::default()
                    }
                    .into_signal(),
                )
                .modifier(Modifier::new().paddings(move || {
                    let s = pad_t.read().spacing;
                    EdgeInsets::symmetric(s.xs + 4, s.md)
                }))
                .surface_style(move || {
                    let t = surface_t.read();
                    let selected = pref_surface.read() == option;
                    SurfaceStyle {
                        background: Some(if selected {
                            t.colors.accent
                        } else {
                            t.colors.background
                        }),
                        corner_radius: t.corner_radius * 0.65,
                        border: Some((
                            1.0,
                            if selected {
                                t.colors.accent
                            } else {
                                t.colors.outline
                            },
                        )),
                        opacity: 1.0,
                    }
                })
                .with_child(move |_| {
                    Label::new(option.label())
                        .font_size(move || size_t.read().typography.body.font_size)
                        .font_weight(FontWeight::Medium.into_signal())
                        .color(move || {
                            if pref_text.read() == option {
                                Color::rgba(1.0, 1.0, 1.0, 1.0)
                            } else {
                                color_t.read().colors.text_primary
                            }
                        })
                })
            },
            move || pref_click.update(option),
        ));
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum TintChoice {
    Accent,
    Coral,
    Original,
}

impl TintChoice {
    fn next(self) -> Self {
        match self {
            Self::Accent => Self::Coral,
            Self::Coral => Self::Original,
            Self::Original => Self::Accent,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Accent => "Theme Accent",
            Self::Coral => "Coral",
            Self::Original => "Original (None)",
        }
    }
}

fn vectors_showcase_screen(ctx: &mut SetupContext) {
    let preference = ctx
        .use_context(&THEME_PREFERENCE)
        .map(|s| s.read())
        .unwrap_or_else(|| ctx.create_signal(ThemePreference::System));
    let color_scheme = ctx.use_context(&COLOR_SCHEME);

    let effective_scheme = {
        let preference = preference.clone();
        let color_scheme = color_scheme.clone();
        move || match preference.read() {
            ThemePreference::Light => ColorScheme::Light,
            ThemePreference::Dark => ColorScheme::Dark,
            ThemePreference::System => color_scheme
                .as_ref()
                .map(Signal::read)
                .unwrap_or(ColorScheme::Light),
        }
    };

    let theme_signal = {
        let effective_scheme = effective_scheme.clone();
        move || match effective_scheme() {
            ColorScheme::Light => brand_light_theme(),
            ColorScheme::Dark => brand_dark_theme(),
        }
    };

    ctx.child(ThemeProvider::new(theme_signal, move |ctx| {
        let theme = use_theme(ctx).expect("vectors theme");
        let starred = ctx.create_signal(true);
        let tint_choice = ctx.create_signal(TintChoice::Accent);

        let bg_theme = theme.clone();
        let pad_theme = theme.clone();
        let gap_theme = theme.clone();

        ScrollView::new(ScrollDirection::Vertical, move |_| {
            Flex::new(move || FlexProps {
                direction: FlexDirection::Column,
                align_items: AlignItems::Stretch,
                gap: FlexUnit::Absolute(gap_theme.read().spacing.md),
                ..Default::default()
            })
            .modifier(Modifier::new().paddings(move || EdgeInsets::all(pad_theme.read().spacing.md)))
            .surface_style(move || SurfaceStyle {
                background: Some(bg_theme.read().colors.background),
                ..Default::default()
            })
            .with_child({
                let preference = preference.clone();
                move |_| {
                    move |ctx: &mut SetupContext| {
                        let theme = use_theme(ctx).expect("vectors header theme");
                        let gap_t = theme.clone();
                        let row_gap = theme;
                        ctx.child(
                            Flex::new(move || FlexProps {
                                direction: FlexDirection::Column,
                                align_items: AlignItems::Stretch,
                                gap: FlexUnit::Absolute(gap_t.read().spacing.xs),
                                ..Default::default()
                            })
                            .with_child(|_| themed_heading("Native Vector Resources"))
                            .with_child(|_| {
                                themed_body(
                                    "Bundled SVGs rendered natively across AppKit, UIKit, Android, GTK 4, and WinUI 3.",
                                )
                            })
                            .with_child(move |_| {
                                let mut row = Flex::new(move || FlexProps {
                                    direction: FlexDirection::Row,
                                    align_items: AlignItems::Center,
                                    gap: FlexUnit::Absolute(row_gap.read().spacing.sm),
                                    ..Default::default()
                                });
                                for option in ThemePreference::ALL {
                                    let preference = preference.clone();
                                    row = row.with_child(move |_| palette_choice(option, preference));
                                }
                                row
                            }),
                        );
                    }
                }
            })
            .with_child({
                let tint_choice = tint_choice.clone();
                move |_| {
                    themed_card(move |ctx| {
                        let theme = use_theme(ctx).expect("scaling card theme");
                        let col_gap = theme.clone();
                        let row_gap = theme.clone();
                        let tint_sig = tint_choice.clone();
                        let tint_btn = tint_choice.clone();
                        let tint_label = tint_choice;

                        let make_tint = move |t: std::rc::Rc<dyn Signal<Value = Theme>>,
                                              c: StoredSignal<TintChoice>| {
                            move || match c.read() {
                                TintChoice::Accent => Some(t.read().colors.accent),
                                TintChoice::Coral => Some(Color::rgba(0.90, 0.34, 0.24, 1.0)),
                                TintChoice::Original => None,
                            }
                        };

                        let tint_24 = make_tint(theme.clone(), tint_sig.clone());
                        let tint_48 = make_tint(theme.clone(), tint_sig.clone());
                        let tint_84 = make_tint(theme, tint_sig);

                        Flex::new(move || FlexProps {
                            direction: FlexDirection::Column,
                            align_items: AlignItems::Stretch,
                            gap: FlexUnit::Absolute(col_gap.read().spacing.sm),
                            ..Default::default()
                        })
                        .with_child(|_| themed_card_title("Crisp Scaling & Theme Tint"))
                        .with_child(move |_| {
                            themed_body(move || {
                                format!(
                                    "settings.svg at 24px, 48px, 84px · Tint: {}",
                                    tint_label.read().label()
                                )
                            })
                        })
                        .with_child(move |_| {
                            Flex::new(move || FlexProps {
                                direction: FlexDirection::Row,
                                align_items: AlignItems::Center,
                                gap: FlexUnit::Absolute(row_gap.read().spacing.md),
                                ..Default::default()
                            })
                            .with_child(move |_| {
                                Image::vector(assets::icons::SETTINGS, Some("Settings 24px"))
                                    .tint(tint_24)
                                    .modifier(Modifier::new().sized(24usize, 24usize))
                            })
                            .with_child(move |_| {
                                Image::vector(assets::icons::SETTINGS, Some("Settings 48px"))
                                    .tint(tint_48)
                                    .modifier(Modifier::new().sized(48usize, 48usize))
                            })
                            .with_child(move |_| {
                                Image::vector(assets::icons::SETTINGS, Some("Settings 84px"))
                                    .tint(tint_84)
                                    .modifier(Modifier::new().sized(84usize, 84usize))
                            })
                        })
                        .with_child(move |_| {
                            Button::new("Cycle tint", move || {
                                tint_btn.update(tint_btn.read().next());
                            })
                            .role(ButtonRole::Primary)
                        })
                    })
                }
            })
            .with_child({
                let starred = starred.clone();
                move |_| {
                    themed_card(move |ctx| {
                        let theme = use_theme(ctx).expect("reactive star card theme");
                        let col_gap = theme.clone();
                        let row_gap = theme.clone();
                        let star_asset = starred.clone();
                        let star_tint = starred.clone();
                        let star_btn = starred.clone();
                        let star_text = starred;

                        Flex::new(move || FlexProps {
                            direction: FlexDirection::Column,
                            align_items: AlignItems::Stretch,
                            gap: FlexUnit::Absolute(col_gap.read().spacing.sm),
                            ..Default::default()
                        })
                        .with_child(|_| themed_card_title("Reactive Icon Switching"))
                        .with_child(move |_| {
                            Flex::new(move || FlexProps {
                                direction: FlexDirection::Row,
                                align_items: AlignItems::Center,
                                gap: FlexUnit::Absolute(row_gap.read().spacing.md),
                                ..Default::default()
                            })
                            .with_child(move |_| {
                                Image::vector(
                                    move || {
                                        if star_asset.read() {
                                            assets::icons::STAR_FILLED
                                        } else {
                                            assets::icons::STAR
                                        }
                                    },
                                    Some("Favorite"),
                                )
                                .tint(move || {
                                    if star_tint.read() {
                                        Some(Color::rgba(0.95, 0.68, 0.08, 1.0))
                                    } else {
                                        Some(theme.read().colors.text_secondary)
                                    }
                                })
                                .modifier(Modifier::new().sized(40usize, 40usize))
                            })
                            .with_child(move |_| {
                                Button::new(
                                    move || {
                                        if star_text.read() {
                                            "Unstar".to_string()
                                        } else {
                                            "Star".to_string()
                                        }
                                    },
                                    move || star_btn.update(!star_btn.read()),
                                )
                            })
                        })
                    })
                }
            })
            .with_child(move |_| {
                themed_card(move |ctx| {
                    let theme = use_theme(ctx).expect("multicolor card theme");
                    let col_gap = theme.clone();
                    let row_gap = theme;

                    Flex::new(move || FlexProps {
                        direction: FlexDirection::Column,
                        align_items: AlignItems::Stretch,
                        gap: FlexUnit::Absolute(col_gap.read().spacing.sm),
                        ..Default::default()
                    })
                    .with_child(|_| themed_card_title("Multi-Color & Dark Variant"))
                    .with_child(|_| {
                        themed_body(
                            "Original multi-color vector (no tint) beside a default/ + night/ sky badge.",
                        )
                    })
                    .with_child(move |_| {
                        Flex::new(move || FlexProps {
                            direction: FlexDirection::Row,
                            align_items: AlignItems::Center,
                            gap: FlexUnit::Absolute(row_gap.read().spacing.lg),
                            ..Default::default()
                        })
                        .with_child(|_| {
                            Image::vector(
                                assets::illustrations::BADGE_PRISM,
                                Some("Multi-color prism badge"),
                            )
                            .modifier(Modifier::new().sized(72usize, 72usize))
                        })
                        .with_child(|_| {
                            Image::vector(
                                assets::illustrations::SKY_BADGE,
                                Some("Day and night sky badge"),
                            )
                            .modifier(Modifier::new().sized(72usize, 72usize))
                        })
                    })
                })
            })
        })
    }));
}
