//! Stand-in for widgets the UIKit backend does not implement yet. Renders an
//! empty `UIView` so layouts stay intact, and logs a warning.

use crate::widgets::{
    Alignment, List, ListComparator, ListData, ListOrientation, Modifier, NativeView, Stack,
    WithModifier,
};
use objc2::MainThreadMarker;
use objc2_ui_kit::UIView;
use reactive_core::{Component, ReadStoredSignal, SetupContext, Signal};

pub struct Unsupported {
    widget: &'static str,
    modifier: Modifier,
}

impl Unsupported {
    fn new(widget: &'static str) -> Self {
        Self {
            widget,
            modifier: Modifier::default(),
        }
    }
}

impl WithModifier for Unsupported {
    fn modifier(mut self, modifier: Modifier) -> Self {
        self.modifier = modifier;
        self
    }
}

impl Component for Unsupported {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        tracing::warn!("{} is not implemented on UIKit yet", self.widget);
        NativeView::from_parts(
            |_| UIView::new(MainThreadMarker::new().expect("must be on main thread")),
            |view| view,
            |_, _| {},
            self.modifier,
            &super::VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);
    }
}

impl List for Unsupported {
    fn new_with_comparator<L, I, C, Comp>(
        _list_data: impl Signal<Value = L> + 'static,
        _component_factory: impl FnMut(ReadStoredSignal<I>) -> C + 'static,
        _list_comparator: Comp,
    ) -> Self
    where
        L: ListData<I> + 'static,
        C: Component + 'static,
        I: Clone + 'static,
        Comp: ListComparator<I> + 'static,
    {
        Self::new("List")
    }

    fn orientation(self, _orientation: ListOrientation) -> Self {
        self
    }
}

impl Stack for Unsupported {
    fn new() -> Self {
        Self::new("Stack")
    }

    fn alignment(self, _alignment: impl Signal<Value = Alignment> + 'static) -> Self {
        self
    }

    fn child(self, _child: impl Component + 'static) -> Self {
        self
    }
}
