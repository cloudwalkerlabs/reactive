use crate::widgets::WithModifier;
use reactive_core::{Component, Signal};

/// How a native image is drawn inside its allocated bounds.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ContentFit {
    Contain,
    Cover,
    Fill,
}

pub trait Image: Component + WithModifier + Sized + 'static {
    type NativeHandle;

    fn new<S: Into<String>>(
        image: impl Signal<Value = Self::NativeHandle> + 'static,
        desc: Option<impl Signal<Value = S> + 'static>,
    ) -> Self;

    fn content_fit(self, fit: impl Signal<Value = ContentFit> + 'static) -> Self;
}
