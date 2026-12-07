mod appearance;
mod ui;

pub use ui::window::{MountedView, mount_view};
pub use ui::*;

use crate::apple::app_loop::{AppLoop, TICK_WAKER, tick_now};
use crate::widgets::{APP_LIFECYCLE, AppLifecycle};
use block2::RcBlock;
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSApplicationDidBecomeActiveNotification,
    NSApplicationDidHideNotification, NSApplicationDidResignActiveNotification,
    NSApplicationDidUnhideNotification, NSApplicationWillTerminateNotification,
};
use objc2_foundation::{MainThreadMarker, NSNotification, NSNotificationCenter};
use reactive_core::{ReactiveScope, SetupContext};

/// Start the app. Initializes NSApplication, runs `setup` to build the
/// component tree, then enters the macOS main run loop.
/// This function blocks until [`stop_app`] is called.
pub fn run_app(setup: impl FnOnce(&mut SetupContext)) {
    let mtm = MainThreadMarker::new().expect("run_app must be called on the main thread");

    // Initialize NSApplication for UI
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Regular);

    // Set up reactive scope
    let scope = ReactiveScope::default();
    let app_loop = AppLoop::new(scope.clone(), mtm);
    let mut ctx = SetupContext::new_root(&scope);
    ctx.set_static_context(&TICK_WAKER, app_loop.waker());
    appearance::watch(&ctx, app.clone().into_super().into_super(), {
        let app = app.clone();
        move || app.effectiveAppearance()
    });
    let lifecycle = ctx.provide_context(&APP_LIFECYCLE, AppLifecycle::Inactive);
    let center = NSNotificationCenter::defaultCenter();
    // These application notifications are posted on the main thread.
    let notifications = unsafe {
        [
            (
                NSApplicationDidBecomeActiveNotification,
                AppLifecycle::Active,
            ),
            (
                NSApplicationDidResignActiveNotification,
                AppLifecycle::Inactive,
            ),
            (NSApplicationDidHideNotification, AppLifecycle::Background),
            (NSApplicationDidUnhideNotification, AppLifecycle::Inactive),
            (
                NSApplicationWillTerminateNotification,
                AppLifecycle::Background,
            ),
        ]
    };
    let observers = notifications.map(|(name, value)| {
        let lifecycle = lifecycle.clone();
        let scope = scope.clone();
        let waker = app_loop.waker();
        let callback = RcBlock::new(move |_: std::ptr::NonNull<NSNotification>| {
            lifecycle.update_if_changes(value);
            if value == AppLifecycle::Background {
                tick_now(&scope, &waker);
            }
        });
        unsafe {
            center.addObserverForName_object_queue_usingBlock(
                Some(name),
                Some(&app),
                None,
                &callback,
            )
        }
    });
    setup(&mut ctx);
    app_loop.schedule_tick();

    // Bring app to front
    app.activate();

    // Block until the app quits — NSApplication's event loop services
    // both AppKit UI events and the GCD main queue (where ticks are posted).
    app.run();

    for observer in observers {
        unsafe { center.removeObserver((&*observer).as_ref()) };
    }

    scope.dispose_component(ctx.component_id());
    drop(app_loop);
}

/// Stop the app, causing [`run_app`] to return.
pub fn stop_app() {
    let mtm = unsafe { MainThreadMarker::new_unchecked() };
    NSApplication::sharedApplication(mtm).terminate(None);
}
