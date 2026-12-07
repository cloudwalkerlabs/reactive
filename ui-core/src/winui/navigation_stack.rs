use crate::widgets::{NativeView, NavigationPlatform, NavigationStack, bind_routes};
use naui_winui3::Microsoft::UI::Xaml::Controls::Border;
use reactive_core::SetupContext;

impl NavigationPlatform for super::WinUI {
    fn mount_navigation<R: 'static>(ctx: &mut SetupContext, navigation: NavigationStack<Self, R>) {
        let modifier = navigation.view_modifier();
        NativeView::from_parts(
            move |ctx| {
                let container = Border::new().expect("failed to create WinUI navigation host");
                bind_routes(ctx, navigation, |_, view| view, {
                    let container = container.clone();
                    move |pages, _| {
                        let top = pages.last().map(|(_, view)| view);
                        super::ignore_error(container.SetChild(top));
                    }
                });
                container
            },
            |view| super::to_element(&view),
            |_, _| {},
            modifier,
            &super::VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);
    }
}
