//! Stand-in until the AppKit backend gets a real Stack. Renders an empty
//! `NSView` so layouts stay intact, and logs a warning, like the UIKit and
//! Android `Unsupported` placeholders.

use crate::widgets::{self, Alignment, Modifier, NativeView};
use objc2::MainThreadMarker;
use objc2_app_kit::NSView;
use reactive_core::{Component, SetupContext, Signal};

pub struct Stack;

impl widgets::Stack for Stack {
    fn new() -> Self {
        Self
    }

    fn alignment(self, _alignment: impl Signal<Value = Alignment> + 'static) -> Self {
        self
    }

    fn child(self, _child: impl Component + 'static) -> Self {
        self
    }
}

impl Component for Stack {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        tracing::warn!("Stack is not implemented on AppKit yet");
        NativeView::from_parts(
            |_| NSView::new(MainThreadMarker::new().expect("must be on main thread")),
            |view| view,
            |_, _| {},
            Modifier::default(),
            &super::VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);
    }
}
