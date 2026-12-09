//! Hints that come straight from the drawing. An autohinter has to guess a
//! font's stems and zones back from its outlines. loveletter does not have
//! to guess, because every glyph is drawn from a skeleton. The skeleton
//! already records where each stroke runs, which way, and with which pen.
//! This module turns that knowledge into a plan. For each glyph, the plan
//! holds the edges that a hint aligns (each on its metric line, or free) and
//! the stems that link two edges at one width. For the font, it holds the
//! zones (each metric line and its overshoot) and the stem widths that every
//! glyph shares.
//!
//! The skeleton shows *where* to look. A straight horizontal stroke is a
//! horizontal stem, and a bowl's top is a horizontal stem at its extremum. A
//! vertical stroke's free end is an edge on a metric line. The drawn outline
//! that the skeleton made is then read only at that place, across the
//! stroke, for the exact edge positions. So a serif, a terminal or a pointed
//! pen's swell is measured as drawn rather than predicted.
//!
//! The plan is in font units and has no TrueType concepts in it. The
//! compiler turns it into instructions on the built font's points.

use kurbo::{Affine, BezPath, ParamCurve, ParamCurveExtrema, PathEl, PathSeg, Point, Vec2};
use rayon::prelude::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::Result;
use crate::expand::effective_pen;
use crate::measure::{ink_runs_at_x, ink_runs_at_y};
use crate::model::{Font, Glyph, WidthProfile};

/// A metric line a hint aligns edges to.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum HintLine {
    /// The lowest stroke ends below the baseline, as drawn (`p`, `q`).
    Descender,
    Baseline,
    XHeight,
    CapHeight,
    /// The highest stroke ends above the x-height, as drawn (`b`, `d`, `l`).
    Ascender,
}

impl HintLine {
    /// Whether ink sits below the line (a top zone) rather than above it.
    pub fn is_top(self) -> bool {
        matches!(
            self,
            HintLine::XHeight | HintLine::CapHeight | HintLine::Ascender
        )
    }
}

/// Which side of the ink an edge is on. A `top` edge has ink below it, a
/// `left` edge ink to its right. Top and bottom edges move up and down when
/// hinted; left and right edges sideways.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EdgeSide {
    Bottom,
    Top,
    Left,
    Right,
}

impl EdgeSide {
    /// Whether the edge lies across the y axis (a top or bottom edge).
    pub fn is_horizontal(self) -> bool {
        matches!(self, EdgeSide::Bottom | EdgeSide::Top)
    }
}

/// One edge of the drawn outline that the skeleton put there.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct HintEdge {
    pub side: EdgeSide,
    /// Where the edge lies across its axis: a y for a top or bottom edge, an
    /// x for a left or right one, in font units.
    pub at: f64,
    /// Where along the edge the skeleton crosses it: an x for a top or bottom
    /// edge, a y for a left or right one.
    pub along: f64,
    /// How far the edge runs either side of `along`.
    pub reach: f64,
    /// The metric line the edge sits on, if it sits on one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zone: Option<HintLine>,
    /// Whether the edge passes its line: a round shape's overshoot.
    #[serde(default)]
    pub overshoot: bool,
    /// The stroke whose skeleton put the edge there.
    pub stroke: String,
}

/// Whether a stem stands upright or lies flat.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum StemKind {
    /// A stem whose width runs across x: `l`, the sides of `o`. Hinted sideways.
    Vertical,
    /// A stem whose width runs across y: a crossbar, the top of `o`. Hinted up and down.
    Horizontal,
}

/// Two edges of one stroke, linked at the stroke's width.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct HintStem {
    pub kind: StemKind,
    /// The bottom or left edge, as an index into the glyph's edges.
    pub low: usize,
    /// The top or right edge.
    pub high: usize,
    /// The drawn width between the two, in font units.
    pub width: f64,
}

/// The hints that the skeleton gives for one glyph.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct GlyphHints {
    pub glyph: String,
    /// Whether the glyph is drawn from a skeleton the hints could be read from.
    pub skeleton: bool,
    /// Why nothing was read, when nothing was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    pub edges: Vec<HintEdge>,
    pub stems: Vec<HintStem>,
    /// Set full width (an ideograph, a mark of Han text): hinted by its
    /// stems alone, no edge held to a zone (see [`plan`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stems_only: bool,
}

impl GlyphHints {
    /// Edges on a metric line.
    pub fn zone_edges(&self) -> usize {
        self.edges.iter().filter(|e| e.zone.is_some()).count()
    }
}

/// A metric line and how far round shapes pass it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct HintZone {
    pub line: HintLine,
    /// The line itself, where flat edges sit.
    pub flat: f64,
    /// Where round edges reach: past the line by the style's overshoot.
    pub overshoot: f64,
}

/// The font's hints, read off its skeletons.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct HintPlan {
    pub upm: u16,
    pub zones: Vec<HintZone>,
    /// The widths the font's horizontal stems share, thinnest first: each
    /// stem is linked at the nearest one, so equal strokes stay equal at
    /// every size.
    pub horizontal_stems: Vec<f64>,
    /// The widths the font's vertical stems share, thinnest first.
    pub vertical_stems: Vec<f64>,
    pub glyphs: Vec<GlyphHints>,
}

impl HintPlan {
    /// The index of the shared width nearest `width` among `kind`'s widths.
    pub fn stem_width_index(&self, kind: StemKind, width: f64) -> Option<usize> {
        let widths = match kind {
            StemKind::Horizontal => &self.horizontal_stems,
            StemKind::Vertical => &self.vertical_stems,
        };
        widths
            .iter()
            .enumerate()
            .min_by(|a, b| (a.1 - width).abs().total_cmp(&(b.1 - width).abs()))
            .map(|(i, _)| i)
    }

    pub fn zone(&self, line: HintLine) -> Option<&HintZone> {
        self.zones.iter().find(|z| z.line == line)
    }

    pub fn glyph(&self, name: &str) -> Option<&GlyphHints> {
        self.glyphs.iter().find(|g| g.glyph == name)
    }
}

/// A stroke's skeleton where the glyph's outline has it: leaned with the
/// italic angle and placed by every component on the way down.
struct PlacedStroke {
    path: BezPath,
    /// The widest the stroke is drawn, so a run much wider than this is two
    /// strokes merged, not one stem.
    widest: f64,
    id: String,
}

/// A straight stroke within this angle of level or upright counts as a stem.
const STRAIGHT_DEG: f64 = 6.0;
/// A curve's tangent within this angle of level or upright is an extremum.
const EXTREMUM_DEG: f64 = 3.0;
/// A stroke end more upright than this (degrees from level) ends on an edge.
const END_DEG: f64 = 20.0;
/// Edges this close (font units) are one edge.
const SAME_EDGE: f64 = 1.0;
/// Components nest no deeper than this.
const MAX_DEPTH: usize = 8;

/// Read the font's hints off its skeletons.
///
/// The zones are the alphabet's lines, and only a glyph set on those lines
/// gets them. An ideograph or a mark of Han text (see
/// [`crate::line_setting`]) has no baseline, x-height or cap height for its
/// strokes to stand on. Its top stroke may end anywhere in the em box, so a
/// zone would pull it to a line that means nothing to it. Such a glyph is
/// hinted by its stems alone. Each stroke is rounded to whole pixels at the
/// width that the font's strokes share. So every stroke of one weight takes
/// the same pixels, and a dense character keeps its strokes apart as evenly
/// as the grid allows. A font with nothing but such glyphs has no zones.
pub fn plan(font: &Font) -> Result<HintPlan> {
    // Each glyph's stems are read from its own skeleton and outline, so the
    // glyphs are read on every core; the order of the font is kept.
    let ordered: Vec<&Glyph> = font.ordered_glyphs().collect();
    let read: Vec<(GlyphHints, bool)> = ordered
        .par_iter()
        .map(|glyph| Ok((glyph_hints(font, glyph)?, !font.full_width(glyph))))
        .collect::<Result<_>>()?;
    let (mut glyphs, on_lines): (Vec<GlyphHints>, Vec<bool>) = read.into_iter().unzip();
    let zones = if on_lines
        .iter()
        .zip(&glyphs)
        .any(|(lines, g)| *lines && g.skeleton)
    {
        zones_of(font, &glyphs)
    } else {
        Vec::new()
    };
    for (g, lines) in glyphs.iter_mut().zip(on_lines) {
        g.stems_only = !lines;
        if !lines {
            continue;
        }
        for edge in &mut g.edges {
            (edge.zone, edge.overshoot) = capture(font, &zones, edge);
        }
    }
    let widths = |kind: StemKind| {
        let mut all: Vec<f64> = glyphs
            .iter()
            .flat_map(|g| g.stems.iter())
            .filter(|s| s.kind == kind)
            .map(|s| s.width)
            .collect();
        cluster(&mut all)
    };
    Ok(HintPlan {
        upm: font.metrics.upm,
        horizontal_stems: widths(StemKind::Horizontal),
        vertical_stems: widths(StemKind::Vertical),
        zones,
        glyphs,
    })
}

/// One glyph's edges and stems, before the zones are known.
fn glyph_hints(font: &Font, glyph: &Glyph) -> Result<GlyphHints> {
    let empty = |note: &str| GlyphHints {
        glyph: glyph.name.clone(),
        skeleton: false,
        note: Some(note.to_owned()),
        edges: Vec::new(),
        stems: Vec::new(),
        stems_only: false,
    };
    if glyph.outline.is_empty() {
        return Ok(empty("it draws nothing, so there is nothing to hint"));
    }
    if glyph.baked {
        return Ok(empty(
            "its outline is baked: no skeleton draws it any more, so its stems are unknown",
        ));
    }
    let mut strokes = Vec::new();
    placed_strokes(font, glyph, glyph, Affine::IDENTITY, 0, &mut strokes)?;
    if strokes.is_empty() {
        return Ok(empty(
            "it has an outline but no skeleton, so its stems are unknown",
        ));
    }
    let mut outline = BezPath::new();
    for c in &glyph.outline {
        outline.extend(c.path.to_bezpath()?);
    }
    let mut found = Found::default();
    for stroke in &strokes {
        read_stroke(&outline, stroke, &mut found);
    }
    Ok(GlyphHints {
        glyph: glyph.name.clone(),
        skeleton: true,
        note: None,
        edges: found.edges,
        stems: found.stems,
        stems_only: false,
    })
}

/// Every stroke that draws `glyph` (its own and its components'), placed
/// where the glyph's outline has it. `owner` is the glyph whose style the
/// strokes are drawn with, as expansion does.
fn placed_strokes(
    font: &Font,
    owner: &Glyph,
    glyph: &Glyph,
    place: Affine,
    depth: usize,
    out: &mut Vec<PlacedStroke>,
) -> Result<()> {
    if depth > MAX_DEPTH || (depth > 0 && glyph.baked) {
        return Ok(());
    }
    let style = font.style_of(owner);
    let slant = font.metrics.slant();
    let [a, b, c, d, _, _] = place.as_coeffs();
    let scale = (a * d - b * c).abs().sqrt().max(1e-6);
    // A part drawn from its skeleton is drawn as the glyph's own strokes,
    // with the glyph's pen and at its weight (see `parts::part_drawn`).
    let (drawn, placed) = crate::parts::drawn_and_placed(font, glyph);
    let nested: &[crate::model::Component] = match &drawn {
        Some(d) => &d.components,
        None => &[],
    };
    let glyph = drawn.as_ref().unwrap_or(glyph);
    for stroke in &glyph.strokes {
        let pen = effective_pen(glyph, stroke, style);
        let factor = match &stroke.width {
            WidthProfile::Uniform => 1.0,
            WidthProfile::Keyframes { keys } | WidthProfile::Pipeline { keys, .. } => {
                keys.iter().map(|k| k.1).fold(1.0, f64::max)
            }
        };
        out.push(PlacedStroke {
            path: place * slant * stroke.skeleton.to_bezpath()?,
            widest: pen.width * factor * scale,
            id: if depth == 0 {
                stroke.id.clone()
            } else {
                format!("{}/{}", glyph.name, stroke.id)
            },
        });
    }
    for component in nested.iter().chain(placed) {
        if let Some(base) = font.glyphs.get(&component.base) {
            placed_strokes(
                font,
                owner,
                base,
                place * component.affine(),
                depth + 1,
                out,
            )?;
        }
    }
    Ok(())
}

#[derive(Default)]
struct Found {
    edges: Vec<HintEdge>,
    stems: Vec<HintStem>,
}

impl Found {
    /// The index of `edge`, adding it unless an edge already lies there.
    fn edge(&mut self, edge: HintEdge) -> usize {
        if let Some(i) = self.edges.iter().position(|e| {
            e.side == edge.side
                && (e.at - edge.at).abs() <= SAME_EDGE
                && (e.along - edge.along).abs() <= e.reach.max(edge.reach)
        }) {
            let e = &mut self.edges[i];
            e.reach = e.reach.max(edge.reach);
            return i;
        }
        self.edges.push(edge);
        self.edges.len() - 1
    }

    fn stem(&mut self, kind: StemKind, low: HintEdge, high: HintEdge) {
        let width = high.at - low.at;
        let (low, high) = (self.edge(low), self.edge(high));
        if low != high
            && !self
                .stems
                .iter()
                .any(|s| (s.low == low && s.high == high) || s.low == low || s.high == high)
        {
            self.stems.push(HintStem {
                kind,
                low,
                high,
                width,
            });
        }
    }
}

/// The run of ink along a scan that contains `v`, if there is one.
fn run_through(runs: &[(f64, f64)], v: f64) -> Option<(f64, f64)> {
    runs.iter()
        .copied()
        .find(|(a, b)| *a - 0.5 <= v && v <= *b + 0.5)
}

/// One sample of a stem: where the skeleton crosses it and the run of ink across.
struct Sample {
    at: Point,
    run: (f64, f64),
}

/// Measure a stem across the skeleton at each of `points`: a horizontal
/// stem by a vertical scan, a vertical stem by a horizontal one. The
/// thinnest plausible run wins, because where another stroke joins, the run
/// spans both strokes together.
fn thinnest(outline: &BezPath, points: &[Point], kind: StemKind, widest: f64) -> Option<Sample> {
    points
        .iter()
        .filter_map(|p| {
            let run = match kind {
                StemKind::Horizontal => run_through(&ink_runs_at_x(outline, p.x), p.y)?,
                StemKind::Vertical => run_through(&ink_runs_at_y(outline, p.y), p.x)?,
            };
            let width = run.1 - run.0;
            (width >= 2.0 && width <= widest * 2.5).then_some(Sample { at: *p, run })
        })
        .min_by(|a, b| (a.run.1 - a.run.0).total_cmp(&(b.run.1 - b.run.0)))
}

fn add_stem(found: &mut Found, kind: StemKind, sample: Sample, reach: f64, stroke: &str) {
    let edge = |side: EdgeSide, at: f64| HintEdge {
        side,
        at,
        along: match kind {
            StemKind::Horizontal => sample.at.x,
            StemKind::Vertical => sample.at.y,
        },
        reach,
        zone: None,
        overshoot: false,
        stroke: stroke.to_owned(),
    };
    let (low, high) = match kind {
        StemKind::Horizontal => (EdgeSide::Bottom, EdgeSide::Top),
        StemKind::Vertical => (EdgeSide::Left, EdgeSide::Right),
    };
    found.stem(kind, edge(low, sample.run.0), edge(high, sample.run.1));
}

/// How a direction lies: within `deg` of level, within `deg` of upright, or neither.
fn lie(d: Vec2, deg: f64) -> Option<StemKind> {
    let tan = deg.to_radians().tan();
    if d.hypot() < 1e-9 {
        None
    } else if d.y.abs() <= tan * d.x.abs() {
        Some(StemKind::Horizontal)
    } else if d.x.abs() <= tan * d.y.abs() {
        Some(StemKind::Vertical)
    } else {
        None
    }
}

fn tangent(seg: &PathSeg, t: f64) -> Vec2 {
    let h = 1e-4;
    seg.eval((t + h).min(1.0)) - seg.eval((t - h).max(0.0))
}

/// Whether a segment is a straight line, within a fiftieth of its length.
fn straight(seg: &PathSeg) -> bool {
    let (p0, p1) = (seg.start(), seg.end());
    let len = (p1 - p0).hypot();
    if len < 1e-9 {
        return false;
    }
    let off = |p: Point| ((p - p0).cross(p1 - p0) / len).abs();
    match seg {
        PathSeg::Line(_) => true,
        PathSeg::Quad(q) => off(q.p1) <= len * 0.02,
        PathSeg::Cubic(c) => off(c.p1) <= len * 0.02 && off(c.p2) <= len * 0.02,
    }
}

/// Read one stroke's stems and ends off the outline.
fn read_stroke(outline: &BezPath, stroke: &PlacedStroke, found: &mut Found) {
    let widest = stroke.widest;
    for sub in subpaths(&stroke.path) {
        for seg in &sub.segments {
            if straight(seg) {
                let (p0, p1) = (seg.start(), seg.end());
                let len = (p1 - p0).hypot();
                if len < widest * 0.5 {
                    continue;
                }
                if let Some(kind) = lie(p1 - p0, STRAIGHT_DEG) {
                    let points: Vec<Point> =
                        [0.25, 0.5, 0.75].iter().map(|t| p0.lerp(p1, *t)).collect();
                    if let Some(sample) = thinnest(outline, &points, kind, widest) {
                        add_stem(found, kind, sample, len / 2.0 + widest, &stroke.id);
                    }
                }
                continue;
            }
            let mut ts: Vec<f64> = seg.extrema().to_vec();
            ts.extend([0.0, 1.0]);
            for t in ts {
                let Some(kind) = lie(tangent(seg, t), EXTREMUM_DEG) else {
                    continue;
                };
                let p = seg.eval(t);
                if let Some(sample) = thinnest(outline, &[p], kind, widest) {
                    add_stem(found, kind, sample, widest, &stroke.id);
                }
            }
        }
        if !sub.closed {
            read_end(outline, &sub, true, stroke, found);
            read_end(outline, &sub, false, stroke, found);
        }
        read_corners(outline, &sub, stroke, found);
    }
}

/// A free end of a stroke that is more upright than level is an edge: the
/// top of `l`, the foot of `p`, the feet of `x`. The edge is where the ink
/// ends at the stroke's end: the highest (or lowest) the ink reaches across
/// the end's width, so a slanted or rounded end is read at its peak.
fn read_end(
    outline: &BezPath,
    sub: &Subpath,
    at_start: bool,
    stroke: &PlacedStroke,
    found: &mut Found,
) {
    let (seg, t) = match (at_start, sub.segments.first(), sub.segments.last()) {
        (true, Some(s), _) => (s, 0.0),
        (false, _, Some(s)) => (s, 1.0),
        _ => return,
    };
    let end = seg.eval(t);
    // The direction from the end into the stroke.
    let inward = if at_start {
        tangent(seg, t)
    } else {
        -tangent(seg, t)
    };
    if !upright_enough(inward) {
        return;
    }
    // An end that the stroke leaves downward is a top edge.
    read_tip(outline, end, inward.y < 0.0, stroke, found);
}

fn upright_enough(d: Vec2) -> bool {
    let len = d.hypot();
    len > 1e-9 && d.y.abs() >= len * END_DEG.to_radians().sin()
}

/// A sharp turn of the skeleton at its highest or lowest point there (the
/// foot of `v`, the apex of `A`) is an edge, as a free end is.
fn read_corners(outline: &BezPath, sub: &Subpath, stroke: &PlacedStroke, found: &mut Found) {
    let n = sub.segments.len();
    let pairs = if sub.closed { n } else { n.saturating_sub(1) };
    for i in 0..pairs {
        let (a, b) = (&sub.segments[i], &sub.segments[(i + 1) % n]);
        let (into, out) = (tangent(a, 1.0), tangent(b, 0.0));
        if !upright_enough(into) || !upright_enough(out) || into.y.signum() == out.y.signum() {
            continue;
        }
        // Coming up and going down is a top.
        read_tip(outline, a.end(), into.y > 0.0, stroke, found);
    }
}

/// The edge where the ink ends at a stroke's tip `end`: the highest (with
/// `top`) or lowest the ink reaches across the stroke's width there.
fn read_tip(outline: &BezPath, end: Point, top: bool, stroke: &PlacedStroke, found: &mut Found) {
    let widest = stroke.widest;
    let mut best: Option<(f64, f64)> = None;
    for k in [-0.5, -0.25, 0.0, 0.25, 0.5] {
        let x = end.x + k * widest;
        let runs = ink_runs_at_x(outline, x);
        // The run nearest the end, if it comes within a stroke's width.
        let Some(run) = runs
            .iter()
            .copied()
            .map(|r| (r, (end.y - end.y.clamp(r.0, r.1)).abs()))
            .filter(|(_, d)| *d <= widest)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(r, _)| r)
        else {
            continue;
        };
        let at = if top { run.1 } else { run.0 };
        // Only where the ink ends at the stroke's end, not far past it in
        // another stroke.
        if (at - end.y).abs() > widest * 1.5 {
            continue;
        }
        let further = match best {
            None => true,
            Some((b, _)) => (top && at > b + 1e-6) || (!top && at < b - 1e-6),
        };
        if further {
            best = Some((at, x));
        }
    }
    let Some((at, along)) = best else {
        return;
    };
    found.edge(HintEdge {
        side: if top { EdgeSide::Top } else { EdgeSide::Bottom },
        at,
        along,
        reach: widest,
        zone: None,
        overshoot: false,
        stroke: stroke.id.clone(),
    });
}

struct Subpath {
    segments: Vec<PathSeg>,
    closed: bool,
}

fn subpaths(path: &BezPath) -> Vec<Subpath> {
    let mut out: Vec<Subpath> = Vec::new();
    let mut start = Point::ZERO;
    let mut last = Point::ZERO;
    for el in path.elements() {
        match *el {
            PathEl::MoveTo(p) => {
                out.push(Subpath {
                    segments: Vec::new(),
                    closed: false,
                });
                start = p;
                last = p;
            }
            PathEl::LineTo(p) => {
                push_seg(&mut out, PathSeg::Line(kurbo::Line::new(last, p)));
                last = p;
            }
            PathEl::QuadTo(a, p) => {
                push_seg(&mut out, PathSeg::Quad(kurbo::QuadBez::new(last, a, p)));
                last = p;
            }
            PathEl::CurveTo(a, b, p) => {
                push_seg(
                    &mut out,
                    PathSeg::Cubic(kurbo::CubicBez::new(last, a, b, p)),
                );
                last = p;
            }
            PathEl::ClosePath => {
                if (last - start).hypot() > 1e-9 {
                    push_seg(&mut out, PathSeg::Line(kurbo::Line::new(last, start)));
                }
                if let Some(s) = out.last_mut() {
                    s.closed = true;
                }
                last = start;
            }
        }
    }
    // A skeleton drawn round to where it began is closed too (`o`).
    for s in &mut out {
        if let (Some(a), Some(b)) = (s.segments.first(), s.segments.last())
            && (a.start() - b.end()).hypot() < 1e-6
        {
            s.closed = true;
        }
    }
    out
}

fn push_seg(out: &mut Vec<Subpath>, seg: PathSeg) {
    if out.is_empty() {
        out.push(Subpath {
            segments: Vec::new(),
            closed: false,
        });
    }
    if let Some(s) = out.last_mut() {
        s.segments.push(seg);
    }
}

/// How far an edge may sit inside its line and still be on it, in font units.
fn slack(font: &Font) -> f64 {
    f64::from(font.metrics.upm) * 0.01 + 1.0
}

/// The font's zones: the baseline, x-height and cap height from its
/// metrics, and the ascender and descender where its lowercase letters'
/// strokes actually end (`b d h k l`, `p q`), else the metrics' own.
fn zones_of(font: &Font, glyphs: &[GlyphHints]) -> Vec<HintZone> {
    let m = &font.metrics;
    let over = font.style.rules.overshoot_most().max(0.0);
    let slack = slack(font);
    // Where lowercase letters that are drawn on their own (no marks, no
    // parts) end above the x-height or below the baseline. Of the heights
    // that two or more letters share, take the most shared one, then the one
    // nearest the metric line.
    let letter = |name: &str| {
        font.glyphs.get(name).is_some_and(|g| {
            g.components.is_empty()
                && g.unicodes
                    .first()
                    .is_some_and(|c| c.is_alphabetic() && c.is_lowercase())
        })
    };
    let nearest = |side: EdgeSide, line: f64, keep: &dyn Fn(f64) -> bool| -> Option<f64> {
        let mut counts: std::collections::BTreeMap<i64, std::collections::BTreeSet<&str>> =
            std::collections::BTreeMap::new();
        for g in glyphs.iter().filter(|g| letter(&g.glyph)) {
            for e in g.edges.iter().filter(|e| e.side == side && keep(e.at)) {
                counts
                    .entry(e.at.round() as i64)
                    .or_default()
                    .insert(g.glyph.as_str());
            }
        }
        counts
            .into_iter()
            .filter(|(_, g)| g.len() >= 2)
            .map(|(at, g)| (at as f64, g.len()))
            .max_by(|a, b| {
                a.1.cmp(&b.1)
                    .then((b.0 - line).abs().total_cmp(&(a.0 - line).abs()))
            })
            .map(|(at, _)| at)
    };
    let ascender = nearest(EdgeSide::Top, m.ascender, &|y| {
        y > m.x_height + over + slack && (y - m.cap_height).abs() > over + slack
    })
    .unwrap_or(m.ascender);
    let descender =
        nearest(EdgeSide::Bottom, m.descender, &|y| y < -(over + slack)).unwrap_or(m.descender);
    let mut zones: Vec<HintZone> = Vec::new();
    for (line, flat) in [
        (HintLine::Descender, descender),
        (HintLine::Baseline, 0.0),
        (HintLine::XHeight, m.x_height),
        (HintLine::CapHeight, m.cap_height),
        (HintLine::Ascender, ascender),
    ] {
        // Two lines at one height are one zone.
        if zones.iter().any(|z| (z.flat - flat).abs() <= SAME_EDGE) {
            continue;
        }
        // Each line's zone reaches as far as round shapes overshoot it.
        let zone = match line {
            HintLine::Baseline => crate::model::Zone::Baseline,
            HintLine::XHeight => crate::model::Zone::XHeight,
            HintLine::CapHeight => crate::model::Zone::CapHeight,
            HintLine::Ascender => crate::model::Zone::Ascender,
            HintLine::Descender => crate::model::Zone::Descender,
        };
        let over = font.style.rules.overshoot_at(zone).max(0.0);
        let overshoot = if line.is_top() {
            flat + over
        } else {
            flat - over
        };
        zones.push(HintZone {
            line,
            flat,
            overshoot,
        });
    }
    zones
}

/// The zone an edge sits in, and whether it overshoots it: a top edge
/// within the slack below a top line or within the overshoot (and slack)
/// above it; a bottom edge the other way round.
fn capture(font: &Font, zones: &[HintZone], edge: &HintEdge) -> (Option<HintLine>, bool) {
    let top = match edge.side {
        EdgeSide::Top => true,
        EdgeSide::Bottom => false,
        EdgeSide::Left | EdgeSide::Right => return (None, false),
    };
    let slack = slack(font);
    zones
        .iter()
        .filter(|z| z.line.is_top() == top)
        .filter_map(|z| {
            let past = if top {
                edge.at - z.flat
            } else {
                z.flat - edge.at
            };
            let reach = (z.overshoot - z.flat).abs() + slack;
            (-slack <= past && past <= reach).then_some((z.line, past))
        })
        .min_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
        .map_or((None, false), |(line, past)| (Some(line), past > SAME_EDGE))
}

/// Group widths that are within 4% (or 2 units) of each other. Returns one
/// width per group, the group's median, thinnest first.
fn cluster(widths: &mut [f64]) -> Vec<f64> {
    widths.sort_by(f64::total_cmp);
    let mut out = Vec::new();
    let mut i = 0;
    while i < widths.len() {
        let first = widths[i];
        let mut j = i + 1;
        while j < widths.len() && widths[j] - first <= (first * 0.04).max(2.0) {
            j += 1;
        }
        let group = &widths[i..j];
        out.push((group[group.len() / 2] * 100.0).round() / 100.0);
        i = j;
    }
    out
}
