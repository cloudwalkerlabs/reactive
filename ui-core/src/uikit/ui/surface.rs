use super::label::native_color;
use crate::widgets::{COLOR_SCHEME, surface::SurfaceSignal};
use objc2::msg_send;
use objc2::rc::Retained;
use objc2_ui_kit::UIView;
use reactive_core::{SetupContext, Signal};

pub(super) fn bind(ctx: &SetupContext, view: Retained<UIView>, style: SurfaceSignal) {
    let scheme = ctx.use_context(&COLOR_SCHEME);
    ctx.create_effect(move |_, _| {
        scheme.read();
        let style = style.read().normalized();
        let layer = view.layer();
        let background = style.background.map(native_color);
        let border = style
            .border
            .map(|(_, color)| unsafe { native_color(color).CGColor() });
        view.setBackgroundColor(background.as_deref());
        view.setAlpha(style.opacity.into());
        layer.setCornerRadius(style.corner_radius.into());
        layer.setBorderWidth(style.border.map_or(0.0, |(width, _)| width.into()));
        unsafe {
            let _: () = msg_send![&*layer, setBorderColor: border.as_deref()];
        }
    });
}
