//! Fitting a skeleton to an outline: the way back to strokes from an outline
//! that a person shaped by hand.
//!
//! The expander draws a skeleton and a pen into an outline. This module runs
//! the expander the other way. It starts from a skeleton, draws it, measures
//! how far the drawing lies from the outline that it should reach, and moves
//! the points of the skeleton to shrink that distance, until the distance is
//! within a tolerance. What the skeleton and the pen cannot draw stays as
//! outline overrides (see [`crate::outline_overrides`]), as few and as small
//! as the fit can make them. So a glyph whose shape a person corrected by hand
//! is drawn from its skeleton again wherever it can be, and a new pen, the
//! Bold, a layout rule or an agent that works on strokes reaches it again.
//!
//! Two commands use it:
//!
//! - `glyph override absorb` moves the skeleton near each override of a
//!   glyph, so that the drawing without the override comes as close as it can
//!   to the drawing with it. The overrides that the skeleton cannot take in
//!   stay, anchored again on the moved strokes, with the move that is left.
//! - `glyph fit-skeleton` does the same for a baked or imported outline. It
//!   starts from the glyph's skeleton, or from the outline's medial axis when
//!   it has none, and fits every stroke. Overrides then bring each outline
//!   point that the pen cannot reach to the outline.
//!
//! The fit is a Levenberg–Marquardt search over the coordinates of a few
//! skeleton points at a time. The expander is its model: each step draws the
//! glyph once for each coordinate, side by side on every core. The distance
//! between two outlines is read on their edges, cut into short straight
//! pieces and kept in a grid, so that the nearest edge to a point is found
//! among a few pieces.

use kurbo::{BezPath, PathEl, Point, Vec2};
use rayon::prelude::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::family::{Carried, Kept, KeptReason};
use crate::model::{Contour, Font, Glyph, OutlineOverride, OverrideAnchor, Stroke, SvgPath};
use crate::ops::Op;
use crate::outline_overrides::{Aim, aimed, aims, plain_points};
use crate::{Error, ErrorCode, Result};

/// How far, in units, a fitted drawing may lie from the outline that it
/// should reach, unless the person sets another tolerance. The expander fits
/// its curves to a quarter of a unit, so a unit is near the finest distance
/// that a fit can hold, and far below what a reader sees.
pub const TOLERANCE: f64 = 1.0;

/// How finely the edges of an outline are cut into straight pieces.
const FLATTEN: f64 = 0.25;

/// How far apart, in units, the points lie at which the fit reads the
/// distance between two outlines.
const SAMPLE_STEP: f64 = 2.0;

/// How far apart the points lie at which the reply measures the distance.
const MEASURE_STEP: f64 = 0.5;

/// The step in units by which the fit moves one coordinate to see how the
/// drawing answers. The expander fits its curves to a quarter of a unit, so
/// a smaller step would read that rounding as the answer.
const PROBE: f64 = 1.0;

/// The most steps that the fit takes for one group of points.
const STEPS: usize = 14;

/// How far, in units, one step of the fit may move a skeleton point.
const REACH: f64 = 25.0;

/// The most drawings that the fit makes for one group of points, and for a
/// whole glyph in `glyph fit-skeleton`. A drawing takes a few milliseconds,
/// so a fit ends within seconds whatever the glyph.
const GROUP_DRAWINGS: usize = 300;
const FIT_DRAWINGS: usize = 1200;

/// How many times the fit of a baked outline goes over all its strokes.
const SWEEPS: usize = 2;

/// The weight of the move that an override still makes, against the
/// distance between the drawings past half the tolerance, when overrides
/// are absorbed. A weight of 4 on the distance instead took in no more of
/// the end of t's hook on the Demo font (8 of 10 units, against 7.7), and
/// the fit's result is checked against the tolerance either way.
const LEFT_WEIGHT: f64 = 1.0;

/// How many outline points `glyph fit-skeleton` moves, one at a time, to the
/// place where the fitted drawing lies furthest from the outline.
const REACHING_ROUNDS: usize = 16;

/// How many times the fit halves the share of a move that it keeps, when
/// the whole move takes the drawing further than the tolerance: five times
/// find the share to a thirty-second.
const SHARES: usize = 5;

/// The residual of an override whose point the drawing lost, in units.
const LOST: f64 = 50.0;

/// The least move, in units, for which an aim keeps its override while the
/// fit runs (see [`absorb_op`]).
const SMOOTH: f64 = 1e-3;

/// The label of the change that `glyph override absorb` makes, before the
/// glyph's name. The family's other styles know the change by it (see
/// [`carried`]).
pub const ABSORB_LABEL: &str = "absorb the overrides of ";

/// The label of the change that `glyph fit-skeleton` makes, before the
/// glyph's name.
pub const FIT_LABEL: &str = "fit the skeleton of ";

// ---------------------------------------------------------------------------
// The edges of an outline, kept in a grid for distance queries.

/// The edges of an outline as short straight pieces, with a grid of cells
/// that lists the pieces passing through each cell.
struct Edges {
    pieces: Vec<(Point, Point)>,
    origin: Point,
    cell: f64,
    cols: isize,
    rows: isize,
    cells: Vec<Vec<u32>>,
}

impl Edges {
    fn of(outline: &[Contour]) -> Result<Edges> {
        let mut pieces = Vec::new();
        for c in outline {
            let path = c.path.to_bezpath()?;
            let (mut start, mut last) = (Point::ZERO, Point::ZERO);
            kurbo::flatten(path.elements().iter().copied(), FLATTEN, |el| match el {
                PathEl::MoveTo(p) => {
                    start = p;
                    last = p;
                }
                PathEl::LineTo(p) => {
                    if p != last {
                        pieces.push((last, p));
                    }
                    last = p;
                }
                PathEl::ClosePath => {
                    if last != start {
                        pieces.push((last, start));
                    }
                    last = start;
                }
                _ => {}
            });
        }
        let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for (a, b) in &pieces {
            for p in [a, b] {
                x0 = x0.min(p.x);
                y0 = y0.min(p.y);
                x1 = x1.max(p.x);
                y1 = y1.max(p.y);
            }
        }
        if pieces.is_empty() {
            return Ok(Edges {
                pieces,
                origin: Point::ZERO,
                cell: 1.0,
                cols: 0,
                rows: 0,
                cells: Vec::new(),
            });
        }
        // About a hundred cells across the longer side, never smaller than
        // eight units: a cell then holds a few pieces of each edge.
        let cell = ((x1 - x0).max(y1 - y0) / 100.0).max(8.0);
        let cols = ((x1 - x0) / cell).floor() as isize + 1;
        let rows = ((y1 - y0) / cell).floor() as isize + 1;
        let mut cells = vec![Vec::new(); (cols * rows) as usize];
        let origin = Point::new(x0, y0);
        for (i, (a, b)) in pieces.iter().enumerate() {
            let c0 = ((a.x.min(b.x) - x0) / cell).floor() as isize;
            let c1 = ((a.x.max(b.x) - x0) / cell).floor() as isize;
            let r0 = ((a.y.min(b.y) - y0) / cell).floor() as isize;
            let r1 = ((a.y.max(b.y) - y0) / cell).floor() as isize;
            for r in r0.max(0)..=r1.min(rows - 1) {
                for c in c0.max(0)..=c1.min(cols - 1) {
                    cells[(r * cols + c) as usize].push(i as u32);
                }
            }
        }
        Ok(Edges {
            pieces,
            origin,
            cell,
            cols,
            rows,
            cells,
        })
    }

    fn is_empty(&self) -> bool {
        self.pieces.is_empty()
    }

    /// The point of the edges nearest to `p`, and how far it lies. The cells
    /// are read in rings around the cell of `p`, from the first ring that
    /// meets the grid, until no piece in a further ring could lie nearer than
    /// the nearest found. Only the cells of a ring inside the grid are read,
    /// so a point far outside costs no more than one inside.
    fn nearest(&self, p: Point) -> Option<(f64, Point)> {
        if self.pieces.is_empty() || !(p.x.is_finite() && p.y.is_finite()) {
            return None;
        }
        let index = |v: f64| (v / self.cell).floor().clamp(-1e9, 1e9) as isize;
        let cx = index(p.x - self.origin.x);
        let cy = index(p.y - self.origin.y);
        let (last_c, last_r) = (self.cols - 1, self.rows - 1);
        let first = 0.max(-cx).max(cx - last_c).max(-cy).max(cy - last_r);
        let last = cx.max(last_c - cx).max(cy).max(last_r - cy).max(first);
        let mut found = (f64::INFINITY, p);
        let look = |c: isize, r: isize, found: &mut (f64, Point)| {
            for &i in &self.cells[(r * self.cols + c) as usize] {
                let (a, b) = self.pieces[i as usize];
                let q = nearest_on_piece(p, a, b);
                let d = p.distance(q);
                if d < found.0 {
                    *found = (d, q);
                }
            }
        };
        for ring in first..=last {
            let (c0, c1) = ((cx - ring).max(0), (cx + ring).min(last_c));
            let (r0, r1) = ((cy - ring).max(0), (cy + ring).min(last_r));
            if c0 <= c1 && r0 <= r1 {
                // The rows at the top and the bottom of the ring.
                for r in [cy - ring, cy + ring] {
                    if (r0..=r1).contains(&r) && !(ring == 0 && r != cy) {
                        for c in c0..=c1 {
                            look(c, r, &mut found);
                        }
                    }
                    if ring == 0 {
                        break;
                    }
                }
                // Its columns at the sides, between those rows.
                if ring > 0 {
                    let (inner0, inner1) = ((cy - ring + 1).max(r0), (cy + ring - 1).min(r1));
                    for c in [cx - ring, cx + ring] {
                        if (c0..=c1).contains(&c) {
                            for r in inner0..=inner1 {
                                look(c, r, &mut found);
                            }
                        }
                    }
                }
            }
            // Every piece not read yet lies in a cell at least `ring` whole
            // cells away from the cell of `p`.
            if found.0 <= ring as f64 * self.cell {
                break;
            }
        }
        found.0.is_finite().then_some(found)
    }

    fn length(&self) -> f64 {
        self.pieces.iter().map(|(a, b)| a.distance(*b)).sum()
    }

    /// Points along the edges, no further apart than `step` units, with the
    /// ends of every piece.
    fn samples(&self, step: f64) -> Vec<Point> {
        let mut out = Vec::new();
        for (a, b) in &self.pieces {
            let n = (a.distance(*b) / step).ceil().max(1.0) as usize;
            for i in 0..n {
                out.push(a.lerp(*b, i as f64 / n as f64));
            }
        }
        out
    }

    /// `count` points spread evenly along the edges.
    fn spread(&self, count: usize) -> Vec<Point> {
        let total = self.length();
        if count == 0 || total <= 0.0 {
            return Vec::new();
        }
        let gap = total / count as f64;
        let mut out = Vec::with_capacity(count);
        let mut next = gap / 2.0;
        let mut before = 0.0;
        for (a, b) in &self.pieces {
            let len = a.distance(*b);
            while next <= before + len && out.len() < count {
                let t = if len > 0.0 {
                    (next - before) / len
                } else {
                    0.0
                };
                out.push(a.lerp(*b, t));
                next += gap;
            }
            before += len;
        }
        while out.len() < count {
            if let Some((_, b)) = self.pieces.last() {
                out.push(*b);
            }
        }
        out
    }
}

fn nearest_on_piece(p: Point, a: Point, b: Point) -> Point {
    let ab = b - a;
    let len = ab.hypot2();
    if len <= 1e-18 {
        return a;
    }
    let t = ((p - a).dot(ab) / len).clamp(0.0, 1.0);
    a + ab * t
}

/// The largest distance between two outlines, and where it lies.
#[derive(Debug, Clone, Copy)]
struct Gap {
    distance: f64,
    at: Point,
    /// Whether `at` lies on the first outline given to [`gap`].
    on_first: bool,
}

/// The largest distance from a point on the edge of either outline to the
/// nearest edge of the other, read at points `MEASURE_STEP` apart (their
/// Hausdorff distance, near enough). Infinite when only one of them draws
/// anything.
fn gap(a: &Edges, b: &Edges) -> Gap {
    let none = |distance: f64| Gap {
        distance,
        at: Point::ZERO,
        on_first: true,
    };
    match (a.is_empty(), b.is_empty()) {
        (true, true) => return none(0.0),
        (true, false) | (false, true) => return none(f64::INFINITY),
        _ => {}
    }
    let one_way = |from: &Edges, to: &Edges, on_first: bool| -> Gap {
        from.samples(MEASURE_STEP)
            .par_iter()
            .map(|p| Gap {
                distance: to.nearest(*p).map_or(f64::INFINITY, |(d, _)| d),
                at: *p,
                on_first,
            })
            .reduce(
                || Gap {
                    distance: 0.0,
                    at: Point::ZERO,
                    on_first,
                },
                |x, y| if y.distance > x.distance { y } else { x },
            )
    };
    let ab = one_way(a, b, true);
    let ba = one_way(b, a, false);
    if ba.distance > ab.distance { ba } else { ab }
}

/// The largest distance between two outlines, in units, read as the fit
/// reads it, and the place that lies farthest from the other outline.
#[derive(Debug, Clone, PartialEq)]
pub struct LargestGap {
    pub distance: f64,
    /// Where the farthest place is, in font units.
    pub at: [f64; 2],
    /// Whether `at` lies on the first outline given.
    pub on_first: bool,
}

/// The largest distance between two outlines, in units, read as the fit
/// reads it, and the place that lies farthest from the other outline.
pub fn largest_gap(a: &[Contour], b: &[Contour]) -> Result<LargestGap> {
    let gap = gap(&Edges::of(a)?, &Edges::of(b)?);
    Ok(LargestGap {
        distance: gap.distance,
        at: [gap.at.x, gap.at.y],
        on_first: gap.on_first,
    })
}

/// The distances from fixed points on a target outline to a drawing, and
/// from as many points spread along the drawing back to the target: the
/// residuals that say how far the drawing lies from the target.
struct Target {
    edges: Edges,
    samples: Vec<Point>,
    back: usize,
}

impl Target {
    fn of(outline: &[Contour]) -> Result<Target> {
        let edges = Edges::of(outline)?;
        let samples = edges.samples(SAMPLE_STEP);
        let back = samples.len().max(16);
        Ok(Target {
            edges,
            samples,
            back,
        })
    }

    /// The residuals of `drawing`. A distance up to `free` units costs
    /// nothing.
    fn residuals(&self, drawing: &Edges, free: f64, out: &mut Vec<f64>) {
        let excess = |d: f64| (d - free).max(0.0);
        if drawing.is_empty() {
            out.extend(std::iter::repeat_n(LOST, self.samples.len() + self.back));
            return;
        }
        out.extend(
            self.samples
                .iter()
                .map(|p| excess(drawing.nearest(*p).map_or(LOST, |(d, _)| d))),
        );
        out.extend(
            drawing
                .spread(self.back)
                .iter()
                .map(|p| excess(self.edges.nearest(*p).map_or(LOST, |(d, _)| d))),
        );
    }
}

// ---------------------------------------------------------------------------
// The skeleton points that the fit moves.

/// A point of a stroke's skeleton: the end of one of its pieces (a node, which
/// moves with its handles), or one handle of a curve.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Handle {
    /// The end point of element `el` of the skeleton (element 0 is the start).
    Node { el: usize },
    /// Control point `which` (0 or 1) of the curve that element `el` draws.
    Control { el: usize, which: usize },
}

/// One number that the fit may change: one coordinate (`axis` 0 for x, 1 for
/// y) of one point of the skeleton of stroke `stroke`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Knob {
    stroke: usize,
    handle: Handle,
    axis: usize,
}

/// The skeletons of a glyph's strokes, taken apart into their elements.
#[derive(Clone)]
struct Skeletons {
    strokes: Vec<Stroke>,
    paths: Vec<Vec<PathEl>>,
}

impl Skeletons {
    fn of(strokes: &[Stroke]) -> Result<Skeletons> {
        let paths = strokes
            .iter()
            .map(|s| Ok(s.skeleton.to_bezpath()?.elements().to_vec()))
            .collect::<Result<Vec<_>>>()?;
        Ok(Skeletons {
            strokes: strokes.to_vec(),
            paths,
        })
    }

    /// Whether the skeleton of stroke `s` closes on its start point.
    fn closes(&self, s: usize) -> bool {
        let els = &self.paths[s];
        let first = els.first().and_then(|e| e.end_point());
        let last = els
            .iter()
            .rev()
            .find(|e| !matches!(e, PathEl::ClosePath))
            .and_then(|e| e.end_point());
        els.iter().any(|e| matches!(e, PathEl::ClosePath)) && first.is_some() && first == last
    }

    /// The index of the last element that draws.
    fn last_drawn(&self, s: usize) -> usize {
        self.paths[s]
            .iter()
            .rposition(|e| !matches!(e, PathEl::ClosePath))
            .unwrap_or(0)
    }

    /// Every point of stroke `s` that may move: each node (for a closed
    /// skeleton, the start and the end are one node) and each control point.
    fn handles(&self, s: usize) -> Vec<Handle> {
        let els = &self.paths[s];
        let closes = self.closes(s);
        let last = self.last_drawn(s);
        let mut out = Vec::new();
        for (el, e) in els.iter().enumerate() {
            match e {
                PathEl::MoveTo(_) | PathEl::LineTo(_) => {
                    if !(closes && el == last && el > 0) {
                        out.push(Handle::Node { el });
                    }
                }
                PathEl::QuadTo(..) => {
                    out.push(Handle::Control { el, which: 0 });
                    if !(closes && el == last) {
                        out.push(Handle::Node { el });
                    }
                }
                PathEl::CurveTo(..) => {
                    out.push(Handle::Control { el, which: 0 });
                    out.push(Handle::Control { el, which: 1 });
                    if !(closes && el == last) {
                        out.push(Handle::Node { el });
                    }
                }
                PathEl::ClosePath => {}
            }
        }
        out
    }

    /// The points of stroke `s` that shape it near `t` (0 at its start, 1 at
    /// its end, along the skeleton): the two nodes of the piece that holds
    /// `t`, with its control points.
    fn handles_near(&self, s: usize, t: f64) -> Vec<Handle> {
        let els = &self.paths[s];
        let path = BezPath::from_vec(els.clone());
        let lens: Vec<f64> = path
            .segments()
            .map(|seg| kurbo::ParamCurveArclen::arclen(&seg, 1e-3))
            .collect();
        let total: f64 = lens.iter().sum();
        // The element that draws each segment, in order.
        let drawing: Vec<usize> = els
            .iter()
            .enumerate()
            .skip(1)
            .filter(|(_, e)| !matches!(e, PathEl::MoveTo(_)))
            .map(|(i, _)| i)
            .collect();
        if drawing.is_empty() {
            return vec![Handle::Node { el: 0 }];
        }
        let target = t.clamp(0.0, 1.0) * total;
        let mut before = 0.0;
        let mut seg = drawing.len() - 1;
        for (i, len) in lens.iter().enumerate() {
            if before + len >= target {
                seg = i;
                break;
            }
            before += len;
        }
        let seg = seg.min(drawing.len() - 1);
        let el = drawing[seg];
        let start_el = if seg == 0 { 0 } else { drawing[seg - 1] };
        let closes = self.closes(s);
        let last = self.last_drawn(s);
        // A close draws back to the start, whose node is element 0.
        let node = |el: usize| -> Handle {
            if closes && el == last {
                Handle::Node { el: 0 }
            } else {
                Handle::Node { el }
            }
        };
        let mut out = vec![node(start_el)];
        match els[el] {
            PathEl::QuadTo(..) => out.push(Handle::Control { el, which: 0 }),
            PathEl::CurveTo(..) => {
                out.push(Handle::Control { el, which: 0 });
                out.push(Handle::Control { el, which: 1 });
            }
            PathEl::ClosePath => return vec![Handle::Node { el: 0 }],
            _ => {}
        }
        if !matches!(els[el], PathEl::ClosePath) {
            out.push(node(el));
        }
        out.sort();
        out.dedup();
        out
    }

    /// The skeletons with the curves of stroke `s` that hold the places `ts`
    /// cut in two: at the place, or a quarter of the curve from its end when
    /// the place lies near that end. A moved point then moves the stroke only
    /// near the place. Straight pieces are left whole: a point on one would be
    /// a corner, which a Han stroke turns as a 折. `None` when no curve is cut.
    fn cut_near(&self, s: usize, ts: &[f64]) -> Option<Skeletons> {
        let els = &self.paths[s];
        let path = BezPath::from_vec(els.clone());
        let segs: Vec<kurbo::PathSeg> = path.segments().collect();
        let lens: Vec<f64> = segs
            .iter()
            .map(|seg| kurbo::ParamCurveArclen::arclen(seg, 1e-3))
            .collect();
        let total: f64 = lens.iter().sum();
        let drawing: Vec<usize> = els
            .iter()
            .enumerate()
            .skip(1)
            .filter(|(_, e)| !matches!(e, PathEl::MoveTo(_)))
            .map(|(i, _)| i)
            .collect();
        // Where to cut each curve, as a parameter on it: one cut per curve.
        let mut cuts: std::collections::BTreeMap<usize, f64> = Default::default();
        for t in ts {
            let target = t.clamp(0.0, 1.0) * total;
            let mut before = 0.0;
            for (i, len) in lens.iter().enumerate() {
                if before + len >= target || i + 1 == lens.len() {
                    if let (Some(&el), kurbo::PathSeg::Cubic(c)) = (drawing.get(i), segs[i]) {
                        let u = kurbo::ParamCurveArclen::inv_arclen(
                            &c,
                            (target - before).clamp(0.0, *len),
                            1e-3,
                        );
                        let u = if u > 0.8 {
                            0.75
                        } else if u < 0.2 {
                            0.25
                        } else {
                            u
                        };
                        cuts.entry(el).or_insert(u);
                    }
                    break;
                }
                before += len;
            }
        }
        if cuts.is_empty() {
            return None;
        }
        let mut out: Vec<PathEl> = Vec::with_capacity(els.len() + cuts.len());
        let mut last = Point::ZERO;
        for (i, e) in els.iter().enumerate() {
            match (*e, cuts.get(&i)) {
                (PathEl::CurveTo(p1, p2, p3), Some(u)) => {
                    let c = kurbo::CubicBez::new(last, p1, p2, p3);
                    let a = kurbo::ParamCurve::subsegment(&c, 0.0..*u);
                    let b = kurbo::ParamCurve::subsegment(&c, *u..1.0);
                    out.push(thousandths(PathEl::CurveTo(a.p1, a.p2, a.p3)));
                    out.push(thousandths(PathEl::CurveTo(b.p1, b.p2, p3)));
                }
                _ => out.push(*e),
            }
            if let Some(p) = e.end_point() {
                last = p;
            }
        }
        let mut paths = self.paths.clone();
        paths[s] = out;
        let mut strokes = self.strokes.clone();
        strokes[s] = Stroke {
            skeleton: SvgPath::from_bezpath(&BezPath::from_vec(paths[s].clone())),
            ..strokes[s].clone()
        };
        Some(Skeletons { strokes, paths })
    }

    /// The skeletons with `knobs` moved by `x`, as strokes. Coordinates are
    /// kept to a thousandth of a unit.
    fn moved(&self, knobs: &[Knob], x: &[f64]) -> Vec<Stroke> {
        let mut paths = self.paths.clone();
        let mut touched = vec![false; paths.len()];
        for (knob, v) in knobs.iter().zip(x) {
            if *v == 0.0 {
                continue;
            }
            touched[knob.stroke] = true;
            let d = if knob.axis == 0 {
                Vec2::new(*v, 0.0)
            } else {
                Vec2::new(0.0, *v)
            };
            let closes = self.closes(knob.stroke);
            let last = self.last_drawn(knob.stroke);
            let els = &mut paths[knob.stroke];
            match knob.handle {
                Handle::Node { el } => {
                    shift_end(&mut els[el], d);
                    // The handles of a node move with it.
                    if let PathEl::CurveTo(_, p2, _) = &mut els[el] {
                        *p2 += d;
                    }
                    if let Some(PathEl::CurveTo(p1, _, _)) = els.get_mut(el + 1) {
                        *p1 += d;
                    }
                    if closes && el == 0 && last > 0 {
                        shift_end(&mut els[last], d);
                        if let PathEl::CurveTo(_, p2, _) = &mut els[last] {
                            *p2 += d;
                        }
                    }
                }
                Handle::Control { el, which } => match &mut els[el] {
                    PathEl::QuadTo(p1, _) => *p1 += d,
                    PathEl::CurveTo(p1, p2, _) => {
                        if which == 0 {
                            *p1 += d;
                        } else {
                            *p2 += d;
                        }
                    }
                    _ => {}
                },
            }
        }
        self.strokes
            .iter()
            .zip(paths)
            .zip(touched)
            .map(|((stroke, els), touched)| {
                if !touched {
                    return stroke.clone();
                }
                let path = BezPath::from_vec(els.iter().map(|e| thousandths(*e)).collect());
                Stroke {
                    skeleton: SvgPath::from_bezpath(&path),
                    ..stroke.clone()
                }
            })
            .collect()
    }
}

fn shift_end(el: &mut PathEl, d: Vec2) {
    match el {
        PathEl::MoveTo(p) | PathEl::LineTo(p) | PathEl::QuadTo(_, p) | PathEl::CurveTo(_, _, p) => {
            *p += d
        }
        PathEl::ClosePath => {}
    }
}

fn thousandths(el: PathEl) -> PathEl {
    let r = |p: Point| {
        let q = |v: f64| {
            let v = (v * 1000.0).round() / 1000.0;
            if v == 0.0 { 0.0 } else { v }
        };
        Point::new(q(p.x), q(p.y))
    };
    match el {
        PathEl::MoveTo(p) => PathEl::MoveTo(r(p)),
        PathEl::LineTo(p) => PathEl::LineTo(r(p)),
        PathEl::QuadTo(a, p) => PathEl::QuadTo(r(a), r(p)),
        PathEl::CurveTo(a, b, p) => PathEl::CurveTo(r(a), r(b), r(p)),
        PathEl::ClosePath => PathEl::ClosePath,
    }
}

// ---------------------------------------------------------------------------
// The search.

/// What one search found: the moves of its knobs, the cost there, and how
/// many drawings it made.
struct Found {
    x: Vec<f64>,
    cost: f64,
    drawings: usize,
}

fn cost_of(r: &[f64]) -> f64 {
    r.iter().map(|v| v * v).sum()
}

/// Find the moves `x` of `n` knobs, from all zero, that make the sum of the
/// squares of `residuals(x)` least: Levenberg–Marquardt with the slopes
/// read by moving each knob by [`PROBE`]. `residuals` gives the same number
/// of residuals for every `x`, or `None` where the glyph cannot be drawn.
fn search(
    n: usize,
    residuals: &(dyn Fn(&[f64]) -> Option<Vec<f64>> + Sync),
    budget: usize,
) -> Option<Found> {
    let mut x = vec![0.0; n];
    let mut r = residuals(&x)?;
    let mut cost = cost_of(&r);
    let mut drawings = 1;
    let mut damping = 1e-3;
    for _ in 0..STEPS {
        if cost <= 1e-12 || drawings + n + 1 > budget {
            break;
        }
        // The slope of every residual along each knob, one drawing per knob,
        // side by side.
        let columns: Vec<Vec<f64>> = (0..n)
            .into_par_iter()
            .map(|j| {
                let mut xj = x.clone();
                xj[j] += PROBE;
                match residuals(&xj) {
                    Some(rj) if rj.len() == r.len() => {
                        rj.iter().zip(&r).map(|(a, b)| (a - b) / PROBE).collect()
                    }
                    _ => vec![0.0; r.len()],
                }
            })
            .collect();
        drawings += n;
        let mut jtj = vec![vec![0.0; n]; n];
        let mut jtr = vec![0.0; n];
        for a in 0..n {
            for b in a..n {
                let v: f64 = columns[a].iter().zip(&columns[b]).map(|(p, q)| p * q).sum();
                jtj[a][b] = v;
                jtj[b][a] = v;
            }
            jtr[a] = columns[a].iter().zip(&r).map(|(p, q)| p * q).sum();
        }
        let mut better = false;
        for _ in 0..10 {
            let mut m = jtj.clone();
            for (i, row) in m.iter_mut().enumerate() {
                row[i] += damping * jtj[i][i].max(1e-6);
            }
            let rhs: Vec<f64> = jtr.iter().map(|v| -v).collect();
            let Some(step) = solve(m, rhs) else {
                damping *= 4.0;
                continue;
            };
            // A skeleton point moves at most `REACH` units in one step: a
            // longer step leaves the drawing that the slopes were read on.
            let largest = step.iter().fold(0.0_f64, |m, v| m.max(v.abs()));
            let step: Vec<f64> = if largest > REACH {
                step.iter().map(|v| v * REACH / largest).collect()
            } else {
                step
            };
            let trial: Vec<f64> = x.iter().zip(&step).map(|(a, b)| a + b).collect();
            drawings += 1;
            match residuals(&trial) {
                Some(rt) if rt.len() == r.len() && cost_of(&rt) < cost => {
                    let gain = cost - cost_of(&rt);
                    let largest = step.iter().fold(0.0_f64, |m, v| m.max(v.abs()));
                    x = trial;
                    r = rt;
                    cost = cost_of(&r);
                    damping = (damping / 3.0).max(1e-7);
                    better = gain > 1e-4 * cost.max(1e-9) && largest > 0.01;
                    break;
                }
                _ => damping *= 4.0,
            }
        }
        if !better {
            break;
        }
    }
    Some(Found { x, cost, drawings })
}

/// Solve `m · x = rhs` by Gaussian elimination with partial pivoting.
fn solve(mut m: Vec<Vec<f64>>, mut rhs: Vec<f64>) -> Option<Vec<f64>> {
    let n = rhs.len();
    for col in 0..n {
        let pivot = (col..n).max_by(|a, b| m[*a][col].abs().total_cmp(&m[*b][col].abs()))?;
        if m[pivot][col].abs() < 1e-12 {
            return None;
        }
        m.swap(col, pivot);
        rhs.swap(col, pivot);
        for row in (col + 1)..n {
            let f = m[row][col] / m[col][col];
            if f == 0.0 {
                continue;
            }
            let (above, below) = m.split_at_mut(row);
            for (a, b) in below[0][col..].iter_mut().zip(&above[col][col..]) {
                *a -= f * b;
            }
            rhs[row] -= f * rhs[col];
        }
    }
    let mut x = vec![0.0; n];
    for row in (0..n).rev() {
        let s: f64 = ((row + 1)..n).map(|k| m[row][k] * x[k]).sum();
        x[row] = (rhs[row] - s) / m[row][row];
    }
    x.iter().all(|v| v.is_finite()).then_some(x)
}

// ---------------------------------------------------------------------------
// What the commands reply.

/// A stroke whose skeleton the fit moved.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MovedStroke {
    pub stroke: String,
    /// How many of its points (nodes and control points) moved or are new.
    pub points: usize,
    /// How far the moved skeleton lies from where it was, at most, in units.
    pub most: f64,
}

/// An override that stays after `glyph override absorb`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct LeftOverride {
    pub id: u32,
    /// Its anchor on the moved strokes, as `glyph override list` shows it.
    pub anchor: String,
    /// How far it moved its point before, in units.
    pub was: f64,
    /// How far it moves its point now, in units.
    pub now: f64,
}

/// What `glyph override absorb` did.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Absorbed {
    pub glyph: String,
    /// The tolerance in units that the fit worked to.
    pub tolerance: f64,
    /// The largest distance in units between the drawing after the change,
    /// with the overrides left, and the drawing before it. It is within the
    /// tolerance.
    pub distance: f64,
    /// The largest distance in units between what the strokes alone draw
    /// after the change and the drawing before it: how far the glyph would
    /// move if the overrides left were cleared.
    pub distance_without_overrides: f64,
    /// The same distance before the change: how far the overrides moved the
    /// drawing of the strokes.
    pub distance_before: f64,
    /// The overrides that the skeleton took in, by number.
    pub absorbed: Vec<u32>,
    /// The overrides that stay, with the move that each makes before and
    /// after.
    pub left: Vec<LeftOverride>,
    /// The overrides that the fit leaves as they are: those that move nothing
    /// now, and those on the strokes of a part, which other glyphs share.
    pub untouched: Vec<u32>,
    /// The strokes whose skeleton moved.
    pub strokes_moved: Vec<MovedStroke>,
    /// How many drawings the fit made.
    pub drawings: usize,
}

/// Where `glyph fit-skeleton` started.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FitStart {
    /// The skeleton that the glyph kept when it was baked.
    Skeleton,
    /// Strokes found on the outline's medial axis, as `glyph extract-strokes`
    /// finds them.
    MedialAxis,
}

/// What `glyph fit-skeleton` did.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Fitted {
    pub glyph: String,
    pub tolerance: f64,
    pub started_from: FitStart,
    /// The largest distance in units between the outline and the drawing of
    /// the skeleton that the fit started from.
    pub distance_before: f64,
    /// The same for the fitted skeleton, drawn without overrides.
    pub distance_without_overrides: f64,
    /// The same for the fitted skeleton with its overrides: within the
    /// tolerance.
    pub distance: f64,
    /// How many overrides the glyph takes to reach the outline.
    pub overrides: usize,
    /// The glyph's strokes after the fit.
    pub strokes: usize,
    pub strokes_moved: Vec<MovedStroke>,
    pub drawings: usize,
}

fn round2(v: f64) -> f64 {
    if !v.is_finite() {
        return v;
    }
    let v = (v * 100.0).round() / 100.0;
    if v == 0.0 { 0.0 } else { v }
}

/// The strokes of `after` that differ from `before`: how many of their
/// points (nodes and control points) are new, and how far apart the two
/// skeletons lie at most.
fn moved_strokes(before: &[Stroke], after: &[Stroke]) -> Vec<MovedStroke> {
    let points = |p: &BezPath| -> Vec<Point> {
        p.elements()
            .iter()
            .flat_map(|e| match *e {
                PathEl::MoveTo(p) | PathEl::LineTo(p) => vec![p],
                PathEl::QuadTo(a, p) => vec![a, p],
                PathEl::CurveTo(a, b, p) => vec![a, b, p],
                PathEl::ClosePath => vec![],
            })
            .collect()
    };
    let mut out = Vec::new();
    for (b, a) in before.iter().zip(after) {
        if b.skeleton == a.skeleton {
            continue;
        }
        let (Ok(pb), Ok(pa)) = (b.skeleton.to_bezpath(), a.skeleton.to_bezpath()) else {
            continue;
        };
        let old = points(&pb);
        let new = points(&pa)
            .into_iter()
            .filter(|p| !old.iter().any(|q| q.distance(*p) <= 1e-3))
            .count();
        let edges = |s: &Stroke| {
            Edges::of(&[Contour {
                path: s.skeleton.clone(),
            }])
        };
        let most = match (edges(b), edges(a)) {
            (Ok(eb), Ok(ea)) => gap(&eb, &ea).distance,
            _ => 0.0,
        };
        out.push(MovedStroke {
            stroke: a.id.clone(),
            points: new,
            most: round2(most),
        });
    }
    out
}

fn bad_tolerance(tolerance: f64) -> Result<()> {
    if !(tolerance.is_finite() && tolerance > 0.0) {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("the tolerance must be a distance in units above 0, not {tolerance}"),
        )
        .with_hint("For example --tolerance 1 lets the drawing move by up to one unit."));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// glyph override absorb

/// The overrides that a change of `glyph`'s strokes to `strokes` leaves:
/// those that the skeleton cannot take in, anchored again, and the moves
/// that are left. `idle` are the overrides that stay as they are.
struct Absorption {
    overrides: Vec<OutlineOverride>,
    left: Vec<Option<Vec2>>,
    outline: Vec<Contour>,
    plain: Vec<Contour>,
}

fn absorption(
    font: &Font,
    glyph: &Glyph,
    strokes: Vec<Stroke>,
    aims: &[Aim],
    idle: &[OutlineOverride],
    tolerance: f64,
) -> Result<Absorption> {
    let moved = Glyph {
        strokes,
        overrides: Vec::new(),
        ..glyph.clone()
    };
    // An idle override stays only where its stroke kept its shape: one on a
    // moved stroke would move nothing, and the change takes it away.
    let stamps: std::collections::BTreeSet<String> = moved
        .strokes
        .iter()
        .map(crate::outline_overrides::stroke_stamp)
        .collect();
    let own: std::collections::BTreeSet<&str> =
        glyph.strokes.iter().map(|s| s.id.as_str()).collect();
    let kept: Vec<OutlineOverride> = idle
        .iter()
        .filter(|o| !own.contains(o.at.stroke.as_str()) || stamps.contains(&o.at.stamp))
        .cloned()
        .collect();
    let a = aimed(font, &moved, aims, &kept, tolerance)?;
    Ok(Absorption {
        overrides: a.overrides,
        left: a.left,
        outline: a.outline,
        plain: a.plain,
    })
}

/// The change that `glyph override absorb` makes: move the skeleton of the
/// strokes that `name`'s overrides are anchored to, so that the strokes
/// alone draw as much of what the overrides draw as they can, and keep as
/// overrides only the moves that are left. The drawing after the change lies
/// within `tolerance` units of the drawing before it. One undo step.
pub fn absorb_op(font: &Font, name: &str, tolerance: f64) -> Result<(Op, Absorbed)> {
    bad_tolerance(tolerance)?;
    let glyph = font.glyph(name)?;
    if glyph.baked {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("`{name}` is baked: its outline is the source, and it has no overrides"),
        )
        .with_hint(format!(
            "`glyph fit-skeleton {name}` finds the skeleton that draws its outline."
        )));
    }
    if glyph.overrides.is_empty() {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("`{name}` has no overrides to absorb"),
        )
        .with_hint(format!(
            "Its strokes alone draw it already. `glyph override add {name} --at x,y --by dx,dy` \
             adds one."
        )));
    }
    // The glyph's own drawing, as the overrides move it: the parts placed by
    // their outline stay where they are, whatever the skeleton does.
    let look = crate::outline_overrides::own_drawing(font, glyph)?;
    let target = Target::of(&look)?;
    let (aims, idle) = aims(font, glyph)?;
    let index_of = |stroke: &str| glyph.strokes.iter().position(|s| s.id == stroke);
    // The aims on the glyph's own strokes, by stroke. An override on a
    // stroke of a part stays as it is: the part's skeleton draws other
    // glyphs too.
    let mut groups: std::collections::BTreeMap<usize, Vec<usize>> = Default::default();
    let mut untouched: Vec<u32> = idle.iter().map(|o| o.id).collect();
    let mut fixed: Vec<OutlineOverride> = idle.clone();
    let mut movable: Vec<Aim> = Vec::new();
    for aim in &aims {
        match index_of(&aim.at.stroke) {
            Some(s)
                if crate::outline_overrides::stroke_stamp(&glyph.strokes[s]) == aim.at.stamp =>
            {
                groups.entry(s).or_default().push(movable.len());
                movable.push(aim.clone());
            }
            _ => {
                untouched.push(aim.id);
                if let Some(o) = glyph.overrides.iter().find(|o| o.id == aim.id) {
                    fixed.push(o.clone());
                }
            }
        }
    }
    untouched.sort_unstable();
    let before_plain = crate::outline_overrides::own_drawing(
        font,
        &Glyph {
            overrides: Vec::new(),
            ..glyph.clone()
        },
    )?;
    let distance_before = gap(&target.edges, &Edges::of(&before_plain)?).distance;
    if movable.is_empty() {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("no override of `{name}` lies on a stroke of its own that the fit could move"),
        )
        .with_hint(format!(
            "Its overrides move nothing, or sit on the strokes of a part that other glyphs \
             share. Edit the part's skeleton, or `glyph override list {name}` to see them."
        )));
    }
    let free = tolerance / 2.0;
    let size_of = |left: &[Option<Vec2>]| -> f64 {
        left.iter()
            .map(|v| {
                v.map_or(LOST, |v| {
                    if v.hypot() > tolerance {
                        v.hypot()
                    } else {
                        0.0
                    }
                })
            })
            .sum()
    };
    let mut current = glyph.strokes.clone();
    let mut drawings = 0;
    for (s, members) in &groups {
        let base = Skeletons::of(&current)?;
        let places: Vec<f64> = members.iter().map(|i| movable[*i].at.t).collect();
        let was =
            size_of(&absorption(font, glyph, current.clone(), &movable, &fixed, tolerance)?.left);
        // First the points that the skeleton has. When they leave overrides,
        // the curve that holds each override is cut there, so that a new
        // point moves the stroke only near the override.
        let mut best: Option<(Vec<Stroke>, f64)> = None;
        for cut in [false, true] {
            let skeletons = if cut {
                match base.cut_near(*s, &places) {
                    Some(cut) => cut,
                    None => break,
                }
            } else {
                base.clone()
            };
            let mut handles: Vec<Handle> = places
                .iter()
                .flat_map(|t| skeletons.handles_near(*s, *t))
                .collect();
            handles.sort();
            handles.dedup();
            let group: Vec<Knob> = handles
                .iter()
                .flat_map(|h| {
                    [0, 1].map(|axis| Knob {
                        stroke: *s,
                        handle: *h,
                        axis,
                    })
                })
                .collect();
            let residuals = |g: &[f64]| -> Option<Vec<f64>> {
                let strokes = skeletons.moved(&group, g);
                // Every aim keeps an override while the fit runs, however
                // small, so that the drawing answers each move smoothly.
                let a = absorption(font, glyph, strokes, &movable, &fixed, SMOOTH).ok()?;
                let drawn = Edges::of(&a.outline).ok()?;
                let mut r =
                    Vec::with_capacity(target.samples.len() + target.back + 2 * a.left.len());
                target.residuals(&drawn, free, &mut r);
                for left in &a.left {
                    match left {
                        Some(v) => {
                            r.push(LEFT_WEIGHT * v.x);
                            r.push(LEFT_WEIGHT * v.y);
                        }
                        None => {
                            r.push(LEFT_WEIGHT * LOST);
                            r.push(0.0);
                        }
                    }
                }
                Some(r)
            };
            let Some(found) = search(group.len(), &residuals, GROUP_DRAWINGS) else {
                continue;
            };
            drawings += found.drawings;
            // The drawing must stay within the tolerance of the drawing
            // before. When the whole move goes further, the largest share of
            // it that stays within is found by halving the interval between
            // a share that stays (none of it) and one that does not.
            let within = |share: f64| -> Result<Option<(Vec<Stroke>, f64)>> {
                let values: Vec<f64> = found.x.iter().map(|v| v * share).collect();
                let strokes = skeletons.moved(&group, &values);
                let a = absorption(font, glyph, strokes.clone(), &movable, &fixed, tolerance)?;
                let near = gap(&target.edges, &Edges::of(&a.outline)?).distance <= tolerance;
                Ok(near.then(|| (strokes, size_of(&a.left))))
            };
            let mut kept = within(1.0)?;
            drawings += 1;
            if kept.is_none() {
                let (mut stays, mut strays) = (0.0, 1.0);
                for _ in 0..SHARES {
                    let share = (stays + strays) / 2.0;
                    drawings += 1;
                    match within(share)? {
                        Some(found) => {
                            stays = share;
                            kept = Some(found);
                        }
                        None => strays = share,
                    }
                }
            }
            if let Some((strokes, size)) = kept
                && best.as_ref().is_none_or(|(_, b)| size < *b)
            {
                best = Some((strokes, size));
            }
            crate::timing::note(
                &format!("absorb: {name} stroke {} (cut: {cut})", base.strokes[*s].id),
                format!(
                    "{} knobs, {} drawings, cost {:.2}, overrides left {:.2} of {:.2}",
                    group.len(),
                    found.drawings,
                    found.cost,
                    best.as_ref().map_or(f64::NAN, |(_, b)| *b),
                    was
                ),
            );
            if best.as_ref().is_some_and(|(_, b)| *b == 0.0) {
                break;
            }
        }
        // The stroke's move is kept only when it takes in an override or
        // shrinks the moves left by at least the tolerance. A smaller gain is
        // not worth a new skeleton.
        if let Some((strokes, size)) = best
            && was - size >= tolerance
        {
            current = strokes;
        }
    }
    let a = absorption(font, glyph, current.clone(), &movable, &fixed, tolerance)?;
    drawings += 1;
    let distance = gap(&target.edges, &Edges::of(&a.outline)?).distance;
    let strokes = current;
    if strokes == glyph.strokes || distance > tolerance {
        let largest = glyph
            .overrides
            .iter()
            .zip(crate::outline_overrides::states(font, glyph)?)
            .map(|(_, s)| s.by[0].hypot(s.by[1]))
            .fold(0.0, f64::max);
        return Err(Error::new(
            ErrorCode::Validation,
            format!(
                "the skeleton of `{name}` cannot take in its overrides: moving it keeps no \
                 override less than {tolerance} units from where it was"
            ),
        )
        .with_hint(format!(
            "The overrides stay as they are; each moves a point in a way that the pen cannot \
             draw. `glyph override clear {name}` draws {name} from its strokes alone, {} units \
             from its shape now (its largest override moves a point {} units); `--tolerance` \
             with a larger distance lets the fit move the drawing further.",
            round2(distance_before),
            round2(largest)
        )));
    }
    let distance_without = gap(&target.edges, &Edges::of(&a.plain)?).distance;
    let before_moves: std::collections::BTreeMap<u32, f64> = glyph
        .overrides
        .iter()
        .zip(crate::outline_overrides::states(font, glyph)?)
        .map(|(o, s)| (o.id, s.by[0].hypot(s.by[1])))
        .collect();
    let kept_ids: std::collections::BTreeSet<u32> = a.overrides.iter().map(|o| o.id).collect();
    let absorbed: Vec<u32> = movable
        .iter()
        .map(|m| m.id)
        .filter(|id| !kept_ids.contains(id))
        .collect();
    let mut left = Vec::new();
    for (aim, need) in movable.iter().zip(&a.left) {
        if let Some(o) = a.overrides.iter().find(|o| o.id == aim.id) {
            left.push(LeftOverride {
                id: o.id,
                anchor: o.at.label(),
                was: round2(before_moves.get(&o.id).copied().unwrap_or(0.0)),
                now: round2(need.map_or(0.0, |v| v.hypot())),
            });
        }
    }
    let op = Op::Batch {
        label: Some(format!("{ABSORB_LABEL}{name}")),
        ops: vec![
            Op::SetStrokes {
                glyph: name.to_owned(),
                strokes: strokes.clone(),
            },
            Op::SetOverrides {
                glyph: name.to_owned(),
                overrides: a.overrides,
            },
        ],
    };
    Ok((
        op,
        Absorbed {
            glyph: name.to_owned(),
            tolerance,
            distance: round2(distance),
            distance_without_overrides: round2(distance_without),
            distance_before: round2(distance_before),
            absorbed,
            left,
            untouched,
            strokes_moved: moved_strokes(&glyph.strokes, &strokes),
            drawings,
        },
    ))
}

// ---------------------------------------------------------------------------
// glyph fit-skeleton

/// The overrides that bring the drawing of `glyph` (with the strokes that it
/// has) within `tolerance` of `target`, as few as it can find. Each outline
/// point that lies further than half the tolerance from the target moves to
/// the nearest place on it. Then, while the drawings lie further apart than
/// the tolerance, the outline point nearest to the place where they lie
/// furthest apart moves there: a point that already lies on the target, at
/// the wrong place along it, is found this way. Returns the overrides, the
/// whole drawing with them, and the drawing without them.
fn reaching(
    font: &Font,
    glyph: &Glyph,
    target: &Edges,
    tolerance: f64,
) -> Result<(Vec<OutlineOverride>, Vec<Contour>, Vec<Contour>)> {
    let points: Vec<(Point, OverrideAnchor)> = plain_points(font, glyph)?
        .into_iter()
        .filter_map(|(q, anchor)| Some((q, anchor?)))
        .collect();
    // Where each outline point must go, when it must move.
    let mut to: Vec<Option<Point>> = points
        .iter()
        .map(|(q, _)| match target.nearest(*q) {
            Some((d, p)) if d > tolerance / 2.0 => Some(p),
            _ => None,
        })
        .collect();
    let draw = |to: &[Option<Point>]| -> Result<(Vec<OutlineOverride>, Vec<Contour>)> {
        let aims: Vec<Aim> = points
            .iter()
            .zip(to)
            .enumerate()
            .filter_map(|(i, ((_, anchor), to))| {
                Some(Aim {
                    id: i as u32 + 1,
                    at: anchor.clone(),
                    handle: None,
                    to: (*to)?,
                })
            })
            .collect();
        let a = aimed(font, glyph, &aims, &[], tolerance / 2.0)?;
        // The whole drawing, with the parts and marks placed by their
        // outline, as the baked outline holds them.
        let with = Glyph {
            overrides: a.overrides.clone(),
            ..glyph.clone()
        };
        let outline = crate::outline_overrides::drawn_with(font, &with, &a.overrides)?;
        Ok((a.overrides, outline))
    };
    let (mut overrides, mut outline) = draw(&to)?;
    // A round can move the wrong point and leave the drawing further off, so
    // the closest drawing of all the rounds is the one kept.
    let mut closest: Option<(f64, Vec<OutlineOverride>, Vec<Contour>)> = None;
    for _ in 0..=REACHING_ROUNDS {
        let worst = gap(target, &Edges::of(&outline)?);
        if closest.as_ref().is_none_or(|(d, _, _)| worst.distance < *d) {
            closest = Some((worst.distance, overrides.clone(), outline.clone()));
        }
        if worst.distance <= tolerance {
            break;
        }
        let place = if worst.on_first {
            worst.at
        } else {
            target.nearest(worst.at).map_or(worst.at, |(_, p)| p)
        };
        let Some(i) = (0..points.len()).min_by(|a, b| {
            let at = |i: usize| to[i].unwrap_or(points[i].0).distance(worst.at);
            at(*a).total_cmp(&at(*b))
        }) else {
            break;
        };
        if to[i].is_some_and(|p| p.distance(place) < 1e-6) {
            break;
        }
        to[i] = Some(place);
        (overrides, outline) = draw(&to)?;
    }
    if let Some((_, best_overrides, best_outline)) = closest {
        (overrides, outline) = (best_overrides, best_outline);
    }
    let plain = crate::outline_overrides::drawn_with(font, glyph, &[])?;
    Ok((overrides, outline, plain))
}

/// The change that `glyph fit-skeleton` makes: find the skeleton whose
/// drawing comes closest to the outline of the baked glyph `name`, and draw
/// the glyph from it again, with the overrides that bring the drawing within
/// `tolerance` units of the outline. It starts from the skeleton that the
/// glyph kept, or from the outline's medial axis. It refuses when the fit
/// cannot come that close. One undo step.
pub fn fit_skeleton_op(font: &Font, name: &str, tolerance: f64) -> Result<(Op, Fitted)> {
    bad_tolerance(tolerance)?;
    let glyph = font.glyph(name)?;
    if !glyph.baked {
        let hint = if glyph.overrides.is_empty() {
            format!(
                "Its strokes draw its outline already. `glyph bake {name}` makes the outline \
                 the source, to edit it with `glyph set-outline`."
            )
        } else {
            format!("`glyph override absorb {name}` takes its overrides into the skeleton.")
        };
        return Err(Error::new(
            ErrorCode::Validation,
            format!("`{name}` is not baked: its strokes draw it"),
        )
        .with_hint(hint));
    }
    if glyph.outline.is_empty() {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("`{name}` has no outline to fit a skeleton to"),
        )
        .with_hint(format!(
            "Draw it with `glyph set-skeleton {name}`, or give it an outline with `glyph \
             set-outline {name}`."
        )));
    }
    let target = Target::of(&glyph.outline)?;
    let (start, strokes) = if glyph.strokes.is_empty() {
        let pen = glyph.pen.clone().unwrap_or_else(|| font.style.pen.clone());
        // The style's pen draws the fitted strokes, so each found stroke is
        // drawn at the pen's own width. A width read off the medial axis is
        // wrong where strokes meet, which is where the axis widens most.
        let found: Vec<Stroke> = crate::skeleton::extract_strokes(&glyph.outline, &pen)?
            .into_iter()
            .map(|e| Stroke {
                width: crate::model::WidthProfile::Uniform,
                ..e.stroke
            })
            .collect();
        (FitStart::MedialAxis, found)
    } else {
        (FitStart::Skeleton, glyph.strokes.clone())
    };
    let live = |strokes: Vec<Stroke>| Glyph {
        strokes,
        baked: false,
        overrides: Vec::new(),
        ..glyph.clone()
    };
    let draw = |strokes: Vec<Stroke>| -> Result<Vec<Contour>> {
        crate::outline_overrides::drawn_with(font, &live(strokes), &[])
    };
    let mut drawings = 1;
    let distance_before = gap(&target.edges, &Edges::of(&draw(strokes.clone())?)?).distance;
    let mut skeletons = Skeletons::of(&strokes)?;
    if distance_before > tolerance {
        // Each stroke in turn, its points the knobs, the others as they
        // stand; twice over, since a stroke that moves changes where the
        // next one should go.
        for _ in 0..SWEEPS {
            for s in 0..skeletons.strokes.len() {
                let knobs: Vec<Knob> = skeletons
                    .handles(s)
                    .into_iter()
                    .flat_map(|h| {
                        [0, 1].map(|axis| Knob {
                            stroke: s,
                            handle: h,
                            axis,
                        })
                    })
                    .collect();
                if knobs.is_empty() {
                    continue;
                }
                let residuals = |x: &[f64]| -> Option<Vec<f64>> {
                    let drawn = Edges::of(&draw(skeletons.moved(&knobs, x)).ok()?).ok()?;
                    let mut r = Vec::with_capacity(target.samples.len() + target.back);
                    target.residuals(&drawn, 0.0, &mut r);
                    Some(r)
                };
                let budget = FIT_DRAWINGS.saturating_sub(drawings).min(GROUP_DRAWINGS);
                if budget <= knobs.len() {
                    break;
                }
                if let Some(found) = search(knobs.len(), &residuals, budget) {
                    drawings += found.drawings;
                    if found.x.iter().any(|v| *v != 0.0) {
                        skeletons = Skeletons::of(&skeletons.moved(&knobs, &found.x))?;
                    }
                }
            }
        }
    }
    let fitted = live(skeletons.strokes.clone());
    let (overrides, outline, plain) = reaching(font, &fitted, &target.edges, tolerance)?;
    drawings += 1;
    let distance_without = gap(&target.edges, &Edges::of(&plain)?).distance;
    let reached = gap(&target.edges, &Edges::of(&outline)?);
    if reached.distance > tolerance {
        return Err(Error::new(
            ErrorCode::Validation,
            format!(
                "no skeleton that the pen draws comes within {tolerance} units of the outline of \
                 `{name}`: the closest found lies {} units from it near {},{}, with {} overrides \
                 (the skeleton that the fit started from lay {} units from it)",
                round2(reached.distance),
                round2(reached.at.x),
                round2(reached.at.y),
                overrides.len(),
                round2(distance_before)
            ),
        )
        .with_hint(format!(
            "`{name}` stays baked. `glyph fit-skeleton {name} --tolerance {}` accepts that \
             distance; `glyph extract-strokes {name}` takes the medial axis alone, and \
             `glyph unbake {name}` draws its old strokes again.",
            reached.distance.ceil()
        )));
    }
    let op = Op::Batch {
        label: Some(format!("{FIT_LABEL}{name}")),
        ops: vec![
            Op::Unbake {
                glyph: name.to_owned(),
            },
            Op::SetStrokes {
                glyph: name.to_owned(),
                strokes: skeletons.strokes.clone(),
            },
            Op::SetOverrides {
                glyph: name.to_owned(),
                overrides: overrides.clone(),
            },
        ],
    };
    Ok((
        op,
        Fitted {
            glyph: name.to_owned(),
            tolerance,
            started_from: start,
            distance_before: round2(distance_before),
            distance_without_overrides: round2(distance_without),
            distance: round2(reached.distance),
            overrides: overrides.len(),
            strokes: skeletons.strokes.len(),
            strokes_moved: moved_strokes(&strokes, &skeletons.strokes),
            drawings,
        },
    ))
}

// ---------------------------------------------------------------------------
// The family's other styles.

/// The glyph whose overrides a change absorbs or whose skeleton it fits, and
/// the strokes that it gives the glyph, when `op` is such a change.
fn fitted_strokes(op: &Op) -> Option<(bool, &str, &[Stroke])> {
    let Op::Batch {
        label: Some(label),
        ops,
    } = op
    else {
        return None;
    };
    let absorbs = label.starts_with(ABSORB_LABEL);
    if !absorbs && !label.starts_with(FIT_LABEL) {
        return None;
    }
    ops.iter().find_map(|o| match o {
        Op::SetStrokes { glyph, strokes } => Some((absorbs, glyph.as_str(), strokes.as_slice())),
        _ => None,
    })
}

fn slid(strokes: &[Stroke], dx: f64) -> Option<Vec<Stroke>> {
    if dx == 0.0 {
        return Some(strokes.to_vec());
    }
    let slide = kurbo::Affine::translate((dx, 0.0));
    strokes
        .iter()
        .map(|s| {
            Some(Stroke {
                skeleton: SvgPath::from_bezpath(&(slide * s.skeleton.to_bezpath().ok()?)),
                ..s.clone()
            })
        })
        .collect()
}

/// The middle of an outline's box, across.
fn middle_x(outline: &[Contour]) -> Option<f64> {
    let mut bounds: Option<kurbo::Rect> = None;
    for c in outline {
        let b = kurbo::Shape::bounding_box(&c.path.to_bezpath().ok()?);
        bounds = Some(bounds.map_or(b, |r| r.union(b)));
    }
    bounds.map(|r| r.center().x)
}

/// What a change that absorbs overrides or fits a skeleton (in the style
/// whose font was `before`) becomes in the style whose font is `target`;
/// `None` for any other change.
///
/// The skeleton is the family's: a style that draws the glyph from the same
/// strokes, with the same overrides, takes the fitted skeleton too, so the
/// family keeps one skeleton. The overrides are each style's own. They are
/// stored in pen widths, so a heavier style moves its points further, and a
/// skeleton that the edited style fitted cannot take in all of a heavier
/// style's moves. Each style therefore keeps its own look: its overrides are
/// anchored again on the new strokes, with what each still has to move in
/// that style. A style whose drawing would still lie further than the
/// default tolerance from its look keeps its drawing, and so does a style
/// that overrides the outline its own way. A baked style
/// takes the family's skeleton only where its own overrides bring the
/// drawing within the default tolerance of its outline; otherwise it keeps
/// its outline.
pub(crate) fn carried(op: &Op, before: &Font, target: &Font) -> Result<Option<Carried>> {
    let Some((absorbs, name, strokes)) = fitted_strokes(op) else {
        return Ok(None);
    };
    let label = match op {
        Op::Batch { label, .. } => label.clone(),
        _ => None,
    };
    let kept = |reason: KeptReason| Carried {
        op: None,
        kept: vec![Kept {
            glyph: name.to_owned(),
            reason,
        }],
    };
    let (Some(was), Some(there)) = (before.glyphs.get(name), target.glyphs.get(name)) else {
        return Ok(Some(if before.glyphs.contains_key(name) {
            kept(KeptReason::NoSuchGlyph)
        } else {
            Carried::default()
        }));
    };
    if absorbs {
        let Some(dx) = crate::family::skeleton_offset(was, there) else {
            return Ok(Some(kept(if there.baked {
                KeptReason::BakedOutline
            } else {
                KeptReason::OwnDrawing
            })));
        };
        // A style that overrides the outline its own way keeps its drawing,
        // as it keeps it when an override is added elsewhere: the move that
        // the edited style takes in is not a move of that style.
        if there.overrides != was.overrides {
            return Ok(Some(kept(KeptReason::OwnOverrides)));
        }
        let Some(strokes) = slid(strokes, dx) else {
            return Ok(Some(kept(KeptReason::EditNotPlaced)));
        };
        let (aims, idle) = aims(target, there)?;
        let a = absorption(target, there, strokes.clone(), &aims, &idle, TOLERANCE)?;
        // The skeleton was fitted to the edited style's drawing. Where it
        // moves this style's drawing further than the tolerance from its look,
        // even with its overrides anchored again, the style keeps its drawing:
        // moving its points back one by one onto the nearest place of its look
        // left 永 9.45 units off in Bold, against 6.78 without them.
        let look = crate::outline_overrides::own_drawing(target, there)?;
        let strays = gap(&Edges::of(&look)?, &Edges::of(&a.outline)?).distance;
        crate::timing::note(
            &format!("absorb: {name} carried"),
            format!("{strays:.2} units from its look"),
        );
        if strays > TOLERANCE {
            return Ok(Some(kept(KeptReason::LookWouldMove)));
        }
        let overrides = a.overrides;
        return Ok(Some(Carried {
            op: Some(Op::Batch {
                label,
                ops: vec![
                    Op::SetStrokes {
                        glyph: name.to_owned(),
                        strokes,
                    },
                    Op::SetOverrides {
                        glyph: name.to_owned(),
                        overrides,
                    },
                ],
            }),
            kept: Vec::new(),
        }));
    }
    // A fitted skeleton reaches a style that keeps the glyph baked, placed
    // where that style's outline stands.
    if !there.baked {
        return Ok(Some(kept(KeptReason::OwnDrawing)));
    }
    let dx = match (middle_x(&was.outline), middle_x(&there.outline)) {
        (Some(a), Some(b)) => b - a,
        _ => 0.0,
    };
    let Some(strokes) = slid(strokes, dx) else {
        return Ok(Some(kept(KeptReason::EditNotPlaced)));
    };
    let live = Glyph {
        strokes: strokes.clone(),
        baked: false,
        overrides: Vec::new(),
        ..there.clone()
    };
    let edges = Edges::of(&there.outline)?;
    let (overrides, outline, _) = reaching(target, &live, &edges, TOLERANCE)?;
    if gap(&edges, &Edges::of(&outline)?).distance > TOLERANCE {
        return Ok(Some(kept(KeptReason::BakedOutline)));
    }
    Ok(Some(Carried {
        op: Some(Op::Batch {
            label,
            ops: vec![
                Op::Unbake {
                    glyph: name.to_owned(),
                },
                Op::SetStrokes {
                    glyph: name.to_owned(),
                    strokes,
                },
                Op::SetOverrides {
                    glyph: name.to_owned(),
                    overrides,
                },
            ],
        }),
        kept: Vec::new(),
    }))
}

/// Every override of `font` that a change may drop, by glyph: those of the
/// glyphs whose overrides `op` does not set itself. A change that sets a
/// glyph's overrides (absorbing them, fitting a skeleton, clearing them)
/// says in its own reply what became of them.
pub fn held_outside(font: &Font, op: &Op) -> Vec<(String, Vec<OutlineOverride>)> {
    fn sets(op: &Op, name: &str) -> bool {
        match op {
            Op::SetOverrides { glyph, .. } => glyph == name,
            Op::Batch { ops, .. } => ops.iter().any(|o| sets(o, name)),
            _ => false,
        }
    }
    let mut held = crate::outline_overrides::held(font);
    held.retain(|(name, _)| !sets(op, name));
    held
}

// Why not the CLI or the UI: the grid that finds the nearest edge, the knobs
// that move a skeleton's points and the solver are arithmetic that no command
// shows one step at a time; the CLI tests check the fits that they add up to.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn square(x: f64, side: f64) -> Contour {
        Contour {
            path: SvgPath::new(format!(
                "M{x},0 L{},0 L{},{side} L{x},{side} Z",
                x + side,
                x + side
            )),
        }
    }

    #[test]
    fn the_grid_finds_the_nearest_edge() {
        let e = Edges::of(&[square(0.0, 100.0)]).unwrap();
        let (d, q) = e.nearest(Point::new(50.0, 40.0)).unwrap();
        assert!(
            (d - 40.0).abs() < 1e-9 && (q.y - 0.0).abs() < 1e-9,
            "{d} {q:?}"
        );
        let (d, _) = e.nearest(Point::new(-300.0, 50.0)).unwrap();
        assert!((d - 300.0).abs() < 1e-9, "{d}");
        // A point far outside the grid is read off the grid's own cells.
        let (d, _) = e.nearest(Point::new(1e7, 50.0)).unwrap();
        assert!((d - (1e7 - 100.0)).abs() < 1e-6, "{d}");
        assert!(e.nearest(Point::new(f64::NAN, 0.0)).is_none());
    }

    #[test]
    fn the_gap_of_two_squares_is_their_offset() {
        let a = Edges::of(&[square(0.0, 100.0)]).unwrap();
        let b = Edges::of(&[square(3.0, 100.0)]).unwrap();
        assert!((gap(&a, &b).distance - 3.0).abs() < 1e-9);
        assert!(gap(&a, &Edges::of(&[]).unwrap()).distance.is_infinite());
    }

    #[test]
    fn the_solver_finds_a_least_squares_point() {
        // Residuals x - 3 and 2 (y + 1): the least is at (3, -1).
        let f = |x: &[f64]| Some(vec![x[0] - 3.0, 2.0 * (x[1] + 1.0)]);
        let found = search(2, &f, 1000).unwrap();
        assert!((found.x[0] - 3.0).abs() < 1e-3 && (found.x[1] + 1.0).abs() < 1e-3);
    }

    #[test]
    fn a_node_moves_with_its_handles() {
        let s = Stroke {
            flourish: None,
            id: "s".into(),
            role: Default::default(),
            skeleton: SvgPath::new("M0,0 C10,0 20,10 20,20 C20,30 10,40 0,40".to_owned()),
            start: None,
            end: None,
            width: Default::default(),
        };
        let k = Skeletons::of(&[s]).unwrap();
        assert_eq!(
            k.handles_near(0, 0.9),
            vec![
                Handle::Node { el: 1 },
                Handle::Node { el: 2 },
                Handle::Control { el: 2, which: 0 },
                Handle::Control { el: 2, which: 1 }
            ]
        );
        let moved = k.moved(
            &[Knob {
                stroke: 0,
                handle: Handle::Node { el: 1 },
                axis: 0,
            }],
            &[5.0],
        );
        assert_eq!(
            moved[0].skeleton.as_str(),
            "M0,0 C10,0 25,10 25,20 C25,30 10,40 0,40"
        );
    }
}
