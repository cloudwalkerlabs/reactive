mod ui;
pub use ui::*;

use crate::widgets::{APP_LIFECYCLE, AppLifecycle, COLOR_SCHEME, ColorScheme};
use gtk4::glib;
use gtk4::prelude::*;
use reactive_core::{ReactiveScope, SetupContext, StoredSignal};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Wake, Waker};

struct AppState {
    scope: Mutex<Option<glib::thread_guard::ThreadGuard<ReactiveScope>>>,
    tick_scheduled: AtomicBool,
}

impl AppState {
    fn tick(self: &Arc<Self>) {
        self.tick_scheduled.store(false, Ordering::Release);
        let scope = self
            .scope
            .lock()
            .unwrap()
            .as_ref()
            .map(|guard| guard.get_ref().clone());
        if let Some(scope) = scope {
            let waker = Waker::from(self.clone());
            scope.tick(&mut Context::from_waker(&waker));
        }
    }
}

impl Wake for AppState {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        if !self.tick_scheduled.swap(true, Ordering::AcqRel) {
            let state = self.clone();
            glib::idle_add_once(move || state.tick());
        }
    }
}

fn update_lifecycle(app: &gtk4::Application, lifecycle: &StoredSignal<AppLifecycle>) {
    let windows = app.windows();
    let value = if windows.iter().any(|window| window.is_active()) {
        AppLifecycle::Active
    } else if windows.iter().any(|window| window.is_visible()) {
        AppLifecycle::Inactive
    } else {
        AppLifecycle::Background
    };
    lifecycle.update_if_changes(value);
}

fn provide_color_scheme(ctx: &SetupContext) {
    fn current(settings: &gtk4::Settings) -> ColorScheme {
        if settings.is_gtk_application_prefer_dark_theme()
            || settings
                .gtk_theme_name()
                .is_some_and(|theme| theme.to_ascii_lowercase().ends_with("dark"))
        {
            ColorScheme::Dark
        } else {
            ColorScheme::Light
        }
    }

    let settings = gtk4::Settings::default().expect("GTK display initialized");
    let scheme = ctx.provide_context(&COLOR_SCHEME, current(&settings));
    let changed = move |settings: &gtk4::Settings| scheme.update_if_changes(current(settings));
    let variant = settings.connect_gtk_application_prefer_dark_theme_notify(changed.clone());
    let theme = settings.connect_gtk_theme_name_notify(changed);
    ctx.on_cleanup(move || {
        settings.disconnect(variant);
        settings.disconnect(theme);
    });
}

/// Start the GTK application with the default application ID. See
/// [`run_app_with_id`].
pub fn run_app(setup: impl FnOnce(&mut SetupContext) + 'static) {
    run_app_with_id("io.cloudwalkerlabs.reactive.app", setup);
}

/// Start the GTK application. Initialises GTK, runs `setup` to build the
/// component tree inside the `activate` signal, then enters the GLib main loop.
/// Blocks until [`stop_app`] is called.
///
/// `application_id` is the reverse-DNS ID GTK uses for D-Bus registration and
/// single-instance handling.
pub fn run_app_with_id(application_id: &str, setup: impl FnOnce(&mut SetupContext) + 'static) {
    let app = gtk4::Application::builder()
        .application_id(application_id)
        .build();

    let setup = RefCell::new(Some(Box::new(setup) as Box<dyn FnOnce(&mut SetupContext)>));
    let state = Rc::new(RefCell::new(None));
    let active_state = state.clone();

    app.connect_activate(move |app| {
        if let Some(setup_fn) = setup.borrow_mut().take() {
            let scope = ReactiveScope::default();
            let mut ctx = SetupContext::new_root(&scope);
            provide_color_scheme(&ctx);
            let lifecycle = ctx.provide_context(&APP_LIFECYCLE, AppLifecycle::Inactive);
            let root = ctx.component_id();
            let on_window_added = lifecycle.clone();
            app.connect_window_added(move |_, window| {
                let lifecycle = on_window_added.clone();
                let window_changed = move |window: &gtk4::Window| {
                    if let Some(app) = window.application() {
                        update_lifecycle(&app, &lifecycle);
                    }
                };
                window.connect_is_active_notify(window_changed.clone());
                window.connect_visible_notify(window_changed);
            });
            app.connect_window_removed({
                let lifecycle = lifecycle.clone();
                move |app, _| update_lifecycle(app, &lifecycle)
            });
            let scheduler = Arc::new(AppState {
                scope: Mutex::new(Some(glib::thread_guard::ThreadGuard::new(scope.clone()))),
                tick_scheduled: AtomicBool::new(false),
            });
            active_state.replace(Some(scheduler.clone()));
            let shutdown_scheduler = scheduler.clone();
            app.connect_shutdown(move |_| {
                lifecycle.update_if_changes(AppLifecycle::Background);
                shutdown_scheduler.tick();
                scope.dispose_component(root);
            });
            setup_fn(&mut ctx);
            scheduler.wake();
        }
    });

    app.run();

    if let Some(scheduler) = state.borrow_mut().take() {
        let scope = scheduler.scope.lock().unwrap().take();
        drop(scope);
    }
}

/// Stop the app, causing [`run_app`] to return.
pub fn stop_app() {
    use gtk4::gio::prelude::ApplicationExt;
    if let Some(app) = gtk4::gio::Application::default() {
        app.quit();
    }
}
