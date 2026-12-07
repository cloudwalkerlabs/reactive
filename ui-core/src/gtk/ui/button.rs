use crate::Prop;
use crate::widgets;
use crate::widgets::ButtonRole;
use crate::widgets::NativeView;
use glib::object::Cast;
use gtk4::prelude::{ButtonExt, WidgetExt};
use reactive_core::Signal;

pub type Button = NativeView<gtk4::Widget, gtk4::Button>;

pub static PROP_LABEL: Prop<Button, gtk4::Button, String> =
    Prop::new(|btn, text| btn.set_label(&text));

pub static PROP_ENABLED: Prop<Button, gtk4::Button, bool> =
    Prop::new(|btn, enabled| btn.set_sensitive(enabled));

static PROP_ROLE: Prop<Button, gtk4::Button, ButtonRole> = Prop::new(|view, role| {
    for class in ["suggested-action", "destructive-action", "flat"] {
        view.remove_css_class(class);
    }
    if let Some(class) = match role {
        ButtonRole::Primary => Some("suggested-action"),
        ButtonRole::Destructive => Some("destructive-action"),
        ButtonRole::Plain => Some("flat"),
        ButtonRole::Default => None,
    } {
        view.add_css_class(class);
    }
});

impl widgets::Button for Button {
    fn new(title: impl Signal<Value = String> + 'static, on_click: impl Fn() + 'static) -> Self {
        NativeView::from_parts(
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
        .bind(PROP_LABEL, title)
    }

    fn role(self, role: ButtonRole) -> Self {
        use reactive_core::IntoSignal;
        self.bind(PROP_ROLE, role.into_signal())
    }

    fn enabled(self, value: impl Signal<Value = bool> + 'static) -> Self {
        self.bind(PROP_ENABLED, value)
    }
}
