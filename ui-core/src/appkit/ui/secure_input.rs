use super::flex::invalidate_layout;
use crate::Prop;
use crate::widgets::secure_input::SecureModel;
use crate::widgets::{self, NativeView, TextEditor};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSControlTextEditingDelegate, NSSecureTextField, NSTextFieldDelegate, NSView};
use objc2_foundation::{NSNotification, NSObjectProtocol, NSString};
use reactive_core::Signal;

pub type SecureInput = NativeView<Retained<NSView>, Retained<PasswordField>>;

define_class!(
    #[unsafe(super(NSSecureTextField))]
    #[thread_kind = MainThreadOnly]
    #[ivars = SecureModel]
    #[name = "ReactiveSecureInput"]
    pub struct PasswordField;

    unsafe impl NSObjectProtocol for PasswordField {}
    unsafe impl NSTextFieldDelegate for PasswordField {}
    unsafe impl NSControlTextEditingDelegate for PasswordField {
        #[unsafe(method(controlTextDidChange:))]
        fn changed(&self, _: &NSNotification) {
            self.ivars()
                .changed(self.text(), |value| self.set_text(value));
        }
    }
);

impl PasswordField {
    fn text(&self) -> String {
        self.currentEditor().map_or_else(
            || self.stringValue().to_string(),
            |editor| editor.string().to_string(),
        )
    }
    fn set_text(&self, value: &str) {
        let value = NSString::from_str(value);
        if let Some(editor) = self.currentEditor() {
            editor.setString(&value);
        } else {
            self.setStringValue(&value);
        }
    }
}

static PLACEHOLDER: Prop<SecureInput, Retained<PasswordField>, String> = Prop::new(|view, text| {
    view.setPlaceholderString(Some(&NSString::from_str(&text)));
    invalidate_layout(view);
});

impl widgets::SecureInput for SecureInput {
    fn new(editor: TextEditor) -> Self {
        NativeView::from_parts(
            move |ctx| {
                let mtm = MainThreadMarker::new().expect("must be on main thread");
                let view = PasswordField::alloc(mtm).set_ivars(SecureModel::new(editor));
                let view: Retained<PasswordField> = unsafe { msg_send![super(view), init] };
                // The field stays alive for the lifetime of its own delegate.
                unsafe { view.setDelegate(Some(ProtocolObject::from_ref(&*view))) };
                let cleanup = view.clone();
                ctx.on_cleanup(move || unsafe { cleanup.setDelegate(None) });
                let native = view.clone();
                ctx.create_effect(move |_, _| {
                    native
                        .ivars()
                        .sync(|| native.text(), |value| native.set_text(value))
                });
                view
            },
            |view| view.into_super().into_super().into_super().into_super(),
            |_, _| {},
            Default::default(),
            &super::VIEW_REGISTRY_KEY,
        )
    }

    fn placeholder(self, placeholder: impl Signal<Value = String> + 'static) -> Self {
        self.bind(PLACEHOLDER, placeholder)
    }
}
