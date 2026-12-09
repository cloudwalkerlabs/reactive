use crate::Prop;
use crate::widgets::Color;
use crate::widgets::FontWeight;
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

static PROP_COLOR: Prop<Label, TextBlock, Color> = Prop::new(|view, color| {
    if let Ok(brush) = color_brush(color) {
        super::ignore_error(view.SetForeground(&brush));
    }
});

static PROP_MAX_LINES: Prop<Label, TextBlock, Option<usize>> = Prop::new(|view, lines| {
    use naui_winui3::Microsoft::UI::Xaml::TextTrimming;
    super::ignore_error(
        view.SetMaxLines(lines.map_or(0, |lines| lines.clamp(1, i32::MAX as usize) as i32)),
    );
    super::ignore_error(view.SetTextTrimming(if lines.is_some() {
        TextTrimming::CharacterEllipsis
    } else {
        TextTrimming::None
    }));
    super::ignore_error(view.InvalidateMeasure());
});

static PROP_WEIGHT: Prop<Label, TextBlock, FontWeight> = Prop::new(|view, weight| {
    super::ignore_error(view.SetFontWeight(windows::UI::Text::FontWeight {
        Weight: weight as u16,
    }));
    super::ignore_error(view.InvalidateMeasure());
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
        .bind_theme_default("color", |view, ctx, theme| {
            PROP_COLOR.bind(ctx, view, move || theme.read().colors.text_primary);
        })
        .bind_theme_default("font_size", |view, ctx, theme| {
            PROP_FONT_SIZE
                .bind_if_changed(ctx, view, move || theme.read().typography.body.font_size);
        })
        .bind_theme_default("font_weight", |view, ctx, theme| {
            PROP_WEIGHT
                .bind_if_changed(ctx, view, move || theme.read().typography.body.font_weight);
        })
    }

    fn color(self, color: impl Signal<Value = Color> + 'static) -> Self {
        self.bind_keyed("color", move |view, ctx| {
            PROP_COLOR.bind(ctx, view, color);
        })
    }

    fn max_lines(self, lines: impl Signal<Value = Option<usize>> + 'static) -> Self {
        self.bind(PROP_MAX_LINES, lines)
    }

    fn font_weight(self, weight: impl Signal<Value = FontWeight> + 'static) -> Self {
        self.bind_keyed("font_weight", move |view, ctx| {
            PROP_WEIGHT.bind_if_changed(ctx, view, weight);
        })
    }

    fn font_size(self, size: impl Signal<Value = f64> + 'static) -> Self {
        self.bind_keyed("font_size", move |view, ctx| {
            PROP_FONT_SIZE.bind_if_changed(ctx, view, size);
        })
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

pub(super) fn color_brush(
    color: Color,
) -> windows_core::Result<naui_winui3::Microsoft::UI::Xaml::Media::Brush> {
    use naui_winui3::Microsoft::UI::Xaml::{Application, Media::SolidColorBrush};
    use windows::Foundation::PropertyValue;
    use windows_core::Interface;
    if let Some([r, g, b, a]) = color.rgba8() {
        let brush = SolidColorBrush::new()?;
        brush.SetColor(windows::UI::Color {
            A: a,
            R: r,
            G: g,
            B: b,
        })?;
        return brush.cast();
    }
    let key = match color {
        Color::Label => "TextFillColorPrimaryBrush",
        Color::SecondaryLabel => "TextFillColorSecondaryBrush",
        Color::Background => "ApplicationPageBackgroundThemeBrush",
        Color::SecondaryBackground => "CardBackgroundFillColorDefaultBrush",
        Color::Accent => "AccentFillColorDefaultBrush",
        Color::Destructive => "SystemFillColorCriticalBrush",
        Color::Separator => "DividerStrokeColorDefaultBrush",
        Color::Rgba { .. } => unreachable!("explicit color handled above"),
    };
    let key = PropertyValue::CreateString(&super::hstring(key))?;
    Application::Current()?.Resources()?.Lookup(&key)?.cast()
}
