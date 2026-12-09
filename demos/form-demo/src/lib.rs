//! Account setup form demonstrating `TextInput`, `SecureInput`, `FocusHandle`,
//! `Picker`, `Toggle`, `ScrollView`, `Alert`, `ContextKey`, `COLOR_SCHEME`,
//! reactive validation with `create_memo`, and `Accessibility`.

use reactive::core::ContextKey;
use reactive::prelude::*;

reactive::app!(app);

#[derive(Clone, PartialEq)]
struct FormTheme {
    card_bg: Color,
    border: Color,
}

static FORM_THEME: ContextKey<FormTheme> = ContextKey::new();

const ROLES: [&str; 4] = ["Developer", "Designer", "Product Manager", "Researcher"];

fn app(ctx: &mut SetupContext) {
    ctx.child(
        Window::new("Form Demo — Create Account", account_form, 520.0, 640.0).edge_to_edge(true),
    );
}

fn validate_form(name: &str, email: &str, password: &str, confirm: &str) -> Vec<&'static str> {
    let mut list = Vec::new();
    if name.trim().chars().count() < 2 {
        list.push("Display name must be at least 2 characters.");
    }
    if !email.contains('@') || !email.contains('.') {
        list.push("Enter a valid email address.");
    }
    if password.chars().count() < 8 {
        list.push("Password must be at least 8 characters.");
    }
    if confirm != password {
        list.push("Passwords do not match.");
    }
    list
}

fn account_form(ctx: &mut SetupContext) {
    // Read `COLOR_SCHEME` inside the window content so backends that provide it
    // when mounting the window (UIKit, WinUI) resolve it properly.
    let color_scheme = ctx.use_context(&COLOR_SCHEME);
    let theme_signal = ctx.provide_context(
        &FORM_THEME,
        FormTheme {
            card_bg: Color::SecondaryBackground,
            border: Color::Separator,
        },
    );

    if let Some(scheme) = color_scheme {
        let theme_signal = theme_signal.clone();
        ctx.create_effect(move |_, _| {
            let next = match scheme.read() {
                ColorScheme::Light => FormTheme {
                    card_bg: Color::Rgba {
                        r: 0.96,
                        g: 0.97,
                        b: 0.99,
                        a: 1.0,
                    },
                    border: Color::Separator,
                },
                ColorScheme::Dark => FormTheme {
                    card_bg: Color::Rgba {
                        r: 0.14,
                        g: 0.15,
                        b: 0.18,
                        a: 1.0,
                    },
                    border: Color::Separator,
                },
            };
            theme_signal.update_if_changes(next);
        });
    }
    let name_editor = TextEditor::new(ctx, "");
    let email_editor = TextEditor::new(ctx, "").with_edit_filter(|_, edit| {
        // Disallow whitespace in email addresses.
        if edit.text.chars().any(char::is_whitespace) {
            EditDecision::Reject
        } else {
            EditDecision::Accept
        }
    });
    let password_editor = TextEditor::new(ctx, "");
    let confirm_editor = TextEditor::new(ctx, "");

    let name_focus = FocusHandle::new(ctx);
    let email_focus = FocusHandle::new(ctx);

    let role_index = ctx.create_signal(Some(0_usize));
    let newsletter = ctx.create_signal(true);
    let show_alert = ctx.create_signal(false);
    let submitted_summary = ctx.create_signal(String::new());

    // Derived validation errors — recomputes only when one of the editors changes.
    let errors = ctx.create_memo({
        let name = name_editor.clone();
        let email = email_editor.clone();
        let pass = password_editor.clone();
        let confirm = confirm_editor.clone();
        move || validate_form(&name.text(), &email.text(), &pass.text(), &confirm.text())
    });

    let is_valid = {
        let errors = errors.clone();
        move || errors.read().is_empty()
    };

    let theme = ctx.use_context(&FORM_THEME);
    let insets = ctx.use_context(&CONTENT_INSETS);

    let submit_action = {
        let name = name_editor.clone();
        let email = email_editor.clone();
        let role_index = role_index.clone();
        let newsletter = newsletter.clone();
        let show_alert = show_alert.clone();
        let submitted_summary = submitted_summary.clone();
        move || {
            let role = role_index
                .read()
                .and_then(|i| ROLES.get(i).copied())
                .unwrap_or("Unselected");
            let opt_in = if newsletter.read() { "Yes" } else { "No" };
            submitted_summary.update(format!(
                "Name: {}\nEmail: {}\nRole: {}\nNewsletter: {}",
                name.text().trim(),
                email.text(),
                role,
                opt_in,
            ));
            show_alert.update(true);
        }
    };

    let reset_action = {
        let name = name_editor.clone();
        let email = email_editor.clone();
        let pass = password_editor.clone();
        let confirm = confirm_editor.clone();
        let role_index = role_index.clone();
        let newsletter = newsletter.clone();
        let name_focus = name_focus.clone();
        move || {
            name.set_text("");
            email.set_text("");
            pass.set_text("");
            confirm.set_text("");
            role_index.update(Some(0));
            newsletter.update(true);
            name_focus.request_focus();
        }
    };

    ctx.child(ScrollView::new(ScrollDirection::Vertical, move |_| {
        let card_surface = {
            let theme = theme.clone();
            move || {
                let t = theme.as_ref().map(|s| s.read()).unwrap_or(FormTheme {
                    card_bg: Color::SecondaryBackground,
                    border: Color::Separator,
                });
                SurfaceStyle {
                    background: Some(t.card_bg),
                    corner_radius: 12.0,
                    border: Some((1.0, t.border)),
                    opacity: 1.0,
                }
            }
        };

        let root_padding = {
            let insets = insets.clone();
            move || {
                let safe = insets
                    .as_ref()
                    .map(|s| s.read().safe_area)
                    .unwrap_or_default();
                EdgeInsets {
                    top: safe.top + 20,
                    right: safe.right + 20,
                    bottom: safe.bottom + 20,
                    left: safe.left + 20,
                }
            }
        };

        Flex::new(
            FlexProps {
                direction: FlexDirection::Column,
                align_items: AlignItems::Stretch,
                gap: FlexUnit::Absolute(16),
                ..Default::default()
            }
            .into_signal(),
        )
        .modifier(Modifier::new().paddings(root_padding))
        .with_child(|_| {
            Label::new("Create Account")
                .font_size(24.0)
                .font_weight(FontWeight::Bold.into_signal())
                .modifier(
                    Modifier::new()
                        .accessibility(Accessibility::new().role(AccessibilityRole::Header)),
                )
        })
        .with_child(|_| {
            Label::new("All fields validate live via signals and create_memo.")
                .color(Color::SecondaryLabel.into_signal())
        })
        .with_child(move |_| {
            Flex::new(
                FlexProps {
                    direction: FlexDirection::Column,
                    align_items: AlignItems::Stretch,
                    gap: FlexUnit::Absolute(12),
                    ..Default::default()
                }
                .into_signal(),
            )
            .modifier(Modifier::new().paddings(EdgeInsets::all(16)))
            .surface_style(card_surface)
            .with_child(|_| field_label("Display Name"))
            .with_child({
                let name_editor = name_editor.clone();
                let name_focus = name_focus.clone();
                let email_focus = email_focus.clone();
                move |_| {
                    TextInput::new(name_editor)
                        .placeholder("Ada Lovelace")
                        .single_line(true)
                        .focus(name_focus)
                        .return_key(ReturnKey::Next, move || email_focus.request_focus())
                        .modifier(
                            Modifier::new().accessibility(
                                Accessibility::new()
                                    .label("Display Name")
                                    .hint("At least 2 characters"),
                            ),
                        )
                }
            })
            .with_child(|_| field_label("Email"))
            .with_child({
                let email_editor = email_editor.clone();
                let email_focus = email_focus.clone();
                move |_| {
                    TextInput::new(email_editor)
                        .placeholder("ada@example.com")
                        .keyboard_type(KeyboardType::Email)
                        .single_line(true)
                        .focus(email_focus.clone())
                        .return_key(ReturnKey::Done, move || email_focus.blur())
                        .modifier(
                            Modifier::new().accessibility(
                                Accessibility::new()
                                    .label("Email Address")
                                    .hint("Spaces are filtered out automatically"),
                            ),
                        )
                }
            })
            .with_child(|_| field_label("Password"))
            .with_child({
                let password_editor = password_editor.clone();
                move |_| {
                    SecureInput::new(password_editor)
                        .placeholder("At least 8 characters")
                        .modifier(
                            Modifier::new().accessibility(Accessibility::new().label("Password")),
                        )
                }
            })
            .with_child(|_| field_label("Confirm Password"))
            .with_child({
                let confirm_editor = confirm_editor.clone();
                move |_| {
                    SecureInput::new(confirm_editor)
                        .placeholder("Re-enter password")
                        .modifier(
                            Modifier::new()
                                .accessibility(Accessibility::new().label("Confirm Password")),
                        )
                }
            })
            .with_child(|_| Divider::new(DividerOrientation::Horizontal))
            .with_child(|_| field_label("Primary Role"))
            .with_child({
                let role_index = role_index.clone();
                move |_| {
                    let options: Vec<String> = ROLES.iter().map(|s| s.to_string()).collect();
                    let selected = role_index.clone();
                    Picker::new(options.into_signal(), selected, move |idx| {
                        role_index.update(Some(idx));
                    })
                }
            })
            .with_child({
                let newsletter = newsletter.clone();
                move |_| {
                    let checked = newsletter.clone();
                    Flex::new(
                        FlexProps {
                            direction: FlexDirection::Row,
                            align_items: AlignItems::Center,
                            justify_content: JustifyContent::SpaceBetween,
                            ..Default::default()
                        }
                        .into_signal(),
                    )
                    .with_child(|_| Label::new("Subscribe to release notes"))
                    .with_child(move |_| {
                        Toggle::new(checked, move |value| newsletter.update(value))
                    })
                }
            })
        })
        .with_child({
            let errors = errors.clone();
            move |_| {
                let has_errors = {
                    let errors = errors.clone();
                    move || !errors.read().is_empty()
                };
                Show::new(
                    has_errors,
                    move || {
                        let errors = errors.clone();
                        Box::new(
                            Label::new(move || errors.read().join("\n"))
                                .color(Color::Destructive.into_signal())
                                .font_size(13.0),
                        )
                    },
                    || Box::new(()),
                )
            }
        })
        .with_child(move |_| {
            Flex::new(
                FlexProps {
                    direction: FlexDirection::Row,
                    gap: FlexUnit::Absolute(10),
                    ..Default::default()
                }
                .into_signal(),
            )
            .with_child(move |_| {
                Button::new("Create Account", submit_action)
                    .role(ButtonRole::Primary)
                    .enabled(is_valid)
            })
            .with_child(move |_| Button::new("Reset", reset_action))
        })
    }));

    ctx.child(
        Alert::new(show_alert, "Account Created", submitted_summary).action(
            "Done",
            AlertActionRole::Default,
            || {},
        ),
    );
}

fn field_label(text: &'static str) -> Label {
    Label::new(text)
        .font_size(13.0)
        .font_weight(FontWeight::Semibold.into_signal())
        .color(Color::SecondaryLabel.into_signal())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_short_multibyte_name_and_password() {
        // "é" is 2 UTF-8 bytes but only 1 character; "🎉🎉" is 8 bytes but only 2 characters.
        let errs = validate_form("é", "ada@example.com", "🎉🎉", "🎉🎉");
        assert!(errs.contains(&"Display name must be at least 2 characters."));
        assert!(errs.contains(&"Password must be at least 8 characters."));
    }

    #[test]
    fn accepts_valid_multibyte_name_and_password() {
        let errs = validate_form(
            "éé",
            "ada@example.com",
            "🎉🎉🎉🎉🎉🎉🎉🎉",
            "🎉🎉🎉🎉🎉🎉🎉🎉",
        );
        assert!(errs.is_empty(), "unexpected errors: {errs:?}");
    }
}
