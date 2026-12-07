use super::Color;
use reactive_core::Signal;

/// Paint applied to the native container without changing its layout.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfaceStyle {
    pub background: Option<Color>,
    pub corner_radius: f32,
    pub border: Option<(f32, Color)>,
    pub opacity: f32,
}

impl Default for SurfaceStyle {
    fn default() -> Self {
        Self {
            background: None,
            corner_radius: 0.0,
            border: None,
            opacity: 1.0,
        }
    }
}

pub(crate) type SurfaceSignal = Box<dyn Signal<Value = SurfaceStyle>>;

impl SurfaceStyle {
    #[cfg_attr(
        not(any(
            feature = "android",
            feature = "appkit",
            feature = "gtk",
            feature = "uikit",
            feature = "winui"
        )),
        allow(dead_code)
    )]
    pub(crate) fn normalized(self) -> Self {
        let nonnegative = |value: f32| {
            if value.is_finite() {
                value.max(0.0)
            } else {
                0.0
            }
        };
        Self {
            corner_radius: nonnegative(self.corner_radius),
            border: self
                .border
                .map(|(width, color)| (nonnegative(width), color))
                .filter(|(width, _)| *width > 0.0),
            opacity: if self.opacity.is_finite() {
                self.opacity.clamp(0.0, 1.0)
            } else {
                1.0
            },
            ..self
        }
    }
}
