use super::flex::invalidate_layout;
use crate::Prop;
use crate::widgets::{self, Color, ContentFit, ImageCodec, NativeView, VectorAsset};
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_foundation::{NSData, NSString};
use objc2_ui_kit::{
    NSObjectUIAccessibility, UIImage, UIImageRenderingMode, UIImageView, UIView, UIViewContentMode,
};
use reactive_core::{Signal, SignalExt};
use std::cell::{Cell, RefCell};
use std::error::Error;

pub type Image = NativeView<Retained<UIView>, Retained<UIImageView>>;

struct ReactiveImageViewIvars {
    original_image: RefCell<Option<Retained<UIImage>>>,
    tinted: Cell<bool>,
}

define_class!(
    #[unsafe(super(UIImageView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = ReactiveImageViewIvars]
    #[name = "ReactiveUIImageView"]
    struct ReactiveImageView;
);

fn new_image_view() -> Retained<UIImageView> {
    let mtm = MainThreadMarker::new().expect("must be on main thread");
    let view = ReactiveImageView::alloc(mtm).set_ivars(ReactiveImageViewIvars {
        original_image: RefCell::new(None),
        tinted: Cell::new(false),
    });
    let view: Retained<ReactiveImageView> = unsafe { msg_send![super(view), init] };
    view.setContentMode(UIViewContentMode::ScaleAspectFit);
    view.into_super()
}

fn sync_rendering_mode(view: &UIImageView) {
    let Some(reactive) = view.downcast_ref::<ReactiveImageView>() else {
        return;
    };
    let tinted = reactive.ivars().tinted.get();
    let mode = if tinted {
        UIImageRenderingMode::AlwaysTemplate
    } else {
        UIImageRenderingMode::AlwaysOriginal
    };
    let rendered = reactive
        .ivars()
        .original_image
        .borrow()
        .as_ref()
        .map(|img| img.imageWithRenderingMode(mode));
    view.setImage(rendered.as_deref());
}

fn set_original_image(view: &UIImageView, image: Option<Retained<UIImage>>) {
    if let Some(reactive) = view.downcast_ref::<ReactiveImageView>() {
        *reactive.ivars().original_image.borrow_mut() = image;
        sync_rendering_mode(view);
    } else {
        view.setImage(image.as_deref());
    }
    invalidate_layout(view);
}

/// A decoded `UIImage`. `UIImage` is immutable and thread-safe, so handles can
/// be decoded off the main thread. Equality is identity.
#[derive(Clone, Debug)]
pub struct ImageHandle(pub Retained<UIImage>);

impl PartialEq for ImageHandle {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(&*self.0, &*other.0)
    }
}

impl Eq for ImageHandle {}

pub static PROP_IMAGE: Prop<Image, Retained<UIImageView>, ImageHandle> =
    Prop::new(|view, handle| {
        set_original_image(view, Some(handle.0));
    });

pub static PROP_ACCESSIBILITY_LABEL: Prop<Image, Retained<UIImageView>, Option<String>> =
    Prop::new(|view, text| {
        let mtm = MainThreadMarker::new().expect("must be on main thread");
        let text = text.map(|s| NSString::from_str(&s));
        view.setIsAccessibilityElement(text.is_some(), mtm);
        view.setAccessibilityLabel(text.as_deref(), mtm);
    });

static PROP_FIT: Prop<Image, Retained<UIImageView>, ContentFit> = Prop::new(|view, fit| {
    view.setContentMode(match fit {
        ContentFit::Contain => UIViewContentMode::ScaleAspectFit,
        ContentFit::Cover => UIViewContentMode::ScaleAspectFill,
        ContentFit::Fill => UIViewContentMode::ScaleToFill,
    });
    view.setClipsToBounds(fit == ContentFit::Cover);
});

static PROP_TINT: Prop<Image, Retained<UIImageView>, Option<Color>> = Prop::new(|view, color| {
    let tinted = color.is_some();
    if let Some(reactive) = view.downcast_ref::<ReactiveImageView>() {
        reactive.ivars().tinted.set(tinted);
    }
    let ui_color = color.map(super::label::native_color);
    unsafe { view.setTintColor(ui_color.as_deref()) };
    sync_rendering_mode(view);
});

impl widgets::Image for Image {
    type NativeHandle = ImageHandle;

    fn vector<S: Into<String>>(
        asset: impl Signal<Value = VectorAsset> + 'static,
        desc: Option<impl Signal<Value = S> + 'static>,
    ) -> Self {
        NativeView::from_parts(
            |_| new_image_view(),
            |view| view.into_super(),
            |_, _| {},
            Default::default(),
            &super::VIEW_REGISTRY_KEY,
        )
        .bind_setup(move |view, ctx| {
            ctx.create_effect(move |_, _| {
                let asset = asset.read();
                let name = NSString::from_str(asset.name);
                let img = UIImage::imageNamed(&name);
                set_original_image(&view, img);
            });
        })
        .bind(
            PROP_ACCESSIBILITY_LABEL,
            desc.map_value(|s| s.map(Into::into)),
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
            |view| view.into_super(),
            |_, _| {},
            Default::default(),
            &super::VIEW_REGISTRY_KEY,
        )
        .bind(PROP_IMAGE, image)
        .bind(
            PROP_ACCESSIBILITY_LABEL,
            desc.map_value(|s| s.map(Into::into)),
        )
    }
}

/// Decodes images with `UIImage(data:)`. Safe to call from any thread.
pub struct UIImageCodec;

impl UIImageCodec {
    fn decode(data: Retained<NSData>) -> Result<ImageHandle, Box<dyn Error + Send + Sync>> {
        UIImage::imageWithData(&data)
            .map(ImageHandle)
            .ok_or_else(|| "UIImage could not decode the image".into())
    }
}

impl ImageCodec for UIImageCodec {
    type NativeHandle = ImageHandle;

    fn decode_static(data: &'static [u8]) -> Result<ImageHandle, Box<dyn Error + Send + Sync>> {
        Self::decode(NSData::with_bytes(data))
    }

    fn decode_owned(data: Vec<u8>) -> Result<ImageHandle, Box<dyn Error + Send + Sync>> {
        Self::decode(NSData::from_vec(data))
    }
}
