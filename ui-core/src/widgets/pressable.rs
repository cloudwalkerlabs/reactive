use super::{Modifier, NativeView, WithModifier};
use reactive_core::{Component, SetupContext};

/// A native button with custom display content. Make the content decorative
/// or informational, and place other interactive controls beside the button.
pub trait Pressable: Component + WithModifier + Sized + 'static {
    fn new<C: Component + 'static>(
        content: impl FnOnce(&mut SetupContext) -> C + 'static,
        on_press: impl Fn() + 'static,
    ) -> Self;
}

pub struct NativePressable<BN: 'static, N: 'static>(NativeView<BN, N>);

impl<BN: Clone, N: Clone> NativePressable<BN, N> {
    pub fn from_view(view: NativeView<BN, N>) -> Self {
        Self(view)
    }
}

impl<BN: Clone + crate::widgets::NativeAccessibility, N: Clone> Component
    for NativePressable<BN, N>
{
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        self.0.setup_in_component(ctx);
    }
}

impl<BN: Clone, N: Clone> WithModifier for NativePressable<BN, N> {
    fn modifier(self, modifier: Modifier) -> Self {
        Self(self.0.modifier(modifier))
    }
}

#[cfg(any(feature = "appkit", feature = "uikit"))]
pub(crate) fn available_space(width: f64, height: f64) -> taffy::Size<taffy::AvailableSpace> {
    let axis = |length: f64| {
        if length > 0.0 && length < f32::MAX as f64 {
            taffy::AvailableSpace::Definite(length as f32)
        } else {
            taffy::AvailableSpace::MaxContent
        }
    };
    taffy::Size {
        width: axis(width),
        height: axis(height),
    }
}
