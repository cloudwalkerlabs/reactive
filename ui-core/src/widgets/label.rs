use crate::widgets::{Color, WithModifier};
use reactive_core::{Component, Signal};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextAlignment {
    Leading,
    Center,
    Trailing,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum FontWeight {
    #[default]
    Regular = 400,
    Medium = 500,
    Semibold = 600,
    Bold = 700,
}

pub trait Label: Component + WithModifier + Sized + 'static {
    fn new(text: impl Signal<Value = String> + 'static) -> Self;
    fn color(self, color: impl Signal<Value = Color> + 'static) -> Self;
    /// Limits wrapping and adds a trailing ellipsis when text is truncated.
    /// `None` allows the label to use as many lines as it needs.
    fn max_lines(self, lines: impl Signal<Value = Option<usize>> + 'static) -> Self;
    fn font_size(self, size: impl Signal<Value = f64> + 'static) -> Self;
    fn font_weight(self, weight: impl Signal<Value = FontWeight> + 'static) -> Self;
    fn alignment(self, alignment: impl Signal<Value = TextAlignment> + 'static) -> Self;
}
