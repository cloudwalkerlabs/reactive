use crate::Prop;
use crate::widgets::{
    self, ButtonRole, Color, Modifier, NativeView, WithModifier, contrasting_foreground,
    shade_color, use_theme,
};
use naui_winui3::Microsoft::UI::Xaml::Controls::{Button as XamlButton, Control, TextBlock};
use naui_winui3::Microsoft::UI::Xaml::{
    Application, Media::Brush, ResourceDictionary, RoutedEventArgs, RoutedEventHandler, Style,
};
use reactive_core::{Component, SetupContext, Signal};
use std::cell::RefCell;
use windows::Foundation::PropertyValue;
use windows_core::{IInspectable, Interface};

pub struct Button {
    view: NativeView<super::NativeViewHandle, XamlButton>,
    role: ButtonRole,
    accent: Option<Box<dyn Signal<Value = Color>>>,
}

impl Button {
    pub fn bind<FrameworkType: 'static, ValueType: 'static>(
        mut self,
        prop: Prop<FrameworkType, XamlButton, ValueType>,
        value: impl Signal<Value = ValueType> + 'static,
    ) -> Self {
        self.view = self.view.bind(prop, value);
        self
    }

    pub(super) fn into_native_view(self) -> NativeView<super::NativeViewHandle, XamlButton> {
        self.view
    }
}

pub static PROP_CONTENT: Prop<Button, XamlButton, String> = Prop::new(|button, title| {
    let content = TextBlock::new().expect("failed to create WinUI Button content");
    super::ignore_error(content.SetText(&super::hstring(title)));
    super::ignore_error(button.SetContent(&content));
    super::ignore_error(button.InvalidateMeasure());
});

pub static PROP_ENABLED: Prop<Button, XamlButton, bool> =
    Prop::new(|button, enabled| super::ignore_error(button.SetIsEnabled(enabled)));

thread_local! {
    static CLICK_HANDLERS: RefCell<Vec<Option<Box<dyn Fn()>>>> = const { RefCell::new(Vec::new()) };
}

fn insert_click_handler(handler: impl Fn() + 'static) -> usize {
    CLICK_HANDLERS.with(|handlers| {
        let mut handlers = handlers.borrow_mut();
        if let Some((index, slot)) = handlers
            .iter_mut()
            .enumerate()
            .find(|(_, slot)| slot.is_none())
        {
            *slot = Some(Box::new(handler));
            index
        } else {
            handlers.push(Some(Box::new(handler)));
            handlers.len() - 1
        }
    })
}

fn call_click_handler(id: usize) {
    CLICK_HANDLERS.with(|handlers| {
        if let Some(Some(handler)) = handlers.borrow().get(id) {
            handler();
        }
    });
}

fn remove_click_handler(id: usize) {
    CLICK_HANDLERS.with(|handlers| {
        if let Some(slot) = handlers.borrow_mut().get_mut(id) {
            slot.take();
        }
    });
}

pub(super) fn set_resource_brush(resources: &ResourceDictionary, key: &str, brush: &Brush) {
    if let (Ok(key), Ok(value)) = (
        PropertyValue::CreateString(&super::hstring(key)),
        brush.cast::<IInspectable>(),
    ) {
        let _ = resources.Insert(&key, &value);
    }
}

fn apply_style(view: &XamlButton, name: &str) {
    if let Ok(style) = Application::Current()
        .and_then(|app| app.Resources())
        .and_then(|resources| {
            let key = PropertyValue::CreateString(&super::hstring(name))?;
            resources.Lookup(&key)
        })
        .and_then(|style| style.cast::<Style>())
    {
        super::ignore_error(view.SetStyle(&style));
    }
}

const ACCENT_RESOURCE_KEYS: [&str; 6] = [
    "AccentButtonBackground",
    "AccentButtonBackgroundPointerOver",
    "AccentButtonBackgroundPressed",
    "AccentButtonForeground",
    "AccentButtonForegroundPointerOver",
    "AccentButtonForegroundPressed",
];

fn clear_primary_accent(view: &XamlButton) {
    if let Ok(resources) = view.Resources() {
        for name in ACCENT_RESOURCE_KEYS {
            if let Ok(key) = PropertyValue::CreateString(&super::hstring(name)) {
                let _ = resources.Remove(&key);
            }
        }
    }
    if let Ok(prop) = Control::BackgroundProperty() {
        super::ignore_error(view.ClearValue(&prop));
    }
    if let Ok(prop) = Control::ForegroundProperty() {
        super::ignore_error(view.ClearValue(&prop));
    }
}

fn apply_primary_accent(view: &XamlButton, color: Color, had_override: bool) -> bool {
    if color == Color::Accent {
        if had_override {
            clear_primary_accent(view);
        }
        return false;
    }
    let Ok(bg) = super::label::color_brush(color) else {
        return had_override;
    };
    let hover = super::label::color_brush(shade_color(color, 0.10).unwrap_or(color))
        .unwrap_or_else(|_| bg.clone());
    let pressed = super::label::color_brush(shade_color(color, -0.14).unwrap_or(color))
        .unwrap_or_else(|_| bg.clone());
    let fg = super::label::color_brush(contrasting_foreground(color));

    if let Ok(resources) = view.Resources() {
        set_resource_brush(&resources, "AccentButtonBackground", &bg);
        set_resource_brush(&resources, "AccentButtonBackgroundPointerOver", &hover);
        set_resource_brush(&resources, "AccentButtonBackgroundPressed", &pressed);
        if let Ok(fg) = &fg {
            set_resource_brush(&resources, "AccentButtonForeground", fg);
            set_resource_brush(&resources, "AccentButtonForegroundPointerOver", fg);
            set_resource_brush(&resources, "AccentButtonForegroundPressed", fg);
        }
    }
    super::ignore_error(view.SetBackground(&bg));
    if let Ok(fg) = fg {
        super::ignore_error(view.SetForeground(&fg));
    }
    true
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
                apply_style(&button, "AccentButtonStyle");
                if let Some(accent) = accent {
                    let button = button.clone();
                    ctx.create_effect(move |_, had_override: Option<bool>| {
                        apply_primary_accent(&button, accent.read(), had_override.unwrap_or(false))
                    });
                } else if let Some(theme) = use_theme(ctx) {
                    let button = button.clone();
                    ctx.create_effect(move |_, had_override: Option<bool>| {
                        apply_primary_accent(
                            &button,
                            theme.read().colors.accent,
                            had_override.unwrap_or(false),
                        )
                    });
                }
            }
            ButtonRole::Plain => apply_style(&button, "SubtleButtonStyle"),
            ButtonRole::Destructive => {
                if let Ok(brush) = super::label::color_brush(Color::Destructive) {
                    super::ignore_error(button.SetBackground(&brush));
                }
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
                    let button = XamlButton::new().expect("failed to create WinUI Button");
                    let handler_id = insert_click_handler(on_click);
                    let handler = RoutedEventHandler::new(
                        move |_: windows_core::Ref<windows_core::IInspectable>,
                              _: windows_core::Ref<RoutedEventArgs>| {
                            call_click_handler(handler_id);
                            Ok(())
                        },
                    );
                    match button.Click(&handler) {
                        Ok(token) => {
                            let button_cleanup = button.clone();
                            ctx.on_cleanup(move || {
                                super::ignore_error(button_cleanup.RemoveClick(token));
                                remove_click_handler(handler_id);
                            });
                        }
                        Err(error) => {
                            tracing::warn!(?error, "failed to subscribe to WinUI Button Click");
                            ctx.on_cleanup(move || remove_click_handler(handler_id));
                        }
                    }
                    button
                },
                |button| super::to_element(&button),
                |_, _| {},
                Default::default(),
                &super::VIEW_REGISTRY_KEY,
            )
            .bind(PROP_CONTENT, title),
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
