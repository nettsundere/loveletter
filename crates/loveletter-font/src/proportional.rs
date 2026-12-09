//! Proportional advances for the glyphs that stand on the em: kana and the
//! punctuation of Han and Japanese text.
//!
//! Japanese and Chinese are set on the em grid. Every glyph is one em wide
//! on a line and one em tall in a column, so that a column of text lines up
//! with the next. A headline, a caption or a line of kana alone is often set
//! tighter. There each glyph takes the room that its ink needs, as a Latin
//! letter does. A text engine does this with `palt` on a line and `vpal` in
//! a column. It moves each glyph and changes its advance by the font's own
//! numbers, and the grid stays the default.
//!
//! The contradiction: the glyph must stand on the em for the grid, yet it
//! must have an advance of its own for proportional setting. The drawing and
//! its advance stay on the grid. The proportional advance is a separate
//! number that the glyph carries beside them ([`ProportionalAdvance`]), and
//! only `palt` and `vpal` read it.
//!
//! The number is derived, not set by hand. Loveletter applies the style's
//! sidebearing rule ([`crate::spacing::SpacingRule`]) to the glyph's own ink
//! on a line. Down a column, it applies the rule to the same ink turned a
//! quarter. The rule gives the white that a straight stem of the style's pen
//! gets, less the part of the shape's own white that the rule gives back.
//!
//! The number is stored, so the built font carries it, and a person or an
//! agent can read it before the build. It also follows the glyph: an edit to
//! the drawing derives it again in the same change. `font proportional on`
//! derives it for every glyph that takes one, and `off` removes them all.
//! Each command is one undo step.

use std::collections::BTreeMap;

use kurbo::Shape;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::Result;
use crate::feature_forms::Skipped;
use crate::model::{AlternateFeature, Font, Glyph};
use crate::ops::{Op, Reply};
use crate::spacing::SpacingRule;

/// The room that a glyph on the em takes when it is set proportionally: on a
/// line (`palt`) and down a column (`vpal`), in whole font units.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ProportionalAdvance {
    /// The advance on a proportional line.
    pub advance: f64,
    /// How far the drawing moves along a proportional line. A negative value
    /// moves it toward the start, so that the white before the ink is what
    /// the rule gives.
    pub shift: f64,
    /// The advance down a proportional column.
    pub height: f64,
    /// How far the drawing moves up a proportional column. A positive value
    /// moves it toward the top of the cell, so that the white above the ink
    /// is what the rule gives.
    pub rise: f64,
}

impl ProportionalAdvance {
    /// Refuse numbers that no text engine can set.
    pub fn validate(&self) -> Result<()> {
        let all = [self.advance, self.shift, self.height, self.rise];
        if all.iter().any(|n| !n.is_finite()) || self.advance <= 0.0 || self.height <= 0.0 {
            return Err(crate::Error::new(
                crate::ErrorCode::Validation,
                "a proportional advance is a finite advance and height above 0 and a finite shift and rise",
            ));
        }
        Ok(())
    }
}

/// A kana: hiragana, katakana and their phonetic extensions, small and
/// full size, with the iteration marks and the long vowel mark.
pub fn kana_char(c: char) -> bool {
    matches!(u32::from(c), 0x3041..=0x309F | 0x30A0..=0x30FF | 0x31F0..=0x31FF)
}

/// A mark of punctuation of Han and Japanese text: the full-width marks that
/// `halt` halves ([`crate::spacing_features::half_width_char`]). This leaves
/// out the ideographic iteration and closing marks and the numerals of the
/// same block, which stand on the grid as ideographs do.
pub fn punctuation_char(c: char) -> bool {
    crate::spacing_features::half_width_char(c)
        && !matches!(
            u32::from(c),
            0x3005..=0x3007 | 0x3021..=0x3029 | 0x3031..=0x3035 | 0x3038..=0x303C
        )
}

/// The characters that a glyph stands for. For a vertical form, these are
/// the characters of its base.
fn chars_of<'a>(font: &'a Font, glyph: &'a Glyph) -> &'a [char] {
    match &glyph.alternate {
        Some(a) if a.feature == AlternateFeature::Vert => font
            .glyphs
            .get(&a.of)
            .map_or(&glyph.unicodes[..], |b| &b.unicodes[..]),
        _ => &glyph.unicodes,
    }
}

/// Whether `glyph` takes a proportional advance. It does when it is on the em
/// (or is a vertical form of such a glyph), is a kana or a mark of
/// punctuation, and takes room on the line. An ideograph stands on the grid,
/// and a mark that sits on a kana takes no room of its own.
pub fn takes_one(font: &Font, glyph: &Glyph) -> bool {
    let form = glyph
        .alternate
        .as_ref()
        .is_some_and(|a| a.feature == AlternateFeature::Vert);
    if glyph.alternate.is_some() && !form {
        return false;
    }
    let base = match &glyph.alternate {
        Some(a) => font.glyphs.get(&a.of),
        None => Some(glyph),
    };
    glyph.advance > 0.0
        && !glyph.is_mark()
        && base.is_some_and(|b| font.full_width(b))
        && chars_of(font, glyph)
            .iter()
            .any(|c| kana_char(*c) || punctuation_char(*c))
}

/// The ink of a glyph as drawn, if any.
fn ink_of(glyph: &Glyph) -> Result<Option<kurbo::Rect>> {
    let path = crate::spacing::outline(glyph)?;
    if path.elements().is_empty() {
        return Ok(None);
    }
    let b = path.bounding_box();
    Ok((b.width() > 0.0 && b.height() > 0.0).then_some(b))
}

/// `glyph`'s proportional advance as the style's rule gives it now, measured
/// from its ink. `None` when the glyph has no ink to measure.
pub fn derive(font: &Font, glyph: &Glyph) -> Result<Option<ProportionalAdvance>> {
    let Some(ink) = ink_of(glyph)? else {
        return Ok(None);
    };
    let rule = SpacingRule::default();
    let pen = font.pen_of(glyph).width;
    let Some((left, right)) = crate::spacing::proportional_sidebearings(font, glyph, &rule, pen)?
    else {
        return Ok(None);
    };
    // Down the column, the same rule is applied to the same ink turned a
    // quarter. The ink's top becomes the turned glyph's start, and its foot
    // becomes the turned end.
    let Some(turned) = crate::vertical::turned(font, glyph)? else {
        return Ok(None);
    };
    let Some(turned_ink) = ink_of(&turned)? else {
        return Ok(None);
    };
    let Some((top, foot)) = crate::spacing::proportional_sidebearings(font, &turned, &rule, pen)?
    else {
        return Ok(None);
    };
    // The white above the ink in the em cell now: the turned ink's start.
    let top_now = turned_ink.x0;
    let advance = ProportionalAdvance {
        advance: (left + ink.width() + right).round(),
        shift: (left - ink.x0).round(),
        height: (top + turned_ink.width() + foot).round(),
        rise: (top_now - top).round(),
    };
    Ok((advance.advance > 0.0 && advance.height > 0.0).then_some(advance))
}

/// What `font proportional on` or `off` did.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ProportionalChange {
    /// Whether the font carries proportional advances after the change.
    pub on: bool,
    /// Whether anything changed: `false` when the font was already in that
    /// state, and then no undo step was added.
    pub changed: bool,
    /// Every glyph's proportional advance after the change, by name.
    pub advances: BTreeMap<String, ProportionalAdvance>,
    /// Glyphs derived for the first time.
    pub made: Vec<String>,
    /// Glyphs derived again, because their drawing or the rule changed
    /// since.
    pub redrawn: Vec<String>,
    /// Glyphs already carrying the advance the rule gives now.
    pub already: Vec<String>,
    /// Glyphs whose advance was taken away (`off`, or a glyph that no
    /// longer takes one).
    pub removed: Vec<String>,
    /// Glyphs that take an advance but got none, each with the reason.
    pub skipped: Vec<Skipped>,
}

impl ProportionalChange {
    fn new(on: bool) -> Self {
        ProportionalChange {
            on,
            changed: false,
            advances: BTreeMap::new(),
            made: Vec::new(),
            redrawn: Vec::new(),
            already: Vec::new(),
            removed: Vec::new(),
            skipped: Vec::new(),
        }
    }
}

/// `font proportional on`: derive the proportional advance of every glyph
/// that takes one, as one undo step. `None` as the op when every glyph
/// already carries the advance the rule gives now.
pub fn proportional_on_op(font: &Font) -> Result<(Option<Op>, ProportionalChange)> {
    let mut change = ProportionalChange::new(true);
    let mut ops = Vec::new();
    let mut takes = std::collections::BTreeSet::new();
    for glyph in font.ordered_glyphs().filter(|g| takes_one(font, g)) {
        takes.insert(glyph.name.clone());
        let Some(advance) = derive(font, glyph)? else {
            change.skipped.push(Skipped {
                glyph: glyph.name.clone(),
                reason: "nothing drawn yet: draw it, or `glyph derive` the template's, and run `font proportional on` again".into(),
            });
            continue;
        };
        change.advances.insert(glyph.name.clone(), advance);
        match font.proportional.get(&glyph.name) {
            Some(there) if *there == advance => {
                change.already.push(glyph.name.clone());
                continue;
            }
            Some(_) => change.redrawn.push(glyph.name.clone()),
            None => change.made.push(glyph.name.clone()),
        }
        ops.push(Op::SetProportional {
            glyph: glyph.name.clone(),
            advance: Some(advance),
        });
    }
    // An advance kept for a glyph that no longer takes one, or is gone.
    for name in font.proportional.keys().filter(|n| !takes.contains(*n)) {
        change.removed.push(name.clone());
        ops.push(Op::SetProportional {
            glyph: name.clone(),
            advance: None,
        });
    }
    change.changed = !ops.is_empty();
    let op = change.changed.then(|| Op::Batch {
        label: Some("proportional advances on".into()),
        ops,
    });
    Ok((op, change))
}

/// `font proportional off`: take every proportional advance away, as one
/// undo step. `None` as the op when the font carries none.
pub fn proportional_off_op(font: &Font) -> (Option<Op>, ProportionalChange) {
    let mut change = ProportionalChange::new(false);
    let ops: Vec<Op> = font
        .proportional
        .keys()
        .map(|name| {
            change.removed.push(name.clone());
            Op::SetProportional {
                glyph: name.clone(),
                advance: None,
            }
        })
        .collect();
    change.changed = !ops.is_empty();
    let op = change.changed.then(|| Op::Batch {
        label: Some("proportional advances off".into()),
        ops,
    });
    (op, change)
}

/// Apply [`Op::SetProportional`]: set the advance, and return the op that
/// puts the previous one back.
pub(crate) fn apply_set(
    font: &mut Font,
    glyph: &str,
    advance: Option<&ProportionalAdvance>,
) -> Result<(Reply, Op)> {
    let prev = match advance {
        Some(a) => {
            a.validate()?;
            font.glyph(glyph)?;
            font.proportional.insert(glyph.to_owned(), *a)
        }
        None => font.proportional.remove(glyph),
    };
    // No glyph is drawn again, because the advance is kept beside the
    // drawing.
    Ok((
        Reply::Changed { glyphs: vec![] },
        Op::SetProportional {
            glyph: glyph.to_owned(),
            advance: prev,
        },
    ))
}

/// A glyph's proportional advance follows its drawing: when a glyph that
/// carries one changes (its drawing, its advance, its pen), it is derived
/// again in the same change. Undoing the change derives it again the same
/// way, so the inverse needs nothing extra.
pub(crate) fn follow(font: &mut Font, op: &Op, reply: Reply) -> Reply {
    if font.proportional.is_empty() || matches!(op, Op::Batch { .. }) {
        return reply;
    }
    let mut changed: std::collections::BTreeSet<String> = match &reply {
        Reply::Changed { glyphs } => glyphs.iter().cloned().collect(),
        Reply::Glyph { glyph } => std::iter::once(glyph.name.clone()).collect(),
    };
    if changed.is_empty() {
        return reply;
    }
    // A glyph drawn on a changed glyph (ぁ on あ, a vertical form on its
    // glyph) was drawn again with it, though a reply that names one glyph
    // does not report this. Those that carry an advance are derived again
    // too.
    loop {
        let more: Vec<String> = font
            .proportional
            .keys()
            .filter(|n| !changed.contains(*n))
            .filter(|n| {
                font.glyphs
                    .get(*n)
                    .is_some_and(|g| g.components.iter().any(|c| changed.contains(&c.base)))
            })
            .cloned()
            .collect();
        if more.is_empty() {
            break;
        }
        changed.extend(more);
    }
    for name in changed {
        if !font.proportional.contains_key(&name) {
            continue;
        }
        let Some(glyph) = font.glyphs.get(&name) else {
            continue;
        };
        if let Ok(Some(advance)) = derive(font, glyph) {
            font.proportional.insert(name, advance);
        }
    }
    reply
}

/// The feature code for `palt` and `vpal`, built from the advances that the
/// font carries. On a line, each glyph that carries one moves by its shift
/// and takes its advance. Down a column, the glyph that the column holds (a
/// vertical form, where the font has one) rises by its rise and takes its
/// height. Empty when the font carries none.
pub fn feature_code(font: &Font) -> String {
    let em = crate::vertical::vertical_metrics(font).advance;
    let mut line = String::new();
    let mut column = String::new();
    for glyph in font.ordered_glyphs() {
        let Some(p) = font.proportional.get(&glyph.name) else {
            continue;
        };
        let form = glyph
            .alternate
            .as_ref()
            .is_some_and(|a| a.feature == AlternateFeature::Vert);
        let name = &glyph.name;
        if !form {
            line.push_str(&format!(
                "    pos {name} <{} 0 {} 0>;\n",
                p.shift.round() as i64,
                (p.advance - glyph.advance).round() as i64
            ));
        }
        // A glyph with a vertical form is not what a column holds.
        let has_form = font
            .glyphs
            .contains_key(&crate::vertical::form_name(&glyph.name));
        if font.vertical && !has_form {
            column.push_str(&format!(
                "    pos {name} <0 {} 0 {}>;\n",
                p.rise.round() as i64,
                (p.height - em).round() as i64
            ));
        }
    }
    let mut out = String::new();
    if !line.is_empty() {
        out.push_str(&format!("feature palt {{\n{line}}} palt;\n"));
    }
    if !column.is_empty() {
        out.push_str(&format!("feature vpal {{\n{column}}} vpal;\n"));
    }
    out
}

// Why not the CLI or the UI: the table of characters that take a proportional advance shows
// in the CLI only through the glyphs that it derives, so these tests fix its edges.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn kana_and_punctuation_take_one_and_ideographs_do_not() {
        for c in ['あ', 'ぁ', 'ア', 'ー', 'ゝ', 'ㇰ', '・'] {
            assert!(kana_char(c), "{c}");
        }
        for c in ['。', '、', '「', '』', '！', '？', '〜'] {
            assert!(punctuation_char(c), "{c}");
        }
        for c in ['字', '々', '〇', 'a', '　'] {
            assert!(!kana_char(c) && !punctuation_char(c), "{c}");
        }
    }
}
