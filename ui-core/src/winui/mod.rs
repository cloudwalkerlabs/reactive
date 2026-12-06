mod button;
mod flex;
mod image;
mod label;
mod panel;
pub mod platform;
mod progress_indicator;
#[cfg(debug_assertions)]
mod screenshot;
mod slider;
mod stack;
mod text_input;
mod unsupported;
mod window;

pub use platform::WinUI;

use naui_winui3::Microsoft::UI::Dispatching::{DispatcherQueue, DispatcherQueueHandler};
use naui_winui3::Microsoft::UI::Xaml::Controls::XamlControlsResources;
use naui_winui3::Microsoft::UI::Xaml::Markup::{
    IXamlMetadataProvider, IXamlMetadataProvider_Impl, IXamlType, XmlnsDefinition,
};
use naui_winui3::Microsoft::UI::Xaml::XamlTypeInfo::XamlControlsXamlMetaDataProvider;
use naui_winui3::Microsoft::UI::Xaml::{
    Application, ApplicationInitializationCallback, IApplicationFactory, IApplicationFactory_Vtbl,
    IApplicationOverrides, IApplicationOverrides_Impl, LaunchActivatedEventArgs,
    ResourceDictionary, UIElement,
};
use naui_winui3::Windows::UI::Xaml::Interop::TypeName;
use naui_winui3::{ApartmentType, ChildClass, Compose, CreateInstanceFn, bootstrap};
use reactive_core::{ReactiveScope, SetupContext};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::{Context, RawWaker, RawWakerVTable, Waker};
use windows_core::imp::WeakRefCount;
use windows_core::{IInspectable_Vtbl, IUnknown, Interface, Ref, Result, implement};

pub(crate) type NativeViewHandle = UIElement;

pub(crate) static VIEW_REGISTRY_KEY: reactive_core::ContextKey<
    Rc<dyn crate::widgets::NativeViewRegistry<NativeViewHandle>>,
> = reactive_core::ContextKey::new();

thread_local! {
    static APP_STATE: Cell<usize> = const { Cell::new(0) };
    static APP_SETUP: RefCell<Option<Box<dyn FnOnce(&mut SetupContext)>>> = const { RefCell::new(None) };
    static APP_INSTANCE: RefCell<Option<Application>> = const { RefCell::new(None) };
    static IN_TICK: Cell<bool> = const { Cell::new(false) };
}

struct AppState {
    scope: ReactiveScope,
    dispatcher: DispatcherQueue,
    tick_scheduled: AtomicBool,
}

#[implement(IApplicationOverrides, IXamlMetadataProvider)]
struct ReactiveApp {
    setup: RefCell<Option<Box<dyn FnOnce(&mut SetupContext)>>>,
    metadata: XamlControlsXamlMetaDataProvider,
}

impl ChildClass for ReactiveApp {
    type BaseType = Application;
    type FactoryInterface = IApplicationFactory;

    fn create_interface_fn(vtable: &IApplicationFactory_Vtbl) -> CreateInstanceFn {
        vtable.CreateInstance
    }

    fn identity_vtable(outer: &mut Self::Outer) -> &mut &'static IInspectable_Vtbl {
        &mut outer.identity
    }

    fn ref_count(outer: &Self::Outer) -> &WeakRefCount {
        &outer.count
    }

    fn into_outer(self) -> Self::Outer {
        Self::into_outer(self)
    }
}

impl IXamlMetadataProvider_Impl for ReactiveApp_Impl {
    fn GetXamlType(&self, r#type: &TypeName) -> Result<IXamlType> {
        self.metadata.GetXamlType(r#type)
    }

    fn GetXamlTypeByFullName(&self, full_name: &windows_core::HSTRING) -> Result<IXamlType> {
        self.metadata.GetXamlTypeByFullName(full_name)
    }

    fn GetXmlnsDefinitions(&self) -> Result<windows_core::Array<XmlnsDefinition>> {
        self.metadata.GetXmlnsDefinitions()
    }
}

impl IApplicationOverrides_Impl for ReactiveApp_Impl {
    fn OnLaunched(&self, _args: Ref<'_, LaunchActivatedEventArgs>) -> Result<()> {
        // Load Fluent 2 WinUI control resources so controls (Button, Slider,
        // ProgressRing, TextBox, etc.) have their native styles.
        if let Ok(app) = Application::Current() {
            if let Ok(resources) = app.Resources() {
                if let Ok(merged) = resources.MergedDictionaries() {
                    if let Ok(controls_res) = XamlControlsResources::new() {
                        if let Ok(dict) = controls_res.cast::<ResourceDictionary>() {
                            let _ = merged.Append(&dict);
                        }
                    }
                }
            }
        }

        if let Some(setup) = self.setup.borrow_mut().take() {
            let scope = ReactiveScope::default();
            let dispatcher = DispatcherQueue::GetForCurrentThread()?;
            let state = Box::into_raw(Box::new(AppState {
                scope: scope.clone(),
                dispatcher,
                tick_scheduled: AtomicBool::new(false),
            }));
            APP_STATE.with(|slot| slot.set(state as usize));

            setup(&mut SetupContext::new_root(&scope));
            schedule_tick(state);
        }

        Ok(())
    }
}

fn initialize_windows_app_sdk() -> Option<bootstrap::PackageDependency> {
    // Prefer stable Windows App SDK 1.x releases first (1.8, 1.7, 1.6, ...),
    // falling back to any other installed runtime version.
    const PREFERRED: &[bootstrap::Version] = &[
        bootstrap::Version::V1_8,
        bootstrap::Version::Cbs1_8,
        bootstrap::Version::V1_7,
        bootstrap::Version::V1_6,
        bootstrap::Version::Cbs1_6,
        bootstrap::Version::V1_5,
        bootstrap::Version::V2,
        bootstrap::Version::Cbs2,
    ];
    for &version in PREFERRED.iter().chain(bootstrap::Version::ALL.iter()) {
        if let Ok(dep) = bootstrap::PackageDependency::initialize(version) {
            tracing::debug!(?dep, "initialized Windows App SDK package dependency");
            return Some(dep);
        }
    }
    None
}

pub fn run_app(setup: impl FnOnce(&mut SetupContext) + 'static) {
    let _package_dependency = initialize_windows_app_sdk()
        .expect("failed to initialize Windows App SDK runtime; install Windows App Runtime 1.6+");
    naui_winui3::init_apartment(ApartmentType::SingleThreaded)
        .expect("failed to initialize WinRT STA apartment");

    APP_SETUP.with(|slot| {
        *slot.borrow_mut() = Some(Box::new(setup) as Box<dyn FnOnce(&mut SetupContext)>);
    });

    let callback = ApplicationInitializationCallback::new(|_| {
        let setup = APP_SETUP.with(|slot| slot.borrow_mut().take());
        let metadata = XamlControlsXamlMetaDataProvider::new()?;
        let app = Compose::compose(ReactiveApp {
            setup: RefCell::new(setup),
            metadata,
        })?;
        APP_INSTANCE.with(|slot| {
            *slot.borrow_mut() = Some(app);
        });
        Ok(())
    });

    Application::Start(&callback).expect("failed to start WinUI application");

    APP_INSTANCE.with(|slot| {
        slot.borrow_mut().take();
    });

    APP_STATE.with(|slot| {
        let ptr = slot.replace(0);
        if ptr != 0 {
            unsafe { drop(Box::from_raw(ptr as *mut AppState)) };
        }
    });
}

fn schedule_tick(state: *mut AppState) {
    let tick_scheduled = unsafe { &(*state).tick_scheduled };
    if tick_scheduled.swap(true, Ordering::SeqCst) {
        return;
    }

    let dispatcher = unsafe { (*state).dispatcher.clone() };
    let state_addr = state as usize;
    let handler = DispatcherQueueHandler::new(move || {
        tick_callback(state_addr as *mut AppState);
        Ok(())
    });
    let _ = dispatcher.TryEnqueue(&handler);
}

fn tick_callback(state: *mut AppState) {
    if IN_TICK.get() {
        return;
    }
    IN_TICK.set(true);
    let state_ref = unsafe { &mut *state };
    state_ref.tick_scheduled.store(false, Ordering::SeqCst);
    let waker = make_waker(state);
    let mut cx = Context::from_waker(&waker);
    state_ref.scope.tick(&mut cx);
    IN_TICK.set(false);
}

/// Synchronously runs a tick on the UI thread when not already inside a tick.
#[allow(dead_code)]
pub(crate) fn tick_now() {
    if IN_TICK.get() {
        return;
    }
    let ptr = APP_STATE.get();
    if ptr != 0 {
        tick_callback(ptr as *mut AppState);
    }
}

fn make_waker(state: *mut AppState) -> Waker {
    let ptr = state as *const ();
    unsafe { Waker::from_raw(RawWaker::new(ptr, &WAKER_VTABLE)) }
}

static WAKER_VTABLE: RawWakerVTable = RawWakerVTable::new(
    |ptr| RawWaker::new(ptr, &WAKER_VTABLE),
    |ptr| schedule_tick(ptr as *mut AppState),
    |ptr| schedule_tick(ptr as *mut AppState),
    |_| {},
);

pub(crate) fn hstring(value: impl AsRef<str>) -> windows_core::HSTRING {
    windows_core::HSTRING::from(value.as_ref())
}

pub(crate) fn ignore_error<T>(result: windows_core::Result<T>) {
    if let Err(error) = result {
        tracing::warn!(?error, "WinUI call failed");
    }
}

pub(crate) fn to_element<T: Interface>(value: &T) -> NativeViewHandle {
    value
        .cast()
        .expect("WinUI control should cast to UIElement")
}

/// Returns the COM object identity pointer (`IUnknown*`), which is stable and
/// unique for the lifetime of a WinRT object regardless of which interface
/// wrapper is held.
pub(crate) fn com_identity<T: Interface>(value: &T) -> usize {
    value
        .cast::<IUnknown>()
        .map(|u| u.as_raw() as usize)
        .unwrap_or_else(|_| value.as_raw() as usize)
}
