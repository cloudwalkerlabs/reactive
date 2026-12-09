use crate::widgets::{NativeView, NavigationPlatform, NavigationStack, bind_routes};
use gtk4::prelude::*;
use reactive_core::SetupContext;

impl NavigationPlatform for super::platform::Gtk {
    fn mount_navigation<R: 'static>(ctx: &mut SetupContext, navigation: NavigationStack<Self, R>) {
        let modifier = navigation.view_modifier();
        NativeView::from_parts(
            move |ctx| {
                let stack = gtk4::Stack::new();
                stack.set_transition_type(gtk4::StackTransitionType::SlideLeftRight);
                bind_routes(
                    ctx,
                    navigation,
                    |ctx, content| {
                        ctx.boxed_child(content);
                    },
                    {
                        let stack = stack.clone();
                        move |_, view| {
                            stack.add_child(&view);
                            view
                        }
                    },
                    {
                        let stack = stack.clone();
                        move |pages, removed| {
                            if let Some((_, top)) = pages.last() {
                                stack.set_visible_child(top);
                            }
                            for (_, view) in removed {
                                stack.remove(view);
                            }
                        }
                    },
                );
                stack
            },
            |view| view.upcast(),
            |_, _| {},
            modifier,
            &super::VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);
    }
}
