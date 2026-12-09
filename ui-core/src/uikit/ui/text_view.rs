//! `TextInput` on UIKit: a `UITextView` that projects a [`TextEditor`].
//!
//! The view is its own delegate. Every edit reaches
//! `textView:shouldChangeTextInRange:replacementText:` before it lands, where
//! the editor accepts, rejects or replaces it. UIKit has no "will change"
//! hook for the selection, so `textViewDidChangeSelection:` proposes the new
//! selection and corrects it straight away if the editor picks another.
//!
//! Marked text is proposed as a composition. Some input methods set marked
//! text without asking the delegate, so the `setMarkedText:selectedRange:`
//! override also proposes whatever change it made that the delegate did not
//! see. The editor's verdict on the whole composition is applied once it is
//! committed.
//!
//! Changes the app makes to the editor are replayed into the view as range
//! edits by an effect, and the input delegate is told about them so the
//! input method drops any state that refers to the old text. Native undo is
//! off: the view has no undo manager.

use super::flex::invalidate_layout;
use crate::encoding::{byte_to_utf16_offset, utf16_to_byte_offset};
use crate::widgets::text_input::contains_line_break;
use crate::widgets::{
    Edit, EditOrigin, FocusHandle, KeyboardType, Modifier, NativeView, ReturnKey, Selection,
    TextEditor, WithModifier,
};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_foundation::{NSObjectProtocol, NSPoint, NSRange, NSString};
use objc2_ui_kit::{
    UIColor, UIFont, UIKeyboardType, UILabel, UIReturnKeyType, UIScrollViewDelegate, UITextInput,
    UITextInputDelegate, UITextView, UITextViewDelegate,
};
use reactive_core::{Component, SetupContext, Signal};
use std::cell::{Cell, OnceCell};
use std::ops::Range;

pub struct TextInput {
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
    /// Set when the delegate saw an edit while marked text was being set.
    proposed_while_marking: Cell<bool>,
    /// Defer selection and composition callbacks until native insertion returns.
    inserting: Cell<bool>,
    pasting: Cell<bool>,
}

struct Ivars {
    shared: OnceCell<Shared>,
    report_focus: OnceCell<Box<dyn Fn(bool)>>,
    keyboard: UIKeyboardType,
    return_key: UIReturnKeyType,
}

define_class!(
    #[unsafe(super(UITextView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Ivars]
    #[name = "ReactiveTextView"]
    struct ReactiveTextView;

    unsafe impl NSObjectProtocol for ReactiveTextView {}

    impl ReactiveTextView {
        #[unsafe(method(keyboardType))]
        fn keyboard_type(&self) -> UIKeyboardType {
            self.ivars().keyboard
        }

        #[unsafe(method(returnKeyType))]
        fn return_key_type(&self) -> UIReturnKeyType {
            self.ivars().return_key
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


        /// No undo manager, so shake-to-undo and the undo keys have nothing
        /// to replay behind the editor's back.
        #[unsafe(method(undoManager))]
        fn undo_manager(&self) -> *mut AnyObject {
            std::ptr::null_mut()
        }

        #[unsafe(method(paste:))]
        fn paste(&self, sender: Option<&AnyObject>) {
            let shared = self.shared();
            let was_pasting = shared.pasting.replace(true);
            unsafe { let _: () = msg_send![super(self), paste: sender]; }
            shared.pasting.set(was_pasting);
        }

        #[unsafe(method(insertText:))]
        fn insert_text(&self, text: &NSString) {
            let shared = self.shared();
            if shared.applying.get() || shared.inserting.get() {
                unsafe { let _: () = msg_send![super(self), insertText: text]; }
                return;
            }

            if self.handle_single_line_break(text) {
                return;
            }

            self.sync();
            let composing = self.markedTextRange().is_some();
            let before = self.text().to_string();
            #[allow(deprecated)] // `selectedRanges` needs iOS 26.
            let selection = self.selectedRange();
            shared.inserting.set(true);
            unsafe { let _: () = msg_send![super(self), insertText: text]; }
            shared.inserting.set(false);

            // UIKit can insert through UIKeyInput without invoking its delegate.
            // Reconcile against the current model so delegate-mediated edits
            // still pass through the filter exactly once.
            let actual = self.text().to_string();
            let expected = shared.editor.with_state_untracked(|state| state.text.clone());
            if let Some(mut edit) = Edit::between(&expected, &actual) {
                if !composing && expected == before {
                    // Prefer the actual selection for insertions among repeated
                    // characters, where a text diff alone cannot place the caret.
                    let range = byte_range(&before, selection);
                    let inserted = text.to_string();
                    if actual.strip_prefix(&before[..range.start])
                        .and_then(|tail| tail.strip_suffix(&before[range.end..]))
                        == Some(inserted.as_str())
                    {
                        edit = Edit::new(range, inserted);
                    }
                }
                let origin = if composing { EditOrigin::Composition } else { EditOrigin::User };
                shared.editor.propose_edit(edit, origin);
                shared.synced.set(Some(shared.editor.revision()));
                let decided = shared.editor.with_state_untracked(|state| state.text.clone());
                if let Some(correction) = Edit::between(&actual, &decided) {
                    self.apply_edits(actual, [correction]);
                }
                self.show_selection();
            }
            if self.text().to_string() != before {
                invalidate_layout(self);
            }
            if self.markedTextRange().is_none() {
                self.end_composition();
            }
        }

        #[unsafe(method(setMarkedText:selectedRange:))]
        fn set_marked_text(&self, string: Option<&NSString>, selected: NSRange) {
            let shared = self.shared();
            if shared.applying.get() {
                unsafe {
                    let _: () = msg_send![super(self), setMarkedText: string, selectedRange: selected];
                }
                return;
            }
            // An app edit not shown yet: show it first, so the marked text
            // lands in the text the editor has.
            self.sync();

            let before = self.text().to_string();
            let was_marking = shared.marking.replace(true);
            let was_proposed = shared.proposed_while_marking.replace(false);
            unsafe {
                let _: () = msg_send![super(self), setMarkedText: string, selectedRange: selected];
            }
            let proposed = shared.proposed_while_marking.replace(was_proposed);
            shared.marking.set(was_marking);

            if !proposed {
                // The input method changed the text without asking the
                // delegate. Compositions are accepted while marked, so
                // tell the editor what changed.
                let after = self.text().to_string();
                if let Some(edit) = Edit::between(&before, &after) {
                    let editor = &shared.editor;
                    editor.propose_edit(edit, EditOrigin::Composition);
                    shared.synced.set(Some(editor.revision()));
                }
            }
            // Setting empty marked text cancels the composition without a
            // text change, so there is no `textViewDidChange:` to end it.
            if self.markedTextRange().is_none() {
                self.end_composition();
            }
        }

        #[unsafe(method(unmarkText))]
        fn unmark_text(&self) {
            unsafe {
                let _: () = msg_send![super(self), unmarkText];
            }
            if !self.shared().inserting.get() {
                self.end_composition();
            }
        }
    }

    unsafe impl UIScrollViewDelegate for ReactiveTextView {}

    unsafe impl UITextViewDelegate for ReactiveTextView {
        #[unsafe(method(textView:shouldChangeTextInRange:replacementText:))]
        fn should_change_text(
            &self,
            _text_view: &UITextView,
            range: NSRange,
            replacement: &NSString,
        ) -> bool {
            self.propose_edit(range, replacement)
        }

        #[unsafe(method(textViewDidChange:))]
        fn text_did_change(&self, _text_view: &UITextView) {
            if self.shared().applying.get() || self.shared().inserting.get() {
                return;
            }
            if self.markedTextRange().is_none() {
                self.end_composition();
            }
            invalidate_layout(self);
        }

        #[unsafe(method(textViewDidChangeSelection:))]
        fn did_change_selection(&self, _text_view: &UITextView) {
            let shared = self.shared();
            if shared.applying.get() || shared.inserting.get() {
                return;
            }
            if self.sync() {
                return;
            }
            let editor = &shared.editor;
            #[allow(deprecated)] // `selectedRanges` needs iOS 26.
            let shown = self.selectedRange();
            let proposed = editor.with_state_untracked(|state| {
                let range = byte_range(&state.text, shown);
                Selection::new(range.start, range.end)
            });
            let decided = editor.propose_selection(proposed);
            shared.synced.set(Some(editor.revision()));
            let decided =
                editor.with_state_untracked(|state| utf16_range(&state.text, decided.range()));
            if decided != shown {
                self.show_selection();
            }
        }
    }
);

impl ReactiveTextView {
    fn new(
        mtm: MainThreadMarker,
        editor: TextEditor,
        single_line: bool,
        submit: Option<Box<dyn Fn()>>,
        keyboard: UIKeyboardType,
        return_key: UIReturnKeyType,
    ) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Ivars {
            shared: OnceCell::new(),
            report_focus: OnceCell::new(),
            keyboard,
            return_key,
        });
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        let _ = this.ivars().shared.set(Shared {
            editor,
            single_line,
            submit,
            synced: Cell::new(None),
            applying: Cell::new(false),
            marking: Cell::new(false),
            proposed_while_marking: Cell::new(false),
            inserting: Cell::new(false),
            pasting: Cell::new(false),
        });
        unsafe { this.setDelegate(Some(ProtocolObject::from_ref(&*this))) };
        this
    }

    fn handle_single_line_break(&self, replacement: &NSString) -> bool {
        let shared = self.shared();
        if !shared.single_line {
            return false;
        }
        let replacement = replacement.to_string();
        if !contains_line_break(&replacement) {
            return false;
        }
        if !shared.pasting.get()
            && self.markedTextRange().is_none()
            && matches!(replacement.as_str(), "\n" | "\r")
            && let Some(submit) = &shared.submit
        {
            submit();
        }
        true
    }

    fn propose_edit(&self, range: NSRange, replacement: &NSString) -> bool {
        let shared = self.shared();
        if shared.applying.get() {
            return true;
        }
        if self.handle_single_line_break(replacement) {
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
        let origin = if shared.marking.get() || self.markedTextRange().is_some() {
            shared.proposed_while_marking.set(true);
            EditOrigin::Composition
        } else {
            EditOrigin::User
        };

        // The text before the edit, in case we apply a different one.
        let before = self.text().to_string();
        let decided = editor.propose_edit(proposed.clone(), origin);
        shared.synced.set(Some(editor.revision()));

        match decided {
            Some(edit) if edit == proposed => true,
            None => false,
            Some(edit) => {
                self.apply_edits(before, [edit]);
                self.show_selection();
                invalidate_layout(self);
                false
            }
        }
    }

    fn shared(&self) -> &Shared {
        self.ivars().shared.get().expect("set in new")
    }

    fn input_delegate(&self) -> Option<Retained<ProtocolObject<dyn UITextInputDelegate>>> {
        self.inputDelegate()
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

        let changes = shared.synced.get().and_then(|s| editor.changes_since(s));
        let text_changed = !matches!(&changes, Some(edits) if edits.is_empty());
        let has_composition = editor.with_state_untracked(|state| state.composition.is_some());

        let applying = shared.applying.replace(true);
        // Tell the input method when the text is changing under it, so it
        // drops its marked text and anything else that refers to the old text.
        // A selection-only sync leaves marked text alone so UIKit and the
        // editor agree on whether a composition is still open.
        let delegate = self.input_delegate();
        let view: &UITextView = self;
        let this = ProtocolObject::<dyn UITextInput>::from_ref(view);
        if let Some(delegate) = &delegate {
            delegate.selectionWillChange(Some(this));
            if text_changed {
                delegate.textWillChange(Some(this));
            }
        }
        if (text_changed || !has_composition) && self.markedTextRange().is_some() {
            unsafe {
                let _: () = msg_send![super(self), unmarkText];
            }
        }

        if text_changed {
            match changes {
                Some(edits) => self.apply_edits(self.text().to_string(), edits),
                None => {
                    let text = editor.with_state_untracked(|state| state.text.clone());
                    self.setText(Some(&NSString::from_str(&text)));
                }
            }
        }
        shared.synced.set(Some(revision));
        self.show_selection();
        if let Some(delegate) = &delegate {
            if text_changed {
                delegate.textDidChange(Some(this));
            }
            delegate.selectionDidChange(Some(this));
        }
        shared.applying.set(applying);
        if text_changed {
            invalidate_layout(self);
        } else if has_composition && self.markedTextRange().is_none() {
            // Moving the selection can make UIKit drop marked text while
            // `applying` suppressed `unmarkText`: finish the composition so
            // the editor does not keep a stale one open.
            self.end_composition();
        }
        true
    }

    /// Apply `edits`, whose ranges are byte offsets into `text` as each finds
    /// it, to the native text, which currently reads `text`.
    fn apply_edits(&self, mut text: String, edits: impl IntoIterator<Item = Edit>) {
        let shared = self.shared();
        let applying = shared.applying.replace(true);
        for edit in edits {
            let range = utf16_range(&text, edit.range.clone());
            if let Some(range) = self.text_range(range) {
                self.replaceRange_withText(&range, &NSString::from_str(&edit.text));
            }
            text.replace_range(edit.range, &edit.text);
        }
        shared.applying.set(applying);
    }

    fn text_range(&self, range: NSRange) -> Option<Retained<objc2_ui_kit::UITextRange>> {
        let start = self.beginningOfDocument();
        let from = self.positionFromPosition_offset(&start, range.location as isize)?;
        let to = self.positionFromPosition_offset(&from, range.length as isize)?;
        self.textRangeFromPosition_toPosition(&from, &to)
    }

    fn show_selection(&self) {
        let shared = self.shared();
        let range = shared
            .editor
            .with_state_untracked(|state| utf16_range(&state.text, state.selection.range()));
        let applying = shared.applying.replace(true);
        #[allow(deprecated)] // `selectedRanges` needs iOS 26.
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
        let before = self.text().to_string();
        if let Some(correction) = editor.end_composition() {
            self.apply_edits(before, [correction]);
            self.show_selection();
            invalidate_layout(self);
        }
        shared.synced.set(Some(editor.revision()));
    }
}

fn byte_range(text: &str, range: NSRange) -> Range<usize> {
    utf16_to_byte_offset(text, range.location)
        ..utf16_to_byte_offset(text, range.location.saturating_add(range.length))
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
            keyboard,
            placeholder,
            enabled,
            read_only,
            modifier,
        } = *self;

        let (return_key, on_submit) = match submit {
            Some((key, callback)) => (key, Some(callback)),
            None => (ReturnKey::Default, None),
        };
        let return_key = match return_key {
            ReturnKey::Default => UIReturnKeyType::Default,
            ReturnKey::Done => UIReturnKeyType::Done,
            ReturnKey::Next => UIReturnKeyType::Next,
            ReturnKey::Search => UIReturnKeyType::Search,
            ReturnKey::Send => UIReturnKeyType::Send,
            ReturnKey::Go => UIReturnKeyType::Go,
        };
        let keyboard = match keyboard {
            KeyboardType::Default => UIKeyboardType::Default,
            KeyboardType::Email => UIKeyboardType::EmailAddress,
            KeyboardType::Number => UIKeyboardType::NumberPad,
            KeyboardType::Decimal => UIKeyboardType::DecimalPad,
            KeyboardType::Phone => UIKeyboardType::PhonePad,
            KeyboardType::Url => UIKeyboardType::URL,
        };
        let text_view = NativeView::from_parts(
            move |_| {
                ReactiveTextView::new(
                    MainThreadMarker::new().unwrap(),
                    editor,
                    single_line,
                    on_submit,
                    keyboard,
                    return_key,
                )
            },
            |v| v.into_super().into_super().into_super(),
            |_, _| {},
            modifier,
            &super::VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);

        if single_line {
            text_view.textContainer().setMaximumNumberOfLines(1);
        }

        if enabled.is_some() || read_only.is_some() {
            let view = text_view.clone();
            ctx.create_effect(move |_, _| {
                let enabled = enabled.as_ref().is_none_or(|signal| signal.read());
                let read_only = read_only.as_ref().is_some_and(|signal| signal.read());
                if !enabled {
                    view.resignFirstResponder();
                }
                view.setUserInteractionEnabled(enabled);
                view.setEditable(enabled && !read_only);
                view.setSelectable(enabled);
            });
        }

        if let Some(focus) = focus {
            let view = text_view.clone();
            let apply = move |focused| {
                if focused {
                    view.becomeFirstResponder();
                } else {
                    view.resignFirstResponder();
                }
            };
            if let Some(report) = focus.bind(ctx, apply) {
                report(text_view.isFirstResponder());
                let _ = text_view.ivars().report_focus.set(Box::new(report));
            }
        }

        let placeholder_label = placeholder.as_ref().map(|_| {
            let label = UILabel::new(MainThreadMarker::new().unwrap());
            let color: Retained<UIColor> =
                unsafe { msg_send![UIColor::class(), placeholderTextColor] };
            unsafe {
                label.setTextColor(Some(&color));
                label.setFont(text_view.font().as_deref());
            }
            text_view.addSubview(&label);
            label
        });

        if let Some(font_size) = font_size {
            let view = text_view.clone();
            let label = placeholder_label.clone();
            ctx.create_effect(move |_, _| {
                let font = UIFont::systemFontOfSize(font_size.read());
                view.setFont(Some(&font));
                if let Some(label) = &label {
                    unsafe { label.setFont(Some(&font)) };
                    label.sizeToFit();
                }
                invalidate_layout(&view);
            });
        }

        let theme = crate::widgets::use_theme(ctx);
        if let Some(color) = color {
            let view = text_view.clone();
            view.setBackgroundColor(Some(&UIColor::clearColor()));
            ctx.create_effect(move |_, _| {
                let c = super::label::native_color(color.read());
                view.setTextColor(Some(&c));
            });
        } else if let Some(theme) = theme.clone() {
            let view = text_view.clone();
            view.setBackgroundColor(Some(&UIColor::clearColor()));
            ctx.create_effect(move |_, _| {
                let c = super::label::native_color(theme.read().colors.text_primary);
                view.setTextColor(Some(&c));
            });
        }

        if let Some(label) = placeholder_label.clone() {
            if let Some(placeholder_color) = placeholder_color {
                ctx.create_effect(move |_, _| {
                    let c = super::label::native_color(placeholder_color.read());
                    unsafe { label.setTextColor(Some(&c)) };
                });
            } else if let Some(theme) = theme {
                ctx.create_effect(move |_, _| {
                    let c = super::label::native_color(theme.read().colors.text_secondary);
                    unsafe { label.setTextColor(Some(&c)) };
                });
            }
        }

        if let (Some(label), Some(placeholder)) = (placeholder_label, placeholder) {
            let view = text_view.clone();
            ctx.create_effect(move |_, _| {
                let value = placeholder.read();
                let empty = view
                    .shared()
                    .editor
                    .with_state(|state| state.text.is_empty());
                label.setHidden(!empty || value.is_empty());
                label.setText(Some(&NSString::from_str(&value)));
                label.sizeToFit();
                let insets = view.textContainerInset();
                let mut frame = label.frame();
                frame.origin = NSPoint::new(
                    insets.left + view.textContainer().lineFragmentPadding(),
                    insets.top,
                );
                label.setFrame(frame);
            });
        }

        let view = text_view.clone();
        ctx.create_effect(move |_, _| {
            view.shared().editor.with_state(|_| ());
            view.sync();
        });

        ctx.on_cleanup(move || unsafe { text_view.setDelegate(None) });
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
