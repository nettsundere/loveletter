//! Per-script spacing features that are derived, not drawn: the punctuation
//! compression of Han text (`halt`, `chws`) and its column counterpart
//! (`vhal`).
//!
//! Han text is set on the em grid: every ideograph and full-width mark
//! has the same advance, the em. Punctuation on that grid leaves a
//! half-cell of white on each side, so a text engine compresses it with the
//! `halt` feature: each full-width punctuation glyph's advance is halved,
//! to half the em. The space between compressed punctuation then over-spaces
//! the line, so `chws` halves the advance of a space set between two such
//! glyphs. In a column the same marks are set on the em down the page, and
//! `vhal` halves their vertical advance the same way.
//!
//! All three are read off the glyphs, with nothing drawn and nothing set by
//! hand. The half comes from the glyph's own advance (a full-width glyph's
//! advance is the em). The code is regenerated on every save and build (the
//! format crate's `features_from`). They are on-demand features, off by
//! default. A text engine turns them on where the grid needs the
//! compression, as it turns `vert` on for a column. So `shape --features
//! halt,chws` shows them without changing the font.
//!
//! The contradiction: the punctuation must have an advance of one em for the
//! grid to be even, yet its advance must shrink where it meets text. The
//! grid and the compression cannot both set the advance. The glyph keeps the
//! grid's advance, and the halving is a feature that a text engine turns on.
//! So the glyph is not touched; only the feature code derived from it is.
//!
//! The proportional features (`palt`, `vpal`) and vertical kerning
//! (`vkrn`) are written beside them, each from data in the font: the
//! proportional advances that [`crate::proportional`] derives, and the pairs
//! that [`crate::vertical_kerning`] kerns.

use crate::model::Font;

/// The code points that `halt` and `vhal` halve: the full-width punctuation
/// of Han text. The ideographic space is left out, because `chws` halves a
/// space between compressed marks, not `halt`. The full-width letters and
/// digits are left out too, since `halt` does not touch them.
pub fn half_width_char(c: char) -> bool {
    matches!(
        u32::from(c),
        0x3001..=0x303F
            | 0xFF01..=0xFF0F
            | 0xFF1A..=0xFF20
            | 0xFF3B..=0xFF40
            | 0xFF5B..=0xFF60
    )
}

/// A space character that a line can set between two compressed marks: the
/// ideographic space of Han text (U+3000) and the word space that Han shares
/// with Latin (U+0020).
fn space_char(c: char) -> bool {
    matches!(c, '\u{3000}' | ' ')
}

/// The glyphs that `halt` and `vhal` halve, in glyph order: full-width glyphs
/// whose code point is Han punctuation.
pub fn halved_glyphs(font: &Font) -> Vec<String> {
    font.ordered_glyphs()
        .filter(|g| font.full_width(g) && g.unicodes.iter().any(|&c| half_width_char(c)))
        .map(|g| g.name.clone())
        .collect()
}

/// The space glyphs that `chws` halves between two compressed marks, in glyph
/// order.
pub fn space_glyphs(font: &Font) -> Vec<String> {
    font.ordered_glyphs()
        .filter(|g| g.unicodes.iter().any(|&c| space_char(c)))
        .map(|g| g.name.clone())
        .collect()
}

/// The amount that a glyph's advance loses: its own advance halved, in whole
/// units. For a full-width glyph this is half the em.
fn half_of(advance: f64) -> i64 {
    (advance / 2.0).round() as i64
}

/// The glyph that a column uses for `base`: its vertical form (`.vert`) when
/// the font has one, or else the glyph itself, used as it is in a column
/// (！？ and every letter).
fn column_glyph(font: &Font, base: &str) -> String {
    let form = crate::vertical::form_name(base);
    if font.glyphs.contains_key(&form) {
        form
    } else {
        base.to_owned()
    }
}

/// The feature code for `halt`, `chws` and `vhal`, read off the font's own
/// glyphs, then `palt`, `vpal` and `vkrn` from the font's data; empty when
/// it has none of them.
///
/// `halt` and `vhal` are one single positioning per glyph. They halve the
/// advance on a line and down a column. `chws` halves a space set beside a
/// compressed mark, with one lookup per space and a rule for each side. A
/// space between two such marks is halved once, not twice, since a glyph
/// matches at most one rule of a lookup.
pub fn feature_code(font: &Font) -> String {
    let mut out = halving_code(font);
    out.push_str(&crate::proportional::feature_code(font));
    out.push_str(&crate::vertical_kerning::feature_code(font));
    out
}

/// The code for `halt`, `chws` and `vhal` alone.
fn halving_code(font: &Font) -> String {
    let halved = halved_glyphs(font);
    if halved.is_empty() {
        return String::new();
    }
    let mut out = String::new();
    out.push_str("feature halt {\n");
    for name in &halved {
        if let Some(glyph) = font.glyphs.get(name) {
            out.push_str(&format!(
                "    pos {name} <0 0 {} 0>;\n",
                -half_of(glyph.advance)
            ));
        }
    }
    out.push_str("} halt;\n");
    out.push_str("feature vhal {\n");
    for name in &halved {
        // Down a column, a glyph that has a vertical form is replaced by that
        // form. `vhal` halves whichever glyph the column uses.
        let column = column_glyph(font, name);
        if let Some(glyph) = font.glyphs.get(&column) {
            out.push_str(&format!(
                "    pos {column} <0 0 0 {}>;\n",
                -half_of(glyph.advance)
            ));
        }
    }
    out.push_str("} vhal;\n");

    let spaces = space_glyphs(font);
    if spaces.is_empty() {
        return out;
    }
    out.push_str(&format!("@loveletter_halved = [{}];\n", halved.join(" ")));
    out.push_str("feature chws {\n");
    for (i, name) in spaces.iter().enumerate() {
        let glyph = &font.glyphs[name];
        let half = -half_of(glyph.advance);
        // One lookup per space: both rules are in it, so a space set
        // between two compressed marks is halved once, not twice (a glyph
        // matches at most one rule of a lookup).
        out.push_str(&format!(
            "    lookup loveletter_chws_{i} {{\n        lookupflag IgnoreMarks;\n        pos @loveletter_halved {name}' <0 0 {half} 0>;\n        pos {name}' @loveletter_halved <0 0 {half} 0>;\n    }} loveletter_chws_{i};\n"
        ));
    }
    out.push_str("} chws;\n");
    out
}

// Why not the CLI or the UI: the CLI shows the halved code points only through the built
// font's features. These tests check the edges of the table and read the feature code as text.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn punctuation_halves_and_letters_digits_and_the_space_do_not() {
        for c in [
            '。', '、', '，', '《', '》', '（', '）', '：', '；', '！', '？', '～',
        ] {
            assert!(half_width_char(c), "{c}");
        }
        for c in ['　', ' ', '字', 'あ', 'Ａ', 'ａ', '１', 'a', '.'] {
            assert!(!half_width_char(c), "{c}");
        }
    }

    #[test]
    fn the_code_halves_each_glyph_and_the_space_between_two_of_them() {
        let mut font = Font::new("Han", "Regular", crate::Metrics::default());
        font.target = Some(crate::model::Target {
            scripts: vec!["han".into()],
            ..Default::default()
        });
        let mut stop = crate::Glyph::new("uni3002", vec!['。'], 1000.0);
        stop.baked = true;
        let mut ideo_space = crate::Glyph::new("uni3000", vec!['\u{3000}'], 1000.0);
        ideo_space.baked = true;
        font.insert_glyph(stop);
        font.insert_glyph(ideo_space);

        let code = feature_code(&font);
        assert!(code.contains("feature halt"), "{code}");
        assert!(code.contains("pos uni3002 <0 0 -500 0>;"), "{code}");
        assert!(code.contains("feature vhal"), "{code}");
        assert!(code.contains("pos uni3002 <0 0 0 -500>;"), "{code}");
        assert!(code.contains("feature chws"), "{code}");
        assert!(
            code.contains("pos uni3000' @loveletter_halved <0 0 -500 0>;"),
            "{code}"
        );
        // The ideographic space is halved by chws, not by halt.
        assert!(!code.contains("pos uni3000 <0 0"), "{code}");

        // With a derived vertical form, `vhal` halves the column glyph: down
        // a column, the full stop is replaced by its `.vert` form.
        let mut vert = crate::Glyph::new("uni3002.vert", Vec::new(), 1000.0);
        vert.alternate = Some(crate::model::Alternate {
            of: "uni3002".into(),
            feature: crate::model::AlternateFeature::Vert,
            language: None,
        });
        vert.baked = true;
        font.insert_glyph(vert);
        let code = feature_code(&font);
        assert!(code.contains("pos uni3002.vert <0 0 0 -500>;"), "{code}");
        assert!(!code.contains("pos uni3002 <0 0 0 -500>;"), "{code}");

        let mut latin = Font::new("Latin", "Regular", crate::Metrics::default());
        let mut a = crate::Glyph::new("a", vec!['a'], 500.0);
        a.baked = true;
        latin.insert_glyph(a);
        assert_eq!(feature_code(&latin), "");
    }
}
