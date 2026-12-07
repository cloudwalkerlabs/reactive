use crate::widgets::WithModifier;
use reactive_core::{Component, Signal};

/// A native switch backed by application state.
pub trait Toggle: Component + WithModifier + Sized + 'static {
    /// Calls `on_change` for user interaction. Signal updates update the view
    /// without calling it.
    fn new(
        checked: impl Signal<Value = bool> + 'static,
        on_change: impl Fn(bool) + 'static,
    ) -> Self;

    fn enabled(self, enabled: impl Signal<Value = bool> + 'static) -> Self;
}
