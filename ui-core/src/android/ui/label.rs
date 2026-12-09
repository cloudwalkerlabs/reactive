use super::TextView;
use crate::Prop;
use crate::android::JavaObject;
use crate::widgets::Color;
use crate::widgets::FontWeight;
use crate::widgets::{self, NativeView, TextAlignment};
use jni::objects::JValue;
use reactive_core::{Signal, SignalExt};

pub type Label = NativeView<JavaObject, TextView>;

pub static PROP_TEXT: Prop<Label, TextView, String> =
    Prop::new(|view, text| view.set_text("setText", &text));

/// Size in `sp`, so the user's font scale is respected.
pub static PROP_FONT_SIZE: Prop<Label, TextView, f64> =
    Prop::new(|view, size| view.call_void("setTextSize", "(F)V", &[JValue::Float(size as f32)]));

/// One of the `View.TEXT_ALIGNMENT_*` constants.
pub static PROP_TEXT_ALIGNMENT: Prop<Label, TextView, i32> = Prop::new(|view, alignment| {
    view.call_void("setTextAlignment", "(I)V", &[JValue::Int(alignment)])
});

const TEXT_ALIGNMENT_CENTER: i32 = 4;
const TEXT_ALIGNMENT_VIEW_START: i32 = 5;
const TEXT_ALIGNMENT_VIEW_END: i32 = 6;

static PROP_COLOR: Prop<Label, TextView, Color> = Prop::new(|view, color| {
    view.call_void(
        "setTextColor",
        "(I)V",
        &[JValue::Int(native_color(view, color) as i32)],
    );
});

static PROP_MAX_LINES: Prop<Label, TextView, Option<usize>> = Prop::new(|view, lines| {
    use jni::objects::JObject;
    let mut env = crate::android::java::env();
    let truncate = if lines.is_some() {
        let value = env
            .get_static_field(
                "android/text/TextUtils$TruncateAt",
                "END",
                "Landroid/text/TextUtils$TruncateAt;",
            )
            .and_then(|value| value.l());
        crate::android::java::check(&env, value, "trailing ellipsis")
    } else {
        JObject::null()
    };
    view.call_void(
        "setMaxLines",
        "(I)V",
        &[JValue::Int(lines.map_or(i32::MAX, |lines| {
            lines.clamp(1, i32::MAX as usize) as i32
        }))],
    );
    view.call_void(
        "setEllipsize",
        "(Landroid/text/TextUtils$TruncateAt;)V",
        &[JValue::Object(&truncate)],
    );
    let _ = env.delete_local_ref(truncate);
});

static PROP_WEIGHT: Prop<Label, TextView, FontWeight> = Prop::new(|view, weight| {
    use crate::android::java::{check, env};
    use jni::objects::JObject;
    let mut env = env();
    let version = env
        .get_static_field("android/os/Build$VERSION", "SDK_INT", "I")
        .and_then(|value| value.i());
    if check(&env, version, "Android SDK version") < 28 {
        view.call_void(
            "setTypeface",
            "(Landroid/graphics/Typeface;I)V",
            &[
                JValue::Object(&JObject::null()),
                JValue::Int(i32::from(matches!(
                    weight,
                    FontWeight::Semibold | FontWeight::Bold
                ))),
            ],
        );
        return;
    }
    let typeface = env
        .call_static_method(
            "android/graphics/Typeface",
            "create",
            "(Landroid/graphics/Typeface;IZ)Landroid/graphics/Typeface;",
            &[
                JValue::Object(&JObject::null()),
                JValue::Int(weight as i32),
                JValue::Bool(0),
            ],
        )
        .and_then(|value| value.l());
    let typeface = check(&env, typeface, "create font with weight");
    view.call_void(
        "setTypeface",
        "(Landroid/graphics/Typeface;)V",
        &[JValue::Object(&typeface)],
    );
    let _ = env.delete_local_ref(typeface);
});

impl widgets::Label for Label {
    fn new(text: impl Signal<Value = String> + 'static) -> Self {
        NativeView::from_parts(
            |ctx| TextView(super::new_view(ctx, "android/widget/TextView")),
            Into::into,
            |_, _| {},
            Default::default(),
            &super::VIEW_REGISTRY_KEY,
        )
        .bind(PROP_TEXT, text)
        .bind_theme_default("color", |view, ctx, theme| {
            PROP_COLOR.bind(ctx, view, move || theme.read().colors.text_primary);
        })
        .bind_theme_default("font_size", |view, ctx, theme| {
            PROP_FONT_SIZE
                .bind_if_changed(ctx, view, move || theme.read().typography.body.font_size);
        })
        .bind_theme_default("font_weight", |view, ctx, theme| {
            PROP_WEIGHT
                .bind_if_changed(ctx, view, move || theme.read().typography.body.font_weight);
        })
    }

    fn color(self, color: impl Signal<Value = Color> + 'static) -> Self {
        self.bind_keyed("color", move |view, ctx| {
            PROP_COLOR.bind(ctx, view, color);
        })
    }

    fn max_lines(self, lines: impl Signal<Value = Option<usize>> + 'static) -> Self {
        self.bind(PROP_MAX_LINES, lines)
    }

    fn font_weight(self, weight: impl Signal<Value = FontWeight> + 'static) -> Self {
        self.bind_keyed("font_weight", move |view, ctx| {
            PROP_WEIGHT.bind_if_changed(ctx, view, weight);
        })
    }

    fn font_size(self, size: impl Signal<Value = f64> + 'static) -> Self {
        self.bind_keyed("font_size", move |view, ctx| {
            PROP_FONT_SIZE.bind_if_changed(ctx, view, size);
        })
    }

    fn alignment(self, alignment: impl Signal<Value = TextAlignment> + 'static) -> Self {
        self.bind(
            PROP_TEXT_ALIGNMENT,
            alignment.map_value(|a| match a {
                TextAlignment::Leading => TEXT_ALIGNMENT_VIEW_START,
                TextAlignment::Center => TEXT_ALIGNMENT_CENTER,
                TextAlignment::Trailing => TEXT_ALIGNMENT_VIEW_END,
            }),
        )
    }
}

pub(super) fn semantic_color(view: &JavaObject, attribute: &str, fallback: u32) -> u32 {
    use crate::android::java::{check, env};
    let mut env = env();
    let attr = env
        .get_static_field("android/R$attr", attribute, "I")
        .and_then(|value| value.i());
    let attr = check(&env, attr, attribute);
    let attrs = check(&env, env.new_int_array(1), "color attribute array");
    check(
        &env,
        env.set_int_array_region(&attrs, 0, &[attr]),
        "set color attribute",
    );
    let context = view
        .call("getContext", "()Landroid/content/Context;", &[])
        .l()
        .expect("view context");
    let typed = env
        .call_method(
            &context,
            "obtainStyledAttributes",
            "([I)Landroid/content/res/TypedArray;",
            &[JValue::Object(&attrs)],
        )
        .and_then(|typed| typed.l());
    let typed = check(&env, typed, "obtain color attributes");
    let value = env
        .call_method(
            &typed,
            "getColor",
            "(II)I",
            &[JValue::Int(0), JValue::Int(fallback as i32)],
        )
        .and_then(|value| value.i());
    let value = check(&env, value, "read themed color");
    let recycled = env.call_method(&typed, "recycle", "()V", &[]);
    check(&env, recycled, "recycle color attributes");
    for object in [context, typed, attrs.into()] {
        let _ = env.delete_local_ref(object);
    }
    value as u32
}

pub(super) fn native_color(view: &JavaObject, color: Color) -> u32 {
    match color {
        Color::Label => semantic_color(view, "textColorPrimary", 0xff000000),
        Color::SecondaryLabel => semantic_color(view, "textColorSecondary", 0xff606060),
        Color::Background => semantic_color(view, "colorBackground", 0xffffffff),
        Color::SecondaryBackground => semantic_color(view, "colorBackgroundFloating", 0xfff6f6f6),
        Color::Accent => semantic_color(view, "colorAccent", 0xff0067c0),
        Color::Destructive => semantic_color(view, "colorError", 0xffb3261e),
        Color::Separator => semantic_color(view, "colorControlNormal", 0xff808080),
        Color::Rgba { .. } => {
            let [r, g, b, a] = color.rgba8().unwrap();
            u32::from_be_bytes([a, r, g, b])
        }
    }
}

/// Builds a two-state Android `ColorStateList` with a dimmed disabled state
/// (`-android.R.attr.state_enabled`) and a full-alpha default state.
pub(super) fn apply_color_state_list(
    view: &JavaObject,
    method: &str,
    argb: u32,
    disabled_alpha_scale: f32,
) {
    use crate::android::java::{check, env};
    use jni::objects::JObject;

    let [a, r, g, b] = argb.to_be_bytes();
    let disabled_a = ((f32::from(a)) * disabled_alpha_scale)
        .round()
        .clamp(0.0, 255.0) as u8;
    let disabled_argb = u32::from_be_bytes([disabled_a, r, g, b]);

    let mut env = env();
    let state_enabled = env
        .get_static_field("android/R$attr", "state_enabled", "I")
        .and_then(|v| v.i());
    let state_enabled = check(&env, state_enabled, "android.R.attr.state_enabled");

    let disabled_row = check(&env, env.new_int_array(1), "disabled state row");
    check(
        &env,
        env.set_int_array_region(&disabled_row, 0, &[-state_enabled]),
        "set disabled state",
    );
    let default_row = check(&env, env.new_int_array(0), "default state row");
    let states = env.new_object_array(2, "[I", JObject::null());
    let states = check(&env, states, "state matrix");
    let res = env.set_object_array_element(&states, 0, &disabled_row);
    check(&env, res, "set disabled state row");
    let res = env.set_object_array_element(&states, 1, &default_row);
    check(&env, res, "set default state row");

    let colors = env.new_int_array(2);
    let colors = check(&env, colors, "state colors");
    let res = env.set_int_array_region(&colors, 0, &[disabled_argb as i32, argb as i32]);
    check(&env, res, "set state colors");

    let list = env.new_object(
        "android/content/res/ColorStateList",
        "([[I[I)V",
        &[JValue::Object(&states), JValue::Object(&colors)],
    );
    let list = check(&env, list, "ColorStateList");
    view.call_void(
        method,
        "(Landroid/content/res/ColorStateList;)V",
        &[JValue::Object(&list)],
    );
    for obj in [
        list,
        colors.into(),
        states.into(),
        default_row.into(),
        disabled_row.into(),
    ] {
        let _ = env.delete_local_ref(obj);
    }
}
