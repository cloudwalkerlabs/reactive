use super::controller_host::ControllerHost;
use crate::widgets::{NativeView, TabPlatform, TabView, bind_tabs};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_foundation::{NSArray, NSObject, NSObjectProtocol, NSString};
use objc2_ui_kit::{UIRectEdge, UITabBarController, UITabBarControllerDelegate, UIViewController};
use reactive_core::{SetupContext, StoredSignal};
use std::cell::RefCell;

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ReactiveUIKitTabDelegate"]
    #[ivars = StoredSignal<usize>]
    struct TabDelegate;

    unsafe impl NSObjectProtocol for TabDelegate {}

    unsafe impl UITabBarControllerDelegate for TabDelegate {
        #[unsafe(method(tabBarController:didSelectViewController:))]
        fn did_select(&self, tabs: &UITabBarController, _: &UIViewController) {
            self.ivars().update_if_changes(tabs.selectedIndex());
        }
    }
);

impl TabPlatform for super::platform::UIKit {
    fn mount_tabs(ctx: &mut SetupContext, tabs: TabView<Self>) {
        let modifier = tabs.view_modifier();
        let edge_to_edge = tabs.edge_to_edge;
        NativeView::from_parts(
            move |ctx| {
                let mtm = MainThreadMarker::new().expect("must run on the main thread");
                let native = UITabBarController::new(mtm);
                let host = ControllerHost::new(native.clone().into_super(), mtm);
                let selected = tabs.selected.clone();
                let controllers = RefCell::new(Vec::new());
                // Bind the signal after setting up the controller array.
                let controllers = std::rc::Rc::new(controllers);
                bind_tabs(
                    ctx,
                    tabs,
                    move |ctx, content| super::window::mount_page(ctx, edge_to_edge, content),
                    {
                        let controllers = controllers.clone();
                        move |title, view| {
                            let controller = UIViewController::new(mtm);
                            controller.setTitle(Some(&NSString::from_str(&title)));
                            controller.setEdgesForExtendedLayout(if edge_to_edge {
                                UIRectEdge::all()
                            } else {
                                UIRectEdge::empty()
                            });
                            controller.setView(Some(&view));
                            controllers.borrow_mut().push(controller);
                        }
                    },
                    {
                        let native = native.clone();
                        move |index| {
                            if native.viewControllers().is_none() {
                                native.setViewControllers(Some(&NSArray::from_retained_slice(
                                    &controllers.borrow(),
                                )));
                            }
                            if native.selectedIndex() != index {
                                native.setSelectedIndex(index);
                            }
                        }
                    },
                );
                let delegate = TabDelegate::alloc(mtm).set_ivars(selected);
                let delegate: Retained<TabDelegate> = unsafe { msg_send![super(delegate), init] };
                native.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
                ctx.on_cleanup({
                    let host = host.clone();
                    move || {
                        native.setDelegate(None);
                        host.detach_controller();
                        drop(delegate);
                    }
                });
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
