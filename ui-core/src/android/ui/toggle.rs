use crate::Prop;
use crate::android::{JavaObject, callback::new_callback};
use crate::widgets::{self, NativeView};
use jni::objects::{JObject, JValue};
use reactive_core::Signal;
use std::cell::Cell;
use std::rc::Rc;

#[derive(Clone)]
pub struct SwitchView(JavaObject);

pub type Toggle = NativeView<JavaObject, SwitchView>;

static ENABLED: Prop<Toggle, SwitchView, bool> = Prop::new(|view, enabled| {
    view.0
        .call_void("setEnabled", "(Z)V", &[JValue::Bool(enabled.into())])
});

const LISTENER: &str = "setOnCheckedChangeListener";
const LISTENER_SIG: &str = "(Landroid/widget/CompoundButton$OnCheckedChangeListener;)V";

impl widgets::Toggle for Toggle {
    fn new(
        checked: impl Signal<Value = bool> + 'static,
        on_change: impl Fn(bool) + 'static,
    ) -> Self {
        NativeView::from_parts(
            move |ctx| {
                let view = super::new_view(ctx, "android/widget/Switch");
                let updating = Rc::new(Cell::new(false));
                let callback = new_callback({
                    let view = view.clone();
                    let updating = updating.clone();
                    move || {
                        if !updating.get() {
                            on_change(view.call("isChecked", "()Z", &[]).z().expect("boolean"));
                        }
                    }
                });
                view.call_void(LISTENER, LISTENER_SIG, &[JValue::Object(callback.as_obj())]);
                let cleanup_view = view.clone();
                ctx.on_cleanup(move || {
                    cleanup_view.call_void(
                        LISTENER,
                        LISTENER_SIG,
                        &[JValue::Object(&JObject::null())],
                    );
                    callback.call_void("release", "()V", &[]);
                });
                let current = view.clone();
                ctx.create_effect(move |_, _| {
                    let checked = checked.read();
                    let was_updating = updating.replace(true);
                    current.call_void("setChecked", "(Z)V", &[JValue::Bool(checked.into())]);
                    updating.set(was_updating);
                });
                SwitchView(view)
            },
            |view| view.0,
            |_, _| {},
            Default::default(),
            &super::VIEW_REGISTRY_KEY,
        )
    }

    fn enabled(self, enabled: impl Signal<Value = bool> + 'static) -> Self {
        self.bind(ENABLED, enabled)
    }
}
