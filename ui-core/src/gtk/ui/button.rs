use crate::Prop;
use crate::widgets::{
    self, ButtonRole, Color, Modifier, NativeView, WithModifier, contrasting_foreground,
    shade_color, use_theme,
};
use glib::object::Cast;
#[allow(deprecated)]
use gtk4::prelude::StyleContextExt;
use gtk4::prelude::{ButtonExt, WidgetExt};
use reactive_core::{Component, SetupContext, Signal};

pub struct Button {
    view: NativeView<gtk4::Widget, gtk4::Button>,
    role: ButtonRole,
    accent: Option<Box<dyn Signal<Value = Color>>>,
}

impl Button {
    pub fn bind<FrameworkType: 'static, ValueType: 'static>(
        mut self,
        prop: Prop<FrameworkType, gtk4::Button, ValueType>,
        value: impl Signal<Value = ValueType> + 'static,
    ) -> Self {
        self.view = self.view.bind(prop, value);
        self
    }

    pub(super) fn into_native_view(self) -> NativeView<gtk4::Widget, gtk4::Button> {
        self.view
    }
}

pub static PROP_LABEL: Prop<Button, gtk4::Button, String> =
    Prop::new(|btn, text| btn.set_label(&text));

pub static PROP_ENABLED: Prop<Button, gtk4::Button, bool> =
    Prop::new(|btn, enabled| btn.set_sensitive(enabled));

fn bind_primary_accent(
    button: &gtk4::Button,
    ctx: &mut SetupContext,
    color: impl Signal<Value = Color> + 'static,
) {
    let provider = gtk4::CssProvider::new();
    #[allow(deprecated)]
    let style = button.style_context();
    #[allow(deprecated)]
    style.add_provider(&provider, gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION);
    ctx.create_effect(move |_, _| {
        let accent = color.read();
        if accent == Color::Accent {
            provider.load_from_string("");
            return;
        }
        let bg = super::label::css_color(accent);
        let fg = super::label::css_color(contrasting_foreground(accent));
        let hover = shade_color(accent, 0.12)
            .map(super::label::css_color)
            .unwrap_or_else(|| bg.clone());
        let active = shade_color(accent, -0.15)
            .map(super::label::css_color)
            .unwrap_or_else(|| bg.clone());
        provider.load_from_string(&format!(
            "button.suggested-action {{ background-image: none; background-color: {bg}; color: {fg}; }}\
             button.suggested-action:hover {{ background-color: {hover}; }}\
             button.suggested-action:active {{ background-color: {active}; }}\
             button.suggested-action:disabled {{ opacity: 0.45; }}"
        ));
    });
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
        for class in ["suggested-action", "destructive-action", "flat"] {
            button.remove_css_class(class);
        }
        if let Some(class) = match role {
            ButtonRole::Primary => Some("suggested-action"),
            ButtonRole::Destructive => Some("destructive-action"),
            ButtonRole::Plain => Some("flat"),
            ButtonRole::Default => None,
        } {
            button.add_css_class(class);
        }
        if role == ButtonRole::Primary {
            if let Some(accent) = accent {
                bind_primary_accent(&button, ctx, accent);
            } else if let Some(theme) = use_theme(ctx) {
                bind_primary_accent(&button, ctx, move || theme.read().colors.accent);
            }
        }
    }
}

impl widgets::Button for Button {
    fn new(title: impl Signal<Value = String> + 'static, on_click: impl Fn() + 'static) -> Self {
        Self {
            view: NativeView::from_parts(
                move |_| {
                    let button = gtk4::Button::new();
                    button.connect_clicked(move |_| on_click());
                    button
                },
                |b| b.upcast(),
                |_, _| {},
                Default::default(),
                &super::VIEW_REGISTRY_KEY,
            )
            .bind(PROP_LABEL, title),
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
