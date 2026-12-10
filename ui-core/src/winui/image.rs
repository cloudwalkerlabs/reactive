use crate::Prop;
use crate::widgets::{self, ImageCodec, NativeView};
use naui_winui3::Microsoft::UI::Xaml::Automation::AutomationProperties;
use naui_winui3::Microsoft::UI::Xaml::Controls::Image as XamlImage;
use naui_winui3::Microsoft::UI::Xaml::Media::Imaging::BitmapImage;
use naui_winui3::Microsoft::UI::Xaml::Media::Stretch;
use reactive_core::Signal;
use std::error::Error;
use std::sync::Arc;
use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WinImage(Arc<[u8]>);

pub struct WinImageCodec;

impl ImageCodec for WinImageCodec {
    type NativeHandle = WinImage;

    fn decode_static(
        data: &'static [u8],
    ) -> Result<Self::NativeHandle, Box<dyn Error + Send + Sync>> {
        if data.is_empty() {
            return Err("image data is empty".into());
        }
        Ok(WinImage(Arc::from(data)))
    }

    fn decode_owned(data: Vec<u8>) -> Result<Self::NativeHandle, Box<dyn Error + Send + Sync>> {
        if data.is_empty() {
            return Err("image data is empty".into());
        }
        Ok(WinImage(Arc::from(data)))
    }
}

pub type Image = NativeView<super::NativeViewHandle, XamlImage>;

fn set_bitmap_bytes(image: &XamlImage, bytes: &[u8]) -> windows_core::Result<()> {
    let stream = InMemoryRandomAccessStream::new()?;
    let output = stream.GetOutputStreamAt(0)?;
    let writer = DataWriter::CreateDataWriter(&output)?;
    writer.WriteBytes(bytes)?;
    writer.StoreAsync()?.join()?;
    writer.FlushAsync()?.join()?;
    let _ = writer.DetachStream()?;
    stream.Seek(0)?;

    let bitmap = BitmapImage::new()?;
    bitmap.SetSource(&stream)?;
    image.SetSource(&bitmap)?;
    image.InvalidateMeasure()?;
    Ok(())
}

pub static PROP_SOURCE: Prop<Image, XamlImage, WinImage> = Prop::new(|image, data| {
    super::ignore_error(set_bitmap_bytes(image, &data.0));
});

pub static PROP_DESC: Prop<Image, XamlImage, String> = Prop::new(|image, desc| {
    super::ignore_error(AutomationProperties::SetName(image, &super::hstring(desc)));
});

static PROP_FIT: Prop<Image, XamlImage, widgets::ContentFit> = Prop::new(|view, fit| {
    use widgets::ContentFit;
    super::ignore_error(view.SetStretch(match fit {
        ContentFit::Contain => Stretch::Uniform,
        ContentFit::Cover => Stretch::UniformToFill,
        ContentFit::Fill => Stretch::Fill,
    }));
});

impl widgets::Image for Image {
    type NativeHandle = WinImage;

    fn vector<S: Into<String>>(
        _asset: impl Signal<Value = widgets::VectorAsset> + 'static,
        desc: Option<impl Signal<Value = S> + 'static>,
    ) -> Self {
        let view = NativeView::from_parts(
            |_| {
                let img = XamlImage::new().expect("failed to create WinUI Image");
                super::ignore_error(img.SetStretch(Stretch::Uniform));
                img
            },
            |img| super::to_element(&img),
            |_, _| {},
            Default::default(),
            &super::VIEW_REGISTRY_KEY,
        );

        if let Some(desc) = desc {
            view.bind(PROP_DESC, move || desc.read().into())
        } else {
            view
        }
    }

    fn content_fit(self, fit: impl Signal<Value = widgets::ContentFit> + 'static) -> Self {
        self.bind(PROP_FIT, fit)
    }

    fn tint(self, _color: impl Signal<Value = Option<widgets::Color>> + 'static) -> Self {
        self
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
            |_, _| {},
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
