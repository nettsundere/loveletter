//! How a glyph stands on a line. Spacing, kerning, hinting, review and the
//! templates all ask this one question before they apply a rule, so the
//! rules of an alphabet never run where they would break a script.
//!
//! Latin and related scripts set each letter on an advance of its own, read
//! off its shape. They kern letters in pairs and hint them to the baseline,
//! x-height and cap height. Han does none of that. Every ideograph, and
//! every full-width mark of the text around it, stands on one advance, the
//! em, centred in the ideographic em box. The line is set solid on that
//! grid. Squeezing punctuation there is the job of the `halt`/`chws`
//! features that a layout engine asks for, never of the pair kerning that
//! every line gets.
//!
//! The answer comes from the glyph's code points. An ideograph, a kana, a
//! mark of CJK punctuation or a full-width form is full width wherever it
//! is. Some marks belong to both kinds of text (the quotes, the ellipsis,
//! the em dash: East Asian Width "ambiguous"). Such a mark follows the
//! font's own script. So does a glyph with no code point that nothing else
//! names (a radical drawn as a part). Both are full width in a Han font and
//! proportional elsewhere. A locale form of a shared mark for a language
//! written in Han, kana or Hangul is full width in any font, so a font
//! whose first script is Latin can set the mark narrow and still give
//! Chinese and Japanese text its full-width one.

use crate::model::{Font, Glyph};

/// How a glyph stands on a line (see the module documentation).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LineSetting {
    /// An advance of its own from its shape, kerned in pairs, hinted to the
    /// alphabet's lines: Latin, Cyrillic, Greek, and every script that is
    /// not set on the ideographic grid.
    #[default]
    Proportional,
    /// The em for its advance, centred in the ideographic em box, set solid:
    /// never pair-kerned, no alphabet line hinted, no Latin remark.
    FullWidth,
}

/// Code points set full width wherever they stand: the CJK radicals, the
/// CJK symbols and punctuation (U+3000 to U+303F, the ideographic space
/// among them), kana and bopomofo, the enclosed and compatibility CJK
/// blocks, the ideographs and their extensions, the vertical and
/// compatibility forms, and the full-width forms (U+FF01 to U+FF60, U+FFE0
/// to U+FFE6). Hangul too: its syllables and every jamo (the conjoining
/// ones, drawn on the em as parts, and the compatibility ones that text types
/// alone), set solid on the em as Korean text is.
pub fn full_width_char(c: char) -> bool {
    matches!(
        u32::from(c),
        0x1100..=0x11FF
            | 0xA960..=0xA97F
            | 0xAC00..=0xD7FF
            | 0x2E80..=0x2FDF
            | 0x2FF0..=0x303F
            | 0x3041..=0x33FF
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xF900..=0xFAFF
            | 0xFE10..=0xFE19
            | 0xFE30..=0xFE4F
            | 0xFF01..=0xFF60
            | 0xFFE0..=0xFFE6
            | 0x20000..=0x3FFFD
    )
}

/// The marks Chinese text shares with Latin text by code point, drawn full
/// width in a Han font and narrow in a Latin one: the curly quotes, the
/// ellipsis, the em dash and the middle dot.
pub fn shared_mark(c: char) -> bool {
    matches!(
        c,
        '\u{2018}' | '\u{2019}' | '\u{201C}' | '\u{201D}' | '\u{2026}' | '\u{2014}' | '\u{00B7}'
    )
}

/// The font's own script: the first one that its target names, else its
/// template's script.
pub fn font_script(font: &Font) -> Option<&str> {
    match font.target.as_ref().and_then(|t| t.scripts.first()) {
        Some(script) => Some(script.as_str()),
        None => crate::template::script_of_builtin(&font.template),
    }
}

/// Whether the font's own script is Han.
fn han_font(font: &Font) -> bool {
    font_script(font) == Some("han")
}

/// How many levels deep the lookup follows glyphs that are named through
/// other glyphs.
const DEPTH: u8 = 4;

impl Font {
    /// How `glyph` stands on a line: full width for an ideograph, a mark of
    /// Han text, or a glyph that stands for one; proportional otherwise.
    pub fn line_setting(&self, glyph: &Glyph) -> LineSetting {
        line_setting_within(self, glyph, DEPTH)
    }

    /// Whether `glyph` stands on the em, set solid: see [`LineSetting`].
    pub fn full_width(&self, glyph: &Glyph) -> bool {
        self.line_setting(glyph) == LineSetting::FullWidth
    }
}

fn line_setting_within(font: &Font, glyph: &Glyph, depth: u8) -> LineSetting {
    let full = |yes: bool| {
        if yes {
            LineSetting::FullWidth
        } else {
            LineSetting::Proportional
        }
    };
    let u = &glyph.unicodes;
    if !u.is_empty() {
        if u.iter().any(|c| full_width_char(*c)) {
            return LineSetting::FullWidth;
        }
        if !(u.iter().all(|c| shared_mark(*c)) && han_font(font)) {
            return LineSetting::Proportional;
        }
        // A shared mark that is built on a narrow glyph was drawn for the
        // Latin text of the font. A Latin template draws the middle dot as
        // its period, lifted, so it stands as the period does.
        if depth > 0
            && glyph.strokes.is_empty()
            && let Some(built_on) = glyph
                .components
                .first()
                .and_then(|c| font.glyphs.get(&c.base))
            && built_on.name != glyph.name
        {
            return line_setting_within(font, built_on, depth - 1);
        }
        return LineSetting::FullWidth;
    }
    // A locale form of a shared mark for a language written in Han, kana or
    // Hangul is full width whatever the font's own script: text tagged with
    // that language sets the mark on the em, and the default mark is drawn
    // narrow for the font's Latin text.
    if let Some(alt) = &glyph.alternate
        && alt.feature == crate::model::AlternateFeature::Locl
        && let Some(language) = &alt.language
        && let Some(locale) = crate::model::locale(language)
        && locale
            .scripts
            .iter()
            .any(|s| matches!(*s, "hani" | "kana" | "hang"))
        && font.glyphs.get(&alt.of).is_some_and(|base| {
            !base.unicodes.is_empty() && base.unicodes.iter().all(|c| shared_mark(*c))
        })
    {
        return LineSetting::FullWidth;
    }
    // No code point: use what the glyph stands for (its base, a ligature's
    // parts, the glyphs it is built from), else the font's own script.
    if depth > 0 {
        let base = glyph.name.split_once('.').map(|(b, _)| b);
        let named = base
            .into_iter()
            .chain(glyph.ligature_of.iter().map(String::as_str))
            .chain(glyph.components.iter().map(|c| c.base.as_str()))
            .filter(|n| *n != glyph.name)
            .find_map(|n| font.glyphs.get(n));
        if let Some(other) = named {
            return line_setting_within(font, other, depth - 1);
        }
    }
    full(han_font(font))
}

// Why not the CLI or the UI: the table of full-width code points shows in the CLI only
// through what spacing and kerning do with it, so these tests fix its edges.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ideographs_and_their_marks_are_full_width_and_latin_is_not() {
        for c in [
            '下',
            '。',
            '、',
            '，',
            '\u{3000}',
            'あ',
            'ア',
            '《',
            '\u{20000}',
            '한',
            'ㅎ',
            '\u{1112}',
        ] {
            assert!(full_width_char(c), "{c}");
        }
        for c in ['a', 'Я', ',', '.', ' ', '\u{201C}', '\u{2026}', '1'] {
            assert!(!full_width_char(c), "{c}");
        }
    }
}
