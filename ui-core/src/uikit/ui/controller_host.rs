use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_core_foundation::CGSize;
use objc2_ui_kit::{UIView, UIViewAutoresizing, UIViewController};

define_class!(
    #[unsafe(super(UIView))]
    #[thread_kind = MainThreadOnly]
    #[name = "ReactiveControllerHost"]
    #[ivars = Retained<UIViewController>]
    pub(super) struct ControllerHost;

    impl ControllerHost {
        #[unsafe(method(sizeThatFits:))]
        fn size_that_fits(&self, _: CGSize) -> CGSize {
            // A navigation or tab viewport gets its size from its parent.
            // UIView's default fitting size can return the previous bounds,
            // which would make Flex resist shrinking the host on rotation.
            CGSize::ZERO
        }

        #[unsafe(method(didMoveToWindow))]
        fn did_move_to_window(&self) {
            unsafe { let _: () = msg_send![super(self), didMoveToWindow]; }
            if self.window().is_none() {
                self.detach_controller();
            } else if self.ivars().parentViewController().is_none() {
                self.attach_controller();
            }
        }
    }
);

impl ControllerHost {
    pub(super) fn new(
        controller: Retained<UIViewController>,
        mtm: MainThreadMarker,
    ) -> Retained<Self> {
        let host = Self::alloc(mtm).set_ivars(controller);
        unsafe { msg_send![super(host), init] }
    }

    fn attach_controller(&self) {
        // The owning controller can belong to the window, a tab, or another
        // screen. Follow UIKit's responder chain to find the closest one.
        let mut responder = self.nextResponder();
        let parent = loop {
            let Some(current) = responder else { return };
            match current.downcast::<UIViewController>() {
                Ok(controller) => break controller,
                Err(current) => responder = current.nextResponder(),
            }
        };
        let controller = self.ivars();
        let view = controller
            .view()
            .expect("child controller must have a view");
        parent.addChildViewController(controller);
        view.setFrame(self.bounds());
        view.setAutoresizingMask(
            UIViewAutoresizing::FlexibleWidth | UIViewAutoresizing::FlexibleHeight,
        );
        self.addSubview(&view);
        controller.didMoveToParentViewController(Some(&parent));
    }

    pub(super) fn detach_controller(&self) {
        let controller = self.ivars();
        if controller.parentViewController().is_some() {
            controller.willMoveToParentViewController(None);
            if let Some(view) = controller.viewIfLoaded() {
                view.removeFromSuperview();
            }
            controller.removeFromParentViewController();
        }
    }
}
