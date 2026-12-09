//! `TextInput` on Android: a `io.cloudwalkerlabs.reactive.ReactiveEditText` that projects a
//! [`TextEditor`].
//!
//! The view's `Editable` keeps the text on the Java side, so the text system
//! reads characters without crossing JNI, and forwards each `replace()` here
//! before it lands. The editor accepts it, rejects it or applies another
//! edit, which this side writes back with `applyEdit`. Selection changes are
//! proposed straight after they happen and corrected at once. Composing
//! spans mark a composition; it ends when a batch edit finishes with none
//! left.
//!
//! Changes the app makes to the editor are replayed into the view as range
//! edits by an effect. Before replaying, any composing span is dropped and
//! the input method restarted, since its state refers to the old text.

use super::{EditTextView, VIEW_REGISTRY_KEY};
use crate::android::JavaObject;
use crate::android::app::register;
use crate::android::java::env;
use crate::encoding::{byte_to_utf16_offset, utf16_to_byte_offset};
use crate::widgets::text_input::contains_line_break;
use crate::widgets::{
    Edit, EditOrigin, FocusHandle, KeyboardType, Modifier, NativeView, ReturnKey, Selection,
    TextEditor, WithModifier,
};
use jni::JNIEnv;
use jni::objects::{JClass, JString, JValue};
use jni::sys::{jboolean, jint, jlong};
use reactive_core::{Component, SetupContext, Signal};
use std::cell::{Cell, OnceCell};
use std::ffi::c_void;
use std::ops::Range;
use std::rc::Rc;

const CLASS: &str = "io/cloudwalkerlabs/reactive/ReactiveEditText";

pub struct TextInput {
    editor: TextEditor,
    font_size: Option<Box<dyn Signal<Value = f64>>>,
    color: Option<Box<dyn Signal<Value = crate::widgets::Color>>>,
    placeholder_color: Option<Box<dyn Signal<Value = crate::widgets::Color>>>,
    focus: Option<FocusHandle>,
    single_line: bool,
    secure: bool,
    submit: Option<(ReturnKey, Box<dyn Fn()>)>,
    keyboard: KeyboardType,
    placeholder: Option<Box<dyn Signal<Value = String>>>,
    enabled: Option<Box<dyn Signal<Value = bool>>>,
    read_only: Option<Box<dyn Signal<Value = bool>>>,
    modifier: Modifier,
}

impl TextInput {
    pub(crate) fn secure(mut self) -> Self {
        self.secure = true;
        self
    }
}

struct Shared {
    editor: TextEditor,
    single_line: bool,
    submit: Option<Box<dyn Fn()>>,
    view: OnceCell<EditTextView>,
    report_focus: OnceCell<Box<dyn Fn(bool)>>,
    /// The editor revision the view shows. `None` until the first sync.
    synced: Cell<Option<u64>>,
    /// Set when a native edit was rejected or replaced. The input method
    /// then places the caret as if its edit had landed, so the next
    /// selection change shows the editor's selection instead.
    overridden: Cell<bool>,
}

impl Shared {
    fn view(&self) -> &EditTextView {
        self.view.get().expect("set after construction")
    }

    fn text(&self) -> String {
        self.editor.with_state_untracked(|state| state.text.clone())
    }

    fn replace(&self, range: Range<usize>, text: String, composing: bool) -> bool {
        if self.single_line && contains_line_break(&text) {
            self.overridden.set(true);
            return false;
        }
        // An app edit the effect has not shown yet: show it, and drop this
        // edit, whose range refers to the old text.
        if self.sync() {
            self.overridden.set(true);
            return false;
        }
        let editor = &self.editor;
        let proposed = editor
            .with_state_untracked(|state| Edit::new(byte_range(&state.text, range.clone()), text));
        let origin = if composing {
            EditOrigin::Composition
        } else {
            EditOrigin::User
        };
        let before = self.text();
        let decided = editor.propose_edit(proposed.clone(), origin);
        self.synced.set(Some(editor.revision()));
        match decided {
            Some(edit) if edit == proposed => {
                self.overridden.set(false);
                true
            }
            None => {
                self.overridden.set(true);
                false
            }
            Some(edit) => {
                self.apply_edits(before, [edit]);
                self.show_selection();
                self.overridden.set(true);
                false
            }
        }
    }

    fn selection_changed(&self, range: Range<usize>) {
        if self.sync() || self.overridden.replace(false) {
            self.show_selection();
            return;
        }
        let editor = &self.editor;
        let proposed = editor.with_state_untracked(|state| {
            let range = byte_range(&state.text, range.clone());
            Selection::new(range.start, range.end)
        });
        let decided = editor.propose_selection(proposed);
        self.synced.set(Some(editor.revision()));
        let decided =
            editor.with_state_untracked(|state| utf16_range(&state.text, decided.range()));
        if decided != range {
            self.show_selection();
        }
    }

    fn end_batch_edit(&self, composing: bool) {
        self.overridden.set(false);
        if composing || self.editor.composition().is_none() {
            return;
        }
        // Show any app edit the effect has not shown yet (it may have ended
        // the composition itself).
        self.sync();
        let editor = &self.editor;
        let before = self.text();
        if let Some(correction) = editor.end_composition() {
            self.apply_edits(before, [correction]);
            self.show_selection();
        }
        self.synced.set(Some(editor.revision()));
    }

    /// Show the editor's changes since the last sync. Returns whether there
    /// were any.
    fn sync(&self) -> bool {
        let editor = &self.editor;
        let revision = editor.revision();
        if self.synced.get() == Some(revision) {
            return false;
        }
        let changes = self.synced.get().and_then(|s| editor.changes_since(s));
        let text_changed = !matches!(&changes, Some(edits) if edits.is_empty());
        let view = self.view();
        if text_changed {
            view.call_void("beginAppEdits", "()V", &[]);
            match changes {
                Some(edits) => {
                    let text = view_text(view);
                    self.apply_edits(text, edits);
                }
                None => {
                    let length = utf16_len(&view_text(view));
                    apply_edit(view, 0..length, &self.text());
                }
            }
        }
        self.synced.set(Some(revision));
        self.show_selection();
        true
    }

    /// Apply `edits`, whose ranges are byte offsets into `text` as each finds
    /// it, to the native text, which currently reads `text`.
    fn apply_edits(&self, mut text: String, edits: impl IntoIterator<Item = Edit>) {
        for edit in edits {
            let range = utf16_range(&text, edit.range.clone());
            apply_edit(self.view(), range, &edit.text);
            text.replace_range(edit.range, &edit.text);
        }
    }

    fn show_selection(&self) {
        let range = self
            .editor
            .with_state_untracked(|state| utf16_range(&state.text, state.selection.range()));
        self.view().call_void(
            "applySelection",
            "(II)V",
            &[
                JValue::Int(range.start as jint),
                JValue::Int(range.end as jint),
            ],
        );
    }
}

fn apply_edit(view: &EditTextView, range: Range<usize>, text: &str) {
    let env = env();
    let string = crate::android::java::check(&env, env.new_string(text), "new_string");
    view.call_void(
        "applyEdit",
        "(IILjava/lang/String;)V",
        &[
            JValue::Int(range.start as jint),
            JValue::Int(range.end as jint),
            JValue::Object(&string),
        ],
    );
    let _ = env.delete_local_ref(string);
}

fn view_text(view: &EditTextView) -> String {
    let text = view
        .call_object("getText", "()Landroid/text/Editable;", &[])
        .expect("an EditText always has text");
    let string = text
        .call_object("toString", "()Ljava/lang/String;", &[])
        .expect("toString is never null");
    let mut env = env();
    let string = JString::from(env.new_local_ref(string.as_obj()).expect("local ref"));
    let result: String = env.get_string(&string).expect("Java string").into();
    let _ = env.delete_local_ref(string);
    result
}

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

/// UTF-16 offsets into `text`, as Java gives them, to byte offsets.
fn byte_range(text: &str, range: Range<usize>) -> Range<usize> {
    utf16_to_byte_offset(text, range.start)..utf16_to_byte_offset(text, range.end)
}

fn utf16_range(text: &str, range: Range<usize>) -> Range<usize> {
    byte_to_utf16_offset(text, range.start)..byte_to_utf16_offset(text, range.end)
}

/// The `handle` must come from [`TextInput::setup`] and not yet be released.
unsafe fn shared_from_handle<'a>(handle: jlong) -> &'a Shared {
    unsafe { &*(handle as *const Rc<Shared>) }
}

/// Java offsets for a range, ordered: a selection's anchor may come after its
/// focus.
fn ordered(start: jint, end: jint) -> Range<usize> {
    let (start, end) = (start.max(0) as usize, end.max(0) as usize);
    start.min(end)..start.max(end)
}

extern "system" fn native_replace(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    start: jint,
    end: jint,
    text: JString,
    composing: jboolean,
) -> jboolean {
    let text: String = env.get_string(&text).expect("Java string").into();
    let shared = unsafe { shared_from_handle(handle) };
    shared.replace(ordered(start, end), text, composing != 0) as jboolean
}

extern "system" fn native_selection_changed(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    start: jint,
    end: jint,
) {
    // Java gives the selection as (start, end) in anchor order; the editor's
    // range is what matters for the comparison.
    let shared = unsafe { shared_from_handle(handle) };
    shared.selection_changed(ordered(start, end));
}

extern "system" fn native_end_batch_edit(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    composing: jboolean,
) {
    unsafe { shared_from_handle(handle) }.end_batch_edit(composing != 0);
}

extern "system" fn native_focus_changed(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    focused: jboolean,
) {
    if let Some(report) = unsafe { shared_from_handle(handle) }.report_focus.get() {
        report(focused != 0);
    }
}

extern "system" fn native_submit(_env: JNIEnv, _class: JClass, handle: jlong) {
    if let Some(submit) = &unsafe { shared_from_handle(handle) }.submit {
        submit();
    }
}

extern "system" fn native_release(_env: JNIEnv, _class: JClass, handle: jlong) {
    drop(unsafe { Box::from_raw(handle as *mut Rc<Shared>) });
}

pub(crate) fn register_natives(env: &mut JNIEnv) {
    register(
        env,
        CLASS,
        &[
            (
                "nativeReplace",
                "(JIILjava/lang/String;Z)Z",
                native_replace as *mut c_void,
            ),
            (
                "nativeSelectionChanged",
                "(JII)V",
                native_selection_changed as *mut c_void,
            ),
            (
                "nativeEndBatchEdit",
                "(JZ)V",
                native_end_batch_edit as *mut c_void,
            ),
            (
                "nativeFocusChanged",
                "(JZ)V",
                native_focus_changed as *mut c_void,
            ),
            ("nativeSubmit", "(J)V", native_submit as *mut c_void),
            ("nativeRelease", "(J)V", native_release as *mut c_void),
        ],
    );
}

impl Component for TextInput {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        let Self {
            editor,
            font_size,
            color,
            placeholder_color,
            focus,
            single_line,
            secure,
            submit,
            keyboard,
            placeholder,
            enabled,
            read_only,
            modifier,
        } = *self;

        let (return_key, submit) = match submit {
            Some((key, callback)) => (key, Some(callback)),
            None => (ReturnKey::Default, None),
        };
        let shared = Rc::new(Shared {
            editor,
            single_line,
            submit,
            view: OnceCell::new(),
            report_focus: OnceCell::new(),
            synced: Cell::new(None),
            overridden: Cell::new(false),
        });

        let view = NativeView::from_parts(
            {
                let shared = shared.clone();
                move |ctx| {
                    // Freed by `release()` on cleanup.
                    let handle = Box::into_raw(Box::new(shared.clone()));
                    let view = EditTextView(JavaObject::construct(
                        CLASS,
                        "(Landroid/content/Context;J)V",
                        &[
                            JValue::Object(super::activity(ctx).as_obj()),
                            JValue::Long(handle as jlong),
                        ],
                    ));
                    let _ = shared.view.set(view.clone());
                    let view_ = view.clone();
                    ctx.on_cleanup(move || view_.call_void("release", "()V", &[]));
                    view
                }
            },
            Into::into,
            |_, _| {},
            modifier,
            &VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);

        if single_line {
            let key = match return_key {
                ReturnKey::Default => 0,
                ReturnKey::Done => 6,
                ReturnKey::Next => 5,
                ReturnKey::Search => 3,
                ReturnKey::Send => 4,
                ReturnKey::Go => 2,
            };
            view.call_void("setInputSingleLine", "(I)V", &[JValue::Int(key)]);
        }

        if secure {
            view.call_void("setSecureInput", "()V", &[]);
        } else if keyboard != KeyboardType::Default {
            let hint = match keyboard {
                KeyboardType::Default => 0,
                KeyboardType::Email => 1,
                KeyboardType::Number => 2,
                KeyboardType::Decimal => 3,
                KeyboardType::Phone => 4,
                KeyboardType::Url => 5,
            };
            view.call_void("setInputHint", "(I)V", &[JValue::Int(hint)]);
        }

        if enabled.is_some() || read_only.is_some() {
            let view = view.clone();
            ctx.create_effect(move |_, _| {
                let enabled = enabled.as_ref().is_none_or(|signal| signal.read());
                let read_only = read_only.as_ref().is_some_and(|signal| signal.read());
                view.call_void(
                    "setInputAccess",
                    "(ZZ)V",
                    &[JValue::Bool(enabled.into()), JValue::Bool(read_only.into())],
                );
            });
        }

        if let Some(focus) = focus {
            let focus_view = view.clone();
            if let Some(report) = focus.bind(ctx, move |focused| {
                focus_view.call_void("setInputFocused", "(Z)V", &[JValue::Bool(focused.into())]);
            }) {
                report(view.call("hasFocus", "()Z", &[]).z().expect("boolean"));
                let _ = shared.report_focus.set(Box::new(report));
            }
        }

        if let Some(placeholder) = placeholder {
            let view = view.clone();
            ctx.create_effect(move |_, _| view.set_text("setHint", &placeholder.read()));
        }

        if let Some(font_size) = font_size {
            let view = view.clone();
            ctx.create_effect(move |_, _| {
                // Size in `sp`, so the user's font scale is respected.
                view.call_void(
                    "setTextSize",
                    "(F)V",
                    &[JValue::Float(font_size.read() as f32)],
                );
            });
        }

        let theme = crate::widgets::use_theme(ctx);
        if let Some(color) = color {
            let view = view.clone();
            ctx.create_effect(move |_, _| {
                let argb = super::label::native_color(&view, color.read());
                super::label::apply_color_state_list(&view, "setTextColor", argb, 0.38);
            });
        } else if let Some(theme) = theme.clone() {
            let view = view.clone();
            ctx.create_effect(move |_, _| {
                let argb = super::label::native_color(&view, theme.read().colors.text_primary);
                super::label::apply_color_state_list(&view, "setTextColor", argb, 0.38);
            });
        }

        if let Some(placeholder_color) = placeholder_color {
            let view = view.clone();
            ctx.create_effect(move |_, _| {
                let argb = super::label::native_color(&view, placeholder_color.read());
                view.call_void("setHintTextColor", "(I)V", &[JValue::Int(argb as i32)]);
            });
        } else if let Some(theme) = theme {
            ctx.create_effect(move |_, _| {
                let argb = super::label::native_color(&view, theme.read().colors.text_secondary);
                view.call_void("setHintTextColor", "(I)V", &[JValue::Int(argb as i32)]);
            });
        }

        ctx.create_effect(move |_, _| {
            shared.editor.with_state(|_| ());
            shared.sync();
        });
    }
}

impl WithModifier for TextInput {
    fn modifier(mut self, modifier: Modifier) -> Self {
        self.modifier = modifier;
        self
    }
}

impl crate::widgets::TextInput for TextInput {
    fn new(editor: TextEditor) -> Self {
        Self {
            editor,
            font_size: None,
            color: None,
            placeholder_color: None,
            focus: None,
            single_line: false,
            secure: false,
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
        self.font_size.replace(Box::new(size));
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
