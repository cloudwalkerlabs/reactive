use crate::Prop;
use crate::widgets::{CommonWindow, Modifier, NativeView, NativeViewRegistry};
use glib::object::Cast;
use gtk4::prelude::{GtkApplicationExt, GtkWindowExt};
use reactive_core::{Component, ComponentId, SetupContext};
use std::rc::Rc;

pub type Window = CommonWindow<gtk4::Widget>;

pub static PROP_TITLE: Prop<Window, gtk4::ApplicationWindow, String> =
    Prop::new(|w, title| w.set_title(Some(&title)));

struct WindowViewRegistry(gtk4::ApplicationWindow);

impl NativeViewRegistry<gtk4::Widget> for WindowViewRegistry {
    fn update_view(&self, _component_id: ComponentId, view: gtk4::Widget, _modifier: Modifier) {
        self.0.set_child(Some(&view));
    }

    fn clear_view(&self, _component_id: ComponentId, view: gtk4::Widget) {
        if self.0.child().as_ref() == Some(&view) {
            self.0.set_child(None::<&gtk4::Widget>);
        }
    }
}

impl Component for Window {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        ctx.provide_context(&crate::widgets::WINDOW_INSETS, Default::default());
        ctx.set_static_context(&crate::widgets::CONTENT_INSETS, Default::default());
        let locale = std::env::var("LC_ALL")
            .or_else(|_| std::env::var("LANG"))
            .ok()
            .map(|raw| raw.split('.').next().unwrap_or("en-US").replace('_', "-"))
            .filter(|s| !s.is_empty() && s != "C" && s != "POSIX")
            .unwrap_or_else(|| "en-US".to_string());
        let direction = if gtk4::Widget::default_direction() == gtk4::TextDirection::Rtl {
            crate::widgets::LayoutDirection::Rtl
        } else {
            crate::widgets::LayoutDirection::from_locale(&locale)
        };
        ctx.provide_context(&crate::widgets::LOCALE, locale);
        ctx.provide_context(&crate::widgets::LAYOUT_DIRECTION, direction);
        let Self {
            title,
            child,
            initial_size: (initial_width, initial_height),
            on_close_request,
            ..
        } = *self;

        let app_window = NativeView::from_parts(
            move |ctx| {
                let app = gtk4::gio::Application::default()
                    .and_then(|a| a.downcast::<gtk4::Application>().ok())
                    .expect("Window must be set up inside gtk::Application::activate");
                let window = gtk4::ApplicationWindow::new(&app);
                window.set_default_size(initial_width as i32, initial_height as i32);
                let app_for_close = app.clone();
                window.connect_close_request(move |_| {
                    if let Some(handler) = &on_close_request
                        && !handler()
                    {
                        return glib::Propagation::Stop;
                    }
                    if app_for_close.windows().len() <= 1 {
                        crate::gtk::stop_app();
                    }
                    glib::Propagation::Proceed
                });
                ctx.on_cleanup({
                    let window = window.clone();
                    move || window.close()
                });
                window.present();
                window
            },
            |w| w.upcast(),
            |_, _| {},
            Default::default(),
            &super::VIEW_REGISTRY_KEY,
        )
        .bind(PROP_TITLE, title)
        .setup_in_component(ctx);

        ctx.set_static_context(
            &super::VIEW_REGISTRY_KEY,
            Rc::new(WindowViewRegistry(app_window.clone())),
        );

        ctx.boxed_child(child);

        #[cfg(debug_assertions)]
        maybe_schedule_screenshot(&app_window);
    }
}

#[cfg(debug_assertions)]
fn maybe_schedule_screenshot(window: &gtk4::ApplicationWindow) {
    use gtk4::prelude::{GskRendererExt, PaintableExt, SnapshotExt, TextureExt, WidgetExt};

    let Ok(path) = std::env::var("REACTIVE_GTK_SCREENSHOT") else {
        return;
    };
    let window = window.clone();
    glib::timeout_add_local_once(std::time::Duration::from_millis(600), move || {
        let width = window.width().max(1);
        let height = window.height().max(1);
        let paintable = gtk4::WidgetPaintable::new(Some(&window));
        let snapshot = gtk4::Snapshot::new();
        paintable.snapshot(&snapshot, width as f64, height as f64);
        if let Some(node) = snapshot.to_node() {
            let renderer = gtk4::gsk::CairoRenderer::new();
            if renderer.realize(None::<&gtk4::gdk::Surface>).is_ok() {
                let rect = gtk4::graphene::Rect::new(0.0, 0.0, width as f32, height as f32);
                let texture = renderer.render_texture(&node, Some(&rect));
                let _ = texture.save_to_png(&path);
                renderer.unrealize();
            }
        }
        crate::gtk::stop_app();
    });
}
