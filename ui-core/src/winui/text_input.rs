//! `TextInput` on WinUI 3: a `TextBox` projecting a [`TextEditor`].

use crate::Prop;
use crate::encoding::{byte_to_utf16_offset, utf16_to_byte_offset};
use crate::widgets::{
    self, Edit, EditOrigin, FocusHandle, NativeView, ReturnKey, Selection, TextEditor,
};
use naui_winui3::Microsoft::UI::Xaml::Controls::{
    TextBox, TextChangedEventArgs, TextChangedEventHandler, TextCompositionEndedEventArgs,
    TextCompositionStartedEventArgs,
};
use naui_winui3::Microsoft::UI::Xaml::Input::KeyEventHandler;
use naui_winui3::Microsoft::UI::Xaml::{
    FocusState, RoutedEventArgs, RoutedEventHandler, TextWrapping,
};
use reactive_core::Signal;
use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;
use windows::Foundation::TypedEventHandler;
use windows::System::VirtualKey;
use windows_core::{IInspectable, Ref};

pub type TextInput = NativeView<super::NativeViewHandle, TextBox>;

pub static PROP_FONT_SIZE: Prop<TextInput, TextBox, f64> = Prop::new(|textbox, size| {
    super::ignore_error(textbox.SetFontSize(size));
    super::ignore_error(textbox.InvalidateMeasure());
});

static PROP_ENABLED: Prop<TextInput, TextBox, bool> =
    Prop::new(|textbox, enabled| super::ignore_error(textbox.SetIsEnabled(enabled)));

static PROP_READ_ONLY: Prop<TextInput, TextBox, bool> =
    Prop::new(|textbox, read_only| super::ignore_error(textbox.SetIsReadOnly(read_only)));

static PROP_PLACEHOLDER: Prop<TextInput, TextBox, String> = Prop::new(|textbox, text| {
    super::ignore_error(textbox.SetPlaceholderText(&super::hstring(&text)));
});

static PROP_COLOR: Prop<TextInput, TextBox, crate::widgets::Color> = Prop::new(|textbox, color| {
    if let Ok(brush) = super::label::color_brush(color) {
        if let Ok(resources) = textbox.Resources() {
            super::button::set_resource_brush(&resources, "TextControlForeground", &brush);
            super::button::set_resource_brush(
                &resources,
                "TextControlForegroundPointerOver",
                &brush,
            );
            super::button::set_resource_brush(&resources, "TextControlForegroundFocused", &brush);
            if let Ok(transparent) =
                super::label::color_brush(crate::widgets::Color::rgba(0.0, 0.0, 0.0, 0.0))
            {
                super::button::set_resource_brush(
                    &resources,
                    "TextControlBackground",
                    &transparent,
                );
                super::button::set_resource_brush(
                    &resources,
                    "TextControlBackgroundPointerOver",
                    &transparent,
                );
                super::button::set_resource_brush(
                    &resources,
                    "TextControlBackgroundFocused",
                    &transparent,
                );
                super::ignore_error(textbox.SetBackground(&transparent));
            }
        }
        super::ignore_error(textbox.SetForeground(&brush));
    }
});

static PROP_PLACEHOLDER_COLOR: Prop<TextInput, TextBox, crate::widgets::Color> =
    Prop::new(|textbox, color| {
        if let Ok(brush) = super::label::color_brush(color) {
            if let Ok(resources) = textbox.Resources() {
                super::button::set_resource_brush(
                    &resources,
                    "TextControlPlaceholderForeground",
                    &brush,
                );
                super::button::set_resource_brush(
                    &resources,
                    "TextControlPlaceholderForegroundPointerOver",
                    &brush,
                );
                super::button::set_resource_brush(
                    &resources,
                    "TextControlPlaceholderForegroundFocused",
                    &brush,
                );
            }
            super::ignore_error(textbox.SetPlaceholderForeground(&brush));
        }
    });

static PROP_SINGLE_LINE: Prop<TextInput, TextBox, bool> = Prop::new(|textbox, single_line| {
    super::ignore_error(textbox.SetAcceptsReturn(!single_line));
    super::ignore_error(textbox.SetTextWrapping(if single_line {
        TextWrapping::NoWrap
    } else {
        TextWrapping::Wrap
    }));
});

struct TextInputState {
    textbox: TextBox,
    editor: TextEditor,
    last_revision: Cell<u64>,
    suppress: Cell<bool>,
    composing: Cell<bool>,
    report_focus: OnceCell<Box<dyn Fn(bool)>>,
    submit: RefCell<Option<Rc<dyn Fn()>>>,
}

impl TextInputState {
    fn sync_from_editor(&self) {
        let state = self.editor.with_state_untracked(|s| s.clone());
        if state.revision == self.last_revision.get() {
            return;
        }
        let prev_rev = self.last_revision.get();
        let prev_suppress = self.suppress.replace(true);

        if let Some(edits) = self.editor.changes_since(prev_rev) {
            if !edits.is_empty() {
                let mut current = self
                    .textbox
                    .Text()
                    .map(|s| normalize_newlines(&s.to_string_lossy()))
                    .unwrap_or_default();
                let mut replayed_ok = true;
                for edit in &edits {
                    if edit.range.end <= current.len() {
                        let start_u16 = byte_to_utf16_offset(&current, edit.range.start) as i32;
                        let end_u16 = byte_to_utf16_offset(&current, edit.range.end) as i32;
                        if self.textbox.Select(start_u16, end_u16 - start_u16).is_ok()
                            && self
                                .textbox
                                .SetSelectedText(&super::hstring(&edit.text))
                                .is_ok()
                        {
                            current.replace_range(edit.range.clone(), &edit.text);
                        } else {
                            replayed_ok = false;
                            break;
                        }
                    } else {
                        replayed_ok = false;
                        break;
                    }
                }
                if !replayed_ok {
                    super::ignore_error(self.textbox.SetText(&super::hstring(&state.text)));
                }
            }
        } else {
            super::ignore_error(self.textbox.SetText(&super::hstring(&state.text)));
        }

        self.apply_selection(&state.text, state.selection);
        let _ = self.textbox.ClearUndoRedoHistory();
        self.last_revision.set(state.revision);
        self.suppress.set(prev_suppress);
    }

    fn apply_selection(&self, text: &str, selection: Selection) {
        let range = selection.range();
        let start_u16 = byte_to_utf16_offset(text, range.start) as i32;
        let end_u16 = byte_to_utf16_offset(text, range.end) as i32;
        super::ignore_error(self.textbox.Select(start_u16, (end_u16 - start_u16).max(0)));
    }

    fn on_text_changed(&self) {
        if self.suppress.get() {
            return;
        }
        let new_text = self
            .textbox
            .Text()
            .map(|s| normalize_newlines(&s.to_string_lossy()))
            .unwrap_or_default();
        let old_text = self.editor.with_state_untracked(|s| s.text.clone());

        let Some(proposed) = Edit::between(&old_text, &new_text) else {
            return;
        };

        let origin = if self.composing.get() {
            EditOrigin::Composition
        } else {
            EditOrigin::User
        };

        let decided = self.editor.propose_edit(proposed.clone(), origin);
        let state = self.editor.with_state_untracked(|s| s.clone());

        if decided.as_ref() != Some(&proposed) {
            // Rejected or replaced: restore the editor's authoritative text and selection.
            let prev = self.suppress.replace(true);
            super::ignore_error(self.textbox.SetText(&super::hstring(&state.text)));
            self.apply_selection(&state.text, state.selection);
            self.suppress.set(prev);
        }

        let _ = self.textbox.ClearUndoRedoHistory();
        self.last_revision.set(state.revision);
    }

    fn on_selection_changed(&self) {
        if self.suppress.get() {
            return;
        }
        let start_u16 = self.textbox.SelectionStart().unwrap_or(0).max(0) as usize;
        let len_u16 = self.textbox.SelectionLength().unwrap_or(0).max(0) as usize;

        let text = self.editor.with_state_untracked(|s| s.text.clone());
        let start_b = utf16_to_byte_offset(&text, start_u16);
        let end_b = utf16_to_byte_offset(&text, start_u16 + len_u16);
        let proposed = Selection::new(start_b, end_b);

        let accepted = self.editor.propose_selection(proposed);
        let rev = self.editor.revision();
        self.last_revision.set(rev);

        if accepted.range() != proposed.range() {
            let prev = self.suppress.replace(true);
            self.apply_selection(&text, accepted);
            self.suppress.set(prev);
        }
    }

    fn on_composition_started(&self) {
        self.composing.set(true);
    }

    fn on_composition_ended(&self) {
        self.composing.set(false);
        let correction = self.editor.end_composition();
        let state = self.editor.with_state_untracked(|s| s.clone());
        if correction.is_some() {
            let prev = self.suppress.replace(true);
            super::ignore_error(self.textbox.SetText(&super::hstring(&state.text)));
            self.apply_selection(&state.text, state.selection);
            let _ = self.textbox.ClearUndoRedoHistory();
            self.suppress.set(prev);
        }
        self.last_revision.set(state.revision);
    }
}

fn normalize_newlines(s: &str) -> String {
    if s.contains('\r') {
        s.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        s.to_owned()
    }
}

thread_local! {
    static STATES: RefCell<Vec<Option<Rc<TextInputState>>>> = const { RefCell::new(Vec::new()) };
}

fn insert_state(state: Rc<TextInputState>) -> usize {
    STATES.with(|slots| {
        let mut slots = slots.borrow_mut();
        if let Some((idx, slot)) = slots.iter_mut().enumerate().find(|(_, s)| s.is_none()) {
            *slot = Some(state);
            idx
        } else {
            slots.push(Some(state));
            slots.len() - 1
        }
    })
}

fn with_state(id: usize, f: impl FnOnce(&TextInputState)) {
    let state = STATES.with(|slots| slots.borrow().get(id).and_then(|s| s.clone()));
    if let Some(state) = state {
        f(&state);
    }
}

fn state_id(textbox: &TextBox) -> Option<usize> {
    STATES.with(|slots| {
        slots
            .borrow()
            .iter()
            .position(|slot| slot.as_ref().is_some_and(|state| &state.textbox == textbox))
    })
}

fn focus_changed(id: usize, focused: bool) {
    with_state(id, |state| {
        if let Some(report) = state.report_focus.get() {
            report(focused);
        }
    });
}

fn remove_state(id: usize) {
    STATES.with(|slots| {
        if let Some(slot) = slots.borrow_mut().get_mut(id) {
            slot.take();
        }
    });
}

impl widgets::TextInput for TextInput {
    fn new(editor: TextEditor) -> Self {
        NativeView::from_parts(
            move |ctx| {
                let textbox = TextBox::new().expect("failed to create WinUI TextBox");
                super::ignore_error(textbox.SetAcceptsReturn(true));
                super::ignore_error(textbox.SetTextWrapping(TextWrapping::Wrap));

                let initial = editor.with_state_untracked(|s| s.clone());
                super::ignore_error(textbox.SetText(&super::hstring(&initial.text)));
                let sel_range = initial.selection.range();
                let start_u16 = byte_to_utf16_offset(&initial.text, sel_range.start) as i32;
                let end_u16 = byte_to_utf16_offset(&initial.text, sel_range.end) as i32;
                super::ignore_error(textbox.Select(start_u16, (end_u16 - start_u16).max(0)));
                let _ = textbox.ClearUndoRedoHistory();

                let state = Rc::new(TextInputState {
                    textbox: textbox.clone(),
                    editor: editor.clone(),
                    last_revision: Cell::new(initial.revision),
                    suppress: Cell::new(false),
                    composing: Cell::new(false),
                    report_focus: OnceCell::new(),
                    submit: RefCell::new(None),
                });
                let state_id = insert_state(Rc::clone(&state));

                let text_token = textbox
                    .TextChanged(&TextChangedEventHandler::new(
                        move |_: Ref<IInspectable>, _: Ref<TextChangedEventArgs>| {
                            with_state(state_id, TextInputState::on_text_changed);
                            Ok(())
                        },
                    ))
                    .ok();

                let sel_token = textbox
                    .SelectionChanged(&RoutedEventHandler::new(
                        move |_: Ref<IInspectable>, _: Ref<RoutedEventArgs>| {
                            with_state(state_id, TextInputState::on_selection_changed);
                            Ok(())
                        },
                    ))
                    .ok();

                let comp_start_token = textbox
                    .TextCompositionStarted(&TypedEventHandler::new(
                        move |_: Ref<TextBox>, _: Ref<TextCompositionStartedEventArgs>| {
                            with_state(state_id, TextInputState::on_composition_started);
                            Ok(())
                        },
                    ))
                    .ok();

                let comp_end_token = textbox
                    .TextCompositionEnded(&TypedEventHandler::new(
                        move |_: Ref<TextBox>, _: Ref<TextCompositionEndedEventArgs>| {
                            with_state(state_id, TextInputState::on_composition_ended);
                            Ok(())
                        },
                    ))
                    .ok();

                let key_token = textbox.KeyDown(&KeyEventHandler::new(move |_, args| {
                    if let Some(args) = args.as_ref()
                        && args.Key().is_ok_and(|key| key == VirtualKey::Enter)
                    {
                        with_state(state_id, |state| {
                            if state.composing.get()
                                || state.textbox.AcceptsReturn().unwrap_or(true)
                                || state.textbox.IsReadOnly().unwrap_or(true)
                            {
                                return;
                            }
                            let submit = state.submit.borrow().clone();
                            if let Some(submit) = submit {
                                super::ignore_error(args.SetHandled(true));
                                submit();
                            }
                        });
                    }
                    Ok(())
                }));

                let cleanup_box = textbox.clone();
                ctx.on_cleanup(move || {
                    if let Some(t) = text_token {
                        super::ignore_error(cleanup_box.RemoveTextChanged(t));
                    }
                    if let Some(t) = sel_token {
                        super::ignore_error(cleanup_box.RemoveSelectionChanged(t));
                    }
                    if let Some(t) = comp_start_token {
                        super::ignore_error(cleanup_box.RemoveTextCompositionStarted(t));
                    }
                    if let Some(t) = comp_end_token {
                        super::ignore_error(cleanup_box.RemoveTextCompositionEnded(t));
                    }
                    if let Ok(token) = key_token {
                        super::ignore_error(cleanup_box.RemoveKeyDown(token));
                    }
                    remove_state(state_id);
                });

                ctx.create_effect({
                    let state = Rc::clone(&state);
                    move |_, _| {
                        state.editor.with_state(|_| {});
                        state.sync_from_editor();
                    }
                });

                textbox
            },
            |tb| super::to_element(&tb),
            |_, _| {},
            Default::default(),
            &super::VIEW_REGISTRY_KEY,
        )
        .bind_theme_default("color", |view, ctx, theme| {
            PROP_COLOR.bind(ctx, view, move || theme.read().colors.text_primary);
        })
        .bind_theme_default("placeholder_color", |view, ctx, theme| {
            PROP_PLACEHOLDER_COLOR.bind(ctx, view, move || theme.read().colors.text_secondary);
        })
    }

    fn font_size(self, size: impl Signal<Value = f64> + 'static) -> Self {
        self.bind(PROP_FONT_SIZE, size)
    }

    fn color(self, color: impl Signal<Value = crate::widgets::Color> + 'static) -> Self {
        self.bind_keyed("color", move |view, ctx| {
            PROP_COLOR.bind(ctx, view, color);
        })
    }

    fn placeholder_color(
        self,
        color: impl Signal<Value = crate::widgets::Color> + 'static,
    ) -> Self {
        self.bind_keyed("placeholder_color", move |view, ctx| {
            PROP_PLACEHOLDER_COLOR.bind(ctx, view, color);
        })
    }

    fn enabled(self, enabled: impl Signal<Value = bool> + 'static) -> Self {
        self.bind(PROP_ENABLED, enabled)
    }

    fn read_only(self, read_only: impl Signal<Value = bool> + 'static) -> Self {
        self.bind(PROP_READ_ONLY, read_only)
    }

    fn placeholder(self, placeholder: impl Signal<Value = String> + 'static) -> Self {
        self.bind(PROP_PLACEHOLDER, placeholder)
    }

    fn single_line(self, single_line: bool) -> Self {
        self.bind(PROP_SINGLE_LINE, single_line)
    }

    fn return_key(self, _key: ReturnKey, on_submit: impl Fn() + 'static) -> Self {
        self.bind_setup(move |textbox, _| {
            if let Some(id) = state_id(&textbox) {
                with_state(id, |state| {
                    state.submit.replace(Some(Rc::new(on_submit)));
                });
            }
        })
    }

    fn focus(self, focus: FocusHandle) -> Self {
        self.bind_setup(move |textbox, ctx| {
            let Some(id) = state_id(&textbox) else {
                return;
            };
            let view = textbox.clone();
            let Some(report) = focus.bind(ctx, move |focused| {
                if focused {
                    super::ignore_error(view.Focus(FocusState::Programmatic));
                } else if has_focus(&view) && view.IsEnabled().unwrap_or(false) {
                    // XAML moves focus when the current control becomes disabled.
                    super::ignore_error(view.SetIsEnabled(false));
                    super::ignore_error(view.SetIsEnabled(true));
                }
            }) else {
                return;
            };
            report(has_focus(&textbox));
            with_state(id, |state| {
                let _ = state.report_focus.set(Box::new(report));
            });
            let got = textbox.GotFocus(&RoutedEventHandler::new(move |_, _| {
                focus_changed(id, true);
                Ok(())
            }));
            let lost = textbox.LostFocus(&RoutedEventHandler::new(move |_, _| {
                focus_changed(id, false);
                Ok(())
            }));
            ctx.on_cleanup(move || {
                if let Ok(token) = got {
                    super::ignore_error(textbox.RemoveGotFocus(token));
                }
                if let Ok(token) = lost {
                    super::ignore_error(textbox.RemoveLostFocus(token));
                }
            });
        })
    }
}

fn has_focus(view: &TextBox) -> bool {
    view.FocusState()
        .is_ok_and(|state| state != FocusState::Unfocused)
}
