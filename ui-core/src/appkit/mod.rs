mod ui;

pub use ui::*;

use crate::apple::app_loop::{AppLoop, TICK_WAKER};
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
use objc2_foundation::MainThreadMarker;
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
    setup(&mut ctx);
    app_loop.schedule_tick();

    // Bring app to front
    app.activate();

    // Block until the app quits — NSApplication's event loop services
    // both AppKit UI events and the GCD main queue (where ticks are posted).
    app.run();

    drop(app_loop);
}

/// Stop the app, causing [`run_app`] to return.
pub fn stop_app() {
    let mtm = unsafe { MainThreadMarker::new_unchecked() };
    NSApplication::sharedApplication(mtm).terminate(None);
}
