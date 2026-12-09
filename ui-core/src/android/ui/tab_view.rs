use crate::android::callback::new_callback;
use crate::android::{JavaObject, java};
use crate::widgets::{NativeView, TabPlatform, TabView, bind_tabs};
use jni::JNIEnv;
use jni::objects::JValue;
use reactive_core::SetupContext;

const CLASS: &str = "io/cloudwalkerlabs/reactive/ReactiveTabView";

pub(crate) fn register_class(env: &mut JNIEnv) {
    crate::android::app::register(env, CLASS, &[]);
}

impl TabPlatform for super::platform::Android {
    fn mount_tabs(ctx: &mut SetupContext, tabs: TabView<Self>) {
        let modifier = tabs.view_modifier();
        let edge_to_edge = tabs.edge_to_edge;
        NativeView::from_parts(
            move |ctx| {
                let native = super::new_view(ctx, CLASS);
                let selected = tabs.selected.clone();
                let mut index = 0;
                bind_tabs(
                    ctx,
                    tabs,
                    move |ctx, content| super::window::mount_page(ctx, edge_to_edge, content),
                    |title, page| {
                        let tab_index = index;
                        index += 1;
                        let selected = selected.clone();
                        let callback = new_callback(move || {
                            selected.update_if_changes(tab_index);
                        });
                        let env = java::env();
                        let java_title = java::check(&env, env.new_string(title), "tab title");
                        native.call_void(
                            "addTab",
                            "(Ljava/lang/String;Landroid/view/View;Lio/cloudwalkerlabs/reactive/NativeCallback;)V",
                            &[
                                JValue::Object(&java_title),
                                JValue::Object(page.as_obj()),
                                JValue::Object(callback.as_obj()),
                            ],
                        );
                        let _ = env.delete_local_ref(java_title);
                        ctx.on_cleanup(move || callback.call_void("release", "()V", &[]));
                    },
                    {
                        let native = native.clone();
                        move |index| {
                            native.call_void("selectTab", "(I)V", &[JValue::Int(index as i32)])
                        }
                    },
                );
                native
            },
            |view: JavaObject| view,
            |_, _| {},
            modifier,
            &super::VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);
    }
}
