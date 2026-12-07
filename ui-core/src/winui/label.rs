use crate::Prop;
use crate::widgets::{self, NativeView, TextAlignment};
use naui_winui3::Microsoft::UI::Xaml::Controls::TextBlock;
use naui_winui3::Microsoft::UI::Xaml::{TextAlignment as XamlTextAlignment, TextWrapping};
use reactive_core::{Signal, SignalExt};

pub type Label = NativeView<super::NativeViewHandle, TextBlock>;

pub static PROP_TEXT: Prop<Label, TextBlock, String> = Prop::new(|label, text| {
    super::ignore_error(label.SetText(&super::hstring(text)));
    super::ignore_error(label.InvalidateMeasure());
});

pub static PROP_FONT_SIZE: Prop<Label, TextBlock, f64> = Prop::new(|label, size| {
    super::ignore_error(label.SetFontSize(size));
    super::ignore_error(label.InvalidateMeasure());
});

pub static PROP_ALIGNMENT: Prop<Label, TextBlock, XamlTextAlignment> =
    Prop::new(|label, alignment| {
        super::ignore_error(label.SetTextAlignment(alignment));
    });

impl widgets::Label for Label {
    fn new(text: impl Signal<Value = String> + 'static) -> Self {
        NativeView::from_parts(
            |_| {
                let label = TextBlock::new().expect("failed to create WinUI TextBlock");
                super::ignore_error(label.SetTextWrapping(TextWrapping::Wrap));
                label
            },
            |label| super::to_element(&label),
            |_, _| {},
            Default::default(),
            &super::VIEW_REGISTRY_KEY,
        )
        .bind(PROP_TEXT, text)
    }

    fn font_size(self, size: impl Signal<Value = f64> + 'static) -> Self {
        self.bind(PROP_FONT_SIZE, size)
    }

    fn alignment(self, alignment: impl Signal<Value = TextAlignment> + 'static) -> Self {
        self.bind(
            PROP_ALIGNMENT,
            alignment.map_value(|alignment| match alignment {
                TextAlignment::Leading => XamlTextAlignment::Left,
                TextAlignment::Center => XamlTextAlignment::Center,
                TextAlignment::Trailing => XamlTextAlignment::Right,
            }),
        )
    }
}
