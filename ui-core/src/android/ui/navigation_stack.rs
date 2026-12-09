use crate::widgets::{NativeView, NavigationPlatform, NavigationStack, bind_routes};
use jni::objects::JValue;
use reactive_core::SetupContext;

impl NavigationPlatform for super::platform::Android {
    fn mount_navigation<R: 'static>(ctx: &mut SetupContext, navigation: NavigationStack<Self, R>) {
        let modifier = navigation.view_modifier();
        let edge_to_edge = navigation.edge_to_edge;
        NativeView::from_parts(
            move |ctx| {
                let frame = super::new_view(ctx, "android/widget/FrameLayout");
                let state = navigation.state.clone();
                crate::android::app::register_scoped_back_handler(ctx, {
                    let frame = frame.clone();
                    move || {
                        frame
                            .call("isShown", "()Z", &[])
                            .z()
                            .expect("View.isShown returns boolean")
                            && state.pop().is_some()
                    }
                });
                bind_routes(
                    ctx,
                    navigation,
                    move |ctx, content| super::window::mount_page(ctx, edge_to_edge, content),
                    {
                        let frame = frame.clone();
                        move |_, view| {
                            view.call_void("setVisibility", "(I)V", &[JValue::Int(8)]);
                            frame.call_void(
                                "addView",
                                "(Landroid/view/View;)V",
                                &[JValue::Object(view.as_obj())],
                            );
                            view
                        }
                    },
                    {
                        let frame = frame.clone();
                        move |pages, removed| {
                            for (_, view) in removed {
                                frame.call_void(
                                    "removeView",
                                    "(Landroid/view/View;)V",
                                    &[JValue::Object(view.as_obj())],
                                );
                            }
                            let visible = pages.len() - 1;
                            for (index, (_, view)) in pages.iter().enumerate() {
                                view.call_void(
                                    "setVisibility",
                                    "(I)V",
                                    &[JValue::Int(if index == visible { 0 } else { 8 })],
                                );
                            }
                        }
                    },
                );
                frame
            },
            |view| view,
            |_, _| {},
            modifier,
            &super::VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);
    }
}
