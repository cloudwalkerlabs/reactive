use crate::widgets::scroll_view::host_content;
use crate::widgets::{self, NativeView, ScrollDirection};
use naui_winui3::Microsoft::UI::Xaml::Controls::{ScrollBarVisibility, ScrollMode, ScrollViewer};
use reactive_core::{Component, SetupContext};

pub type ScrollView = NativeView<super::NativeViewHandle, ScrollViewer>;

impl widgets::ScrollView for ScrollView {
    fn new<C: Component + 'static>(
        direction: ScrollDirection,
        content: impl FnOnce(&mut SetupContext) -> C + 'static,
    ) -> Self {
        NativeView::from_parts(
            move |ctx| {
                let view = ScrollViewer::new().expect("failed to create WinUI ScrollViewer");
                let (vertical, horizontal) = match direction {
                    ScrollDirection::Vertical => (ScrollMode::Auto, ScrollMode::Disabled),
                    ScrollDirection::Horizontal => (ScrollMode::Disabled, ScrollMode::Auto),
                };
                let bar = |mode| {
                    if mode == ScrollMode::Disabled {
                        ScrollBarVisibility::Disabled
                    } else {
                        ScrollBarVisibility::Auto
                    }
                };
                super::ignore_error(view.SetVerticalScrollMode(vertical));
                super::ignore_error(view.SetHorizontalScrollMode(horizontal));
                super::ignore_error(view.SetVerticalScrollBarVisibility(bar(vertical)));
                super::ignore_error(view.SetHorizontalScrollBarVisibility(bar(horizontal)));
                host_content::<super::platform::WinUI, C>(ctx, content, |child| {
                    super::ignore_error(view.SetContent(&child));
                });
                view
            },
            |view| super::to_element(&view),
            |_, _| {},
            Default::default(),
            &super::VIEW_REGISTRY_KEY,
        )
    }
}
