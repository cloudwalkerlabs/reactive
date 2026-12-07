use reactive_core::{SetupContext, Signal};
use std::rc::Rc;

/// Semantic role reported to assistive technologies (VoiceOver, TalkBack,
/// AT-SPI, UI Automation).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AccessibilityRole {
    Button,
    Header,
    Image,
    Link,
    StaticText,
    SearchField,
    Summary,
}

/// Semantic metadata attached to a native view via [`crate::widgets::CommonModifiers::accessibility`].
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Accessibility {
    pub label: Option<String>,
    pub hint: Option<String>,
    pub role: Option<AccessibilityRole>,
    pub hidden: bool,
}

impl Accessibility {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    pub fn role(mut self, role: AccessibilityRole) -> Self {
        self.role = Some(role);
        self
    }

    pub fn hidden(mut self, hidden: bool) -> Self {
        self.hidden = hidden;
        self
    }
}

impl Signal for Accessibility {
    type Value = Self;

    fn read(&self) -> Self::Value {
        self.clone()
    }
}

/// Platform hook invoked by [`crate::widgets::NativeView`] when a view carries
/// an [`Accessibility`] modifier.
pub trait NativeAccessibility: Sized {
    fn bind_accessibility(
        _ctx: &SetupContext,
        _view: Self,
        _value: Rc<dyn Signal<Value = Accessibility>>,
    ) {
    }
}

impl NativeAccessibility for () {}
