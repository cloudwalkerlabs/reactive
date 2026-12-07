use super::label::native_color;
use crate::widgets::{COLOR_SCHEME, surface::SurfaceSignal};
use objc2::msg_send;
use objc2::rc::Retained;
use objc2_app_kit::NSView;
use reactive_core::{SetupContext, Signal};

pub(super) fn bind(ctx: &SetupContext, view: Retained<NSView>, style: SurfaceSignal) {
    view.setWantsLayer(true);
    let scheme = ctx.use_context(&COLOR_SCHEME);
    ctx.create_effect(move |_, _| {
        // Layer colors store resolved CGColor values.
        scheme.read();
        let style = style.read().normalized();
        view.setAlphaValue(style.opacity.into());
        let Some(layer) = view.layer() else { return };
        let background = style.background.map(|color| native_color(color).CGColor());
        let border = style.border.map(|(_, color)| native_color(color).CGColor());
        let radius = f64::from(style.corner_radius);
        let width = style.border.map_or(0.0, |(width, _)| f64::from(width));
        unsafe {
            let _: () = msg_send![&*layer, setBackgroundColor: background.as_deref()];
            let _: () = msg_send![&*layer, setBorderColor: border.as_deref()];
            let _: () = msg_send![&*layer, setCornerRadius: radius];
            let _: () = msg_send![&*layer, setBorderWidth: width];
        }
    });
}
