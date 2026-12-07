//! Tick loop on the GCD main queue, shared by AppKit and UIKit.
//!
//! Wakers may fire from any thread (for example tokio workers): waking only
//! flips an atomic flag and posts one `dispatch_async_f` to the main queue.
//! The reactive scope itself is only ever touched on the main thread.

use crate::widgets::{APP_LIFECYCLE, AppLifecycle};
use objc2::MainThreadMarker;
use reactive_core::{ComponentId, ContextKey, ReactiveScope, SetupContext, StoredSignal};
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::{Context, Wake, Waker};

unsafe extern "C" {
    static mut _dispatch_main_q: c_void;

    fn dispatch_async_f(
        queue: *mut c_void,
        context: *mut c_void,
        work: unsafe extern "C" fn(*mut c_void),
    );
}

fn main_queue() -> *mut c_void {
    &raw mut _dispatch_main_q
}

struct TickState {
    scheduled: AtomicBool,
    /// Only read or written on the main thread.
    scope: RefCell<Option<ReactiveScope>>,
}

// SAFETY: `scope` is only accessed on the main thread (by `AppLoop`, which is
// `!Send`, and by `tick_callback`, which runs on the main queue). Other
// threads only touch the atomic flag. `Drop` never drops the scope off the
// main thread.
unsafe impl Send for TickState {}
unsafe impl Sync for TickState {}

impl Wake for TickState {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        if !self.scheduled.swap(true, Ordering::AcqRel) {
            let context = Arc::into_raw(self.clone()) as *mut c_void;
            unsafe { dispatch_async_f(main_queue(), context, tick_callback) };
        }
    }
}

impl Drop for TickState {
    fn drop(&mut self) {
        if let Some(scope) = self.scope.get_mut().take() {
            if MainThreadMarker::new().is_some() {
                drop(scope);
            } else {
                // The scope is `Rc`-based and must not be dropped here.
                std::mem::forget(scope);
            }
        }
    }
}

unsafe extern "C" fn tick_callback(context: *mut c_void) {
    // Balances the `Arc::into_raw` in `wake_by_ref`.
    let state = unsafe { Arc::from_raw(context as *const TickState) };
    state.scheduled.store(false, Ordering::Release);

    // Clone out of the cell so no borrow is held while effects run.
    let scope = state.scope.borrow().clone();
    if let Some(scope) = scope {
        let waker = Waker::from(state.clone());
        tick_now(&scope, &waker);
    }
}

/// The waker that schedules a tick of the scope, provided at the root of the
/// tree so widgets can [`tick_now`].
pub(crate) static TICK_WAKER: ContextKey<Waker> = ContextKey::new();

thread_local! {
    /// Set while a tick runs. Ticks only happen on the main thread.
    static TICKING: Cell<bool> = const { Cell::new(false) };
}

/// Ticks `scope` now rather than on the next main-queue turn, so a change made
/// during a layout pass (a list row given a new item, say) shows in the frame
/// being drawn. Does nothing when called from within a tick.
pub(crate) fn tick_now(scope: &ReactiveScope, waker: &Waker) {
    if TICKING.replace(true) {
        return;
    }
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            TICKING.set(false);
        }
    }
    let _reset = Reset;
    scope.tick(&mut Context::from_waker(waker));
}

/// Drives a [`ReactiveScope`] from the GCD main queue.
///
/// Dropping the loop (or calling [`AppLoop::shutdown`]) detaches the scope;
/// wakers that are still alive then become no-ops.
pub(crate) struct AppLoop {
    state: Arc<TickState>,
    _main_thread: MainThreadMarker,
}

impl AppLoop {
    pub fn new(scope: ReactiveScope, mtm: MainThreadMarker) -> Self {
        Self {
            state: Arc::new(TickState {
                scheduled: AtomicBool::new(false),
                scope: RefCell::new(Some(scope)),
            }),
            _main_thread: mtm,
        }
    }

    /// A waker that schedules a tick of this loop's scope.
    pub fn waker(&self) -> Waker {
        Waker::from(self.state.clone())
    }

    /// Schedules a tick on the main queue unless one is already pending.
    pub fn schedule_tick(&self) {
        self.state.wake_by_ref();
    }

    /// Detaches and returns the scope. Pending and future ticks do nothing.
    pub fn shutdown(&self) -> Option<ReactiveScope> {
        self.state.scope.borrow_mut().take()
    }
}

impl Drop for AppLoop {
    fn drop(&mut self) {
        drop(self.shutdown());
    }
}

/// Owns a reactive tree embedded in an existing native view. Keep this handle
/// alive for as long as the host should display the tree. Dropping it detaches
/// the mounted content and disposes its components on the main thread.
pub struct MountedView {
    app_loop: AppLoop,
    root: ComponentId,
    lifecycle: StoredSignal<AppLifecycle>,
}

impl MountedView {
    pub(crate) fn new(mtm: MainThreadMarker, setup: impl FnOnce(&mut SetupContext)) -> Self {
        let scope = ReactiveScope::default();
        let app_loop = AppLoop::new(scope.clone(), mtm);
        let mut ctx = SetupContext::new_root(&scope);
        ctx.set_static_context(&TICK_WAKER, app_loop.waker());
        let lifecycle = ctx.provide_context(&APP_LIFECYCLE, AppLifecycle::Inactive);
        setup(&mut ctx);
        app_loop.schedule_tick();
        Self {
            app_loop,
            root: ctx.component_id(),
            lifecycle,
        }
    }

    /// Updates the lifecycle signal from the enclosing native host.
    pub fn set_lifecycle(&self, value: AppLifecycle) {
        self.lifecycle.update_if_changes(value);
        if value == AppLifecycle::Background {
            let scope = self.app_loop.state.scope.borrow().clone();
            if let Some(scope) = scope {
                tick_now(&scope, &self.app_loop.waker());
            }
        }
    }
}

impl Drop for MountedView {
    fn drop(&mut self) {
        if let Some(scope) = self.app_loop.shutdown() {
            scope.dispose_component(self.root);
        }
    }
}

/// Coalesces work on the main queue so native view callbacks can request work
/// that would reenter layout if it ran synchronously.
pub(crate) fn after_native_callback(
    _mtm: MainThreadMarker,
    work: impl Fn() + 'static,
) -> std::rc::Rc<dyn Fn()> {
    use std::rc::Rc;
    let pending = Rc::new(Cell::new(false));
    let work = Rc::new(work);
    Rc::new(move || {
        if pending.replace(true) {
            return;
        }
        let pending = pending.clone();
        let work = work.clone();
        let callback: Box<dyn FnOnce()> = Box::new(move || {
            pending.set(false);
            work();
        });
        unsafe extern "C" fn run(context: *mut c_void) {
            let callback = unsafe { Box::from_raw(context.cast::<Box<dyn FnOnce()>>()) };
            callback();
        }
        // Both scheduling and execution happen on the main thread.
        unsafe { dispatch_async_f(main_queue(), Box::into_raw(Box::new(callback)).cast(), run) };
    })
}
