use crate::widgets::{NativeView, TabPlatform, TabView, bind_tabs};
use gtk4::prelude::*;
use reactive_core::SetupContext;

impl TabPlatform for super::platform::Gtk {
    fn mount_tabs(ctx: &mut SetupContext, tabs: TabView<Self>) {
        let modifier = tabs.view_modifier();
        NativeView::from_parts(
            move |ctx| {
                let notebook = gtk4::Notebook::new();
                let selected = tabs.selected.clone();
                bind_tabs(
                    ctx,
                    tabs,
                    |ctx, content| {
                        ctx.boxed_child(content);
                    },
                    |title, view| {
                        notebook.append_page(&view, Some(&gtk4::Label::new(Some(&title))));
                    },
                    {
                        let notebook = notebook.clone();
                        move |index| notebook.set_current_page(Some(index as u32))
                    },
                );
                notebook.connect_switch_page(move |_, _, index| {
                    selected.update_if_changes(index as usize);
                });
                notebook
            },
            |view| view.upcast(),
            |_, _| {},
            modifier,
            &super::VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);
    }
}
