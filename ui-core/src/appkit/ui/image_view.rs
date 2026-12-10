use super::flex::invalidate_layout;
use crate::widgets::{COLOR_SCHEME, Color, ColorScheme, ContentFit, NativeView, VectorAsset};
use crate::{Prop, apple_view_props};
use objc2::rc::Retained;
use objc2::{AnyThread, DefinedClass, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::*;
use objc2_foundation::*;
use reactive_core::{Signal, SignalExt};
use std::cell::Cell;

pub type ImageView = NativeView<Retained<NSView>, Retained<NSImageView>>;

struct AspectImageViewIvars {
    cover: Cell<bool>,
    tinted: Cell<bool>,
}

define_class!(
    #[unsafe(super(NSImageView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = AspectImageViewIvars]
    #[name = "ReactiveAspectImageView"]
    struct AspectImageView;

    impl AspectImageView {
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, dirty: NSRect) {
            if !self.ivars().cover.get() {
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

/// An immutable `NSImage` handle (raster or native vector/SF Symbol).
/// Equality is pointer identity.
#[derive(Clone)]
pub struct ImageHandle(pub Retained<NSImage>);

// SAFETY: `ImageHandle` treats its `NSImage` as immutable once constructed, and
// AppKit's `NSImage` creation from `CGImage` / `NSData` is thread-safe.
unsafe impl Send for ImageHandle {}
unsafe impl Sync for ImageHandle {}

impl PartialEq for ImageHandle {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(&*self.0, &*other.0)
    }
}

impl Eq for ImageHandle {}

fn copy_ns_image(image: &NSImage) -> Retained<NSImage> {
    unsafe { msg_send![image, copy] }
}

fn load_vector_image(asset: VectorAsset, scheme: ColorScheme) -> Option<Retained<NSImage>> {
    // 1. Prefer compiled Assets.car in an `.app` bundle (auto-adapts to dark appearance).
    let name = NSString::from_str(asset.name);
    let image = NSImage::imageNamed(&name)
        .map(|shared| copy_ns_image(&shared))
        .or_else(|| {
            // 2. Unbundled `cargo run` fallback: embedded PDF representation from `svg2pdf`.
            let pdf_bytes = match scheme {
                ColorScheme::Dark => asset.dark_pdf_bytes.or(asset.light_pdf_bytes),
                ColorScheme::Light => asset.light_pdf_bytes,
            }?;
            let data = NSData::with_bytes(pdf_bytes);
            NSImage::initWithData(NSImage::alloc(), &data)
        })?;
    image.setSize(NSSize::new(asset.width as f64, asset.height as f64));
    Some(image)
}

fn new_image_view() -> Retained<NSImageView> {
    let mtm = MainThreadMarker::new().expect("must be on main thread");
    let view = AspectImageView::alloc(mtm).set_ivars(AspectImageViewIvars {
        cover: Cell::new(false),
        tinted: Cell::new(false),
    });
    let view: Retained<AspectImageView> = unsafe { msg_send![super(view), init] };
    view.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
    view.into_super()
}

fn apply_image(view: &NSImageView, image: Option<&NSImage>) {
    let tinted = view
        .downcast_ref::<AspectImageView>()
        .is_some_and(|v| v.ivars().tinted.get());
    if let Some(img) = image {
        let copy = copy_ns_image(img);
        copy.setTemplate(tinted);
        view.setImage(Some(&copy));
    } else {
        view.setImage(None);
    }
    invalidate_layout(view);
}

static PROP_IMAGE: Prop<ImageView, Retained<NSImageView>, ImageHandle> =
    Prop::new(|view, handle| {
        apply_image(view, Some(&handle.0));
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
        image.ivars().cover.set(fit == ContentFit::Cover);
    }
    view.setImageScaling(match fit {
        ContentFit::Contain | ContentFit::Cover => NSImageScaling::ScaleProportionallyUpOrDown,
        ContentFit::Fill => NSImageScaling::ScaleAxesIndependently,
    });
    NSView::setNeedsDisplay(view, true);
});

static PROP_TINT: Prop<ImageView, Retained<NSImageView>, Option<Color>> =
    Prop::new(|view, color| {
        let tinted = color.is_some();
        if let Some(aspect) = view.downcast_ref::<AspectImageView>() {
            aspect.ivars().tinted.set(tinted);
        }
        let ns_color = color.map(super::label::native_color);
        view.setContentTintColor(ns_color.as_deref());
        if let Some(img) = view.image() {
            let copy = copy_ns_image(&img);
            copy.setTemplate(tinted);
            view.setImage(Some(&copy));
        }
        NSView::setNeedsDisplay(view, true);
    });

impl crate::widgets::Image for ImageView {
    type NativeHandle = ImageHandle;

    fn vector<S: Into<String>>(
        asset: impl Signal<Value = VectorAsset> + 'static,
        desc: Option<impl Signal<Value = S> + 'static>,
    ) -> Self {
        NativeView::from_parts(
            |_| new_image_view(),
            |view| view.into_super().into_super(),
            |_, _| {},
            Default::default(),
            &super::VIEW_REGISTRY_KEY,
        )
        .bind_setup(move |view, ctx| {
            let color_scheme = ctx.use_context(&COLOR_SCHEME);
            ctx.create_effect(move |_, _| {
                let asset = asset.read();
                let scheme = color_scheme
                    .as_ref()
                    .map(Signal::read)
                    .unwrap_or(ColorScheme::Light);
                let img = load_vector_image(asset, scheme);
                apply_image(&view, img.as_deref());
            });
        })
        .bind(
            PROP_ACCESSIBILITY_LABEL,
            desc.map_value(|s| s.map(|s| s.into())),
        )
    }

    fn content_fit(self, fit: impl Signal<Value = ContentFit> + 'static) -> Self {
        self.bind(PROP_FIT, fit)
    }

    fn tint(self, color: impl Signal<Value = Option<Color>> + 'static) -> Self {
        self.bind(PROP_TINT, color)
    }

    fn new<S: Into<String>>(
        image: impl Signal<Value = ImageHandle> + 'static,
        desc: Option<impl Signal<Value = S> + 'static>,
    ) -> Self {
        NativeView::from_parts(
            |_| new_image_view(),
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
