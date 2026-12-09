//! Vertical kerning (`vkrn`): the pairs in a column of kana, kerned from top
//! to bottom.
//!
//! On a line, a pair is a left glyph and a right one. In a column, a pair is
//! the glyph above and the glyph below. The measure here is the line's own
//! measure, turned a quarter turn. Each glyph in a column (its vertical form
//! where it has one) is turned so that the top of its cell is the start of a
//! line and its foot is the end ([`crate::vertical::turned`]). The measure
//! then reads the white between the foot of the ink above and the top of the
//! ink below, row by row across the column. It reads that white through the
//! same cone and to the same depth as the kerning measure on a line. It also
//! weighs the white the same way: all of a narrow white, and less and less of
//! a wide one.
//!
//! The target is the white between two flat stems spaced by the style's rule,
//! as for two straight stems on a line. A pair with more white than that is
//! closed by a fraction of the difference. It is never closed so far that its
//! ink comes nearer, anywhere, than half that white.
//!
//! Only the pairs that occur in vertical text are kerned: a kana above or below
//! a kana, and a kana beside a mark of punctuation. An ideograph stands on the
//! grid. Two marks of punctuation that meet are left to `vhal`, as on a line
//! they are left to `halt`, and the kerning policy leaves two marks alone.
//!
//! The contradiction: kana stand on the em down a column, so the grid leaves
//! no white to kern. Yet a column of kana set tight needs its pairs kerned.
//! Japanese fonts resolve this by the features that are turned on, and so
//! does this module. The pairs are measured in the cells that proportional
//! setting gives them (`vpal`, [`crate::proportional`]). So `vpal` and `vkrn`
//! together set the same column that the measure read. `vkrn` alone, on the
//! em grid, never brings ink nearer than that column does. No setting is
//! added: the features that the text engine is asked for decide the result.
//!
//! `kern auto --vertical` measures every pair and keeps the table on the font,
//! as one undo step. The build writes the table as `vkrn`. `layout --vertical`
//! and `render text --vertical` use the table to set the column.
//!
//! A pair kerned by hand belongs to the person, and the measure keeps it. Such
//! a pair comes from `kern set --vertical`, or from a measured pair cleared to
//! 0 by `kern delete --vertical`. Once the table holds a pair that the measure
//! kerned, the table follows the drawings, as a line's kerning follows the
//! shapes. When a change redraws a glyph in a column (its drawing, its pen,
//! its proportional cell), loveletter measures that glyph's pairs again. It
//! does so in the same change and the same undo step ([`fold_follow`]), so the
//! table never goes stale.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::kern_profiles::Band;
use crate::model::{AlternateFeature, Font, Glyph, Kerning};
use crate::ops::{Op, Reply};
use crate::proportional::{ProportionalAdvance, kana_char, punctuation_char, takes_one};
use crate::spacing::{FLAT_STEMS_APART, NEAREST_SHARE, open_white, seen_white};
use crate::{Error, ErrorCode, Result};

/// The fraction of a pair's white beyond the target that its kern removes:
/// half, as the measure removes from a pair of capitals.
const SHARE: f64 = 0.5;

/// The smallest kern kept, as a fraction of the em. A smaller kern is a change
/// that no reader of a column would notice.
const SMALLEST: f64 = 0.02;

/// The most that a pair is kerned, as a fraction of the em.
const MOST: f64 = 0.3;

/// The distance between rows across a column, as a fraction of the em.
const ROW: f64 = 0.005;

/// How far past the rows where both glyphs have ink the measure still reads a
/// pair, in pen widths. Ink that reaches past the end of the other glyph is
/// still beside it.
const MARGIN: f64 = 1.0;

/// The near point of a pair's white (its tenth percentile across the
/// column) keeps at least this fraction of the target, as on a line.
const NEAR_FLOOR: f64 = 0.8;

/// One glyph as the measure reads it in a column: the white above and under
/// its ink on every row across the column, in its proportional cell.
struct Read {
    /// `[foot, top]`: the distance from the cell's foot (its top) to the
    /// lowest (highest) ink, row by row; `None` on a row without ink.
    edges: [Vec<Option<f64>>; 2],
    /// `[foot, top]`: the white on each side, row by row, as the measure
    /// reads it (through its cone, to its depth).
    white: [Vec<f64>; 2],
    /// The first and last rows with ink.
    inked: (usize, usize),
    pen: f64,
    punctuation: bool,
}

/// The rows across which the measure reads a column: a quarter em on either
/// side of the cell, [`ROW`] of the em apart.
fn band(font: &Font) -> Band {
    let em = f64::from(font.metrics.upm.max(1));
    let step = (em * ROW).max(1.0);
    Band {
        bottom: -em / 4.0,
        rows: (1.5 * em / step).ceil() as usize,
        step,
    }
}

/// The proportional cell that a glyph is measured in: the cell that it
/// carries, else the cell that the rule gives it now.
fn cell(font: &Font, glyph: &Glyph) -> Result<Option<ProportionalAdvance>> {
    match font.proportional.get(&glyph.name) {
        Some(p) => Ok(Some(*p)),
        None => crate::proportional::derive(font, glyph),
    }
}

/// Read `glyph` for the column: `None` without ink.
fn read(font: &Font, glyph: &Glyph, band: &Band) -> Result<Option<Read>> {
    let Some(turned) = crate::vertical::turned(font, glyph)? else {
        return Ok(None);
    };
    let Some(profile) = crate::kern_profiles::profile_of(&turned, band)? else {
        return Ok(None);
    };
    let Some(p) = cell(font, glyph)? else {
        return Ok(None);
    };
    let em = crate::vertical::vertical_metrics(font).advance;
    // In the proportional cell the ink rises by `rise`, so its top white
    // is that much less, and the foot is the cell's height below the top.
    let [foot, top] = profile.sides(band.rows);
    let shift = |edges: Vec<Option<f64>>, by: f64| -> Vec<Option<f64>> {
        edges.into_iter().map(|e| e.map(|e| e + by)).collect()
    };
    let foot = shift(foot, p.height - em + p.rise);
    let top = shift(top, -p.rise);
    let rows: Vec<usize> = (0..band.rows).filter(|i| top[*i].is_some()).collect();
    let (Some(first), Some(last)) = (rows.first(), rows.last()) else {
        return Ok(None);
    };
    let pen = font.pen_of(glyph).width;
    let white = [open_white(&foot, pen), open_white(&top, pen)];
    let chars = match &glyph.alternate {
        Some(a) => font
            .glyphs
            .get(&a.of)
            .map(|b| b.unicodes.clone())
            .unwrap_or_default(),
        None => glyph.unicodes.clone(),
    };
    Ok(Some(Read {
        edges: [foot, top],
        white,
        inked: (*first, *last),
        pen,
        punctuation: !chars.iter().any(|c| kana_char(*c))
            && chars.iter().any(|c| punctuation_char(*c)),
    }))
}

/// The glyph that a column holds for `base`: its vertical form where the font
/// has one.
fn column_glyph<'a>(font: &'a Font, base: &'a Glyph) -> &'a Glyph {
    font.glyphs
        .get(&crate::vertical::form_name(&base.name))
        .unwrap_or(base)
}

/// The glyphs that vertical kerning pairs, as a column holds them: every kana
/// and mark of punctuation on the em, in its vertical form where it has one,
/// in glyph order.
pub fn column_glyphs(font: &Font) -> Vec<&Glyph> {
    font.ordered_glyphs()
        .filter(|g| g.alternate.is_none() && takes_one(font, g))
        .map(|g| column_glyph(font, g))
        .collect()
}

/// The white that the eye sees across the column with `kern` applied, in the
/// open part of a pair and at its near point. The open part is the mean of
/// the whites from the median to the 75th percentile. The near point is the
/// tenth percentile.
fn seen_at(whites: &[f64], kern: f64, pen: f64) -> (f64, f64) {
    let n = whites.len();
    let at = |q: f64| ((n as f64 - 1.0) * q).round() as usize;
    let (lo, hi) = (at(0.5), at(0.75).max(at(0.5)));
    let open = whites[lo..=hi]
        .iter()
        .map(|w| seen_white(w + kern, pen))
        .sum::<f64>()
        / (hi - lo + 1) as f64;
    (open, seen_white(whites[at(0.1)] + kern, pen))
}

/// The kern of `upper` above `lower`, as the measure gives it when turned a
/// quarter turn. `None` for a pair that the measure leaves alone.
fn pair_kern(upper: &Read, lower: &Read, em: f64) -> Option<f64> {
    if upper.punctuation && lower.punctuation {
        return None;
    }
    let pen = (upper.pen + lower.pen) / 2.0;
    let margin = (MARGIN * pen / (em * ROW).max(1.0)).round() as usize;
    let from = upper.inked.0.max(lower.inked.0).saturating_sub(margin);
    let to =
        (upper.inked.1.min(lower.inked.1) + margin).min(upper.white[0].len().saturating_sub(1));
    if from > to {
        return None;
    }
    let mut whites: Vec<f64> = (from..=to)
        .map(|i| upper.white[0][i] + lower.white[1][i])
        .filter(|w| w.is_finite())
        .collect();
    if whites.is_empty() {
        return None;
    }
    whites.sort_by(f64::total_cmp);
    let stems = FLAT_STEMS_APART * pen;
    let target = seen_white(stems, pen);
    let (open, _) = seen_at(&whites, 0.0, pen);
    if open <= target {
        return None;
    }
    // Find the kern that brings the open part to the target, and stop where
    // the near point would fall under its floor. Both values only grow with
    // the kern, so a bisection finds it.
    let fits = |k: f64| {
        let (open, near) = seen_at(&whites, k, pen);
        open >= target && near >= NEAR_FLOOR * target
    };
    let (mut lo, mut hi) = (-MOST * em, 0.0);
    if fits(lo) {
        hi = lo;
    } else {
        for _ in 0..30 {
            let mid = (lo + hi) / 2.0;
            if fits(mid) {
                hi = mid;
            } else {
                lo = mid;
            }
        }
    }
    let mut kern = SHARE * hi;
    // Never nearer anywhere than the clearance: half the stems' white.
    let nearest = (from..=to)
        .filter_map(|i| Some(upper.edges[0][i]? + lower.edges[1][i]?))
        .fold(f64::INFINITY, f64::min);
    if nearest.is_finite() {
        kern = kern.max((NEAREST_SHARE * stems - nearest).min(0.0));
    }
    // Rounded toward zero, so the clearance holds.
    let kern = (kern / 5.0).ceil() * 5.0;
    if kern.abs() < SMALLEST * em {
        return None;
    }
    Some(kern)
}

/// What `kern auto --vertical` did.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct VerticalKerning {
    /// Whether anything changed: `false` when the table already matched what
    /// the measure gives, and then no undo step was added.
    pub changed: bool,
    /// The glyphs in a column that were paired.
    pub glyphs: usize,
    /// The pairs measured: every glyph above every other, except a pair of two
    /// marks of punctuation.
    pub measured: usize,
    /// The pairs kerned.
    pub kerned: usize,
    /// Pairs set or changed, and taken away, by this run.
    pub set: usize,
    pub removed: usize,
    /// Pairs kerned by hand, which the run kept as they are.
    pub kept: usize,
    /// The white between two flat stems spaced by the style's rule, in font
    /// units. The measure compares each pair against it.
    pub target: f64,
    /// The pairs kerned hardest, `(upper, lower, kern)`, at most a dozen.
    pub strongest: Vec<(String, String, f64)>,
    /// What the run measured in, as `kern auto` names it.
    pub cells: String,
}

/// Every pair in vertical text, kerned by the measure turned a quarter turn,
/// as the table that it makes: upper glyph to lower glyph to kern.
pub fn measure(font: &Font) -> Result<(Kerning, usize, usize, f64)> {
    let band = band(font);
    let em = crate::vertical::vertical_metrics(font).advance;
    let glyphs = column_glyphs(font);
    let mut reads = Vec::new();
    for g in &glyphs {
        if let Some(r) = read(font, g, &band)? {
            reads.push((g.name.clone(), r));
        }
    }
    let mut table = Kerning::new();
    let mut measured = 0usize;
    for (upper, u) in &reads {
        for (lower, l) in &reads {
            if u.punctuation && l.punctuation {
                continue;
            }
            measured += 1;
            if let Some(kern) = pair_kern(u, l, em) {
                table
                    .entry(upper.clone())
                    .or_default()
                    .insert(lower.clone(), kern);
            }
        }
    }
    let pen = font.style.pen.width;
    Ok((table, reads.len(), measured, FLAT_STEMS_APART * pen))
}

/// `kern auto --vertical`: kern every pair in vertical text, as one undo step.
/// It replaces the table that the last run left. Refused in a font that is not
/// set vertically, where no column holds the pairs.
pub fn auto_kern_op(font: &Font) -> Result<(Option<Op>, VerticalKerning)> {
    if !font.vertical {
        return Err(Error::new(
            ErrorCode::Validation,
            "the font is not set vertically, so no column sets these pairs",
        )
        .with_hint(
            "Run `font vertical on` first: it derives the vertical forms the pairs are read with.",
        ));
    }
    let (mut table, glyphs, measured, target) = measure(font)?;
    // A pair kerned by hand belongs to the person: the run neither sets it nor
    // removes it.
    for (upper, lowers) in &font.vertical_hand_kerning {
        if let Some(row) = table.get_mut(upper) {
            for lower in lowers {
                row.remove(lower);
            }
        }
    }
    table.retain(|_, row| !row.is_empty());
    let mut ops = Vec::new();
    let mut removed = 0usize;
    for (upper, row) in &font.vertical_kerning {
        for lower in row.keys() {
            if !font.vertically_kerned_by_hand(upper, lower)
                && table.get(upper).and_then(|r| r.get(lower)).is_none()
            {
                removed += 1;
                ops.push(unset(upper, lower));
            }
        }
    }
    let mut set = 0usize;
    let mut all = Vec::new();
    for (upper, row) in &table {
        for (lower, value) in row {
            all.push((upper.clone(), lower.clone(), *value));
            if kern_held(font, upper, lower) != Some(*value) {
                set += 1;
                ops.push(Op::SetVerticalKern {
                    upper: upper.clone(),
                    lower: lower.clone(),
                    value: Some(*value),
                    by_hand: false,
                });
            }
        }
    }
    all.sort_by(|a, b| {
        a.2.total_cmp(&b.2)
            .then_with(|| (&a.0, &a.1).cmp(&(&b.0, &b.1)))
    });
    all.truncate(12);
    let report = VerticalKerning {
        changed: !ops.is_empty(),
        glyphs,
        measured,
        kerned: table.values().map(BTreeMap::len).sum(),
        set,
        removed,
        kept: hand_pairs(font),
        target,
        strongest: all,
        cells: if font.proportional.is_empty() {
            "proportional cells the rule gives (`font proportional on` keeps them, for `vpal`)"
                .into()
        } else {
            "the proportional cells the font carries (`vpal`)".into()
        },
    };
    let op = report.changed.then(|| Op::Batch {
        label: Some("kern vertically by measure".into()),
        ops,
    });
    Ok((op, report))
}

/// The op that removes the whole vertical kerning table. `font vertical off`
/// removes it together with the forms that the table names.
pub(crate) fn clear_ops(font: &Font) -> Vec<Op> {
    font.vertical_kerning
        .iter()
        .flat_map(|(upper, row)| row.keys().map(move |lower| unset(upper, lower)))
        .collect()
}

/// The op that removes the pair's kern, and the mark that it was kerned by
/// hand.
fn unset(upper: &str, lower: &str) -> Op {
    Op::SetVerticalKern {
        upper: upper.to_owned(),
        lower: lower.to_owned(),
        value: None,
        by_hand: false,
    }
}

/// The kern that the table holds for `upper` over `lower`, if it holds one.
fn kern_held(font: &Font, upper: &str, lower: &str) -> Option<f64> {
    font.vertical_kerning
        .get(upper)
        .and_then(|row| row.get(lower))
        .copied()
}

/// How many column pairs were kerned by hand.
pub fn hand_pairs(font: &Font) -> usize {
    font.vertical_hand_kerning
        .values()
        .map(std::collections::BTreeSet::len)
        .sum()
}

/// The kern between `upper` and the glyph `lower` under it in a column,
/// as the table holds it: 0 when the pair is not kerned.
pub fn kern_down(font: &Font, upper: &str, lower: &str) -> f64 {
    font.vertical_kerning
        .get(upper)
        .and_then(|row| row.get(lower))
        .copied()
        .unwrap_or(0.0)
}

/// Apply [`Op::SetVerticalKern`]: set the kern, or remove it with `None`.
/// Returns the op that restores the previous kern.
pub(crate) fn apply_set(
    font: &mut Font,
    upper: &str,
    lower: &str,
    value: Option<f64>,
    by_hand: bool,
) -> Result<(Reply, Op)> {
    if value.is_some_and(|v| !v.is_finite()) {
        return Err(Error::new(
            ErrorCode::Validation,
            "a vertical kern is a finite number of font units",
        ));
    }
    let was_by_hand = font.vertically_kerned_by_hand(upper, lower);
    if by_hand {
        font.vertical_hand_kerning
            .entry(upper.to_owned())
            .or_default()
            .insert(lower.to_owned());
    } else if let Some(lowers) = font.vertical_hand_kerning.get_mut(upper) {
        lowers.remove(lower);
        if lowers.is_empty() {
            font.vertical_hand_kerning.remove(upper);
        }
    }
    let prev = match value {
        Some(v) => font
            .vertical_kerning
            .entry(upper.to_owned())
            .or_default()
            .insert(lower.to_owned(), v),
        None => {
            let prev = font
                .vertical_kerning
                .get_mut(upper)
                .and_then(|row| row.remove(lower));
            if font
                .vertical_kerning
                .get(upper)
                .is_some_and(BTreeMap::is_empty)
            {
                font.vertical_kerning.remove(upper);
            }
            prev
        }
    };
    Ok((
        Reply::Changed { glyphs: vec![] },
        Op::SetVerticalKern {
            upper: upper.to_owned(),
            lower: lower.to_owned(),
            value: prev,
            by_hand: was_by_hand,
        },
    ))
}

/// Where each glyph stands in a column laid out as `layout` (a line with the
/// vertical forms on, see `render`'s `break_columns`). For each glyph, it
/// gives the top of its cell, in font units down from the column's top (0,
/// then negative). It also gives the kern that the table puts between the
/// glyph and the glyph above. The column's length comes with them. A mark
/// stands in its base's cell and is never kerned.
pub fn column_cells(font: &Font, layout: &crate::Layout) -> (Vec<(f64, f64)>, f64) {
    let em = crate::vertical::vertical_metrics(font).advance;
    let mut top = 0.0;
    let mut cell = 0.0;
    let mut above: Option<&str> = None;
    let mut cells = Vec::with_capacity(layout.glyphs.len());
    for glyph in &layout.glyphs {
        if glyph.advance <= 0.0 {
            cells.push((cell, 0.0));
            continue;
        }
        let kern = match (above, glyph.glyph.as_deref()) {
            (Some(upper), Some(lower)) => kern_down(font, upper, lower),
            _ => 0.0,
        };
        // A kern of the glyph above shortens its advance down the column.
        top -= kern;
        cell = top;
        cells.push((cell, kern));
        top -= em;
        above = glyph.glyph.as_deref();
    }
    (cells, -top)
}

/// The refusal for a column pair requested in a font that is not set
/// vertically.
fn not_vertical() -> Error {
    Error::new(
        ErrorCode::Validation,
        "the font is not set vertically, so no column sets these pairs",
    )
    .with_hint(
        "Run `font vertical on` first: it derives the vertical forms the pairs are read with.",
    )
}

/// The glyph that a column holds for `side`. The side is a glyph name, or a
/// character that the font has a glyph for. It is taken to its vertical form
/// where it has one, as `layout --vertical` sets it.
pub fn column_side(font: &Font, side: &str) -> Result<String> {
    let glyph = match font.glyphs.get(side) {
        Some(g) => g,
        None => {
            let mut chars = side.chars();
            let found = match (chars.next(), chars.next()) {
                (Some(c), None) => font
                    .ordered_glyphs()
                    .find(|g| g.alternate.is_none() && g.unicodes.contains(&c)),
                _ => None,
            };
            found.ok_or_else(|| {
                Error::new(
                    ErrorCode::NotFound,
                    format!("no glyph called {side}, nor one for that character"),
                )
                .with_hint("Name a glyph (`glyph list`) or type one character the font has.")
            })?
        }
    };
    Ok(column_glyph(font, glyph).name.clone())
}

/// `kern set <upper> <lower> <value> --vertical`: kern the pair by hand,
/// so that the measure keeps it. The sides are what [`column_side`] reads.
/// Returns the op, and the pair as named in the column.
pub fn hand_set_op(
    font: &Font,
    upper: &str,
    lower: &str,
    value: f64,
) -> Result<(Op, (String, String))> {
    if !font.vertical {
        return Err(not_vertical());
    }
    if !value.is_finite() {
        return Err(Error::new(
            ErrorCode::Validation,
            "a vertical kern is a finite number of font units",
        ));
    }
    let (upper, lower) = (column_side(font, upper)?, column_side(font, lower)?);
    let op = Op::SetVerticalKern {
        upper: upper.clone(),
        lower: lower.clone(),
        value: Some(value),
        by_hand: true,
    };
    Ok((op, (upper, lower)))
}

/// What `kern delete --vertical` does to a pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum VerticalClear {
    /// The pair was kerned by hand. Its value is removed, and the measure's
    /// value returns (none, when the measure leaves the pair alone or the
    /// table does not follow the drawings).
    HandedBack,
    /// The measure kerned the pair. The pair now stays at 0 as a hand pair,
    /// which the measure keeps. Clearing it again returns it to the measure.
    HeldAtZero,
}

/// What [`clear_op`] returns: the op, what it does, and the pair as named in
/// the column, with the glyph above first.
pub type Cleared = (Op, VerticalClear, (String, String));

/// `kern delete <upper> <lower> --vertical`: a hand pair goes back to the
/// measure, and a measured pair stays at 0 as a hand pair. `None` when the
/// pair is not kerned at all. Returns the op, what it does, and the pair as
/// named in the column.
pub fn clear_op(font: &Font, upper: &str, lower: &str) -> Result<Option<Cleared>> {
    let (upper, lower) = (column_side(font, upper)?, column_side(font, lower)?);
    let held = kern_held(font, &upper, &lower);
    let op = if font.vertically_kerned_by_hand(&upper, &lower) {
        let measured = if follows(font) {
            measure_pair(font, &upper, &lower)?
        } else {
            None
        };
        (
            Op::SetVerticalKern {
                upper: upper.clone(),
                lower: lower.clone(),
                value: measured,
                by_hand: false,
            },
            VerticalClear::HandedBack,
        )
    } else if held.is_some() {
        (
            Op::SetVerticalKern {
                upper: upper.clone(),
                lower: lower.clone(),
                value: Some(0.0),
                by_hand: true,
            },
            VerticalClear::HeldAtZero,
        )
    } else {
        return Ok(None);
    };
    Ok(Some((op.0, op.1, (upper, lower))))
}

/// The measure's kern for one pair, as `kern auto --vertical` gives it:
/// `None` for a pair that it leaves alone.
fn measure_pair(font: &Font, upper: &str, lower: &str) -> Result<Option<f64>> {
    let band = band(font);
    let em = crate::vertical::vertical_metrics(font).advance;
    let (Some(u), Some(l)) = (font.glyphs.get(upper), font.glyphs.get(lower)) else {
        return Ok(None);
    };
    if !takes_one(font, u) || !takes_one(font, l) {
        return Ok(None);
    }
    let (Some(u), Some(l)) = (read(font, u, &band)?, read(font, l, &band)?) else {
        return Ok(None);
    };
    Ok(pair_kern(&u, &l, em))
}

/// Whether the column table follows the drawings. It does when the font is
/// set vertically and the table holds a pair that the measure kerned (`kern
/// auto --vertical` made it). A table that holds only hand pairs stays as it is.
pub fn follows(font: &Font) -> bool {
    font.vertical
        && font.vertical_kerning.iter().any(|(upper, row)| {
            row.keys()
                .any(|lower| !font.vertically_kerned_by_hand(upper, lower))
        })
}

fn flat<'a>(op: &'a Op, out: &mut Vec<&'a Op>) {
    match op {
        Op::Batch { ops, .. } => ops.iter().for_each(|o| flat(o, out)),
        other => out.push(other),
    }
}

/// The glyphs in a column whose reading changed under `op`, which took the
/// font from `before` to `after`. A glyph's reading changes with its drawing,
/// its pen or its proportional cell. Every glyph counts when the metrics, the
/// style or a script's style changed.
fn redrawn(before: &Font, after: &Font) -> Vec<String> {
    let whole = before.metrics != after.metrics
        || before.style != after.style
        || before.script_styles != after.script_styles;
    column_glyphs(after)
        .into_iter()
        .filter(|g| {
            whole
                || before.glyphs.get(&g.name) != Some(*g)
                || before.proportional.get(&g.name) != after.proportional.get(&g.name)
        })
        .map(|g| g.name.clone())
        .collect()
}

/// The ops that bring the column table of `after` in line with the drawings,
/// once `op` took the font there from `before`:
/// - each redrawn glyph's pairs are measured again, above and below every
///   other glyph in a column;
/// - the measured pairs of a glyph that no column holds any more are removed.
///
/// Hand pairs stay. Nothing when the table does not follow (see [`follows`]),
/// or for a change that sets the table or the font's vertical setting itself.
pub(crate) fn follow_ops(before: &Font, after: &Font, op: &Op) -> Result<Vec<Op>> {
    if !follows(after) {
        return Ok(Vec::new());
    }
    let mut ops = Vec::new();
    flat(op, &mut ops);
    if ops
        .iter()
        .any(|o| matches!(o, Op::SetVerticalKern { .. } | Op::SetVertical { .. }))
    {
        return Ok(Vec::new());
    }
    let changed = redrawn(before, after);
    let column: std::collections::BTreeSet<String> = column_glyphs(after)
        .into_iter()
        .map(|g| g.name.clone())
        .collect();
    let mut out = Vec::new();
    // A measured pair that names a glyph that no column holds now.
    for (upper, row) in &after.vertical_kerning {
        for lower in row.keys() {
            if !after.vertically_kerned_by_hand(upper, lower)
                && (!column.contains(upper) || !column.contains(lower))
            {
                out.push(unset(upper, lower));
            }
        }
    }
    if changed.is_empty() {
        return Ok(out);
    }
    let band = band(after);
    let em = crate::vertical::vertical_metrics(after).advance;
    let mut reads = BTreeMap::new();
    for g in column_glyphs(after) {
        if let Some(r) = read(after, g, &band)? {
            reads.insert(g.name.clone(), r);
        }
    }
    let changed: std::collections::BTreeSet<&String> = changed.iter().collect();
    let mut want = |upper: &String, lower: &String| {
        if after.vertically_kerned_by_hand(upper, lower) {
            return;
        }
        let measured = match (reads.get(upper), reads.get(lower)) {
            (Some(u), Some(l)) => pair_kern(u, l, em),
            _ => None,
        };
        if measured != kern_held(after, upper, lower) {
            out.push(Op::SetVerticalKern {
                upper: upper.clone(),
                lower: lower.clone(),
                value: measured,
                by_hand: false,
            });
        }
    };
    for upper in &column {
        for lower in &column {
            if changed.contains(upper) || changed.contains(lower) {
                want(upper, lower);
            }
        }
    }
    Ok(out)
}

/// Where the column table follows the drawings, measure again what the change
/// `op` redrew, and merge that into the change. `op` took the font from
/// `before` to what `font` is now. The entry's op then replays both, and its
/// inverse reverts both, so undo is exact. Returns `(op, inverse)`, unchanged
/// when nothing follows.
pub(crate) fn fold_follow(before: &Font, font: &mut Font, op: Op, inverse: Op) -> Result<(Op, Op)> {
    let plan = follow_ops(before, font, &op)?;
    if plan.is_empty() {
        return Ok((op, inverse));
    }
    let mut back = Vec::with_capacity(plan.len() + 1);
    for kern_op in &plan {
        let (_, inv) = crate::ops::apply(font, kern_op)?;
        back.push(inv);
    }
    back.reverse();
    back.push(inverse);
    let label = Some(op.summary());
    let mut ops = Vec::with_capacity(plan.len() + 1);
    ops.push(op);
    ops.extend(plan);
    Ok((
        Op::Batch {
            label: label.clone(),
            ops,
        },
        Op::Batch { label, ops: back },
    ))
}

/// How many kerned pairs a column laid out as `layout` holds: the pairs of
/// glyphs one above the other whose kern is not 0.
pub fn column_pairs(font: &Font, layout: &crate::Layout) -> usize {
    column_cells(font, layout)
        .0
        .iter()
        .filter(|(_, kern)| *kern != 0.0)
        .count()
}

/// The features that the text requests, plus the vertical forms that a column
/// of text turns on, and nothing else. The layout of a column is requested
/// with these features.
pub fn with_vert(features: &[AlternateFeature]) -> Vec<AlternateFeature> {
    let mut on = features.to_vec();
    if !on.contains(&AlternateFeature::Vert) {
        on.push(AlternateFeature::Vert);
    }
    on
}

/// The feature code for `vkrn`, read off the table: the kern on the upper
/// glyph's advance down the column. Where pairs share values, the glyphs are
/// gathered into classes, as `kern` does for a line:
/// - the glyphs below that every glyph above kerns alike form one class;
/// - the glyphs above that kern every such class alike form one class.
///
/// So the classes never overlap and state exactly what the pairs state. The
/// code uses the classes when that takes fewer lines, else one pair
/// positioning per pair. A kern of 0 is left out, because it moves nothing.
/// Empty when the font has no vertical kerning or is not set vertically.
pub fn feature_code(font: &Font) -> String {
    if !font.vertical || font.vertical_kerning.is_empty() {
        return String::new();
    }
    let mut pairs: BTreeMap<&str, BTreeMap<&str, i64>> = BTreeMap::new();
    for (upper, row) in &font.vertical_kerning {
        if !font.glyphs.contains_key(upper) {
            continue;
        }
        for (lower, value) in row {
            let value = value.round() as i64;
            if value != 0 && font.glyphs.contains_key(lower) {
                pairs.entry(upper).or_default().insert(lower, value);
            }
        }
    }
    let count: usize = pairs.values().map(BTreeMap::len).sum();
    if count == 0 {
        return String::new();
    }
    // The glyphs below, gathered by how every glyph above kerns them.
    let mut below: BTreeMap<Vec<(&str, i64)>, Vec<&str>> = BTreeMap::new();
    {
        let mut by_lower: BTreeMap<&str, Vec<(&str, i64)>> = BTreeMap::new();
        for (upper, row) in &pairs {
            for (lower, value) in row {
                by_lower.entry(lower).or_default().push((upper, *value));
            }
        }
        for (lower, column) in by_lower {
            below.entry(column).or_default().push(lower);
        }
    }
    let below: Vec<Vec<&str>> = below.into_values().collect();
    let class_of: BTreeMap<&str, usize> = below
        .iter()
        .enumerate()
        .flat_map(|(i, members)| members.iter().map(move |m| (*m, i)))
        .collect();
    // The glyphs above, gathered by how they kern each class below.
    let mut above: BTreeMap<BTreeMap<usize, i64>, Vec<&str>> = BTreeMap::new();
    for (upper, row) in &pairs {
        let cells: BTreeMap<usize, i64> = row
            .iter()
            .filter_map(|(lower, value)| Some((*class_of.get(lower)?, *value)))
            .collect();
        above.entry(cells).or_default().push(upper);
    }
    let cells: usize = above.keys().map(BTreeMap::len).sum();
    let mut out = String::new();
    if cells + above.len() + below.len() < count {
        for (i, members) in below.iter().enumerate() {
            out.push_str(&format!(
                "@vkrn_below_{} = [{}];\n",
                i + 1,
                members.join(" ")
            ));
        }
        for (i, members) in above.values().enumerate() {
            out.push_str(&format!(
                "@vkrn_above_{} = [{}];\n",
                i + 1,
                members.join(" ")
            ));
        }
        out.push_str("feature vkrn {\n");
        for (i, row) in above.keys().enumerate() {
            for (class, value) in row {
                out.push_str(&format!(
                    "    pos @vkrn_above_{} @vkrn_below_{} <0 0 0 {value}>;\n",
                    i + 1,
                    class + 1
                ));
            }
        }
    } else {
        out.push_str("feature vkrn {\n");
        for (upper, row) in &pairs {
            for (lower, value) in row {
                out.push_str(&format!("    pos {upper} {lower} <0 0 0 {value}>;\n"));
            }
        }
    }
    out.push_str("} vkrn;\n");
    out
}
