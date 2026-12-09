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

/// Returns a high-contrast foreground color (dark ink or white) for an accent
/// background by comparing WCAG contrast ratios against both candidates.
/// Semantic colors default to white to match native filled primary buttons.
#[allow(dead_code)]
pub(crate) fn contrasting_foreground(background: Color) -> Color {
    const DARK_INK: Color = Color::rgba(0.06, 0.08, 0.12, 1.0);
    const WHITE: Color = Color::rgba(1.0, 1.0, 1.0, 1.0);

    fn linear(c: f32) -> f32 {
        let c = c.clamp(0.0, 1.0);
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }

    fn relative_luminance(r: f32, g: f32, b: f32) -> f32 {
        0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
    }

    fn contrast_ratio(l1: f32, l2: f32) -> f32 {
        let (lighter, darker) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
        (lighter + 0.05) / (darker + 0.05)
    }

    match background {
        Color::Rgba { r, g, b, .. } => {
            let bg_lum = relative_luminance(r, g, b);
            let dark_lum = relative_luminance(0.06, 0.08, 0.12);
            let white_lum = 1.0;
            if contrast_ratio(bg_lum, dark_lum) >= contrast_ratio(bg_lum, white_lum) {
                DARK_INK
            } else {
                WHITE
            }
        }
        _ => WHITE,
    }
}

/// Adjusts an explicit sRGB color's RGB channels toward white (`delta > 0`) or
/// black (`delta < 0`) for hover/pressed states. Returns `None` for semantic
/// colors.
#[allow(dead_code)]
pub(crate) fn shade_color(color: Color, delta: f32) -> Option<Color> {
    let Color::Rgba { r, g, b, a } = color else {
        return None;
    };
    let adjust = |c: f32| {
        let c = c.clamp(0.0, 1.0);
        if delta >= 0.0 {
            c + (1.0 - c) * delta.min(1.0)
        } else {
            c * (1.0 + delta.max(-1.0))
        }
    };
    Some(Color::rgba(adjust(r), adjust(g), adjust(b), a))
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

    fn collect_views(
        root: &crate::mock::MockView,
        pred: &impl Fn(&crate::mock::MockNode) -> bool,
        out: &mut Vec<crate::mock::MockView>,
    ) {
        let node = root.borrow();
        if pred(&node) {
            out.push(root.clone());
        }
        let children: Vec<_> = node.children.iter().map(|(_, c)| c.clone()).collect();
        drop(node);
        for child in children {
            collect_views(&child, pred, out);
        }
    }

    fn find_by_kind_and_text(
        root: &crate::mock::MockView,
        kind: crate::mock::MockKind,
        text: &str,
    ) -> crate::mock::MockView {
        let mut found = Vec::new();
        collect_views(root, &|n| n.kind == kind && n.text == text, &mut found);
        assert_eq!(found.len(), 1, "expected 1 {kind:?} with text {text:?}");
        found.remove(0)
    }

    #[test]
    fn label_inherits_theme_defaults_and_respects_explicit_precedence() {
        use crate::mock::MockKind;

        let theme_slot = Rc::new(RefCell::new(None::<StoredSignal<Theme>>));
        let theme_ref = Rc::clone(&theme_slot);
        let custom_color = Color::rgba(0.80, 0.20, 0.15, 1.0);

        let harness = TestHarness::new(move |ctx| {
            let theme = ctx.create_signal(light_brand_theme());
            *theme_ref.borrow_mut() = Some(theme.clone());

            ctx.child(
                col()
                    .with_child(|_| MockLabel::new("unthemed"))
                    .with_child(move |_| {
                        ThemeProvider::new(theme, move |ctx| {
                            let t = use_theme(ctx).expect("theme");
                            let h_size = t.clone();
                            let h_weight = t.clone();
                            col()
                                .with_child(|_| MockLabel::new("body"))
                                .with_child(move |_| {
                                    MockLabel::new("heading")
                                        .font_size(move || {
                                            h_size.read().typography.heading.font_size
                                        })
                                        .font_weight(move || {
                                            h_weight.read().typography.heading.font_weight
                                        })
                                })
                                .with_child(move |_| {
                                    MockLabel::new("override_color")
                                        .color(custom_color.into_signal())
                                })
                        })
                    }),
            );
        });

        let root = harness.root();
        let light = light_brand_theme();

        // Providerless label retains native defaults (None).
        let unthemed = find_by_kind_and_text(&root, MockKind::Label, "unthemed");
        assert_eq!(unthemed.borrow().color, None);
        assert_eq!(unthemed.borrow().font_size, None);
        assert_eq!(unthemed.borrow().font_weight, None);

        // Plain label inherits body typography and primary text color.
        let body = find_by_kind_and_text(&root, MockKind::Label, "body");
        assert_eq!(body.borrow().color, Some(light.colors.text_primary));
        assert_eq!(
            body.borrow().font_size,
            Some(light.typography.body.font_size)
        );
        assert_eq!(
            body.borrow().font_weight,
            Some(light.typography.body.font_weight)
        );

        // Heading opt-in overrides size & weight, inherits primary color.
        let heading = find_by_kind_and_text(&root, MockKind::Label, "heading");
        assert_eq!(heading.borrow().color, Some(light.colors.text_primary));
        assert_eq!(
            heading.borrow().font_size,
            Some(light.typography.heading.font_size)
        );
        assert_eq!(
            heading.borrow().font_weight,
            Some(light.typography.heading.font_weight)
        );

        // Single-property override keeps explicit color, inherits body typography.
        let overridden = find_by_kind_and_text(&root, MockKind::Label, "override_color");
        assert_eq!(overridden.borrow().color, Some(custom_color));
        assert_eq!(
            overridden.borrow().font_size,
            Some(light.typography.body.font_size)
        );
        assert_eq!(
            overridden.borrow().font_weight,
            Some(light.typography.body.font_weight)
        );

        // Color-only theme update preserves widget identity and does not re-invalidate layout.
        let invalidations_before = body.borrow().layout_invalidations;
        let heading_invalidations_before = heading.borrow().layout_invalidations;
        let dark = dark_brand_theme();
        theme_slot.borrow().as_ref().unwrap().update(dark.clone());
        harness.tick();

        let body_after = find_by_kind_and_text(&root, MockKind::Label, "body");
        assert!(body == body_after, "color update must keep widget identity");
        assert_eq!(
            body_after.borrow().layout_invalidations,
            invalidations_before,
            "palette-only update must not re-invalidate layout when typography is unchanged"
        );
        assert_eq!(
            heading.borrow().layout_invalidations,
            heading_invalidations_before,
            "explicit typography projection must not re-invalidate layout on palette-only update"
        );
        assert_eq!(body_after.borrow().color, Some(dark.colors.text_primary));
        assert_eq!(overridden.borrow().color, Some(custom_color));
        assert_eq!(heading.borrow().color, Some(dark.colors.text_primary));

        // Font-size update keeps identity and triggers layout invalidation for wrapping text.
        let mut larger = dark.clone();
        larger.typography.body.font_size = 18.0;
        theme_slot.borrow().as_ref().unwrap().update(larger);
        harness.tick();

        let body_larger = find_by_kind_and_text(&root, MockKind::Label, "body");
        assert!(body == body_larger);
        assert_eq!(body_larger.borrow().font_size, Some(18.0));
        assert!(body_larger.borrow().layout_invalidations > invalidations_before);
    }

    #[test]
    fn button_primary_uses_theme_accent_and_explicit_accent_wins() {
        use crate::mock::MockKind;
        use crate::widgets::ButtonRole;

        let theme_slot = Rc::new(RefCell::new(None::<StoredSignal<Theme>>));
        let theme_ref = Rc::clone(&theme_slot);
        let custom_accent = Color::rgba(0.15, 0.65, 0.35, 1.0);

        let harness = TestHarness::new(move |ctx| {
            let theme = ctx.create_signal(light_brand_theme());
            *theme_ref.borrow_mut() = Some(theme.clone());

            ctx.child(
                col()
                    .with_child(|_| {
                        MockButton::new("unthemed_primary", || {}).role(ButtonRole::Primary)
                    })
                    .with_child(move |_| {
                        ThemeProvider::new(theme, move |_| {
                            col()
                                .with_child(|_| {
                                    MockButton::new("themed_primary", || {})
                                        .role(ButtonRole::Primary)
                                })
                                .with_child(move |_| {
                                    MockButton::new("override_after", || {})
                                        .role(ButtonRole::Primary)
                                        .accent(custom_accent.into_signal())
                                })
                                .with_child(move |_| {
                                    MockButton::new("override_before", || {})
                                        .accent(custom_accent.into_signal())
                                        .role(ButtonRole::Primary)
                                })
                                .with_child(move |_| {
                                    MockButton::new("destructive", || {})
                                        .role(ButtonRole::Destructive)
                                        .accent(custom_accent.into_signal())
                                })
                                .with_child(|_| MockButton::new("default_btn", || {}))
                        })
                    }),
            );
        });

        let root = harness.root();
        let light = light_brand_theme();
        let dark = dark_brand_theme();

        assert_eq!(
            find_by_kind_and_text(&root, MockKind::Button, "unthemed_primary")
                .borrow()
                .button_accent,
            None
        );
        let themed = find_by_kind_and_text(&root, MockKind::Button, "themed_primary");
        assert_eq!(themed.borrow().button_accent, Some(light.colors.accent));
        assert_eq!(
            find_by_kind_and_text(&root, MockKind::Button, "override_after")
                .borrow()
                .button_accent,
            Some(custom_accent)
        );
        assert_eq!(
            find_by_kind_and_text(&root, MockKind::Button, "override_before")
                .borrow()
                .button_accent,
            Some(custom_accent)
        );
        assert_eq!(
            find_by_kind_and_text(&root, MockKind::Button, "destructive")
                .borrow()
                .button_accent,
            None
        );
        assert_eq!(
            find_by_kind_and_text(&root, MockKind::Button, "default_btn")
                .borrow()
                .button_accent,
            None
        );

        // Live theme update updates themed primary button while explicit override stays pinned.
        theme_slot.borrow().as_ref().unwrap().update(dark.clone());
        harness.tick();

        let themed_after = find_by_kind_and_text(&root, MockKind::Button, "themed_primary");
        assert!(themed == themed_after);
        assert_eq!(
            themed_after.borrow().button_accent,
            Some(dark.colors.accent)
        );
        assert_eq!(
            find_by_kind_and_text(&root, MockKind::Button, "override_after")
                .borrow()
                .button_accent,
            Some(custom_accent)
        );
    }

    #[test]
    fn text_input_inherits_theme_colors_and_preserves_editor_state_on_update() {
        use crate::mock::{MockKind, MockTextInput};
        use crate::widgets::{Edit, EditOrigin, Selection, TextEditor, TextInput};

        let theme_slot = Rc::new(RefCell::new(None::<StoredSignal<Theme>>));
        let editor_slot = Rc::new(RefCell::new(None::<TextEditor>));
        let theme_ref = Rc::clone(&theme_slot);
        let editor_ref = Rc::clone(&editor_slot);
        let custom_fg = Color::rgba(0.10, 0.50, 0.25, 1.0);
        let custom_ph = Color::rgba(0.50, 0.30, 0.60, 1.0);

        let harness = TestHarness::new(move |ctx| {
            let theme = ctx.create_signal(light_brand_theme());
            let unthemed_ed = TextEditor::new(ctx, "");
            let themed_ed = TextEditor::new(ctx, "Hello");
            let override_ed = TextEditor::new(ctx, "");
            *theme_ref.borrow_mut() = Some(theme.clone());
            *editor_ref.borrow_mut() = Some(themed_ed.clone());

            ctx.child(
                col()
                    .with_child(move |_| MockTextInput::new(unthemed_ed).placeholder("unthemed"))
                    .with_child(move |_| {
                        ThemeProvider::new(theme, move |_| {
                            col()
                                .with_child(move |_| {
                                    MockTextInput::new(themed_ed).placeholder("themed")
                                })
                                .with_child(move |_| {
                                    MockTextInput::new(override_ed)
                                        .placeholder("override")
                                        .color(custom_fg.into_signal())
                                        .placeholder_color(custom_ph.into_signal())
                                })
                        })
                    }),
            );
        });

        let root = harness.root();
        let find_input = |placeholder: &str| {
            let mut found = Vec::new();
            collect_views(
                &root,
                &|n| n.kind == MockKind::TextInput && n.detail == placeholder,
                &mut found,
            );
            assert_eq!(found.len(), 1);
            found.remove(0)
        };

        let light = light_brand_theme();
        let dark = dark_brand_theme();

        let unthemed = find_input("unthemed");
        assert_eq!(unthemed.borrow().color, None);
        assert_eq!(unthemed.borrow().placeholder_color, None);

        let themed = find_input("themed");
        assert_eq!(themed.borrow().color, Some(light.colors.text_primary));
        assert_eq!(
            themed.borrow().placeholder_color,
            Some(light.colors.text_secondary)
        );

        let overridden = find_input("override");
        assert_eq!(overridden.borrow().color, Some(custom_fg));
        assert_eq!(overridden.borrow().placeholder_color, Some(custom_ph));

        // Establish selection and active IME composition before switching themes.
        let editor = editor_slot.borrow().as_ref().unwrap().clone();
        editor.propose_selection(Selection {
            anchor: 1,
            focus: 4,
        });
        editor.propose_edit(
            Edit {
                range: 5..5,
                text: "nihao".into(),
            },
            EditOrigin::Composition,
        );
        harness.tick();

        // Switch theme in place: colors update, identity and editor state stay intact.
        theme_slot.borrow().as_ref().unwrap().update(dark.clone());
        harness.tick();

        let themed_after = find_input("themed");
        assert!(
            themed == themed_after,
            "theme update must keep TextInput identity"
        );
        assert_eq!(themed_after.borrow().color, Some(dark.colors.text_primary));
        assert_eq!(
            themed_after.borrow().placeholder_color,
            Some(dark.colors.text_secondary)
        );
        assert_eq!(overridden.borrow().color, Some(custom_fg));
        assert_eq!(overridden.borrow().placeholder_color, Some(custom_ph));

        editor.with_state_untracked(|state| {
            assert_eq!(state.text, "Hellonihao");
            assert_eq!(state.selection, Selection::caret(10));
            assert_eq!(state.composition, Some(5..10));
        });
    }

    #[test]
    fn contrasting_foreground_picks_higher_wcag_contrast() {
        let dark_ink = Color::rgba(0.06, 0.08, 0.12, 1.0);
        let white = Color::rgba(1.0, 1.0, 1.0, 1.0);

        // #999999 has 6.42:1 against dark ink vs 2.85:1 against white.
        assert_eq!(
            contrasting_foreground(Color::rgba(0.6, 0.6, 0.6, 1.0)),
            dark_ink
        );
        // Pure white picks dark ink; pure black and dark brand blue pick white.
        assert_eq!(
            contrasting_foreground(Color::rgba(1.0, 1.0, 1.0, 1.0)),
            dark_ink
        );
        assert_eq!(
            contrasting_foreground(Color::rgba(0.0, 0.0, 0.0, 1.0)),
            white
        );
        assert_eq!(
            contrasting_foreground(Color::rgba(0.11, 0.42, 0.88, 1.0)),
            white
        );
        // Semantic colors default to white.
        assert_eq!(contrasting_foreground(Color::Accent), white);
    }
}
