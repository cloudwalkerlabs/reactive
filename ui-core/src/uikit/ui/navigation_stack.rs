use crate::widgets::{NativeView, NavigationPlatform, NavigationStack, bind_routes};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_foundation::{NSArray, NSObject, NSObjectProtocol, NSString};
use objc2_ui_kit::{
    UINavigationController, UINavigationControllerDelegate, UIRectEdge, UIView, UIViewAutoresizing,
    UIViewController,
};
use reactive_core::SetupContext;
use std::cell::RefCell;
use std::rc::Rc;

type DidShow = Box<dyn Fn(usize)>;

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ReactiveNavigationDelegate"]
    #[ivars = DidShow]
    struct NavigationDelegate;

    unsafe impl NSObjectProtocol for NavigationDelegate {}

    unsafe impl UINavigationControllerDelegate for NavigationDelegate {
        #[unsafe(method(navigationController:didShowViewController:animated:))]
        fn did_show(&self, nav: &UINavigationController, _: &UIViewController, _: bool) {
            (self.ivars())(nav.viewControllers().count());
        }
    }
);

define_class!(
    #[unsafe(super(UIView))]
    #[thread_kind = MainThreadOnly]
    #[name = "ReactiveNavigationHost"]
    #[ivars = Retained<UINavigationController>]
    struct NavigationHost;

    impl NavigationHost {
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

impl NavigationHost {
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
        let nav = self.ivars();
        let view = nav.view().expect("navigation controller must have a view");
        parent.addChildViewController(nav);
        view.setFrame(self.bounds());
        view.setAutoresizingMask(
            UIViewAutoresizing::FlexibleWidth | UIViewAutoresizing::FlexibleHeight,
        );
        self.addSubview(&view);
        nav.didMoveToParentViewController(Some(&parent));
    }

    fn detach_controller(&self) {
        let nav = self.ivars();
        if nav.parentViewController().is_some() {
            nav.willMoveToParentViewController(None);
            if let Some(view) = nav.viewIfLoaded() {
                view.removeFromSuperview();
            }
            nav.removeFromParentViewController();
        }
    }
}

impl NavigationPlatform for super::platform::UIKit {
    fn mount_navigation<R: 'static>(ctx: &mut SetupContext, navigation: NavigationStack<Self, R>) {
        let modifier = navigation.view_modifier();
        NativeView::from_parts(
            move |ctx| {
                let mtm = MainThreadMarker::new().expect("must run on the main thread");
                let nav = UINavigationController::new(mtm);
                let host = NavigationHost::alloc(mtm).set_ivars(nav.clone());
                let host: Retained<NavigationHost> = unsafe { msg_send![super(host), init] };

                let displayed = Rc::new(RefCell::new(Vec::<Rc<R>>::new()));
                let state = navigation.state.clone();
                let delegate = NavigationDelegate::alloc(mtm).set_ivars(Box::new({
                    let displayed = displayed.clone();
                    move |visible_count| {
                        // didShow occurs after a committed transition. A cancelled
                        // edge swipe leaves the native stack at its full depth.
                        state.finish_native_pop(&displayed.borrow(), visible_count);
                    }
                }));
                let delegate: Retained<NavigationDelegate> =
                    unsafe { msg_send![super(delegate), init] };
                unsafe {
                    nav.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
                }
                ctx.on_cleanup({
                    let host = host.clone();
                    let nav = nav.clone();
                    move || {
                        unsafe {
                            nav.setDelegate(None);
                        }
                        host.detach_controller();
                        drop(delegate);
                    }
                });

                let title = navigation.title_signal();
                bind_routes(
                    ctx,
                    navigation,
                    move |route, view| {
                        let controller = UIViewController::new(mtm);
                        controller.setTitle(Some(&NSString::from_str(&title(route))));
                        controller.setEdgesForExtendedLayout(UIRectEdge::empty());
                        controller.setView(Some(&view));
                        controller
                    },
                    move |pages, _| {
                        *displayed.borrow_mut() =
                            pages.iter().map(|(route, _)| route.clone()).collect();
                        let controllers = pages
                            .iter()
                            .map(|(_, page)| page.clone())
                            .collect::<Vec<_>>();
                        let current = nav.viewControllers();
                        let same = current.count() == controllers.len()
                            && current
                                .iter()
                                .zip(&controllers)
                                .all(|(left, right)| &left == right);
                        if !same {
                            nav.setViewControllers_animated(
                                &NSArray::from_retained_slice(&controllers),
                                false,
                            );
                        }
                    },
                );
                host
            },
            |view| view.into_super(),
            |_, _| {},
            modifier,
            &super::VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);
    }
}
