use crate::widgets::{Color, FontWeight, SurfaceStyle};
use reactive_core::{BoxedComponent, Component, ContextKey, SetupContext, Signal};
use std::rc::Rc;

/// Semantic color roles supplied by a [`Theme`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThemeColors {
    /// Primary screen or page background.
    pub background: Color,
    /// Card, panel, or elevated container surface.
    pub surface: Color,
    /// Primary foreground text.
    pub text_primary: Color,
    /// Secondary or muted foreground text.
    pub text_secondary: Color,
    /// Brand or primary-action accent color.
    pub accent: Color,
    /// Border, divider, or card outline color.
    pub outline: Color,
}

impl Default for ThemeColors {
    fn default() -> Self {
        Self {
            background: Color::Background,
            surface: Color::SecondaryBackground,
            text_primary: Color::Label,
            text_secondary: Color::SecondaryLabel,
            accent: Color::Accent,
            outline: Color::Separator,
        }
    }
}

/// Text style token (logical point size and weight).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextStyle {
    pub font_size: f64,
    pub font_weight: FontWeight,
}

/// Typography roles supplied by a [`Theme`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThemeTypography {
    pub body: TextStyle,
    pub heading: TextStyle,
}

impl Default for ThemeTypography {
    fn default() -> Self {
        Self {
            body: TextStyle {
                font_size: 14.0,
                font_weight: FontWeight::Regular,
            },
            heading: TextStyle {
                font_size: 20.0,
                font_weight: FontWeight::Bold,
            },
        }
    }
}

/// Spacing scale in logical pixels, matching `EdgeInsets` and `FlexUnit::Absolute`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ThemeSpacing {
    pub xs: usize,
    pub sm: usize,
    pub md: usize,
    pub lg: usize,
}

impl Default for ThemeSpacing {
    fn default() -> Self {
        Self {
            xs: 4,
            sm: 8,
            md: 16,
            lg: 24,
        }
    }
}

/// Complete visual theme supplied by a [`ThemeProvider`].
///
/// [`Theme::default()`] uses platform semantic colors so an uncustomized theme
/// adapts automatically to the host's light and dark appearance.
#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub colors: ThemeColors,
    pub typography: ThemeTypography,
    pub spacing: ThemeSpacing,
    pub corner_radius: f32,
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            colors: ThemeColors::default(),
            typography: ThemeTypography::default(),
            spacing: ThemeSpacing::default(),
            corner_radius: 12.0,
        }
    }
}

impl Theme {
    /// Builds a card/panel [`SurfaceStyle`] using `colors.surface`,
    /// `corner_radius`, and a 1px `colors.outline` border.
    pub fn surface_style(&self) -> SurfaceStyle {
        SurfaceStyle {
            background: Some(self.colors.surface),
            corner_radius: self.corner_radius,
            border: Some((1.0, self.colors.outline)),
            opacity: 1.0,
        }
    }
}

/// Context key holding the nearest [`ThemeProvider`]'s reactive [`Theme`].
pub static THEME: ContextKey<Theme> = ContextKey::new();

/// Reads the nearest enclosing [`ThemeProvider`]'s theme signal, if any.
pub fn use_theme(ctx: &SetupContext) -> Option<Rc<dyn Signal<Value = Theme>>> {
    ctx.use_context(&THEME)
}

/// Logical component that installs a reactive [`Theme`] for its subtree.
///
/// `ThemeProvider` adds no native view. It installs the theme signal via
/// [`SetupContext::set_context`] before building its child, so descendants read
/// it with [`use_theme`] or `ctx.use_context(&THEME)` and inherit cleanup and
/// nested-scope rules from the component tree.
pub struct ThemeProvider {
    theme: Box<dyn Signal<Value = Theme>>,
    child: Box<dyn FnOnce(&mut SetupContext) -> BoxedComponent>,
}

impl ThemeProvider {
    pub fn new<C: Component + 'static>(
        theme: impl Signal<Value = Theme> + 'static,
        child: impl FnOnce(&mut SetupContext) -> C + 'static,
    ) -> Self {
        Self {
            theme: Box::new(theme),
            child: Box::new(move |ctx| Box::new(child(ctx))),
        }
    }
}

impl Component for ThemeProvider {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        ctx.set_context(&THEME, self.theme);
        let mut child_ctx = ctx.new_child();
        let child = (self.child)(&mut child_ctx);
        child.setup(&mut child_ctx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mock::{
        MockButton, MockFlex, MockLabel, MockList, MockPlatform, MockWindow, TestHarness,
    };
    use crate::widgets::{
        Button, COLOR_SCHEME, ColorScheme, Flex, FlexDirection, FlexProps, Label, List,
        ListOrientation, NavStack, NavigationStack, Window,
    };
    use reactive_core::{IntoSignal, Show, StoredSignal};
    use std::cell::{Cell, RefCell};

    fn light_brand_theme() -> Theme {
        Theme {
            colors: ThemeColors {
                background: Color::rgba(0.97, 0.98, 0.99, 1.0),
                surface: Color::rgba(1.0, 1.0, 1.0, 1.0),
                text_primary: Color::rgba(0.08, 0.11, 0.16, 1.0),
                text_secondary: Color::rgba(0.36, 0.42, 0.50, 1.0),
                accent: Color::rgba(0.11, 0.42, 0.88, 1.0),
                outline: Color::rgba(0.84, 0.87, 0.92, 1.0),
            },
            corner_radius: 14.0,
            ..Theme::default()
        }
    }

    fn dark_brand_theme() -> Theme {
        Theme {
            colors: ThemeColors {
                background: Color::rgba(0.07, 0.09, 0.13, 1.0),
                surface: Color::rgba(0.12, 0.15, 0.21, 1.0),
                text_primary: Color::rgba(0.94, 0.96, 0.99, 1.0),
                text_secondary: Color::rgba(0.64, 0.70, 0.78, 1.0),
                accent: Color::rgba(0.38, 0.67, 1.0, 1.0),
                outline: Color::rgba(0.24, 0.29, 0.37, 1.0),
            },
            corner_radius: 14.0,
            ..Theme::default()
        }
    }

    fn col() -> MockFlex {
        MockFlex::new(
            FlexProps {
                direction: FlexDirection::Column,
                ..Default::default()
            }
            .into_signal(),
        )
    }

    #[test]
    fn no_provider_returns_none() {
        let seen = Rc::new(Cell::new(true));
        let seen_in = Rc::clone(&seen);
        let _harness = TestHarness::new(move |ctx| {
            seen_in.set(use_theme(ctx).is_some());
        });
        assert!(!seen.get());
    }

    #[test]
    fn closest_provider_wins_and_nested_override_inherits_live_outer_updates() {
        let outer_setup_count = Rc::new(Cell::new(0usize));
        let inner_setup_count = Rc::new(Cell::new(0usize));
        let palette = Rc::new(RefCell::new(None::<StoredSignal<Theme>>));
        let override_accent = Color::rgba(0.85, 0.25, 0.30, 1.0);

        let outer_setup = Rc::clone(&outer_setup_count);
        let inner_setup = Rc::clone(&inner_setup_count);
        let palette_slot = Rc::clone(&palette);

        let harness = TestHarness::new(move |ctx| {
            let theme = ctx.create_signal(light_brand_theme());
            *palette_slot.borrow_mut() = Some(theme.clone());

            ctx.child(ThemeProvider::new(theme, move |ctx| {
                outer_setup.set(outer_setup.get() + 1);
                let outer = use_theme(ctx).expect("outer theme");
                let sibling_theme = Rc::clone(&outer);
                let derived_outer = Rc::clone(&outer);
                let inner_setup = Rc::clone(&inner_setup);

                col()
                    .with_child(move |_| {
                        MockLabel::new(move || {
                            let t = sibling_theme.read();
                            format!(
                                "outer:{:?}:{:?}",
                                t.colors.background.rgba8(),
                                t.colors.accent.rgba8()
                            )
                        })
                    })
                    .with_child(move |_| {
                        ThemeProvider::new(
                            move || {
                                let mut t = derived_outer.read();
                                t.colors.accent = override_accent;
                                t
                            },
                            move |ctx| {
                                inner_setup.set(inner_setup.get() + 1);
                                let inner = use_theme(ctx).expect("inner theme");
                                MockLabel::new(move || {
                                    let t = inner.read();
                                    format!(
                                        "inner:{:?}:{:?}",
                                        t.colors.background.rgba8(),
                                        t.colors.accent.rgba8()
                                    )
                                })
                            },
                        )
                    })
            }));
        });

        let light = light_brand_theme();
        let dark = dark_brand_theme();

        assert_eq!(outer_setup_count.get(), 1);
        assert_eq!(inner_setup_count.get(), 1);
        assert!(harness.has_label(&format!(
            "outer:{:?}:{:?}",
            light.colors.background.rgba8(),
            light.colors.accent.rgba8()
        )));
        assert!(harness.has_label(&format!(
            "inner:{:?}:{:?}",
            light.colors.background.rgba8(),
            override_accent.rgba8()
        )));

        palette.borrow().as_ref().unwrap().update(dark.clone());
        harness.tick();

        // Child factories must not re-run when the palette changes.
        assert_eq!(outer_setup_count.get(), 1);
        assert_eq!(inner_setup_count.get(), 1);
        assert!(harness.has_label(&format!(
            "outer:{:?}:{:?}",
            dark.colors.background.rgba8(),
            dark.colors.accent.rgba8()
        )));
        assert!(harness.has_label(&format!(
            "inner:{:?}:{:?}",
            dark.colors.background.rgba8(),
            override_accent.rgba8()
        )));
    }

    #[test]
    fn provider_disposal_cleans_up_child_effects() {
        let visible_slot = Rc::new(RefCell::new(None::<StoredSignal<bool>>));
        let theme_slot = Rc::new(RefCell::new(None::<StoredSignal<Theme>>));
        let effect_runs = Rc::new(Cell::new(0usize));
        let cleaned_up = Rc::new(Cell::new(false));

        let visible_ref = Rc::clone(&visible_slot);
        let theme_ref = Rc::clone(&theme_slot);
        let runs_ref = Rc::clone(&effect_runs);
        let cleaned_ref = Rc::clone(&cleaned_up);

        let harness = TestHarness::new(move |ctx| {
            let visible = ctx.create_signal(true);
            let theme = ctx.create_signal(light_brand_theme());
            *visible_ref.borrow_mut() = Some(visible.clone());
            *theme_ref.borrow_mut() = Some(theme.clone());

            ctx.child(Show::new(
                move || visible.read(),
                move || {
                    let theme = theme.clone();
                    let runs = Rc::clone(&runs_ref);
                    let cleaned = Rc::clone(&cleaned_ref);
                    Box::new(ThemeProvider::new(theme, move |ctx| {
                        let t = use_theme(ctx).expect("theme inside show");
                        ctx.create_effect(move |_, _| {
                            let _ = t.read();
                            runs.set(runs.get() + 1);
                        });
                        ctx.on_cleanup(move || cleaned.set(true));
                    }))
                },
                || Box::new(()),
            ));
        });

        assert_eq!(effect_runs.get(), 1);
        assert!(!cleaned_up.get());

        theme_slot
            .borrow()
            .as_ref()
            .unwrap()
            .update(dark_brand_theme());
        harness.tick();
        assert_eq!(effect_runs.get(), 2);

        visible_slot.borrow().as_ref().unwrap().update(false);
        harness.tick();
        assert!(cleaned_up.get());

        // Subsequent theme updates must not trigger disposed child effects.
        theme_slot
            .borrow()
            .as_ref()
            .unwrap()
            .update(light_brand_theme());
        harness.tick();
        assert_eq!(effect_runs.get(), 2);
    }

    #[test]
    fn navigation_screen_and_recycled_list_row_inherit_theme() {
        let theme_slot = Rc::new(RefCell::new(None::<StoredSignal<Theme>>));
        let items_slot = Rc::new(RefCell::new(None::<StoredSignal<Vec<String>>>));
        let theme_ref = Rc::clone(&theme_slot);
        let items_ref = Rc::clone(&items_slot);

        let harness = TestHarness::new(move |ctx| {
            let theme = ctx.create_signal(light_brand_theme());
            let items = ctx.create_signal(vec!["Alpha".to_string(), "Beta".to_string()]);
            *theme_ref.borrow_mut() = Some(theme.clone());
            *items_ref.borrow_mut() = Some(items.clone());

            ctx.child(MockWindow::new(
                "Hosted",
                move |ctx: &mut SetupContext| {
                    let theme = theme.clone();
                    let items = items.clone();
                    ctx.child(ThemeProvider::new(theme, move |ctx| {
                        let nav = NavStack::new(ctx, "list");
                        NavigationStack::<MockPlatform, _>::new(nav.clone(), move |route| {
                            let nav = nav.clone();
                            let items = items.clone();
                            match *route {
                                "list" => Box::new(move |ctx: &mut SetupContext| {
                                    ctx.child(
                                        col()
                                            .with_child(move |_| {
                                                MockButton::new("Detail", move || {
                                                    nav.push("detail")
                                                })
                                            })
                                            .with_child(move |_| {
                                                MockList::new(items, move |item| {
                                                    move |ctx: &mut SetupContext| {
                                                        let t = use_theme(ctx)
                                                            .expect("list row inherits theme");
                                                        ctx.child(MockLabel::new(move || {
                                                            format!(
                                                                "row:{}:{:?}",
                                                                item.read(),
                                                                t.read().colors.accent.rgba8()
                                                            )
                                                        }));
                                                    }
                                                })
                                                .orientation(ListOrientation::Vertical)
                                            }),
                                    );
                                }),
                                _ => Box::new(move |ctx: &mut SetupContext| {
                                    let t = use_theme(ctx).expect("detail route inherits theme");
                                    ctx.child(MockLabel::new(move || {
                                        format!("detail:{:?}", t.read().colors.accent.rgba8())
                                    }));
                                }),
                            }
                        })
                    }));
                },
                400.0,
                300.0,
            ));
        });

        let light_accent = light_brand_theme().colors.accent.rgba8();
        let dark_accent = dark_brand_theme().colors.accent.rgba8();

        assert!(harness.has_label(&format!("row:Alpha:{light_accent:?}")));
        assert!(harness.has_label(&format!("row:Beta:{light_accent:?}")));

        // Update theme and recycle/replace items.
        theme_slot
            .borrow()
            .as_ref()
            .unwrap()
            .update(dark_brand_theme());
        items_slot
            .borrow()
            .as_ref()
            .unwrap()
            .update(vec!["Gamma".to_string()]);
        harness.tick();

        assert!(harness.has_label(&format!("row:Gamma:{dark_accent:?}")));

        // Push a route and verify it inherits and reacts to theme updates.
        assert!(harness.tap_button("Detail"));
        assert!(harness.has_label(&format!("detail:{dark_accent:?}")));

        theme_slot
            .borrow()
            .as_ref()
            .unwrap()
            .update(light_brand_theme());
        harness.tick();
        assert!(harness.has_label(&format!("detail:{light_accent:?}")));
    }

    #[test]
    fn independent_windows_and_recreation_with_shared_preference() {
        #[derive(Clone, Copy, PartialEq, Eq)]
        enum Pref {
            System,
            Light,
            Dark,
        }

        let pref_slot = Rc::new(RefCell::new(None::<StoredSignal<Pref>>));
        let mounted_slot = Rc::new(RefCell::new(None::<StoredSignal<bool>>));
        let pref_ref = Rc::clone(&pref_slot);
        let mounted_ref = Rc::clone(&mounted_slot);

        let harness = TestHarness::new(move |ctx| {
            // App-level shared preference (survives window/activity recreation).
            let shared_pref = ctx.create_signal(Pref::System);
            let mounted = ctx.create_signal(true);
            *pref_ref.borrow_mut() = Some(shared_pref.clone());
            *mounted_ref.borrow_mut() = Some(mounted.clone());

            // Window 1: follows shared preference + host COLOR_SCHEME, and can be recreated.
            let pref_w1 = shared_pref.clone();
            ctx.child(Show::new(
                move || mounted.read(),
                move || {
                    let pref_w1 = pref_w1.clone();
                    Box::new(MockWindow::new(
                        "Primary",
                        move |ctx: &mut SetupContext| {
                            let scheme = ctx.use_context(&COLOR_SCHEME);
                            let pref = pref_w1.clone();
                            ctx.child(ThemeProvider::new(
                                move || match pref.read() {
                                    Pref::Light => light_brand_theme(),
                                    Pref::Dark => dark_brand_theme(),
                                    Pref::System => match scheme.as_ref().map(Signal::read) {
                                        Some(ColorScheme::Dark) => dark_brand_theme(),
                                        _ => light_brand_theme(),
                                    },
                                },
                                |ctx| {
                                    let t = use_theme(ctx).expect("window 1 theme");
                                    MockLabel::new(move || {
                                        format!("w1:{:?}", t.read().colors.background.rgba8())
                                    })
                                },
                            ));
                        },
                        300.0,
                        200.0,
                    ))
                },
                || Box::new(()),
            ));

            // Window 2: pinned to dark brand theme independently of Window 1.
            ctx.child(MockWindow::new(
                "Inspector",
                |ctx: &mut SetupContext| {
                    ctx.child(ThemeProvider::new(
                        dark_brand_theme().into_signal(),
                        |ctx| {
                            let t = use_theme(ctx).expect("window 2 theme");
                            MockLabel::new(move || {
                                format!("w2:{:?}", t.read().colors.background.rgba8())
                            })
                        },
                    ));
                },
                300.0,
                200.0,
            ));
        });

        let light_bg = light_brand_theme().colors.background.rgba8();
        let dark_bg = dark_brand_theme().colors.background.rgba8();

        // Initially host scheme is Light; Window 1 is Light while Window 2 is Dark.
        assert!(harness.has_label(&format!("w1:{light_bg:?}")));
        assert!(harness.has_label(&format!("w2:{dark_bg:?}")));

        // Host dark mode flips Window 1 when preference is System; Window 2 stays Dark.
        harness.set_color_scheme(ColorScheme::Dark);
        assert!(harness.has_label(&format!("w1:{dark_bg:?}")));
        assert!(harness.has_label(&format!("w2:{dark_bg:?}")));

        // Explicit Dark preference overrides host light mode.
        harness.set_color_scheme(ColorScheme::Light);
        pref_slot.borrow().as_ref().unwrap().update(Pref::Dark);
        harness.tick();
        assert!(harness.has_label(&format!("w1:{dark_bg:?}")));

        // Explicit Light preference overrides host dark mode.
        harness.set_color_scheme(ColorScheme::Dark);
        pref_slot.borrow().as_ref().unwrap().update(Pref::Light);
        harness.tick();
        assert!(harness.has_label(&format!("w1:{light_bg:?}")));
        assert!(harness.has_label(&format!("w2:{dark_bg:?}")));

        // Simulate Activity recreation / scene reconnection: teardown and remount Window 1.
        mounted_slot.borrow().as_ref().unwrap().update(false);
        harness.tick();
        assert!(!harness.has_label(&format!("w1:{light_bg:?}")));
        assert!(harness.has_label(&format!("w2:{dark_bg:?}")));

        mounted_slot.borrow().as_ref().unwrap().update(true);
        harness.tick();
        // Recreated Window 1 still reflects the shared Light preference.
        assert!(harness.has_label(&format!("w1:{light_bg:?}")));
        assert!(harness.has_label(&format!("w2:{dark_bg:?}")));
    }
}
