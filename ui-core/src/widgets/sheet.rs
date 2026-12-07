use super::Platform;
use reactive_core::{BoxedComponent, Component, SetupContext, StoredSignal};
use std::marker::PhantomData;

/// A native modal sheet controlled by an app-owned boolean signal.
///
/// Setting `open` to `true` mounts `content` in a child component scope and
/// presents it in a native sheet; user dismissal writes `false` back to `open`
/// and disposes the child scope.
pub struct Sheet<P> {
    pub(crate) open: StoredSignal<bool>,
    pub(crate) content: Box<dyn Fn(&mut SetupContext) -> BoxedComponent>,
    platform: PhantomData<P>,
}

impl<P> Sheet<P> {
    pub fn new<C: Component + 'static>(
        open: StoredSignal<bool>,
        content: impl Fn(&mut SetupContext) -> C + 'static,
    ) -> Self {
        Self {
            open,
            content: Box::new(move |ctx| Box::new(content(ctx))),
            platform: PhantomData,
        }
    }
}

/// Native host implementation for [`Sheet`].
pub trait SheetPlatform: Platform {
    fn mount_sheet(ctx: &mut SetupContext, sheet: Sheet<Self>)
    where
        Self: Sized;
}

impl<P: SheetPlatform> Component for Sheet<P> {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        P::mount_sheet(ctx, *self);
    }
}

/// Shared reactive presentation lifecycle for [`Sheet`].
///
/// `present` receives the mounted root view and a `dismiss_from_native` callback
/// that the backend must invoke when the user dismisses the sheet natively.
/// `present` returns a handle whose drop (or explicit `dismiss` callback) closes
/// the native sheet if it is still open.
#[cfg(any(
    test,
    feature = "android",
    feature = "appkit",
    feature = "gtk",
    feature = "uikit",
    feature = "winui",
    feature = "test-utils"
))]
pub(crate) fn bind_sheet<P: Platform, H: 'static>(
    ctx: &SetupContext,
    sheet: Sheet<P>,
    mut present: impl FnMut(P::NativeViewHandle, std::rc::Rc<dyn Fn()>) -> H + 'static,
    dismiss: impl FnMut(H) + 'static,
) {
    use super::HostedView;
    use super::hosted_view::page_content;
    use reactive_core::Signal;
    use std::cell::RefCell;
    use std::rc::Rc;

    struct ActiveSheet<V: 'static, H: 'static> {
        host: HostedView<V>,
        handle: H,
    }

    let parent = ctx.component_id();
    let open = sheet.open;
    let content = sheet.content;
    let active: Rc<RefCell<Option<ActiveSheet<P::NativeViewHandle, H>>>> =
        Rc::new(RefCell::new(None));
    let dismiss = Rc::new(RefCell::new(dismiss));

    {
        let active = active.clone();
        let dismiss = dismiss.clone();
        ctx.on_cleanup(move || {
            if let Some(sheet) = active.borrow_mut().take() {
                (dismiss.borrow_mut())(sheet.handle);
                drop(sheet.host);
            }
        });
    }

    ctx.create_effect(move |scope, _| {
        let should_open = open.read();
        let is_open = active.borrow().is_some();
        if should_open && !is_open {
            let host = HostedView::new(scope, parent, P::native_view_registry_key(), |ctx| {
                let child = content(ctx);
                ctx.boxed_child(page_content::<P>(child));
            });
            let view = host.view().expect("sheet Flex must register a root view");
            let open_on_dismiss = open.clone();
            let active_on_dismiss = active.clone();
            let on_native_dismiss: Rc<dyn Fn()> = Rc::new(move || {
                // Drop the hosted subtree and handle without calling native dismiss again.
                let _ = active_on_dismiss.borrow_mut().take();
                open_on_dismiss.update_if_changes(false);
            });
            let handle = present(view, on_native_dismiss);
            *active.borrow_mut() = Some(ActiveSheet { host, handle });
        } else if !should_open && is_open {
            if let Some(sheet) = active.borrow_mut().take() {
                (dismiss.borrow_mut())(sheet.handle);
                drop(sheet.host);
            }
        }
    });
}
