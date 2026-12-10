use crate::Prop;
use crate::widgets::{
    self, COLOR_SCHEME, Color, ColorScheme, ContentFit, ImageCodec, NativeView, VectorAsset,
    tint_svg_xml,
};
use naui_winui3::Microsoft::UI::Xaml::Automation::AutomationProperties;
use naui_winui3::Microsoft::UI::Xaml::Controls::Image as XamlImage;
use naui_winui3::Microsoft::UI::Xaml::Media::Imaging::{BitmapImage, SvgImageSource};
use naui_winui3::Microsoft::UI::Xaml::Media::Stretch;
use reactive_core::Signal;
use std::cell::RefCell;
use std::collections::HashMap;
use std::error::Error;
use std::sync::Arc;
use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream};
use windows_core::Interface;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WinImage {
    Raster(Arc<[u8]>),
    Svg(Arc<[u8]>),
}

pub struct WinImageCodec;

impl ImageCodec for WinImageCodec {
    type NativeHandle = WinImage;

    fn decode_static(
        data: &'static [u8],
    ) -> Result<Self::NativeHandle, Box<dyn Error + Send + Sync>> {
        if data.is_empty() {
            return Err("image data is empty".into());
        }
        Ok(WinImage::Raster(Arc::from(data)))
    }

    fn decode_owned(data: Vec<u8>) -> Result<Self::NativeHandle, Box<dyn Error + Send + Sync>> {
        if data.is_empty() {
            return Err("image data is empty".into());
        }
        Ok(WinImage::Raster(Arc::from(data)))
    }
}

pub type Image = NativeView<super::NativeViewHandle, XamlImage>;

#[derive(Default)]
struct VectorViewState {
    asset: Option<VectorAsset>,
    tint: Option<Color>,
    scheme: ColorScheme,
}

thread_local! {
    static VECTOR_STATES: RefCell<HashMap<usize, VectorViewState>> = RefCell::new(HashMap::new());
}

fn view_key(image: &XamlImage) -> usize {
    image.as_raw() as usize
}

fn write_stream(bytes: &[u8]) -> windows_core::Result<InMemoryRandomAccessStream> {
    let stream = InMemoryRandomAccessStream::new()?;
    let output = stream.GetOutputStreamAt(0)?;
    let writer = DataWriter::CreateDataWriter(&output)?;
    writer.WriteBytes(bytes)?;
    writer.StoreAsync()?.join()?;
    writer.FlushAsync()?.join()?;
    let _ = writer.DetachStream()?;
    stream.Seek(0)?;
    Ok(stream)
}

fn set_bitmap_bytes(image: &XamlImage, bytes: &[u8]) -> windows_core::Result<()> {
    let stream = write_stream(bytes)?;
    let bitmap = BitmapImage::new()?;
    bitmap.SetSource(&stream)?;
    image.SetSource(&bitmap)?;
    image.InvalidateMeasure()?;
    Ok(())
}

fn set_svg_bytes(image: &XamlImage, bytes: &[u8]) -> windows_core::Result<()> {
    let stream = write_stream(bytes)?;
    let svg = SvgImageSource::new()?;
    // Attach the source before/alongside async load so WinUI updates the image
    // when decoding finishes on the UI thread without deadlocking.
    let _op = svg.SetSourceAsync(&stream)?;
    image.SetSource(&svg)?;
    image.InvalidateMeasure()?;
    Ok(())
}

fn resolve_tint_hex_and_alpha(color: Color, scheme: ColorScheme) -> (String, f64) {
    let (r, g, b, a) = match color {
        Color::Rgba { r, g, b, a } => (r, g, b, a),
        Color::Label => match scheme {
            ColorScheme::Dark => (0.95, 0.96, 0.98, 1.0),
            ColorScheme::Light => (0.12, 0.14, 0.18, 1.0),
        },
        Color::SecondaryLabel => match scheme {
            ColorScheme::Dark => (0.68, 0.72, 0.78, 1.0),
            ColorScheme::Light => (0.40, 0.44, 0.50, 1.0),
        },
        Color::Background => match scheme {
            ColorScheme::Dark => (0.12, 0.12, 0.12, 1.0),
            ColorScheme::Light => (0.98, 0.98, 0.98, 1.0),
        },
        Color::SecondaryBackground => match scheme {
            ColorScheme::Dark => (0.18, 0.18, 0.18, 1.0),
            ColorScheme::Light => (0.94, 0.94, 0.94, 1.0),
        },
        Color::Accent => (0.0, 0.47, 0.84, 1.0),
        Color::Destructive => (0.77, 0.17, 0.11, 1.0),
        Color::Separator => match scheme {
            ColorScheme::Dark => (1.0, 1.0, 1.0, 0.15),
            ColorScheme::Light => (0.0, 0.0, 0.0, 0.15),
        },
    };
    let rb = (r.clamp(0.0, 1.0) * 255.0).round() as u8;
    let gb = (g.clamp(0.0, 1.0) * 255.0).round() as u8;
    let bb = (b.clamp(0.0, 1.0) * 255.0).round() as u8;
    (
        format!("#{rb:02x}{gb:02x}{bb:02x}"),
        a.clamp(0.0, 1.0) as f64,
    )
}

fn sync_vector_view(image: &XamlImage) {
    let snapshot = VECTOR_STATES.with(|map| {
        let map = map.borrow();
        let st = map.get(&view_key(image))?;
        Some((st.asset?, st.tint, st.scheme))
    });
    let Some((asset, tint, scheme)) = snapshot else {
        return;
    };
    let raw_svg = match scheme {
        ColorScheme::Dark => asset.dark_bytes.or(asset.light_bytes),
        ColorScheme::Light => asset.light_bytes,
    };
    let Some(raw_svg) = raw_svg else {
        return;
    };
    let (bytes, opacity) = match tint {
        Some(color) => {
            let (hex, alpha) = resolve_tint_hex_and_alpha(color, scheme);
            (tint_svg_xml(raw_svg, &hex), alpha)
        }
        None => (raw_svg.to_vec(), 1.0),
    };
    super::ignore_error(image.SetOpacity(opacity));
    super::ignore_error(set_svg_bytes(image, &bytes));
}

pub static PROP_SOURCE: Prop<Image, XamlImage, WinImage> = Prop::new(|image, data| match data {
    WinImage::Raster(bytes) => super::ignore_error(set_bitmap_bytes(image, &bytes)),
    WinImage::Svg(bytes) => super::ignore_error(set_svg_bytes(image, &bytes)),
});

pub static PROP_DESC: Prop<Image, XamlImage, String> = Prop::new(|image, desc| {
    super::ignore_error(AutomationProperties::SetName(image, &super::hstring(desc)));
});

static PROP_FIT: Prop<Image, XamlImage, ContentFit> = Prop::new(|view, fit| {
    super::ignore_error(view.SetStretch(match fit {
        ContentFit::Contain => Stretch::Uniform,
        ContentFit::Cover => Stretch::UniformToFill,
        ContentFit::Fill => Stretch::Fill,
    }));
});

impl widgets::Image for Image {
    type NativeHandle = WinImage;

    fn vector<S: Into<String>>(
        asset: impl Signal<Value = VectorAsset> + 'static,
        desc: Option<impl Signal<Value = S> + 'static>,
    ) -> Self {
        let view = NativeView::from_parts(
            |_| {
                let img = XamlImage::new().expect("failed to create WinUI Image");
                super::ignore_error(img.SetStretch(Stretch::Uniform));
                img
            },
            |img| super::to_element(&img),
            |img, _| {
                VECTOR_STATES.with(|map| {
                    map.borrow_mut().remove(&view_key(img));
                });
            },
            Default::default(),
            &super::VIEW_REGISTRY_KEY,
        )
        .bind_setup(move |img, ctx| {
            let color_scheme = ctx.use_context(&COLOR_SCHEME);
            ctx.create_effect(move |_, _| {
                let asset = asset.read();
                let scheme = color_scheme
                    .as_ref()
                    .map(Signal::read)
                    .unwrap_or(ColorScheme::Light);
                VECTOR_STATES.with(|map| {
                    let mut map = map.borrow_mut();
                    let st = map.entry(view_key(&img)).or_default();
                    st.asset = Some(asset);
                    st.scheme = scheme;
                });
                sync_vector_view(&img);
            });
        });

        if let Some(desc) = desc {
            view.bind(PROP_DESC, move || desc.read().into())
        } else {
            view
        }
    }

    fn content_fit(self, fit: impl Signal<Value = ContentFit> + 'static) -> Self {
        self.bind(PROP_FIT, fit)
    }

    fn tint(self, color: impl Signal<Value = Option<Color>> + 'static) -> Self {
        self.bind_setup(move |img, ctx| {
            let color_scheme = ctx.use_context(&COLOR_SCHEME);
            ctx.create_effect(move |_, _| {
                let tint = color.read();
                let scheme = color_scheme
                    .as_ref()
                    .map(Signal::read)
                    .unwrap_or(ColorScheme::Light);
                VECTOR_STATES.with(|map| {
                    let mut map = map.borrow_mut();
                    let st = map.entry(view_key(&img)).or_default();
                    st.tint = tint;
                    st.scheme = scheme;
                });
                sync_vector_view(&img);
            });
        })
    }

    fn new<S: Into<String>>(
        image: impl Signal<Value = Self::NativeHandle> + 'static,
        desc: Option<impl Signal<Value = S> + 'static>,
    ) -> Self {
        let view = NativeView::from_parts(
            |_| {
                let img = XamlImage::new().expect("failed to create WinUI Image");
                super::ignore_error(img.SetStretch(Stretch::Uniform));
                img
            },
            |img| super::to_element(&img),
            |img, _| {
                VECTOR_STATES.with(|map| {
                    map.borrow_mut().remove(&view_key(img));
                });
            },
            Default::default(),
            &super::VIEW_REGISTRY_KEY,
        )
        .bind(PROP_SOURCE, image);

        if let Some(desc) = desc {
            view.bind(PROP_DESC, move || desc.read().into())
        } else {
            view
        }
    }
}
