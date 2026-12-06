use crate::Prop;
use crate::widgets::{CommonWindow, Modifier, NativeViewRegistry};
use naui_winui3::IWindowNative;
use naui_winui3::Microsoft::UI::Xaml::Controls::Border;
use naui_winui3::Microsoft::UI::Xaml::Media::Brush;
use naui_winui3::Microsoft::UI::Xaml::{Application, Window as XamlWindow};
use reactive_core::{Component, ComponentId, SetupContext};
use std::rc::Rc;
use windows::Graphics::SizeInt32;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows_core::{IInspectable, Interface};

pub type Window = CommonWindow<super::NativeViewHandle>;

pub static PROP_TITLE: Prop<Window, XamlWindow, String> = Prop::new(|window, title| {
    super::ignore_error(window.SetTitle(&super::hstring(title)));
});

struct WindowViewRegistry(Border);

impl NativeViewRegistry<super::NativeViewHandle> for WindowViewRegistry {
    fn update_view(
        &self,
        _component_id: ComponentId,
        view: super::NativeViewHandle,
        _modifier: Modifier,
    ) {
        super::ignore_error(self.0.SetChild(&view));
    }

    fn clear_view(&self, _component_id: ComponentId, _view: super::NativeViewHandle) {
        super::ignore_error(self.0.SetChild(None));
    }
}

fn page_background_brush() -> Option<Brush> {
    let app = Application::Current().ok()?;
    let resources = app.Resources().ok()?;
    let key: IInspectable = windows::Foundation::PropertyValue::CreateString(&super::hstring(
        "ApplicationPageBackgroundThemeBrush",
    ))
    .ok()?;
    let value = resources.Lookup(&key).ok()?;
    value.cast::<Brush>().ok()
}

fn apply_initial_size(window: &XamlWindow, width: f32, height: f32) {
    let scale = window
        .cast::<IWindowNative>()
        .and_then(|native| unsafe { native.WindowHandle() })
        .map(|hwnd| {
            let dpi = unsafe { GetDpiForWindow(hwnd) };
            if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 }
        })
        .unwrap_or(1.0);

    if let Ok(app_window) = window.AppWindow() {
        let size = SizeInt32 {
            Width: (width * scale).round() as i32,
            Height: (height * scale).round() as i32,
        };
        // Prefer ResizeClient so the content area matches the requested DIPs;
        // fall back to Resize if unavailable on older Windows App SDK builds.
        if app_window.ResizeClient(size).is_err() {
            super::ignore_error(app_window.Resize(size));
        }
    }
}

impl Component for Window {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        let Self {
            title,
            child,
            initial_size: (width, height),
            ..
        } = *self;

        let window = XamlWindow::new().expect("failed to create WinUI Window");
        apply_initial_size(&window, width, height);

        let root = Border::new().expect("failed to create WinUI root Border");
        if let Some(brush) = page_background_brush() {
            super::ignore_error(root.SetBackground(&brush));
        }
        super::ignore_error(window.SetContent(&root));

        ctx.create_effect({
            let window = window.clone();
            move |_, _| {
                PROP_TITLE.call(&window, title.read());
            }
        });

        ctx.set_static_context(
            &super::VIEW_REGISTRY_KEY,
            Rc::new(WindowViewRegistry(root.clone())),
        );

        ctx.boxed_child(child);
        super::ignore_error(window.Activate());
        #[cfg(debug_assertions)]
        super::screenshot::maybe_schedule(&window, &super::to_element(&root));
    }
}
