//! Temporary placeholders for WinUI widgets not yet implemented in Commit 1.
//! Removed as each widget lands in subsequent commits.

use crate::widgets::{
    Alignment, List, ListComparator, ListData, ListOrientation, ListState, Modifier,
    ProgressIndicator, Slider, Stack, TextEditor, TextInput, WithModifier,
};
use reactive_core::{Component, ReadStoredSignal, SetupContext, Signal};
use std::ops::Range;

pub struct UnsupportedProgressIndicator;

impl Component for UnsupportedProgressIndicator {
    fn setup(self: Box<Self>, _ctx: &mut SetupContext) {}
}

impl ProgressIndicator for UnsupportedProgressIndicator {
    fn new_bar(_value: impl Signal<Value = usize> + 'static) -> Self {
        Self
    }

    fn new_spinner() -> Self {
        Self
    }
}

pub struct UnsupportedSlider;

impl Component for UnsupportedSlider {
    fn setup(self: Box<Self>, _ctx: &mut SetupContext) {}
}

impl Slider for UnsupportedSlider {
    fn new(
        _value: impl Signal<Value = usize> + 'static,
        _range: impl Signal<Value = Range<usize>> + 'static,
        _on_change: impl Fn(usize) + 'static,
    ) -> Self {
        Self
    }
}

pub struct UnsupportedStack;

impl Component for UnsupportedStack {
    fn setup(self: Box<Self>, _ctx: &mut SetupContext) {}
}

impl WithModifier for UnsupportedStack {
    fn modifier(self, _modifier: Modifier) -> Self {
        self
    }
}

impl Stack for UnsupportedStack {
    fn new() -> Self {
        Self
    }

    fn alignment(self, _alignment: impl Signal<Value = Alignment> + 'static) -> Self {
        self
    }

    fn child(self, _child: impl Component + 'static) -> Self {
        self
    }
}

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
