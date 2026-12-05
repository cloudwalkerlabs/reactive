/// Convert a UTF-16 code unit offset into a Unicode codepoint index within `s`.
///
/// If `utf16_offset` falls in the middle of a surrogate pair — i.e. it points
/// at the low surrogate of a supplementary character (codepoint > U+FFFF) —
/// the result is rounded up to the codepoint immediately after that character.
/// This strips the invalid first half rather than producing a split codepoint.
///
/// # Examples
/// ```
/// use ui_core::encoding::utf16_offset_to_codepoint;
/// let s = "A🦀B"; // 🦀 is U+1F980, a surrogate pair in UTF-16
/// assert_eq!(utf16_offset_to_codepoint(s, 0), 0); // before 'A'
/// assert_eq!(utf16_offset_to_codepoint(s, 1), 1); // before 🦀
/// assert_eq!(utf16_offset_to_codepoint(s, 2), 2); // mid-surrogate → rounds up past 🦀
/// assert_eq!(utf16_offset_to_codepoint(s, 3), 2); // after 🦀, before 'B'
/// assert_eq!(utf16_offset_to_codepoint(s, 4), 3); // after 'B'
/// ```
pub fn utf16_offset_to_codepoint(s: &str, utf16_offset: usize) -> usize {
    let mut utf16_count = 0;
    let mut codepoint_index = 0;
    for ch in s.chars() {
        if utf16_count >= utf16_offset {
            break;
        }
        utf16_count += ch.len_utf16();
        codepoint_index += 1;
    }
    codepoint_index
}

/// Convert a Unicode codepoint index into a UTF-16 code unit offset within `s`.
///
/// # Examples
/// ```
/// use ui_core::encoding::codepoint_to_utf16_offset;
/// let s = "A🦀B";
/// assert_eq!(codepoint_to_utf16_offset(s, 0), 0); // before 'A'
/// assert_eq!(codepoint_to_utf16_offset(s, 1), 1); // before 🦀
/// assert_eq!(codepoint_to_utf16_offset(s, 2), 3); // after 🦀 (2 UTF-16 units)
/// assert_eq!(codepoint_to_utf16_offset(s, 3), 4); // after 'B'
/// ```
pub fn codepoint_to_utf16_offset(s: &str, codepoint_index: usize) -> usize {
    s.chars()
        .take(codepoint_index)
        .map(|ch| ch.len_utf16())
        .sum()
}

/// Convert a UTF-8 byte offset within `s` into a UTF-16 code unit offset.
///
/// An offset inside a character counts that character as passed.
///
/// # Examples
/// ```
/// use ui_core::encoding::byte_to_utf16_offset;
/// let s = "aé🦀";
/// assert_eq!(byte_to_utf16_offset(s, 1), 1); // after 'a'
/// assert_eq!(byte_to_utf16_offset(s, 3), 2); // after 'é' (2 bytes, 1 unit)
/// assert_eq!(byte_to_utf16_offset(s, 7), 4); // after 🦀 (4 bytes, 2 units)
/// ```
pub fn byte_to_utf16_offset(s: &str, byte_offset: usize) -> usize {
    s.char_indices()
        .take_while(|(i, _)| *i < byte_offset)
        .map(|(_, ch)| ch.len_utf16())
        .sum()
}

/// Convert a UTF-16 code unit offset into a UTF-8 byte offset within `s`.
///
/// An offset between the two halves of a surrogate pair rounds up past the
/// character, as [`utf16_offset_to_codepoint`] does. Offsets past the end
/// clamp to `s.len()`.
///
/// # Examples
/// ```
/// use ui_core::encoding::utf16_to_byte_offset;
/// let s = "aé🦀";
/// assert_eq!(utf16_to_byte_offset(s, 2), 3);
/// assert_eq!(utf16_to_byte_offset(s, 3), 7); // mid-surrogate rounds up
/// assert_eq!(utf16_to_byte_offset(s, 4), 7);
/// ```
pub fn utf16_to_byte_offset(s: &str, utf16_offset: usize) -> usize {
    let mut units = 0;
    for (i, ch) in s.char_indices() {
        if units >= utf16_offset {
            return i;
        }
        units += ch.len_utf16();
    }
    s.len()
}

/// Convert a UTF-8 byte offset within `s` into a codepoint index.
///
/// # Examples
/// ```
/// use ui_core::encoding::byte_to_codepoint;
/// assert_eq!(byte_to_codepoint("aé🦀", 7), 3);
/// ```
pub fn byte_to_codepoint(s: &str, byte_offset: usize) -> usize {
    s.char_indices()
        .take_while(|(i, _)| *i < byte_offset)
        .count()
}

/// Convert a codepoint index into a UTF-8 byte offset within `s`, clamped to
/// `s.len()`.
///
/// # Examples
/// ```
/// use ui_core::encoding::codepoint_to_byte;
/// assert_eq!(codepoint_to_byte("aé🦀", 2), 3);
/// assert_eq!(codepoint_to_byte("aé🦀", 9), 7);
/// ```
pub fn codepoint_to_byte(s: &str, codepoint_index: usize) -> usize {
    s.char_indices()
        .nth(codepoint_index)
        .map(|(i, _)| i)
        .unwrap_or(s.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ascii_roundtrip() {
        let s = "hello";
        for i in 0..=5 {
            assert_eq!(utf16_offset_to_codepoint(s, i), i);
            assert_eq!(codepoint_to_utf16_offset(s, i), i);
        }
    }

    #[test]
    fn surrogate_pair_mid_offset_rounds_up() {
        let s = "A🦀B"; // 🦀 occupies UTF-16 units 1 and 2
        // Pointing at the low surrogate (offset 2) must yield codepoint 2,
        // i.e. past the emoji, not between its two halves.
        assert_eq!(utf16_offset_to_codepoint(s, 2), 2);
    }

    #[test]
    fn surrogate_pair_roundtrip() {
        let s = "A🦀B";
        // Codepoint 1 = 🦀 → UTF-16 offset 1
        assert_eq!(codepoint_to_utf16_offset(s, 1), 1);
        // UTF-16 offset 1 → codepoint 1
        assert_eq!(utf16_offset_to_codepoint(s, 1), 1);
        // Codepoint 2 = 'B' → UTF-16 offset 3
        assert_eq!(codepoint_to_utf16_offset(s, 2), 3);
        // UTF-16 offset 3 → codepoint 2
        assert_eq!(utf16_offset_to_codepoint(s, 3), 2);
    }

    #[test]
    fn multibyte_utf8_no_surrogate() {
        // '€' is U+20AC: 3 UTF-8 bytes, 1 UTF-16 unit, 1 codepoint
        let s = "€100";
        assert_eq!(codepoint_to_utf16_offset(s, 0), 0);
        assert_eq!(codepoint_to_utf16_offset(s, 1), 1);
        assert_eq!(utf16_offset_to_codepoint(s, 1), 1);
    }
}
