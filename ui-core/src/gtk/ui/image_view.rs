use crate::Prop;
use crate::widgets::{Image, NativeView};
use glib::object::Cast;
use gtk4::accessible::AccessibleExtManual;
use gtk4::gdk::Texture;
use gtk4::prelude::AccessibleExt;
use reactive_core::{Signal, SignalExt};

pub type ImageView = NativeView<gtk4::Widget, gtk4::Picture>;

#[derive(Clone, PartialEq, Eq)]
pub struct ImageHandle(pub(super) Texture);

pub static PROP_IMAGE: Prop<ImageView, gtk4::Picture, ImageHandle> =
    Prop::new(|picture, handle| {
        picture.set_paintable(Some(&handle.0));
    });

pub static PROP_ACCESSIBILITY_LABEL: Prop<ImageView, gtk4::Picture, Option<String>> =
    Prop::new(|picture, text| {
        picture.set_accessible_role(gtk4::AccessibleRole::Img);
        if let Some(text) = text {
            picture.update_property(&[gtk4::accessible::Property::Label(&text)]);
        }
    });

static PROP_FIT: Prop<ImageView, gtk4::Picture, crate::widgets::ContentFit> =
    Prop::new(|view, fit| {
        use crate::widgets::ContentFit;
        view.set_content_fit(match fit {
            ContentFit::Contain => gtk4::ContentFit::Contain,
            ContentFit::Cover => gtk4::ContentFit::Cover,
            ContentFit::Fill => gtk4::ContentFit::Fill,
        });
    });

impl Image for ImageView {
    type NativeHandle = ImageHandle;

    fn vector<S: Into<String>>(
        _asset: impl Signal<Value = crate::widgets::VectorAsset> + 'static,
        desc: Option<impl Signal<Value = S> + 'static>,
    ) -> Self {
        NativeView::from_parts(
            |_| {
                let picture = gtk4::Picture::new();
                picture.set_can_shrink(true);
                picture.set_content_fit(gtk4::ContentFit::ScaleDown);
                picture
            },
            |p| p.upcast(),
            |_, _| {},
            Default::default(),
            &super::VIEW_REGISTRY_KEY,
        )
        .bind(
            PROP_ACCESSIBILITY_LABEL,
            desc.map_value(|r| r.map(Into::into)),
        )
    }

    fn content_fit(self, fit: impl Signal<Value = crate::widgets::ContentFit> + 'static) -> Self {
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
                let picture = gtk4::Picture::new();
                picture.set_can_shrink(true);
                picture.set_content_fit(gtk4::ContentFit::ScaleDown);
                picture
            },
            |p| p.upcast(),
            |_, _| {},
            Default::default(),
            &super::VIEW_REGISTRY_KEY,
        )
        .bind(PROP_IMAGE, image)
        .bind(
            PROP_ACCESSIBILITY_LABEL,
            desc.map_value(|r| r.map(Into::into)),
        )
    }
}
