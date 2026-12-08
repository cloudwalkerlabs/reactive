use crate::android::{JavaObject, java};
use crate::widgets::{Accessibility, AccessibilityRole, NativeAccessibility};
use jni::objects::{JObject, JValue};
use reactive_core::{SetupContext, Signal};
use std::rc::Rc;

const CLASS: &str = "io/cloudwalkerlabs/reactive/ReactiveDialogs";

impl NativeAccessibility for JavaObject {
    fn bind_accessibility(
        ctx: &SetupContext,
        view: Self,
        value: Rc<dyn Signal<Value = Accessibility>>,
    ) {
        ctx.create_effect(move |_, _| {
            let a11y = value.read();
            let role = match a11y.role {
                None => -1,
                Some(AccessibilityRole::Button) => 0,
                Some(AccessibilityRole::Header) => 1,
                Some(AccessibilityRole::Image) => 2,
                Some(AccessibilityRole::Link) => 3,
                Some(AccessibilityRole::StaticText) => 4,
                Some(AccessibilityRole::SearchField) => 5,
                Some(AccessibilityRole::Summary) => 6,
            };
            let env = java::env();
            let j_label = a11y
                .label
                .as_deref()
                .map(|s| java::check(&env, env.new_string(s), "a11y label"));
            let j_hint = a11y
                .hint
                .as_deref()
                .map(|s| java::check(&env, env.new_string(s), "a11y hint"));
            let null = JObject::null();
            let label_obj: &JObject = j_label.as_deref().unwrap_or(&null);
            let hint_obj: &JObject = j_hint.as_deref().unwrap_or(&null);
            java::call_static_void(
                CLASS,
                "applyAccessibility",
                "(Landroid/view/View;Ljava/lang/String;Ljava/lang/String;IZ)V",
                &[
                    JValue::Object(view.as_obj()),
                    JValue::Object(label_obj),
                    JValue::Object(hint_obj),
                    JValue::Int(role),
                    JValue::Bool(u8::from(a11y.hidden)),
                ],
            );
            if let Some(s) = j_label {
                let _ = env.delete_local_ref(s);
            }
            if let Some(s) = j_hint {
                let _ = env.delete_local_ref(s);
            }
        });
    }
}
