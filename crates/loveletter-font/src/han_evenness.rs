//! This module measures how even a Han set looks. It reads three things off
//! each character's outline:
//!
//! - the size of its face (字面);
//! - its colour: the fraction of its em cell that is ink;
//! - the openness of its centre (中宫).
//!
//! It compares the spread of face and colour across the set with what the
//! brief allows. From these numbers `font review` makes its remarks:
//! `face_off`, `too_dense`, `too_light`, `inner_space` where `font balance`
//! can space the parts apart, and `inner_space_closed` where the drawing
//! must change. `font even` levels the colour by giving each character its
//! own pen scale: a multiple of the style's pen width.
//!
//! A reader sees Han text as a line of equal cells, each a grey square. The
//! eye notices a character whose face is larger or smaller than its
//! neighbours' faces, and one that sets a darker or lighter grey. A
//! character of two strokes cannot carry the ink of one of twenty strokes at
//! the same pen. So a Han face gives each character its own pen scale within
//! a band, heavier for simple characters and lighter for dense ones
//! (`Glyph::pen_scale`). Outside that band a stroke vanishes or a counter
//! clogs at text size, and then the drawing must change, not the pen. The
//! band is fixed by the measurement, not by a setting. `font even` computes
//! every pen scale and reports a scale that it cannot reach as held at the
//! edge of the band.
//!
//! Colour is measured over the em cell, not over the face. A one-stroke
//! character fills its own narrow face, yet in the line it is the lightest
//! cell of all, and the pen scale must make up for that.

use std::sync::atomic::{AtomicBool, Ordering};

use kurbo::{Affine, BezPath, Rect, Shape};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::measure::{ink_runs_at_x, ink_runs_at_y};
use crate::model::{Font, Glyph, GlyphStatus, SvgPath};
use crate::ops::Op;
use crate::review::{Finding, Severity};
use crate::{Error, ErrorCode, Result};

/// The fraction of the em that a full character's face takes, per axis: the
/// band that a text face is drawn to (an ink face of 90 to 92 per cent of
/// the em).
pub const FACE_BAND: (f64, f64) = (0.90, 0.92);

/// An enclosed character (口 国 日) is drawn this much smaller than the
/// band, or it looks larger than its neighbours: about six per cent.
pub const BOXY_SHARE: f64 = 0.94;

/// How far a character's own pen may differ from the style's pen, either
/// way. Any thinner and a stroke vanishes at text size; any heavier and a
/// counter clogs. This floor protects the ink. A character whose narrowest
/// white needs a thinner pen goes below it, down to [`WHITE_SCALE_FLOOR`].
/// A character that is merely dark stays at the band's limit and is not
/// thinned further without a reason.
pub const PEN_SCALE_BAND: (f64, f64) = (0.8, 1.25);

/// The white that a character must keep between two strokes, as a fraction
/// of the em. With less white, the strokes look like one mass at text size.
/// About 0.4 px at 16 px.
pub const WHITE_FLOOR: f64 = 0.028;

/// How far a pen may be thinned to keep that white, below the ink band.
/// The band keeps a stroke from vanishing. A crowded character needs more
/// room than the band allows, and the white is the better reason to thin.
pub const WHITE_SCALE_FLOOR: f64 = 0.45;

/// The fraction of a character's scan lines that must be thin before it
/// counts as crowded. A clot is thin on most lines, a junction on a few.
pub const CROWDED_SHARE: f64 = 0.35;

/// How many ideographs `review` measures to take the set's medians from. A
/// sample spread across the set gives the same medians as the whole set,
/// and takes a second.
pub const REVIEW_SAMPLE: usize = 1200;

/// How far the colour may spread across the full characters (standard
/// deviation over the mean) and still look even. Hiragino Sans GB and
/// PingFang SC measure 0.18 to 0.19 by this measure, whichever characters
/// are chosen.
pub const COLOUR_SPREAD_LIMIT: f64 = 0.20;

/// How far the face area may spread across the full characters: the same
/// faces measure 0.06.
pub const FACE_SPREAD_LIMIT: f64 = 0.07;

/// A spread this far past its limit is more than the drawing explains, and
/// `font score` names it as the first problem to fix.
const FAR: f64 = 1.25;

/// Fewer ideographs than this are not a set: there is no median to compare
/// with.
const LEAST_SET: usize = 10;

/// A face this much larger than the set's face on either axis stands out.
/// One this much smaller on both axes looks like a small character in the
/// line.
pub(crate) const FACE_OVER: f64 = 0.05;
pub(crate) const FACE_UNDER: f64 = 0.10;

/// A character whose colour is this far from the set's median, either
/// way, makes a dark or a light spot in the line.
const COLOUR_OFF: f64 = 0.25;

/// A centre this much more closed than the set's median is a crowded one.
pub(crate) const INNER_CLOSED: f64 = 0.5;

/// Whether `font balance` can open a closed centre by spacing the glyph's
/// parts apart. That needs two or more components, or a component beside
/// the glyph's own strokes. A glyph that is drawn only in its own strokes
/// has no gap to open, so its closed centre needs a change to the drawing,
/// not to the spacing.
pub(crate) fn spaceable(glyph: &Glyph) -> bool {
    glyph.components.len() + usize::from(!glyph.strokes.is_empty()) >= 2
}

/// The smallest change of a pen scale that is worth making: a hundredth of
/// the pen. The eye cannot tell a smaller change apart, and this limit lets
/// `font even` come to rest.
const LEAST_STEP: f64 = 0.01;
/// How many rounds `font even` levels before it stops. Ink grows with the
/// pen nearly in step, so a glyph reaches its target within a round or two,
/// and the median settles as the set does.
const PASSES: usize = 6;

/// A face edge is a stroke when ink runs along this much of it.
const EDGE_INKED: f64 = 0.6;

/// Scan lines through the centre of the face for its openness.
const INNER_ROWS: usize = 24;

/// The measurements of one ideograph, as fractions of the em.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct HanGlyphMeasure {
    pub glyph: String,
    #[serde(rename = "char", default, skip_serializing_if = "Option::is_none")]
    pub ch: Option<char>,
    /// The width of the ink's bounding box, as a fraction of the em (字面率).
    pub face_width: f64,
    /// The height of the ink's bounding box, as a fraction of the em.
    pub face_height: f64,
    /// The face's area as a fraction of the em square: width times height.
    pub face: f64,
    /// The fraction of the em square that is ink: the grey that the cell
    /// sets.
    pub ink: f64,
    /// The fraction of the central ninth of the face that is white (中宫).
    pub inner_space: f64,
    /// Enclosed: ink runs along all four edges of the face (口 国 日), so
    /// the face is drawn smaller than an open character's.
    pub boxy: bool,
    /// The narrowest white between two strokes, as a fraction of the em.
    /// This number decides whether a character clots; its ink fraction
    /// cannot show that.
    #[serde(default)]
    pub white: f64,
    /// The pen that the glyph is drawn with, as a fraction of the em.
    #[serde(default)]
    pub pen: f64,
    /// The pen scale that the glyph is drawn with: a multiple of its style's
    /// pen.
    pub pen_scale: f64,
    /// Whether the expander derived the pen scale itself from the white
    /// between the strokes (no `glyph set-pen-scale` fixed one).
    #[serde(default)]
    pub derived: bool,
    /// The most pen scale that the glyph may be drawn at, when the person
    /// set one (`glyph set-pen-scale --at-most`). `font even` never goes
    /// above it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at_most: Option<f64>,
}

/// Whether `glyph` is an ideograph: one with a Han code point. The marks
/// of Han text are full width too, but the sets that they belong to have no
/// face or colour to level.
pub fn ideograph(glyph: &Glyph) -> bool {
    glyph
        .unicodes
        .iter()
        .any(|c| crate::score::script_of_char(*c) == Some("han"))
}

fn share(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

pub(crate) fn outline_path(glyph: &Glyph) -> Result<BezPath> {
    let mut all = BezPath::new();
    for c in &glyph.outline {
        all.extend(c.path.to_bezpath()?);
    }
    Ok(all)
}

/// The narrowest white between two strokes, over the face. A reader's eye
/// needs this white at text size, and the number decides whether a
/// character clots. The function scans across the face at many heights and
/// widths and measures the white between one ink run and the next. It
/// returns `None` where no two runs ever stand side by side (a single
/// stroke, an empty face).
///
/// The ink fraction cannot show this, which is why a crowded character can
/// pass the `too_dense` check: 重 and 垂 set the ordinary grey and still
/// have their strokes almost touching.
pub fn narrowest_white(path: &BezPath, face: kurbo::Rect) -> Option<f64> {
    // A character clots when the white between its strokes is thin on most
    // of its scan lines, not on a few. A junction, where two strokes meet,
    // is tight on the few lines that cross it, and that is the drawing
    // doing its job. So the measure takes the tightest white on each line
    // and returns the twentieth percentile of those. It returns `None`
    // unless a good fraction of the lines are thin. Otherwise a sparse
    // character with one junction would be thinned for nothing.
    let mut per_line: Vec<f64> = Vec::new();
    let steps = 40;
    for i in 0..=steps {
        let y = face.y0 + face.height() * i as f64 / steps as f64;
        if let Some(g) = gap_between(&crate::measure::ink_runs_at_y(path, y)) {
            per_line.push(g);
        }
    }
    for i in 0..=steps {
        let x = face.x0 + face.width() * i as f64 / steps as f64;
        if let Some(g) = gap_between(&crate::measure::ink_runs_at_x(path, x)) {
            per_line.push(g);
        }
    }
    if per_line.is_empty() {
        return None;
    }
    let lines = per_line.len() as f64;
    let thin = per_line.iter().filter(|g| **g < WHITE_FLOOR).count() as f64;
    if thin / lines < CROWDED_SHARE {
        return None;
    }
    per_line.sort_by(f64::total_cmp);
    let at = (lines * 0.2).floor() as usize;
    per_line.get(at.min(per_line.len() - 1)).copied()
}

/// The white between consecutive runs, ignoring the white outside them.
fn gap_between(runs: &[(f64, f64)]) -> Option<f64> {
    let mut least: Option<f64> = None;
    for pair in runs.windows(2) {
        let gap = pair[1].0 - pair[0].1;
        if gap > 0.0 {
            least = match least {
                Some(l) => Some(l.min(gap)),
                None => Some(gap),
            };
        }
    }
    least
}

/// The fraction of the face edge at `at` that ink runs along.
fn edge_share(runs: &[(f64, f64)], from: f64, to: f64) -> f64 {
    let covered: f64 = runs
        .iter()
        .map(|(a, b)| (b.min(to) - a.max(from)).max(0.0))
        .sum();
    covered / (to - from)
}

/// The measurements of an outline on an em of `em` units, drawn with a pen
/// `pen` wide (see [`HanGlyphMeasure`]); `None` for an empty outline.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PathMeasure {
    pub face_width: f64,
    pub face_height: f64,
    pub ink: f64,
    pub inner_space: f64,
    pub boxy: bool,
    /// The narrowest white between two strokes, as a fraction of the em.
    pub white: f64,
}

/// Measure one ideograph; `None` when it has no outline to measure.
pub fn measure_han_glyph(font: &Font, glyph: &Glyph) -> Result<Option<HanGlyphMeasure>> {
    if glyph.outline.is_empty() {
        return Ok(None);
    }
    let em = f64::from(font.metrics.upm);
    // The pen that the ink was drawn with. A character with no pen scale of
    // its own is drawn at the scale that its white needs. If the measure
    // read the style's pen for it instead, `font even` would thicken a
    // character that the expander had just thinned to its floor.
    let pen_scale = font.drawn_pen_scale(glyph)?;
    let pen = font.drawn_pen_of(glyph)?.width;
    Ok(
        measure_path(&outline_path(glyph)?, em, pen).map(|p| HanGlyphMeasure {
            glyph: glyph.name.clone(),
            ch: glyph.unicodes.first().copied(),
            face_width: p.face_width,
            face_height: p.face_height,
            face: share(p.face_width * p.face_height),
            ink: p.ink,
            inner_space: p.inner_space,
            boxy: p.boxy,
            white: p.white,
            pen: share(pen / em),
            pen_scale,
            derived: glyph.pen_scale.is_none(),
            at_most: glyph.most_pen_scale(),
        }),
    )
}

/// Measure an outline, whichever font it comes from. A shipping face read
/// from its file gets the same numbers as the font's own glyphs.
pub fn measure_path(path: &BezPath, em: f64, pen: f64) -> Option<PathMeasure> {
    let bbox = path.bounding_box();
    if !(bbox.width() > 0.0 && bbox.height() > 0.0) {
        return None;
    }
    // The outline is a union: its outer contours and its holes wind
    // against each other, so the signed area is the ink.
    let ink = path.area().abs() / (em * em);

    // The centre of the face: the middle cell of the nine-square grid.
    let (w, h) = (bbox.width(), bbox.height());
    let centre = Rect::new(
        bbox.x0 + w / 3.0,
        bbox.y0 + h / 3.0,
        bbox.x0 + 2.0 * w / 3.0,
        bbox.y0 + 2.0 * h / 3.0,
    );
    let mut covered = 0.0;
    for i in 0..INNER_ROWS {
        let y = centre.y0 + (i as f64 + 0.5) * centre.height() / INNER_ROWS as f64;
        covered += edge_share(&ink_runs_at_y(path, y), centre.x0, centre.x1);
    }
    let inner_space = 1.0 - covered / INNER_ROWS as f64;

    // Enclosed: a stroke runs along each edge of the face, and the face is
    // a box, not a bar.
    let inset = (pen * 0.5).min(w / 4.0).min(h / 4.0);
    let boxy = box_shaped(w / em, h / em)
        && [
            edge_share(&ink_runs_at_y(path, bbox.y1 - inset), bbox.x0, bbox.x1),
            edge_share(&ink_runs_at_y(path, bbox.y0 + inset), bbox.x0, bbox.x1),
            edge_share(&ink_runs_at_x(path, bbox.x0 + inset), bbox.y0, bbox.y1),
            edge_share(&ink_runs_at_x(path, bbox.x1 - inset), bbox.y0, bbox.y1),
        ]
        .iter()
        .all(|s| *s >= EDGE_INKED);

    // The white that the eye needs between one stroke and the next. A dense
    // character can keep the set's grey and still clot, so this white is
    // measured on its own, not inferred from the ink.
    let white = narrowest_white(path, bbox).map_or(0.0, |g| g / em);

    Some(PathMeasure {
        face_width: share(w / em),
        face_height: share(h / em),
        ink: share(ink),
        inner_space: share(inner_space),
        boxy,
        white: share(white),
    })
}

/// A face at least half an em each way: a box with a centre, not a bar
/// or a strip (一, 亻), whose centre is its one stroke.
fn box_shaped(face_width: f64, face_height: f64) -> bool {
    face_width >= 0.5 && face_height >= 0.5
}

/// Every drawn ideograph, measured, with the medians that the set is
/// compared with. The medians and the spreads come from the full characters
/// alone (a face at least half an em each way). A radical or a bar (冫 一)
/// is as light and as small as it is wherever it is drawn. Counting it
/// would make the set's evenness depend on which characters were chosen,
/// not on how they are drawn. Every ideograph is still measured, checked
/// and levelled.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct HanSet {
    pub glyphs: Vec<HanGlyphMeasure>,
    /// How many of them are full characters.
    pub full: usize,
    pub face_width: f64,
    pub face_height: f64,
    pub ink: f64,
    pub inner_space: f64,
    /// Where each glyph's measure stands in `glyphs`, for [`HanSet::get`].
    /// [`HanSet::settle`] builds it again each time the set is measured.
    places: std::collections::HashMap<String, usize>,
}

fn median(values: &mut [f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    values.sort_by(f64::total_cmp);
    let n = values.len();
    if n % 2 == 1 {
        values[n / 2]
    } else {
        (values[n / 2 - 1] + values[n / 2]) / 2.0
    }
}

/// Mean and spread (standard deviation over the mean) of `values`.
fn spread(values: &[f64]) -> (f64, f64) {
    let n = values.len() as f64;
    if n < 2.0 {
        return (values.first().copied().unwrap_or(0.0), 0.0);
    }
    let mean = values.iter().sum::<f64>() / n;
    let variance = values.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / n;
    let cv = if mean > 0.0 {
        variance.sqrt() / mean
    } else {
        0.0
    };
    (mean, cv)
}

impl HanSet {
    /// Measure the font's ideographs. The result is empty for a font
    /// without them, and cheap to compute for such a font: for a glyph that
    /// is not full width, the function only looks at its code points.
    pub fn of(font: &Font) -> Result<HanSet> {
        Self::of_reusing(font, |_| None)
    }

    /// [`HanSet::of`], where `kept` gives the measures of a glyph that an
    /// earlier review took and that still hold (see `remembered_review`).
    /// A glyph that `kept` has no measures for is measured now.
    pub(crate) fn of_reusing(
        font: &Font,
        kept: impl Fn(&Glyph) -> Option<HanGlyphMeasure> + Sync,
    ) -> Result<HanSet> {
        use rayon::prelude::*;
        let drawn: Vec<&Glyph> = font
            .ordered_glyphs()
            .filter(|g| ideograph(g) && font.full_width(g))
            .collect();
        // Each glyph is measured on its own, so the glyphs are measured side
        // by side. The measures keep the glyph order, and the first error in
        // that order is the one reported.
        static MEASURED: crate::timing::Tally =
            crate::timing::Tally::new("han set: glyphs measured again");
        let measured: Vec<Result<Option<HanGlyphMeasure>>> = drawn
            .par_iter()
            .map(|g| match kept(g) {
                Some(m) => Ok(Some(m)),
                None => MEASURED.tallied(|| measure_han_glyph(font, g)),
            })
            .collect();
        MEASURED.report();
        let mut glyphs = Vec::with_capacity(measured.len());
        for m in measured {
            glyphs.extend(m?);
        }
        let mut set = HanSet {
            glyphs,
            ..HanSet::default()
        };
        set.settle();
        Ok(set)
    }

    /// The set as `review` needs it: enough ideographs to take the medians
    /// and spreads from, not every one of them. The median over a sample
    /// spread across the set equals the median over the set; this was
    /// measured, not assumed. When the review of one glyph measured twenty
    /// thousand outlines, a 21k-glyph font froze in the editor.
    ///
    /// `font even` still measures the whole set, because it sets every
    /// glyph.
    pub fn for_review(font: &Font, always: Option<&str>) -> Result<HanSet> {
        Self::for_reviews(font, always.as_slice())
    }

    /// [`HanSet::for_review`] for the review of several glyphs at once:
    /// the same sample, with each of `always` measured too.
    pub fn for_reviews(font: &Font, always: &[&str]) -> Result<HanSet> {
        let mut glyphs = Vec::new();
        let drawn: Vec<&Glyph> = font
            .ordered_glyphs()
            .filter(|g| ideograph(g) && font.full_width(g))
            .collect();
        let step = drawn.len().div_ceil(REVIEW_SAMPLE).max(1);
        // The glyph under review is always measured. The sample stands in
        // for the set's medians, and this glyph is the one being compared
        // with them.
        let mut seen: Vec<&str> = Vec::new();
        for g in drawn.iter().step_by(step) {
            if let Some(m) = measure_han_glyph(font, g)? {
                if always.contains(&g.name.as_str()) {
                    seen.push(g.name.as_str());
                }
                glyphs.push(m);
            }
        }
        // Only a glyph of the set joins it. A kana or a Han full stop is
        // full-width too, and compared with the ideographs' medians it
        // would look like a small, light character.
        for name in always {
            if !seen.contains(name)
                && let Some(g) = font.glyphs.get(*name)
                && ideograph(g)
                && font.full_width(g)
                && let Some(m) = measure_han_glyph(font, g)?
            {
                seen.push(*name);
                glyphs.push(m);
            }
        }
        let mut set = HanSet {
            glyphs,
            ..HanSet::default()
        };
        set.settle();
        Ok(set)
    }

    /// The full characters, over which the medians and spreads are taken.
    fn full_characters(&self) -> impl Iterator<Item = &HanGlyphMeasure> {
        self.glyphs
            .iter()
            .filter(|m| box_shaped(m.face_width, m.face_height))
    }

    /// The medians, from the glyphs as they are now.
    fn settle(&mut self) {
        let of = |f: fn(&HanGlyphMeasure) -> f64| {
            median(&mut self.full_characters().map(f).collect::<Vec<_>>())
        };
        let face_width = of(|m| m.face_width);
        let face_height = of(|m| m.face_height);
        let ink = of(|m| m.ink);
        let inner_space = of(|m| m.inner_space);
        self.full = self.full_characters().count();
        self.places.clear();
        for (i, m) in self.glyphs.iter().enumerate() {
            self.places.entry(m.glyph.clone()).or_insert(i);
        }
        self.face_width = face_width;
        self.face_height = face_height;
        self.ink = ink;
        self.inner_space = inner_space;
    }

    /// Whether there are enough full characters to compare one with the
    /// rest.
    pub fn judges(&self) -> bool {
        self.full >= LEAST_SET
    }

    pub(crate) fn get(&self, name: &str) -> Option<&HanGlyphMeasure> {
        let placed = self
            .places
            .get(name)
            .and_then(|i| self.glyphs.get(*i))
            .filter(|m| m.glyph == name);
        // A set that was settled has every glyph in its index. A set built
        // by hand, or changed since, is searched.
        if placed.is_some() || self.places.len() == self.glyphs.len() {
            return placed;
        }
        self.glyphs.iter().find(|m| m.glyph == name)
    }

    /// The face that `m` should have. It is the set's median, kept within
    /// the band when the set as a whole has left the band (then the band is
    /// right and the set is not), and smaller for a box.
    pub(crate) fn expected_face(&self, m: &HanGlyphMeasure) -> (f64, f64) {
        let boxy = if m.boxy { BOXY_SHARE } else { 1.0 };
        (
            self.face_width.clamp(FACE_BAND.0, FACE_BAND.1) * boxy,
            self.face_height.clamp(FACE_BAND.0, FACE_BAND.1) * boxy,
        )
    }

    /// The pen scale that brings `m` to the set's colour, within the band
    /// and no heavier than the glyph's most (`at_most`), to a thousandth.
    /// Ink grows with the pen nearly in step, so one step comes close and
    /// `font even` covers the rest.
    fn wanted_scale(&self, m: &HanGlyphMeasure) -> f64 {
        let wanted = self.wanted_scale_without_most(m);
        match m.at_most {
            Some(most) => wanted.min(share(most)),
            None => wanted,
        }
    }

    /// The pen scale that the set's colour and the glyph's white ask for,
    /// whatever most the person set.
    fn wanted_scale_without_most(&self, m: &HanGlyphMeasure) -> f64 {
        if m.ink <= 0.0 {
            return m.pen_scale;
        }
        // Two limits meet here. The first comes from the set's grey: the
        // pen scale that brings the ink to the median, within the band in
        // which a stroke survives. The second comes from the narrowest
        // white: no more pen than leaves the white open. A stroke that
        // thickens by Δ narrows the white beside it by the same Δ, so the
        // pen scale may rise only as far as the white allows. The code takes
        // the thinner of the two. The white limit may go below the ink band,
        // because a crowded character needs the room more than the band's
        // floor.
        let from_ink = (m.pen_scale * self.ink / m.ink).clamp(PEN_SCALE_BAND.0, PEN_SCALE_BAND.1);
        // A pen scale that the expander derived by thinning already suits
        // the white. It is as heavy as the narrowest white allows, so the
        // code does not derive it again here: the white sits at its floor,
        // and measuring it again would move the scale only by noise. Only
        // the grey may still call for less. A derived scale of one means
        // that the white had room, and the grey may call for more, as with a
        // scale fixed by `glyph set-pen-scale`.
        let from_white = if m.derived && m.pen_scale < 1.0 - 1e-9 {
            m.pen_scale
        } else if m.white > 0.0 && m.pen > 0.0 {
            m.pen_scale + (m.white - WHITE_FLOOR) / m.pen
        } else {
            f64::INFINITY
        };
        share(from_ink.min(from_white.clamp(WHITE_SCALE_FLOOR, PEN_SCALE_BAND.1)))
    }
}

/// The command that sets `glyph`'s pen scale to `scale`. A glyph whose scale
/// is a most keeps that mark, because a plain `--scale` would clear it.
pub(crate) fn set_pen_scale_command(glyph: &Glyph, scale: f64) -> String {
    let at_most = if glyph.pen_scale_at_most {
        " --at-most"
    } else {
        ""
    };
    format!(
        "glyph set-pen-scale {} --scale {scale}{at_most}",
        glyph.name
    )
}

fn percent(v: f64) -> String {
    format!("{}", (v * 100.0).round())
}

fn finding(code: &str, severity: Severity, message: String, fix: String) -> Finding {
    Finding {
        code: code.into(),
        severity,
        message,
        fix,
    }
}

/// The findings that `font review` reports about one ideograph beside the
/// rest of its set: a face unlike the set's, a colour far from its median,
/// a closed centre.
pub(crate) fn findings(font: &Font, glyph: &Glyph, set: &HanSet) -> Result<Vec<Finding>> {
    let mut out = Vec::new();
    let (Some(m), true) = (set.get(&glyph.name), set.judges()) else {
        return Ok(out);
    };
    let name = &glyph.name;

    // Face: larger than the set on either axis, or smaller on both.
    let (want_w, want_h) = set.expected_face(m);
    let over = (m.face_width - want_w).max(m.face_height - want_h);
    let under = (want_w - m.face_width).min(want_h - m.face_height);
    if over > FACE_OVER {
        let sx = (want_w / m.face_width).min(1.0);
        let sy = (want_h / m.face_height).min(1.0);
        out.push(finding(
            "face_off",
            Severity::Medium,
            format!(
                "its face reaches {} × {} of the em where the set's faces reach {} × {}{}: it stands out as the largest character in the line",
                m.face_width,
                m.face_height,
                share(want_w),
                share(want_h),
                if m.boxy { " (less for a box)" } else { "" },
            ),
            scaled_fix(glyph, sx, sy)?,
        ));
    } else if under > FACE_UNDER {
        out.push(finding(
            "face_off",
            Severity::Medium,
            format!(
                "its face is {} × {} of the em where the set's faces reach {} × {}{}: it reads as a small character in the line",
                m.face_width,
                m.face_height,
                share(want_w),
                share(want_h),
                if m.boxy { " (less for a box)" } else { "" },
            ),
            scaled_fix(glyph, want_w / m.face_width, want_h / m.face_height)?,
        ));
    }

    // Colour: a dark or a light spot, where a change of pen can still fix
    // it. A font that chose one pen for its ideographs sets these spots on
    // purpose, so the review leaves them out.
    let wanted = set.wanted_scale(m);
    if font.weight_policy.is_even_colour()
        && (wanted - m.pen_scale).abs() >= LEAST_STEP * 5.0
        && set.ink > 0.0
    {
        let fix = format!(
            "{} (or font even: the whole set at once)",
            set_pen_scale_command(glyph, wanted)
        );
        // A heavier pen that would close a white between two parts is no
        // fix (the percentile measure misses such a white). `font even`
        // takes such a pen scale back, so the review reports the same: the
        // drawing must change, not the pen.
        let off = if m.ink > set.ink * (1.0 + COLOUR_OFF) {
            Some(("too_dense", "a dark spot"))
        } else if m.ink < set.ink * (1.0 - COLOUR_OFF) {
            Some(("too_light", "a light spot"))
        } else {
            None
        };
        if let Some((code, spot)) = off
            && share_cracks(font, glyph, wanted)?
        {
            out.push(finding(
                code,
                Severity::Medium,
                format!(
                    "sets {} of its em cell in ink where the set's median is {}: {spot} in the line, and the pen that would level it cracks its drawing",
                    m.ink, set.ink
                ),
                format!("redraw {name}: its strokes apart where they near-touch, so the pen can move"),
            ));
        } else if m.ink > set.ink * (1.0 + COLOUR_OFF) {
            out.push(finding(
                "too_dense",
                Severity::Medium,
                format!(
                    "sets {} of its em cell in ink where the set's median is {}: a dark spot in the line",
                    m.ink, set.ink
                ),
                fix,
            ));
        } else if m.ink < set.ink * (1.0 - COLOUR_OFF) {
            out.push(finding(
                "too_light",
                Severity::Medium,
                format!(
                    "sets {} of its em cell in ink where the set's median is {}: a light spot in the line",
                    m.ink, set.ink
                ),
                fix,
            ));
        }
    }

    // Crowded strokes: the white between two of them is thinner than the
    // eye can tell apart at text size. A thinner pen scale may fix it, and
    // `font even` now thins for that reason. Where even the thinnest scale
    // that the band allows cannot open the white, the drawing must change.
    // Only a full character has a white worth checking: a mark, a radical
    // or a bar is as tight as it is wherever it is drawn.
    // Under one pen, a stored pen scale is reported as off the pen
    // (`off_one_pen`). Its fix removes the scale, and the expander then thins
    // the pen as far as the white needs. So a crowded glyph with such a
    // scale gets no remark of its own here.
    let one_pen = !font.weight_policy.is_even_colour();
    let stray_scale = one_pen && glyph.pen_scale.is_some() && !glyph.pen_scale_at_most;
    if m.white > 0.0
        && m.white < WHITE_FLOOR
        && box_shaped(m.face_width, m.face_height)
        && !stray_scale
    {
        let opening = (m.white - WHITE_FLOOR) / m.pen.max(1e-6);
        let reachable = (m.pen_scale + opening).max(WHITE_SCALE_FLOOR);
        if reachable >= WHITE_SCALE_FLOOR + 1e-9 {
            out.push(finding(
                "crowded_strokes",
                Severity::Medium,
                format!(
                    "its strokes stand {} of the em apart at their narrowest, where the eye keeps {} apart: they clot into one mass",
                    m.white, WHITE_FLOOR
                ),
                if !one_pen {
                    format!(
                        "{} (or font even: the whole set at once)",
                        set_pen_scale_command(glyph, share(reachable))
                    )
                } else {
                    // A plain scale would be off the one pen. A most is the
                    // pen that a person allows the glyph, which choosing one
                    // pen keeps.
                    format!(
                        "glyph set-pen-scale {} --scale {} --at-most",
                        glyph.name,
                        share(reachable)
                    )
                },
            ));
        } else {
            out.push(finding(
                "crowded_strokes",
                Severity::Medium,
                format!(
                    "its strokes stand {} of the em apart at their narrowest, where the eye keeps {} apart, and no share of the pen opens them",
                    m.white, WHITE_FLOOR
                ),
                format!(
                    "redraw {name}: fewer or shorter strokes, or a reduced part in its crowded corner"
                ),
            ));
        }
    }

    // The centre: crowded where the set's centre is open. A bar or a strip
    // has its one stroke for a centre, so this check skips it. Where the
    // glyph's parts can be spaced, `font balance` opens them. Where the
    // strokes themselves crowd the middle, the drawing must change.
    if set.inner_space > 0.0
        && box_shaped(m.face_width, m.face_height)
        && m.inner_space < set.inner_space * INNER_CLOSED
    {
        if spaceable(glyph) {
            out.push(finding(
                "inner_space",
                Severity::Low,
                format!(
                    "the centre of its face is {} per cent white where the set's is {}: its parts crowd the middle (中宫)",
                    percent(m.inner_space),
                    percent(set.inner_space)
                ),
                format!("font balance {name} (it spaces the parts apart)"),
            ));
        } else {
            out.push(finding(
                "inner_space_closed",
                Severity::Low,
                format!(
                    "the centre of its face is {} per cent white where the set's is {}: its strokes crowd the middle (中宫)",
                    percent(m.inner_space),
                    percent(set.inner_space)
                ),
                format!(
                    "glyph set-skeleton {name} with the strokes around the centre of the face spread apart"
                ),
            ));
        }
    }
    Ok(out)
}

/// The command that scales the glyph's drawing by `sx` across and `sy`
/// down about the centre of its face. The command rewrites its strokes,
/// places its components again, or does both when the glyph has both.
fn scaled_fix(glyph: &Glyph, sx: f64, sy: f64) -> Result<String> {
    let name = &glyph.name;
    let centre = outline_path(glyph)?.bounding_box().center();
    let scale = Affine::translate(centre.to_vec2())
        * Affine::scale_non_uniform(sx, sy)
        * Affine::translate(-centre.to_vec2());
    let mut commands = Vec::new();
    if !glyph.strokes.is_empty() {
        let mut strokes = glyph.strokes.clone();
        for stroke in &mut strokes {
            stroke.skeleton = SvgPath::from_bezpath(&(scale * stroke.skeleton.to_bezpath()?));
        }
        commands.push(format!(
            "glyph set-skeleton {name} --strokes '{}'",
            json(&strokes)?
        ));
    }
    if !glyph.components.is_empty() {
        let mut components = glyph.components.clone();
        for component in &mut components {
            let placed = scale * Affine::new(component.transform);
            component.transform = placed.as_coeffs();
        }
        commands.push(format!(
            "glyph set-components {name} --components '{}'",
            json(&components)?
        ));
    }
    if commands.is_empty() {
        commands.push(format!(
            "glyph set-outline {name} --outline '<json>' scaled by {} across and {} down about the centre of its face",
            share(sx),
            share(sy)
        ));
    }
    Ok(commands.join(", then "))
}

fn json<T: Serialize>(value: &T) -> Result<String> {
    serde_json::to_string(value).map_err(|e| Error::new(ErrorCode::Internal, e.to_string()))
}

/// One ideograph at an end of the set: the darkest, the smallest.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Extreme {
    pub glyph: String,
    #[serde(rename = "char", default, skip_serializing_if = "Option::is_none")]
    pub ch: Option<char>,
    pub value: f64,
}

/// How even the Han set is: what `font score` reports and the briefing
/// shows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct HanEvenness {
    /// How many ideographs were measured.
    pub glyphs: usize,
    /// How many of them are full characters (a face at least half an em
    /// each way). The medians and spreads are taken over these alone,
    /// since a radical or a bar is as light and as small as it is in any
    /// face.
    pub full: usize,
    /// The set's median face width and height, as fractions of the em.
    pub face_width: f64,
    pub face_height: f64,
    /// The band a text face is drawn to, per axis ([`FACE_BAND`]).
    pub face_band: [f64; 2],
    /// How many are enclosed (口 国 日), drawn smaller by [`BOXY_SHARE`].
    pub boxy: usize,
    /// Spread of the face area across the set: standard deviation over
    /// the mean. Even enough at or under `face_spread_limit`.
    pub face_spread: f64,
    pub face_spread_limit: f64,
    /// The set's median colour: the fraction of the em cell that is ink.
    pub colour: f64,
    /// Spread of the colour across the set. Even enough at or under
    /// `colour_spread_limit`.
    pub colour_spread: f64,
    pub colour_spread_limit: f64,
    /// The set's median openness of the centre of the face (中宫).
    pub inner_space: f64,
    /// What the font aims at in the weight of its ideographs (`font
    /// weight-policy`). Under one pen the colour spreads on purpose, and
    /// only the faces are held to their limit.
    #[serde(default)]
    pub weight_policy: crate::weight_policy::WeightPolicy,
    /// Both spreads within their limits; under one pen, the face spread
    /// alone.
    pub even: bool,
    /// The ends of the set, among the full characters.
    pub darkest: Extreme,
    pub lightest: Extreme,
    pub largest: Extreme,
    pub smallest: Extreme,
}

fn extreme(m: &HanGlyphMeasure, value: f64) -> Extreme {
    Extreme {
        glyph: m.glyph.clone(),
        ch: m.ch,
        value,
    }
}

impl HanEvenness {
    /// The set's evenness; `None` for a font with too few ideographs to
    /// make a set.
    pub fn of(font: &Font) -> Result<Option<HanEvenness>> {
        Ok(Self::of_set(&HanSet::of(font)?, font.weight_policy))
    }

    fn of_set(
        set: &HanSet,
        weight_policy: crate::weight_policy::WeightPolicy,
    ) -> Option<HanEvenness> {
        if !set.judges() {
            return None;
        }
        let faces: Vec<f64> = set.full_characters().map(|m| m.face).collect();
        let inks: Vec<f64> = set.full_characters().map(|m| m.ink).collect();
        let (_, face_spread) = spread(&faces);
        let (_, colour_spread) = spread(&inks);
        // The ends of the set, among the full characters that the spreads
        // are taken over. A bar is the smallest and lightest thing in any
        // face, so it is left out.
        let by = |f: fn(&HanGlyphMeasure) -> f64, most: bool| {
            let pick = set
                .full_characters()
                .max_by(|a, b| {
                    let o = f(a).total_cmp(&f(b));
                    if most { o } else { o.reverse() }
                })
                .unwrap_or_else(|| unreachable!("a set that judges has full characters"));
            extreme(pick, f(pick))
        };
        let face_spread = share(face_spread);
        let colour_spread = share(colour_spread);
        Some(HanEvenness {
            glyphs: set.glyphs.len(),
            full: set.full,
            face_width: set.face_width,
            face_height: set.face_height,
            face_band: [FACE_BAND.0, FACE_BAND.1],
            boxy: set.glyphs.iter().filter(|m| m.boxy).count(),
            face_spread,
            face_spread_limit: FACE_SPREAD_LIMIT,
            colour: set.ink,
            colour_spread,
            colour_spread_limit: COLOUR_SPREAD_LIMIT,
            inner_space: set.inner_space,
            weight_policy,
            even: face_spread <= FACE_SPREAD_LIMIT
                && (!weight_policy.is_even_colour() || colour_spread <= COLOUR_SPREAD_LIMIT),
            darkest: by(|m| m.ink, true),
            lightest: by(|m| m.ink, false),
            largest: by(|m| m.face, true),
            smallest: by(|m| m.face, false),
        })
    }

    /// Whether the colour spread is far past its limit. Never under one
    /// pen, where the colour spreads by choice.
    pub fn colour_far_off(&self) -> bool {
        self.weight_policy.is_even_colour() && self.colour_spread > COLOUR_SPREAD_LIMIT * FAR
    }

    /// Whether the face spread is far past its limit.
    pub fn face_far_off(&self) -> bool {
        self.face_spread > FACE_SPREAD_LIMIT * FAR
    }

    /// The line that the briefing shows.
    pub fn line(&self) -> String {
        let judged = |spread: f64, limit: f64| {
            if spread <= limit {
                format!("{spread}, even enough (at most {limit})")
            } else {
                format!("{spread}, uneven (at most {limit})")
            }
        };
        let colour = if self.weight_policy.is_even_colour() {
            judged(self.colour_spread, self.colour_spread_limit)
        } else {
            format!(
                "{}, drawn with one pen by choice (font weight-policy)",
                self.colour_spread
            )
        };
        format!(
            "Evenness of han ({} ideographs, {} full characters): colour {} spread {}; faces {} × {} of the em (band {}–{}; {} boxy, drawn smaller) spread {}",
            self.glyphs,
            self.full,
            self.colour,
            colour,
            self.face_width,
            self.face_height,
            self.face_band[0],
            self.face_band[1],
            self.boxy,
            judged(self.face_spread, self.face_spread_limit),
        )
    }
}

/// How even the font's Han set is; `None` without one.
pub fn han_evenness(font: &Font) -> Result<Option<HanEvenness>> {
    HanEvenness::of(font)
}

/// One ideograph that `font even` gave a pen scale.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct Evened {
    pub glyph: String,
    #[serde(rename = "char", skip_serializing_if = "Option::is_none")]
    pub ch: Option<char>,
    /// The pen scale before and after.
    pub from: f64,
    pub to: f64,
    /// The fraction of the em cell in ink before and after.
    pub ink_before: f64,
    pub ink_after: f64,
    /// The pen scale stopped at the band's edge. The character still
    /// differs from the set's colour, and its drawing must change.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub held: bool,
    /// The pen scale is the most that the glyph may be drawn at (`glyph
    /// set-pen-scale --at-most`), so the run may lower it but never raises
    /// it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub at_most: bool,
}

/// An ideograph that `font even` left as it was, and why.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct LeftAlone {
    pub glyph: String,
    pub why: String,
}

/// What `font even` did: every pen scale that it set, as one undo step.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct EvenChange {
    /// The colour that the set was levelled to: the full characters' median
    /// fraction of ink.
    pub target: f64,
    /// The colour spread across the full characters before and after.
    pub spread_before: f64,
    pub spread_after: f64,
    /// How many ideographs were measured.
    pub measured: usize,
    pub evened: Vec<Evened>,
    /// Ideographs at the band's edge that still differ from the set's
    /// colour, whether their pen scale moved in this run or was there
    /// already. The pen has done what it can, and their drawing must change.
    pub held: Vec<Evened>,
    /// Ideographs whose colour asks for a heavier pen than the most that the
    /// person set for them (`glyph set-pen-scale --at-most`). The run kept
    /// each at that most, which a later run keeps too.
    pub held_at_most: Vec<Evened>,
    pub left: Vec<LeftAlone>,
    /// How many rounds of measuring and setting it took to settle.
    pub passes: usize,
    /// All of it as one undo step; `None` when nothing needed to change.
    #[serde(skip)]
    pub op: Option<Op>,
}

/// Give every ideograph the pen scale that levels its colour with the
/// set's median, within the band. A glyph whose scale is a most (`glyph
/// set-pen-scale --at-most`) may get a lower scale, never a higher one.
/// The function works on a copy: it measures, sets the scales and measures
/// again until no scale moves by a hundredth. Then it applies the result
/// as one op. A second run changes nothing. It leaves alone, and lists, a
/// placeholder, a glyph with a pen of its own, and a baked outline.
pub fn even_colour(font: &Font) -> Result<EvenChange> {
    let never = AtomicBool::new(false);
    even_colour_watched(font, &never, &|_, _| {})
        .map(|change| change.unwrap_or_else(|| unreachable!("never cancelled")))
}

/// Whether drawing `glyph` at the pen scale `wanted` opens a crack that it
/// does not have now. The function tries it on a probe of the glyph alone,
/// as `font even` does.
fn share_cracks(font: &Font, glyph: &Glyph, wanted: f64) -> Result<bool> {
    let cracks = |g: &Glyph| -> Result<usize> {
        let pen = font.pen_of(g).width;
        Ok(crate::outline_checks::findings(font, g, pen, &[], true)?
            .iter()
            .filter(|f| f.code == "self_crowding")
            .count())
    };
    let before = cracks(glyph)?;
    // Draw the glyph again at the pen scale, with its parts taken from the
    // font as they are. A trial of one glyph does not copy the font.
    let mut probe = glyph.clone();
    probe.pen_scale = ((wanted - 1.0).abs() > 1e-9).then_some(wanted);
    probe.outline =
        crate::expand::expand_in(font, &probe, &crate::expand::ExpandOptions::default())?;
    Ok(cracks(&probe)? > before)
}

/// How many cracks (`self_crowding`) the glyph's drawing shows now.
fn crowding_of(font: &Font, name: &str) -> Result<usize> {
    let glyph = font.glyph(name)?;
    let pen = font.pen_of(glyph).width;
    Ok(
        crate::outline_checks::findings(font, glyph, pen, &[], true)?
            .iter()
            .filter(|f| f.code == "self_crowding")
            .count(),
    )
}

/// [`even_colour`] for a window. The function calls `told` with how many
/// ideographs, out of how many, are drawn again in the current round.
/// Setting `cancelled` stops the work; it then returns `None` and leaves
/// the font as it was.
pub fn even_colour_watched(
    font: &Font,
    cancelled: &AtomicBool,
    told: &dyn Fn(usize, usize),
) -> Result<Option<EvenChange>> {
    even_colour_until(font, &|| cancelled.load(Ordering::Relaxed), told)
}

/// [`even_colour_watched`] for work that is cancelled some other way (a
/// [`crate::Commit`] of a write prepared off the main thread). The work
/// checks `called_off` before each glyph that it draws again.
pub fn even_colour_until(
    font: &Font,
    called_off: &dyn Fn() -> bool,
    told: &dyn Fn(usize, usize),
) -> Result<Option<EvenChange>> {
    crate::weight_policy::refuse_to_level(font)?;
    let mut probe = font.clone();
    let mut set = HanSet::of(&probe)?;
    if !set.judges() {
        return Err(Error::new(
            ErrorCode::Validation,
            format!(
                "the font has {} drawn ideographs, fewer than the {LEAST_SET} that make a set to level",
                set.glyphs.len()
            ),
        )
        .with_hint(
            "`font even` levels the colour across a Han set; `font new --template cjk-basic` starts one.",
        ));
    }
    let target = set.ink;
    let colour_spread =
        |set: &HanSet| share(spread(&set.full_characters().map(|m| m.ink).collect::<Vec<_>>()).1);
    let spread_before = colour_spread(&set);
    let before: std::collections::BTreeMap<String, HanGlyphMeasure> = set
        .glyphs
        .iter()
        .map(|m| (m.glyph.clone(), m.clone()))
        .collect();

    let mut left = Vec::new();
    let mut movable = std::collections::BTreeSet::new();
    for m in &set.glyphs {
        let g = font.glyph(&m.glyph)?;
        let why = if g.status == GlyphStatus::Placeholder {
            Some("still the template's placeholder: glyph derive accepts it")
        } else if g.pen.is_some() {
            Some("drawn with a pen of its own: glyph set-pen sets its weight")
        } else if g.baked {
            Some("a baked outline, drawn by no pen")
        } else if g.strokes.is_empty() && g.components.is_empty() {
            Some("has no strokes to draw with a pen")
        } else {
            None
        };
        match why {
            Some(why) => left.push(LeftAlone {
                glyph: m.glyph.clone(),
                why: why.into(),
            }),
            None => {
                movable.insert(m.glyph.clone());
            }
        }
    }

    let mut passes = 0;
    // A second round starts as the next run would: the set measured afresh,
    // and no refusal remembered. So the run ends where a second run would
    // start and find nothing to move.
    let mut rounds = 0;
    // The glyphs built on a glyph: a character placing a part is drawn from
    // the part, so its ink moves when the part's scale does.
    let mut following = crate::dependents::Following::default();
    // Glyphs whose scale a trial took back because it opened a crack, with
    // the scale that was tried. The crack may be the state of the glyph's
    // parts in that pass (a part heavier than it settles at), so the glyph
    // is tried again once a part of it moves; a glyph whose parts stand
    // still keeps its scale, and is reported as held.
    let mut cracked: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let mut rejected: std::collections::BTreeMap<String, f64> = std::collections::BTreeMap::new();
    loop {
        passes += 1;
        let mut moved = Vec::new();
        for m in &set.glyphs {
            if !movable.contains(&m.glyph) {
                continue;
            }
            // The same pen scale that `wanted_scale` gives the review. The
            // ink calls for one scale, the narrowest white allows no more
            // than another, and the pen takes the thinner of the two.
            let wanted = set.wanted_scale(m);
            // A scale that a trial took back for a crack is not tried again
            // while the glyph's parts stand as they stood then.
            let taken_back = rejected
                .get(&m.glyph)
                .is_some_and(|r| (r - wanted).abs() < LEAST_STEP);
            if (wanted - m.pen_scale).abs() >= LEAST_STEP && !taken_back {
                moved.push((m.glyph.clone(), wanted));
            }
        }
        if moved.is_empty() && rounds < 1 {
            rounds += 1;
            rejected.clear();
            let again = HanSet::of(&probe)?;
            for m in &mut set.glyphs {
                if let Some(fresh) = again.get(&m.glyph) {
                    *m = HanGlyphMeasure {
                        at_most: m.at_most,
                        ..fresh.clone()
                    };
                }
            }
            set.settle();
            continue;
        }
        if moved.is_empty() || passes > PASSES {
            break;
        }
        told(0, moved.len());
        for (done, (name, wanted)) in moved.iter().enumerate() {
            if called_off() {
                return Ok(None);
            }
            // A pen scale that opens a crack that the glyph did not have is
            // taken back. The crack may be a heavier pen closing a white that
            // the percentile measure missed, or a thinner pen parting two
            // strokes that met. The scale stays where it was, and the glyph
            // is held. Its drawing must change, not its grey.
            let was = probe.glyph(name)?.pen_scale;
            // The glyph as it would be drawn now: a part of it may have taken
            // a new scale earlier in this pass, and the probe draws a glyph
            // again only when its own scale moves. Compared with a stale
            // drawing, the trial read a crack that the parts had already
            // opened, and held the glyph for nothing.
            crate::ops::reexpand(&mut probe, name)?;
            let cracks_before = crowding_of(&probe, name)?;
            probe.glyph_mut(name)?.pen_scale = ((wanted - 1.0).abs() > 1e-9).then_some(*wanted);
            crate::ops::reexpand(&mut probe, name)?;
            if crowding_of(&probe, name)? > cracks_before {
                // The crack opens somewhere between the scale the glyph has
                // and the one it wants. The trial backs off toward the scale
                // it has, by halves, and keeps the heaviest (or lightest)
                // scale that opens nothing: the pen goes as far as the white
                // allows. A step under a hundredth is not worth keeping.
                let from = was.unwrap_or(1.0);
                let mut step = (wanted - from) / 2.0;
                let mut kept = None;
                let (low, high) = (from.min(*wanted), from.max(*wanted));
                while step.abs() >= LEAST_STEP {
                    // Never past what the glyph wants (which the band holds).
                    let trial = share((kept.unwrap_or(from) + step).clamp(low, high));
                    probe.glyph_mut(name)?.pen_scale =
                        ((trial - 1.0).abs() > 1e-9).then_some(trial);
                    crate::ops::reexpand(&mut probe, name)?;
                    if crowding_of(&probe, name)? > cracks_before {
                        step /= 2.0;
                    } else {
                        kept = Some(trial);
                    }
                }
                match kept {
                    Some(trial) => {
                        probe.glyph_mut(name)?.pen_scale =
                            ((trial - 1.0).abs() > 1e-9).then_some(trial);
                        crate::ops::reexpand(&mut probe, name)?;
                        // What it still wants beyond this opens the crack.
                        rejected.insert(name.clone(), *wanted);
                    }
                    None => {
                        probe.glyph_mut(name)?.pen_scale = was;
                        crate::ops::reexpand(&mut probe, name)?;
                        rejected.insert(name.clone(), *wanted);
                    }
                }
                cracked.insert(name.clone());
            }
            told(done + 1, moved.len());
        }
        // A character built on a moved glyph is drawn from it, so its ink
        // moved too: the probe draws it again and the set measures it again,
        // as the font will when the op applies. Without this, a character
        // whose part moved kept its old measure through the run, and the
        // next run found it dark or light.
        let moved_names: Vec<&str> = moved.iter().map(|(n, _)| n.as_str()).collect();
        let direct = following.users_of(&probe, moved_names.iter().copied());
        let nested = following.users_of(&probe, direct.iter().map(String::as_str));
        let mut users: Vec<String> = direct.iter().cloned().collect();
        users.extend(nested.into_iter().filter(|n| !direct.contains(n)));
        for name in &users {
            if probe.glyphs.contains_key(name) {
                crate::ops::reexpand(&mut probe, name)?;
            }
            // Its parts moved, so a scale taken back for a crack may fit now.
            rejected.remove(name);
        }
        // The names to measure again, read once for the whole set: a
        // search of the moved glyphs and their users for each glyph of the
        // set took time in proportion to both.
        let to_measure: std::collections::HashSet<&str> = moved
            .iter()
            .map(|(n, _)| n.as_str())
            .chain(users.iter().map(String::as_str))
            .collect();
        for m in &mut set.glyphs {
            if to_measure.contains(m.glyph.as_str())
                && let Some(again) = measure_han_glyph(&probe, probe.glyph(&m.glyph)?)?
            {
                // The most stays the one that the person set. A scale that
                // this run lowered is not a new most, so a later pass may
                // raise it back up to the person's most.
                *m = HanGlyphMeasure {
                    at_most: m.at_most,
                    ..again
                };
            }
        }
        // The grey that the set can reach is not quite the grey that the
        // run aimed for. A character held by its white or by the band
        // cannot reach the median, and the median moves as the rest move.
        // Each pass levels to the median as it now stands. So the run ends
        // where a second run would start and find nothing left to move.
        set.settle();
    }

    let mut evened = Vec::new();
    let mut held = Vec::new();
    let mut held_at_most = Vec::new();
    let mut ops = Vec::new();
    for m in &set.glyphs {
        let Some(was) = before.get(&m.glyph) else {
            continue;
        };
        // A glyph that its most keeps lighter than the set is no drawing
        // to change: the person chose that pen.
        let kept_by_most = movable.contains(&m.glyph)
            && m.at_most.is_some_and(|most| {
                m.pen_scale >= share(most) - 1e-9
                    && set.wanted_scale_without_most(m) >= m.pen_scale + LEAST_STEP
            });
        let row = Evened {
            glyph: m.glyph.clone(),
            ch: m.ch,
            from: was.pen_scale,
            to: m.pen_scale,
            ink_before: was.ink,
            ink_after: m.ink,
            held: (movable.contains(&m.glyph) || cracked.contains(&m.glyph))
                && !kept_by_most
                && (m.ink > target * (1.0 + COLOUR_OFF) || m.ink < target * (1.0 - COLOUR_OFF)),
            at_most: m.at_most.is_some(),
        };
        if (m.pen_scale - was.pen_scale).abs() > 1e-9 {
            ops.push(Op::SetPenScale {
                glyph: m.glyph.clone(),
                scale: Some(m.pen_scale),
                at_most: m.at_most.is_some(),
            });
            evened.push(row.clone());
        }
        if kept_by_most {
            held_at_most.push(row.clone());
        }
        if row.held {
            held.push(row);
        }
    }
    set.settle();
    let spread_after = colour_spread(&set);
    let n = ops.len();
    Ok(Some(EvenChange {
        target,
        spread_before,
        spread_after,
        measured: set.glyphs.len(),
        evened,
        held,
        held_at_most,
        left,
        passes,
        op: (n > 0).then(|| Op::Batch {
            label: Some(format!("even the colour of {n} ideographs")),
            ops,
        }),
    }))
}

// Why not the CLI or the UI: the CLI shows the measures only through the findings and the
// score line. These tests check the geometry behind each measure on shapes drawn here. The
// last test repeats what the CLI's han_evenness.rs checks of `font even`.
#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used, clippy::unwrap_used)]
    use super::*;
    use crate::model::{Contour, Metrics, Stroke, StrokeRole};

    fn square(x0: f64, y0: f64, x1: f64, y1: f64) -> Contour {
        Contour {
            path: SvgPath(format!("M {x0} {y0} L {x1} {y0} L {x1} {y1} L {x0} {y1} Z")),
        }
    }

    fn han_font() -> Font {
        Font::new("Han", "Regular", Metrics::default())
    }

    fn with_outline(name: &str, ch: char, outline: Vec<Contour>) -> Glyph {
        let mut g = Glyph::new(name, vec![ch], 1000.0);
        g.outline = outline;
        g.baked = true;
        g
    }

    #[test]
    fn ink_is_the_outer_area_less_the_holes() {
        let font = han_font();
        // A frame: 800 by 800 outside, 640 by 640 inside, so the ink is
        // the difference. The hole winds the other way.
        let frame = vec![
            square(100.0, 0.0, 900.0, 800.0),
            Contour {
                path: SvgPath("M 180 80 L 180 720 L 820 720 L 820 80 Z".into()),
            },
        ];
        let m = measure_han_glyph(&font, &with_outline("box", '口', frame))
            .unwrap()
            .unwrap();
        assert_eq!(m.ink, share((800.0 * 800.0 - 640.0 * 640.0) / 1e6));
        assert_eq!((m.face_width, m.face_height), (0.8, 0.8));
        assert!(m.boxy, "{m:?}");
        assert_eq!(m.inner_space, 1.0);
    }

    #[test]
    fn a_bar_is_not_a_box_and_its_centre_is_full() {
        let font = han_font();
        let bar = vec![square(100.0, 360.0, 900.0, 440.0)];
        let m = measure_han_glyph(&font, &with_outline("one", '一', bar))
            .unwrap()
            .unwrap();
        assert!(!m.boxy, "{m:?}");
        assert_eq!(m.ink, share(800.0 * 80.0 / 1e6));
        assert_eq!(m.inner_space, 0.0);
        assert_eq!((m.face_width, m.face_height), (0.8, 0.08));
    }

    #[test]
    fn a_cross_through_a_frame_is_no_box_and_an_ideograph_is_told_by_its_code_point() {
        let font = han_font();
        // A frame whose top is only a stem's width: no stroke runs along it.
        let open = vec![
            square(100.0, 0.0, 180.0, 800.0),
            square(820.0, 0.0, 900.0, 800.0),
            square(100.0, 0.0, 900.0, 80.0),
            square(460.0, 0.0, 540.0, 800.0),
        ];
        let m = measure_han_glyph(&font, &with_outline("open", '山', open))
            .unwrap()
            .unwrap();
        assert!(!m.boxy, "{m:?}");
        assert!(ideograph(&Glyph::new("uni4E00", vec!['一'], 1000.0)));
        assert!(!ideograph(&Glyph::new("comma", vec!['，'], 1000.0)));
        assert!(!ideograph(&Glyph::new("a", vec!['a'], 500.0)));
    }

    #[test]
    fn the_wanted_share_levels_to_the_median_within_the_band() {
        let m = |ink: f64, scale: f64| HanGlyphMeasure {
            glyph: "g".into(),
            ch: None,
            face_width: 0.9,
            face_height: 0.9,
            face: 0.81,
            ink,
            inner_space: 0.5,
            boxy: false,
            white: 0.5,
            pen: 0.06,
            pen_scale: scale,
            derived: false,
            at_most: None,
        };
        let set = HanSet {
            ink: 0.3,
            ..HanSet::default()
        };
        assert_eq!(set.wanted_scale(&m(0.3, 1.0)), 1.0);
        assert_eq!(
            set.wanted_scale(&m(0.4, 1.0)),
            0.75_f64.max(PEN_SCALE_BAND.0)
        );
        assert_eq!(set.wanted_scale(&m(0.33, 1.1)), 1.0);
        assert_eq!(set.wanted_scale(&m(0.1, 1.0)), PEN_SCALE_BAND.1);
    }

    #[test]
    fn a_stroked_set_is_levelled_and_a_second_run_changes_nothing() {
        let mut font = han_font();
        font.target = Some(crate::model::Target {
            scripts: vec!["han".into()],
            ..Default::default()
        });
        // Twelve characters of one to twelve bars: at one pen the colour
        // spreads wide.
        for n in 1..=12 {
            let name = format!("uni{:04X}", 0x4E00 + n);
            let mut g = Glyph::new(&name, vec![char::from_u32(0x4E00 + n).unwrap()], 1000.0);
            for k in 0..n {
                let y = 60.0 + (k as f64 + 0.5) * 700.0 / n as f64;
                g.strokes.push(Stroke {
                    flourish: None,
                    id: format!("heng{k}"),
                    role: StrokeRole::Heng,
                    skeleton: SvgPath(format!("M 100 {y} L 900 {y}")),
                    start: None,
                    end: None,
                    width: Default::default(),
                });
            }
            g.status = GlyphStatus::Designed;
            font.insert_glyph(g);
        }
        for name in font.glyphs.keys().cloned().collect::<Vec<_>>() {
            crate::ops::reexpand(&mut font, &name).unwrap();
        }
        let change = even_colour(&font).unwrap();
        assert!(change.spread_after < change.spread_before, "{change:?}");
        assert!(!change.evened.is_empty());
        let op = change.op.clone().expect("something to set");
        crate::ops::apply(&mut font, &op).unwrap();
        let again = even_colour(&font).unwrap();
        assert!(again.op.is_none(), "{again:?}");
        assert!(again.evened.is_empty());
        // Every pen scale that was set is within the band, to a thousandth.
        for e in &change.evened {
            assert!(
                (PEN_SCALE_BAND.0..=PEN_SCALE_BAND.1).contains(&e.to),
                "{e:?}"
            );
            assert_eq!(e.to, share(e.to));
        }
    }
}

thread_local! {
    /// Set while a glyph's pen is being derived (see [`share_for_white`]).
    /// The expansion made for the measurement must not derive a pen scale
    /// again, and a part drawn inside a character keeps its parent's pen,
    /// not its own.
    static DERIVING_PEN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether a pen is being derived right now.
pub fn pen_is_being_derived() -> bool {
    DERIVING_PEN.with(std::cell::Cell::get)
}

/// Run `f` with the pen-derivation guard set.
pub fn while_deriving_pen<T>(f: impl FnOnce() -> T) -> T {
    DERIVING_PEN.with(|d| d.set(true));
    let out = f();
    DERIVING_PEN.with(|d| d.set(false));
    out
}

/// The pen scale that a Han character's own structure can carry: the
/// drawing as it stands, thinned only as far as the white between its
/// strokes needs. Returns `None` in three cases:
///
/// - the character already has room;
/// - it is not a full character (a radical or a bar has no white to check);
/// - no pen scale can open it, so the drawing must change, not its pen.
pub(crate) fn share_for_white(
    contours: &[crate::model::Contour],
    pen: f64,
    metrics: &crate::model::Metrics,
) -> Result<Option<f64>> {
    if contours.is_empty() || pen <= 0.0 {
        return Ok(None);
    }
    let em = f64::from(metrics.upm);
    let mut path = BezPath::new();
    for contour in contours {
        path.extend(contour.path.to_bezpath()?);
    }
    let bbox = path.bounding_box();
    if !box_shaped(bbox.width() / em, bbox.height() / em) {
        return Ok(None);
    }
    let Some(white) = narrowest_white(&path, bbox) else {
        return Ok(None);
    };
    let white = white / em;
    if white >= WHITE_FLOOR {
        return Ok(None);
    }
    // A stroke that thickens by Δ narrows the white beside it by the same
    // Δ, so at pen scale `s` the white is `white + (1 - s) * pen`. Some
    // characters cannot reach the floor even at the thinnest scale at which
    // a stroke survives. Such a character is still drawn that thin, not
    // left heavy. The drawing must open the rest, and `review` reports so.
    let share = 1.0 - (WHITE_FLOOR - white) / (pen / em);
    Ok(Some(share.clamp(WHITE_SCALE_FLOOR, 1.0)))
}

/// Remove every stored pen scale, so that each ideograph's pen follows its
/// own structure every time it is drawn (see `expand`). A redrawn part then
/// rebalances the character by itself, and no pen scale can go stale. This
/// is one undo step. A character with no pen scale of its own is left alone.
pub fn follow_structure(font: &Font) -> Result<EvenChange> {
    let mut ops = Vec::new();
    let mut cleared = Vec::new();
    let mut left = Vec::new();
    for glyph in font.ordered_glyphs() {
        if !ideograph(glyph) || glyph.pen_scale.is_none() {
            continue;
        }
        // Removing a most would draw the glyph heavier than the person
        // allowed, so the glyph keeps it.
        if glyph.pen_scale_at_most {
            left.push(LeftAlone {
                glyph: glyph.name.clone(),
                why: "its pen scale is the most that it may be drawn at: glyph set-pen-scale without --at-most frees it".into(),
            });
            continue;
        }
        ops.push(Op::SetPenScale {
            glyph: glyph.name.clone(),
            scale: None,
            at_most: false,
        });
        cleared.push(Evened {
            glyph: glyph.name.clone(),
            ch: glyph.unicodes.first().copied(),
            from: glyph.pen_scale.unwrap_or(1.0),
            to: 1.0,
            ink_before: 0.0,
            ink_after: 0.0,
            held: false,
            at_most: false,
        });
    }
    let measured = cleared.len();
    Ok(EvenChange {
        target: 0.0,
        spread_before: 0.0,
        spread_after: 0.0,
        measured,
        evened: cleared,
        held: Vec::new(),
        held_at_most: Vec::new(),
        left,
        passes: 1,
        op: (!ops.is_empty()).then(|| Op::Batch {
            label: Some(format!("let {measured} characters follow their structure")),
            ops,
        }),
    })
}
