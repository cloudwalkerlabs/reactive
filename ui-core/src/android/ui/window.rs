use super::{ContentFrame, VIEW_REGISTRY_KEY};
use crate::android::JavaObject;
use crate::widgets::{
    CONTENT_INSETS, CommonWindow, EdgeInsets, Modifier, NativeView, NativeViewRegistry,
    WINDOW_INSETS, WindowInsets,
};
use jni::JNIEnv;
use jni::objects::{JClass, JValue};
use jni::sys::{jint, jlong};
use reactive_core::{BoxedComponent, Component, ComponentId, SetupContext, Signal, StoredSignal};
use std::ffi::c_void;
use std::rc::Rc;

/// On Android the window is the hosting activity: its content view and title.
/// The initial size is ignored.
pub type Window = CommonWindow<JavaObject>;
const CLASS: &str = "io/cloudwalkerlabs/reactive/ReactiveWindowLayout";

struct InsetsBinding {
    window_insets: Option<StoredSignal<WindowInsets>>,
    content_insets: StoredSignal<WindowInsets>,
    edge_to_edge: bool,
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
    let insets = WindowInsets {
        safe_area: edges(safe_left, safe_top, safe_right, safe_bottom),
        ime: edges(ime_left, ime_top, ime_right, ime_bottom),
    };
    if let Some(signal) = &binding.window_insets {
        signal.update_if_changes(insets);
    }
    let padding = if binding.edge_to_edge {
        EdgeInsets::default()
    } else {
        insets.safe_area
    };
    binding
        .content_insets
        .update_if_changes(insets.after_padding(padding));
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
        connect_insets(ctx, &frame, edge_to_edge, true);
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

pub(super) fn mount_page(ctx: &mut SetupContext, edge_to_edge: bool, content: BoxedComponent) {
    NativeView::from_parts(
        |ctx| ContentFrame(super::new_view(ctx, CLASS)),
        |frame| frame.0,
        |_, _| {},
        Modifier::default(),
        &VIEW_REGISTRY_KEY,
    )
    .bind_setup(move |frame, ctx| {
        connect_insets(ctx, &frame, edge_to_edge, false);
        install_registry(ctx, frame);
        ctx.boxed_child(content);
    })
    .setup_in_component(ctx);
}

fn connect_insets(ctx: &SetupContext, frame: &ContentFrame, edge_to_edge: bool, window: bool) {
    let binding = Box::new(InsetsBinding {
        window_insets: window.then(|| ctx.provide_context(&WINDOW_INSETS, WindowInsets::default())),
        content_insets: ctx.provide_context(&CONTENT_INSETS, WindowInsets::default()),
        edge_to_edge,
        pixels_per_dp: super::flex::display_density(ctx),
    });
    let handle = &*binding as *const InsetsBinding as jlong;
    frame.call_void(
        if window { "connect" } else { "connectPage" },
        "(JZ)V",
        &[JValue::Long(handle), JValue::Bool(edge_to_edge.into())],
    );
    let frame = frame.clone();
    ctx.on_cleanup(move || {
        frame.call_void("disconnect", "()V", &[]);
        drop(binding);
    });
}
