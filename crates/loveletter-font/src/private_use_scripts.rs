//! The scripts the tool knows inside the Private Use Area (U+E000–F8FF).
//!
//! Unicode gives a Private Use code point no properties: it is not a
//! letter, not a mark, not punctuation. So by its properties alone, every
//! glyph there is a symbol (a logo, an icon). Some scripts that are not yet
//! in Unicode are placed there by agreement, at the places that the ConScript
//! Unicode Registry (CSUR) assigns them. Fonts for these scripts follow that
//! layout. This table holds what the tool knows of those places: for each
//! range, the script and the role of its characters in text. A code point
//! outside every range keeps the Unicode properties: none, so it is a symbol.

/// What a character of a Private Use script is in text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrivateUseRole {
    /// A letter: kerned with the letters of its script.
    Letter,
    /// A figure, drawn in the same way as the script's letters, with its own
    /// width. It is kerned as a letter is, with the figures of its script.
    Figure,
    /// A mark that sits on a letter (a vowel sign, a number mark): placed
    /// by the font's mark positioning, never kerned.
    Mark,
    /// Punctuation that ends a sentence or a phrase. It is kerned as `!` and
    /// `?` are, only where a visible gap separates it from its neighbour.
    SentencePunctuation,
}

/// A character of a Private Use script.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PrivateUseChar {
    /// The script, in the template vocabulary (`tengwar`).
    pub script: &'static str,
    pub role: PrivateUseRole,
}

/// The ranges by first and last code point. Tengwar, in the CSUR layout:
/// - the letters;
/// - the tehtar (vowel signs and modifiers);
/// - the punctuation (pusta and related signs);
/// - the figures and the marks of a number's base.
const RANGES: [(u32, u32, &str, PrivateUseRole); 5] = [
    (0xE000, 0xE033, "tengwar", PrivateUseRole::Letter),
    (0xE040, 0xE04F, "tengwar", PrivateUseRole::Mark),
    (
        0xE050,
        0xE05F,
        "tengwar",
        PrivateUseRole::SentencePunctuation,
    ),
    (0xE062, 0xE06B, "tengwar", PrivateUseRole::Figure),
    (0xE06C, 0xE06E, "tengwar", PrivateUseRole::Mark),
];

/// What `c` is, when it is a character of a Private Use script that the tool
/// knows. `None` for any other character, inside the Private Use Area or out of it.
pub fn private_use_char(c: char) -> Option<PrivateUseChar> {
    let code = u32::from(c);
    RANGES
        .iter()
        .find(|(first, last, _, _)| (*first..=*last).contains(&code))
        .map(|&(_, _, script, role)| PrivateUseChar { script, role })
}

/// Whether `c` is in the Private Use Area of the Basic Multilingual Plane.
pub fn in_private_use_area(c: char) -> bool {
    (0xE000..=0xF8FF).contains(&u32::from(c))
}

/// Whether `c` is a letter: by its Unicode properties, or as a letter of a
/// Private Use script that the tool knows.
pub fn is_letter(c: char) -> bool {
    c.is_alphabetic()
        || private_use_char(c)
            .is_some_and(|p| matches!(p.role, PrivateUseRole::Letter | PrivateUseRole::Figure))
}

// Why not the CLI or the UI: a reply shows the Private Use table only through the glyphs that
// a font draws there, and no font in the CLI tests draws the code points at its edges.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tengwar_ranges_end_where_csur_ends_them() {
        let role = |c: char| private_use_char(c).map(|p| p.role);
        assert_eq!(role('\u{E000}'), Some(PrivateUseRole::Letter));
        assert_eq!(role('\u{E033}'), Some(PrivateUseRole::Letter));
        assert_eq!(role('\u{E034}'), None);
        assert_eq!(role('\u{E040}'), Some(PrivateUseRole::Mark));
        assert_eq!(role('\u{E050}'), Some(PrivateUseRole::SentencePunctuation));
        assert_eq!(role('\u{E062}'), Some(PrivateUseRole::Figure));
        assert_eq!(role('\u{E06B}'), Some(PrivateUseRole::Figure));
        assert_eq!(role('\u{E06E}'), Some(PrivateUseRole::Mark));
        assert_eq!(role('\u{F000}'), None);
        assert!(in_private_use_area('\u{F000}'));
        assert!(!is_letter('\u{F000}') && is_letter('\u{E000}') && is_letter('a'));
    }
}
