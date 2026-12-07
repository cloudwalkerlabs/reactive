//! Shared custom `Panel` subclass for WinUI layout containers (`Flex` and
//! `Stack`).
//!
//! Each container composes `Microsoft.UI.Xaml.Controls.Panel` via
//! `naui_winui3::Compose` and overrides `IFrameworkElementOverrides`
//! (`MeasureOverride` and `ArrangeOverride`), delegating directly to a Rust
//! [`PanelLayout`].

use crate::widgets::surface::SurfaceSignal;
use naui_winui3::Microsoft::UI::Xaml::Controls::{
    Border, IPanelFactory, IPanelFactory_Vtbl, Panel,
};
use naui_winui3::Microsoft::UI::Xaml::{
    IFrameworkElementOverrides, IFrameworkElementOverrides_Impl, UIElement,
};
use naui_winui3::{ChildClass, Compose, CreateInstanceFn};
use reactive_core::SetupContext;
use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use windows::Foundation::{Rect, Size as WinSize};
use windows_core::imp::WeakRefCount;
use windows_core::{HSTRING, IInspectable_Vtbl, Result, implement};

/// Rust layout logic hosted inside a custom WinUI [`Panel`].
pub(crate) trait PanelLayout: Any {
    fn measure(&self, available: WinSize) -> WinSize;
    fn arrange(&self, final_size: WinSize) -> WinSize;
}

thread_local! {
    static ATTACHED_LAYOUTS: RefCell<HashMap<usize, Rc<dyn PanelLayout>>> =
        RefCell::new(HashMap::new());
    static IN_ARRANGE: Cell<bool> = const { Cell::new(false) };
}

/// Returns `true` while any custom `Panel` is inside `ArrangeOverride`.
/// XAML forbids calling `UIElement::Measure` during `ArrangeOverride` (doing so
/// re-dirties layout and triggers a XAML layout cycle crash).
pub(crate) fn in_arrange() -> bool {
    IN_ARRANGE.get()
}

#[implement(IFrameworkElementOverrides)]
struct ReactivePanelImpl {
    /// Weak reference back to the layout state owned by `ATTACHED_LAYOUTS` for
    /// the lifetime of the component. Keeping this weak breaks the reference
    /// cycle between the native `Panel` and layout states that retain the
    /// `Panel` (or its containing `ScrollViewer`).
    layout: Weak<dyn PanelLayout>,
    decoration: Option<Border>,
}

impl ChildClass for ReactivePanelImpl {
    type BaseType = Panel;
    type FactoryInterface = IPanelFactory;

    fn create_interface_fn(vtable: &IPanelFactory_Vtbl) -> CreateInstanceFn {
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

impl IFrameworkElementOverrides_Impl for ReactivePanelImpl_Impl {
    fn MeasureOverride(&self, available_size: &WinSize) -> Result<WinSize> {
        if let Some(decoration) = &self.decoration {
            super::ignore_error(decoration.Measure(*available_size));
        }
        Ok(self
            .layout
            .upgrade()
            .map_or_else(WinSize::default, |layout| layout.measure(*available_size)))
    }

    fn ArrangeOverride(&self, final_size: &WinSize) -> Result<WinSize> {
        let Some(layout) = self.layout.upgrade() else {
            return Ok(*final_size);
        };
        let prev = IN_ARRANGE.replace(true);
        if let Some(decoration) = &self.decoration {
            super::ignore_error(decoration.Arrange(Rect {
                X: 0.0,
                Y: 0.0,
                Width: final_size.Width,
                Height: final_size.Height,
            }));
        }
        let result = layout.arrange(*final_size);
        IN_ARRANGE.set(prev);
        Ok(result)
    }

    fn OnApplyTemplate(&self) -> Result<()> {
        Ok(())
    }

    fn GoToElementStateCore(&self, _state_name: &HSTRING, _use_transitions: bool) -> Result<bool> {
        Ok(false)
    }
}

/// Creates a custom WinUI `Panel` backed by `layout` and registers `layout` in
/// the thread-local lookup table until `ctx`'s component is disposed.
pub(crate) fn create_panel(ctx: &SetupContext, layout: Rc<dyn PanelLayout>) -> Panel {
    create_styled_panel(ctx, layout, None)
}

pub(crate) fn create_styled_panel(
    ctx: &SetupContext,
    layout: Rc<dyn PanelLayout>,
    surface: Option<SurfaceSignal>,
) -> Panel {
    let decoration = surface.as_ref().map(|_| {
        let border = Border::new().expect("failed to create WinUI panel surface");
        super::ignore_error(border.SetIsHitTestVisible(false));
        border
    });
    let panel = Compose::compose(ReactivePanelImpl {
        layout: Rc::downgrade(&layout),
        decoration: decoration.clone(),
    })
    .expect("failed to compose WinUI Panel");

    // WinUI Panel has no border or corner radius. Arrange the native
    // decoration behind the layout children without wrapping them.
    if let (Some(decoration), Some(surface)) = (decoration, surface) {
        if let Ok(children) = panel.Children() {
            super::ignore_error(children.InsertAt(0, &decoration));
        }
        super::surface::bind(ctx, panel.clone(), decoration, surface);
    }

    let key = super::com_identity(&panel);
    ATTACHED_LAYOUTS.with(|map| {
        map.borrow_mut().insert(key, layout);
    });
    ctx.on_cleanup(move || {
        ATTACHED_LAYOUTS.with(|map| {
            map.borrow_mut().remove(&key);
        });
    });

    panel
}

/// Returns the [`PanelLayout`] attached to `view`, if `view` is one of our
/// custom `Panel`s.
pub(crate) fn attached_layout(view: &UIElement) -> Option<Rc<dyn PanelLayout>> {
    let key = super::com_identity(view);
    ATTACHED_LAYOUTS.with(|map| map.borrow().get(&key).cloned())
}
