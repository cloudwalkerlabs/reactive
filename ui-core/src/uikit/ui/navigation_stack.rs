use super::controller_host::ControllerHost;
use crate::widgets::{NativeView, NavigationPlatform, NavigationStack, bind_routes};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_foundation::{NSArray, NSObject, NSObjectProtocol, NSString};
use objc2_ui_kit::{
    UINavigationController, UINavigationControllerDelegate, UIRectEdge, UIViewController,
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

impl NavigationPlatform for super::platform::UIKit {
    fn mount_navigation<R: 'static>(ctx: &mut SetupContext, navigation: NavigationStack<Self, R>) {
        let modifier = navigation.view_modifier();
        let edge_to_edge = navigation.edge_to_edge;
        NativeView::from_parts(
            move |ctx| {
                let mtm = MainThreadMarker::new().expect("must run on the main thread");
                let nav = UINavigationController::new(mtm);
                let host = ControllerHost::new(nav.clone().into_super(), mtm);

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
                    move |ctx, content| super::window::mount_page(ctx, edge_to_edge, content),
                    move |route, view| {
                        let controller = UIViewController::new(mtm);
                        controller.setTitle(Some(&NSString::from_str(&title(route))));
                        controller.setEdgesForExtendedLayout(if edge_to_edge {
                            UIRectEdge::all()
                        } else {
                            UIRectEdge::empty()
                        });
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
