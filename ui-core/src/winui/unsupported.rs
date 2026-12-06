//! Temporary placeholders for WinUI widgets not yet implemented.
//! Removed once `TextInput` and `List` land.

use crate::widgets::{
    List, ListComparator, ListData, ListOrientation, ListState, Modifier, TextEditor, TextInput,
    WithModifier,
};
use reactive_core::{Component, ReadStoredSignal, SetupContext, Signal};

pub struct UnsupportedTextInput;

impl Component for UnsupportedTextInput {
    fn setup(self: Box<Self>, _ctx: &mut SetupContext) {}
}

impl WithModifier for UnsupportedTextInput {
    fn modifier(self, _modifier: Modifier) -> Self {
        self
    }
}

impl TextInput for UnsupportedTextInput {
    fn new(_editor: TextEditor) -> Self {
        Self
    }

    fn font_size(self, _size: impl Signal<Value = f64> + 'static) -> Self {
        self
    }
}

pub struct UnsupportedList;

impl Component for UnsupportedList {
    fn setup(self: Box<Self>, _ctx: &mut SetupContext) {}
}

impl WithModifier for UnsupportedList {
    fn modifier(self, _modifier: Modifier) -> Self {
        self
    }
}

impl List for UnsupportedList {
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
        Self
    }

    fn orientation(self, _orientation: ListOrientation) -> Self {
        self
    }

    fn state(self, _state: ListState) -> Self {
        self
    }
}
