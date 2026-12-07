use crate::widgets::{Accessibility, AccessibilityRole, NativeAccessibility};
use gtk4::prelude::*;
use reactive_core::{SetupContext, Signal};
use std::rc::Rc;

impl NativeAccessibility for gtk4::Widget {
    fn bind_accessibility(
        ctx: &SetupContext,
        view: Self,
        value: Rc<dyn Signal<Value = Accessibility>>,
    ) {
        ctx.create_effect(move |_, _| {
            let a11y = value.read();
            if let Some(label) = a11y.label.as_deref() {
                view.update_property(&[gtk4::accessible::Property::Label(label)]);
            } else {
                view.reset_property(gtk4::AccessibleProperty::Label);
            }
            if let Some(hint) = a11y.hint.as_deref() {
                view.update_property(&[gtk4::accessible::Property::Description(hint)]);
            } else {
                view.reset_property(gtk4::AccessibleProperty::Description);
            }
            if let Some(role) = a11y.role {
                let desc = match role {
                    AccessibilityRole::Button => "button",
                    AccessibilityRole::Header => "heading",
                    AccessibilityRole::Image => "image",
                    AccessibilityRole::Link => "link",
                    AccessibilityRole::StaticText => "text",
                    AccessibilityRole::SearchField => "search",
                    AccessibilityRole::Summary => "summary",
                };
                view.update_property(&[gtk4::accessible::Property::RoleDescription(desc)]);
            } else {
                view.reset_property(gtk4::AccessibleProperty::RoleDescription);
            }
            view.update_state(&[gtk4::accessible::State::Hidden(a11y.hidden)]);
        });
    }
}
