use crate::widgets::scroll_view::host_content;
use crate::widgets::{self, NativePressable};
use gtk4::prelude::*;
use reactive_core::{Component, SetupContext};

pub type Pressable = NativePressable<gtk4::Widget, gtk4::Button>;

impl widgets::Pressable for Pressable {
    fn new<C: Component + 'static>(
        content: impl FnOnce(&mut SetupContext) -> C + 'static,
        on_press: impl Fn() + 'static,
    ) -> Self {
        let view = <super::button::Button as widgets::Button>::new("", on_press).into_native_view();
        NativePressable::from_view(view.bind_setup(move |button, ctx| {
            host_content::<super::platform::Gtk, C>(ctx, content, |child| {
                button.set_child(Some(&child));
            });
        }))
    }
}
