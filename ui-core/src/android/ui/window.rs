use super::{ContentFrame, VIEW_REGISTRY_KEY};
use crate::android::JavaObject;
use crate::widgets::{
    CommonWindow, EdgeInsets, Modifier, NativeViewRegistry, WINDOW_INSETS, WindowInsets,
};
use jni::JNIEnv;
use jni::objects::{JClass, JValue};
use jni::sys::{jint, jlong};
use reactive_core::{Component, ComponentId, SetupContext, Signal, StoredSignal};
use std::ffi::c_void;
use std::rc::Rc;

/// On Android the window is the hosting activity: its content view and title.
/// The initial size is ignored.
pub type Window = CommonWindow<JavaObject>;
const CLASS: &str = "io/cloudwalkerlabs/reactive/ReactiveWindowLayout";

struct InsetsBinding {
    insets: StoredSignal<WindowInsets>,
    pixels_per_dp: f32,
}

extern "system" fn native_insets(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    safe_left: jint,
    safe_top: jint,
    safe_right: jint,
    safe_bottom: jint,
    ime_left: jint,
    ime_top: jint,
    ime_right: jint,
    ime_bottom: jint,
) {
    // The view calls this on the UI thread while its binding is connected.
    let binding = unsafe { &*(handle as *const InsetsBinding) };
    let dp = |pixels| (pixels as f32 / binding.pixels_per_dp).round() as usize;
    let edges = |left, top, right, bottom| EdgeInsets {
        left: dp(left),
        top: dp(top),
        right: dp(right),
        bottom: dp(bottom),
    };
    binding.insets.update_if_changes(WindowInsets {
        safe_area: edges(safe_left, safe_top, safe_right, safe_bottom),
        ime: edges(ime_left, ime_top, ime_right, ime_bottom),
    });
}

pub(crate) fn register_natives(env: &mut JNIEnv) {
    crate::android::app::register(
        env,
        CLASS,
        &[("nativeInsets", "(JIIIIIIII)V", native_insets as *mut c_void)],
    );
}

struct ContentRegistry(ContentFrame);

pub(crate) fn install_registry(ctx: &SetupContext, frame: ContentFrame) {
    ctx.set_static_context(
        &VIEW_REGISTRY_KEY,
        Rc::new(ContentRegistry(frame)) as Rc<dyn NativeViewRegistry<_>>,
    );
}

impl NativeViewRegistry<JavaObject> for ContentRegistry {
    fn update_view(&self, _component_id: ComponentId, view: JavaObject, _modifier: Modifier) {
        let parent = view.call_object("getParent", "()Landroid/view/ViewParent;", &[]);
        if parent.is_none_or(|parent| !self.0.is_same(parent.as_obj())) {
            self.0.call_void(
                "addView",
                "(Landroid/view/View;)V",
                &[JValue::Object(view.as_obj())],
            );
        }
    }

    fn clear_view(&self, _component_id: ComponentId, view: JavaObject) {
        self.0.call_void(
            "removeView",
            "(Landroid/view/View;)V",
            &[JValue::Object(view.as_obj())],
        );
    }
}

impl Component for Window {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        let Self {
            title,
            child,
            edge_to_edge,
            ..
        } = *self;
        let activity = super::activity(ctx);

        let frame = ContentFrame(super::new_view(ctx, CLASS));
        let binding = Box::new(InsetsBinding {
            insets: ctx.provide_context(&WINDOW_INSETS, WindowInsets::default()),
            pixels_per_dp: super::flex::display_density(ctx),
        });
        let handle = &*binding as *const InsetsBinding as jlong;
        frame.call_void(
            "connect",
            "(JZ)V",
            &[JValue::Long(handle), JValue::Bool(edge_to_edge.into())],
        );
        ctx.on_cleanup({
            let frame = frame.clone();
            move || {
                frame.call_void("disconnect", "()V", &[]);
                drop(binding);
            }
        });
        activity.call_void(
            "setContentView",
            "(Landroid/view/View;)V",
            &[JValue::Object(frame.as_obj())],
        );

        ctx.create_effect(move |_, _| activity.set_text("setTitle", &title.read()));

        install_registry(ctx, frame);
        ctx.boxed_child(child);
    }
}
