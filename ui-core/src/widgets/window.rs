use super::EdgeInsets;
use reactive_core::{BoxedComponent, Component, ContextKey, Signal};
use std::marker::PhantomData;
use std::rc::Rc;

/// Areas occupied by system UI, in logical pixels (Android dp or UIKit points).
/// The keyboard overlap and safe area are measured from the edges of the
/// viewport described by the context that supplies them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WindowInsets {
    pub safe_area: EdgeInsets,
    pub ime: EdgeInsets,
}

/// Reactive insets of the nearest window. Desktop windows report zero insets.
pub static WINDOW_INSETS: ContextKey<WindowInsets> = ContextKey::new();

/// Reactive system UI overlap at the nearest window, navigation screen, or
/// tab page's content viewport. Edges already reserved by a native host are
/// excluded. Desktop content has zero insets.
pub static CONTENT_INSETS: ContextKey<WindowInsets> = ContextKey::new();

impl WindowInsets {
    #[cfg(any(test, target_os = "android", target_os = "ios"))]
    pub(crate) fn after_padding(self, padding: EdgeInsets) -> Self {
        let inset = |edges: EdgeInsets| EdgeInsets {
            top: edges.top.saturating_sub(padding.top),
            right: edges.right.saturating_sub(padding.right),
            bottom: edges.bottom.saturating_sub(padding.bottom),
            left: edges.left.saturating_sub(padding.left),
        };
        Self {
            safe_area: inset(self.safe_area),
            ime: inset(self.ime),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fitting_content_to_the_safe_area_leaves_only_keyboard_overlap() {
        let insets = WindowInsets {
            safe_area: EdgeInsets {
                top: 59,
                right: 12,
                bottom: 34,
                left: 12,
            },
            ime: EdgeInsets {
                bottom: 300,
                ..Default::default()
            },
        };

        assert_eq!(insets.after_padding(EdgeInsets::default()), insets);
        assert_eq!(
            insets.after_padding(insets.safe_area),
            WindowInsets {
                safe_area: EdgeInsets::default(),
                ime: EdgeInsets {
                    bottom: 266,
                    ..Default::default()
                },
            },
        );
    }
}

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

    /// Allows the window's direct content to extend under the system bars.
    /// Read [`CONTENT_INSETS`] to inset interactive elements as needed.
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
