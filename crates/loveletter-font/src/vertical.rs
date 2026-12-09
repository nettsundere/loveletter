//! Vertical setting. Japanese is usually set down the page, and Chinese
//! sometimes. A font set in a column needs two things that a line never
//! needs. The first is how far each glyph advances down the column and where
//! its top is (the `vhea` and `vmtx` tables). The second is the forms that
//! its brackets and punctuation take when the line turns into a column (the
//! `vert` feature: ﹁ for 「, ︒ for 。).
//!
//! Neither is drawn; both are derived. In a column every glyph advances one
//! em, as every full-width glyph already does on a line. So the vertical
//! advance is the em, and the vertical origin is the top of the em box. Both
//! are read off the metrics that the font has. No number is added, and
//! nothing is set glyph by glyph. The forms are the glyphs that they replace,
//! placed under a transform as parts ([`crate::parts`]). A bracket, a dash,
//! an ellipsis, the long vowel mark and the wave dash are turned a quarter
//! clockwise about the centre of the em box. A full stop, a comma and the
//! ideographic comma move to the upper right of the cell. They end up as far
//! from the top-right corner as the horizontal form is from the bottom-left.
//! Because they are parts, they follow the glyph that they are made from. An
//! edit to 「 draws 「.vert again in the same change ([`follow`] moves the
//! part to where the new drawing places it).
//!
//! The contradiction: a text engine substitutes glyph for glyph, so the
//! forms must be glyphs of their own. Yet nothing should be drawn twice or
//! go stale. The solution keeps the fact (which glyph, which transform)
//! apart from the drawing (the part, placed and drawn with the glyph's pen).
//!
//! `font vertical on` sets the font vertical and derives every form it can.
//! `off` removes the derived forms and the metrics, and keeps any form drawn
//! by hand. Each is one undo step, and a second run changes nothing.
//!
//! The build also contains `vhal` beside `vert`. It halves each full-width
//! punctuation glyph's advance down the column, as `halt` halves it on a
//! line, and it is derived from the glyphs ([`crate::spacing_features`]).
//! With proportional advances (`font proportional on`), the build contains
//! `vpal`, which sets each column glyph in the room that its ink needs
//! ([`crate::proportional`]). With vertical kerning (`kern auto
//! --vertical`), it contains `vkrn`. That feature kerns the pairs in a column
//! of kana from top to bottom, using the kerning measure turned a quarter, in
//! those proportional cells ([`crate::vertical_kerning`]). `off` removes the
//! vertical kerning together with the forms that it names.

use kurbo::{Affine, Rect, Shape};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::Result;
use crate::expand::{ExpandOptions, expand_in};
use crate::feature_forms::Skipped;
use crate::model::{Alternate, AlternateFeature, Component, Font, Glyph, GlyphStatus};
use crate::ops::{Op, Reply};

/// How a glyph changes in vertical text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum VerticalForm {
    /// Turned a quarter clockwise about the centre of the em box: the
    /// brackets, the dashes, the ellipses, the long vowel mark, the wave
    /// dash, the colon and the semicolon.
    Rotated,
    /// Moved to the upper right of the cell: the full stop, the comma and
    /// the ideographic comma.
    UpperRight,
}

/// The change that a character takes in vertical text, as the Unicode
/// vertical forms (U+FE10–FE19, U+FE30–FE44) and every Japanese `vert`
/// feature define it. `None` for a character that is used in a column as it
/// is (！？ and every letter and ideograph).
pub fn vertical_form_of(c: char) -> Option<VerticalForm> {
    use VerticalForm::*;
    Some(match c {
        // ︐ ︑ ︒ and the full-width full stop.
        '，' | '、' | '。' | '．' => UpperRight,
        // 〈〉《》「」『』【】 and 〔〕〖〗〘〙〚〛 (︿﹀︽︾﹁﹂﹃﹄︻︼︹︺︗︘),
        // the full-width （）［］｛｝ and ｟｠.
        '\u{3008}'..='\u{3011}'
        | '\u{3014}'..='\u{301B}'
        | '（'
        | '）'
        | '［'
        | '］'
        | '｛'
        | '｝'
        | '｟'
        | '｠'
        // — ― – … ‥ ＿ － and the wavy dash: ︱ ︲ ︙ ︰ ︳.
        | '\u{2013}'
        | '\u{2014}'
        | '\u{2015}'
        | '\u{2025}'
        | '\u{2026}'
        | '＿'
        | '－'
        | '〰'
        // The long vowel mark, the wave dash and the full-width tilde.
        | 'ー'
        | '〜'
        | '～'
        // ︓ and ︔.
        | '：'
        | '；' => Rotated,
        _ => return None,
    })
}

/// The vertical metrics that a built font contains, read off the font's own
/// metrics. Every glyph advances one em down the column, and its origin is
/// the top of the em box. `vhea` sets the column's ascender and descender
/// half an em on either side of its axis, with no line gap, as the OpenType
/// specification describes.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct VerticalMetrics {
    /// The vertical advance of every glyph: the em.
    pub advance: f64,
    /// Where a glyph's top is placed on the column: the top of the em box
    /// (the ascender).
    pub origin: f64,
    /// `vhea`'s ascender: half the em.
    pub ascender: f64,
    /// `vhea`'s descender: minus half the em.
    pub descender: f64,
}

/// The vertical metrics of `font` (see [`VerticalMetrics`]).
pub fn vertical_metrics(font: &Font) -> VerticalMetrics {
    let em = f64::from(font.metrics.upm);
    VerticalMetrics {
        advance: em,
        origin: font.metrics.ascender,
        ascender: em / 2.0,
        descender: -em / 2.0,
    }
}

/// The name a glyph's vertical form takes: `uni300C.vert`.
pub fn form_name(base: &str) -> String {
    format!("{base}.{}", AlternateFeature::Vert.tag())
}

/// The form that `base` takes in a column, if it takes one, read off its
/// code points.
pub fn form_kind(base: &Glyph) -> Option<VerticalForm> {
    base.unicodes.iter().find_map(|c| vertical_form_of(*c))
}

/// `glyph` turned a quarter counter-clockwise so that its cell in a column
/// becomes a cell on a line: the top of the cell (the vertical origin) at the
/// start, its foot one vertical advance along, the drawing's left edge at the
/// baseline. A measure made for a line reads a column through this turn. The
/// white above the ink becomes the turned glyph's white before it, and the
/// white under the ink becomes the white after it. `None` without an outline.
pub(crate) fn turned(font: &Font, glyph: &Glyph) -> Result<Option<Glyph>> {
    if glyph.outline.is_empty() {
        return Ok(None);
    }
    let v = vertical_metrics(font);
    // x' = origin − y, y' = x: a quarter turn, then the cell's top to 0.
    let turn = Affine::new([0.0, 1.0, -1.0, 0.0, v.origin, 0.0]);
    let mut out = Glyph::new(glyph.name.clone(), Vec::new(), v.advance);
    out.pen = glyph.pen.clone();
    out.pen_scale = glyph.pen_scale;
    out.baked = true;
    for c in &glyph.outline {
        let path = turn * c.path.to_bezpath()?;
        out.outline.push(crate::model::Contour {
            path: crate::model::SvgPath::new(path.to_svg()),
        });
    }
    Ok(Some(out))
}

/// The ink of a glyph as drawn, if any.
fn ink_of(glyph: &Glyph) -> Result<Option<Rect>> {
    let mut ink: Option<Rect> = None;
    for c in &glyph.outline {
        let b = c.path.to_bezpath()?.bounding_box();
        if b.width() <= 0.0 && b.height() <= 0.0 {
            continue;
        }
        ink = Some(ink.map_or(b, |r| r.union(b)));
    }
    Ok(ink)
}

/// The transform under which `base`'s vertical form places it, read off the
/// base as it is now. It is either a quarter turn clockwise about the centre
/// of the em box, or a move to the upper right that mirrors the ink's place
/// through that centre. The move is in whole units, so a tiny change to the
/// drawing never moves the form. `None` when a move has no ink to read.
fn form_transform(font: &Font, base: &Glyph, kind: VerticalForm) -> Result<Option<Affine>> {
    let m = &font.metrics;
    let (cx, cy) = (base.advance / 2.0, (m.ascender + m.descender) / 2.0);
    Ok(match kind {
        // x' = (y − cy) + cx, y' = −(x − cx) + cy: exact, no cosine of a
        // right angle that is nearly zero.
        VerticalForm::Rotated => Some(Affine::new([0.0, -1.0, 1.0, 0.0, cx - cy, cx + cy])),
        VerticalForm::UpperRight => ink_of(base)?.map(|ink| {
            let dx = (2.0 * cx - (ink.x0 + ink.x1)).round();
            let dy = (2.0 * cy - (ink.y0 + ink.y1)).round();
            Affine::translate((dx, dy))
        }),
    })
}

/// `base`'s vertical form as it is derived now. It is a glyph of its own: an
/// alternate of the base under `vert`. It places the base as a part under the
/// form's transform, and draws it with the base's own pen at the base's
/// advance (the em). `None` when the base has nothing drawn to derive it
/// from.
pub fn derived_form(font: &Font, base: &Glyph, kind: VerticalForm) -> Result<Option<Glyph>> {
    let Some(transform) = form_transform(font, base, kind)? else {
        return Ok(None);
    };
    let mut form = Glyph::new(form_name(&base.name), Vec::new(), base.advance);
    form.status = GlyphStatus::Derived;
    form.pen = base.pen.clone();
    form.pen_scale = base.pen_scale;
    form.components = vec![Component {
        base: base.name.clone(),
        transform: transform.as_coeffs(),
    }];
    form.alternate = Some(Alternate {
        of: base.name.clone(),
        feature: AlternateFeature::Vert,
        language: None,
    });
    form.outline = expand_in(font, &form, &ExpandOptions::default())?;
    Ok(Some(form))
}

/// Whether `glyph` is a vertical form that `font vertical on` derived (and
/// may derive again or remove): an alternate under `vert` whose only drawing
/// is its base, placed once.
pub fn is_derived_form(glyph: &Glyph) -> bool {
    let Some(alternate) = &glyph.alternate else {
        return false;
    };
    alternate.feature == AlternateFeature::Vert
        && !glyph.baked
        && glyph.strokes.is_empty()
        && glyph.shapes.is_empty()
        && matches!(glyph.components.as_slice(), [c] if c.base == alternate.of)
}

/// Whether two forms are the same derivation: the same placement, pen and
/// advance (the outline follows from those).
fn same_form(a: &Glyph, b: &Glyph) -> bool {
    a.components == b.components
        && a.alternate == b.alternate
        && a.advance == b.advance
        && a.pen == b.pen
        && a.pen_scale == b.pen_scale
}

/// What `font vertical on` or `off` did.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct VerticalChange {
    /// Whether the font is set vertically after the change.
    pub vertical: bool,
    /// Whether anything changed: `false` when the font was already in that
    /// state, and then no undo step was added.
    pub changed: bool,
    /// The metrics that the built font contains while vertical is on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metrics: Option<VerticalMetrics>,
    /// Forms derived for the first time, each `<base>.vert`.
    pub made: Vec<String>,
    /// Forms derived before and derived again, because their base moved
    /// or its pen changed since.
    pub redrawn: Vec<String>,
    /// Forms already there as they would be derived now.
    pub already: Vec<String>,
    /// Forms removed (`off`).
    pub removed: Vec<String>,
    /// Forms drawn by hand, left as they are.
    pub kept: Vec<String>,
    /// Glyphs that take a vertical form but got none, each with the reason.
    pub skipped: Vec<Skipped>,
}

/// `font vertical on`: set the font vertical and derive the vertical form
/// of every full-width glyph that takes one, as one undo step. `None` as
/// the op when the font is already in that state.
pub fn vertical_on_op(font: &Font) -> Result<(Option<Op>, VerticalChange)> {
    let mut change = VerticalChange {
        vertical: true,
        changed: false,
        metrics: Some(vertical_metrics(font)),
        made: Vec::new(),
        redrawn: Vec::new(),
        already: Vec::new(),
        removed: Vec::new(),
        kept: Vec::new(),
        skipped: Vec::new(),
    };
    let mut ops = Vec::new();
    if !font.vertical {
        ops.push(Op::SetVertical { on: true });
    }
    let mut scratch = font.clone();
    let bases: Vec<Glyph> = font
        .ordered_glyphs()
        .filter(|g| g.alternate.is_none() && form_kind(g).is_some())
        .cloned()
        .collect();
    for base in bases {
        let Some(kind) = form_kind(&base) else {
            continue;
        };
        let skip = |reason: &str| Skipped {
            glyph: base.name.clone(),
            reason: reason.into(),
        };
        if !font.full_width(&base) {
            change.skipped.push(skip(
                "set proportional, not on the em: a mark narrow on the line stands as it is in a column",
            ));
            continue;
        }
        let name = form_name(&base.name);
        let expected = Some(Alternate {
            of: base.name.clone(),
            feature: AlternateFeature::Vert,
            language: None,
        });
        let existing = scratch.glyphs.get(&name).cloned();
        if let Some(existing) = &existing {
            if existing.alternate != expected {
                change.skipped.push(Skipped {
                    glyph: name,
                    reason: "a glyph of this name is already something else; rename or delete it"
                        .into(),
                });
                continue;
            }
            if !is_derived_form(existing) {
                change.kept.push(name);
                continue;
            }
        }
        let Some(form) = derived_form(&scratch, &base, kind)? else {
            change.skipped.push(skip(
                "nothing drawn yet: draw it, or `glyph derive` the template's, and run `font vertical on` again",
            ));
            continue;
        };
        match existing {
            Some(there) if same_form(&there, &form) => {
                change.already.push(name);
                continue;
            }
            Some(_) => change.redrawn.push(name),
            None => change.made.push(name),
        }
        scratch.insert_glyph(form.clone());
        ops.push(Op::RestoreGlyph { glyph: form });
    }
    change.changed = !ops.is_empty();
    let op = change.changed.then(|| Op::Batch {
        label: Some("vertical text on".into()),
        ops,
    });
    Ok((op, change))
}

/// `font vertical off`: remove the derived vertical forms and the vertical
/// metrics, as one undo step; a form drawn by hand stays. `None` as the op
/// when the font is already in that state.
pub fn vertical_off_op(font: &Font) -> (Option<Op>, VerticalChange) {
    let mut change = VerticalChange {
        vertical: false,
        changed: false,
        metrics: None,
        made: Vec::new(),
        redrawn: Vec::new(),
        already: Vec::new(),
        removed: Vec::new(),
        kept: Vec::new(),
        skipped: Vec::new(),
    };
    let mut ops = Vec::new();
    for glyph in font.ordered_glyphs().filter(|g| {
        g.alternate
            .as_ref()
            .is_some_and(|a| a.feature == AlternateFeature::Vert)
    }) {
        if is_derived_form(glyph) {
            change.removed.push(glyph.name.clone());
            ops.push(Op::DeleteGlyph {
                name: glyph.name.clone(),
            });
        } else {
            change.kept.push(glyph.name.clone());
        }
    }
    // The pairs that a column kerns are named by the forms in it, and no
    // column sets them once the font is no longer vertical.
    ops.extend(crate::vertical_kerning::clear_ops(font));
    if font.vertical {
        ops.push(Op::SetVertical { on: false });
    }
    change.changed = !ops.is_empty();
    let op = change.changed.then(|| Op::Batch {
        label: Some("vertical text off".into()),
        ops,
    });
    (op, change)
}

/// Apply `Op::SetVertical`: the flag, and the op that puts it back.
pub(crate) fn set_vertical(font: &mut Font, on: bool) -> (Reply, Op) {
    let prev = std::mem::replace(&mut font.vertical, on);
    (
        Reply::Changed { glyphs: vec![] },
        Op::SetVertical { on: prev },
    )
}

/// A derived vertical form follows the glyph it is made from: when that
/// glyph changes (its drawing, its advance, its pen), the form is derived
/// again in the same change, so its placement is read off the glyph as it
/// is now. The part itself was already drawn again with the old placement
/// (`redraw_users`); this function moves it to where the new drawing
/// places it.
/// The inverse needs nothing extra: undoing the change derives the form
/// again the same way.
pub(crate) fn follow(font: &mut Font, op: &Op, reply: Reply) -> Reply {
    let reply = follow_forms(font, op, reply);
    // A proportional advance is read off the drawing too, including the
    // forms' drawings: it is derived again from the drawing as it is now.
    crate::proportional::follow(font, op, reply)
}

/// [`follow`] for the vertical forms.
fn follow_forms(font: &mut Font, op: &Op, reply: Reply) -> Reply {
    if !font.vertical || matches!(op, Op::Batch { .. }) {
        return reply;
    }
    let changed: Vec<String> = match &reply {
        Reply::Changed { glyphs } => glyphs.clone(),
        Reply::Glyph { glyph } => vec![glyph.name.clone()],
    };
    let mut redrawn = Vec::new();
    for name in &changed {
        let Some(base) = font.glyphs.get(name).cloned() else {
            continue;
        };
        let Some(kind) = form_kind(&base).filter(|_| base.alternate.is_none()) else {
            continue;
        };
        let form_name = form_name(name);
        let Some(existing) = font.glyphs.get(&form_name) else {
            continue;
        };
        if !is_derived_form(existing) || !font.full_width(&base) {
            continue;
        }
        let Ok(Some(form)) = derived_form(font, &base, kind) else {
            continue;
        };
        if same_form(existing, &form) && existing.outline == form.outline {
            continue;
        }
        font.insert_glyph(form);
        redrawn.push(form_name);
    }
    match reply {
        Reply::Changed { mut glyphs } if !redrawn.is_empty() => {
            for name in redrawn {
                if !glyphs.contains(&name) {
                    glyphs.push(name);
                }
            }
            Reply::Changed { glyphs }
        }
        other => other,
    }
}

// Why not the CLI or the UI: the CLI shows which characters take which vertical form only
// through the forms that it makes. These tests check the edges of the table, and the quarter
// turn on a point, which no picture shows exactly.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn brackets_turn_and_full_stops_move_while_letters_stand() {
        for c in [
            '「', '」', '《', '』', '（', '】', 'ー', '〜', '—', '…', '：',
        ] {
            assert_eq!(vertical_form_of(c), Some(VerticalForm::Rotated), "{c}");
        }
        for c in ['。', '、', '，'] {
            assert_eq!(vertical_form_of(c), Some(VerticalForm::UpperRight), "{c}");
        }
        for c in ['字', 'あ', '！', '？', 'a', '"', '(', '.'] {
            assert_eq!(vertical_form_of(c), None, "{c}");
        }
    }

    // The turn through which a column is read is internal. What the
    // turn reads is checked through `kern auto --vertical` and `font
    // proportional on`. The turn itself is checked on a box here, where a
    // number is exact.
    #[test]
    fn a_turned_glyph_reads_the_top_of_its_cell_as_the_start_of_a_line() {
        let font = Font::new("T", "Regular", crate::Metrics::default());
        let mut g = Glyph::new("x", vec!['あ'], 1000.0);
        // Ink from 100 to 300 across, 400 to 700 up; the cell's top is the
        // ascender (750), its foot 250 under the baseline.
        g.outline = vec![crate::model::Contour {
            path: crate::model::SvgPath::new("M100 400 L300 400 L300 700 L100 700 Z"),
        }];
        let t = turned(&font, &g).unwrap().unwrap();
        assert_eq!(t.advance, 1000.0);
        let b = ink_of(&t).unwrap().unwrap();
        // 50 of white above the ink, 650 under it; across is now up.
        assert!(
            (b.x0 - 50.0).abs() < 1e-9 && (b.x1 - 350.0).abs() < 1e-9,
            "{b:?}"
        );
        assert!(
            (b.y0 - 100.0).abs() < 1e-9 && (b.y1 - 300.0).abs() < 1e-9,
            "{b:?}"
        );
    }

    #[test]
    fn a_quarter_turn_about_the_em_box_centre_sends_the_top_right_to_the_bottom_right() {
        let font = Font::new("T", "Regular", crate::Metrics::default());
        let mut base = Glyph::new("x", vec!['《'], 1000.0);
        base.advance = 1000.0;
        let a = form_transform(&font, &base, VerticalForm::Rotated)
            .unwrap()
            .unwrap();
        // The centre is (500, 250) in the default metrics (750, −250).
        let p = a * kurbo::Point::new(500.0, 250.0);
        assert!((p.x - 500.0).abs() < 1e-9 && (p.y - 250.0).abs() < 1e-9);
        let p = a * kurbo::Point::new(640.0, 710.0);
        assert!(
            (p.x - 960.0).abs() < 1e-9 && (p.y - 110.0).abs() < 1e-9,
            "{p:?}"
        );
    }
}
