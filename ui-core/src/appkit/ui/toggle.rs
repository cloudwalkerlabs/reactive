use crate::Prop;
use crate::apple::action_target::ActionTarget;
use crate::widgets::{self, NativeView};
use objc2::rc::Retained;
use objc2::{ClassType, MainThreadMarker, sel};
use objc2_app_kit::{NSControlStateValueOff, NSControlStateValueOn, NSSwitch, NSView};
use reactive_core::Signal;

pub type Toggle = NativeView<Retained<NSView>, Retained<NSSwitch>>;

static CHECKED: Prop<Toggle, Retained<NSSwitch>, bool> = Prop::new(|view, checked| {
    view.setState(if checked {
        NSControlStateValueOn
    } else {
        NSControlStateValueOff
    });
});
static ENABLED: Prop<Toggle, Retained<NSSwitch>, bool> =
    Prop::new(|view, enabled| view.setEnabled(enabled));

impl widgets::Toggle for Toggle {
    fn new(
        checked: impl Signal<Value = bool> + 'static,
        on_change: impl Fn(bool) + 'static,
    ) -> Self {
        NativeView::from_parts(
            move |_| {
                let mtm = MainThreadMarker::new().expect("must be on main thread");
                let view = NSSwitch::new(mtm);
                let target = ActionTarget::new(
                    move |sender| {
                        if let Some(toggle) = sender.downcast_ref::<NSSwitch>() {
                            on_change(toggle.state() == NSControlStateValueOn);
                        }
                    },
                    mtm,
                );
                unsafe {
                    view.setTarget(Some(target.as_object()));
                    view.setAction(Some(sel!(performAction:)));
                }
                ActionTarget::attach_to(target, view.as_super().as_super());
                view
            },
            |view| view.into_super().into_super(),
            |_, _| {},
            Default::default(),
            &super::VIEW_REGISTRY_KEY,
        )
        .bind(CHECKED, checked)
    }

    fn enabled(self, enabled: impl Signal<Value = bool> + 'static) -> Self {
        self.bind(ENABLED, enabled)
    }
}
