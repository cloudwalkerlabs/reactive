use crate::widgets::{NativeView, NavigationPlatform, NavigationStack, bind_routes};
use objc2::MainThreadMarker;
use objc2_app_kit::{NSAutoresizingMaskOptions, NSView};
use reactive_core::SetupContext;

impl NavigationPlatform for super::platform::AppKit {
    fn mount_navigation<R: 'static>(ctx: &mut SetupContext, navigation: NavigationStack<Self, R>) {
        let modifier = navigation.view_modifier();
        NativeView::from_parts(
            move |ctx| {
                let mtm = MainThreadMarker::new().expect("must run on the main thread");
                let container = NSView::new(mtm);
                bind_routes(
                    ctx,
                    navigation,
                    |ctx, content| {
                        ctx.boxed_child(content);
                    },
                    {
                        let container = container.clone();
                        move |_, view| {
                            view.setTranslatesAutoresizingMaskIntoConstraints(true);
                            view.setFrame(container.bounds());
                            view.setAutoresizingMask(
                                NSAutoresizingMaskOptions::ViewWidthSizable
                                    | NSAutoresizingMaskOptions::ViewHeightSizable,
                            );
                            view.setHidden(true);
                            container.addSubview(&view);
                            view
                        }
                    },
                    |pages, removed| {
                        for (_, view) in removed {
                            view.removeFromSuperview();
                        }
                        let visible = pages.len() - 1;
                        for (index, (_, view)) in pages.iter().enumerate() {
                            view.setHidden(index != visible);
                        }
                    },
                );
                container
            },
            |view| view,
            |_, _| {},
            modifier,
            &super::VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);
    }
}
