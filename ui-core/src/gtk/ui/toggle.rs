use crate::Prop;
use crate::widgets::{self, NativeView};
use gtk4::prelude::*;
use reactive_core::Signal;
use std::cell::Cell;
use std::rc::Rc;

pub type Toggle = NativeView<gtk4::Widget, gtk4::Switch>;

static ENABLED: Prop<Toggle, gtk4::Switch, bool> =
    Prop::new(|view, enabled| view.set_sensitive(enabled));

impl widgets::Toggle for Toggle {
    fn new(
        checked: impl Signal<Value = bool> + 'static,
        on_change: impl Fn(bool) + 'static,
    ) -> Self {
        NativeView::from_parts(
            move |ctx| {
                let view = gtk4::Switch::new();
                let updating = Rc::new(Cell::new(false));
                let handler = view.connect_active_notify({
                    let updating = updating.clone();
                    move |view| {
                        if !updating.get() {
                            on_change(view.is_active());
                        }
                    }
                });
                let cleanup_view = view.clone();
                ctx.on_cleanup(move || cleanup_view.disconnect(handler));
                let current = view.clone();
                ctx.create_effect(move |_, _| {
                    let checked = checked.read();
                    let was_updating = updating.replace(true);
                    current.set_active(checked);
                    updating.set(was_updating);
                });
                view
            },
            |view| view.upcast(),
            |_, _| {},
            Default::default(),
            &super::VIEW_REGISTRY_KEY,
        )
    }

    fn enabled(self, enabled: impl Signal<Value = bool> + 'static) -> Self {
        self.bind(ENABLED, enabled)
    }
}
