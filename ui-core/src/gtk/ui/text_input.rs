//! `TextInput` on GTK: a `GtkTextView` that projects a [`TextEditor`].
//!
//! `GtkTextBuffer` can't take our own storage, so the buffer's `insert-text`
//! and `delete-range` signals are handled before their default handlers: the
//! editor accepts the edit (the default handler then applies it), rejects it
//! (emission stops), or replaces it (emission stops and we apply the
//! replacement). The IME's preedit stays out of the buffer until it is
//! committed, so there is never a composition in the model.
//!
//! Typing over a selection reaches the buffer as a deletion and then an
//! insertion inside one user action. The deletion is staged: it lands in the
//! buffer but goes to the editor together with the insertion, as one
//! replacement, so a rejected replacement puts the selected text back. A
//! staged deletion nothing follows is proposed alone when the action ends.
//!
//! Selection changes are only reported after they happen (`mark-set`), so a
//! selection the editor changes is corrected straight away.
//!
//! Changes the app makes to the editor are replayed into the buffer as range
//! edits by an effect. Native undo is off.

use crate::encoding::{byte_to_codepoint, codepoint_to_byte};
use crate::widgets::text_input::contains_line_break;
use crate::widgets::{
    Edit, EditOrigin, FocusHandle, KeyboardType, Modifier, NativeView, ReturnKey, Selection,
    TextEditor, TextInput, WithModifier,
};
use gtk4::prelude::*;
use reactive_core::{Component, SetupContext, Signal};
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

pub struct GtkTextInputWidget {
    editor: TextEditor,
    font_size: Option<Box<dyn Signal<Value = f64>>>,
    color: Option<Box<dyn Signal<Value = crate::widgets::Color>>>,
    placeholder_color: Option<Box<dyn Signal<Value = crate::widgets::Color>>>,
    focus: Option<FocusHandle>,
    single_line: bool,
    submit: Option<(ReturnKey, Box<dyn Fn()>)>,
    keyboard: KeyboardType,
    placeholder: Option<Box<dyn Signal<Value = String>>>,
    enabled: Option<Box<dyn Signal<Value = bool>>>,
    read_only: Option<Box<dyn Signal<Value = bool>>>,
    modifier: Modifier,
}

struct Shared {
    editor: TextEditor,
    view: gtk4::TextView,
    /// The editor revision the buffer shows. `None` until the first sync.
    synced: Cell<Option<u64>>,
    /// Set while we change the buffer ourselves, so its signals stay quiet.
    applying: Cell<bool>,
    /// Set between `begin-user-action` and `end-user-action`.
    in_user_action: Cell<bool>,
    /// A deletion the buffer has made and the editor has not seen yet.
    staged: RefCell<Option<Deletion>>,
}

/// Text deleted from the buffer at a codepoint offset.
struct Deletion {
    start: i32,
    text: String,
}

impl Shared {
    fn buffer(&self) -> gtk4::TextBuffer {
        self.view.buffer()
    }

    /// Run `f` with the buffer's signals ignored.
    fn applying<R>(&self, f: impl FnOnce() -> R) -> R {
        let was = self.applying.replace(true);
        let r = f();
        self.applying.set(was);
        r
    }

    /// Show the editor's changes since the last sync. Returns whether there
    /// were any.
    fn sync(&self) -> bool {
        let revision = self.editor.revision();
        if self.synced.get() == Some(revision) {
            return false;
        }

        self.applying(|| {
            // Drop any preedit: it was typed against the old text.
            self.view.reset_im_context();
            let buffer = self.buffer();
            match self.synced.get().and_then(|s| self.editor.changes_since(s)) {
                Some(edits) => {
                    let mut text = buffer_text(&buffer);
                    for edit in edits {
                        apply(&buffer, &text, &edit);
                        text.replace_range(edit.range.clone(), &edit.text);
                    }
                }
                None => {
                    self.editor
                        .with_state_untracked(|state| buffer.set_text(&state.text));
                }
            }
        });
        self.synced.set(Some(revision));
        self.show_selection();
        true
    }

    fn show_selection(&self) {
        let buffer = self.buffer();
        let (anchor, focus) = self.editor.with_state_untracked(|state| {
            (
                byte_to_codepoint(&state.text, state.selection.anchor),
                byte_to_codepoint(&state.text, state.selection.focus),
            )
        });
        let native = (
            buffer.iter_at_mark(&buffer.selection_bound()).offset(),
            buffer.iter_at_mark(&buffer.get_insert()).offset(),
        );
        if native != (anchor as i32, focus as i32) {
            self.applying(|| {
                buffer.select_range(
                    &buffer.iter_at_offset(focus as i32),
                    &buffer.iter_at_offset(anchor as i32),
                );
            });
        }
    }

    /// Propose the buffer's selection to the editor, and show its answer.
    fn propose_native_selection(&self) {
        let buffer = self.buffer();
        let anchor = buffer.iter_at_mark(&buffer.selection_bound()).offset();
        let focus = buffer.iter_at_mark(&buffer.get_insert()).offset();
        let proposed = self.editor.with_state_untracked(|state| {
            Selection::new(
                codepoint_to_byte(&state.text, anchor as usize),
                codepoint_to_byte(&state.text, focus as usize),
            )
        });
        self.editor.propose_selection(proposed);
        self.synced.set(Some(self.editor.revision()));
        self.show_selection();
    }

    /// Propose an edit whose range is in codepoints. Returns whether the
    /// default handler should apply it.
    fn propose(&self, start: i32, end: i32, text: &str) -> bool {
        let proposed = self.editor.with_state_untracked(|state| {
            Edit::new(
                codepoint_to_byte(&state.text, start as usize)
                    ..codepoint_to_byte(&state.text, end as usize),
                text,
            )
        });
        let before = buffer_text(&self.buffer());
        let decided = self.editor.propose_edit(proposed.clone(), EditOrigin::User);
        self.synced.set(Some(self.editor.revision()));
        match decided {
            Some(edit) if edit == proposed => true,
            None => false,
            Some(edit) => {
                self.applying(|| apply(&self.buffer(), &before, &edit));
                self.show_selection();
                false
            }
        }
    }

    /// Propose a staged deletion together with `text` inserted where it was,
    /// as one edit. Returns whether the native insertion should go ahead (for
    /// a deletion alone, whether it stands). Otherwise the deleted text is
    /// back in the buffer, with the editor's replacement, if any, applied.
    fn propose_replacement(&self, deletion: Deletion, text: &str) -> bool {
        // The editor still has the deleted text: its text is the buffer's
        // before the deletion.
        let (before, proposed) = self.editor.with_state_untracked(|state| {
            let start = codepoint_to_byte(&state.text, deletion.start as usize);
            let edit = Edit::new(start..start + deletion.text.len(), text);
            (state.text.clone(), edit)
        });
        let decided = self.editor.propose_edit(proposed.clone(), EditOrigin::User);
        self.synced.set(Some(self.editor.revision()));
        if decided.as_ref() == Some(&proposed) {
            return true;
        }
        self.applying(|| {
            let buffer = self.buffer();
            buffer.insert(&mut buffer.iter_at_offset(deletion.start), &deletion.text);
            if let Some(edit) = &decided {
                apply(&buffer, &before, edit);
            }
        });
        self.show_selection();
        false
    }

    /// Propose a staged deletion on its own, if there is one. Returns false if
    /// the editor did not take it, so the buffer has changed.
    fn flush_staged(&self) -> bool {
        match self.staged.take() {
            Some(deletion) => self.propose_replacement(deletion, ""),
            None => true,
        }
    }
}

fn buffer_text(buffer: &gtk4::TextBuffer) -> String {
    buffer
        .text(&buffer.start_iter(), &buffer.end_iter(), true)
        .into()
}

/// Apply `edit`, whose range is in bytes of `text`, to a buffer reading `text`.
fn apply(buffer: &gtk4::TextBuffer, text: &str, edit: &Edit) {
    let start = byte_to_codepoint(text, edit.range.start) as i32;
    let end = byte_to_codepoint(text, edit.range.end) as i32;
    if start != end {
        buffer.delete(
            &mut buffer.iter_at_offset(start),
            &mut buffer.iter_at_offset(end),
        );
    }
    if !edit.text.is_empty() {
        buffer.insert(&mut buffer.iter_at_offset(start), &edit.text);
    }
}

impl Component for GtkTextInputWidget {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        let Self {
            editor,
            font_size,
            color,
            placeholder_color,
            focus,
            single_line,
            submit,
            keyboard,
            placeholder,
            enabled,
            read_only,
            modifier,
        } = *self;

        let text_view = NativeView::from_parts(
            |_| gtk4::TextView::new(),
            |view| view.upcast(),
            |_, _| {},
            modifier,
            &super::VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);

        if keyboard != KeyboardType::Default {
            let purpose = match keyboard {
                KeyboardType::Default => gtk4::InputPurpose::FreeForm,
                KeyboardType::Email => gtk4::InputPurpose::Email,
                KeyboardType::Number => gtk4::InputPurpose::Digits,
                KeyboardType::Decimal => gtk4::InputPurpose::Number,
                KeyboardType::Phone => gtk4::InputPurpose::Phone,
                KeyboardType::Url => gtk4::InputPurpose::Url,
            };
            text_view.set_input_purpose(purpose);
        }

        if enabled.is_some() || read_only.is_some() {
            let view = text_view.clone();
            ctx.create_effect(move |_, _| {
                let enabled = enabled.as_ref().is_none_or(|signal| signal.read());
                let read_only = read_only.as_ref().is_some_and(|signal| signal.read());
                view.set_sensitive(enabled);
                view.set_editable(!read_only);
            });
        }

        if let Some(focus) = focus {
            let view = text_view.clone();
            if let Some(report) = focus.bind(ctx, move |focused| {
                if focused {
                    view.grab_focus();
                } else if view.is_focus()
                    && let Some(root) = view.root()
                {
                    root.set_focus(gtk4::Widget::NONE);
                }
            }) {
                // A window keeps its focus widget while another window is active.
                let binding = Rc::new(RefCell::new(None));
                let rebind = {
                    let binding = binding.clone();
                    let report = Rc::new(report);
                    move |view: &gtk4::TextView| {
                        disconnect_focus_window(&binding);
                        report(view.is_focus());
                        if let Some(window) = view.root().and_downcast::<gtk4::Window>() {
                            let weak_view = view.downgrade();
                            let report = report.clone();
                            let handler = window.connect_focus_widget_notify(move |_| {
                                if let Some(view) = weak_view.upgrade() {
                                    report(view.is_focus());
                                }
                            });
                            *binding.borrow_mut() = Some((window.downgrade(), handler));
                        }
                    }
                };
                rebind(&text_view);
                let handler = text_view.connect_root_notify(rebind);
                let view = text_view.clone();
                ctx.on_cleanup(move || {
                    view.disconnect(handler);
                    disconnect_focus_window(&binding);
                });
            }
        }

        // The effect below owns `shared`, which owns the view and so the
        // buffer: the buffer's handlers hold it weakly, or they would keep
        // the view alive after the component is gone.
        let shared = Rc::new(Shared {
            editor,
            view: text_view.clone(),
            synced: Cell::new(None),
            applying: Cell::new(false),
            in_user_action: Cell::new(false),
            staged: RefCell::new(None),
        });
        let theme = crate::widgets::use_theme(ctx);
        if let Some(color) = color {
            let provider = gtk4::CssProvider::new();
            #[allow(deprecated)]
            let style = text_view.style_context();
            #[allow(deprecated)]
            style.add_provider(&provider, gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION);
            ctx.create_effect(move |_, _| {
                let value = super::label::css_color(color.read());
                provider.load_from_string(&format!(
                    "textview, textview text {{ background-color: transparent; color: {value}; caret-color: {value}; }}\
                     textview:disabled, textview:disabled text {{ opacity: 0.5; }}"
                ));
            });
        } else if let Some(theme) = theme.clone() {
            let provider = gtk4::CssProvider::new();
            #[allow(deprecated)]
            let style = text_view.style_context();
            #[allow(deprecated)]
            style.add_provider(&provider, gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION);
            ctx.create_effect(move |_, _| {
                let value = super::label::css_color(theme.read().colors.text_primary);
                provider.load_from_string(&format!(
                    "textview, textview text {{ background-color: transparent; color: {value}; caret-color: {value}; }}\
                     textview:disabled, textview:disabled text {{ opacity: 0.5; }}"
                ));
            });
        }

        if let Some(placeholder) = placeholder {
            let label = gtk4::Label::new(None);
            label.set_can_target(false);
            if let Some(placeholder_color) = placeholder_color {
                let provider = gtk4::CssProvider::new();
                #[allow(deprecated)]
                let style = label.style_context();
                #[allow(deprecated)]
                style.add_provider(&provider, gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION);
                ctx.create_effect(move |_, _| {
                    let value = super::label::css_color(placeholder_color.read());
                    provider.load_from_string(&format!("label {{ color: {value}; }}"));
                });
            } else if let Some(theme) = theme {
                let provider = gtk4::CssProvider::new();
                #[allow(deprecated)]
                let style = label.style_context();
                #[allow(deprecated)]
                style.add_provider(&provider, gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION);
                ctx.create_effect(move |_, _| {
                    let value = super::label::css_color(theme.read().colors.text_secondary);
                    provider.load_from_string(&format!("label {{ color: {value}; }}"));
                });
            } else {
                label.add_css_class("dim-label");
            }
            text_view.add_overlay(&label, text_view.left_margin(), text_view.top_margin());
            let editor = shared.editor.clone();
            ctx.create_effect(move |_, _| {
                let value = placeholder.read();
                let empty = editor.with_state(|state| state.text.is_empty());
                label.set_label(&value);
                label.set_visible(empty && !value.is_empty());
            });
        }

        let weak = Rc::downgrade(&shared);
        let upgrade = move || Weak::upgrade(&weak);
        if single_line {
            text_view.set_wrap_mode(gtk4::WrapMode::None);
            let composing = Rc::new(Cell::new(false));
            let preedit = text_view.connect_preedit_changed({
                let composing = composing.clone();
                move |_, text| composing.set(!text.is_empty())
            });
            let keys = gtk4::EventControllerKey::new();
            keys.set_propagation_phase(gtk4::PropagationPhase::Capture);
            keys.connect_key_pressed(move |controller, key, _, _| {
                if !composing.get()
                    && matches!(key, gtk4::gdk::Key::Return | gtk4::gdk::Key::KP_Enter)
                {
                    if let Some((_, submit)) = &submit
                        && controller
                            .widget()
                            .and_downcast::<gtk4::TextView>()
                            .is_some_and(|view| view.is_editable())
                    {
                        submit();
                    }
                    glib::Propagation::Stop
                } else {
                    glib::Propagation::Proceed
                }
            });
            text_view.add_controller(keys.clone());
            let cleanup_view = text_view.clone();
            ctx.on_cleanup(move || {
                cleanup_view.remove_controller(&keys);
                cleanup_view.disconnect(preedit);
            });
        }

        let buffer = text_view.buffer();
        buffer.set_enable_undo(false);

        // Both signals run their default handler last, so these handlers
        // see each edit before it lands.
        buffer.connect_insert_text({
            let upgrade = upgrade.clone();
            move |buffer, location, text| {
                let Some(shared) = upgrade() else { return };
                if shared.applying.get() {
                    return;
                }
                if single_line && contains_line_break(text) {
                    if let Some(deletion) = shared.staged.take() {
                        shared.applying(|| {
                            buffer
                                .insert(&mut buffer.iter_at_offset(deletion.start), &deletion.text);
                        });
                        shared.show_selection();
                    }
                    buffer.stop_signal_emission_by_name("insert-text");
                    *location = buffer.iter_at_mark(&buffer.get_insert());
                    return;
                }
                let at = location.offset();
                let staged = shared.staged.take();
                let accepted = match staged {
                    // Typing over a selection: one replacement.
                    Some(deletion) if deletion.start == at => {
                        shared.propose_replacement(deletion, text)
                    }
                    Some(deletion) => {
                        shared.propose_replacement(deletion, "") && shared.propose(at, at, text)
                    }
                    None => !shared.sync() && shared.propose(at, at, text),
                };
                if !accepted {
                    buffer.stop_signal_emission_by_name("insert-text");
                    // The buffer may have changed under `location`.
                    *location = buffer.iter_at_mark(&buffer.get_insert());
                }
            }
        });

        buffer.connect_delete_range({
            let upgrade = upgrade.clone();
            move |buffer, start, end| {
                let Some(shared) = upgrade() else { return };
                if shared.applying.get() {
                    return;
                }
                // Either changes the buffer, which invalidates `start` and
                // `end`: drop this deletion then.
                if shared.sync() || !shared.flush_staged() {
                    buffer.stop_signal_emission_by_name("delete-range");
                    return;
                }
                if shared.in_user_action.get() {
                    // An insertion may follow: decide on both together.
                    let text = buffer.text(start, end, true).into();
                    shared.staged.replace(Some(Deletion {
                        start: start.offset(),
                        text,
                    }));
                    return;
                }
                if !shared.propose(start.offset(), end.offset(), "") {
                    buffer.stop_signal_emission_by_name("delete-range");
                }
            }
        });

        buffer.connect_begin_user_action({
            let upgrade = upgrade.clone();
            move |_| {
                if let Some(shared) = upgrade() {
                    shared.in_user_action.set(true);
                }
            }
        });

        buffer.connect_end_user_action({
            let upgrade = upgrade.clone();
            move |_| {
                let Some(shared) = upgrade() else { return };
                shared.in_user_action.set(false);
                if shared.staged.borrow().is_some() && shared.flush_staged() {
                    shared.propose_native_selection();
                }
            }
        });

        buffer.connect_mark_set({
            let upgrade = upgrade.clone();
            move |buffer, _, mark| {
                let Some(shared) = upgrade() else { return };
                // While a deletion is staged the buffer and the editor
                // differ; the selection is settled once it is decided.
                if shared.applying.get() || shared.staged.borrow().is_some() {
                    return;
                }
                if mark != &buffer.get_insert() && mark != &buffer.selection_bound() {
                    return;
                }
                if !shared.sync() {
                    shared.propose_native_selection();
                }
            }
        });

        // An accepted edit lands in the default handler, which moves the
        // marks by their gravity; that is not always a caret after the
        // edit, as the editor assumes (inserting at the end of a selection
        // keeps its anchor). Once the edit is in, the marks are the truth.
        buffer.connect_changed(move |_| {
            let Some(shared) = upgrade() else { return };
            if !shared.applying.get() && shared.staged.borrow().is_none() {
                shared.propose_native_selection();
            }
        });

        ctx.create_effect(move |_, _| {
            shared.editor.with_state(|_| ());
            shared.sync();
        });

        if let Some(font_size) = font_size {
            let provider = gtk4::CssProvider::new();
            // GTK's per-widget provider keeps this style local to the editor.
            #[allow(deprecated)]
            text_view
                .style_context()
                .add_provider(&provider, gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION);
            ctx.create_effect(move |_, _| {
                provider.load_from_string(&format!(
                    "textview {{ font-size: {}pt; }}",
                    font_size.read()
                ));
            });
        }
    }
}

fn disconnect_focus_window(
    binding: &RefCell<Option<(glib::WeakRef<gtk4::Window>, glib::SignalHandlerId)>>,
) {
    if let Some((window, handler)) = binding.take()
        && let Some(window) = window.upgrade()
    {
        window.disconnect(handler);
    }
}

impl WithModifier for GtkTextInputWidget {
    fn modifier(mut self, modifier: Modifier) -> Self {
        self.modifier = modifier;
        self
    }
}

impl TextInput for GtkTextInputWidget {
    fn new(editor: TextEditor) -> Self {
        Self {
            editor,
            font_size: None,
            color: None,
            placeholder_color: None,
            focus: None,
            single_line: false,
            submit: None,
            keyboard: KeyboardType::Default,
            placeholder: None,
            enabled: None,
            read_only: None,
            modifier: Modifier::default(),
        }
    }

    fn keyboard_type(mut self, keyboard: KeyboardType) -> Self {
        self.keyboard = keyboard;
        self
    }

    fn single_line(mut self, single_line: bool) -> Self {
        self.single_line = single_line;
        self
    }

    fn return_key(mut self, key: ReturnKey, on_submit: impl Fn() + 'static) -> Self {
        self.submit = Some((key, Box::new(on_submit)));
        self
    }

    fn placeholder(mut self, placeholder: impl Signal<Value = String> + 'static) -> Self {
        self.placeholder = Some(Box::new(placeholder));
        self
    }

    fn enabled(mut self, enabled: impl Signal<Value = bool> + 'static) -> Self {
        self.enabled = Some(Box::new(enabled));
        self
    }

    fn read_only(mut self, read_only: impl Signal<Value = bool> + 'static) -> Self {
        self.read_only = Some(Box::new(read_only));
        self
    }

    fn focus(mut self, focus: FocusHandle) -> Self {
        self.focus = Some(focus);
        self
    }

    fn font_size(mut self, size: impl Signal<Value = f64> + 'static) -> Self {
        self.font_size = Some(Box::new(size));
        self
    }

    fn color(mut self, color: impl Signal<Value = crate::widgets::Color> + 'static) -> Self {
        self.color = Some(Box::new(color));
        self
    }

    fn placeholder_color(
        mut self,
        color: impl Signal<Value = crate::widgets::Color> + 'static,
    ) -> Self {
        self.placeholder_color = Some(Box::new(color));
        self
    }
}
