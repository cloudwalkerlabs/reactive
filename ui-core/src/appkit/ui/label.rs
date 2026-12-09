use super::flex::invalidate_layout;
use crate::widgets::Color;
use crate::widgets::FontWeight;
use crate::widgets::{NativeView, TextAlignment};
use crate::{Prop, apple_view_props};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSFont, NSTextAlignment, NSTextField, NSView};
use objc2_foundation::NSString;
use reactive_core::{Signal, SignalExt};

pub type Label = NativeView<Retained<NSView>, Retained<NSTextField>>;

apple_view_props! {
    Label on NSTextField {
        alignment: NSTextAlignment;
    }
}

pub static PROP_STRINGVALUE: Prop<Label, Retained<NSTextField>, String> =
    Prop::new(|view, text| {
        view.setStringValue(&NSString::from_str(&text));
        invalidate_layout(view);
    });

pub static PROP_FONT_SIZE: Prop<Label, Retained<NSTextField>, f64> = Prop::new(|view, size| {
    let font = view
        .font()
        .and_then(|font| NSFont::fontWithDescriptor_size(&font.fontDescriptor(), size))
        .unwrap_or_else(|| NSFont::systemFontOfSize(size));
    view.setFont(Some(&font));
    invalidate_layout(view);
});

static PROP_COLOR: Prop<Label, Retained<NSTextField>, Color> = Prop::new(|view, color| {
    view.setTextColor(Some(&native_color(color)));
});

static PROP_MAX_LINES: Prop<Label, Retained<NSTextField>, Option<usize>> =
    Prop::new(|view, lines| {
        use objc2_app_kit::NSLineBreakMode;
        view.setMaximumNumberOfLines(
            lines.map_or(0, |lines| lines.clamp(1, isize::MAX as usize) as isize),
        );
        view.setLineBreakMode(if lines.is_some() {
            NSLineBreakMode::ByTruncatingTail
        } else {
            NSLineBreakMode::ByWordWrapping
        });
        invalidate_layout(view);
    });

static PROP_WEIGHT: Prop<Label, Retained<NSTextField>, FontWeight> = Prop::new(|view, weight| {
    use objc2_app_kit::{
        NSFontWeightBold, NSFontWeightMedium, NSFontWeightRegular, NSFontWeightSemibold,
    };
    let size = view
        .font()
        .map_or_else(NSFont::systemFontSize, |font| font.pointSize());
    let weight = unsafe {
        match weight {
            FontWeight::Regular => NSFontWeightRegular,
            FontWeight::Medium => NSFontWeightMedium,
            FontWeight::Semibold => NSFontWeightSemibold,
            FontWeight::Bold => NSFontWeightBold,
        }
    };
    view.setFont(Some(&NSFont::systemFontOfSize_weight(size, weight)));
    invalidate_layout(view);
});

impl crate::widgets::Label for Label {
    fn new(text: impl Signal<Value = String> + 'static) -> Self {
        NativeView::from_parts(
            move |_| {
                let mtm = MainThreadMarker::new().expect("must be on main thread");
                let label = NSTextField::wrappingLabelWithString(&NSString::new(), mtm);
                label.setSelectable(false);
                label
            },
            |n| n.into_super().into_super(),
            move |_, _| {},
            Default::default(),
            &super::VIEW_REGISTRY_KEY,
        )
        .bind(PROP_STRINGVALUE, text)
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
            alignment.map_value(|align| match align {
                TextAlignment::Leading => NSTextAlignment::Left,
                TextAlignment::Center => NSTextAlignment::Center,
                TextAlignment::Trailing => NSTextAlignment::Right,
            }),
        )
    }
}

pub(super) fn native_color(color: Color) -> Retained<objc2_app_kit::NSColor> {
    use objc2_app_kit::NSColor;
    match color {
        Color::Label => NSColor::labelColor(),
        Color::SecondaryLabel => NSColor::secondaryLabelColor(),
        Color::Background => NSColor::windowBackgroundColor(),
        Color::SecondaryBackground => NSColor::controlBackgroundColor(),
        Color::Accent => NSColor::controlAccentColor(),
        Color::Destructive => NSColor::systemRedColor(),
        Color::Separator => NSColor::separatorColor(),
        Color::Rgba { r, g, b, a } => NSColor::colorWithSRGBRed_green_blue_alpha(
            r.clamp(0.0, 1.0).into(),
            g.clamp(0.0, 1.0).into(),
            b.clamp(0.0, 1.0).into(),
            a.clamp(0.0, 1.0).into(),
        ),
    }
}
