use crate::widgets::WithModifier;
use reactive_core::{Component, Signal};

/// Selects one of a reactive set of choices using the platform's native UI.
/// An out-of-range selection is shown as empty. Only user actions invoke
/// the callback.
pub trait Picker: Component + WithModifier + Sized + 'static {
    fn new(
        options: impl Signal<Value = Vec<String>> + 'static,
        selected: impl Signal<Value = Option<usize>> + 'static,
        on_select: impl Fn(usize) + 'static,
    ) -> Self;
}
