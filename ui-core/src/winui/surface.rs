use super::label::color_brush;
use crate::widgets::{COLOR_SCHEME, surface::SurfaceSignal};
use naui_winui3::Microsoft::UI::Xaml::{
    Controls::{Border, Panel},
    CornerRadius, Thickness,
};
use reactive_core::{SetupContext, Signal};

pub(super) fn bind(ctx: &SetupContext, panel: Panel, border: Border, style: SurfaceSignal) {
    let scheme = ctx.use_context(&COLOR_SCHEME);
    ctx.create_effect(move |_, _| {
        scheme.read();
        let style = style.read().normalized();
        let background = style.background.and_then(|color| color_brush(color).ok());
        let stroke = style.border.and_then(|(_, color)| color_brush(color).ok());
        let radius = f64::from(style.corner_radius);
        let width = style.border.map_or(0.0, |(width, _)| f64::from(width));
        super::ignore_error(panel.SetOpacity(style.opacity.into()));
        super::ignore_error(border.SetBackground(background.as_ref()));
        super::ignore_error(border.SetBorderBrush(stroke.as_ref()));
        super::ignore_error(border.SetCornerRadius(CornerRadius {
            TopLeft: radius,
            TopRight: radius,
            BottomRight: radius,
            BottomLeft: radius,
        }));
        super::ignore_error(border.SetBorderThickness(Thickness {
            Left: width,
            Top: width,
            Right: width,
            Bottom: width,
        }));
    });
}
