use crate::apple_view_props;
use crate::widgets::{
    COLOR_SCHEME, ColorScheme, CommonModifiers, CommonWindow, EdgeInsets, Modifier,
    NativeViewRegistry,
};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::*;
use objc2_foundation::*;
use reactive_core::{Component, ComponentId, IntoSignal, SetupContext, Signal, StoredSignal};
use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;

thread_local! {
    static OPEN_WINDOWS: Cell<usize> = const { Cell::new(0) };
}

struct WindowDelegateState {
    on_close_request: Option<Rc<dyn Fn() -> bool>>,
    closed: Cell<bool>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "AppWindowDelegate"]
    #[ivars = WindowDelegateState]
    struct AppWindowDelegate;

    unsafe impl NSObjectProtocol for AppWindowDelegate {}

    unsafe impl NSWindowDelegate for AppWindowDelegate {
        #[unsafe(method(windowShouldClose:))]
        fn window_should_close(&self, _: &NSWindow) -> bool {
            self.ivars()
                .on_close_request
                .as_ref()
                .map_or(true, |handler| handler())
        }

        #[unsafe(method(windowWillClose:))]
        fn window_will_close(&self, _: &AnyObject) {
            if !self.ivars().closed.replace(true) {
                let remaining = OPEN_WINDOWS.with(|count| {
                    let next = count.get().saturating_sub(1);
                    count.set(next);
                    next
                });
                if remaining == 0 {
                    crate::appkit::stop_app();
                }
            }
        }
    }
);

impl AppWindowDelegate {
    pub(super) fn new(
        mtm: MainThreadMarker,
        on_close_request: Option<Rc<dyn Fn() -> bool>>,
    ) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(WindowDelegateState {
            on_close_request,
            closed: Cell::new(false),
        });
        unsafe { msg_send![super(this), init] }
    }
}

pub type Window = CommonWindow<Retained<NSView>>;

apple_view_props! {
    Window on NSWindow {
        pub title: String;
    }
}

struct WindowViewRegistry {
    current_view: StoredSignal<Option<(Retained<NSView>, Modifier)>>,
}

#[derive(Default)]
struct MountState {
    content: RefCell<Option<(Retained<NSView>, EdgeInsets)>>,
    scheme: OnceCell<StoredSignal<ColorScheme>>,
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "ReactiveMountedView"]
    #[ivars = MountState]
    struct MountHost;

    impl MountHost {
        #[unsafe(method(layout))]
        fn layout(&self) {
            unsafe { let _: () = msg_send![super(self), layout]; }
            self.layout_content();
        }

        #[unsafe(method(viewDidChangeEffectiveAppearance))]
        fn appearance_changed(&self) {
            unsafe { let _: () = msg_send![super(self), viewDidChangeEffectiveAppearance]; }
            if let Some(scheme) = self.ivars().scheme.get() {
                scheme.update_if_changes(crate::appkit::appearance::color_scheme(&self.effectiveAppearance()));
            }
        }

        #[unsafe(method(setFrameSize:))]
        fn set_frame_size(&self, size: NSSize) {
            unsafe { let _: () = msg_send![super(self), setFrameSize: size]; }
            self.setNeedsLayout(true);
        }
    }
);

impl MountHost {
    fn new(mtm: MainThreadMarker, frame: NSRect) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(MountState::default());
        unsafe { msg_send![super(this), initWithFrame: frame] }
    }

    fn set_content(&self, content: Option<(Retained<NSView>, EdgeInsets)>) {
        let previous = self.ivars().content.replace(content.clone());
        if previous.as_ref().map(|(view, _)| view) != content.as_ref().map(|(view, _)| view) {
            if let Some((view, _)) = previous {
                view.removeFromSuperview();
            }
            if let Some((view, _)) = &content {
                self.addSubview(view);
            }
        }
        self.layout_content();
    }

    fn layout_content(&self) {
        let Some((view, padding)) = self.ivars().content.borrow().clone() else {
            return;
        };
        let bounds = self.bounds();
        view.setFrame(NSRect::new(
            NSPoint::new(
                bounds.origin.x + padding.left as f64,
                bounds.origin.y + padding.bottom as f64,
            ),
            NSSize::new(
                (bounds.size.width - padding.left as f64 - padding.right as f64).max(0.0),
                (bounds.size.height - padding.top as f64 - padding.bottom as f64).max(0.0),
            ),
        ));
    }
}

pub use crate::apple::app_loop::MountedView;

fn provide_locale(ctx: &SetupContext, mtm: MainThreadMarker) {
    let locale = NSLocale::currentLocale()
        .localeIdentifier()
        .to_string()
        .replace('_', "-");
    let direction = if NSApplication::sharedApplication(mtm).userInterfaceLayoutDirection()
        == NSUserInterfaceLayoutDirection::RightToLeft
    {
        crate::widgets::LayoutDirection::Rtl
    } else {
        crate::widgets::LayoutDirection::Ltr
    };
    ctx.provide_context(&crate::widgets::LOCALE, locale);
    ctx.provide_context(&crate::widgets::LAYOUT_DIRECTION, direction);
}

/// Mounts a reactive subtree in a region of an existing AppKit view, on the
/// main thread. Give the host view its size through the native layout system.
pub fn mount_view(parent: &NSView, setup: impl FnOnce(&mut SetupContext)) -> MountedView {
    let mtm = MainThreadMarker::new().expect("mount_view must run on the main thread");
    let host = MountHost::new(mtm, parent.bounds());
    host.setAutoresizesSubviews(false);
    host.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
    );
    parent.addSubview(&host);
    MountedView::new(mtm, |ctx| {
        provide_locale(ctx, mtm);
        let scheme = ctx.provide_context(
            &COLOR_SCHEME,
            crate::appkit::appearance::color_scheme(&host.effectiveAppearance()),
        );
        let _ = host.ivars().scheme.set(scheme);
        let current_view = ctx.create_signal(None);
        ctx.set_static_context(
            &super::VIEW_REGISTRY_KEY,
            Rc::new(WindowViewRegistry {
                current_view: current_view.clone(),
            }) as Rc<dyn NativeViewRegistry<_>>,
        );
        ctx.on_cleanup({
            let host = host.clone();
            move || host.removeFromSuperview()
        });
        setup(ctx);
        ctx.create_effect(move |_, _| {
            host.set_content(current_view.read().map(|(view, modifier)| {
                let padding = modifier.get_paddings().read().unwrap_or_default();
                (view, padding)
            }));
        });
    })
}

impl NativeViewRegistry<Retained<NSView>> for WindowViewRegistry {
    fn update_view(&self, _component_id: ComponentId, view: Retained<NSView>, modifier: Modifier) {
        self.current_view.update(Some((view, modifier)));
    }

    fn clear_view(&self, _component_id: ComponentId, view: Retained<NSView>) {
        if self.current_view.read().as_ref().map(|s| &s.0) == Some(&view) {
            self.current_view.update(None);
        }
    }
}

impl Component for Window {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        ctx.provide_context(&crate::widgets::WINDOW_INSETS, Default::default());
        ctx.set_static_context(&crate::widgets::CONTENT_INSETS, Default::default());
        let Self {
            title,
            child,
            initial_size: (initial_width, initial_height),
            on_close_request,
            ..
        } = *self;

        let mtm = MainThreadMarker::new().expect("must be on main thread");
        provide_locale(ctx, mtm);
        let delegate = AppWindowDelegate::new(mtm, on_close_request);
        let rect = NSRect::new(
            NSPoint::new(0.0, 0.0),
            NSSize::new(initial_width.into(), initial_height.into()),
        );
        let style =
            NSWindowStyleMask::Titled | NSWindowStyleMask::Closable | NSWindowStyleMask::Resizable;
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                mtm.alloc(),
                rect,
                style,
                NSBackingStoreType::Buffered,
                false,
            )
        };

        OPEN_WINDOWS.with(|count| count.set(count.get() + 1));
        window.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        window.center();
        window.makeKeyAndOrderFront(None);
        ctx.on_cleanup({
            let window = window.clone();
            move || {
                window.setDelegate(None);
                if !delegate.ivars().closed.replace(true) {
                    OPEN_WINDOWS.with(|count| count.set(count.get().saturating_sub(1)));
                }
                window.orderOut(None);
                drop(delegate);
            }
        });
        crate::appkit::appearance::watch(ctx, window.clone().into_super().into_super(), {
            let window = window.clone();
            move || window.effectiveAppearance()
        });

        let current_view = ctx.create_signal(None);
        let registry = WindowViewRegistry {
            current_view: current_view.clone(),
        };

        ctx.set_context(
            &super::VIEW_REGISTRY_KEY,
            (Rc::new(registry) as Rc<dyn NativeViewRegistry<_>>).into_signal(),
        );

        ctx.boxed_child(child);

        {
            let window = window.clone();
            ctx.create_effect(move |_, _| {
                let current_view = current_view.read();
                let Some((current_view, modifier)) = current_view else {
                    window.setContentView(None);
                    return;
                };

                apply_content_view(
                    &window,
                    &current_view,
                    modifier.get_paddings().read().unwrap_or_default(),
                );
            });
        }

        #[cfg(debug_assertions)]
        maybe_schedule_screenshot(&window);

        ctx.create_effect(move |_, _| {
            window.setTitle(&NSString::from_str(&title.read()));
        });
    }
}

#[cfg(debug_assertions)]
fn maybe_schedule_screenshot(window: &Retained<NSWindow>) {
    let Ok(path) = std::env::var("REACTIVE_APPKIT_SCREENSHOT") else {
        return;
    };
    let window = window.clone();
    let block = block2::RcBlock::new(move |_timer: std::ptr::NonNull<NSTimer>| {
        if let Some(view) = window.contentView() {
            let bounds = view.bounds();
            if let Some(rep) = view.bitmapImageRepForCachingDisplayInRect(bounds) {
                view.cacheDisplayInRect_toBitmapImageRep(bounds, &rep);
                let empty = NSDictionary::new();
                if let Some(data) = unsafe {
                    rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &empty)
                } {
                    let bytes = unsafe { data.as_bytes_unchecked() };
                    let _ = std::fs::write(&path, bytes);
                }
            }
        }
        crate::appkit::stop_app();
    });
    let _timer =
        unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(0.6, false, &block) };
}

fn apply_content_view(window: &NSWindow, view: &NSView, paddings: EdgeInsets) {
    window.setContentView(Some(view));
    let Some(content_layout_guide) = window
        .contentLayoutGuide()
        .and_then(|guide| guide.downcast::<NSLayoutGuide>().ok())
    else {
        return;
    };

    view.setTranslatesAutoresizingMaskIntoConstraints(false);

    let leading = view
        .leadingAnchor()
        .constraintEqualToAnchor(&content_layout_guide.leadingAnchor());
    leading.setConstant(paddings.left as f64);

    let trailing = view
        .trailingAnchor()
        .constraintEqualToAnchor(&content_layout_guide.trailingAnchor());
    trailing.setConstant(-(paddings.right as f64));

    let top = view
        .topAnchor()
        .constraintEqualToAnchor(&content_layout_guide.topAnchor());
    top.setConstant(paddings.top as f64);

    let bottom = view
        .bottomAnchor()
        .constraintEqualToAnchor(&content_layout_guide.bottomAnchor());
    bottom.setConstant(-(paddings.bottom as f64));

    let constraints = NSArray::from_retained_slice(&[leading, trailing, top, bottom]);
    NSLayoutConstraint::activateConstraints(&constraints);
}
