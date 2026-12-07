use crate::Prop;
use crate::apple::action_target::ActionTarget;
use crate::widgets::{self, NativeView};
use objc2::rc::Retained;
use objc2::{MainThreadMarker, sel};
use objc2_ui_kit::{UIControlEvents, UISwitch, UIView};
use reactive_core::Signal;

pub type Toggle = NativeView<Retained<UIView>, Retained<UISwitch>>;

static CHECKED: Prop<Toggle, Retained<UISwitch>, bool> =
    Prop::new(|view, checked| view.setOn(checked));
static ENABLED: Prop<Toggle, Retained<UISwitch>, bool> =
    Prop::new(|view, enabled| view.setEnabled(enabled));

impl widgets::Toggle for Toggle {
    fn new(
        checked: impl Signal<Value = bool> + 'static,
        on_change: impl Fn(bool) + 'static,
    ) -> Self {
        NativeView::from_parts(
            move |_| {
                let mtm = MainThreadMarker::new().expect("must be on main thread");
                let view = UISwitch::new(mtm);
                let target = ActionTarget::new(
                    move |sender| {
                        if let Some(toggle) = sender.downcast_ref::<UISwitch>() {
                            on_change(toggle.isOn());
                        }
                    },
                    mtm,
                );
                unsafe {
                    view.addTarget_action_forControlEvents(
                        Some(target.as_object()),
                        sel!(performAction:),
                        UIControlEvents::ValueChanged,
                    );
                }
                ActionTarget::attach_to(target, &view);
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
