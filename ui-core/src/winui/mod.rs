mod accessibility;
mod button;
mod divider;
mod flex;
mod image;
mod label;
mod list;
mod navigation_stack;
mod overlay;
mod panel;
mod picker;
pub mod platform;
mod pressable;
mod progress_indicator;
#[cfg(debug_assertions)]
mod screenshot;
mod scroll_view;
mod secure_input;
mod slider;
mod stack;
mod surface;
mod tab_view;
mod text_input;
mod toggle;
mod window;

pub use platform::WinUI;

use crate::widgets::{APP_LIFECYCLE, AppLifecycle};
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
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::{Context, Wake, Waker};
use windows_core::imp::WeakRefCount;
use windows_core::{IInspectable_Vtbl, IUnknown, Interface, Ref, Result, implement};

pub(crate) type NativeViewHandle = UIElement;

pub(crate) static VIEW_REGISTRY_KEY: reactive_core::ContextKey<
    Rc<dyn crate::widgets::NativeViewRegistry<NativeViewHandle>>,
> = reactive_core::ContextKey::new();

thread_local! {
    static UI_APP: RefCell<Option<(ReactiveScope, Arc<Scheduler>)>> = const { RefCell::new(None) };
    static APP_SETUP: RefCell<Option<Box<dyn FnOnce(&mut SetupContext)>>> = const { RefCell::new(None) };
    static APP_INSTANCE: RefCell<Option<Application>> = const { RefCell::new(None) };
    static IN_TICK: Cell<bool> = const { Cell::new(false) };
}

/// Thread-safe, `Arc`-owned tick scheduler shared by all `Waker`s.
///
/// Keeping the scheduler behind `Arc` guarantees that worker threads waking a
/// future while the app is shutting down never dereference freed memory; once
/// `shutdown` is set, wakes become no-ops and any already-queued UI callback
/// exits without touching the reactive scope.
struct Scheduler {
    dispatcher: DispatcherQueue,
    tick_scheduled: AtomicBool,
    shutdown: AtomicBool,
}

impl Scheduler {
    fn schedule(self: &Arc<Self>) {
        if self.shutdown.load(Ordering::Acquire) {
            return;
        }
        if self.tick_scheduled.swap(true, Ordering::SeqCst) {
            return;
        }
        let scheduler = Arc::clone(self);
        let handler = DispatcherQueueHandler::new(move || {
            scheduler.tick_scheduled.store(false, Ordering::SeqCst);
            if scheduler.shutdown.load(Ordering::Acquire) {
                return Ok(());
            }
            run_tick(&scheduler);
            Ok(())
        });
        if self.dispatcher.TryEnqueue(&handler).is_err() {
            self.tick_scheduled.store(false, Ordering::SeqCst);
        }
    }
}

impl Wake for Scheduler {
    fn wake(self: Arc<Self>) {
        self.schedule();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.schedule();
    }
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
            let scheduler = Arc::new(Scheduler {
                dispatcher,
                tick_scheduled: AtomicBool::new(false),
                shutdown: AtomicBool::new(false),
            });
            UI_APP.with(|slot| {
                *slot.borrow_mut() = Some((scope.clone(), Arc::clone(&scheduler)));
            });

            let mut ctx = SetupContext::new_root(&scope);
            let lifecycle = ctx.provide_context(&APP_LIFECYCLE, AppLifecycle::Inactive);
            ctx.set_static_context(&window::LIFECYCLE, window::Lifecycle::new(lifecycle));
            setup(&mut ctx);
            scheduler.schedule();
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

    UI_APP.with(|slot| {
        if let Some((_scope, scheduler)) = slot.borrow_mut().take() {
            scheduler.shutdown.store(true, Ordering::Release);
        }
    });
}

fn run_tick(scheduler: &Arc<Scheduler>) {
    if IN_TICK.get() || scheduler.shutdown.load(Ordering::Acquire) {
        return;
    }
    let scope = UI_APP.with(|slot| slot.borrow().as_ref().map(|(s, _)| s.clone()));
    let Some(scope) = scope else {
        return;
    };
    IN_TICK.set(true);
    let waker = Waker::from(Arc::clone(scheduler));
    let mut cx = Context::from_waker(&waker);
    scope.tick(&mut cx);
    IN_TICK.set(false);
}

/// Synchronously runs a tick on the UI thread when not already inside a tick.
pub(crate) fn tick_now() {
    if IN_TICK.get() {
        return;
    }
    let scheduler = UI_APP.with(|slot| slot.borrow().as_ref().map(|(_, s)| Arc::clone(s)));
    if let Some(scheduler) = scheduler {
        run_tick(&scheduler);
    }
}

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
