use crate::widgets::scroll_view::host_content;
use crate::widgets::{self, NativeView, ScrollDirection};
use gtk4::prelude::*;
use reactive_core::{Component, SetupContext};

pub type ScrollView = NativeView<gtk4::Widget, gtk4::ScrolledWindow>;

impl widgets::ScrollView for ScrollView {
    fn new<C: Component + 'static>(
        direction: ScrollDirection,
        content: impl FnOnce(&mut SetupContext) -> C + 'static,
    ) -> Self {
        NativeView::from_parts(
            move |ctx| {
                let view = gtk4::ScrolledWindow::new();
                let (horizontal, vertical) = match direction {
                    ScrollDirection::Vertical => {
                        (gtk4::PolicyType::Never, gtk4::PolicyType::Automatic)
                    }
                    ScrollDirection::Horizontal => {
                        (gtk4::PolicyType::Automatic, gtk4::PolicyType::Never)
                    }
                };
                view.set_policy(horizontal, vertical);
                host_content::<super::platform::Gtk, C>(ctx, content, |child| {
                    view.set_child(Some(&child));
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
