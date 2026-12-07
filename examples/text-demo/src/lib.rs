//! A text input whose text and selection live in a `TextEditor`. The editor's
//! filter rejects digits and, with "Shout" on, turns typed letters upper
//! case. The buttons change the text from the app, and the labels below show
//! the model, so what the view shows can be compared with what the app has.

use reactive::prelude::*;

reactive::app!(app);

fn app(ctx: &mut SetupContext) {
    ctx.child(Window::new("Text demo", text_demo, 480.0, 470.0));
}

fn text_demo(ctx: &mut SetupContext) {
    let shout = ctx.create_signal(false);
    let window_insets = ctx.use_context(&WINDOW_INSETS).expect("text demo window");
    let focus = FocusHandle::new(ctx);
    let access = ctx.create_signal(EditAccess::Editable);
    let email = TextEditor::new(ctx, "");
    let email_focus = FocusHandle::new(ctx);
    let submitted = ctx.create_signal(String::new());
    let password = TextEditor::new(ctx, "sample");
    let editor = TextEditor::new(ctx, "Hello, editor").with_edit_filter({
        let shout = shout.clone();
        move |_, edit| {
            if edit.text.chars().any(|c| c.is_ascii_digit()) {
                EditDecision::Reject
            } else if shout.read() && edit.text.chars().any(char::is_lowercase) {
                EditDecision::Replace(Edit::new(edit.range.clone(), edit.text.to_uppercase()))
            } else {
                EditDecision::Accept
            }
        }
    });

    let column = FlexProps {
        direction: FlexDirection::Column,
        align_items: AlignItems::Stretch,
        gap: FlexUnit::Absolute(8),
        ..Default::default()
    };
    let toolbar = FlexProps {
        direction: FlexDirection::Row,
        wrap: FlexWrap::Wrap,
        gap: FlexUnit::Absolute(8),
        ..Default::default()
    };

    ctx.child(
        Flex::new(column.into_signal())
            .modifier(Modifier::new().paddings(EdgeInsets::all(12)))
            .with_child(move |_| {
                Label::new(move || {
                    let keyboard = window_insets.read().ime.bottom;
                    format!(
                        "Digits are rejected. Shout uppercases letters. Keyboard inset: {keyboard}"
                    )
                })
                .font_size(13.0)
            })
            .with_child({
                let editor = editor.clone();
                let focus = focus.clone();
                let access = access.clone();
                move |flex| {
                    TextInput::new(editor)
                        .font_size(16.0)
                        .placeholder("Type some text")
                        .focus(focus)
                        .enabled(
                            access
                                .clone()
                                .map_value(|mode| mode != EditAccess::Disabled),
                        )
                        .read_only(access.map_value(|mode| mode == EditAccess::ReadOnly))
                        .modifier(
                            Modifier::new()
                                .height(140usize)
                                .with(flex.flex_shrink(), 0.0_f32),
                        )
                }
            })
            .with_child(move |_| {
                let is_focused = focus.is_focused();
                Flex::new(toolbar.into_signal())
                    .with_child({
                        let focus = focus.clone();
                        move |_| Button::new("Focus editor", move || focus.request_focus())
                    })
                    .with_child(move |_| Button::new("Blur editor", move || focus.blur()))
                    .with_child(move |_| {
                        Label::new(move || {
                            if is_focused.read() {
                                "Focused"
                            } else {
                                "Unfocused"
                            }
                            .to_string()
                        })
                    })
                    .with_child(move |_| {
                        Button::new(access.clone().map_value(EditAccess::label), move || {
                            access.update(access.read().next());
                        })
                    })
            })
            .with_child({
                let editor = editor.clone();
                let shout = shout.clone();
                move |_| {
                    let insert = {
                        let editor = editor.clone();
                        move || {
                            let at = editor.selection().range();
                            editor.edit(Edit::new(at, " [inserted] "));
                        }
                    };
                    let select_all = {
                        let editor = editor.clone();
                        move || {
                            let len = editor.text().len();
                            editor.set_selection(Selection::new(0, len));
                        }
                    };
                    let clear = {
                        let editor = editor.clone();
                        move || editor.set_text("")
                    };
                    let toggle = shout.clone();
                    Flex::new(toolbar.into_signal())
                        .with_child(move |_| Button::new("Insert at caret", insert))
                        .with_child(move |_| Button::new("Select all", select_all))
                        .with_child(move |_| Button::new("Clear", clear))
                        .with_child(move |_| {
                            Button::new(
                                shout.map_value(|on| {
                                    if on { "Shout: on" } else { "Shout: off" }.to_string()
                                }),
                                move || toggle.update(!toggle.read()),
                            )
                        })
                }
            })
            .with_child({
                let editor = editor.clone();
                move |_| {
                    Label::new(move || editor.with_state(|s| format!("Model text: {:?}", s.text)))
                        .font_size(13.0)
                }
            })
            .with_child(move |_| {
                Label::new(move || {
                    editor.with_state(|s| {
                        let selection = s.selection.range();
                        format!(
                            "Selection {}..{} · composition {:?} · revision {}",
                            selection.start, selection.end, s.composition, s.revision
                        )
                    })
                })
                .font_size(13.0)
            })
            .with_child({
                let submitted = submitted.clone();
                move |_| {
                    TextInput::new(email.clone())
                        .placeholder("Email address")
                        .single_line(true)
                        .keyboard_type(KeyboardType::Email)
                        .focus(email_focus.clone())
                        .return_key(ReturnKey::Done, move || {
                            submitted.update(email.text());
                            email_focus.blur();
                        })
                        .modifier(Modifier::new().height(40usize))
                }
            })
            .with_child(move |_| {
                Label::new(move || match submitted.read() {
                    value if value.is_empty() => "Submit the email with Done".to_string(),
                    value => format!("Submitted: {value}"),
                })
                .font_size(13.0)
            })
            .with_child(move |_| {
                SecureInput::new(password)
                    .placeholder("Password")
                    .modifier(Modifier::new().height(36usize))
            }),
    );
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum EditAccess {
    Editable,
    ReadOnly,
    Disabled,
}

impl EditAccess {
    fn next(self) -> Self {
        match self {
            Self::Editable => Self::ReadOnly,
            Self::ReadOnly => Self::Disabled,
            Self::Disabled => Self::Editable,
        }
    }

    fn label(self) -> String {
        match self {
            Self::Editable => "Editable",
            Self::ReadOnly => "Read only",
            Self::Disabled => "Disabled",
        }
        .into()
    }
}
