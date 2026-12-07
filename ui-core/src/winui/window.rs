use crate::Prop;
use crate::widgets::{AppLifecycle, CommonWindow, Modifier, NativeViewRegistry};
use naui_winui3::IWindowNative;
use naui_winui3::Microsoft::UI::Xaml::Controls::Border;
use naui_winui3::Microsoft::UI::Xaml::Media::Brush;
use naui_winui3::Microsoft::UI::Xaml::{Application, Window as XamlWindow};
use reactive_core::{Component, ComponentId, ContextKey, SetupContext, Signal, StoredSignal};
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;
use windows::Graphics::SizeInt32;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    IsIconic, IsWindowVisible, SIZE_MAXIMIZED, SIZE_MINIMIZED, SIZE_RESTORED, WM_ACTIVATEAPP,
    WM_NCDESTROY, WM_SHOWWINDOW, WM_SIZE,
};
use windows_core::{IInspectable, Interface};

pub type Window = CommonWindow<super::NativeViewHandle>;

pub(super) static LIFECYCLE: ContextKey<Rc<Lifecycle>> = ContextKey::new();

pub(super) struct Lifecycle {
    signal: StoredSignal<AppLifecycle>,
    visible: RefCell<HashSet<usize>>,
    active: Cell<bool>,
}

impl Lifecycle {
    pub(super) fn new(signal: StoredSignal<AppLifecycle>) -> Rc<Self> {
        Rc::new(Self {
            signal,
            visible: RefCell::new(HashSet::new()),
            active: Cell::new(false),
        })
    }

    fn publish(&self) {
        let value = if self.visible.borrow().is_empty() {
            AppLifecycle::Background
        } else if self.active.get() {
            AppLifecycle::Active
        } else {
            AppLifecycle::Inactive
        };
        self.signal.update_if_changes(value);
    }
}

unsafe extern "system" fn lifecycle_message(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    data: usize,
) -> LRESULT {
    let lifecycle = unsafe { &*(data as *const Lifecycle) };
    let window = hwnd.0 as usize;
    match message {
        WM_ACTIVATEAPP => lifecycle.active.set(wparam.0 != 0),
        WM_SHOWWINDOW if wparam.0 != 0 && !unsafe { IsIconic(hwnd) }.as_bool() => {
            lifecycle.visible.borrow_mut().insert(window);
        }
        WM_SHOWWINDOW | WM_NCDESTROY => {
            lifecycle.visible.borrow_mut().remove(&window);
        }
        WM_SIZE => match wparam.0 as u32 {
            SIZE_MINIMIZED => {
                lifecycle.visible.borrow_mut().remove(&window);
            }
            SIZE_RESTORED | SIZE_MAXIMIZED if unsafe { IsWindowVisible(hwnd) }.as_bool() => {
                lifecycle.visible.borrow_mut().insert(window);
            }
            _ => {}
        },
        _ => return unsafe { DefSubclassProc(hwnd, message, wparam, lparam) },
    }
    lifecycle.publish();
    if message == WM_NCDESTROY {
        unsafe {
            let _ = RemoveWindowSubclass(hwnd, Some(lifecycle_message), id);
            drop(Rc::from_raw(data as *const Lifecycle));
        }
    }
    unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
}

fn watch_lifecycle(ctx: &SetupContext, window: &XamlWindow) {
    let Some(lifecycle) = ctx.use_context(&LIFECYCLE).map(|signal| signal.read()) else {
        return;
    };
    if let Ok(hwnd) = window
        .cast::<IWindowNative>()
        .and_then(|native| unsafe { native.WindowHandle() })
    {
        let data = Rc::into_raw(lifecycle) as usize;
        if !unsafe { SetWindowSubclass(hwnd, Some(lifecycle_message), data, data) }.as_bool() {
            unsafe {
                drop(Rc::from_raw(data as *const Lifecycle));
            }
            tracing::warn!("could not observe WinUI window lifecycle");
        }
    }
}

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
        watch_lifecycle(ctx, &window);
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
