//! Stand-in for widgets the Android backend does not implement yet. Renders an
//! empty `View` so layouts stay intact, and logs a warning.

use super::{PlaceholderView, VIEW_REGISTRY_KEY};
use crate::android::JavaObject;
use crate::widgets::{
    Alignment, List, ListComparator, ListData, ListOrientation, Modifier, NativeView,
    ProgressIndicator, Slider, Stack, TextEditor, TextInput, WithModifier,
};
use reactive_core::{Component, ReadStoredSignal, SetupContext, Signal};
use std::ops::Range;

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
        crate::android::app::log_warn(&format!(
            "{} is not implemented on Android yet",
            self.widget
        ));
        NativeView::from_parts(
            |ctx| PlaceholderView(super::new_view(ctx, "android/view/View")),
            Into::<JavaObject>::into,
            |_, _| {},
            self.modifier,
            &VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);
    }
}

impl ProgressIndicator for Unsupported {
    fn new_bar(_value: impl Signal<Value = usize> + 'static) -> Self {
        Self::new("ProgressIndicator")
    }

    fn new_spinner() -> Self {
        Self::new("ProgressIndicator")
    }
}

impl Slider for Unsupported {
    fn new(
        _value: impl Signal<Value = usize> + 'static,
        _range: impl Signal<Value = Range<usize>> + 'static,
        _on_change: impl Fn(usize) + 'static,
    ) -> Self {
        Self::new("Slider")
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

/// The `TextInput` placeholder. A type of its own, so `TextInput::new` in app
/// code doesn't clash with the other traits `Unsupported` implements.
pub struct UnsupportedTextInput(Unsupported);

impl WithModifier for UnsupportedTextInput {
    fn modifier(self, modifier: Modifier) -> Self {
        Self(self.0.modifier(modifier))
    }
}

impl Component for UnsupportedTextInput {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        Box::new(self.0).setup(ctx)
    }
}

impl TextInput for UnsupportedTextInput {
    fn new(_editor: TextEditor) -> Self {
        Self(Unsupported::new("TextInput"))
    }

    fn font_size(self, _size: impl Signal<Value = f64> + 'static) -> Self {
        self
    }
}
