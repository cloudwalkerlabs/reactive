//! Temporary placeholder for WinUI `List`, removed in the next commit.

use crate::widgets::{
    List, ListComparator, ListData, ListOrientation, ListState, Modifier, WithModifier,
};
use reactive_core::{Component, ReadStoredSignal, SetupContext, Signal};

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
