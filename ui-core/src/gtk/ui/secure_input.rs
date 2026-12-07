use crate::Prop;
use crate::widgets::secure_input::SecureModel;
use crate::widgets::{self, NativeView, TextEditor};
use gtk4::prelude::*;
use reactive_core::Signal;
use std::rc::Rc;

pub type SecureInput = NativeView<gtk4::Widget, gtk4::PasswordEntry>;

static PLACEHOLDER: Prop<SecureInput, gtk4::PasswordEntry, String> =
    Prop::new(|view, value| view.set_placeholder_text(Some(&value)));

impl widgets::SecureInput for SecureInput {
    fn new(editor: TextEditor) -> Self {
        NativeView::from_parts(
            move |ctx| {
                let view = gtk4::PasswordEntry::new();
                let model = Rc::new(SecureModel::new(editor));
                let handler = view.connect_changed({
                    let model = model.clone();
                    move |view| model.changed(view.text().to_string(), |value| view.set_text(value))
                });
                let cleanup = view.clone();
                ctx.on_cleanup(move || cleanup.disconnect(handler));
                let native = view.clone();
                ctx.create_effect(move |_, _| {
                    model.sync(|| native.text().to_string(), |value| native.set_text(value))
                });
                view
            },
            |view| view.upcast(),
            |_, _| {},
            Default::default(),
            &super::VIEW_REGISTRY_KEY,
        )
    }

    fn placeholder(self, placeholder: impl Signal<Value = String> + 'static) -> Self {
        self.bind(PLACEHOLDER, placeholder)
    }
}
