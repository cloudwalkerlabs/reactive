use crate::widgets::{self, NativeView};
use gtk4::prelude::*;
use reactive_core::Signal;
use std::cell::Cell;
use std::rc::Rc;

pub type Picker = NativeView<gtk4::Widget, gtk4::DropDown>;

impl widgets::Picker for Picker {
    fn new(
        options: impl Signal<Value = Vec<String>> + 'static,
        selected: impl Signal<Value = Option<usize>> + 'static,
        on_select: impl Fn(usize) + 'static,
    ) -> Self {
        NativeView::from_parts(
            move |ctx| {
                let view = gtk4::DropDown::from_strings(&[]);
                let updating = Rc::new(Cell::new(false));
                let handler = view.connect_selected_notify({
                    let updating = updating.clone();
                    move |view| {
                        let selected = view.selected();
                        if !updating.get() && selected != gtk4::INVALID_LIST_POSITION {
                            on_select(selected as usize);
                        }
                    }
                });
                let cleanup = view.clone();
                ctx.on_cleanup(move || cleanup.disconnect(handler));
                let current = view.clone();
                ctx.create_effect(move |_, previous: Option<Vec<String>>| {
                    let options = options.read();
                    let index = selected.read().filter(|&index| index < options.len());
                    let was_updating = updating.replace(true);
                    if previous.as_ref() != Some(&options) {
                        let options = options.iter().map(String::as_str).collect::<Vec<_>>();
                        current.set_model(Some(&gtk4::StringList::new(&options)));
                    }
                    current.set_selected(
                        index
                            .and_then(|index| u32::try_from(index).ok())
                            .unwrap_or(gtk4::INVALID_LIST_POSITION),
                    );
                    updating.set(was_updating);
                    options
                });
                view
            },
            |view| view.upcast(),
            |_, _| {},
            Default::default(),
            &super::VIEW_REGISTRY_KEY,
        )
    }
}
