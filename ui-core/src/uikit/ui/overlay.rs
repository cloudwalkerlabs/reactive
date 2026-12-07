use crate::widgets::{
    Alert, AlertActionRole, AlertPlatform, ContextMenu, ContextMenuPlatform, HostedView, MenuItem,
    MenuItemRole, NativeView, Sheet, SheetPlatform, bind_sheet, row_content,
};
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_core_foundation::CGPoint;
use objc2_foundation::{NSArray, NSObject, NSObjectProtocol, NSString};
use objc2_ui_kit::{
    UIAction, UIAdaptivePresentationControllerDelegate, UIAlertAction, UIAlertActionStyle,
    UIAlertController, UIAlertControllerStyle, UIContextMenuConfiguration,
    UIContextMenuInteraction, UIContextMenuInteractionDelegate, UIMenu, UIMenuElement,
    UIMenuElementAttributes, UIModalPresentationStyle, UIPresentationController, UIViewController,
    UIWindowScene,
};
use reactive_core::{SetupContext, Signal};
use std::cell::{Cell, RefCell};
use std::ptr::NonNull;
use std::rc::Rc;

fn top_view_controller(scene: &UIWindowScene) -> Option<Retained<UIViewController>> {
    let windows = scene.windows();
    let window = windows
        .iter()
        .find(|w| w.isKeyWindow())
        .or_else(|| windows.firstObject())?;
    let mut current = window.rootViewController()?;
    while let Some(presented) = current.presentedViewController() {
        current = presented;
    }
    Some(current)
}

impl AlertPlatform for super::platform::UIKit {
    fn mount_alert(ctx: &mut SetupContext, alert: Alert<Self>) {
        let mtm = MainThreadMarker::new().expect("must run on the main thread");
        let scene = super::window_scene(ctx);
        let open = alert.open.clone();
        let actions = Rc::new(alert.resolved_actions());
        let title = alert.title;
        let message = alert.message;
        let active: Rc<RefCell<Option<Retained<UIAlertController>>>> = Rc::new(RefCell::new(None));

        ctx.on_cleanup({
            let active = active.clone();
            move || {
                if let Some(controller) = active.borrow_mut().take() {
                    controller.dismissViewControllerAnimated_completion(true, None);
                }
            }
        });

        ctx.create_effect(move |_, _| {
            let should_open = open.read();
            let is_open = active.borrow().is_some();
            if should_open && !is_open {
                let controller = UIAlertController::alertControllerWithTitle_message_preferredStyle(
                    Some(&NSString::from_str(&title.read())),
                    Some(&NSString::from_str(&message.read())),
                    UIAlertControllerStyle::Alert,
                    mtm,
                );
                for action in actions.iter() {
                    let style = match action.role {
                        AlertActionRole::Default => UIAlertActionStyle::Default,
                        AlertActionRole::Cancel => UIAlertActionStyle::Cancel,
                        AlertActionRole::Destructive => UIAlertActionStyle::Destructive,
                    };
                    let open_cb = open.clone();
                    let active_cb = active.clone();
                    let on_press = action.on_press.clone();
                    let handler = RcBlock::new(move |_action: NonNull<UIAlertAction>| {
                        let _ = active_cb.borrow_mut().take();
                        open_cb.update_if_changes(false);
                        on_press();
                    });
                    let ui_action = UIAlertAction::actionWithTitle_style_handler(
                        Some(&NSString::from_str(&action.title)),
                        style,
                        Some(&handler),
                        mtm,
                    );
                    controller.addAction(&ui_action);
                }
                if let Some(presenter) = top_view_controller(&scene) {
                    *active.borrow_mut() = Some(controller.clone());
                    presenter.presentViewController_animated_completion(&controller, true, None);
                }
            } else if !should_open && is_open {
                if let Some(controller) = active.borrow_mut().take() {
                    controller.dismissViewControllerAnimated_completion(true, None);
                }
            }
        });
    }
}

struct SheetDismissState {
    on_dismiss: Rc<dyn Fn()>,
    dismissed: Cell<bool>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ReactiveUIKitSheetDelegate"]
    #[ivars = SheetDismissState]
    struct SheetDelegate;

    unsafe impl NSObjectProtocol for SheetDelegate {}

    unsafe impl UIAdaptivePresentationControllerDelegate for SheetDelegate {
        #[unsafe(method(presentationControllerDidDismiss:))]
        fn did_dismiss(&self, _: &UIPresentationController) {
            if !self.ivars().dismissed.replace(true) {
                (self.ivars().on_dismiss)();
            }
        }
    }
);

struct UIKitSheetHandle {
    controller: Retained<UIViewController>,
    delegate: Retained<SheetDelegate>,
}

impl SheetPlatform for super::platform::UIKit {
    fn mount_sheet(ctx: &mut SetupContext, sheet: Sheet<Self>) {
        let mtm = MainThreadMarker::new().expect("must run on the main thread");
        let scene = super::window_scene(ctx);
        bind_sheet(
            ctx,
            sheet,
            move |view, on_native_dismiss| {
                let controller = UIViewController::new(mtm);
                controller.setView(Some(&view));
                controller.setModalPresentationStyle(UIModalPresentationStyle::PageSheet);
                let delegate = SheetDelegate::alloc(mtm).set_ivars(SheetDismissState {
                    on_dismiss: on_native_dismiss,
                    dismissed: Cell::new(false),
                });
                let delegate: Retained<SheetDelegate> = unsafe { msg_send![super(delegate), init] };
                if let Some(presentation) = controller.presentationController() {
                    unsafe {
                        presentation.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
                    }
                }
                if let Some(presenter) = top_view_controller(&scene) {
                    presenter.presentViewController_animated_completion(&controller, true, None);
                }
                UIKitSheetHandle {
                    controller,
                    delegate,
                }
            },
            |handle| {
                handle.delegate.ivars().dismissed.set(true);
                if let Some(presentation) = handle.controller.presentationController() {
                    unsafe { presentation.setDelegate(None) };
                }
                handle
                    .controller
                    .dismissViewControllerAnimated_completion(true, None);
                drop(handle.delegate);
            },
        );
    }
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ReactiveUIKitContextMenuDelegate"]
    #[ivars = Rc<Vec<MenuItem>>]
    struct ContextMenuDelegate;

    unsafe impl NSObjectProtocol for ContextMenuDelegate {}

    unsafe impl UIContextMenuInteractionDelegate for ContextMenuDelegate {
        #[unsafe(method_id(contextMenuInteraction:configurationForMenuAtLocation:))]
        fn configuration_for_menu(
            &self,
            _: &UIContextMenuInteraction,
            _: CGPoint,
        ) -> Option<Retained<UIContextMenuConfiguration>> {
            let mtm = MainThreadMarker::from(self);
            let items = self.ivars().clone();
            let action_provider = RcBlock::new(
                move |_suggested: NonNull<NSArray<UIMenuElement>>| -> *mut UIMenu {
                    let actions: Vec<Retained<UIMenuElement>> = items
                        .iter()
                        .map(|item| {
                            let on_press = item.on_press.clone();
                            let handler = RcBlock::new(move |_action: NonNull<UIAction>| {
                                on_press();
                            });
                            let action = unsafe {
                                UIAction::actionWithTitle_image_identifier_handler(
                                    &NSString::from_str(&item.title),
                                    None,
                                    None,
                                    RcBlock::as_ptr(&handler),
                                    mtm,
                                )
                            };
                            if item.role == MenuItemRole::Destructive {
                                action.setAttributes(UIMenuElementAttributes::Destructive);
                            }
                            action.into_super()
                        })
                        .collect();
                    let menu = UIMenu::menuWithChildren(&NSArray::from_retained_slice(&actions), mtm);
                    Retained::autorelease_return(menu)
                },
            );
            Some(unsafe {
                UIContextMenuConfiguration::configurationWithIdentifier_previewProvider_actionProvider(
                    None,
                    std::ptr::null_mut(),
                    RcBlock::as_ptr(&action_provider),
                    mtm,
                )
            })
        }
    }
);

impl ContextMenuPlatform for super::platform::UIKit {
    fn mount_context_menu(ctx: &mut SetupContext, menu: ContextMenu<Self>) {
        let modifier = menu.view_modifier();
        let items = Rc::new(menu.items);
        let child = menu.child;
        NativeView::from_parts(
            move |ctx| {
                let mtm = MainThreadMarker::new().expect("must run on the main thread");
                let host = HostedView::new(
                    &ctx.scope(),
                    ctx.component_id(),
                    &super::VIEW_REGISTRY_KEY,
                    |ctx| {
                        ctx.boxed_child(row_content::<super::flex::Flex>(child));
                    },
                );
                let view = host
                    .view()
                    .expect("context menu Flex must register a root view");
                let delegate = ContextMenuDelegate::alloc(mtm).set_ivars(items);
                let delegate: Retained<ContextMenuDelegate> =
                    unsafe { msg_send![super(delegate), init] };
                let interaction = UIContextMenuInteraction::initWithDelegate(
                    mtm.alloc(),
                    ProtocolObject::from_ref(&*delegate),
                );
                view.addInteraction(ProtocolObject::from_ref(&*interaction));
                ctx.on_cleanup({
                    let view = view.clone();
                    move || {
                        view.removeInteraction(ProtocolObject::from_ref(&*interaction));
                        drop(delegate);
                        drop(host);
                    }
                });
                view
            },
            |view| view,
            |_, _| {},
            modifier,
            &super::VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);
    }
}
