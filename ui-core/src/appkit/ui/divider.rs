use crate::widgets::{self, DividerOrientation, NativeDivider, NativeView};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSBox, NSBoxType, NSView};

pub type Divider = NativeDivider<Retained<NSView>, Retained<NSBox>>;

impl widgets::Divider for Divider {
    fn new(orientation: DividerOrientation) -> Self {
        NativeDivider::from_view(
            NativeView::from_parts(
                |_| {
                    let divider =
                        NSBox::new(MainThreadMarker::new().expect("must be on main thread"));
                    divider.setBoxType(NSBoxType::Separator);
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
