use super::flex::invalidate_layout;
use crate::apple::action_target::ActionTarget;
use crate::widgets::{ButtonRole, Color, Modifier, NativeView, WithModifier, use_theme};
use crate::{Prop, apple_view_props, widgets};
use objc2::rc::Retained;
use objc2::{ClassType, sel};
use objc2_app_kit::{NSButton, NSColor, NSView};
use objc2_foundation::{MainThreadMarker, NSString};
use reactive_core::{Component, SetupContext, Signal};

pub struct Button {
    view: NativeView<Retained<NSView>, Retained<NSButton>>,
    role: ButtonRole,
    accent: Option<Box<dyn Signal<Value = Color>>>,
}

impl Button {
    pub fn bind<FrameworkType: 'static, ValueType: 'static>(
        mut self,
        prop: Prop<FrameworkType, Retained<NSButton>, ValueType>,
        value: impl Signal<Value = ValueType> + 'static,
    ) -> Self {
        self.view = self.view.bind(prop, value);
        self
    }
}

apple_view_props! {
    Button on NSButton {
        pub enabled: bool;
        pub highlighted: bool;
    }
}

pub static PROP_TITLE: Prop<Button, Retained<NSButton>, String> = Prop::new(|view, title| {
    view.setTitle(&NSString::from_str(&title));
    invalidate_layout(view);
});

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
        button.setBordered(role != ButtonRole::Plain);
        match role {
            ButtonRole::Primary => {
                if let Some(accent) = accent {
                    let button = button.clone();
                    ctx.create_effect(move |_, _| {
                        let color = super::label::native_color(accent.read());
                        button.setBezelColor(Some(&color));
                    });
                } else if let Some(theme) = use_theme(ctx) {
                    let button = button.clone();
                    ctx.create_effect(move |_, _| {
                        let color = super::label::native_color(theme.read().colors.accent);
                        button.setBezelColor(Some(&color));
                    });
                } else {
                    button.setBezelColor(Some(&NSColor::controlAccentColor()));
                }
            }
            ButtonRole::Destructive => {
                button.setBezelColor(Some(&NSColor::systemRedColor()));
            }
            ButtonRole::Default | ButtonRole::Plain => {
                button.setBezelColor(None);
            }
        }
        invalidate_layout(&button);
    }
}

impl widgets::Button for Button {
    fn new(title: impl Signal<Value = String> + 'static, on_click: impl Fn() + 'static) -> Self {
        Self {
            view: NativeView::from_parts(
                move |_| {
                    let mtm = MainThreadMarker::new().expect("must be on main thread");
                    let target = ActionTarget::new(move |_| on_click(), mtm);
                    let button = unsafe {
                        NSButton::buttonWithTitle_target_action(
                            &NSString::new(),
                            Some(target.as_object()),
                            Some(sel!(performAction:)),
                            mtm,
                        )
                    };
                    ActionTarget::attach_to(target, button.as_super().as_super());
                    button
                },
                |button| button.into_super().into_super(),
                move |_, _| {},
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
