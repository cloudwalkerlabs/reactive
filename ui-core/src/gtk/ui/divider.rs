use crate::widgets::{self, DividerOrientation, NativeDivider, NativeView};
use gtk4::prelude::Cast;

pub type Divider = NativeDivider<gtk4::Widget, gtk4::Separator>;

impl widgets::Divider for Divider {
    fn new(orientation: DividerOrientation) -> Self {
        NativeDivider::from_view(
            NativeView::from_parts(
                move |_| {
                    gtk4::Separator::new(match orientation {
                        DividerOrientation::Horizontal => gtk4::Orientation::Horizontal,
                        DividerOrientation::Vertical => gtk4::Orientation::Vertical,
                    })
                },
                |divider| divider.upcast(),
                |_, _| {},
                Default::default(),
                &super::VIEW_REGISTRY_KEY,
            ),
            orientation,
        )
    }
}
