use super::flex::invalidate_layout;
use crate::Prop;
use crate::apple::action_target::ActionTarget;
use crate::widgets::secure_input::SecureModel;
use crate::widgets::{self, NativeView, TextEditor};
use objc2::rc::Retained;
use objc2::{MainThreadMarker, sel};
use objc2_foundation::NSString;
use objc2_ui_kit::{UIControlEvents, UITextField, UITextInputTraits, UIView};
use reactive_core::Signal;
use std::rc::Rc;

pub type SecureInput = NativeView<Retained<UIView>, Retained<UITextField>>;

static PLACEHOLDER: Prop<SecureInput, Retained<UITextField>, String> = Prop::new(|view, text| {
    view.setPlaceholder(Some(&NSString::from_str(&text)));
    invalidate_layout(view);
});

impl widgets::SecureInput for SecureInput {
    fn new(editor: TextEditor) -> Self {
        NativeView::from_parts(
            move |ctx| {
                let mtm = MainThreadMarker::new().expect("must be on main thread");
                let view = UITextField::new(mtm);
                view.setSecureTextEntry(true);
                let model = Rc::new(SecureModel::new(editor));
                let target = ActionTarget::new(
                    {
                        let model = model.clone();
                        move |sender| {
                            if let Some(view) = sender.downcast_ref::<UITextField>() {
                                model.changed(text(view), |value| {
                                    view.setText(Some(&NSString::from_str(value)))
                                });
                            }
                        }
                    },
                    mtm,
                );
                unsafe {
                    view.addTarget_action_forControlEvents(
                        Some(target.as_object()),
                        sel!(performAction:),
                        UIControlEvents::EditingChanged,
                    );
                }
                ActionTarget::attach_to(target, &view);
                let native = view.clone();
                ctx.create_effect(move |_, _| {
                    model.sync(
                        || text(&native),
                        |value| native.setText(Some(&NSString::from_str(value))),
                    )
                });
                view
            },
            |view| view.into_super().into_super(),
            |_, _| {},
            Default::default(),
            &super::VIEW_REGISTRY_KEY,
        )
    }

    fn placeholder(self, placeholder: impl Signal<Value = String> + 'static) -> Self {
        self.bind(PLACEHOLDER, placeholder)
    }
}

fn text(view: &UITextField) -> String {
    view.text()
        .map(|value| value.to_string())
        .unwrap_or_default()
}
