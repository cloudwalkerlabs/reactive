//! `TextInput` on AppKit: an `NSTextView` that projects a [`TextEditor`].
//!
//! The view is its own delegate. Every edit reaches
//! `textView:shouldChangeTextInRange:replacementString:` before it lands, where
//! the editor accepts, rejects or replaces it; every selection change reaches
//! `textView:willChangeSelectionFromCharacterRange:toCharacterRange:`, where
//! the editor picks the selection to show. Marked text is proposed as a
//! composition (the `setMarkedText:` override flags it), and the editor's
//! verdict on the whole composition is applied once it is committed.
//!
//! Changes the app makes to the editor are replayed into the view as range
//! edits by an effect. Native undo is off.

use super::flex::invalidate_layout;
use crate::encoding::{byte_to_utf16_offset, utf16_to_byte_offset};
use crate::widgets::text_input::contains_line_break;
use crate::widgets::{
    Edit, EditOrigin, FocusHandle, Modifier, NativeView, ReturnKey, Selection, TextEditor,
    WithModifier,
};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSColor, NSFont, NSFontAttributeName, NSForegroundColorAttributeName, NSTextDelegate,
    NSTextInputClient, NSTextView, NSTextViewDelegate,
};
use objc2_foundation::{NSDictionary, NSNotification, NSObjectProtocol, NSRange, NSRect, NSString};
use reactive_core::{Component, SetupContext, Signal};
use std::cell::{Cell, OnceCell, RefCell};
use std::ops::Range;

pub struct TextInput {
    editor: TextEditor,
    font_size: Option<Box<dyn Signal<Value = f64>>>,
    color: Option<Box<dyn Signal<Value = crate::widgets::Color>>>,
    placeholder_color: Option<Box<dyn Signal<Value = crate::widgets::Color>>>,
    focus: Option<FocusHandle>,
    single_line: bool,
    submit: Option<(ReturnKey, Box<dyn Fn()>)>,
    placeholder: Option<Box<dyn Signal<Value = String>>>,
    enabled: Option<Box<dyn Signal<Value = bool>>>,
    read_only: Option<Box<dyn Signal<Value = bool>>>,
    modifier: Modifier,
}

pub type TextView = TextInput;

struct Shared {
    editor: TextEditor,
    single_line: bool,
    submit: Option<Box<dyn Fn()>>,
    /// The editor revision the view shows. `None` until the first sync.
    synced: Cell<Option<u64>>,
    /// Set while we change the view ourselves, so its callbacks stay quiet.
    applying: Cell<bool>,
    /// Set while the input method is setting marked text.
    marking: Cell<bool>,
}

#[derive(Default)]
struct Ivars {
    shared: OnceCell<Shared>,
    report_focus: OnceCell<Box<dyn Fn(bool)>>,
    placeholder: RefCell<Option<Retained<NSString>>>,
    placeholder_color: RefCell<Option<Retained<NSColor>>>,
}

define_class!(
    #[unsafe(super(NSTextView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Ivars]
    #[name = "ReactiveTextView"]
    struct ReactiveTextView;

    unsafe impl NSObjectProtocol for ReactiveTextView {}

    impl ReactiveTextView {
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, rect: NSRect) {
            unsafe { let _: () = msg_send![super(self), drawRect: rect]; }
            let placeholder = self.ivars().placeholder.borrow();
            if let Some(placeholder) = placeholder.as_ref()
                && self.string().is_empty()
            {
                let mut point = self.textContainerOrigin();
                if let Some(container) = unsafe { self.textContainer() } {
                    point.x += container.lineFragmentPadding();
                }
                let color = self
                    .ivars()
                    .placeholder_color
                    .borrow()
                    .clone()
                    .unwrap_or_else(NSColor::placeholderTextColor);
                let font = self.font().unwrap_or_else(|| NSFont::systemFontOfSize(NSFont::systemFontSize()));
                let attrs = unsafe {
                    NSDictionary::from_slices(
                        &[NSForegroundColorAttributeName, NSFontAttributeName],
                        &[&*color as &AnyObject, &*font as &AnyObject],
                    )
                };
                unsafe { let _: () = msg_send![placeholder, drawAtPoint: point, withAttributes: &*attrs]; }
            }
        }

        #[unsafe(method(becomeFirstResponder))]
        fn become_first_responder(&self) -> bool {
            let focused = unsafe { msg_send![super(self), becomeFirstResponder] };
            if focused && let Some(report) = self.ivars().report_focus.get() {
                report(true);
            }
            focused
        }

        #[unsafe(method(resignFirstResponder))]
        fn resign_first_responder(&self) -> bool {
            let resigned = unsafe { msg_send![super(self), resignFirstResponder] };
            if resigned && let Some(report) = self.ivars().report_focus.get() {
                report(false);
            }
            resigned
        }


        #[unsafe(method(setMarkedText:selectedRange:replacementRange:))]
        unsafe fn set_marked_text(
            &self,
            string: &AnyObject,
            selected: NSRange,
            replacement: NSRange,
        ) {
            let shared = self.shared();
            let was_marking = shared.marking.replace(true);
            unsafe {
                let _: () = msg_send![
                    super(self),
                    setMarkedText: string,
                    selectedRange: selected,
                    replacementRange: replacement
                ];
            }
            shared.marking.set(was_marking);
            // Setting empty marked text cancels the composition without a
            // text change, so there is no `textDidChange:` to end it.
            if !self.hasMarkedText() {
                self.end_composition();
            }
        }

        #[unsafe(method(unmarkText))]
        fn unmark_text(&self) {
            unsafe {
                let _: () = msg_send![super(self), unmarkText];
            }
            self.end_composition();
        }
    }

    unsafe impl NSTextDelegate for ReactiveTextView {
        #[unsafe(method(textDidChange:))]
        fn text_did_change(&self, _notification: &NSNotification) {
            if !self.hasMarkedText() {
                self.end_composition();
            }
        }
    }

    unsafe impl NSTextViewDelegate for ReactiveTextView {
        #[unsafe(method(textView:shouldChangeTextInRange:replacementString:))]
        fn should_change_text(
            &self,
            _text_view: &NSTextView,
            range: NSRange,
            replacement: Option<&NSString>,
        ) -> bool {
            self.propose_edit(range, replacement)
        }

        #[unsafe(method(textView:doCommandBySelector:))]
        fn do_command(&self, _view: &NSTextView, command: Sel) -> bool {
            let shared = self.shared();
            if !shared.single_line || self.hasMarkedText() || !self.isEditable() {
                false
            } else if command == sel!(insertNewline:) {
                if let Some(submit) = &shared.submit {
                    submit();
                }
                true
            } else {
                command == sel!(insertNewlineIgnoringFieldEditor:)
                    || command == sel!(insertLineBreak:)
            }
        }

        #[unsafe(method(textView:willChangeSelectionFromCharacterRange:toCharacterRange:))]
        fn will_change_selection(
            &self,
            _text_view: &NSTextView,
            _old: NSRange,
            new: NSRange,
        ) -> NSRange {
            let shared = self.shared();
            if shared.applying.get() {
                return new;
            }
            if self.sync() {
                return self.model_selection();
            }
            let editor = &shared.editor;
            let proposed = editor.with_state_untracked(|state| {
                let range = byte_range(&state.text, new);
                Selection::new(range.start, range.end)
            });
            let decided = editor.propose_selection(proposed);
            shared.synced.set(Some(editor.revision()));
            editor.with_state_untracked(|state| utf16_range(&state.text, decided.range()))
        }
    }
);

impl ReactiveTextView {
    fn new(
        mtm: MainThreadMarker,
        editor: TextEditor,
        single_line: bool,
        submit: Option<Box<dyn Fn()>>,
    ) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Ivars::default());
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        let _ = this.ivars().shared.set(Shared {
            editor,
            single_line,
            submit,
            synced: Cell::new(None),
            applying: Cell::new(false),
            marking: Cell::new(false),
        });
        if single_line && let Some(container) = unsafe { this.textContainer() } {
            container.setMaximumNumberOfLines(1);
        }
        this.setRichText(false);
        this.setAllowsUndo(false);
        this.setDelegate(Some(ProtocolObject::from_ref(&*this)));
        this
    }

    fn has_keyboard_focus(&self) -> bool {
        self.window()
            .and_then(|window| window.firstResponder())
            .is_some_and(|responder| Retained::as_ptr(&responder).cast::<Self>() == self)
    }

    fn propose_edit(&self, range: NSRange, replacement: Option<&NSString>) -> bool {
        let shared = self.shared();
        if shared.applying.get() {
            return true;
        }
        // Attribute-only changes have no replacement string.
        let Some(replacement) = replacement else {
            return true;
        };
        if shared.single_line && contains_line_break(&replacement.to_string()) {
            return false;
        }
        // An app edit the effect has not shown yet: show it, and drop
        // this edit, whose range refers to the old text.
        if self.sync() {
            return false;
        }

        let editor = &shared.editor;
        let proposed = editor.with_state_untracked(|state| {
            Edit::new(byte_range(&state.text, range), replacement.to_string())
        });
        let origin = if shared.marking.get() || self.hasMarkedText() {
            EditOrigin::Composition
        } else {
            EditOrigin::User
        };

        // The text before the edit, in case we apply a different one.
        let before = self.string().to_string();
        let decided = editor.propose_edit(proposed.clone(), origin);
        shared.synced.set(Some(editor.revision()));

        match decided {
            Some(edit) if edit == proposed => true,
            None => false,
            Some(edit) => {
                self.apply_edits(before, [edit]);
                self.show_selection();
                false
            }
        }
    }

    fn shared(&self) -> &Shared {
        self.ivars().shared.get().expect("set in new")
    }

    /// Show the editor's changes since the last sync. Returns whether there
    /// were any.
    fn sync(&self) -> bool {
        let shared = self.shared();
        let editor = &shared.editor;
        let revision = editor.revision();
        if shared.synced.get() == Some(revision) {
            return false;
        }

        let applying = shared.applying.replace(true);
        if self.hasMarkedText() {
            // The app changed the text under a composition: tell the input
            // method before the marked text moves.
            if let Some(context) = self.inputContext() {
                context.discardMarkedText();
            }
            unsafe {
                let _: () = msg_send![super(self), unmarkText];
            }
        }

        match shared.synced.get().and_then(|s| editor.changes_since(s)) {
            Some(edits) => self.apply_edits(self.string().to_string(), edits),
            None => {
                let text = editor.with_state_untracked(|state| state.text.clone());
                self.setString(&NSString::from_str(&text));
            }
        }
        shared.applying.set(applying);
        shared.synced.set(Some(revision));
        self.show_selection();
        invalidate_layout(self);
        true
    }

    /// Apply `edits`, whose ranges are byte offsets into `text` as each finds
    /// it, to the native text, which currently reads `text`.
    fn apply_edits(&self, mut text: String, edits: impl IntoIterator<Item = Edit>) {
        let shared = self.shared();
        let applying = shared.applying.replace(true);
        for edit in edits {
            let range = utf16_range(&text, edit.range.clone());
            self.replaceCharactersInRange_withString(range, &NSString::from_str(&edit.text));
            text.replace_range(edit.range, &edit.text);
        }
        shared.applying.set(applying);
    }

    fn model_selection(&self) -> NSRange {
        self.shared()
            .editor
            .with_state_untracked(|state| utf16_range(&state.text, state.selection.range()))
    }

    fn show_selection(&self) {
        let shared = self.shared();
        let range = self.model_selection();
        let applying = shared.applying.replace(true);
        self.setSelectedRange(range);
        shared.applying.set(applying);
    }

    fn end_composition(&self) {
        let shared = self.shared();
        if shared.applying.get() {
            return;
        }
        // Show any app edit the effect has not shown yet (it may have ended
        // the composition itself), so `synced` below only covers changes the
        // view has applied.
        self.sync();
        let editor = &shared.editor;
        let before = self.string().to_string();
        if let Some(correction) = editor.end_composition() {
            self.apply_edits(before, [correction]);
            self.show_selection();
        }
        shared.synced.set(Some(editor.revision()));
    }
}

fn byte_range(text: &str, range: NSRange) -> Range<usize> {
    utf16_to_byte_offset(text, range.location)
        ..utf16_to_byte_offset(text, range.location + range.length)
}

fn utf16_range(text: &str, range: Range<usize>) -> NSRange {
    let start = byte_to_utf16_offset(text, range.start);
    NSRange::new(start, byte_to_utf16_offset(text, range.end) - start)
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
            submit,
            placeholder,
            enabled,
            read_only,
            modifier,
        } = *self;

        let on_submit = submit.map(|(_, callback)| callback);
        let text_view = NativeView::from_parts(
            move |_| {
                ReactiveTextView::new(
                    MainThreadMarker::new().unwrap(),
                    editor,
                    single_line,
                    on_submit,
                )
            },
            |v| v.into_super().into_super().into_super(),
            |_, _| {},
            modifier,
            &super::VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);

        if enabled.is_some() || read_only.is_some() {
            let view = text_view.clone();
            ctx.create_effect(move |_, _| {
                let enabled = enabled.as_ref().is_none_or(|signal| signal.read());
                let read_only = read_only.as_ref().is_some_and(|signal| signal.read());
                if !enabled
                    && view.has_keyboard_focus()
                    && let Some(window) = view.window()
                {
                    window.makeFirstResponder(None);
                }
                view.setEditable(enabled && !read_only);
                view.setSelectable(enabled);
            });
        }

        if let Some(focus) = focus {
            let view = text_view.clone();
            let apply = move |focused| {
                if let Some(window) = view.window() {
                    if focused {
                        window.makeFirstResponder(Some(&view));
                    } else if view.has_keyboard_focus() {
                        window.makeFirstResponder(None);
                    }
                }
            };
            if let Some(report) = focus.bind(ctx, apply) {
                report(text_view.has_keyboard_focus());
                let _ = text_view.ivars().report_focus.set(Box::new(report));
            }
        }

        if let Some(font_size) = font_size {
            let text_view = text_view.clone();
            ctx.create_effect(move |_, _| {
                text_view.setFont(Some(&NSFont::systemFontOfSize(font_size.read())));
                invalidate_layout(&text_view);
            });
        }

        let theme = crate::widgets::use_theme(ctx);
        if let Some(color) = color {
            let view = text_view.clone();
            view.setDrawsBackground(false);
            ctx.create_effect(move |_, _| {
                let c = super::label::native_color(color.read());
                view.setTextColor(Some(&c));
                view.setInsertionPointColor(Some(&c));
            });
        } else if let Some(theme) = theme.clone() {
            let view = text_view.clone();
            view.setDrawsBackground(false);
            ctx.create_effect(move |_, _| {
                let c = super::label::native_color(theme.read().colors.text_primary);
                view.setTextColor(Some(&c));
                view.setInsertionPointColor(Some(&c));
            });
        }

        if let Some(placeholder_color) = placeholder_color {
            let view = text_view.clone();
            ctx.create_effect(move |_, _| {
                *view.ivars().placeholder_color.borrow_mut() =
                    Some(super::label::native_color(placeholder_color.read()));
                view.setNeedsDisplay(true);
            });
        } else if let Some(theme) = theme {
            let view = text_view.clone();
            ctx.create_effect(move |_, _| {
                *view.ivars().placeholder_color.borrow_mut() = Some(super::label::native_color(
                    theme.read().colors.text_secondary,
                ));
                view.setNeedsDisplay(true);
            });
        }

        if let Some(placeholder) = placeholder {
            let view = text_view.clone();
            ctx.create_effect(move |_, _| {
                let value = placeholder.read();
                *view.ivars().placeholder.borrow_mut() =
                    (!value.is_empty()).then(|| NSString::from_str(&value));
                view.setNeedsDisplay(true);
            });
        }

        let view = text_view.clone();
        ctx.create_effect(move |_, _| {
            view.shared().editor.with_state(|_| ());
            if view.sync() && view.ivars().placeholder.borrow().is_some() {
                view.setNeedsDisplay(true);
            }
        });

        ctx.on_cleanup(move || text_view.setDelegate(None));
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
            submit: None,
            placeholder: None,
            enabled: None,
            read_only: None,
            modifier: Modifier::default(),
        }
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
