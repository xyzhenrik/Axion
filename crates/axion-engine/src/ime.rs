//! Input-method composition as Chromium wants it: UTF-16 ranges and underline spans.
//!
//! winit reports a preedit as text plus a cursor range in *bytes*; Chromium's
//! `ImeSetComposition` takes UTF-16 code unit offsets, relative to the start of the composition.

/// One underlined piece of the composition (UTF-16 offsets into the composition text).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImeSpan {
    pub from: u32,
    pub to: u32,
    /// The clause being converted (thick underline), as IMEs mark the active segment.
    pub thick: bool,
}

/// A preedit converted for Chromium.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImeComposition {
    pub text: String,
    pub spans: Vec<ImeSpan>,
    /// The caret or selection inside the composition, in UTF-16 units.
    pub selection: (u32, u32),
}

/// Converts a byte offset of `text` to UTF-16 code units (an offset inside a character rounds
/// down to the character's start; past the end clamps to the end).
fn utf16_offset(text: &str, byte: usize) -> u32 {
    let mut units = 0usize;
    for (i, c) in text.char_indices() {
        if i >= byte {
            break;
        }
        if i + c.len_utf8() > byte {
            break;
        }
        units += c.len_utf16();
    }
    units as u32
}

/// Converts winit's preedit (`text`, `cursor` = byte range of the cursor or selection, `None`
/// when the IME wants no cursor shown) to a Chromium composition. The whole text is underlined;
/// a non-empty `cursor` range marks the active clause with a thick underline. Without a cursor
/// the caret sits at the end.
pub fn composition(text: &str, cursor: Option<(usize, usize)>) -> ImeComposition {
    let total = text.encode_utf16().count() as u32;
    let (from, to) = match cursor {
        Some((a, b)) => {
            let (a, b) = (utf16_offset(text, a.min(b)), utf16_offset(text, a.max(b)));
            (a.min(total), b.min(total))
        }
        None => (total, total),
    };
    let mut spans = Vec::new();
    let mut push = |from: u32, to: u32, thick: bool| {
        if to > from {
            spans.push(ImeSpan { from, to, thick });
        }
    };
    if cursor.is_some() && to > from {
        push(0, from, false);
        push(from, to, true);
        push(to, total, false);
    } else {
        push(0, total, false);
    }
    ImeComposition { text: text.to_owned(), spans, selection: (from, to) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_preedit_is_one_thin_underline_with_the_caret_at_the_end() {
        let c = composition("abc", None);
        assert_eq!(c.spans, [ImeSpan { from: 0, to: 3, thick: false }]);
        assert_eq!(c.selection, (3, 3));
    }

    #[test]
    fn caret_inside_the_preedit_keeps_one_span() {
        let c = composition("abc", Some((1, 1)));
        assert_eq!(c.spans, [ImeSpan { from: 0, to: 3, thick: false }]);
        assert_eq!(c.selection, (1, 1));
    }

    #[test]
    fn byte_offsets_become_utf16_units() {
        // "にほん": 3 bytes and 1 unit per character.
        let c = composition("にほん", Some((3, 6)));
        assert_eq!(c.selection, (1, 2));
        assert_eq!(
            c.spans,
            [
                ImeSpan { from: 0, to: 1, thick: false },
                ImeSpan { from: 1, to: 2, thick: true },
                ImeSpan { from: 2, to: 3, thick: false },
            ]
        );
    }

    #[test]
    fn astral_characters_count_two_units() {
        // U+1F600 is 4 bytes and a surrogate pair.
        let c = composition("a\u{1F600}b", Some((5, 6)));
        assert_eq!(c.selection, (3, 4));
        assert_eq!(composition("a\u{1F600}b", None).selection, (4, 4));
    }

    #[test]
    fn offsets_inside_a_character_or_past_the_end_are_clamped() {
        let c = composition("にほん", Some((4, 100)));
        assert_eq!(c.selection, (1, 3));
        assert_eq!(composition("", Some((0, 0))).spans, []);
    }

    #[test]
    fn reversed_ranges_are_ordered() {
        assert_eq!(composition("abcd", Some((3, 1))).selection, (1, 3));
    }
}
