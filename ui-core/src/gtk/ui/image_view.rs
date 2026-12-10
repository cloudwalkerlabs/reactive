use crate::Prop;
use crate::widgets::{
    COLOR_SCHEME, Color, ColorScheme, ContentFit, Image, NativeView, VectorAsset,
};
use glib::object::Cast;
use glib::subclass::prelude::*;
use glib::translate::ToGlibPtr;
use gtk4::accessible::AccessibleExtManual;
use gtk4::gdk::{self, Texture};
use gtk4::graphene;
use gtk4::prelude::{AccessibleExt, PaintableExt, SnapshotExt};
use gtk4::subclass::prelude::PaintableImpl;
use reactive_core::{Signal, SignalExt};
use std::cell::RefCell;

pub type ImageView = NativeView<gtk4::Widget, gtk4::Picture>;

#[derive(Clone, PartialEq, Eq)]
pub struct ImageHandle(pub(super) Texture);

// ---- librsvg minimal C ABI --------------------------------------------------

#[repr(C)]
struct RsvgRectangle {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

unsafe extern "C" {
    fn rsvg_handle_new_from_data(
        data: *const u8,
        data_len: usize,
        error: *mut *mut glib::ffi::GError,
    ) -> *mut glib::gobject_ffi::GObject;

    fn rsvg_handle_render_document(
        handle: *mut glib::gobject_ffi::GObject,
        cr: *mut gtk4::cairo::ffi::cairo_t,
        viewport: *const RsvgRectangle,
        error: *mut *mut glib::ffi::GError,
    ) -> glib::ffi::gboolean;
}

struct RsvgHandle(*mut glib::gobject_ffi::GObject);

impl RsvgHandle {
    fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let mut error: *mut glib::ffi::GError = std::ptr::null_mut();
        let ptr = unsafe { rsvg_handle_new_from_data(bytes.as_ptr(), bytes.len(), &mut error) };
        if !error.is_null() {
            unsafe { glib::ffi::g_error_free(error) };
        }
        if ptr.is_null() { None } else { Some(Self(ptr)) }
    }

    fn render(&self, cr: &gtk4::cairo::Context, width: f64, height: f64) {
        let viewport = RsvgRectangle {
            x: 0.0,
            y: 0.0,
            width,
            height,
        };
        let mut error: *mut glib::ffi::GError = std::ptr::null_mut();
        unsafe {
            let _ = rsvg_handle_render_document(self.0, cr.to_glib_none().0, &viewport, &mut error);
            if !error.is_null() {
                glib::ffi::g_error_free(error);
            }
        }
    }
}

impl Drop for RsvgHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { glib::gobject_ffi::g_object_unref(self.0) };
        }
    }
}

// ---- VectorPaintable (gdk::Paintable subclass) ------------------------------

mod imp {
    use super::*;

    #[derive(Default)]
    pub(super) struct VectorPaintableState {
        pub(super) handle: Option<RsvgHandle>,
        pub(super) width: f32,
        pub(super) height: f32,
        pub(super) tint: Option<gdk::RGBA>,
    }

    #[derive(Default)]
    pub struct VectorPaintable {
        pub(super) state: RefCell<VectorPaintableState>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for VectorPaintable {
        const NAME: &'static str = "ReactiveVectorPaintable";
        type Type = super::VectorPaintable;
        type Interfaces = (gdk::Paintable,);
    }

    impl ObjectImpl for VectorPaintable {}

    impl PaintableImpl for VectorPaintable {
        fn intrinsic_width(&self) -> i32 {
            self.state.borrow().width.round().max(0.0) as i32
        }

        fn intrinsic_height(&self) -> i32 {
            self.state.borrow().height.round().max(0.0) as i32
        }

        fn intrinsic_aspect_ratio(&self) -> f64 {
            let st = self.state.borrow();
            if st.height > 0.0 {
                (st.width / st.height) as f64
            } else {
                0.0
            }
        }

        fn snapshot(&self, snapshot: &gdk::Snapshot, width: f64, height: f64) {
            if width <= 0.0 || height <= 0.0 {
                return;
            }
            let st = self.state.borrow();
            let Some(ref handle) = st.handle else {
                return;
            };
            let rect = graphene::Rect::new(0.0, 0.0, width as f32, height as f32);
            if let Some(rgba) = st.tint {
                // Template tint: replace RGB channels with tint color while scaling alpha.
                let matrix = graphene::Matrix::from_float([
                    0.0,
                    0.0,
                    0.0,
                    0.0, //
                    0.0,
                    0.0,
                    0.0,
                    0.0, //
                    0.0,
                    0.0,
                    0.0,
                    0.0, //
                    0.0,
                    0.0,
                    0.0,
                    rgba.alpha(),
                ]);
                let offset = graphene::Vec4::new(rgba.red(), rgba.green(), rgba.blue(), 0.0);
                snapshot.push_color_matrix(&matrix, &offset);
                let cr = snapshot.append_cairo(&rect);
                handle.render(&cr, width, height);
                snapshot.pop();
            } else {
                let cr = snapshot.append_cairo(&rect);
                handle.render(&cr, width, height);
            }
        }
    }
}

glib::wrapper! {
    pub struct VectorPaintable(ObjectSubclass<imp::VectorPaintable>)
        @implements gdk::Paintable;
}

impl VectorPaintable {
    fn new() -> Self {
        glib::Object::new()
    }

    fn set_asset(&self, asset: VectorAsset, scheme: ColorScheme) {
        let bytes = match scheme {
            ColorScheme::Dark => asset.dark_bytes.or(asset.light_bytes),
            ColorScheme::Light => asset.light_bytes,
        };
        let handle = bytes.and_then(RsvgHandle::from_bytes);
        {
            let mut st = self.imp().state.borrow_mut();
            st.handle = handle;
            st.width = asset.width;
            st.height = asset.height;
        }
        self.invalidate_size();
        self.invalidate_contents();
    }

    fn set_tint(&self, tint: Option<gdk::RGBA>) {
        self.imp().state.borrow_mut().tint = tint;
        self.invalidate_contents();
    }
}

fn resolve_rgba(color: Color, scheme: ColorScheme) -> gdk::RGBA {
    match color {
        Color::Rgba { r, g, b, a } => gdk::RGBA::new(r, g, b, a),
        Color::Label => match scheme {
            ColorScheme::Dark => gdk::RGBA::new(0.95, 0.96, 0.98, 1.0),
            ColorScheme::Light => gdk::RGBA::new(0.12, 0.14, 0.18, 1.0),
        },
        Color::SecondaryLabel => match scheme {
            ColorScheme::Dark => gdk::RGBA::new(0.68, 0.72, 0.78, 1.0),
            ColorScheme::Light => gdk::RGBA::new(0.40, 0.44, 0.50, 1.0),
        },
        Color::Background => match scheme {
            ColorScheme::Dark => gdk::RGBA::new(0.11, 0.11, 0.12, 1.0),
            ColorScheme::Light => gdk::RGBA::new(0.98, 0.98, 0.98, 1.0),
        },
        Color::SecondaryBackground => match scheme {
            ColorScheme::Dark => gdk::RGBA::new(0.17, 0.17, 0.18, 1.0),
            ColorScheme::Light => gdk::RGBA::new(0.93, 0.93, 0.94, 1.0),
        },
        Color::Accent => gdk::RGBA::new(0.21, 0.52, 0.89, 1.0),
        Color::Destructive => gdk::RGBA::new(0.88, 0.11, 0.14, 1.0),
        Color::Separator => match scheme {
            ColorScheme::Dark => gdk::RGBA::new(1.0, 1.0, 1.0, 0.15),
            ColorScheme::Light => gdk::RGBA::new(0.0, 0.0, 0.0, 0.15),
        },
    }
}

// ---- Picture props & Image trait --------------------------------------------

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

static PROP_FIT: Prop<ImageView, gtk4::Picture, ContentFit> = Prop::new(|view, fit| {
    view.set_content_fit(match fit {
        ContentFit::Contain => gtk4::ContentFit::Contain,
        ContentFit::Cover => gtk4::ContentFit::Cover,
        ContentFit::Fill => gtk4::ContentFit::Fill,
    });
});

impl Image for ImageView {
    type NativeHandle = ImageHandle;

    fn vector<S: Into<String>>(
        asset: impl Signal<Value = VectorAsset> + 'static,
        desc: Option<impl Signal<Value = S> + 'static>,
    ) -> Self {
        NativeView::from_parts(
            |_| {
                let picture = gtk4::Picture::new();
                picture.set_can_shrink(true);
                picture.set_content_fit(gtk4::ContentFit::Contain);
                let paintable = VectorPaintable::new();
                picture.set_paintable(Some(&paintable));
                picture
            },
            |p| p.upcast(),
            |_, _| {},
            Default::default(),
            &super::VIEW_REGISTRY_KEY,
        )
        .bind_setup(move |picture, ctx| {
            let color_scheme = ctx.use_context(&COLOR_SCHEME);
            ctx.create_effect(move |_, _| {
                let asset = asset.read();
                let scheme = color_scheme
                    .as_ref()
                    .map(Signal::read)
                    .unwrap_or(ColorScheme::Light);
                if let Some(paintable) = picture
                    .paintable()
                    .and_then(|p| p.downcast::<VectorPaintable>().ok())
                {
                    paintable.set_asset(asset, scheme);
                }
            });
        })
        .bind(
            PROP_ACCESSIBILITY_LABEL,
            desc.map_value(|r| r.map(Into::into)),
        )
    }

    fn content_fit(self, fit: impl Signal<Value = ContentFit> + 'static) -> Self {
        self.bind(PROP_FIT, fit)
    }

    fn tint(self, color: impl Signal<Value = Option<Color>> + 'static) -> Self {
        self.bind_setup(move |picture, ctx| {
            let color_scheme = ctx.use_context(&COLOR_SCHEME);
            ctx.create_effect(move |_, _| {
                let scheme = color_scheme
                    .as_ref()
                    .map(Signal::read)
                    .unwrap_or(ColorScheme::Light);
                let rgba = color.read().map(|c| resolve_rgba(c, scheme));
                if let Some(paintable) = picture
                    .paintable()
                    .and_then(|p| p.downcast::<VectorPaintable>().ok())
                {
                    paintable.set_tint(rgba);
                }
            });
        })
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
