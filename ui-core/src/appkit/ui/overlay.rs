use crate::apple::action_target::ActionTarget;
use crate::widgets::{
    Alert, AlertActionRole, AlertPlatform, ContextMenu, ContextMenuPlatform, HostedView,
    NativeView, Sheet, SheetPlatform, bind_sheet, row_content,
};
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSApplication, NSBackingStoreType, NSMenu, NSMenuItem,
    NSModalResponse, NSWindow, NSWindowDelegate, NSWindowStyleMask,
};
use objc2_foundation::{NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString};
use reactive_core::{SetupContext, Signal};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

fn host_window(mtm: MainThreadMarker) -> Option<Retained<NSWindow>> {
    let app = NSApplication::sharedApplication(mtm);
    app.keyWindow()
        .or_else(|| app.mainWindow())
        .or_else(|| app.windows().firstObject())
}

impl AlertPlatform for super::platform::AppKit {
    fn mount_alert(ctx: &mut SetupContext, alert: Alert<Self>) {
        let mtm = MainThreadMarker::new().expect("must run on the main thread");
        let open = alert.open.clone();
        let actions = Rc::new(alert.resolved_actions());
        let title = alert.title;
        let message = alert.message;
        let active: Rc<RefCell<Option<(Retained<NSWindow>, Retained<NSWindow>)>>> =
            Rc::new(RefCell::new(None));

        ctx.on_cleanup({
            let active = active.clone();
            move || {
                if let Some((parent, sheet)) = active.borrow_mut().take() {
                    parent.endSheet(&sheet);
                }
            }
        });

        ctx.create_effect(move |_, _| {
            let should_open = open.read();
            let is_open = active.borrow().is_some();
            if should_open && !is_open {
                let ns_alert = NSAlert::new(mtm);
                ns_alert.setMessageText(&NSString::from_str(&title.read()));
                ns_alert.setInformativeText(&NSString::from_str(&message.read()));
                for action in actions.iter() {
                    let button = ns_alert.addButtonWithTitle(&NSString::from_str(&action.title));
                    if action.role == AlertActionRole::Destructive {
                        button.setHasDestructiveAction(true);
                    }
                }
                let open_cb = open.clone();
                let actions_cb = actions.clone();
                let active_cb = active.clone();
                if let Some(parent) = host_window(mtm) {
                    let sheet_window = ns_alert.window();
                    *active.borrow_mut() = Some((parent.clone(), sheet_window));
                    let block = RcBlock::new(move |response: NSModalResponse| {
                        let was_active = active_cb.borrow_mut().take().is_some();
                        if !was_active {
                            return;
                        }
                        open_cb.update_if_changes(false);
                        let index = response - NSAlertFirstButtonReturn;
                        if let Ok(index) = usize::try_from(index)
                            && let Some(action) = actions_cb.get(index)
                        {
                            (action.on_press)();
                        }
                    });
                    ns_alert.beginSheetModalForWindow_completionHandler(&parent, Some(&block));
                } else {
                    let response = ns_alert.runModal();
                    open_cb.update_if_changes(false);
                    let index = response - NSAlertFirstButtonReturn;
                    if let Ok(index) = usize::try_from(index)
                        && let Some(action) = actions_cb.get(index)
                    {
                        (action.on_press)();
                    }
                }
            } else if !should_open && is_open {
                if let Some((parent, sheet)) = active.borrow_mut().take() {
                    parent.endSheet(&sheet);
                }
            }
        });
    }
}

struct SheetDelegateState {
    on_dismiss: Rc<dyn Fn()>,
    dismissed: Cell<bool>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ReactiveSheetWindowDelegate"]
    #[ivars = SheetDelegateState]
    struct SheetWindowDelegate;

    unsafe impl NSObjectProtocol for SheetWindowDelegate {}

    unsafe impl NSWindowDelegate for SheetWindowDelegate {
        #[unsafe(method(windowWillClose:))]
        fn window_will_close(&self, _: &AnyObject) {
            if !self.ivars().dismissed.replace(true) {
                (self.ivars().on_dismiss)();
            }
        }
    }
);

struct AppKitSheetHandle {
    parent: Option<Retained<NSWindow>>,
    window: Retained<NSWindow>,
    delegate: Retained<SheetWindowDelegate>,
}

impl SheetPlatform for super::platform::AppKit {
    fn mount_sheet(ctx: &mut SetupContext, sheet: Sheet<Self>) {
        let mtm = MainThreadMarker::new().expect("must run on the main thread");
        bind_sheet(
            ctx,
            sheet,
            move |view, on_native_dismiss| {
                let rect = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(360.0, 280.0));
                let style = NSWindowStyleMask::Titled
                    | NSWindowStyleMask::Closable
                    | NSWindowStyleMask::Resizable;
                let window = unsafe {
                    NSWindow::initWithContentRect_styleMask_backing_defer(
                        mtm.alloc(),
                        rect,
                        style,
                        NSBackingStoreType::Buffered,
                        false,
                    )
                };
                view.setTranslatesAutoresizingMaskIntoConstraints(true);
                window.setContentView(Some(&view));
                let delegate = SheetWindowDelegate::alloc(mtm).set_ivars(SheetDelegateState {
                    on_dismiss: on_native_dismiss.clone(),
                    dismissed: Cell::new(false),
                });
                let delegate: Retained<SheetWindowDelegate> =
                    unsafe { msg_send![super(delegate), init] };
                window.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
                let parent = host_window(mtm);
                if let Some(parent) = &parent {
                    let delegate_cb = delegate.clone();
                    let block = RcBlock::new(move |_response: NSModalResponse| {
                        if !delegate_cb.ivars().dismissed.replace(true) {
                            (delegate_cb.ivars().on_dismiss)();
                        }
                    });
                    parent.beginSheet_completionHandler(&window, Some(&block));
                } else {
                    window.center();
                    window.makeKeyAndOrderFront(None);
                }
                AppKitSheetHandle {
                    parent,
                    window,
                    delegate,
                }
            },
            |handle| {
                handle.delegate.ivars().dismissed.set(true);
                handle.window.setDelegate(None);
                if let Some(parent) = handle.parent {
                    parent.endSheet(&handle.window);
                }
                handle.window.orderOut(None);
                drop(handle.delegate);
            },
        );
    }
}

impl ContextMenuPlatform for super::platform::AppKit {
    fn mount_context_menu(ctx: &mut SetupContext, menu: ContextMenu<Self>) {
        let modifier = menu.view_modifier();
        let items = menu.items;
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
                let ns_menu = NSMenu::new(mtm);
                let mut targets = Vec::with_capacity(items.len());
                for item in items {
                    let on_press = item.on_press;
                    let target = ActionTarget::new(move |_| on_press(), mtm);
                    let ns_item = unsafe {
                        NSMenuItem::initWithTitle_action_keyEquivalent(
                            mtm.alloc(),
                            &NSString::from_str(&item.title),
                            Some(sel!(action:)),
                            &NSString::from_str(""),
                        )
                    };
                    unsafe { ns_item.setTarget(Some(&target)) };
                    ns_menu.addItem(&ns_item);
                    targets.push(target);
                }
                unsafe { view.setMenu(Some(&ns_menu)) };
                ctx.on_cleanup({
                    let view = view.clone();
                    move || {
                        unsafe { view.setMenu(None) };
                        drop(ns_menu);
                        drop(targets);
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
