use reactive_core::ContextKey;

/// Writing and horizontal layout direction for the UI.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum LayoutDirection {
    #[default]
    Ltr,
    Rtl,
}

impl LayoutDirection {
    /// Infers a default layout direction from a BCP-47 or POSIX locale tag
    /// (e.g. `"ar-EG"`, `"he_IL.UTF-8"`, `"en-US"`).
    pub fn from_locale(locale: &str) -> Self {
        let lang = locale
            .split(['-', '_', '.'])
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        match lang.as_str() {
            "ar" | "he" | "iw" | "fa" | "ur" | "ps" | "sd" | "yi" | "dv" | "ug" | "ckb" | "ku" => {
                Self::Rtl
            }
            _ => Self::Ltr,
        }
    }
}

/// BCP-47 locale identifier provided by the host platform (e.g. `"en-US"`).
pub static LOCALE: ContextKey<String> = ContextKey::new();

/// Layout direction (`Ltr` or `Rtl`) provided by the host platform and
/// consumed by [`crate::widgets::Flex`] (Taffy).
pub static LAYOUT_DIRECTION: ContextKey<LayoutDirection> = ContextKey::new();

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn infers_rtl_from_locale_tags() {
        assert_eq!(LayoutDirection::from_locale("ar-EG"), LayoutDirection::Rtl);
        assert_eq!(
            LayoutDirection::from_locale("he_IL.UTF-8"),
            LayoutDirection::Rtl
        );
        assert_eq!(LayoutDirection::from_locale("fa"), LayoutDirection::Rtl);
        assert_eq!(LayoutDirection::from_locale("en-US"), LayoutDirection::Ltr);
        assert_eq!(LayoutDirection::from_locale("ja-JP"), LayoutDirection::Ltr);
    }
}
