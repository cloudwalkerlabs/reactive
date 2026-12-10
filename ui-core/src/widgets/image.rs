use crate::widgets::{Color, WithModifier};
use reactive_core::{Component, Signal};

pub use resources::VectorAsset;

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

    /// Render a bundled native vector resource.
    fn vector<S: Into<String>>(
        asset: impl Signal<Value = VectorAsset> + 'static,
        desc: Option<impl Signal<Value = S> + 'static>,
    ) -> Self;

    fn content_fit(self, fit: impl Signal<Value = ContentFit> + 'static) -> Self;

    /// Optional template tint color (typically bound to a `Theme` color role).
    /// `None` renders the image's original colors.
    fn tint(self, color: impl Signal<Value = Option<Color>> + 'static) -> Self;
}
