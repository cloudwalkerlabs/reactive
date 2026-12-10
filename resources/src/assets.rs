use crate::qualifier::{QualifierSet, ResourceContext, best_match};
use std::borrow::Cow;

/// Descriptor for a bundled native vector asset generated from an `.svg` file.
///
/// On Android and iOS, the native build pipeline compiles the SVG into
/// platform-native vector resources (`VectorDrawable` / `Assets.car`) and
/// `light_bytes` / `dark_bytes` are `None` so raw SVG bytes are not duplicated
/// in mobile binaries. On desktop backends (GTK, WinUI, and unbundled macOS),
/// the embedded bytes are used directly.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VectorAsset {
    /// Canonical native resource identifier (e.g. `"reactive_icons_settings"`).
    /// Matches Android `[a-z0-9_]` rules and Apple `.imageset` names.
    pub name: &'static str,
    /// Intrinsic logical width parsed from the SVG `viewBox` (or `width`).
    pub width: f32,
    /// Intrinsic logical height parsed from the SVG `viewBox` (or `height`).
    pub height: f32,
    /// Embedded SVG payload on targets that load vectors from bytes (WinUI, GTK).
    /// `None` on Android and iOS.
    pub light_bytes: Option<&'static [u8]>,
    /// Optional dark-mode (`night/`) SVG payload on byte-backed targets.
    pub dark_bytes: Option<&'static [u8]>,
    /// Embedded PDF payload on macOS for unbundled `cargo run` fallback when
    /// `NSImage::imageNamed:` cannot find an `Assets.car` bundle resource.
    pub light_pdf_bytes: Option<&'static [u8]>,
    /// Optional dark-mode (`night/`) PDF payload on macOS.
    pub dark_pdf_bytes: Option<&'static [u8]>,
}

#[cfg(feature = "reactive")]
impl reactive_core::Signal for VectorAsset {
    type Value = VectorAsset;

    fn read(&self) -> Self::Value {
        *self
    }
}

/// Embedded binary data for a static asset.
#[derive(Copy, Clone)]
pub enum BinaryData {
    /// An image asset with known dimensions.
    Image {
        data: &'static [u8],
        width: u32,
        height: u32,
    },
    /// A binary asset with no additional metadata.
    Unknown(&'static [u8]),
}

impl BinaryData {
    pub fn data(&self) -> &'static [u8] {
        match self {
            BinaryData::Image { data, .. } => data,
            BinaryData::Unknown(data) => data,
        }
    }
}

/// One variant of a resource — a qualifier set paired with a value of type `T`.
pub struct AssetVariant<T> {
    pub qualifiers: QualifierSet,
    pub value: T,
}

// Manual Clone so the impl doesn't require T: Clone in the derive bound.
impl<T: Clone> Clone for AssetVariant<T> {
    fn clone(&self) -> Self {
        AssetVariant {
            qualifiers: self.qualifiers,
            value: self.value.clone(),
        }
    }
}

/// A resource descriptor with a guaranteed default variant.
///
/// `other_variants` uses `Cow<'static, [...]>` so static descriptors can use
/// a borrowed slice while runtime descriptors can use an owned `Vec`.
///
/// ## Usage
///
/// ```ignore
/// // Static (generated):
/// let data: BinaryData = ctx.asset(&assets::icons::CLOSE);
///
/// // Runtime:
/// let desc = AssetDescriptor {
///     default_variant: AssetVariant { qualifiers: QualifierSet::default(), value: my_data },
///     other_variants: Cow::Owned(vec![...]),
/// };
/// ```
pub struct AssetDescriptor<T: Clone + 'static> {
    pub default_variant: AssetVariant<T>,
    pub other_variants: Cow<'static, [AssetVariant<T>]>,
}

impl ResourceContext {
    /// Return the best-matching value for this context, falling back to
    /// `default_variant` if no variant scores.
    pub fn asset<'a, T: Clone + 'static>(&self, desc: &'a AssetDescriptor<T>) -> &'a T {
        let candidates = std::iter::once(&desc.default_variant)
            .chain(desc.other_variants.iter())
            .map(|v| (v.qualifiers, &v.value));
        best_match(candidates, self).unwrap_or(&desc.default_variant.value)
    }
}
