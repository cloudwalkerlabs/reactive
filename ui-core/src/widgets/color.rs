/// A platform semantic color or an explicit sRGB color. Explicit channels
/// are normalized to the inclusive range 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Color {
    Label,
    SecondaryLabel,
    Background,
    SecondaryBackground,
    Accent,
    Destructive,
    Separator,
    Rgba { r: f32, g: f32, b: f32, a: f32 },
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ColorScheme {
    #[default]
    Light,
    Dark,
}

/// Effective light or dark appearance of the enclosing native host.
pub static COLOR_SCHEME: reactive_core::ContextKey<ColorScheme> = reactive_core::ContextKey::new();

impl Color {
    pub const fn rgba(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self::Rgba { r, g, b, a }
    }

    /// Explicit sRGB channels, as 8-bit values.
    pub fn rgba8(self) -> Option<[u8; 4]> {
        match self {
            Self::Rgba { r, g, b, a } => {
                Some([r, g, b, a].map(|value| (value.clamp(0.0, 1.0) * 255.0).round() as u8))
            }
            _ => None,
        }
    }
}
