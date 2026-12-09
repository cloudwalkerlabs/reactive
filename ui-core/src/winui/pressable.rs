use crate::widgets::scroll_view::host_content;
use crate::widgets::{self, NativePressable};
use naui_winui3::Microsoft::UI::Xaml::Controls::Button;
use reactive_core::{Component, SetupContext};

pub type Pressable = NativePressable<super::NativeViewHandle, Button>;

impl widgets::Pressable for Pressable {
    fn new<C: Component + 'static>(
        content: impl FnOnce(&mut SetupContext) -> C + 'static,
        on_press: impl Fn() + 'static,
    ) -> Self {
        let view = <super::button::Button as widgets::Button>::new("", on_press).into_native_view();
        NativePressable::from_view(view.bind_setup(move |button, ctx| {
            host_content::<super::platform::WinUI, C>(ctx, content, |child| {
                super::ignore_error(button.SetContent(&child));
            });
        }))
    }
}
