use super::flex::measure_view;
use crate::apple::action_target::ActionTarget;
use crate::widgets::pressable::available_space;
use crate::widgets::scroll_view::host_content;
use crate::widgets::{self, NativePressable, NativeView};
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSButton, NSView};
use objc2_foundation::{NSPoint, NSSize, NSString};
use reactive_core::{Component, SetupContext};
use std::cell::OnceCell;
use taffy::Size;

pub type Pressable = NativePressable<Retained<NSView>, Retained<PressableButton>>;

define_class!(
    #[unsafe(super(NSButton))]
    #[thread_kind = MainThreadOnly]
    #[ivars = OnceCell<Retained<NSView>>]
    #[name = "ReactivePressable"]
    pub struct PressableButton;

    impl PressableButton {
        #[unsafe(method(layout))]
        fn layout(&self) {
            unsafe { let _: () = msg_send![super(self), layout]; }
            if let Some(child) = self.ivars().get() {
                child.setFrame(self.bounds());
            }
        }

        #[unsafe(method(sizeThatFits:))]
        fn size_that_fits(&self, proposed: NSSize) -> NSSize {
            let size = self.ivars().get().map(|view| {
                measure_view(view, Size::NONE, available_space(proposed.width, proposed.height))
            }).unwrap_or(Size::ZERO);
            NSSize::new(size.width.into(), size.height.into())
        }

        #[unsafe(method(intrinsicContentSize))]
        fn intrinsic_content_size(&self) -> NSSize {
            self.sizeThatFits(NSSize::new(0.0, 0.0))
        }

        #[unsafe(method_id(hitTest:))]
        fn hit_test(&self, point: NSPoint) -> Option<Retained<NSView>> {
            let hit: Option<Retained<NSView>> = unsafe { msg_send![super(self), hitTest: point] };
            hit.map(|_| {
                let this = unsafe { Retained::retain(self as *const Self as *mut Self) }.unwrap();
                this.into_super().into_super().into_super()
            })
        }

        #[unsafe(method(highlight:))]
        fn highlight(&self, highlighted: bool) {
            unsafe { let _: () = msg_send![super(self), highlight: highlighted]; }
            if let Some(child) = self.ivars().get() {
                child.setAlphaValue(if highlighted { 0.6 } else { 1.0 });
            }
        }
    }
);

impl widgets::Pressable for Pressable {
    fn new<C: Component + 'static>(
        content: impl FnOnce(&mut SetupContext) -> C + 'static,
        on_press: impl Fn() + 'static,
    ) -> Self {
        NativePressable::from_view(NativeView::from_parts(
            move |ctx| {
                let mtm = MainThreadMarker::new().expect("must be on main thread");
                let button = PressableButton::alloc(mtm).set_ivars(OnceCell::new());
                let button: Retained<PressableButton> = unsafe { msg_send![super(button), init] };
                button.setBordered(false);
                button.setTitle(&NSString::new());
                let target = ActionTarget::new(move |_| on_press(), mtm);
                unsafe {
                    button.setTarget(Some(target.as_object()));
                    button.setAction(Some(sel!(performAction:)));
                }
                ActionTarget::attach_to(target, &button);
                host_content::<super::platform::AppKit, C>(ctx, content, |child| {
                    button.addSubview(&child);
                    let _ = button.ivars().set(child);
                });
                button
            },
            |view| view.into_super().into_super().into_super(),
            |_, _| {},
            Default::default(),
            &super::VIEW_REGISTRY_KEY,
        ))
    }
}
