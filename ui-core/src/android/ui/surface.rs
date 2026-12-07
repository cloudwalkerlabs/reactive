use super::label::native_color;
use crate::android::JavaObject;
use crate::widgets::{COLOR_SCHEME, surface::SurfaceSignal};
use jni::objects::{JObject, JValue};
use reactive_core::{SetupContext, Signal};

pub(super) fn bind(ctx: &SetupContext, view: JavaObject, style: SurfaceSignal) {
    let drawable = JavaObject::construct("android/graphics/drawable/GradientDrawable", "()V", &[]);
    let scheme = ctx.use_context(&COLOR_SCHEME);
    ctx.create_effect(move |_, _| {
        scheme.read();
        let style = style.read().normalized();
        view.call_void("setAlpha", "(F)V", &[JValue::Float(style.opacity)]);
        if style.background.is_none() && style.border.is_none() {
            view.call_void(
                "setBackground",
                "(Landroid/graphics/drawable/Drawable;)V",
                &[JValue::Object(&JObject::null())],
            );
            return;
        }
        let res = view
            .call_object("getResources", "()Landroid/content/res/Resources;", &[])
            .expect("view resources");
        let metrics = res
            .call_object("getDisplayMetrics", "()Landroid/util/DisplayMetrics;", &[])
            .expect("display metrics");
        let density = metrics.get_float_field("density");
        let background = style
            .background
            .map_or(0, |color| native_color(&view, color));
        let (width, stroke) = style.border.map_or((0, 0), |(width, color)| {
            ((width * density).round() as i32, native_color(&view, color))
        });
        drawable.call_void("setColor", "(I)V", &[JValue::Int(background as i32)]);
        drawable.call_void(
            "setCornerRadius",
            "(F)V",
            &[JValue::Float(style.corner_radius * density)],
        );
        drawable.call_void(
            "setStroke",
            "(II)V",
            &[JValue::Int(width), JValue::Int(stroke as i32)],
        );
        view.call_void(
            "setBackground",
            "(Landroid/graphics/drawable/Drawable;)V",
            &[JValue::Object(drawable.as_obj())],
        );
    });
}
