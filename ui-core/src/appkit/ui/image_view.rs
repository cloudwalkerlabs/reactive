use crate::widgets::ContentFit;
use crate::widgets::NativeView;
use crate::{Prop, apple_view_props};
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::*;
use objc2_core_foundation::CFRetained;
use objc2_core_graphics::CGImage;
use objc2_foundation::*;
use reactive_core::{Signal, SignalExt};
use std::cell::Cell;

pub type ImageView = NativeView<Retained<NSView>, Retained<NSImageView>>;

define_class!(
    #[unsafe(super(NSImageView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Cell<bool>]
    #[name = "ReactiveAspectImageView"]
    struct AspectImageView;

    impl AspectImageView {
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, dirty: NSRect) {
            if !self.ivars().get() {
                unsafe { let _: () = msg_send![super(self), drawRect: dirty]; }
                return;
            }
            let Some(image) = self.image() else { return };
            let bounds = self.bounds();
            let size = image.size();
            if size.width <= 0.0 || size.height <= 0.0 || bounds.is_empty() {
                return;
            }
            let scale = (bounds.size.width / size.width).max(bounds.size.height / size.height);
            let width = bounds.size.width / scale;
            let height = bounds.size.height / scale;
            let source = NSRect::new(
                NSPoint::new((size.width - width) / 2.0, (size.height - height) / 2.0),
                NSSize::new(width, height),
            );
            unsafe {
                image.drawInRect_fromRect_operation_fraction_respectFlipped_hints(
                    bounds, source, NSCompositingOperation::SourceOver, 1.0, true, None,
                );
            }
        }
    }
);

apple_view_props! {
    ImageView on NSImageView {
        pub editable: bool;
        pub image_alignment: NSImageAlignment;
        pub image_scaling: NSImageScaling;
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct ImageHandle(pub(super) CFRetained<CGImage>);

static PROP_IMAGE: Prop<ImageView, Retained<NSImageView>, ImageHandle> =
    Prop::new(|view, handle| {
        let mtm = MainThreadMarker::new().unwrap();
        let img = NSImage::initWithCGImage_size(mtm.alloc(), &handle.0, NSSize::ZERO);
        view.setImage(Some(&img));
    });

static PROP_ACCESSIBILITY_LABEL: Prop<ImageView, Retained<NSImageView>, Option<String>> =
    Prop::new(|view, text| {
        view.setAccessibilityLabel(
            text.map(|s| NSString::from_str(&s))
                .as_ref()
                .map(|s| s.as_ref()),
        );
    });

static PROP_FIT: Prop<ImageView, Retained<NSImageView>, ContentFit> = Prop::new(|view, fit| {
    if let Some(image) = view.downcast_ref::<AspectImageView>() {
        image.ivars().set(fit == ContentFit::Cover);
    }
    view.setImageScaling(match fit {
        ContentFit::Contain | ContentFit::Cover => NSImageScaling::ScaleProportionallyUpOrDown,
        ContentFit::Fill => NSImageScaling::ScaleAxesIndependently,
    });
    NSView::setNeedsDisplay(view, true);
});

impl crate::widgets::Image for ImageView {
    type NativeHandle = ImageHandle;

    fn vector<S: Into<String>>(
        _asset: impl Signal<Value = crate::widgets::VectorAsset> + 'static,
        desc: Option<impl Signal<Value = S> + 'static>,
    ) -> Self {
        NativeView::from_parts(
            |_| {
                let mtm = MainThreadMarker::new().expect("must be on main thread");
                let view = AspectImageView::alloc(mtm).set_ivars(Cell::new(false));
                let view: Retained<AspectImageView> = unsafe { msg_send![super(view), init] };
                view.into_super()
            },
            |view| view.into_super().into_super(),
            |_, _| {},
            Default::default(),
            &super::VIEW_REGISTRY_KEY,
        )
        .bind(
            PROP_ACCESSIBILITY_LABEL,
            desc.map_value(|s| s.map(|s| s.into())),
        )
    }

    fn content_fit(self, fit: impl Signal<Value = ContentFit> + 'static) -> Self {
        self.bind(PROP_FIT, fit)
    }

    fn tint(self, _color: impl Signal<Value = Option<crate::widgets::Color>> + 'static) -> Self {
        self
    }

    fn new<S: Into<String>>(
        image: impl Signal<Value = ImageHandle> + 'static,
        desc: Option<impl Signal<Value = S> + 'static>,
    ) -> Self {
        NativeView::from_parts(
            |_| {
                let mtm = MainThreadMarker::new().expect("must be on main thread");
                let view = AspectImageView::alloc(mtm).set_ivars(Cell::new(false));
                let view: Retained<AspectImageView> = unsafe { msg_send![super(view), init] };
                view.into_super()
            },
            |view| view.into_super().into_super(),
            |_, _| {},
            Default::default(),
            &super::VIEW_REGISTRY_KEY,
        )
        .bind(PROP_IMAGE, image)
        .bind(
            PROP_ACCESSIBILITY_LABEL,
            desc.map_value(|s| s.map(|s| s.into())),
        )
    }
}
