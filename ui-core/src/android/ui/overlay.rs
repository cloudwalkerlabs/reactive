use crate::android::callback::new_callback;
use crate::android::{JavaObject, java};
use crate::widgets::{
    Alert, AlertActionRole, AlertPlatform, ContextMenu, ContextMenuPlatform, HostedView,
    NativeView, Sheet, SheetPlatform, bind_sheet, row_content,
};
use jni::JNIEnv;
use jni::objects::{JObject, JValue};
use reactive_core::{SetupContext, Signal};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

const CLASS: &str = "io/cloudwalkerlabs/reactive/ReactiveDialogs";

pub(crate) fn register_class(env: &mut JNIEnv) {
    crate::android::app::register(env, CLASS, &[]);
}

fn new_string_array<'a>(env: &mut JNIEnv<'a>, items: &[String]) -> jni::objects::JObjectArray<'a> {
    let string_class = env.find_class("java/lang/String");
    let string_class = java::check(env, string_class, "String");
    let array = env.new_object_array(items.len() as i32, &string_class, JObject::null());
    let array = java::check(env, array, "String[]");
    for (index, text) in items.iter().enumerate() {
        let jstr = env.new_string(text);
        let jstr = java::check(env, jstr, "alert/menu label");
        let res = env.set_object_array_element(&array, index as i32, &jstr);
        java::check(env, res, "set String[]");
        let _ = env.delete_local_ref(jstr);
    }
    let _ = env.delete_local_ref(string_class);
    array
}

fn new_callback_array<'a>(
    env: &mut JNIEnv<'a>,
    callbacks: &[JavaObject],
) -> jni::objects::JObjectArray<'a> {
    let cb_class =
        java::app_class(crate::android::callback::CLASS).expect("NativeCallback class registered");
    let array = env.new_object_array(
        callbacks.len() as i32,
        <&jni::objects::JClass>::from(cb_class.as_obj()),
        JObject::null(),
    );
    let array = java::check(env, array, "NativeCallback[]");
    for (index, cb) in callbacks.iter().enumerate() {
        let res = env.set_object_array_element(&array, index as i32, cb.as_obj());
        java::check(env, res, "set NativeCallback[]");
    }
    array
}

struct AndroidAlertHandle {
    dialog: JavaObject,
    callbacks: Vec<JavaObject>,
    on_dismiss: JavaObject,
}

impl AndroidAlertHandle {
    fn release_callbacks(self) {
        for cb in self.callbacks {
            cb.call_void("release", "()V", &[]);
        }
        self.on_dismiss.call_void("release", "()V", &[]);
    }
}

impl AlertPlatform for super::platform::Android {
    fn mount_alert(ctx: &mut SetupContext, alert: Alert<Self>) {
        let activity = super::activity(ctx);
        let open = alert.open.clone();
        let actions = Rc::new(alert.resolved_actions());
        let title = alert.title;
        let message = alert.message;
        let active: Rc<RefCell<Option<AndroidAlertHandle>>> = Rc::new(RefCell::new(None));

        ctx.on_cleanup({
            let active = active.clone();
            move || {
                if let Some(handle) = active.borrow_mut().take() {
                    handle.dialog.call_void("dismiss", "()V", &[]);
                    handle.release_callbacks();
                }
            }
        });

        ctx.create_effect(move |_, _| {
            let should_open = open.read();
            let is_open = active.borrow().is_some();
            if should_open && !is_open {
                let labels: Vec<String> = actions.iter().map(|a| a.title.clone()).collect();
                let roles: Vec<i32> = actions
                    .iter()
                    .map(|a| match a.role {
                        AlertActionRole::Default => 0,
                        AlertActionRole::Cancel => 1,
                        AlertActionRole::Destructive => 2,
                    })
                    .collect();
                let callbacks: Vec<JavaObject> = actions
                    .iter()
                    .map(|a| {
                        let on_press = a.on_press.clone();
                        new_callback(move || on_press())
                    })
                    .collect();
                let open_cb = open.clone();
                let active_cb = active.clone();
                let on_dismiss = new_callback(move || {
                    if let Some(handle) = active_cb.borrow_mut().take() {
                        open_cb.update_if_changes(false);
                        handle.release_callbacks();
                    }
                });

                let dialog = {
                    let mut env = java::env();
                    let j_title = java::check(&env, env.new_string(title.read()), "alert title");
                    let j_message =
                        java::check(&env, env.new_string(message.read()), "alert message");
                    let j_labels = new_string_array(&mut env, &labels);
                    let j_roles = java::check(
                        &env,
                        env.new_int_array(roles.len() as i32),
                        "alert roles",
                    );
                    java::check(
                        &env,
                        env.set_int_array_region(&j_roles, 0, &roles),
                        "set alert roles",
                    );
                    let j_callbacks = new_callback_array(&mut env, &callbacks);
                    let dialog = java::call_static_object(
                        CLASS,
                        "showAlert",
                        "(Landroid/app/Activity;Ljava/lang/String;Ljava/lang/String;[Ljava/lang/String;[I[Lio/cloudwalkerlabs/reactive/NativeCallback;Lio/cloudwalkerlabs/reactive/NativeCallback;)Landroid/app/AlertDialog;",
                        &[
                            JValue::Object(activity.as_obj()),
                            JValue::Object(&j_title),
                            JValue::Object(&j_message),
                            JValue::Object(&j_labels),
                            JValue::Object(&j_roles),
                            JValue::Object(&j_callbacks),
                            JValue::Object(on_dismiss.as_obj()),
                        ],
                    )
                    .expect("showAlert returned null");
                    let _ = env.delete_local_ref(j_title);
                    let _ = env.delete_local_ref(j_message);
                    let _ = env.delete_local_ref(j_labels);
                    let _ = env.delete_local_ref(j_roles);
                    let _ = env.delete_local_ref(j_callbacks);
                    dialog
                };

                *active.borrow_mut() = Some(AndroidAlertHandle {
                    dialog,
                    callbacks,
                    on_dismiss,
                });
            } else if !should_open && is_open {
                if let Some(handle) = active.borrow_mut().take() {
                    handle.dialog.call_void("dismiss", "()V", &[]);
                    handle.release_callbacks();
                }
            }
        });
    }
}

struct AndroidSheetHandle {
    dialog: JavaObject,
    on_dismiss: JavaObject,
    dismissed: Rc<Cell<bool>>,
}

impl SheetPlatform for super::platform::Android {
    fn mount_sheet(ctx: &mut SetupContext, sheet: Sheet<Self>) {
        let activity = super::activity(ctx);
        bind_sheet(
            ctx,
            sheet,
            move |view, on_native_dismiss| {
                let dismissed = Rc::new(Cell::new(false));
                let dismissed_cb = dismissed.clone();
                let on_dismiss = new_callback(move || {
                    if !dismissed_cb.replace(true) {
                        on_native_dismiss();
                    }
                });
                let dialog = java::call_static_object(
                    CLASS,
                    "showSheet",
                    "(Landroid/app/Activity;Landroid/view/View;Lio/cloudwalkerlabs/reactive/NativeCallback;)Landroid/app/Dialog;",
                    &[
                        JValue::Object(activity.as_obj()),
                        JValue::Object(view.as_obj()),
                        JValue::Object(on_dismiss.as_obj()),
                    ],
                )
                .expect("showSheet returned null");
                AndroidSheetHandle {
                    dialog,
                    on_dismiss,
                    dismissed,
                }
            },
            |handle| {
                handle.dismissed.set(true);
                handle.dialog.call_void("dismiss", "()V", &[]);
                handle.on_dismiss.call_void("release", "()V", &[]);
            },
        );
    }
}

impl ContextMenuPlatform for super::platform::Android {
    fn mount_context_menu(ctx: &mut SetupContext, menu: ContextMenu<Self>) {
        let modifier = menu.view_modifier();
        let items = menu.items;
        let child = menu.child;
        NativeView::from_parts(
            move |ctx| {
                let host = HostedView::new(
                    &ctx.scope(),
                    ctx.component_id(),
                    &super::VIEW_REGISTRY_KEY,
                    |ctx| {
                        ctx.boxed_child(row_content::<super::flex::Flex>(child));
                    },
                );
                let view = host
                    .view()
                    .expect("context menu Flex must register a root view");
                let labels: Vec<String> = items.iter().map(|i| i.title.clone()).collect();
                let callbacks: Vec<JavaObject> = items
                    .into_iter()
                    .map(|item| {
                        let on_press = item.on_press;
                        new_callback(move || on_press())
                    })
                    .collect();
                {
                    let mut env = java::env();
                    let j_labels = new_string_array(&mut env, &labels);
                    let j_callbacks = new_callback_array(&mut env, &callbacks);
                    java::call_static_void(
                        CLASS,
                        "attachContextMenu",
                        "(Landroid/view/View;[Ljava/lang/String;[Lio/cloudwalkerlabs/reactive/NativeCallback;)V",
                        &[
                            JValue::Object(view.as_obj()),
                            JValue::Object(&j_labels),
                            JValue::Object(&j_callbacks),
                        ],
                    );
                    let _ = env.delete_local_ref(j_labels);
                    let _ = env.delete_local_ref(j_callbacks);
                }
                ctx.on_cleanup(move || {
                    for cb in callbacks {
                        cb.call_void("release", "()V", &[]);
                    }
                    drop(host);
                });
                view
            },
            |view| view,
            |_, _| {},
            modifier,
            &super::VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);
    }
}
