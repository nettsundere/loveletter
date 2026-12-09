//! How dark each letter sets beside the rest of its set. A reader sees a line
//! of lowercase as one even grey. A letter that carries more ink across its
//! width than its neighbours shows as a dark patch in the word, and one with
//! less as a light one. `font review` reports it, so an agent sees it in the
//! reply and a person in the Check window.
//!
//! Two readings per letter, off its outline:
//!
//! - its grey: the share of ink in the band that every letter of its set
//!   stands in (the x-height for lowercase, the cap height for capitals and
//!   figures), over the letter's advance;
//! - its darkest spot: the largest share of ink inside a disc as wide as the
//!   pen, anywhere on the letter, and where. `glyph measure` reports it for
//!   a person to look at. The review does not judge by it: a stem meeting
//!   an arch already fills nine tenths of such a disc, and a whole disc is
//!   the most there is, so the number cannot tell a clot from a join.
//!
//! The grey is compared with the median of its set: the lowercase, the
//! capitals, the figures or the caseless letters of one script. The bands
//! that pass unremarked come from six shipping text faces, measured the same
//! way on 2026-10-30 (Helvetica Neue, Arial, PT Sans, Avenir Next, Verdana
//! and Tahoma; Thonburi for Thai): their lowercase stays within 0.76 and
//! 1.20 of its set's median grey, their capitals within 0.73 and 1.27,
//! their figures within 0.58 and 1.25, and Thonburi's Thai within 0.66 and
//! 1.18. The bands below leave those faces a little room.

use std::collections::BTreeMap;

use kurbo::{BezPath, Shape};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::measure::MonotonePieces;
use crate::model::{Font, Glyph};
use crate::review::{Finding, Severity};
use crate::{Error, ErrorCode, Result};

/// The grey a letter may set, as a fraction of its set's median, before the
/// review remarks on it: lowercase, capitals, figures (whose 1 is a bare
/// stem beside an 8), and the letters of a caseless script.
const LOWER_BAND: (f64, f64) = (0.72, 1.26);
const CAPITAL_BAND: (f64, f64) = (0.68, 1.33);
const FIGURE_BAND: (f64, f64) = (0.54, 1.31);
const LETTERS_BAND: (f64, f64) = (0.62, 1.24);
/// Fewer letters than this in a set give no median worth comparing with.
const LEAST_SET: usize = 8;
/// How many scan lines the grey is read on across the band.
const GREY_ROWS: usize = 40;
/// The disc that the darkest spot is read in, as a fraction of the pen
/// width, and the step that the disc moves by, as a fraction of its radius.
const SPOT_RADIUS: f64 = 1.0;
const SPOT_STEP: f64 = 0.25;

/// Which letters of a script set beside each other: a word mixes the
/// lowercase, a heading the capitals, a table the figures.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum LetterKind {
    Lowercase,
    Capitals,
    Figures,
    /// The letters of a script without case (Thai, kana).
    Letters,
}

/// A small figure: a superscript, a subscript or a vulgar fraction. It sets
/// above the line or as two small figures over a slash, not as a figure of
/// the line.
fn small_figure(c: char) -> bool {
    matches!(
        u32::from(c),
        0x00B2 | 0x00B3 | 0x00B9 | 0x00BC..=0x00BE | 0x2070..=0x209F | 0x2150..=0x215F
    )
}

impl LetterKind {
    fn of(c: char) -> Option<LetterKind> {
        if c.is_numeric() {
            (!small_figure(c)).then_some(LetterKind::Figures)
        } else if c.is_lowercase() {
            Some(LetterKind::Lowercase)
        } else if c.is_uppercase() {
            Some(LetterKind::Capitals)
        } else if c.is_alphabetic() {
            Some(LetterKind::Letters)
        } else {
            None
        }
    }

    /// The name in a remark: `lowercase letter`, `capital`, `figure`.
    fn noun(self) -> &'static str {
        match self {
            LetterKind::Lowercase => "lowercase letter",
            LetterKind::Capitals => "capital",
            LetterKind::Figures => "figure",
            LetterKind::Letters => "letter",
        }
    }

    fn grey_band(self) -> (f64, f64) {
        match self {
            LetterKind::Lowercase => LOWER_BAND,
            LetterKind::Capitals => CAPITAL_BAND,
            LetterKind::Figures => FIGURE_BAND,
            LetterKind::Letters => LETTERS_BAND,
        }
    }
}

/// The set that a letter is compared with: its script and its kind.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub struct SetKey {
    pub script: String,
    pub kind: LetterKind,
}

/// One letter's readings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct LetterMeasure {
    pub glyph: String,
    #[serde(rename = "char")]
    pub ch: char,
    pub set: SetKey,
    /// The share of the band across the advance that is ink.
    pub grey: f64,
    /// The thickness of the letter's main strokes in the band: the
    /// shortest way through the ink, in any direction, at the middle of
    /// each run that a scan line crosses, and the upper quartile of those.
    /// This is the weight that an eye reads as fatness, where grey mixes in
    /// the letter's open shapes.
    #[serde(default)]
    pub weight: f64,
    /// The thickness of the thinner of the letter's two sides: the stroke
    /// that a scan line meets first from the left, or first from the right,
    /// read as `weight` reads a stroke, and the median of each side. A
    /// letter whose stem is whole reads whole by `weight` even when the
    /// bowl that faces its neighbour is thin, and the eye reads that side.
    #[serde(default)]
    pub side: f64,
    /// Which side `side` was read on: `left` or `right`.
    #[serde(default)]
    pub side_at: String,
    /// The share of ink in the darkest disc, and where its centre is.
    pub spot: f64,
    pub spot_at: [f64; 2],
}

/// The median grey and spot of one set, and how many letters it has.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SetMedians {
    pub grey: f64,
    pub weight: f64,
    pub spot: f64,
    pub letters: usize,
}

/// Every letter of the font measured, grouped into its sets.
#[derive(Debug, Clone, Default)]
pub struct LetterSets {
    glyphs: Vec<LetterMeasure>,
    medians: BTreeMap<SetKey, SetMedians>,
}

impl LetterSets {
    /// Measure every letter that stands on a line of its own script's
    /// letters. Ideographs and the marks of Han text are a set of their own
    /// (see `han_evenness`), and a combining mark takes no room on the line.
    pub fn of(font: &Font) -> Result<LetterSets> {
        let mut glyphs = Vec::new();
        for g in font.ordered_glyphs() {
            if let Some(m) = measure_letter(font, g)? {
                glyphs.push(m);
            }
        }
        type Readings = (Vec<f64>, Vec<f64>, Vec<f64>);
        let mut by_set: BTreeMap<SetKey, Readings> = BTreeMap::new();
        for m in &glyphs {
            let (greys, weights, spots) = by_set.entry(m.set.clone()).or_default();
            greys.push(m.grey);
            weights.push(m.weight);
            spots.push(m.spot);
        }
        let medians = by_set
            .into_iter()
            .map(|(key, (mut greys, mut weights, mut spots))| {
                let letters = greys.len();
                (
                    key,
                    SetMedians {
                        grey: median(&mut greys),
                        weight: median(&mut weights),
                        spot: median(&mut spots),
                        letters,
                    },
                )
            })
            .collect();
        Ok(LetterSets { glyphs, medians })
    }

    pub fn get(&self, glyph: &str) -> Option<&LetterMeasure> {
        self.glyphs.iter().find(|m| m.glyph == glyph)
    }

    pub fn medians(&self, set: &SetKey) -> Option<&SetMedians> {
        self.medians.get(set)
    }

    pub fn glyphs(&self) -> &[LetterMeasure] {
        &self.glyphs
    }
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

fn outline_path(glyph: &Glyph) -> Result<BezPath> {
    let mut all = BezPath::new();
    for c in &glyph.outline {
        all.extend(c.path.to_bezpath()?);
    }
    Ok(all)
}

/// The set that a glyph belongs to, if it is a letter of a line: its first
/// code point is a letter or a figure, it stands proportionally, and it is
/// not a mark. A letter built on another letter of the same set (é on e)
/// sets as that letter does, and the review speaks of the letter once.
fn set_of(font: &Font, glyph: &Glyph) -> Option<SetKey> {
    let own = own_set(font, glyph)?;
    let stands_for_base = glyph.components.iter().any(|c| {
        c.base != glyph.name
            && font
                .glyphs
                .get(&c.base)
                .is_some_and(|base| own_set(font, base).as_ref() == Some(&own))
    });
    (!stands_for_base).then_some(own)
}

fn own_set(font: &Font, glyph: &Glyph) -> Option<SetKey> {
    let c = *glyph.unicodes.first()?;
    if glyph.is_mark() || font.full_width(glyph) || glyph.outline.is_empty() {
        return None;
    }
    let kind = LetterKind::of(c)?;
    let script = font.script_of_glyph(glyph).unwrap_or("common").to_owned();
    Some(SetKey { script, kind })
}

/// Measure one letter: `None` for a glyph that is not a letter of a line.
pub fn measure_letter(font: &Font, glyph: &Glyph) -> Result<Option<LetterMeasure>> {
    let Some(set) = set_of(font, glyph) else {
        return Ok(None);
    };
    if glyph.advance <= 0.0 {
        return Ok(None);
    }
    let path = outline_path(glyph)?;
    let bbox = path.bounding_box();
    if !(bbox.width() > 0.0 && bbox.height() > 0.0) {
        return Ok(None);
    }
    let pieces = MonotonePieces::across_y(&path);
    let band_top = match set.kind {
        LetterKind::Lowercase | LetterKind::Letters => font.metrics.x_height,
        LetterKind::Capitals | LetterKind::Figures => font.metrics.cap_height,
    };
    let grey = grey_in_band(&pieces, glyph.advance, 0.0, band_top);
    let pen = font.drawn_pen_of(glyph)?.width;
    // A letter that stands above or below the band (a raised ª, a modifier
    // letter) does not set beside the others in it.
    if !(bbox.y0 <= band_top / 2.0 && bbox.y1 >= band_top / 2.0) {
        return Ok(None);
    }
    let (weight, left, right) = stroke_weights(&path, &pieces, 0.0, band_top);
    let (side, side_at) = if left <= right {
        (left, "left")
    } else {
        (right, "right")
    };
    let (spot, spot_at) = darkest_spot(&pieces, bbox, pen * SPOT_RADIUS);
    Ok(Some(LetterMeasure {
        glyph: glyph.name.clone(),
        ch: glyph.unicodes[0],
        set,
        grey: round3(grey),
        weight: round3(weight),
        side: round3(side),
        side_at: side_at.to_owned(),
        spot: round3(spot),
        spot_at: [spot_at.0, spot_at.1],
    }))
}

/// The share of the band from `bottom` to `top` across `advance` that is ink.
fn grey_in_band(pieces: &MonotonePieces, advance: f64, bottom: f64, top: f64) -> f64 {
    if top <= bottom {
        return 0.0;
    }
    let mut inked = 0.0;
    for i in 0..GREY_ROWS {
        let y = bottom + (i as f64 + 0.5) * (top - bottom) / GREY_ROWS as f64;
        inked += pieces
            .ink_runs_at_y(y)
            .iter()
            .map(|(a, b)| b - a)
            .sum::<f64>();
    }
    inked / (GREY_ROWS as f64 * advance)
}

/// How many directions a stroke's thickness is read in. Eight directions
/// are 22.5 degrees apart, so the thinnest reading lies within 11.25
/// degrees of the stroke's own cross-section, and reads at most 2% wide.
const WEIGHT_DIRECTIONS: usize = 8;

/// The thickness of a letter's main strokes in the band: at the middle of
/// each ink run that a horizontal scan line crosses, the shortest way
/// through the ink in any direction; then the upper quartile of those.
///
/// The upper quartile, not the median, because a letter is as heavy as its
/// stems. A bowl that is drawn thin where it leaves a stem (a, b, p) fills
/// most of the scan lines with thin runs. By the median such a letter read
/// light, and a heavier pen for the whole letter then fattened its stem,
/// which is the stroke that a reader compares from letter to letter.
///
/// The length of the horizontal run alone is not the thickness. A line
/// across a diagonal stroke runs through more ink than the stroke is
/// thick, and a line along the top of a bowl runs the length of the curve.
/// Read that way, e, s, k, x and z measured a quarter heavier than n at one
/// and the same pen, and an evening thinned their pens until their stems
/// stood out as light beside the others.
///
/// With it come the thicknesses of the letter's two sides: of the run that
/// each scan line meets first from the left, and of the one that it meets
/// first from the right, and the median of each. The median, because a side
/// is one stroke for most of its height, and the eye reads the stroke, not
/// the place where it ends.
fn stroke_weights(
    path: &BezPath,
    pieces: &MonotonePieces,
    bottom: f64,
    top: f64,
) -> (f64, f64, f64) {
    if top <= bottom {
        return (0.0, 0.0, 0.0);
    }
    // The path turned by each direction, so that a horizontal scan line of
    // the turned path is a line in that direction through the letter.
    let turned: Vec<(kurbo::Affine, MonotonePieces)> = (1..WEIGHT_DIRECTIONS)
        .map(|k| {
            let angle = std::f64::consts::PI * k as f64 / WEIGHT_DIRECTIONS as f64;
            let turn = kurbo::Affine::rotate(-angle);
            let mut copy = path.clone();
            copy.apply_affine(turn);
            (turn, MonotonePieces::across_y(&copy))
        })
        .collect();
    let mut widths: Vec<f64> = Vec::new();
    let (mut lefts, mut rights): (Vec<f64>, Vec<f64>) = (Vec::new(), Vec::new());
    for i in 0..GREY_ROWS {
        let y = bottom + (i as f64 + 0.5) * (top - bottom) / GREY_ROWS as f64;
        let runs = pieces.ink_runs_at_y(y);
        let last = runs.len().saturating_sub(1);
        for (at, (a, b)) in runs.into_iter().enumerate() {
            let middle = kurbo::Point::new((a + b) / 2.0, y);
            let mut thinnest = b - a;
            for (turn, pieces) in &turned {
                let at = *turn * middle;
                // The run of the turned letter that holds the point. A
                // point on the very edge of the ink may fall beside every
                // run; that direction then says nothing.
                if let Some((from, to)) = pieces
                    .ink_runs_at_y(at.y)
                    .into_iter()
                    .find(|(from, to)| *from <= at.x && at.x <= *to)
                {
                    thinnest = thinnest.min(to - from);
                }
            }
            widths.push(thinnest);
            if at == 0 {
                lefts.push(thinnest);
            }
            if at == last {
                rights.push(thinnest);
            }
        }
    }
    if widths.is_empty() {
        return (0.0, 0.0, 0.0);
    }
    widths.sort_by(f64::total_cmp);
    (
        widths[widths.len() * 3 / 4],
        median(&mut lefts),
        median(&mut rights),
    )
}

/// The largest share of ink in a disc of radius `r` anywhere over `bbox`,
/// and the centre of that disc. The disc moves in steps of a quarter of its
/// radius; the ink in it is summed over scan lines that many units apart.
fn darkest_spot(pieces: &MonotonePieces, bbox: kurbo::Rect, r: f64) -> (f64, (f64, f64)) {
    if r <= 0.0 {
        return (0.0, (0.0, 0.0));
    }
    let step = r * SPOT_STEP;
    let rows: Vec<(f64, Vec<(f64, f64)>)> = {
        let mut rows = Vec::new();
        let mut y = bbox.y0 - r;
        while y <= bbox.y1 + r {
            rows.push((y, pieces.ink_runs_at_y(y)));
            y += step;
        }
        rows
    };
    let disc = std::f64::consts::PI * r * r;
    let mut best = (0.0_f64, (bbox.x0, bbox.y0));
    let reach = (r / step).ceil() as usize;
    for (k, (cy, _)) in rows.iter().enumerate() {
        let mut cx = bbox.x0;
        while cx <= bbox.x1 {
            let mut ink = 0.0;
            let lo = k.saturating_sub(reach);
            let hi = (k + reach).min(rows.len() - 1);
            for (y, runs) in &rows[lo..=hi] {
                let dy = y - cy;
                if dy.abs() >= r {
                    continue;
                }
                let half = (r * r - dy * dy).sqrt();
                let (x0, x1) = (cx - half, cx + half);
                for (a, b) in runs {
                    let overlap = b.min(x1) - a.max(x0);
                    if overlap > 0.0 {
                        ink += overlap * step;
                    }
                }
            }
            let share = ink / disc;
            if share > best.0 {
                best = (share, (cx, *cy));
            }
            cx += step;
        }
    }
    (best.0, (round1(best.1.0), round1(best.1.1)))
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

/// Whether the bands above were measured for a set: the lowercase, capitals
/// and figures of Latin, Cyrillic and Greek (a figure of text has no script
/// of its own), and the letters of Thai.
fn judged(set: &SetKey) -> bool {
    match set.kind {
        LetterKind::Lowercase | LetterKind::Capitals | LetterKind::Figures => {
            matches!(
                set.script.as_str(),
                "latin" | "cyrillic" | "greek" | "common"
            )
        }
        LetterKind::Letters => set.script == "thai",
    }
}

fn tidy(v: f64) -> String {
    format!("{:.2}", v)
}

fn finding(code: &str, severity: Severity, message: String, fix: String) -> Finding {
    Finding {
        code: code.into(),
        severity,
        message,
        fix,
    }
}

/// The band that a letter's stroke weight may lie in, as a fraction of its
/// set's median, before the review remarks on it. Grey has a wider band
/// because a letter's shape moves it; weight is what the eye reads, so the
/// band is tighter.
const WEIGHT_BAND: (f64, f64) = (0.82, 1.20);

/// How thin a lowercase letter's thinner side may be, as a fraction of its
/// set's stroke weight, before the review remarks on it. It depends on how
/// heavy the face is: `heaviness` is the set's stroke weight over the
/// x-height.
///
/// A regular face keeps the bowl that faces the neighbour as thick as a
/// stem; a bold one thins it, or the letter clots. Measured on 2026-11-14
/// in the upright faces of Arial, Verdana, Tahoma, Helvetica Neue and
/// Avenir Next, 24 in all:
///
/// - up to a heaviness of 0.17 (the regular weights), the thinnest side of
///   any lowercase letter is 0.87 to 0.93 of the stroke weight, and the
///   left side of `a` 0.89 to 1.00;
/// - at 0.22 to 0.28 (the bold weights), the thinnest is 0.74 to 0.82;
/// - at 0.33 and above (the black weights), 0.61 to 0.75.
///
/// The bound runs straight between those three, a little under them. One
/// face of the 24 lies under it: Avenir Next Medium, whose `a` reads 0.80
/// at a heaviness of 0.18.
///
/// The stroke weight alone did not see this: it reads a letter by its
/// stems, so an `a` whose bowl was drawn at 0.85 of the pen all round read
/// whole, and in a regular weight it stood out of every word as thin on
/// the left.
fn thinnest_side(heaviness: f64) -> f64 {
    const POINTS: [(f64, f64); 3] = [(0.17, 0.86), (0.23, 0.72), (0.33, 0.60)];
    let between =
        |(x0, y0): (f64, f64), (x1, y1): (f64, f64)| y0 + (y1 - y0) * (heaviness - x0) / (x1 - x0);
    if heaviness <= POINTS[0].0 {
        POINTS[0].1
    } else if heaviness <= POINTS[1].0 {
        between(POINTS[0], POINTS[1])
    } else if heaviness <= POINTS[2].0 {
        between(POINTS[1], POINTS[2])
    } else {
        POINTS[2].1
    }
}

/// The finding that `font review` reports about one letter beside the rest
/// of its set: a grey or a stroke weight far from the set's median.
pub(crate) fn findings(font: &Font, glyph: &Glyph, sets: &LetterSets) -> Result<Vec<Finding>> {
    let mut out = Vec::new();
    let Some(m) = sets.get(&glyph.name) else {
        return Ok(out);
    };
    let Some(medians) = sets.medians(&m.set) else {
        return Ok(out);
    };
    if medians.letters < LEAST_SET || medians.grey <= 0.0 {
        return Ok(out);
    }
    // Only a set that text faces were measured for is judged; the others
    // are measured, not judged. A placeholder is not compared either: the
    // review already asks for it to be accepted or drawn.
    if !judged(&m.set) || glyph.status == crate::model::GlyphStatus::Placeholder {
        return Ok(out);
    }
    let name = &glyph.name;
    let noun = m.set.kind.noun();
    let ratio = m.grey / medians.grey;
    let (lo, hi) = m.set.kind.grey_band();
    if ratio > hi || ratio < lo {
        let (patch, scale) = if ratio > hi {
            ("dark", hi / ratio)
        } else {
            ("light", lo / ratio)
        };
        let scale = (font.drawn_pen_scale(glyph)? * scale * 100.0).round() / 100.0;
        out.push(finding(
            "colour_off",
            Severity::Medium,
            format!(
                "sets a grey of {} across its advance, {} of its set's median {}: text faces keep a {noun} within {} to {} of its set, so it reads as a {patch} patch in a word",
                tidy(m.grey),
                tidy(ratio),
                tidy(medians.grey),
                tidy(lo),
                tidy(hi)
            ),
            format!(
                "{} (a pen of its own for this letter), or glyph set-sidebearings {name} to give it more or less white, or glyph set-skeleton {name} drawn with fewer or more strokes in the band",
                crate::han_evenness::set_pen_scale_command(glyph, scale)
            ),
        ));
    }
    // The stroke weight beside the set's: what a reader sees as a letter
    // that stands out of a word, where grey mixes in the letter's shape.
    if medians.weight > 0.0 && m.weight > 0.0 {
        let ratio = m.weight / medians.weight;
        let (lo, hi) = WEIGHT_BAND;
        if ratio > hi || ratio < lo {
            let (patch, scale) = if ratio > hi {
                ("heavier", hi / ratio)
            } else {
                ("lighter", lo / ratio)
            };
            let scale = (font.drawn_pen_scale(glyph)? * scale * 100.0).round() / 100.0;
            out.push(finding(
                "weight_off",
                Severity::Medium,
                format!(
                    "its strokes are {} wide, {} of its set's median {}: a {noun} that is {} than its neighbours stands out of a word",
                    tidy(m.weight),
                    tidy(ratio),
                    tidy(medians.weight),
                    patch
                ),
                format!(
                    "font even --letters --script {} (to bring every letter of the set to the median), or {}",
                    m.set.script,
                    crate::han_evenness::set_pen_scale_command(glyph, scale)
                ),
            ));
        }
    }
    // The thinner side beside the set's stroke weight: a bowl that is thin
    // where it faces the next letter, behind a stem that is whole.
    if m.set.kind == LetterKind::Lowercase
        && medians.weight > 0.0
        && m.side > 0.0
        && font.metrics.x_height > 0.0
    {
        let ratio = m.side / medians.weight;
        let least = thinnest_side(medians.weight / font.metrics.x_height);
        if ratio < least {
            out.push(finding(
                "side_thin",
                Severity::Medium,
                format!(
                    "its {} side is {} wide, {} of its set's stroke weight {}: text faces of this weight keep a letter's side above {}, so the letter reads thin beside its neighbours",
                    m.side_at,
                    tidy(m.side),
                    tidy(ratio),
                    tidy(medians.weight),
                    tidy(least)
                ),
                format!(
                    "glyph show {name} names the stroke on that side and its `width`; glyph set-skeleton {name} --strokes … with that stroke's width keys at 1 where it faces the next letter (it may stay thin where it leaves a stem), then glyph measure {name}"
                ),
            ));
        }
    }
    Ok(out)
}

/// The sets of a font as a reply: each set's medians and every letter's
/// readings, the darkest spots first.
#[derive(Debug, Clone, Serialize)]
pub struct LetterColour {
    pub sets: Vec<(SetKey, SetMedians)>,
    pub letters: Vec<LetterMeasure>,
}

/// Every letter's grey and darkest spot beside its set's medians.
pub fn letter_colour(font: &Font) -> Result<LetterColour> {
    let sets = LetterSets::of(font)?;
    if sets.glyphs.is_empty() {
        return Err(Error::new(
            ErrorCode::Validation,
            "the font draws no letter that stands on a line of its own",
        )
        .with_hint("Draw or accept some letters first: glyph derive --all."));
    }
    let mut letters = sets.glyphs.clone();
    letters.sort_by(|a, b| b.spot.total_cmp(&a.spot));
    Ok(LetterColour {
        sets: sets.medians.into_iter().collect(),
        letters,
    })
}

/// A letter evening: the pen scales that bring each letter of a set to its
/// set's median grey, as one change.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LetterEvening {
    /// The sets that were levelled, with the grey they were brought to.
    pub sets: Vec<EvenedSet>,
    /// The letters whose pen scale moved.
    pub evened: Vec<EvenedLetter>,
    /// The change, or `None` when the letters are even already.
    #[serde(skip)]
    pub op: Option<crate::Op>,
}

/// One set that an evening levelled.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EvenedSet {
    pub script: String,
    pub kind: String,
    /// The median stroke weight that the set was brought to.
    pub target: f64,
    /// How far its letters lay from the median before, as the largest
    /// fraction of the median.
    pub spread_before: f64,
    /// The same for the scales that the change gives them.
    pub spread_after: f64,
    pub letters: usize,
}

/// One letter that an evening moves.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EvenedLetter {
    pub glyph: String,
    /// The stroke weight it read, before the change.
    pub weight: f64,
    pub before: f64,
    pub after: f64,
}

/// The pen scale a stroke-led letter needs to set the median grey: its grey
/// moves with the ink it draws, and the pen draws it in step with its scale
/// in the first order.
const LETTER_SCALES: (f64, f64) = (0.8, 1.25);

/// Level the colour of every letter set: each letter draws at the pen scale
/// that brings its grey to its set's median, within the range in which a
/// stroke survives text size. A letter that would crack at its new scale
/// keeps the scale it has, and the reply names it. One change; a second run
/// finds nothing to do.
pub fn even_letters(font: &Font, scripts: &[String]) -> Result<LetterEvening> {
    // Grey does not move exactly with the pen, so one pass leaves the sets a
    // little apart. A few passes bring them together: the same rule that
    // `font even` follows for a Han set, and it leaves a second run with
    // nothing to do.
    let mut working = font.clone();
    // Each letter that moved: the weight and the scale it started with, and
    // the scale that the passes settled on.
    let mut moved: BTreeMap<String, EvenedLetter> = BTreeMap::new();
    let mut first: Option<LetterEvening> = None;
    let mut settled: Option<LetterEvening> = None;
    for _ in 0..8 {
        let evening = one_evening(&working, scripts)?;
        let Some(op) = &evening.op else {
            settled = Some(evening);
            break;
        };
        for evened in &evening.evened {
            moved
                .entry(evened.glyph.clone())
                .and_modify(|m| m.after = evened.after)
                .or_insert_with(|| evened.clone());
        }
        crate::ops::apply(&mut working, op)?;
        first.get_or_insert(evening);
    }
    // The sets as they measure with the settled scales. The passes ran out
    // before a pass found nothing to do only if the measure kept moving; the
    // font is then measured once more, so the reply says what the change
    // leaves, not what a pass expected.
    let settled = match settled {
        Some(settled) => settled,
        None => one_evening(&working, scripts)?,
    };
    let mut sets = first.map_or_else(|| settled.sets.clone(), |first| first.sets);
    for set in &mut sets {
        set.spread_after = settled
            .sets
            .iter()
            .find(|s| s.script == set.script && s.kind == set.kind)
            .map_or(set.spread_before, |s| s.spread_before);
    }
    // The change is the scales that the passes settled on, as one step, and
    // the reply names exactly those. A letter that came back to the scale it
    // had is not part of either.
    let evened: Vec<EvenedLetter> = moved
        .into_values()
        .filter(|m| (m.after - m.before).abs() > 1e-9)
        .collect();
    let ops: Vec<crate::Op> = evened
        .iter()
        .map(|m| crate::Op::SetPenScale {
            glyph: m.glyph.clone(),
            scale: Some(m.after),
            at_most: false,
        })
        .collect();
    let op = (!ops.is_empty()).then(|| crate::Op::Batch {
        label: Some(format!("even the weight of {} letters", ops.len())),
        ops,
    });
    Ok(LetterEvening { sets, evened, op })
}

/// One pass of the letter evening: for the font as it stands, the scales
/// that bring each letter to its set's median.
fn one_evening(font: &Font, scripts: &[String]) -> Result<LetterEvening> {
    let sets = LetterSets::of(font)?;
    let mut ops = Vec::new();
    let mut evened = Vec::new();
    let mut rows: BTreeMap<SetKey, EvenedSet> = BTreeMap::new();
    // What each set aims at: the median of the weights that its letters
    // would read with no pen scale of their own. A stroke's thickness moves
    // in step with the scale, so that weight is the one read now over the
    // scale. The median of the weights as they read now would move with
    // every earlier evening: a set in which half the letters were thinned
    // aimed at the thinned half, and thinned the letters that were right.
    let mut natural: BTreeMap<SetKey, Vec<f64>> = BTreeMap::new();
    for m in sets.glyphs() {
        if m.weight > 1e-6 {
            let scale = font.glyph(&m.glyph)?.pen_scale.unwrap_or(1.0);
            natural
                .entry(m.set.clone())
                .or_default()
                .push(m.weight / scale);
        }
    }
    let targets: BTreeMap<SetKey, f64> = natural
        .into_iter()
        .map(|(set, mut weights)| (set, median(&mut weights)))
        .collect();
    for m in sets.glyphs() {
        if !scripts.is_empty() && !scripts.iter().any(|tag| tag == &m.set.script) {
            continue;
        }
        let Some(medians) = sets.medians(&m.set) else {
            continue;
        };
        let target = targets.get(&m.set).copied().unwrap_or(0.0);
        if medians.letters < LEAST_SET || target <= 1e-6 || m.weight <= 1e-6 {
            continue;
        }
        let glyph = font.glyph(&m.glyph)?;
        if glyph.baked {
            continue;
        }
        let before = glyph.pen_scale.unwrap_or(1.0);
        // Half of the correction at a time: the grey answers a scale a little
        // unevenly, and a full step overshoots and comes back.
        // The evening itself stays within the range in which a stroke
        // survives text size. A scale that a person set outside that range
        // widens the range to itself: the evening never moves such a letter
        // further from the range, and never moves a letter that sits at its
        // set's median only to bring it into the range.
        // The scale that would bring the letter's weight to the target.
        let full = before * target / m.weight;
        let wanted = (before + 0.5 * (full - before))
            .clamp(LETTER_SCALES.0.min(before), LETTER_SCALES.1.max(before));
        let row = rows.entry(m.set.clone()).or_insert_with(|| EvenedSet {
            script: m.set.script.clone(),
            kind: m.set.kind.noun().to_owned(),
            target,
            spread_before: 0.0,
            spread_after: 0.0,
            letters: medians.letters,
        });
        row.spread_before = row.spread_before.max((m.weight / target - 1.0).abs());
        row.spread_after = row
            .spread_after
            .max(((m.weight * wanted / before) / target - 1.0).abs());
        // A step this small is the noise of the measure: the grey answers a
        // scale a little unevenly, and the passes would never settle.
        // The whole correction is compared, not the half step: by the half
        // step a letter 5% off stopped moving 3.5% short of its set.
        if (full - before).abs() < 0.03 {
            continue;
        }
        let mut probe = glyph.clone();
        probe.pen_scale = ((wanted - 1.0).abs() > 1e-9).then_some(wanted);
        probe.outline =
            crate::expand::expand_in(font, &probe, &crate::expand::ExpandOptions::default())?;
        let pen = font.pen_of(&probe).width;
        let cracks = crate::outline_checks::findings(font, &probe, pen, &[], true)?
            .iter()
            .filter(|f| f.code == "self_crowding")
            .count();
        if cracks > 0 {
            continue;
        }
        ops.push(crate::Op::SetPenScale {
            glyph: m.glyph.clone(),
            scale: Some(wanted),
            at_most: false,
        });
        evened.push(EvenedLetter {
            glyph: m.glyph.clone(),
            weight: m.weight,
            before,
            after: wanted,
        });
    }
    let op = (!ops.is_empty()).then(|| crate::Op::Batch {
        label: Some(format!("even the colour of {} letters", ops.len())),
        ops,
    });
    Ok(LetterEvening {
        sets: rows.into_values().collect(),
        evened,
        op,
    })
}
