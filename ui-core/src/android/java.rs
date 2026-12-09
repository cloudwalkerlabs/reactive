//! Thin helpers over the `jni` crate.
//!
//! All UI work happens on the Android main thread, which is always attached to
//! the JVM, so [`env`] is a cheap `GetEnv` call rather than an attach.

use jni::errors::{Error, Result};
use jni::objects::{GlobalRef, JClass, JObject, JValue, JValueOwned};
use jni::{JNIEnv, JavaVM};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, OnceLock};

static JAVA_VM: OnceLock<JavaVM> = OnceLock::new();
static APP_CLASSES: LazyLock<Mutex<HashMap<&'static str, GlobalRef>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

pub(crate) fn keep_app_class(env: &JNIEnv, name: &'static str, class: &JClass) {
    let class = check(env, env.new_global_ref(class), name);
    APP_CLASSES.lock().unwrap().insert(name, class);
}

pub(crate) fn app_class(name: &str) -> Option<GlobalRef> {
    APP_CLASSES.lock().unwrap().get(name).cloned()
}

pub(crate) fn call_static_void(class: &str, name: &str, sig: &str, args: &[JValue]) {
    let mut env = env();
    let result = match app_class(class) {
        Some(app_class) => {
            env.call_static_method(<&JClass>::from(app_class.as_obj()), name, sig, args)
        }
        None => env.call_static_method(class, name, sig, args),
    };
    check(&env, result, name);
}

pub(crate) fn call_static_object(
    class: &str,
    name: &str,
    sig: &str,
    args: &[JValue],
) -> Option<JavaObject> {
    let mut env = env();
    let result = match app_class(class) {
        Some(app_class) => {
            env.call_static_method(<&JClass>::from(app_class.as_obj()), name, sig, args)
        }
        None => env.call_static_method(class, name, sig, args),
    };
    let obj = check(&env, result, name).l().expect("object return");
    if obj.is_null() {
        return None;
    }
    let wrapped = JavaObject::new(&env, &obj);
    let _ = env.delete_local_ref(obj);
    Some(wrapped)
}

pub(crate) fn init_vm(vm: JavaVM) {
    let _ = JAVA_VM.set(vm);
}

pub(crate) fn vm() -> &'static JavaVM {
    JAVA_VM
        .get()
        .expect("JavaVM not initialised: was `android_main!` used?")
}

/// The JNI environment for the current thread, attaching it if necessary.
pub(crate) fn env() -> JNIEnv<'static> {
    vm().get_env()
        .or_else(|_| vm().attach_current_thread_permanently())
        .expect("attach current thread to the JVM")
}

/// Unwraps a JNI result. A pending Java exception is printed to logcat and
/// cleared before panicking, so it never leaks into unrelated JNI calls.
pub(crate) fn check<T>(env: &JNIEnv, result: Result<T>, what: &str) -> T {
    clear_exception(env, result).unwrap_or_else(|err| panic!("JNI call failed ({what}): {err}"))
}

fn clear_exception<T>(env: &JNIEnv, result: Result<T>) -> Result<T> {
    if matches!(result, Err(Error::JavaException)) {
        let _ = env.exception_describe();
        let _ = env.exception_clear();
    }
    result
}

/// A global reference to a Java object.
///
/// Equality is reference identity of the underlying `GlobalRef`: clones of the
/// same `JavaObject` compare equal, two separately created global refs to the
/// same Java object do not. This is all the view registries need and avoids a
/// JNI round-trip per comparison.
#[derive(Clone, Debug)]
pub struct JavaObject(GlobalRef);

impl PartialEq for JavaObject {
    fn eq(&self, other: &Self) -> bool {
        self.0.as_obj().as_raw() == other.0.as_obj().as_raw()
    }
}

impl Eq for JavaObject {}

impl JavaObject {
    pub fn new(env: &JNIEnv, obj: &JObject) -> Self {
        Self(check(env, env.new_global_ref(obj), "new_global_ref"))
    }

    /// Instantiates `class` with the given constructor.
    pub fn construct(class: &str, sig: &str, args: &[JValue]) -> Self {
        let mut env = env();
        // A layout or tick can construct widgets outside a Java native-method
        // frame, where FindClass only sees the boot class loader.
        let app_class = APP_CLASSES.lock().unwrap().get(class).cloned();
        let obj = match app_class {
            Some(app_class) => env.new_object(&app_class, sig, args),
            None => env.new_object(class, sig, args),
        };
        let obj = check(&env, obj, class);
        let this = Self::new(&env, &obj);
        let _ = env.delete_local_ref(obj);
        this
    }

    pub fn as_obj(&self) -> &JObject<'static> {
        self.0.as_obj()
    }

    pub fn call(&self, name: &str, sig: &str, args: &[JValue]) -> JValueOwned<'static> {
        self.try_call(name, sig, args)
            .unwrap_or_else(|err| panic!("JNI call failed ({name}): {err}"))
    }

    /// Calls a Java method whose failure the caller can handle. A pending Java
    /// exception is logged and cleared before returning the error.
    pub fn try_call(&self, name: &str, sig: &str, args: &[JValue]) -> Result<JValueOwned<'static>> {
        let mut env = env();
        let result = env.call_method(self.as_obj(), name, sig, args);
        clear_exception(&env, result)
    }

    pub fn call_void(&self, name: &str, sig: &str, args: &[JValue]) {
        self.call(name, sig, args);
    }

    pub fn call_int(&self, name: &str) -> i32 {
        self.call(name, "()I", &[]).i().expect("int return")
    }

    /// Calls a method returning an object and wraps it in a global ref.
    pub fn call_object(&self, name: &str, sig: &str, args: &[JValue]) -> Option<JavaObject> {
        let obj = self.call(name, sig, args).l().expect("object return");
        if obj.is_null() {
            return None;
        }
        let env = env();
        let result = Self::new(&env, &obj);
        let _ = env.delete_local_ref(obj);
        Some(result)
    }

    /// Calls a Java method returning a nullable String.
    pub fn try_call_string(&self, name: &str) -> Result<Option<String>> {
        let object = self.try_call(name, "()Ljava/lang/String;", &[])?.l()?;
        if object.is_null() {
            return Ok(None);
        }
        let mut env = env();
        let string = jni::objects::JString::from(object);
        let result = env.get_string(&string).map(String::from);
        let result = clear_exception(&env, result);
        let _ = env.delete_local_ref(string);
        result.map(Some)
    }

    pub fn set_long_field(&self, name: &str, value: i64) {
        let mut env = env();
        let result = env.set_field(self.as_obj(), name, "J", JValue::Long(value));
        check(&env, result, name);
    }

    pub fn is_same(&self, other: &JObject) -> bool {
        let env = env();
        let result = env.is_same_object(self.as_obj(), other);
        check(&env, result, "is_same_object")
    }

    /// Calls a `(CharSequence)V` setter such as `TextView.setText`.
    pub fn set_text(&self, method: &str, text: &str) {
        let env = env();
        let string = check(&env, env.new_string(text), "new_string");
        self.call_void(
            method,
            "(Ljava/lang/CharSequence;)V",
            &[JValue::Object(&string)],
        );
        let _ = env.delete_local_ref(string);
    }
}

impl JavaObject {
    pub fn get_float_field(&self, name: &str) -> f32 {
        let mut env = env();
        let result = env.get_field(self.as_obj(), name, "F").and_then(|v| v.f());
        check(&env, result, name)
    }
}
