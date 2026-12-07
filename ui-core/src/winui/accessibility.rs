use crate::widgets::{Accessibility, AccessibilityRole, NativeAccessibility};
use naui_winui3::Microsoft::UI::Xaml::Automation::AutomationProperties;
use naui_winui3::Microsoft::UI::Xaml::UIElement;
use reactive_core::{SetupContext, Signal};
use std::rc::Rc;

impl NativeAccessibility for UIElement {
    fn bind_accessibility(
        ctx: &SetupContext,
        view: Self,
        value: Rc<dyn Signal<Value = Accessibility>>,
    ) {
        ctx.create_effect(move |_, _| {
            let a11y = value.read();
            let label = if a11y.hidden {
                ""
            } else {
                a11y.label.as_deref().unwrap_or("")
            };
            super::ignore_error(AutomationProperties::SetName(&view, &super::hstring(label)));
            let hint = if a11y.hidden {
                ""
            } else {
                a11y.hint.as_deref().unwrap_or("")
            };
            super::ignore_error(AutomationProperties::SetHelpText(
                &view,
                &super::hstring(hint),
            ));
            let control_type = match a11y.role {
                Some(AccessibilityRole::Button) => "button",
                Some(AccessibilityRole::Header) => "heading",
                Some(AccessibilityRole::Image) => "image",
                Some(AccessibilityRole::Link) => "link",
                Some(AccessibilityRole::StaticText) => "text",
                Some(AccessibilityRole::SearchField) => "search",
                Some(AccessibilityRole::Summary) => "summary",
                None => "",
            };
            super::ignore_error(AutomationProperties::SetLocalizedControlType(
                &view,
                &super::hstring(control_type),
            ));
            let level = if a11y.role == Some(AccessibilityRole::Header) {
                1
            } else {
                0
            };
            super::ignore_error(AutomationProperties::SetLevel(&view, level));
        });
    }
}
