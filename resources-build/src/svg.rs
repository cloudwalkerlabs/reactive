use std::collections::BTreeSet;
use std::io;
use std::path::Path;

/// Unsupported SVG elements in Android's `VectorDrawable` (`Svg2Vector`).
const ANDROID_UNSUPPORTED_ELEMENTS: &[&str] = &["filter", "mask", "text", "foreignobject", "image"];

/// Strip `<!-- ... -->` XML comments so tag/attribute scanning ignores commented markup.
fn strip_xml_comments(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find("<!--") {
        out.push_str(&rest[..start]);
        rest = &rest[start + 4..];
        if let Some(end) = rest.find("-->") {
            rest = &rest[end + 3..];
        } else {
            return out;
        }
    }
    out.push_str(rest);
    out
}

/// Extract the attribute slice inside the root `<svg ...>` start tag.
fn find_svg_open_tag(xml: &str) -> Option<&str> {
    let bytes = xml.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            let after = &xml[i + 1..];
            if after.len() >= 3
                && after[..3].eq_ignore_ascii_case("svg")
                && after
                    .as_bytes()
                    .get(3)
                    .is_some_and(|b| b.is_ascii_whitespace() || *b == b'>' || *b == b'/')
            {
                // Scan to the closing `>` respecting quoted attribute values.
                let mut j = i + 4;
                let mut quote: Option<u8> = None;
                while j < bytes.len() {
                    let b = bytes[j];
                    if let Some(q) = quote {
                        if b == q {
                            quote = None;
                        }
                    } else if b == b'"' || b == b'\'' {
                        quote = Some(b);
                    } else if b == b'>' {
                        return Some(&xml[i + 4..j]);
                    }
                    j += 1;
                }
                return None;
            }
        }
        i += 1;
    }
    None
}

/// Parse `name="value"` / `name='value'` attributes from an XML start tag body.
fn parse_attributes(tag_body: &str) -> Vec<(String, String)> {
    let mut attrs = Vec::new();
    let bytes = tag_body.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        while i < bytes.len() && (bytes[i].is_ascii_whitespace() || bytes[i] == b'/') {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let name_start = i;
        while i < bytes.len()
            && !bytes[i].is_ascii_whitespace()
            && bytes[i] != b'='
            && bytes[i] != b'/'
        {
            i += 1;
        }
        let name = tag_body[name_start..i].to_ascii_lowercase();

        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'=' {
            continue;
        }
        i += 1; // skip '='
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let quote = bytes[i];
        if quote != b'"' && quote != b'\'' {
            let val_start = i;
            while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            attrs.push((name, tag_body[val_start..i].to_owned()));
            continue;
        }
        i += 1; // skip opening quote
        let val_start = i;
        while i < bytes.len() && bytes[i] != quote {
            i += 1;
        }
        let val = tag_body[val_start..i].to_owned();
        if i < bytes.len() {
            i += 1; // skip closing quote
        }
        attrs.push((name, val));
    }

    attrs
}

fn parse_length(raw: &str) -> Option<f32> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.ends_with('%') {
        return None;
    }
    let numeric = trimmed
        .strip_suffix("px")
        .or_else(|| trimmed.strip_suffix("pt"))
        .or_else(|| trimmed.strip_suffix("dp"))
        .unwrap_or(trimmed)
        .trim();
    let val: f32 = numeric.parse().ok()?;
    if val.is_finite() && val > 0.0 {
        Some(val)
    } else {
        None
    }
}

fn parse_view_box(raw: &str) -> Option<(f32, f32)> {
    let nums: Vec<f32> = raw
        .split(|c: char| c.is_ascii_whitespace() || c == ',')
        .filter(|s| !s.is_empty())
        .map(|s| s.parse::<f32>().ok())
        .collect::<Option<Vec<_>>>()?;
    if nums.len() != 4 {
        return None;
    }
    let (w, h) = (nums[2], nums[3]);
    if w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0 {
        Some((w, h))
    } else {
        None
    }
}

/// Parse intrinsic logical `(width, height)` from an SVG document's root
/// `<svg>` element (`viewBox`, falling back to `width` and `height` attributes).
pub fn parse_svg_dimensions(svg_content: &str, path: &Path) -> io::Result<(f32, f32)> {
    let stripped = strip_xml_comments(svg_content);
    let tag_body = find_svg_open_tag(&stripped).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "SVG '{}' does not contain a root <svg> element",
                path.display()
            ),
        )
    })?;

    let attrs = parse_attributes(tag_body);
    if let Some((_, vb)) = attrs.iter().find(|(k, _)| k == "viewbox") {
        if let Some(dims) = parse_view_box(vb) {
            return Ok(dims);
        }
    }

    let width = attrs
        .iter()
        .find(|(k, _)| k == "width")
        .and_then(|(_, v)| parse_length(v));
    let height = attrs
        .iter()
        .find(|(k, _)| k == "height")
        .and_then(|(_, v)| parse_length(v));

    match (width, height) {
        (Some(w), Some(h)) => Ok((w, h)),
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "SVG '{}' must specify a valid positive viewBox or numeric width/height attributes",
                path.display()
            ),
        )),
    }
}

/// Inspect an SVG for elements that Android's `VectorDrawable` (`Svg2Vector`)
/// does not support, returning human-readable warning messages.
pub fn lint_android_vector_subset(svg_content: &str, path: &Path) -> Vec<String> {
    let stripped = strip_xml_comments(svg_content);
    let mut found = BTreeSet::new();
    let bytes = stripped.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        if bytes[i] == b'<' {
            let mut j = i + 1;
            if j < bytes.len() && (bytes[j] == b'/' || bytes[j] == b'!' || bytes[j] == b'?') {
                i += 1;
                continue;
            }
            let name_start = j;
            while j < bytes.len()
                && !bytes[j].is_ascii_whitespace()
                && bytes[j] != b'>'
                && bytes[j] != b'/'
            {
                j += 1;
            }
            let raw_name = &stripped[name_start..j];
            // Strip optional namespace prefix (e.g. `svg:filter`).
            let local_name = raw_name
                .rsplit_once(':')
                .map(|(_, local)| local)
                .unwrap_or(raw_name)
                .to_ascii_lowercase();
            if ANDROID_UNSUPPORTED_ELEMENTS.contains(&local_name.as_str()) {
                found.insert(local_name);
            }
            i = j;
        } else {
            i += 1;
        }
    }

    found
        .into_iter()
        .map(|elem| {
            format!(
                "Vector asset '{}' uses <{elem}> which is not supported by Android VectorDrawable",
                path.display()
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_viewbox_whitespace_and_commas() {
        let p = Path::new("icons/star.svg");
        assert_eq!(
            parse_svg_dimensions(r#"<svg viewBox="0 0 24 24"></svg>"#, p).unwrap(),
            (24.0, 24.0)
        );
        assert_eq!(
            parse_svg_dimensions(r#"<svg viewBox="0, 0, 32.5, 16"></svg>"#, p).unwrap(),
            (32.5, 16.0)
        );
    }

    #[test]
    fn falls_back_to_width_and_height_with_units() {
        let p = Path::new("icons/badge.svg");
        assert_eq!(
            parse_svg_dimensions(r#"<svg width="48px" height="24pt"></svg>"#, p).unwrap(),
            (48.0, 24.0)
        );
    }

    #[test]
    fn rejects_missing_or_zero_dimensions() {
        let p = Path::new("icons/bad.svg");
        assert!(parse_svg_dimensions(r#"<svg></svg>"#, p).is_err());
        assert!(parse_svg_dimensions(r#"<svg viewBox="0 0 0 24"></svg>"#, p).is_err());
        assert!(parse_svg_dimensions(r#"<svg width="100%" height="100%"></svg>"#, p).is_err());
    }

    #[test]
    fn lints_android_unsupported_elements_ignoring_comments() {
        let p = Path::new("icons/complex.svg");
        let svg = r#"
            <svg viewBox="0 0 24 24">
                <!-- <filter id="ignored"/> -->
                <defs><mask id="m"/></defs>
                <text x="0" y="12">Hi</text>
                <image href="foo.png"/>
            </svg>
        "#;
        let warnings = lint_android_vector_subset(svg, p);
        assert_eq!(warnings.len(), 3);
        assert!(warnings.iter().any(|w| w.contains("<image>")));
        assert!(warnings.iter().any(|w| w.contains("<mask>")));
        assert!(warnings.iter().any(|w| w.contains("<text>")));
        assert!(!warnings.iter().any(|w| w.contains("<filter>")));
    }
}
