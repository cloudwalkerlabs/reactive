use super::flex::invalidate_layout;
use crate::Prop;
use crate::apple::action_target::ActionTarget;
use crate::widgets::{self, ButtonRole, Color, Modifier, NativeView, WithModifier, use_theme};
use objc2::rc::Retained;
use objc2::{ClassType, MainThreadMarker, msg_send, sel};
use objc2_foundation::NSString;
use objc2_ui_kit::{UIButton, UIButtonType, UIColor, UIControlEvents, UIControlState, UIView};
use reactive_core::{Component, SetupContext, Signal};

pub struct Button {
    view: NativeView<Retained<UIView>, Retained<UIButton>>,
    role: ButtonRole,
    accent: Option<Box<dyn Signal<Value = Color>>>,
    enabled: Option<Box<dyn Signal<Value = bool>>>,
}

impl Button {
    pub fn bind<FrameworkType: 'static, ValueType: 'static>(
        mut self,
        prop: Prop<FrameworkType, Retained<UIButton>, ValueType>,
        value: impl Signal<Value = ValueType> + 'static,
    ) -> Self {
        self.view = self.view.bind(prop, value);
        self
    }
}

pub static PROP_TITLE: Prop<Button, Retained<UIButton>, String> = Prop::new(|view, title| {
    view.setTitle_forState(Some(&NSString::from_str(&title)), UIControlState::Normal);
    invalidate_layout(view);
});

pub static PROP_ENABLED: Prop<Button, Retained<UIButton>, bool> =
    Prop::new(|view, enabled| view.setEnabled(enabled));

fn apply_primary_accent(view: &UIButton, color: Color) {
    let bg = super::label::native_color(color);
    let fg = super::label::native_color(crate::widgets::contrasting_foreground(color));
    view.setBackgroundColor(Some(&bg));
    view.setTitleColor_forState(Some(&fg), UIControlState::Normal);
    view.setTitleColor_forState(
        Some(&fg.colorWithAlphaComponent(0.65)),
        UIControlState::Highlighted,
    );
    view.setTitleColor_forState(
        Some(&fg.colorWithAlphaComponent(0.55)),
        UIControlState::Disabled,
    );
}

impl WithModifier for Button {
    fn modifier(mut self, modifier: Modifier) -> Self {
        self.view = self.view.modifier(modifier);
        self
    }
}

impl Component for Button {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        let Self {
            view,
            role,
            accent,
            enabled,
        } = *self;
        let button = view.setup_in_component(ctx);
        let mut uses_custom_accent = false;
        match role {
            ButtonRole::Primary => {
                if let Some(accent) = accent {
                    uses_custom_accent = true;
                    let button = button.clone();
                    ctx.create_effect(move |_, _| {
                        apply_primary_accent(&button, accent.read());
                    });
                } else if let Some(theme) = use_theme(ctx) {
                    uses_custom_accent = true;
                    let button = button.clone();
                    ctx.create_effect(move |_, _| {
                        apply_primary_accent(&button, theme.read().colors.accent);
                    });
                } else {
                    let color: Retained<UIColor> =
                        unsafe { msg_send![UIColor::class(), systemBlueColor] };
                    button.setBackgroundColor(Some(&color));
                    let foreground = UIColor::whiteColor();
                    button.setTitleColor_forState(Some(&foreground), UIControlState::Normal);
                }
            }
            ButtonRole::Destructive => {
                let color: Retained<UIColor> =
                    unsafe { msg_send![UIColor::class(), systemRedColor] };
                button.setBackgroundColor(Some(&color));
                let foreground = UIColor::whiteColor();
                button.setTitleColor_forState(Some(&foreground), UIControlState::Normal);
            }
            ButtonRole::Default | ButtonRole::Plain => {
                button.setBackgroundColor(None);
                button.setTitleColor_forState(None, UIControlState::Normal);
            }
        }
        if let Some(enabled) = enabled {
            if uses_custom_accent {
                let button = button.clone();
                ctx.create_effect(move |_, _| {
                    let is_enabled = enabled.read();
                    button.setEnabled(is_enabled);
                    button.setAlpha(if is_enabled { 1.0 } else { 0.45 });
                });
            } else {
                PROP_ENABLED.bind(ctx, button, enabled);
            }
        }
    }
}

impl widgets::Button for Button {
    fn new(title: impl Signal<Value = String> + 'static, on_click: impl Fn() + 'static) -> Self {
        Self {
            view: NativeView::from_parts(
                move |_| {
                    let mtm = MainThreadMarker::new().expect("must be on main thread");
                    let button = UIButton::buttonWithType(UIButtonType::System, mtm);
                    let target = ActionTarget::new(move |_| on_click(), mtm);
                    unsafe {
                        button.addTarget_action_forControlEvents(
                            Some(target.as_object()),
                            sel!(performAction:),
                            UIControlEvents::PrimaryActionTriggered,
                        );
                    }
                    // UIControl does not retain its targets.
                    ActionTarget::attach_to(target, &button);
                    button
                },
                |button| button.into_super().into_super(),
                |_, _| {},
                Default::default(),
                &super::VIEW_REGISTRY_KEY,
            )
            .bind(PROP_TITLE, title),
            role: ButtonRole::Default,
            accent: None,
            enabled: None,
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
        self.enabled = Some(Box::new(value));
        self
    }
}
