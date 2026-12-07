use crate::widgets::{Accessibility, AccessibilityRole, NativeAccessibility};
use objc2::rc::Retained;
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityButtonRole, NSAccessibilityGroupRole, NSAccessibilityImageRole,
    NSAccessibilityLinkRole, NSAccessibilityStaticTextRole, NSAccessibilityTextFieldRole, NSView,
};
use objc2_foundation::NSString;
use reactive_core::{SetupContext, Signal};
use std::rc::Rc;

impl NativeAccessibility for Retained<NSView> {
    fn bind_accessibility(
        ctx: &SetupContext,
        view: Self,
        value: Rc<dyn Signal<Value = Accessibility>>,
    ) {
        ctx.create_effect(move |_, _| {
            let a11y = value.read();
            let label = a11y.label.as_deref().map(NSString::from_str);
            view.setAccessibilityLabel(label.as_deref());
            let hint = a11y.hint.as_deref().map(NSString::from_str);
            view.setAccessibilityHelp(hint.as_deref());
            if let Some(role) = a11y.role {
                let ns_role = unsafe {
                    match role {
                        AccessibilityRole::Button => NSAccessibilityButtonRole,
                        AccessibilityRole::Header | AccessibilityRole::StaticText => {
                            NSAccessibilityStaticTextRole
                        }
                        AccessibilityRole::Image => NSAccessibilityImageRole,
                        AccessibilityRole::Link => NSAccessibilityLinkRole,
                        AccessibilityRole::SearchField => NSAccessibilityTextFieldRole,
                        AccessibilityRole::Summary => NSAccessibilityGroupRole,
                    }
                };
                view.setAccessibilityRole(Some(ns_role));
            }
            if a11y.hidden {
                view.setAccessibilityElement(false);
            } else if a11y.label.is_some() || a11y.hint.is_some() || a11y.role.is_some() {
                view.setAccessibilityElement(true);
            }
        });
    }
}
