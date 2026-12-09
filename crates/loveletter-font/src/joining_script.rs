//! What a joining script (Arabic and its relatives) requires of the run
//! around a letter, beyond the four forms that each glyph's `shaping`
//! descriptor names.
//!
//! Two facts belong to the script and not to any one glyph:
//!
//! - A mark is transparent to joining. A fatha between two letters does not
//!   separate them: the shaping engine skips it and finds the letter on the
//!   other side. Any code that predicts the forms of a run must do the same.
//! - A ligature of joining forms is required. Lam followed by alef is never
//!   written as two letters. So the glyph that replaces `lam.init alef.fina`
//!   ships in `rlig` (required ligatures, which no reader can switch off)
//!   rather than `liga`. Its lookup skips marks the way the joining does: a
//!   fatha on the lam still gets the lam-alef.
//!
//! Both facts are read off data that the font already has (the glyph's
//! `ligature_of`, its parts' `shaping`, the marks' anchors). So nothing new
//! is stored, and the generated feature code and the layout follow the same
//! rule.

use crate::model::{Font, Glyph};

/// Whether `glyph` is a required ligature: every glyph that it replaces is a
/// joining form (has a `shaping` descriptor). The feature code writes it in
/// `rlig`, and the layout forms it across marks.
pub fn is_required_ligature(font: &Font, glyph: &Glyph) -> bool {
    glyph.ligature_of.len() >= 2
        && glyph
            .ligature_of
            .iter()
            .all(|part| font.glyphs.get(part).is_some_and(|g| g.shaping.is_some()))
}

/// Whether the character at a place in a run is transparent to joining: a
/// mark, which the shaping engine skips to find the letters on either side.
/// A glyph that attaches through a `_` anchor is transparent. So is a
/// combining mark that the font draws without an anchor yet, since
/// transparency is a property of the character, not of the drawing.
pub fn is_transparent(font: &Font, ch: char, glyph: Option<&str>) -> bool {
    glyph
        .and_then(|n| font.glyphs.get(n))
        .is_some_and(Glyph::is_mark)
        || is_joining_script_mark(ch)
}

/// The combining marks of the joining scripts' blocks (Arabic harakat and
/// Quranic marks, Syriac points), and the general combining diacritics:
/// Unicode's joining type `T`, for the characters that a joining font
/// handles.
fn is_joining_script_mark(c: char) -> bool {
    matches!(u32::from(c),
        0x0300..=0x036F | 0x0610..=0x061A | 0x064B..=0x065F | 0x0670 | 0x06D6..=0x06DC
        | 0x06DF..=0x06E4 | 0x06E7 | 0x06E8 | 0x06EA..=0x06ED | 0x0711 | 0x0730..=0x074A
        | 0x08CA..=0x08E1 | 0x08E3..=0x08FF)
}

/// The class that a shaping engine sorts a run of Arabic marks by. It is
/// Unicode's canonical combining class, except that shadda comes first, so
/// the vowel written with it stacks on it. This is HarfBuzz's modified
/// class, which Core Text also uses. `None` for a character that is not an
/// Arabic mark, which ends the run.
fn arabic_mark_class(c: char) -> Option<u8> {
    Some(match u32::from(c) {
        0x0651 => 27,
        0x064B => 28,
        0x064C => 29,
        0x064D => 30,
        0x064E => 31,
        0x064F => 32,
        0x0650 => 33,
        0x0652 => 34,
        0x0670 => 35,
        0x0655 => 220,
        0x0653 | 0x0654 => 230,
        _ => return None,
    })
}

/// The characters of a run with each run of Arabic marks in drawing order
/// (see [`arabic_mark_class`]); everything else stays where it is. The sort
/// keeps equal classes in typed order, as canonical ordering does.
pub(crate) fn marks_in_drawing_order<T: Copy>(mut letters: Vec<(char, T)>) -> Vec<(char, T)> {
    let mut i = 0;
    while i < letters.len() {
        let start = i;
        while i < letters.len() && arabic_mark_class(letters[i].0).is_some() {
            i += 1;
        }
        if i - start > 1 {
            letters[start..i].sort_by_key(|(c, _)| arabic_mark_class(*c));
        }
        i = i.max(start + 1);
    }
    letters
}

/// The required ligature that starts at `i` in `named` (the glyphs of a run
/// after the joining forms) when marks stand between its parts. Returns the
/// ligature's glyph and the places of the parts that it took, in order. The
/// plain ligature lookup handles a run whose parts stand together, so such
/// a run gets `None` here.
pub(crate) fn required_across_marks<'a>(
    font: &'a Font,
    required: &[&'a Glyph],
    named: &[Option<&str>],
    letters: &[(char, Option<&str>)],
    i: usize,
) -> Option<(&'a str, Vec<usize>)> {
    required.iter().find_map(|lig| {
        let mut taken = Vec::with_capacity(lig.ligature_of.len());
        let mut at = i;
        for (k, part) in lig.ligature_of.iter().enumerate() {
            if k > 0 {
                at += 1;
                while at < named.len()
                    && letters
                        .get(at)
                        .is_some_and(|(ch, _)| is_transparent(font, *ch, named[at]))
                {
                    at += 1;
                }
            }
            if named.get(at).copied().flatten() != Some(part.as_str()) {
                return None;
            }
            taken.push(at);
        }
        // The plain lookup forms parts that stand side by side.
        let across = taken.windows(2).any(|w| w[1] > w[0] + 1);
        across.then_some((lig.name.as_str(), taken))
    })
}

/// The font's required ligatures, longest first, in the order that the
/// compiled lookup tries them.
pub(crate) fn required_ligatures(font: &Font) -> Vec<&Glyph> {
    let mut required: Vec<&Glyph> = font
        .ordered_glyphs()
        .filter(|g| is_required_ligature(font, g))
        .collect();
    required.sort_by_key(|g| std::cmp::Reverse(g.ligature_of.len()));
    required
}

// Why not the CLI or the UI: moves up to the CLI: `layout` on the Arabic template lays out
// the same runs, and arabic.rs checks lam-alef across a fatha and the shadda with `shape`.
// The runs are not checked through `layout` yet.
#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::model::{Anchor, Metrics, Shaping};

    #[test]
    fn shadda_comes_first_in_a_run_of_marks() {
        // fatha typed before shadda is drawn after it, so it stacks on it.
        let run = vec![
            ('\u{644}', 0),
            ('\u{64E}', 1),
            ('\u{651}', 2),
            ('\u{647}', 3),
        ];
        let drawn: Vec<usize> = marks_in_drawing_order(run)
            .into_iter()
            .map(|(_, i)| i)
            .collect();
        assert_eq!(drawn, [0, 2, 1, 3]);
    }

    // The CLI end-to-end test proves these on the built template with
    // harfbuzz. This test fixes the rule on a font small enough to read.
    #[test]
    fn a_ligature_of_joining_forms_is_required_and_others_are_not() {
        let mut font = Font::new("Demo", "Regular", Metrics::default());
        for (name, shaping) in [
            ("lam", None),
            ("lam.init", Some((true, false))),
            ("alef", None),
            ("alef.fina", Some((false, true))),
            ("f", None),
            ("i", None),
        ] {
            let mut g = Glyph::new(name, Vec::new(), 500.0);
            g.shaping = shaping.map(|(join_left, join_right)| Shaping {
                join_left,
                join_right,
            });
            font.insert_glyph(g);
        }
        let mut lam_alef = Glyph::new("lam_alef", Vec::new(), 500.0);
        lam_alef.ligature_of = vec!["lam.init".into(), "alef.fina".into()];
        font.insert_glyph(lam_alef);
        let mut f_i = Glyph::new("f_i", Vec::new(), 500.0);
        f_i.ligature_of = vec!["f".into(), "i".into()];
        font.insert_glyph(f_i);
        assert!(is_required_ligature(&font, font.glyph("lam_alef").unwrap()));
        assert!(!is_required_ligature(&font, font.glyph("f_i").unwrap()));

        let mut fatha = Glyph::new("fatha", vec!['\u{64E}'], 0.0);
        fatha.anchors = vec![Anchor {
            name: "_top".into(),
            x: 0.0,
            y: 0.0,
        }];
        font.insert_glyph(fatha);
        let required = required_ligatures(&font);
        let named = [Some("lam.init"), Some("fatha"), Some("alef.fina")];
        let letters = [
            ('\u{644}', Some("lam")),
            ('\u{64E}', Some("fatha")),
            ('\u{627}', Some("alef")),
        ];
        assert_eq!(
            required_across_marks(&font, &required, &named, &letters, 0),
            Some(("lam_alef", vec![0, 2]))
        );
        // Side by side, the plain lookup forms it.
        let named = [Some("lam.init"), Some("alef.fina")];
        let letters = [('\u{644}', Some("lam")), ('\u{627}', Some("alef"))];
        assert_eq!(
            required_across_marks(&font, &required, &named, &letters, 0),
            None
        );
    }
}
