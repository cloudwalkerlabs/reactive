use crate::widgets::{Color, FocusHandle, TextEditor, WithModifier};
use reactive_core::{Component, Signal};

/// Hint for the input method's keyboard layout. The `TextEditor` still owns
/// validation and may accept any text.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum KeyboardType {
    #[default]
    Default,
    Email,
    Number,
    Decimal,
    Phone,
    Url,
}

/// Label or action offered by a soft keyboard's return key.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ReturnKey {
    #[default]
    Default,
    Done,
    Next,
    Search,
    Send,
    Go,
}

#[cfg(any(
    test,
    feature = "android",
    feature = "appkit",
    feature = "gtk",
    feature = "uikit",
    feature = "winui"
))]
pub(crate) fn contains_line_break(text: &str) -> bool {
    text.contains(['\r', '\n', '\u{0085}', '\u{2028}', '\u{2029}'])
}

/// An editable text view that projects a [`TextEditor`].
///
/// The editor is the source of truth: the user's edits are proposed to it
/// before they land, and the app changes the text through it, never through
/// the view. Native undo is off, since it would replay edits behind the
/// editor's back.
pub trait TextInput: Component + WithModifier + Sized + 'static {
    fn new(editor: TextEditor) -> Self;

    fn font_size(self, size: impl Signal<Value = f64> + 'static) -> Self;

    /// Foreground text color. Overrides [`Theme::colors.text_primary`](crate::widgets::Theme)
    /// when set; without a theme provider, unset keeps the native default.
    fn color(self, color: impl Signal<Value = Color> + 'static) -> Self;

    /// Placeholder text color. Overrides [`Theme::colors.text_secondary`](crate::widgets::Theme)
    /// when set; without a theme provider, unset keeps the native default.
    fn placeholder_color(self, color: impl Signal<Value = Color> + 'static) -> Self;

    /// Shows a hint while the editor is empty without changing its contents.
    fn placeholder(self, placeholder: impl Signal<Value = String> + 'static) -> Self;

    /// Connects app-owned keyboard focus to this input.
    fn focus(self, focus: FocusHandle) -> Self;

    /// Enables user interaction. An input is enabled by default.
    fn enabled(self, enabled: impl Signal<Value = bool> + 'static) -> Self;

    /// Prevents user edits while allowing selection and app-side editor changes.
    fn read_only(self, read_only: impl Signal<Value = bool> + 'static) -> Self;

    /// Sets the layout on backends that expose a native keyboard hint.
    fn keyboard_type(self, _keyboard: KeyboardType) -> Self {
        self
    }

    /// Selects a single-line input. The default allows multiline edits.
    fn single_line(self, single_line: bool) -> Self;

    /// Handles the return key in single-line mode. The key label is used on
    /// platforms that support configuring a soft keyboard action.
    fn return_key(self, key: ReturnKey, on_submit: impl Fn() + 'static) -> Self;
}
