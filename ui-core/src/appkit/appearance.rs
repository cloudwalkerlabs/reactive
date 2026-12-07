use crate::widgets::{COLOR_SCHEME, ColorScheme};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSAppearance, NSAppearanceNameAqua, NSAppearanceNameDarkAqua};
use objc2_foundation::{
    NSArray, NSDictionary, NSKeyValueChangeKey, NSKeyValueObservingOptions, NSObject,
    NSObjectNSKeyValueObserverRegistration, NSObjectProtocol, NSString,
};
use reactive_core::SetupContext;
use std::ffi::c_void;

pub(super) fn color_scheme(appearance: &NSAppearance) -> ColorScheme {
    // AppKit owns both global appearance names for the lifetime of the process.
    let (light, dark) = unsafe { (NSAppearanceNameAqua, NSAppearanceNameDarkAqua) };
    let names = NSArray::from_slice(&[light, dark]);
    if appearance
        .bestMatchFromAppearancesWithNames(&names)
        .as_deref()
        == Some(dark)
    {
        ColorScheme::Dark
    } else {
        ColorScheme::Light
    }
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Box<dyn Fn()>]
    #[name = "ReactiveAppearanceObserver"]
    struct AppearanceObserver;

    unsafe impl NSObjectProtocol for AppearanceObserver {}

    impl AppearanceObserver {
        #[unsafe(method(observeValueForKeyPath:ofObject:change:context:))]
        fn changed(
            &self,
            _: Option<&NSString>,
            _: Option<&AnyObject>,
            _: Option<&NSDictionary<NSKeyValueChangeKey, AnyObject>>,
            _: *mut c_void,
        ) {
            (self.ivars())();
        }
    }
);

pub(crate) fn watch(
    ctx: &SetupContext,
    owner: Retained<NSObject>,
    current: impl Fn() -> Retained<NSAppearance> + 'static,
) {
    let scheme = ctx.provide_context(&COLOR_SCHEME, color_scheme(&current()));
    let mtm = MainThreadMarker::new().expect("appearance observer on main thread");
    let observer = AppearanceObserver::alloc(mtm).set_ivars(Box::new(move || {
        scheme.update_if_changes(color_scheme(&current()));
    }));
    let observer: Retained<AppearanceObserver> = unsafe { msg_send![super(observer), init] };
    let path = NSString::from_str("effectiveAppearance");
    // Register on the main thread and retain both participants until removal.
    unsafe {
        owner.addObserver_forKeyPath_options_context(
            &observer,
            &path,
            NSKeyValueObservingOptions::New,
            std::ptr::null_mut(),
        );
    }
    ctx.on_cleanup(move || unsafe { owner.removeObserver_forKeyPath(&observer, &path) });
}
