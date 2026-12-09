use crate::widgets::{Color, WithModifier};
use reactive_core::{Component, Signal};

/// Visual emphasis for a native button.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ButtonRole {
    #[default]
    Default,
    Primary,
    Destructive,
    Plain,
}

pub trait Button: Component + WithModifier + Sized + 'static {
    fn new(title: impl Signal<Value = String> + 'static, on_click: impl Fn() + 'static) -> Self;

    fn enabled(self, value: impl Signal<Value = bool> + 'static) -> Self;

    fn role(self, role: ButtonRole) -> Self;

    /// Explicit accent color for [`ButtonRole::Primary`].
    ///
    /// Overrides [`Theme::colors.accent`](crate::widgets::Theme) when set.
    /// Other roles keep their native treatment.
    fn accent(self, color: impl Signal<Value = Color> + 'static) -> Self;
}
