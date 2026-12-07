use crate::widgets::{FocusHandle, TextEditor, WithModifier};
use reactive_core::{Component, Signal};

/// An editable text view that projects a [`TextEditor`].
///
/// The editor is the source of truth: the user's edits are proposed to it
/// before they land, and the app changes the text through it, never through
/// the view. Native undo is off, since it would replay edits behind the
/// editor's back.
pub trait TextInput: Component + WithModifier + Sized + 'static {
    fn new(editor: TextEditor) -> Self;

    fn font_size(self, size: impl Signal<Value = f64> + 'static) -> Self;

    /// Shows a hint while the editor is empty without changing its contents.
    fn placeholder(self, placeholder: impl Signal<Value = String> + 'static) -> Self;

    /// Connects app-owned keyboard focus to this input.
    fn focus(self, focus: FocusHandle) -> Self;

    /// Enables user interaction. An input is enabled by default.
    fn enabled(self, enabled: impl Signal<Value = bool> + 'static) -> Self;

    /// Prevents user edits while allowing selection and app-side editor changes.
    fn read_only(self, read_only: impl Signal<Value = bool> + 'static) -> Self;
}
