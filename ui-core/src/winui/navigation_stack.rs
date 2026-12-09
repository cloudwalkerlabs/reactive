use crate::widgets::{NativeView, NavigationPlatform, NavigationStack, bind_routes};
use naui_winui3::Microsoft::UI::Xaml::Controls::Grid;
use naui_winui3::Microsoft::UI::Xaml::Visibility;
use reactive_core::SetupContext;

impl NavigationPlatform for super::WinUI {
    fn mount_navigation<R: 'static>(ctx: &mut SetupContext, navigation: NavigationStack<Self, R>) {
        let modifier = navigation.view_modifier();
        NativeView::from_parts(
            move |ctx| {
                let container = Grid::new().expect("failed to create WinUI navigation host");
                let children = container.Children().expect("navigation grid children");
                bind_routes(
                    ctx,
                    navigation,
                    |ctx, content| {
                        ctx.boxed_child(content);
                    },
                    {
                        let children = children.clone();
                        move |_, view| {
                            super::ignore_error(view.SetVisibility(Visibility::Collapsed));
                            super::ignore_error(children.Append(&view));
                            view
                        }
                    },
                    move |pages, removed| {
                        for (_, view) in removed {
                            let mut index = 0;
                            if children.IndexOf(view, &mut index).unwrap_or(false) {
                                super::ignore_error(children.RemoveAt(index));
                            }
                        }
                        for (index, (_, view)) in pages.iter().enumerate() {
                            let visibility = if index + 1 == pages.len() {
                                Visibility::Visible
                            } else {
                                Visibility::Collapsed
                            };
                            super::ignore_error(view.SetVisibility(visibility));
                        }
                    },
                );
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
