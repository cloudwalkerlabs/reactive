use crate::widgets::{self, DividerOrientation, NativeDivider, NativeView};
use objc2::rc::Retained;
use objc2::{ClassType, MainThreadMarker, define_class, msg_send};
use objc2_ui_kit::{UIColor, UIView};

define_class!(
    #[unsafe(super(UIView))]
    #[thread_kind = objc2::MainThreadOnly]
    #[name = "ReactiveDivider"]
    pub struct Separator;
);

pub type Divider = NativeDivider<Retained<UIView>, Retained<Separator>>;

impl widgets::Divider for Divider {
    fn new(orientation: DividerOrientation) -> Self {
        NativeDivider::from_view(
            NativeView::from_parts(
                |_| {
                    let mtm = MainThreadMarker::new().expect("must be on main thread");
                    let divider: Retained<Separator> =
                        unsafe { msg_send![mtm.alloc::<Separator>(), init] };
                    let color: Retained<UIColor> =
                        unsafe { msg_send![UIColor::class(), separatorColor] };
                    divider.setBackgroundColor(Some(&color));
                    divider.setUserInteractionEnabled(false);
                    divider
                },
                |divider| divider.into_super(),
                |_, _| {},
                Default::default(),
                &super::VIEW_REGISTRY_KEY,
            ),
            orientation,
        )
    }
}
