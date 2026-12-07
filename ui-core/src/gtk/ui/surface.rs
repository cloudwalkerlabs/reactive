use super::label::css_color;
use crate::widgets::surface::SurfaceSignal;
#[allow(deprecated)]
use gtk4::prelude::StyleContextExt;
use gtk4::prelude::*;
use reactive_core::SetupContext;

pub(super) fn bind(ctx: &SetupContext, view: gtk4::Widget, style: SurfaceSignal) {
    let provider = gtk4::CssProvider::new();
    #[allow(deprecated)]
    view.style_context()
        .add_provider(&provider, gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION);
    ctx.create_effect(move |_, _| {
        let style = style.read().normalized();
        let background = style.background.map_or_else(|| "transparent".to_string(), css_color);
        let (width, border) = style.border.map_or_else(
            || (0.0, "transparent".to_string()),
            |(width, color)| (width, css_color(color)),
        );
        provider.load_from_string(&format!(
            "* {{ background-color: {background}; border-radius: {}px; box-shadow: inset 0 0 0 {width}px {border}; }}",
            style.corner_radius,
        ));
        view.set_opacity(style.opacity.into());
    });
}
