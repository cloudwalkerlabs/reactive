use kale::platform::android::__jni::objects::JValue;
use kale::platform::android::__jni::sys::{JNIEnv, jclass, jint};
use kale::platform::android::JavaObject;
use kale::platform::android::ui::ACTIVITY;
use kale::prelude::*;
use kale::widgets::NativeView;

pub fn button() -> NativeView<JavaObject, JavaObject> {
    NativeView::from_parts(
        |ctx| {
            let activity = ctx.use_context(&ACTIVITY).expect("Kale activity").read();
            JavaObject::construct(
                "io/cloudwalkerlabs/kale/packaging/fixture/ProbeView",
                "(Landroid/content/Context;)V",
                &[JValue::Object(activity.as_obj())],
            )
        },
        |view| view,
        |_, _| {},
        Modifier::new().sized(250usize, 60usize),
        DefaultPlatform::native_view_registry_key(),
    )
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_io_cloudwalkerlabs_kale_packaging_fixture_ProbeView_nativeValue(
    _env: *mut JNIEnv,
    _class: jclass,
    clicks: jint,
) -> jint {
    42 + clicks
}
