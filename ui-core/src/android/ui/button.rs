use super::ButtonView;
use crate::Prop;
use crate::android::JavaObject;
use crate::android::callback::new_callback;
use crate::widgets::{self, ButtonRole, Color, Modifier, NativeView, WithModifier, use_theme};
use jni::objects::{JObject, JValue};
use reactive_core::{Component, SetupContext, Signal};

pub struct Button {
    view: NativeView<JavaObject, ButtonView>,
    role: ButtonRole,
    accent: Option<Box<dyn Signal<Value = Color>>>,
}

impl Button {
    pub fn bind<FrameworkType: 'static, ValueType: 'static>(
        mut self,
        prop: Prop<FrameworkType, ButtonView, ValueType>,
        value: impl Signal<Value = ValueType> + 'static,
    ) -> Self {
        self.view = self.view.bind(prop, value);
        self
    }
}

pub static PROP_TITLE: Prop<Button, ButtonView, String> =
    Prop::new(|view, title| view.set_text("setText", &title));

pub static PROP_ENABLED: Prop<Button, ButtonView, bool> = Prop::new(|view, enabled| {
    view.call_void("setEnabled", "(Z)V", &[JValue::Bool(enabled.into())])
});

const SET_ON_CLICK: &str = "setOnClickListener";
const SET_ON_CLICK_SIG: &str = "(Landroid/view/View$OnClickListener;)V";

fn apply_primary_accent(view: &ButtonView, color: Color) {
    let bg = super::label::native_color(view, color);
    let fg = super::label::native_color(view, crate::widgets::contrasting_foreground(color));
    super::label::apply_color_state_list(view, "setBackgroundTintList", bg, 0.38);
    super::label::apply_color_state_list(view, "setTextColor", fg, 0.55);
}

impl WithModifier for Button {
    fn modifier(mut self, modifier: Modifier) -> Self {
        self.view = self.view.modifier(modifier);
        self
    }
}

impl Component for Button {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        let Self { view, role, accent } = *self;
        let button = view.setup_in_component(ctx);
        match role {
            ButtonRole::Primary => {
                if let Some(accent) = accent {
                    let button = button.clone();
                    ctx.create_effect(move |_, _| {
                        apply_primary_accent(&button, accent.read());
                    });
                } else if let Some(theme) = use_theme(ctx) {
                    let button = button.clone();
                    ctx.create_effect(move |_, _| {
                        apply_primary_accent(&button, theme.read().colors.accent);
                    });
                } else {
                    let color = super::label::semantic_color(&button, "colorAccent", 0xff0067c0);
                    super::label::apply_color_state_list(
                        &button,
                        "setBackgroundTintList",
                        color,
                        0.38,
                    );
                }
            }
            ButtonRole::Destructive => {
                let color = super::label::semantic_color(&button, "colorError", 0xffb3261e);
                super::label::apply_color_state_list(&button, "setBackgroundTintList", color, 0.38);
            }
            ButtonRole::Plain => {
                button.call_void(
                    "setBackground",
                    "(Landroid/graphics/drawable/Drawable;)V",
                    &[JValue::Object(&JObject::null())],
                );
            }
            ButtonRole::Default => {}
        }
    }
}

impl widgets::Button for Button {
    fn new(title: impl Signal<Value = String> + 'static, on_click: impl Fn() + 'static) -> Self {
        Self {
            view: NativeView::from_parts(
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
            .bind(PROP_TITLE, title),
            role: ButtonRole::Default,
            accent: None,
        }
    }

    fn role(mut self, role: ButtonRole) -> Self {
        self.role = role;
        self
    }

    fn accent(mut self, color: impl Signal<Value = Color> + 'static) -> Self {
        self.accent = Some(Box::new(color));
        self
    }

    fn enabled(mut self, value: impl Signal<Value = bool> + 'static) -> Self {
        self.view = self.view.bind(PROP_ENABLED, value);
        self
    }
}
