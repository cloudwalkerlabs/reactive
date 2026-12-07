use crate::widgets::{CommonModifiers, Modifier, NativeView, WithModifier};
use reactive_core::{Component, SetupContext};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum DividerOrientation {
    #[default]
    Horizontal,
    Vertical,
}

impl DividerOrientation {
    fn modifier(self) -> Modifier {
        match self {
            Self::Horizontal => Modifier::new().height(1usize),
            Self::Vertical => Modifier::new().width(1usize),
        }
    }
}

/// A one-unit native separator. Stretch it along its long axis using the
/// parent layout, or give that axis a size in the modifier.
pub trait Divider: Component + WithModifier + Sized + 'static {
    fn new(orientation: DividerOrientation) -> Self;
}

/// Native view and default dimensions shared by the divider backends.
pub struct NativeDivider<BN: 'static, N: 'static> {
    view: NativeView<BN, N>,
    orientation: DividerOrientation,
}

impl<BN: Clone, N: Clone> NativeDivider<BN, N> {
    pub fn from_view(view: NativeView<BN, N>, orientation: DividerOrientation) -> Self {
        Self {
            view: view.modifier(orientation.modifier()),
            orientation,
        }
    }
}

impl<BN: Clone, N: Clone> WithModifier for NativeDivider<BN, N> {
    fn modifier(mut self, modifier: Modifier) -> Self {
        self.view = self
            .view
            .modifier(self.orientation.modifier().then(modifier));
        self
    }
}

impl<BN: Clone + crate::widgets::NativeAccessibility, N: Clone> Component for NativeDivider<BN, N> {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        self.view.setup_in_component(ctx);
    }
}
