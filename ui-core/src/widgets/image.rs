use crate::widgets::{Color, WithModifier};
use reactive_core::{Component, Signal};

pub use resources::VectorAsset;

/// How a native image is drawn inside its allocated bounds.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ContentFit {
    Contain,
    Cover,
    Fill,
}

pub trait Image: Component + WithModifier + Sized + 'static {
    type NativeHandle;

    fn new<S: Into<String>>(
        image: impl Signal<Value = Self::NativeHandle> + 'static,
        desc: Option<impl Signal<Value = S> + 'static>,
    ) -> Self;

    /// Render a bundled native vector resource.
    fn vector<S: Into<String>>(
        asset: impl Signal<Value = VectorAsset> + 'static,
        desc: Option<impl Signal<Value = S> + 'static>,
    ) -> Self;

    fn content_fit(self, fit: impl Signal<Value = ContentFit> + 'static) -> Self;

    /// Optional template tint color (typically bound to a `Theme` color role).
    /// `None` renders the image's original colors.
    fn tint(self, color: impl Signal<Value = Option<Color>> + 'static) -> Self;
}

/// Rewrites monochrome SVG paint attributes (`fill`, `stroke`, `currentColor`)
/// to `hex_rgb` (e.g. `"#1c6be0"`) while preserving `none` and `transparent`.
/// Used on backends whose native SVG image source does not expose a separate
/// template tint property (WinUI 3).
#[cfg_attr(not(any(test, target_os = "windows")), allow(dead_code))]
pub(crate) fn tint_svg_xml(svg: &[u8], hex_rgb: &str) -> Vec<u8> {
    let Ok(text) = std::str::from_utf8(svg) else {
        return svg.to_vec();
    };

    // First replace case-insensitive `currentColor` occurrences.
    let mut working = replace_ascii_case_insensitive(text, "currentcolor", hex_rgb);

    // Rewrite explicit `fill="..."` / `stroke="..."` attributes unless `none`/`transparent`/`url(...)`.
    for attr in ["fill", "stroke"] {
        working = rewrite_paint_attribute(&working, attr, hex_rgb);
    }

    // Ensure the root `<svg ...>` element carries a default `fill="<hex_rgb>"`
    // so shapes without an explicit fill attribute (which default to black) also tint.
    working = ensure_root_svg_fill(&working, hex_rgb);

    working.into_bytes()
}

#[cfg_attr(not(any(test, target_os = "windows")), allow(dead_code))]
fn replace_ascii_case_insensitive(input: &str, needle_lower: &str, replacement: &str) -> String {
    let lower = input.to_ascii_lowercase();
    let mut out = String::with_capacity(input.len());
    let mut last = 0;
    for (idx, _) in lower.match_indices(needle_lower) {
        out.push_str(&input[last..idx]);
        out.push_str(replacement);
        last = idx + needle_lower.len();
    }
    out.push_str(&input[last..]);
    out
}

#[cfg_attr(not(any(test, target_os = "windows")), allow(dead_code))]
fn rewrite_paint_attribute(input: &str, attr: &str, hex_rgb: &str) -> String {
    let bytes = input.as_bytes();
    let attr_bytes = attr.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    let mut copied = 0;

    while i + attr_bytes.len() < bytes.len() {
        let prev_ok = i == 0 || bytes[i - 1].is_ascii_whitespace() || bytes[i - 1] == b'<';
        if prev_ok && bytes[i..i + attr_bytes.len()].eq_ignore_ascii_case(attr_bytes) {
            let mut j = i + attr_bytes.len();
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b'=' {
                j += 1;
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j < bytes.len() && (bytes[j] == b'"' || bytes[j] == b'\'') {
                    let quote = bytes[j];
                    let val_start = j + 1;
                    let mut val_end = val_start;
                    while val_end < bytes.len() && bytes[val_end] != quote {
                        val_end += 1;
                    }
                    if val_end < bytes.len() {
                        let val = input[val_start..val_end].trim();
                        let preserve = val.eq_ignore_ascii_case("none")
                            || val.eq_ignore_ascii_case("transparent")
                            || val.to_ascii_lowercase().starts_with("url(");
                        if !preserve {
                            out.push_str(&input[copied..val_start]);
                            out.push_str(hex_rgb);
                            copied = val_end;
                        }
                        i = val_end + 1;
                        continue;
                    }
                }
            }
        }
        i += 1;
    }

    out.push_str(&input[copied..]);
    out
}

#[cfg_attr(not(any(test, target_os = "windows")), allow(dead_code))]
fn ensure_root_svg_fill(input: &str, hex_rgb: &str) -> String {
    let lower = input.to_ascii_lowercase();
    let Some(start) = lower.find("<svg") else {
        return input.to_owned();
    };
    let Some(rel_end) = input[start..].find('>') else {
        return input.to_owned();
    };
    let end = start + rel_end;
    let tag = &lower[start..end];
    if tag.contains(" fill=") {
        return input.to_owned();
    }
    let mut out = String::with_capacity(input.len() + hex_rgb.len() + 10);
    out.push_str(&input[..start + 4]);
    out.push_str(" fill=\"");
    out.push_str(hex_rgb);
    out.push('"');
    out.push_str(&input[start + 4..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tint_svg_rewrites_fills_strokes_and_default_black_preserving_none() {
        let svg = br##"<svg viewBox="0 0 24 24"><path fill="#000" stroke="none" d="M0 0"/><circle stroke="currentColor" fill="none" r="4"/></svg>"##;
        let tinted = String::from_utf8(tint_svg_xml(svg, "#1c6be0")).unwrap();
        assert!(tinted.contains(r##"<svg fill="#1c6be0" viewBox="0 0 24 24">"##));
        assert!(tinted.contains(r##"fill="#1c6be0" stroke="none""##));
        assert!(tinted.contains(r##"stroke="#1c6be0" fill="none""##));
    }
}
