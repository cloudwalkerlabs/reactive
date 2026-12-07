use super::ButtonView;
use crate::Prop;
use crate::android::JavaObject;
use crate::android::callback::new_callback;
use crate::widgets::ButtonRole;
use crate::widgets::{self, NativeView};
use jni::objects::{JObject, JValue};
use reactive_core::Signal;

pub type Button = NativeView<JavaObject, ButtonView>;

pub static PROP_TITLE: Prop<Button, ButtonView, String> =
    Prop::new(|view, title| view.set_text("setText", &title));

pub static PROP_ENABLED: Prop<Button, ButtonView, bool> = Prop::new(|view, enabled| {
    view.call_void("setEnabled", "(Z)V", &[JValue::Bool(enabled.into())])
});

const SET_ON_CLICK: &str = "setOnClickListener";
const SET_ON_CLICK_SIG: &str = "(Landroid/view/View$OnClickListener;)V";

static PROP_ROLE: Prop<Button, ButtonView, ButtonRole> = Prop::new(|view, role| {
    use crate::android::java::{check, env};
    use jni::objects::JObject;
    let (attribute, fallback) = match role {
        ButtonRole::Primary => ("colorAccent", 0xff0067c0),
        ButtonRole::Destructive => ("colorError", 0xffb3261e),
        ButtonRole::Plain => {
            view.call_void(
                "setBackground",
                "(Landroid/graphics/drawable/Drawable;)V",
                &[JValue::Object(&JObject::null())],
            );
            return;
        }
        ButtonRole::Default => return,
    };
    let color = super::label::semantic_color(view, attribute, fallback);
    let mut env = env();
    let tint = env
        .call_static_method(
            "android/content/res/ColorStateList",
            "valueOf",
            "(I)Landroid/content/res/ColorStateList;",
            &[JValue::Int(color as i32)],
        )
        .and_then(|value| value.l());
    let tint = check(&env, tint, "button background tint");
    view.call_void(
        "setBackgroundTintList",
        "(Landroid/content/res/ColorStateList;)V",
        &[JValue::Object(&tint)],
    );
    let _ = env.delete_local_ref(tint);
});

impl widgets::Button for Button {
    fn new(title: impl Signal<Value = String> + 'static, on_click: impl Fn() + 'static) -> Self {
        NativeView::from_parts(
            move |ctx| {
                let button = ButtonView(super::new_view(ctx, "android/widget/Button"));
                let listener = new_callback(on_click);
                button.call_void(
                    SET_ON_CLICK,
                    SET_ON_CLICK_SIG,
                    &[JValue::Object(listener.as_obj())],
                );

                let button_ = button.clone();
                ctx.on_cleanup(move || {
                    button_.call_void(
                        SET_ON_CLICK,
                        SET_ON_CLICK_SIG,
                        &[JValue::Object(&JObject::null())],
                    );
                    listener.call_void("release", "()V", &[]);
                });
                button
            },
            Into::into,
            |_, _| {},
            Default::default(),
            &super::VIEW_REGISTRY_KEY,
        )
        .bind(PROP_TITLE, title)
    }

    fn role(self, role: ButtonRole) -> Self {
        use reactive_core::IntoSignal;
        self.bind(PROP_ROLE, role.into_signal())
    }

    fn enabled(self, value: impl Signal<Value = bool> + 'static) -> Self {
        self.bind(PROP_ENABLED, value)
    }
}
