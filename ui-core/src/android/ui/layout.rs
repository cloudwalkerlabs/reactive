//! Custom layouts backed by `io.cloudwalkerlabs.reactive.ReactiveLayout`, a `ViewGroup`
//! whose `onMeasure`/`onLayout` call into a Rust [`ViewGroupLayout`].
//!
//! The Java class knows nothing about any layout algorithm. A container
//! creates the view with [`new_layout_view`], adds its children with
//! `addView`, and [`attach`]es an object that measures and places them.
//! [`Flex`](super::flex::Flex) is one such layout.

use crate::android::JavaObject;
use crate::android::app::register;
use crate::android::java::{check, env};
use jni::JNIEnv;
use jni::objects::{GlobalRef, JClass, JMethodID, JValue};
use jni::signature::{Primitive, ReturnType};
use jni::sys::{jint, jlong, jvalue};
use reactive_core::SetupContext;
use std::any::Any;
use std::ffi::c_void;
use std::rc::Rc;
use std::sync::OnceLock;

const CLASS: &str = "io/cloudwalkerlabs/reactive/ReactiveLayout";

struct ViewMethods {
    class: GlobalRef,
    measure: JMethodID,
    measured_width: JMethodID,
    measured_height: JMethodID,
    layout: JMethodID,
    force_layout: JMethodID,
}

fn view_methods(env: &mut JNIEnv) -> &'static ViewMethods {
    static METHODS: OnceLock<ViewMethods> = OnceLock::new();
    METHODS.get_or_init(|| {
        let class = env.find_class("android/view/View");
        let class = check(env, class, "android.view.View");
        let mut method = |name, signature| {
            let result = env.get_method_id(&class, name, signature);
            check(env, result, name)
        };
        let measure = method("measure", "(II)V");
        let measured_width = method("getMeasuredWidth", "()I");
        let measured_height = method("getMeasuredHeight", "()I");
        let layout = method("layout", "(IIII)V");
        let force_layout = method("forceLayout", "()V");
        let global = check(env, env.new_global_ref(&class), "View global ref");
        let _ = env.delete_local_ref(class);
        ViewMethods {
            class: global,
            measure,
            measured_width,
            measured_height,
            layout,
            force_layout,
        }
    })
}

/// Measure and layout passes of a `ReactiveLayout`, all values in pixels.
///
/// It is `Any` so a parent can tell which layout a child runs (see
/// [`attached_layout`]).
pub trait ViewGroupLayout: Any {
    /// `onMeasure`: returns the measured `(width, height)`. The result should
    /// honour both specs, e.g. through [`resolve_size`].
    fn measure(&self, width_spec: i32, height_spec: i32) -> (i32, i32);

    /// `onLayout`: positions the children within a `width` × `height` box,
    /// e.g. through [`measure_view`] and [`layout_view`].
    fn layout(&self, width: i32, height: i32);

    /// Called from `View.requestLayout()` when this layout or any descendant
    /// is invalidated. Must not re-entrantly borrow layout state.
    fn invalidate(&self) {}
}

/// Creates a `ReactiveLayout` with no layout attached yet. Until one is
/// attached it measures as small as its specs allow and places nothing.
pub fn new_layout_view(ctx: &SetupContext) -> JavaObject {
    super::new_view(ctx, CLASS)
}

/// Makes `layout` drive the measure and layout passes of `view`, a view from
/// [`new_layout_view`], until the component of `ctx` is disposed.
pub fn attach(ctx: &SetupContext, view: &JavaObject, layout: Rc<dyn ViewGroupLayout>) {
    // A thin pointer to the fat `Rc<dyn _>` fits the Java `long` field.
    let handle = Box::into_raw(Box::new(layout));
    view.set_long_field("nativeHandle", handle as jlong);
    ctx.on_cleanup({
        let view = view.clone();
        move || {
            view.set_long_field("nativeHandle", 0);
            drop(unsafe { Box::from_raw(handle) });
        }
    });
}

/// The layout [`attach`]ed to `view`, if `view` is a `ReactiveLayout` with one.
pub fn attached_layout(view: &JavaObject) -> Option<Rc<dyn ViewGroupLayout>> {
    let mut env = env();
    let is_layout = env.is_instance_of(view.as_obj(), CLASS);
    if !check(&env, is_layout, "is_instance_of") {
        return None;
    }
    let handle = env
        .get_field(view.as_obj(), "nativeHandle", "J")
        .and_then(|value| value.j());
    match check(&env, handle, "nativeHandle") {
        0 => None,
        // Non-zero, so attached and not yet cleaned up.
        handle => Some(unsafe { &*(handle as *const Rc<dyn ViewGroupLayout>) }.clone()),
    }
}

pub(crate) fn register_natives(env: &mut JNIEnv) {
    register(
        env,
        CLASS,
        &[
            ("nativeMeasure", "(JII)J", native_measure as *mut c_void),
            ("nativeLayout", "(JII)V", native_layout as *mut c_void),
            ("nativeInvalidate", "(J)V", native_invalidate as *mut c_void),
        ],
    );
}

/// The `handle` must come from [`attach`] and not yet be cleaned up; the Java
/// side only calls with a non-zero handle.
unsafe fn layout_from_handle<'a>(handle: jlong) -> &'a dyn ViewGroupLayout {
    unsafe { &**(handle as *const Rc<dyn ViewGroupLayout>) }
}

extern "system" fn native_measure(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    width_spec: jint,
    height_spec: jint,
) -> jlong {
    let (width, height) = unsafe { layout_from_handle(handle) }.measure(width_spec, height_spec);
    ((width as jlong) << 32) | (height as u32 as jlong)
}

extern "system" fn native_layout(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    width: jint,
    height: jint,
) {
    unsafe { layout_from_handle(handle) }.layout(width, height);
}

extern "system" fn native_invalidate(_env: JNIEnv, _class: JClass, handle: jlong) {
    unsafe { layout_from_handle(handle) }.invalidate();
}

/// `View.MeasureSpec`.
pub mod measure_spec {
    const MODE_MASK: i32 = 0b11 << 30;
    pub const UNSPECIFIED: i32 = 0;
    pub const EXACTLY: i32 = 1 << 30;
    pub const AT_MOST: i32 = 2 << 30;

    /// `MeasureSpec.makeMeasureSpec`; negative sizes clamp to zero.
    pub fn make(size: i32, mode: i32) -> i32 {
        (size.max(0) & !MODE_MASK) | mode
    }

    /// `MeasureSpec.getMode`
    pub fn mode(spec: i32) -> i32 {
        spec & MODE_MASK
    }

    /// `MeasureSpec.getSize`
    pub fn size(spec: i32) -> i32 {
        spec & !MODE_MASK
    }
}

/// Equivalent of `View.resolveSize`.
pub fn resolve_size(desired: i32, spec: i32) -> i32 {
    match measure_spec::mode(spec) {
        measure_spec::EXACTLY => measure_spec::size(spec),
        measure_spec::AT_MOST => desired.min(measure_spec::size(spec)),
        _ => desired,
    }
}

/// Calls `View.measure` on a child and returns its measured size in pixels.
pub fn measure_view(view: &JavaObject, width_spec: i32, height_spec: i32) -> (i32, i32) {
    let mut env = env();
    let methods = view_methods(&mut env);
    assert!(!view.as_obj().is_null(), "cannot measure a null View");
    let is_view = env.is_instance_of(view.as_obj(), &methods.class);
    if check(&env, is_view, "is View") {
        // SAFETY: this is a View and the cached IDs and argument/return types
        // match the View method descriptors. The cache retains the class.
        unsafe {
            let result = env.call_method_unchecked(
                view.as_obj(),
                methods.measure,
                ReturnType::Primitive(Primitive::Void),
                &[jvalue { i: width_spec }, jvalue { i: height_spec }],
            );
            check(&env, result, "View.measure");
            let mut dimension = |method, name| {
                let result = env
                    .call_method_unchecked(
                        view.as_obj(),
                        method,
                        ReturnType::Primitive(Primitive::Int),
                        &[],
                    )
                    .and_then(|value| value.i());
                check(&env, result, name)
            };
            return (
                dimension(methods.measured_width, "View.getMeasuredWidth"),
                dimension(methods.measured_height, "View.getMeasuredHeight"),
            );
        }
    }
    view.call_void(
        "measure",
        "(II)V",
        &[JValue::Int(width_spec), JValue::Int(height_spec)],
    );
    (
        view.call_int("getMeasuredWidth"),
        view.call_int("getMeasuredHeight"),
    )
}

/// Calls `View.layout` on a child with edges relative to its parent.
pub fn layout_view(view: &JavaObject, left: i32, top: i32, right: i32, bottom: i32) {
    let mut env = env();
    let methods = view_methods(&mut env);
    assert!(!view.as_obj().is_null(), "cannot lay out a null View");
    let is_view = env.is_instance_of(view.as_obj(), &methods.class);
    if check(&env, is_view, "is View") {
        // SAFETY: the receiver is a View and the cached descriptor is (IIII)V.
        let result = unsafe {
            env.call_method_unchecked(
                view.as_obj(),
                methods.layout,
                ReturnType::Primitive(Primitive::Void),
                &[
                    jvalue { i: left },
                    jvalue { i: top },
                    jvalue { i: right },
                    jvalue { i: bottom },
                ],
            )
        };
        check(&env, result, "View.layout");
        return;
    }
    view.call_void(
        "layout",
        "(IIII)V",
        &[
            JValue::Int(left),
            JValue::Int(top),
            JValue::Int(right),
            JValue::Int(bottom),
        ],
    );
}

/// Calls `View.forceLayout` on `view` so its next `measure`/`layout` pass will
/// not be short-circuited by Android's measure/layout cache.
pub fn force_layout_view(view: &JavaObject) {
    let mut env = env();
    let methods = view_methods(&mut env);
    assert!(!view.as_obj().is_null(), "cannot forceLayout a null View");
    let is_view = env.is_instance_of(view.as_obj(), &methods.class);
    if check(&env, is_view, "is View") {
        // SAFETY: the receiver is a View and the cached descriptor is ()V.
        let result = unsafe {
            env.call_method_unchecked(
                view.as_obj(),
                methods.force_layout,
                ReturnType::Primitive(Primitive::Void),
                &[],
            )
        };
        check(&env, result, "View.forceLayout");
        return;
    }
    view.call_void("forceLayout", "()V", &[]);
}
