use super::EdgeInsets;
use reactive_core::{BoxedComponent, Component, ContextKey, Signal};
use std::marker::PhantomData;
use std::rc::Rc;

/// Areas occupied by system UI, in logical pixels (Android dp or UIKit points).
/// The keyboard overlap and safe area are both measured from the window edges.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WindowInsets {
    pub safe_area: EdgeInsets,
    pub ime: EdgeInsets,
}

/// Reactive insets of the nearest window. Desktop windows report zero insets.
pub static WINDOW_INSETS: ContextKey<WindowInsets> = ContextKey::new();

pub struct CommonWindow<N> {
    pub(crate) title: Box<dyn Signal<Value = String>>,
    pub(crate) child: BoxedComponent,
    pub(crate) phantom_data: PhantomData<N>,
    #[cfg_attr(not(any(target_os = "android", target_os = "ios")), allow(dead_code))]
    pub(crate) edge_to_edge: bool,
    // Android and mock ignore it: the activity/harness decides the window size.
    #[cfg_attr(
        not(any(
            feature = "appkit",
            feature = "gtk",
            feature = "uikit",
            feature = "winui"
        )),
        allow(dead_code)
    )]
    pub(crate) initial_size: (f32, f32),
    #[cfg_attr(any(target_os = "android", target_os = "ios"), allow(dead_code))]
    pub(crate) on_close_request: Option<Rc<dyn Fn() -> bool>>,
}

pub trait Window: Component + Sized + 'static {
    fn new(
        title: impl Signal<Value = String> + 'static,
        child: impl Component + 'static,
        width: f32,
        height: f32,
    ) -> Self;

    /// Allows mobile content to extend under the system bars. Read
    /// [`WINDOW_INSETS`] to inset interactive elements as needed.
    fn edge_to_edge(self, enabled: bool) -> Self;

    /// Intercepts a user-initiated close on desktop windows. Return `true` to
    /// allow the window to close, or `false` to keep it open (for example while
    /// prompting to save unsaved changes). Ignored on mobile.
    fn on_close_request(self, handler: impl Fn() -> bool + 'static) -> Self;
}

impl<N> Window for CommonWindow<N>
where
    Self: Component + Sized + 'static,
{
    fn new(
        title: impl Signal<Value = String> + 'static,
        child: impl Component + 'static,
        width: f32,
        height: f32,
    ) -> Self {
        Self {
            title: Box::new(title),
            child: Box::new(child),
            initial_size: (width, height),
            phantom_data: Default::default(),
            edge_to_edge: false,
            on_close_request: None,
        }
    }

    fn edge_to_edge(mut self, enabled: bool) -> Self {
        self.edge_to_edge = enabled;
        self
    }

    fn on_close_request(mut self, handler: impl Fn() -> bool + 'static) -> Self {
        self.on_close_request = Some(Rc::new(handler));
        self
    }
}
