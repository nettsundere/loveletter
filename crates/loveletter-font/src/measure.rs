//! Measure a glyph in numbers, as a type designer would check it by eye.
//! The measures are stem widths, counters, sidebearings, overshoot and
//! contrast. loveletter takes them straight from the outline with scan
//! lines, without pixels. So an agent can check a shape against the font's
//! rules without looking at a picture.

use kurbo::{BezPath, ParamCurve, ParamCurveExtrema, PathSeg, Point, Rect, Shape};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::model::{Font, Glyph};
use crate::{Error, ErrorCode, Result};

/// One glyph's measurements, in font units.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct GlyphMeasure {
    pub glyph: String,
    pub advance: f64,
    /// `[x0, y0, x1, y1]` of the outline; `None` for an empty glyph.
    pub bbox: Option<[f64; 4]>,
    pub left_sidebearing: Option<f64>,
    pub right_sidebearing: Option<f64>,
    /// The height of the horizontal scan that the stems were measured on.
    /// Of six scans through the glyph's zone, it is the one whose narrowest
    /// run is the median.
    pub scan_y: f64,
    /// The widths of the ink runs along the scan, from left to right:
    /// vertical stems and bowls.
    pub vertical_stems: Vec<f64>,
    /// The gaps between those runs: counters and inner spaces.
    pub counters: Vec<f64>,
    /// The x position of the vertical scan that the horizontals were
    /// measured on.
    pub scan_x: f64,
    /// The heights of the ink runs along the vertical scan, from bottom to
    /// top: horizontals, arches, and the tops and bottoms of bowls.
    pub horizontal_stems: Vec<f64>,
    /// How far the outline passes the nearest metric line, top and bottom
    /// (positive means past it).
    pub overshoot_top: Option<f64>,
    pub overshoot_bottom: Option<f64>,
    /// The thinnest horizontal divided by the thickest vertical. A value of
    /// 1 means monoline.
    pub contrast: Option<f64>,
    /// The pen width that this glyph is drawn with.
    pub pen_width: f64,
    /// The narrowest vertical stem width minus the pen width. It shows how
    /// far the drawn weight strays from the intended one. The narrowest run
    /// is the stem, and wider runs are bowls or diagonals that the scan cuts
    /// at a slant.
    pub stem_deviation: Option<f64>,
    /// How open the glyph's open counters are, in x-heights. The value is
    /// the mouth of a counter that opens sideways (`c`, `e`, `a`, `s`). It is
    /// measured from the middle of one terminal to the middle of the other,
    /// so a heavier pen does not close it. When there are two mouths, the
    /// value is their average. `None` for a glyph with no sideways mouth.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aperture: Option<f64>,
    /// For an ideograph: its face, colour and centre as fractions of the em.
    /// `font review` compares these numbers with the rest of its set (see
    /// `han_evenness`). `None` for every other glyph.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub han: Option<crate::han_evenness::HanGlyphMeasure>,
    /// For a letter of a line: its grey across its advance and its darkest
    /// spot, which `font review` compares with the rest of its set (see
    /// `letter_colour`). `None` for every other glyph.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub letter: Option<crate::letter_colour::LetterMeasure>,
}

/// The spread of measures over the whole font, from every glyph that has
/// an outline.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct FontMeasure {
    pub glyphs_measured: usize,
    pub pen_width: f64,
    /// Per glyph, the narrowest vertical run (its stem).
    pub vertical_stem: Spread,
    /// Per glyph, the thinnest horizontal run.
    pub horizontal_stem: Spread,
    pub left_sidebearing: Spread,
    pub right_sidebearing: Spread,
    /// Glyphs whose stem (narrowest vertical run) strays from the pen width
    /// by more than a tenth of it, worst first.
    pub stem_outliers: Vec<Outlier>,
    /// The terminal shapes, measured on the outlines: how many stroke feet
    /// are serifed, and how wide the terminals flare. These tell an antiqua
    /// from a grotesque when the font does not declare which it is.
    pub terminals_measured: TerminalMeasure,
}

/// loveletter counts a terminal as a serif when two things are true:
///
/// - its width is at least this factor of its stem width;
/// - it reaches past both sides of the stem.
///
/// A slab that reaches 0.15 of the pen width on each side passes the
/// first test, and the default serif (reach 0.42) measures about 1.8. The
/// second test keeps out a bar that runs off one side (E's floor, an
/// arch's shoulder). A grotesque butt or round end measures about the stem
/// width: 1.0.
pub const SERIF_FLARE: f64 = 1.3;
/// loveletter counts a terminal as plain (a butt, a round end, a slight
/// swell) when its width is within this factor of its stem width. An end
/// between the two factors is neither a clean serif nor a plain cut, and
/// it is left out of the count.
pub const PLAIN_FLARE: f64 = 1.1;
/// How far a serif's bar must reach past each side of its stem, as a
/// fraction of the pen width, to count as a serif and not as a bar off one
/// side.
const SIDE_REACH: f64 = 0.1;
/// A serif's bar reaches about as far on each side of its stem: the longer
/// side is at most this many times the shorter. A foot that reaches much
/// further on one side is a bowl, a cup or a tail beside the stem, not a
/// serif.
const SERIF_BALANCE: f64 = 3.0;

/// One font's terminal shapes, measured on the outlines alone. They are:
///
/// - how many stroke feet are serifed (a terminal wider than its stem,
///   flaring or bracketed);
/// - the mean flare of every foot, which is the terminal's width divided by
///   its stem's width.
///
/// A grotesque's butts and round ends measure about 1.0, and an antiqua's
/// serifs measure wider. loveletter measures only the feet of straight
/// vertical stems. The foot is the one end where a serif face and a
/// grotesque differ cleanly. A head that meets an arch or a bowl is a join,
/// not a terminal.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TerminalMeasure {
    /// How many stroke feet were measured.
    pub count: usize,
    /// The fraction of those feet that are serifed, from 0 to 1. Like the
    /// percentile tails, it is `None` until there are [`MIN_P10`] feet,
    /// because a fraction of fewer feet is noise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub serif_share: Option<f64>,
    /// The mean of terminal width divided by stem width across the feet.
    /// Like `serif_share`, it is `None` under [`MIN_P10`] feet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flare_ratio_mean: Option<f64>,
}

impl TerminalMeasure {
    /// The serif fraction and the mean flare from `flares`, which holds one
    /// flare ratio per stroke foot. Like the percentile tails, both stay
    /// `None` under [`MIN_P10`] feet, because then they are noise.
    pub fn of(flares: &[f64]) -> TerminalMeasure {
        let count = flares.len();
        let (serif_share, flare_ratio_mean) = if count >= MIN_P10 {
            let serifed = flares.iter().filter(|r| **r >= SERIF_FLARE).count();
            let mean = flares.iter().sum::<f64>() / count as f64;
            (Some(serifed as f64 / count as f64), Some(mean))
        } else {
            (None, None)
        };
        TerminalMeasure {
            count,
            serif_share: serif_share.map(round_3),
            flare_ratio_mean: flare_ratio_mean.map(round_3),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Default)]
pub struct Spread {
    pub count: usize,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub mean: Option<f64>,
    pub stddev: Option<f64>,
    /// The median (p50) of the spread, in the same units as `mean`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub median: Option<f64>,
    /// The 10th and 90th percentile: the two tails that a reader looks at
    /// first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p10: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p90: Option<f64>,
    /// The full p5/10/25/50/75/90/95 fan. It is kept out of the JSON reply,
    /// because the signature reports it only with `--detailed`. But
    /// `qualities` reads it from here, so the fan and the headline numbers
    /// come from one computation.
    #[serde(skip)]
    pub fan: Option<PercentileFan>,
}

/// The seven-number fan of a distribution, from tail to tail. Each field
/// is `None` when the sample is too small for that percentile to mean
/// anything. The median needs one sample and the quartiles need four.
/// p10/p90 need ten, so that the tenth percentile is not a single sample.
/// p5/p95 need twenty.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Default)]
pub struct PercentileFan {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p5: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p10: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p25: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p50: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p75: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p90: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p95: Option<f64>,
}

/// How many samples a percentile needs before it is more than a single
/// sample: for the quartiles, the 10th/90th percentile, and the 5th/95th
/// tails.
pub const MIN_P25: usize = 4;
pub const MIN_P10: usize = 10;
pub const MIN_P5: usize = 20;

/// The value at fraction `q` (0 to 1) of `sorted` values, interpolated
/// between the two nearest ranks. This is the type-7 rule, which most tools
/// use. `None` for no samples.
pub fn percentile(sorted: &[f64], q: f64) -> Option<f64> {
    match sorted.len() {
        0 => None,
        1 => Some(sorted[0]),
        n => {
            let pos = (n - 1) as f64 * q;
            let (lo, hi) = (pos.floor() as usize, pos.ceil() as usize);
            let frac = pos - pos.floor();
            Some(sorted[lo] + (sorted[hi] - sorted[lo]) * frac)
        }
    }
}

/// The full fan of `sorted` values. A tail percentile is left `None` where
/// the sample is too small for it to mean anything.
pub fn percentiles_of(sorted: &[f64]) -> PercentileFan {
    let n = sorted.len();
    let gated = |min: usize, q: f64| {
        if n >= min {
            percentile(sorted, q)
        } else {
            None
        }
    };
    PercentileFan {
        p5: gated(MIN_P5, 0.05),
        p10: gated(MIN_P10, 0.10),
        p25: gated(MIN_P25, 0.25),
        p50: percentile(sorted, 0.50),
        p75: gated(MIN_P25, 0.75),
        p90: gated(MIN_P10, 0.90),
        p95: gated(MIN_P5, 0.95),
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Outlier {
    pub glyph: String,
    pub vertical_stem: f64,
    pub deviation: f64,
}

/// Ink runs `(x0, x1)` where the horizontal line at `y` crosses filled parts
/// of `path`, using the non-zero rule.
pub fn ink_runs_at_y(path: &BezPath, y: f64) -> Vec<(f64, f64)> {
    runs_from_crossings(crossings(path, y, |p| (p.x, p.y)))
}

/// Ink runs `(y0, y1)` where the vertical line at `x` crosses `path`.
pub fn ink_runs_at_x(path: &BezPath, x: f64) -> Vec<(f64, f64)> {
    runs_from_crossings(crossings(path, x, |p| (p.y, p.x)))
}

/// An outline cut once into the pieces that every scan line would cut it
/// into (see [`crossings`]). It serves callers that scan one outline on many
/// lines. A kerning profile scans an outline on hundreds of rows, and
/// cutting the outline again for each row cost more than finding the
/// crossings. The runs are the same as those of [`ink_runs_at_y`].
#[derive(Debug, Clone)]
pub struct MonotonePieces {
    /// Each piece, with its start and end positions across the scan.
    pieces: Vec<(PathSeg, f64, f64)>,
}

impl MonotonePieces {
    /// `path` cut for horizontal scan lines (with `y` across the scan).
    pub fn across_y(path: &BezPath) -> Self {
        let mut pieces = Vec::new();
        for seg in path.segments() {
            for range in seg.extrema_ranges() {
                let piece = seg.subsegment(range);
                pieces.push((piece, piece.start().y, piece.end().y));
            }
        }
        MonotonePieces { pieces }
    }

    /// Ink runs `(x0, x1)` where the horizontal line at `y` crosses filled
    /// parts of the outline. The result equals that of [`ink_runs_at_y`] for
    /// the same path.
    pub fn ink_runs_at_y(&self, y: f64) -> Vec<(f64, f64)> {
        let split = |p: Point| (p.x, p.y);
        runs_from_crossings(
            self.pieces
                .iter()
                .filter_map(|(piece, a, b)| crossing(piece, *a, *b, y, &split))
                .collect(),
        )
    }
}

/// Where the outline crosses the scan line `across == at`, and in which
/// direction. `split` gives a point's (along, across) coordinates.
///
/// Each segment is cut at its extrema into pieces that only rise or only
/// fall across the scan. A piece crosses when its start and end lie on
/// different sides, by the half-open rule: the piece covers `[low, high)`.
/// The rule has three results:
///
/// - a scan through a point of the outline counts the crossing there
///   exactly once;
/// - a scan that touches the outline at a peak or a valley counts it twice
///   (in and out) or not at all;
/// - a piece that lies along the scan never counts.
fn crossings(path: &BezPath, at: f64, split: impl Fn(Point) -> (f64, f64)) -> Vec<(f64, i32)> {
    let mut out = Vec::new();
    for seg in path.segments() {
        for range in seg.extrema_ranges() {
            let piece = seg.subsegment(range);
            let (_, a) = split(piece.start());
            let (_, b) = split(piece.end());
            out.extend(crossing(&piece, a, b, at, &split));
        }
    }
    out
}

/// Where a piece crosses the scan line at `at`, and in which direction.
/// The piece only rises or only falls across the scan, from `a` to `b`.
/// `None` where it does not cross.
fn crossing(
    piece: &PathSeg,
    a: f64,
    b: f64,
    at: f64,
    split: &impl Fn(Point) -> (f64, f64),
) -> Option<(f64, i32)> {
    if a == b || !(a.min(b) <= at && at < a.max(b)) {
        return None;
    }
    let rising = b > a;
    // The piece is monotonic across the scan, so bisection finds the
    // crossing.
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..52 {
        let mid = 0.5 * (lo + hi);
        let v = split(piece.eval(mid)).1;
        if (v < at) == rising {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let along = split(piece.eval(0.5 * (lo + hi))).0;
    Some((along, if rising { 1 } else { -1 }))
}

fn runs_from_crossings(mut crossings: Vec<(f64, i32)>) -> Vec<(f64, f64)> {
    crossings.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut runs = Vec::new();
    let mut winding = 0;
    let mut start = 0.0;
    for (position, direction) in crossings {
        let before = winding;
        winding += direction;
        if before == 0 && winding != 0 {
            start = position;
        } else if before != 0 && winding == 0 && position - start > 1e-6 {
            runs.push((start, position));
        }
    }
    runs
}

/// The ink that a level line at height `y` crosses in a glyph, left to
/// right: what `glyph measure --across` reports. The measure's own scan picks
/// its height itself; this one is the person's. So whether the legs of a bold
/// `n` keep the thickness of a stem is one command, not a script that walks
/// the curves (item 384).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct InkAcross {
    /// The height of the line, in font units.
    pub y: f64,
    /// Each run of ink along the line, from left to right.
    pub runs: Vec<InkRun>,
}

/// One run of ink along a line: where it starts and how wide it is.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct InkRun {
    pub from: f64,
    pub width: f64,
}

/// The ink that a level line at height `y` crosses in `glyph`'s outline.
pub fn ink_across(glyph: &Glyph, y: f64) -> Result<InkAcross> {
    let path = outline_path(glyph)?;
    Ok(InkAcross {
        y,
        runs: ink_runs_at_y(&path, y)
            .into_iter()
            .map(|(a, b)| InkRun {
                from: tidy(a),
                width: tidy(b - a),
            })
            .collect(),
    })
}

fn outline_path(glyph: &Glyph) -> Result<BezPath> {
    let mut all = BezPath::new();
    for c in &glyph.outline {
        all.extend(c.path.to_bezpath()?);
    }
    Ok(all)
}

/// [`measure_glyph`] for each of `names`, or for every glyph in the font's
/// order when `None`. The glyphs are measured in parallel, because one
/// glyph's numbers do not depend on another's.
pub fn measure_glyphs(font: &Font, names: Option<&[String]>) -> Result<Vec<GlyphMeasure>> {
    use rayon::prelude::*;
    let glyphs: Vec<&Glyph> = match names {
        Some(names) => names.iter().map(|n| font.glyph(n)).collect::<Result<_>>()?,
        None => font.ordered_glyphs().collect(),
    };
    glyphs.par_iter().map(|g| measure_glyph(font, g)).collect()
}

/// Measure one glyph against the font's metrics and style.
pub fn measure_glyph(font: &Font, glyph: &Glyph) -> Result<GlyphMeasure> {
    let path = outline_path(glyph)?;
    let pen_width = font.pen_of(glyph).width;
    if path.elements().is_empty() {
        return Ok(GlyphMeasure {
            glyph: glyph.name.clone(),
            advance: glyph.advance,
            bbox: None,
            left_sidebearing: None,
            right_sidebearing: None,
            scan_y: 0.0,
            vertical_stems: Vec::new(),
            counters: Vec::new(),
            scan_x: 0.0,
            horizontal_stems: Vec::new(),
            overshoot_top: None,
            overshoot_bottom: None,
            contrast: None,
            pen_width,
            stem_deviation: None,
            aperture: None,
            han: None,
            letter: None,
        });
    }
    let bbox: Rect = path.bounding_box();
    let m = &font.metrics;
    // No single height avoids every crossbar, join and graze. So scan six
    // heights through the glyph's zone, and keep the one whose narrowest
    // run is the median. The stem shows up at every height, but the
    // accidents do not.
    let zone_top = if bbox.y1 <= m.x_height + font.style.rules.overshoot + 1.0 {
        m.x_height
    } else {
        m.cap_height
    };
    let scans: Vec<(f64, Vec<(f64, f64)>)> = [0.2, 0.3, 0.4, 0.5, 0.6, 0.7]
        .iter()
        .map(|f| {
            let y = zone_top * f;
            (y, ink_runs_at_y(&path, y))
        })
        .collect();
    let narrowest_of = |runs: &[(f64, f64)]| {
        runs.iter()
            .map(|(a, b)| b - a)
            // A narrower run is a graze. A wider run is a bar or two merged
            // strokes.
            .filter(|w| *w >= pen_width * 0.5 && *w <= pen_width * 2.0)
            .reduce(f64::min)
    };
    let mut ranked: Vec<(f64, usize)> = scans
        .iter()
        .enumerate()
        .filter_map(|(i, (_, runs))| narrowest_of(runs).map(|w| (w, i)))
        .collect();
    ranked.sort_by(|a, b| a.0.total_cmp(&b.0));
    let chosen = ranked.get(ranked.len() / 2).map(|(_, i)| *i).unwrap_or(2);
    let (scan_y, vertical_runs) = (scans[chosen].0, scans[chosen].1.clone());
    let vertical_stems: Vec<f64> = vertical_runs.iter().map(|(a, b)| tidy(b - a)).collect();
    let counters: Vec<f64> = vertical_runs
        .windows(2)
        .map(|w| tidy(w[1].0 - w[0].1))
        .collect();
    let scan_x = (bbox.x0 + bbox.x1) / 2.0;
    let horizontal_stems: Vec<f64> = ink_runs_at_x(&path, scan_x)
        .iter()
        .map(|(a, b)| tidy(b - a))
        .collect();
    let lines = [0.0, m.x_height, m.cap_height, m.ascender, m.descender];
    let nearest = |y: f64| {
        lines
            .iter()
            .copied()
            .min_by(|a, b| (y - a).abs().total_cmp(&(y - b).abs()))
            .unwrap_or(0.0)
    };
    let thickest_vertical = vertical_stems.iter().copied().reduce(f64::max);
    let narrowest_vertical = vertical_stems.iter().copied().reduce(f64::min);
    let thinnest_horizontal = horizontal_stems
        .iter()
        .copied()
        .fold(None, |acc: Option<f64>, v| {
            Some(acc.map_or(v, |a| a.min(v)))
        });
    let sides = crate::spacing::sidebearings_of(font, glyph)?;
    Ok(GlyphMeasure {
        glyph: glyph.name.clone(),
        advance: glyph.advance,
        bbox: Some([tidy(bbox.x0), tidy(bbox.y0), tidy(bbox.x1), tidy(bbox.y1)]),
        // Measured as `glyph set-sidebearings` sets them. For a letter drawn
        // to join, they are measured beside its body, because its joins
        // reach the edges.
        left_sidebearing: Some(tidy(sides.map_or(bbox.x0, |s| s.0))),
        right_sidebearing: Some(tidy(sides.map_or(glyph.advance - bbox.x1, |s| s.1))),
        scan_y,
        vertical_stems,
        counters,
        scan_x: tidy(scan_x),
        horizontal_stems,
        overshoot_top: Some(tidy(bbox.y1 - nearest(bbox.y1))),
        overshoot_bottom: Some(tidy(nearest(bbox.y0) - bbox.y0)),
        contrast: match (thinnest_horizontal, thickest_vertical) {
            (Some(h), Some(v)) if v > 0.0 => Some(tidy(h / v)),
            _ => None,
        },
        pen_width,
        stem_deviation: narrowest_vertical.map(|v| tidy(v - pen_width)),
        aperture: if glyph.unicodes.iter().any(|c| APERTURE_LETTERS.contains(c)) {
            let body = letter_body(&path);
            aperture_of(&body, &body.bounding_box(), pen_width, m.x_height)
        } else {
            None
        },
        letter: crate::letter_colour::measure_letter(font, glyph)?,
        han: if crate::han_evenness::ideograph(glyph) && font.full_width(glyph) {
            crate::han_evenness::measure_han_glyph(font, glyph)?
        } else {
            None
        },
    })
}

/// The letters whose openness a designer calls aperture: the letters with
/// open counters in the Latin and Cyrillic alphabets.
pub const APERTURE_LETTERS: &[char] = &[
    'c', 'e', 'a', 's', 'C', 'G', 'S', '\u{441}', '\u{435}', '\u{451}', '\u{430}', '\u{44D}',
    '\u{437}', '\u{421}', '\u{415}', '\u{417}', '\u{42D}',
];

/// The mouth of every counter that opens to the left or the right.
///
/// The outline's points nearest that edge are the ends of ink there. When
/// the side is a mouth, they fall into two groups along y: an upper and a
/// lower terminal. When it is not, they form one group (a stem, a bowl).
///
/// The zone starts a quarter of the pen width deep, where only the cut
/// ends of the terminals lie. It widens only when one terminal falls short
/// of the other. Examples are the `e`, or a serif face's `c` whose upper
/// terminal has a beak well past the lower one. A line from the middle of
/// the mouth into the glyph must meet ink again, so that the white is
/// bounded on three sides.
///
/// The mouth is the distance between the centres of the two groups, in
/// x-heights. So it measures the drawing and not the pen. Two mouths (an
/// `s`) are averaged.
fn aperture_of(path: &BezPath, bbox: &Rect, pen_width: f64, x_height: f64) -> Option<f64> {
    if x_height <= 0.0 || bbox.width() <= 2.0 * pen_width {
        return None;
    }
    // Points evenly spaced along the outline's curves, so that the centres
    // of the groups follow the drawing and not how it is stored. The same
    // letter gives the same result as cubics in the source or as quadratics
    // in a build. Along a straight edge, only its two ends are the
    // outline's own points. Extra points a quarter of the pen width apart
    // fill the edge between them, but they join a group only in the deep
    // passes. Without them, a line's two ends alone would split one flange
    // into two groups.
    let mut points: Vec<(kurbo::Point, bool)> = Vec::new();
    let step = (pen_width / 4.0).max(1.0);
    let fine = (pen_width / 40.0).max(0.5);
    for seg in path.segments() {
        let from = seg.start();
        let to = seg.end();
        match seg {
            kurbo::PathSeg::Line(_) => {
                points.push((from, true));
                let n = ((to - from).hypot() / step).floor() as usize;
                for k in 1..n {
                    points.push((from.lerp(to, k as f64 / n as f64), false));
                }
            }
            curve => {
                use kurbo::{ParamCurve, ParamCurveArclen};
                let length = curve.arclen(0.05);
                let n = ((length / fine).ceil() as usize).max(1);
                for k in 0..n {
                    let t = curve.inv_arclen(length * k as f64 / n as f64, 0.05);
                    points.push((curve.eval(t), true));
                }
            }
        }
    }
    let mut mouths = Vec::new();
    for right_side in [true, false] {
        for depth in [0.25, 0.5, 1.0, 1.5, 2.0] {
            let edge_x = if right_side {
                bbox.x1 - pen_width * depth
            } else {
                bbox.x0 + pen_width * depth
            };
            // Down to one pen width deep, only the outline's own points
            // measure the mouth, as they always have. Deeper (for a terminal
            // whose beak reaches far past the other), the extra points along
            // straight edges fill in, so that one flange forms one group.
            let deep = depth > 1.0;
            let mut ys: Vec<(f64, bool, f64)> = points
                .iter()
                .filter(|(p, own)| {
                    (*own || deep)
                        && if right_side {
                            p.x >= edge_x
                        } else {
                            p.x <= edge_x
                        }
                })
                .map(|(p, own)| (p.y, *own, p.x))
                .collect();
            ys.sort_by(|a, b| a.0.total_cmp(&b.0));
            // Split into groups where the ink stops for at least half the pen
            // width.
            let mut groups: Vec<Vec<(f64, bool, f64)>> = Vec::new();
            for y in ys {
                match groups.last_mut() {
                    Some(g) if y.0 - g[g.len() - 1].0 <= pen_width * 0.5 => g.push(y),
                    _ => groups.push(vec![y]),
                }
            }
            let [lower, upper] = &groups[..] else {
                continue;
            };
            // The centre of each group on the page. A terminal can end in a
            // level run (the hook of a serif `a`). Such a terminal opens the
            // mouth by drawing back along the level. So the mouth is the
            // distance between the centres, not between their heights alone.
            // Stacked terminals (c, e, s) differ little in x, so for them the
            // result is the same as with the heights.
            let centre = |g: &Vec<(f64, bool, f64)>| {
                let own: Vec<kurbo::Point> = g
                    .iter()
                    .filter(|(_, o, _)| *o)
                    .map(|&(y, _, x)| kurbo::Point::new(x, y))
                    .collect();
                let n = own.len().max(1) as f64;
                kurbo::Point::new(
                    own.iter().map(|p| p.x).sum::<f64>() / n,
                    own.iter().map(|p| p.y).sum::<f64>() / n,
                )
            };
            let (lower_c, upper_c) = (centre(lower), centre(upper));
            let mouth_y = (lower[lower.len() - 1].0 + upper[0].0) / 2.0;
            let runs = ink_runs_at_y(path, mouth_y);
            let bounded = runs
                .iter()
                .any(|(a, b)| if right_side { *b < edge_x } else { *a > edge_x });
            // A mouth is white at the edge between its two terminals. A
            // straight side (the stem of an `a`) has outline points only at its
            // ends. So its points fall into two groups with ink between them,
            // and that is a stem, not a mouth.
            let open = !runs.iter().any(|(a, b)| {
                if right_side {
                    *b >= edge_x
                } else {
                    *a <= edge_x
                }
            });
            if bounded && open {
                mouths.push((upper_c - lower_c).hypot() / x_height);
                break;
            }
        }
    }
    if mouths.is_empty() {
        None
    } else {
        Some(((mouths.iter().sum::<f64>() / mouths.len() as f64) * 100.0).round() / 100.0)
    }
}

/// The letter without the marks drawn apart from it: the contour that holds
/// the most ink, the counters inside it, and every contour that shares a
/// height with it. The dots of ё and the accents drawn into a letter stand
/// wholly above its body, and they are left out, so that a mouth is measured
/// on the body alone. The mouth of ё is then е's, however wide its dots
/// stand, and `glyph aperture` finds the mouth that the review measured.
pub(crate) fn letter_body(path: &BezPath) -> BezPath {
    use kurbo::Shape as _;
    let mut contours: Vec<BezPath> = Vec::new();
    for el in path.elements() {
        if let kurbo::PathEl::MoveTo(_) = el {
            contours.push(BezPath::new());
        }
        if let Some(last) = contours.last_mut() {
            last.push(*el);
        }
    }
    let Some(body) = contours
        .iter()
        .map(|c| c.bounding_box())
        .max_by(|a, b| a.area().total_cmp(&b.area()))
    else {
        return path.clone();
    };
    let mut out = BezPath::new();
    for contour in contours {
        let b = contour.bounding_box();
        // A contour wholly above or wholly below the body is a mark apart from it.
        if b.y0 < body.y1 - 0.5 && b.y1 > body.y0 + 0.5 {
            out.extend(contour);
        }
    }
    out
}

/// The font's aperture: the mean mouth of its open letters, in x-heights,
/// and how many letters it was measured on.
pub fn aperture_mean(font: &Font) -> Result<(Option<f64>, usize)> {
    let mut values = Vec::new();
    for glyph in font.ordered_glyphs() {
        if glyph.outline.is_empty() || !glyph.unicodes.iter().any(|c| APERTURE_LETTERS.contains(c))
        {
            continue;
        }
        if let Some(a) = measure_glyph(font, glyph)?.aperture {
            values.push(a);
        }
    }
    let n = values.len();
    if n == 0 {
        return Ok((None, 0));
    }
    Ok((
        Some(((values.iter().sum::<f64>() / n as f64) * 1000.0).round() / 1000.0),
        n,
    ))
}

/// Measure every glyph with an outline and summarise the spread.
pub fn measure_font(font: &Font) -> Result<FontMeasure> {
    let mut verticals = Vec::new();
    let mut horizontals = Vec::new();
    let mut lefts = Vec::new();
    let mut rights = Vec::new();
    let mut outliers = Vec::new();
    let mut measured = 0;
    let mut terminal_flares = Vec::new();
    let pen_width = font.style.pen.width;
    // A mark is a small piece drawn on a base, not a letter on the line.
    // Its dots and strokes would count as stems and sides of their own. A
    // mark takes no room, and for a font read back from a file, that zero
    // advance is the only sign of a mark.
    for glyph in font
        .ordered_glyphs()
        .filter(|g| !g.is_mark() && g.advance > 0.0)
    {
        let m = measure_glyph(font, glyph)?;
        if m.bbox.is_none() {
            continue;
        }
        measured += 1;
        // One stem per glyph: the narrowest run that is a stem at all. Bowls
        // and diagonals measure wider, and a bar that the scan cuts lengthwise
        // is not a stem.
        let stem = m
            .vertical_stems
            .iter()
            .copied()
            .filter(|w| *w >= pen_width * 0.5 && *w <= pen_width * 2.0)
            .reduce(f64::min);
        verticals.extend(stem);
        horizontals.extend(m.horizontal_stems.iter().copied().reduce(f64::min));
        lefts.extend(m.left_sidebearing);
        rights.extend(m.right_sidebearing);
        if let Some(stem) = stem {
            let deviation = stem - m.pen_width;
            if deviation.abs() > m.pen_width * 0.1 {
                outliers.push(Outlier {
                    glyph: glyph.name.clone(),
                    vertical_stem: stem,
                    deviation: tidy(deviation),
                });
            }
        }
        // The terminal shapes are measured on the same outline as the stems.
        // loveletter takes the runs at the same scan, then widens them and
        // compares them at each stem's foot. Only letters are measured,
        // because serifs belong to letters. A currency sign's bar, a
        // ligature's borrowed strokes or a mark's dot would count as stems
        // of their own.
        if glyph.unicodes.iter().any(|c| c.is_alphabetic()) {
            let path = outline_path(glyph)?;
            let runs = ink_runs_at_y(&path, m.scan_y);
            terminal_flares.extend(terminal_flares_of(&path, &runs, m.scan_y, m.pen_width));
        }
    }
    outliers.sort_by(|a, b| b.deviation.abs().total_cmp(&a.deviation.abs()));
    if measured == 0 {
        return Err(
            Error::new(ErrorCode::Validation, "no glyph has an outline to measure")
                .with_hint("Run `glyph derive --all` or draw glyphs with `glyph set-skeleton`."),
        );
    }
    Ok(FontMeasure {
        glyphs_measured: measured,
        pen_width,
        vertical_stem: spread(&verticals),
        horizontal_stem: spread(&horizontals),
        left_sidebearing: spread(&lefts),
        right_sidebearing: spread(&rights),
        stem_outliers: outliers,
        terminals_measured: TerminalMeasure::of(&terminal_flares),
    })
}

fn spread(values: &[f64]) -> Spread {
    if values.is_empty() {
        return Spread::default();
    }
    let n = values.len() as f64;
    let mean = values.iter().sum::<f64>() / n;
    let variance = values.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / n;
    let mut sorted = values.to_vec();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let fan = percentiles_of(&sorted);
    Spread {
        count: values.len(),
        min: values.iter().copied().reduce(f64::min).map(tidy),
        max: values.iter().copied().reduce(f64::max).map(tidy),
        mean: Some(tidy(mean)),
        stddev: Some(tidy(variance.sqrt())),
        median: fan.p50.map(tidy),
        p10: fan.p10.map(tidy),
        p90: fan.p90.map(tidy),
        fan: Some(PercentileFan {
            p5: fan.p5.map(tidy),
            p10: fan.p10.map(tidy),
            p25: fan.p25.map(tidy),
            p50: fan.p50.map(tidy),
            p75: fan.p75.map(tidy),
            p90: fan.p90.map(tidy),
            p95: fan.p95.map(tidy),
        }),
    }
}

fn tidy(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

fn round_3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

/// The flare of every free foot of one glyph, measured on the outline
/// alone. The flare is the widest ink run at the foot of each straight
/// vertical stem, divided by the stem's own width. A serif foot measures
/// wider than the stem, and a grotesque butt or round end measures about
/// the stem's width. `stems` are the ink runs at `scan_y`, the same scan
/// that `measure_glyph` measures the stems on. `pen` is the glyph's pen
/// width.
fn terminal_flares_of(path: &BezPath, stems: &[(f64, f64)], scan_y: f64, pen: f64) -> Vec<f64> {
    if pen <= 0.0 || scan_y <= 0.0 {
        return Vec::new();
    }
    let pieces = MonotonePieces::across_y(path);
    // Every stem-wide run near the foot, straight or not. A floor or a bowl
    // bottom that joins two of them is not a terminal (see `end_flare`). On
    // this lower scan, a bowl's side sits near where it meets the baseline,
    // so a bowl bottom counts as the join that it is.
    let others: Vec<f64> = pieces
        .ink_runs_at_y(scan_y * 0.4)
        .into_iter()
        .filter(|(a, b)| (pen * 0.5..=pen * 2.0).contains(&(b - a)))
        .map(|(a, b)| (a + b) / 2.0)
        .collect();
    // The stems worth measuring are those that are also straight. A
    // straight stem's run has the same place and width at two other
    // heights. A bowl's side or a diagonal moves between them.
    let mut candidates: Vec<(f64, (f64, f64, f64))> = Vec::new();
    for &(a, b) in stems {
        let w = b - a;
        // Keep only runs that are stems at all. Bowls and bars measure
        // wider, and a graze measures narrower.
        if !(pen * 0.5..=pen * 2.0).contains(&w) {
            continue;
        }
        let c = (a + b) / 2.0;
        let straight = [scan_y * 0.4, scan_y * 0.7].into_iter().all(|y| {
            pieces.ink_runs_at_y(y).iter().any(|&(p, q)| {
                ((p + q) / 2.0 - c).abs() <= pen * 0.15 && ((q - p) - w).abs() <= pen * 0.3
            })
        });
        if straight {
            candidates.push((c, (a, b, w)));
        }
    }
    let mut flares = Vec::new();
    for &(c, stem) in &candidates {
        // The stem's vertical extent at its centre.
        let Some(&(y0, _)) = ink_runs_at_x(path, c)
            .iter()
            .find(|(lo, hi)| *lo <= scan_y && scan_y <= *hi)
        else {
            continue;
        };
        // Ink that keeps running below the foot is a descender (j, р, у),
        // not a terminal that stands on the line. A round cap reaches down
        // half the pen width and stops. The head is not measured. A stem
        // that ends in an arch or a bowl (n, m, b, d) joins there, and the
        // outline alone cannot tell that join from a serif head. The foot
        // is where a serif face and a grotesque differ cleanly.
        if pieces
            .ink_runs_at_y(y0 - pen * 0.8)
            .iter()
            .any(|&(p, q)| p <= c && c <= q)
        {
            continue;
        }
        flares.extend(end_flare(
            &pieces,
            c,
            stem,
            y0,
            y0 + pen * 1.2,
            pen,
            &others,
        ));
    }
    flares
}

/// The flare of one stem foot: the widest ink run across the stem over the
/// band `lo..hi`, divided by the stem's own width. It is given only when
/// the foot is a clean terminal. That is a serif (wider than the stem, past
/// both sides) or a plain butt or round end (about the stem's width).
/// `None` when the foot is neither: a bar that runs off one side (E's
/// floor, an arch's shoulder) or a swell between the two. `stem` is the
/// run at the stem scan, as `(left, right, width)`.
fn end_flare(
    pieces: &MonotonePieces,
    c: f64,
    stem: (f64, f64, f64),
    lo: f64,
    hi: f64,
    pen: f64,
    others: &[f64],
) -> Option<f64> {
    let mut widest: Option<(f64, f64)> = None;
    for k in 0..=8 {
        let y = lo + (hi - lo) * f64::from(k) / 8.0;
        for run in pieces.ink_runs_at_y(y) {
            if run.0 <= c && c <= run.1 && widest.is_none_or(|(p, q)| run.1 - run.0 > q - p) {
                widest = Some(run);
            }
        }
    }
    let (p, q) = widest?;
    // A run along the foot that joins two stems is a floor or a pipe, not a
    // terminal (OE's bowl and bar, a box's bottom).
    if others
        .iter()
        .any(|o| (*o - c).abs() > pen * 0.5 && p <= *o && *o <= q)
    {
        return None;
    }
    let (stem_a, stem_b, stem_w) = stem;
    let ratio = (q - p) / stem_w;
    // A serif reaches past both sides of its stem, and about as far on each
    // side. A wide run off one side is the letter's body, not a terminal; so
    // is a bowl or a cup on one side with a tail on the other (a humanist a,
    // d or u), whose run reaches far on one side and a little on the other.
    let (left, right) = (stem_a - p, q - stem_b);
    let both = left >= pen * SIDE_REACH && right >= pen * SIDE_REACH;
    let balanced = left <= right * SERIF_BALANCE && right <= left * SERIF_BALANCE;
    if ratio >= SERIF_FLARE && !(both && balanced) {
        return None;
    }
    if !(ratio <= PLAIN_FLARE || ratio >= SERIF_FLARE) {
        return None;
    }
    Some(ratio)
}

// Why not the CLI or the UI: a scan line through a point of the outline is a geometric edge
// case, and no command lets a test aim a scan at it exactly.
#[cfg(test)]
mod tests {
    use super::*;

    /// An ellipse through its four extrema, as a designer draws it: an
    /// on-curve point at each extremum, with cubics between them.
    fn ellipse(cx: f64, cy: f64, rx: f64, ry: f64, clockwise: bool) -> BezPath {
        let k = 0.552_284_75;
        let mut p = BezPath::new();
        let s = if clockwise { -1.0 } else { 1.0 };
        p.move_to((cx + rx, cy));
        p.curve_to(
            (cx + rx, cy + s * k * ry),
            (cx + k * rx, cy + s * ry),
            (cx, cy + s * ry),
        );
        p.curve_to(
            (cx - k * rx, cy + s * ry),
            (cx - rx, cy + s * k * ry),
            (cx - rx, cy),
        );
        p.curve_to(
            (cx - rx, cy - s * k * ry),
            (cx - k * rx, cy - s * ry),
            (cx, cy - s * ry),
        );
        p.curve_to(
            (cx + k * rx, cy - s * ry),
            (cx + rx, cy - s * k * ry),
            (cx + rx, cy),
        );
        p.close_path();
        p
    }

    /// An `o`: an outer ellipse from -10 to 510, a counter from 66 to 434.
    fn o() -> BezPath {
        let mut o = ellipse(300.0, 250.0, 250.0, 260.0, false);
        o.extend(ellipse(300.0, 250.0, 170.0, 184.0, true));
        o
    }

    fn close(a: &[(f64, f64)], b: &[(f64, f64)]) -> bool {
        a.len() == b.len()
            && a.iter()
                .zip(b)
                .all(|(x, y)| (x.0 - y.0).abs() < 1e-6 && (x.1 - y.1).abs() < 1e-6)
    }

    #[test]
    fn a_scan_through_the_extreme_points_of_o_reads_both_strokes() {
        // Straight down through the top and bottom points of both rings.
        let runs = ink_runs_at_x(&o(), 300.0);
        assert!(close(&runs, &[(-10.0, 66.0), (434.0, 510.0)]), "{runs:?}");
        // Straight across through the side points of both rings.
        let runs = ink_runs_at_y(&o(), 250.0);
        assert!(close(&runs, &[(50.0, 130.0), (470.0, 550.0)]), "{runs:?}");
    }

    #[test]
    fn a_scan_touching_the_outline_finds_no_ink_there() {
        // Scans that touch the leftmost, topmost and bottommost points find
        // ink of no width.
        assert!(ink_runs_at_x(&o(), 50.0).is_empty());
        assert!(ink_runs_at_y(&o(), 510.0).is_empty());
        assert!(ink_runs_at_y(&o(), -10.0).is_empty());
    }

    #[test]
    fn a_scan_through_corners_counts_each_once() {
        // A diamond. The scan through its side corners crosses it once in
        // each direction, and the scan through its top corner not at all.
        let mut d = BezPath::new();
        d.move_to((0.0, -10.0));
        d.line_to((10.0, 0.0));
        d.line_to((0.0, 10.0));
        d.line_to((-10.0, 0.0));
        d.close_path();
        assert!(close(&ink_runs_at_y(&d, 0.0), &[(-10.0, 10.0)]));
        assert!(ink_runs_at_y(&d, 10.0).is_empty());
        // A square's flat edge lies along the scan, and its sides end the
        // run.
        let square = Rect::new(0.0, 0.0, 10.0, 10.0).to_path(0.1);
        assert!(close(&ink_runs_at_y(&square, 0.0), &[(0.0, 10.0)]));
        assert!(close(&ink_runs_at_x(&square, 0.0), &[(0.0, 10.0)]));
    }

    fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> BezPath {
        let mut p = BezPath::new();
        p.move_to((x0, y0));
        p.line_to((x1, y0));
        p.line_to((x1, y1));
        p.line_to((x0, y1));
        p.close_path();
        p
    }

    // Unit test: the terminal geometry needs a scan through a known stem.
    // No command lets a test aim at it exactly, and the CLI tests build
    // whole fonts.
    #[test]
    fn a_serif_foot_reads_wider_than_its_stem_and_a_butt_does_not() {
        // A plain butt stem: 80 wide, standing on the baseline.
        let mut butt = rect(0.0, 0.0, 80.0, 500.0);
        let flares = terminal_flares_of(&butt, &[(0.0, 80.0)], 250.0, 80.0);
        assert_eq!(flares, vec![1.0], "{flares:?}");

        // The same stem with a slab serif. It reaches 0.9 of the pen width
        // on each side and is 0.35 deep, so the foot measures
        // 1 + 2 × 0.9 = 2.8 stem widths.
        butt.extend(rect(-72.0, 0.0, 152.0, 28.0));
        let flares = terminal_flares_of(&butt, &[(0.0, 80.0)], 250.0, 80.0);
        assert_eq!(flares.len(), 1, "{flares:?}");
        assert!((flares[0] - 2.8).abs() < 0.01, "{flares:?}");
    }

    // Unit test: the outline cut once must give exactly the same runs on
    // every row as the outline cut per row. A kern that is slightly off
    // would pass every test layer above.
    #[test]
    fn an_outline_cut_once_reads_every_row_as_cutting_it_per_row_does() {
        let mut o = BezPath::new();
        o.move_to((50.0, 0.0));
        o.curve_to((80.0, 0.0), (100.0, 20.0), (100.0, 50.0));
        o.curve_to((100.0, 80.0), (80.0, 100.0), (50.0, 100.0));
        o.curve_to((20.0, 100.0), (0.0, 80.0), (0.0, 50.0));
        o.curve_to((0.0, 20.0), (20.0, 0.0), (50.0, 0.0));
        o.close_path();
        o.move_to((50.0, 30.0));
        o.line_to((70.0, 50.0));
        o.line_to((50.0, 70.0));
        o.line_to((30.0, 50.0));
        o.close_path();
        let pieces = MonotonePieces::across_y(&o);
        for row in -2..52 {
            let y = f64::from(row) * 2.1 - 1.3;
            assert_eq!(pieces.ink_runs_at_y(y), ink_runs_at_y(&o, y), "row {y}");
        }
    }
}
