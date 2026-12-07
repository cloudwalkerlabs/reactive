use crate::widgets::WithModifier;
use reactive_core::{Component, SetupContext};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ScrollDirection {
    #[default]
    Vertical,
    Horizontal,
}

/// A native scroll container for a subtree that stays mounted when scrolled
/// offscreen. Give the scroll view a viewport size through its parent layout.
pub trait ScrollView: Component + WithModifier + Sized + 'static {
    fn new<C: Component + 'static>(
        direction: ScrollDirection,
        content: impl FnOnce(&mut SetupContext) -> C + 'static,
    ) -> Self;
}

#[cfg(any(
    feature = "android",
    feature = "appkit",
    feature = "gtk",
    feature = "uikit",
    feature = "winui"
))]
pub(crate) fn host_content<P: super::Platform, C: Component + 'static>(
    ctx: &SetupContext,
    content: impl FnOnce(&mut SetupContext) -> C,
    attach: impl FnOnce(P::NativeViewHandle),
) {
    use crate::widgets::{HostedView, row_content};
    let host = HostedView::new(
        &ctx.scope(),
        ctx.component_id(),
        P::native_view_registry_key(),
        |ctx| {
            let content = content(ctx);
            ctx.boxed_child(row_content::<P::Flex>(Box::new(content)));
        },
    );
    if let Some(view) = host.view() {
        attach(view);
    }
    ctx.on_cleanup(move || drop(host));
}

#[cfg(any(feature = "appkit", feature = "uikit"))]
impl ScrollDirection {
    pub(crate) fn measure_content(
        self,
        viewport: taffy::Size<f32>,
        measure: impl FnOnce(
            taffy::Size<Option<f32>>,
            taffy::Size<taffy::AvailableSpace>,
        ) -> taffy::Size<f32>,
    ) -> taffy::Size<f32> {
        use taffy::{
            AvailableSpace::{Definite, MaxContent},
            Size,
        };
        let (known, space) = match self {
            Self::Vertical => (
                Size {
                    width: Some(viewport.width),
                    height: None,
                },
                Size {
                    width: Definite(viewport.width),
                    height: MaxContent,
                },
            ),
            Self::Horizontal => (
                Size {
                    width: None,
                    height: Some(viewport.height),
                },
                Size {
                    width: MaxContent,
                    height: Definite(viewport.height),
                },
            ),
        };
        let natural = measure(known, space);
        match self {
            Self::Vertical => Size {
                width: viewport.width,
                height: viewport.height.max(natural.height).ceil(),
            },
            Self::Horizontal => Size {
                width: viewport.width.max(natural.width).ceil(),
                height: viewport.height,
            },
        }
    }
}
