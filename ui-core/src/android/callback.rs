//! `io.cloudwalkerlabs.reactive.NativeCallback`: a Java listener that forwards to a Rust
//! closure. The closure is freed by `release()`, which the owning component
//! calls on cleanup.

use super::app::register;
use super::java::JavaObject;
use jni::JNIEnv;
use jni::objects::{JClass, JValue};
use jni::sys::jlong;
use std::ffi::c_void;
use std::rc::Rc;

type Callback = Rc<dyn Fn()>;

pub(crate) const CLASS: &str = "io/cloudwalkerlabs/reactive/NativeCallback";

/// Creates a `NativeCallback` running `f` on the main thread.
pub(crate) fn new_callback(f: impl Fn() + 'static) -> JavaObject {
    let handle = Box::into_raw(Box::new(Rc::new(f) as Callback));
    JavaObject::construct(CLASS, "(J)V", &[JValue::Long(handle as jlong)])
}

pub(crate) fn register_natives(env: &mut JNIEnv) {
    register(
        env,
        CLASS,
        &[
            ("nativeInvoke", "(J)V", native_invoke as *mut c_void),
            ("nativeRelease", "(J)V", native_release as *mut c_void),
        ],
    );
}

extern "system" fn native_invoke(_env: JNIEnv, _class: JClass, handle: jlong) {
    // Clone the Rc so the closure stays alive even if it calls `release()`
    // on its own NativeCallback during execution.
    let callback = unsafe { (&*(handle as *const Callback)).clone() };
    callback();
}

extern "system" fn native_release(_env: JNIEnv, _class: JClass, handle: jlong) {
    drop(unsafe { Box::from_raw(handle as *mut Callback) });
}
