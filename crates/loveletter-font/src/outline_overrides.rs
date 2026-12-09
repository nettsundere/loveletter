//! Outline overrides: moves of single points of a glyph's drawn outline that
//! loveletter keeps on the glyph and applies after every drawing (see
//! [`crate::model::OutlineOverride`]).
//!
//! Drawing a glyph runs in three steps: the skeleton and the pen give the
//! strokes, the strokes are merged into one outline (overlaps removed and the
//! curves fitted again), and then the overrides move their points. The
//! overrides come last because a person moves a point of the outline that
//! they see, which is the merged one. Moving a point of one stroke before the
//! merge would let the merge and the curve fit place the result somewhere
//! else. Applied last, the drawing with its overrides is exactly the drawing
//! that the person shaped.
//!
//! An override finds its point again by its anchor. The anchor gives the
//! stroke, how far along the stroke the point lies, and how far across it,
//! in pen widths. After a new pen, a new weight or a new layout, loveletter
//! finds that place on the stroke as it is drawn now and moves the outline
//! point nearest to it. When no outline point lies near enough, the override
//! is stale: it moves nothing, and the review names it (`override_stale`)
//! with a fix. It is never dropped.
//!
//! A glyph without overrides pays nothing for them: the drawing returns
//! before any of this runs.

use kurbo::{
    BezPath, ParamCurve, ParamCurveArclen, ParamCurveDeriv, ParamCurveNearest, PathEl, PathSeg,
    Point, Vec2,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::expand::ExpandOptions;
use crate::model::{
    Contour, Font, Glyph, OutlineOverride, OverrideAnchor, OverrideHandle, OverrideSide, Style,
    SvgPath,
};
use crate::ops::Op;
use crate::review::{Finding, Severity};
use crate::{Error, ErrorCode, Result};

/// The format in which a glyph's lib stores its overrides. A build that
/// reads a higher number refuses the glyph instead of dropping its
/// overrides.
pub const OVERRIDES_FORMAT: u32 = 1;

/// How far from an anchor's place, in pen widths, the drawn point may lie
/// and still be the point that the override moves. Further than this, the
/// override is stale.
pub const HOLD: f64 = 0.3;

/// The least distance in units that [`HOLD`] stands for, for a thin pen.
const HOLD_UNITS: f64 = 3.0;

/// How far in units from an outline point a point given to `glyph override
/// add` may lie and still name it.
const PICK: f64 = 3.0;

/// The accuracy, in units, of the lengths and the nearest places measured on
/// a skeleton.
const ACCURACY: f64 = 1e-4;

/// The numbers of an anchor and of a move are stored to this many places.
const STORED: f64 = 1e6;

fn stored(v: f64) -> f64 {
    let v = (v * STORED).round() / STORED;
    if v == 0.0 { 0.0 } else { v }
}

/// How far a point may lie from where an anchor puts it, in units, for a
/// stroke drawn with a pen of `unit` units.
fn hold(unit: f64) -> f64 {
    (HOLD * unit).max(HOLD_UNITS)
}

// ---------------------------------------------------------------------------
// The strokes of a drawing, as places to anchor to.

/// One stroke of a drawing, as drawn: its skeleton in the glyph's space
/// (slanted in an italic) and the width of the pen that draws it.
struct Frame {
    id: String,
    /// The stamp of the stroke as its glyph or part stores it (see
    /// [`stroke_stamp`]).
    stamp: String,
    segs: Vec<PathSeg>,
    lens: Vec<f64>,
    total: f64,
    unit: f64,
}

/// The place on a stroke nearest to a point.
struct OnStroke {
    t: f64,
    distance: f64,
}

fn unit_tangent(seg: PathSeg, t: f64) -> Vec2 {
    let d = match seg {
        PathSeg::Line(l) => l.p1 - l.p0,
        PathSeg::Quad(q) => q.deriv().eval(t).to_vec2(),
        PathSeg::Cubic(c) => c.deriv().eval(t).to_vec2(),
    };
    let d = if d.hypot() > 1e-9 {
        d
    } else {
        seg.end() - seg.start()
    };
    if d.hypot() > 1e-12 {
        d / d.hypot()
    } else {
        Vec2::new(1.0, 0.0)
    }
}

impl Frame {
    /// The point and the direction of the stroke at `t` (0 at its start, 1
    /// at its end, measured along the skeleton).
    fn at(&self, t: f64) -> (Point, Vec2) {
        let target = t.clamp(0.0, 1.0) * self.total;
        let mut before = 0.0;
        for (i, (seg, len)) in self.segs.iter().zip(&self.lens).enumerate() {
            if before + len >= target || i + 1 == self.segs.len() {
                let local = if *len > 1e-12 {
                    seg.inv_arclen((target - before).clamp(0.0, *len), ACCURACY)
                } else {
                    0.0
                };
                return (seg.eval(local), unit_tangent(*seg, local));
            }
            before += len;
        }
        (Point::ZERO, Vec2::new(1.0, 0.0))
    }

    fn nearest(&self, p: Point) -> Option<OnStroke> {
        let mut best: Option<(usize, kurbo::Nearest)> = None;
        for (i, seg) in self.segs.iter().enumerate() {
            let n = seg.nearest(p, ACCURACY);
            if best
                .as_ref()
                .is_none_or(|(_, b)| n.distance_sq < b.distance_sq)
            {
                best = Some((i, n));
            }
        }
        let (i, n) = best?;
        let seg = self.segs[i];
        let before: f64 = self.lens[..i].iter().sum();
        let along = if n.t > 0.0 {
            seg.subsegment(0.0..n.t).arclen(ACCURACY)
        } else {
            0.0
        };
        let t = if self.total > 1e-12 {
            ((before + along) / self.total).clamp(0.0, 1.0)
        } else {
            0.0
        };
        Some(OnStroke {
            t,
            distance: n.distance_sq.sqrt(),
        })
    }

    /// Where `anchor` lies on this stroke as it is drawn now.
    fn place(&self, anchor: &OverrideAnchor) -> Point {
        let (at, tangent) = self.at(anchor.t);
        let left = Vec2::new(-tangent.y, tangent.x);
        at + (tangent * anchor.along + left * anchor.across) * self.unit
    }

    /// The anchor of the point `p` on this stroke.
    fn anchor(&self, p: Point) -> Option<OverrideAnchor> {
        let on = self.nearest(p)?;
        let t = stored(on.t);
        // The frame that `place` will read at `t`. At a corner of the
        // skeleton the two pieces that meet there leave in two directions,
        // and the anchor must use the one that `place` uses.
        let (at, tangent) = self.at(t);
        let left = Vec2::new(-tangent.y, tangent.x);
        let d = p - at;
        let unit = self.unit.max(1e-9);
        Some(OverrideAnchor {
            stroke: self.id.clone(),
            t,
            across: stored(d.dot(left) / unit),
            along: stored(d.dot(tangent) / unit),
            stamp: self.stamp.clone(),
        })
    }
}

/// A stamp of a stroke: a hash of its id and of the shape of its skeleton.
/// The shape is read relative to the skeleton's first point, to a hundredth
/// of a unit, so moving the whole stroke (spacing the glyph, placing a part
/// elsewhere) keeps the stamp. Reshaping, scaling or turning it changes the
/// stamp. The hash is FNV-1a, which every build computes the same way.
pub fn stroke_stamp(stroke: &crate::model::Stroke) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut eat = |bytes: &[u8]| {
        for b in bytes {
            h ^= u64::from(*b);
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    eat(stroke.id.as_bytes());
    eat(b"\n");
    if let Ok(path) = stroke.skeleton.to_bezpath() {
        let origin = path
            .elements()
            .iter()
            .find_map(|e| e.end_point())
            .unwrap_or(Point::ZERO);
        // A coordinate as a whole number of hundredths of a unit.
        let q = |v: f64| ((v * 100.0).round() as i64).to_le_bytes();
        for el in path.elements() {
            let (tag, points): (u8, Vec<Point>) = match *el {
                PathEl::MoveTo(p) => (b'M', vec![p]),
                PathEl::LineTo(p) => (b'L', vec![p]),
                PathEl::QuadTo(a, p) => (b'Q', vec![a, p]),
                PathEl::CurveTo(a, b, p) => (b'C', vec![a, b, p]),
                PathEl::ClosePath => (b'Z', Vec::new()),
            };
            eat(&[tag]);
            for p in points {
                eat(&q(p.x - origin.x));
                eat(&q(p.y - origin.y));
            }
        }
    }
    format!("{h:016x}")
}

/// The strokes that draw `glyph` as they are stored: its own, then those of
/// each part drawn from its skeleton, in the order in which
/// [`crate::parts::drawn_and_placed`] copies them in. `None` when a part
/// cannot be followed the way that the copy follows it.
fn source_strokes<'a>(font: &'a Font, glyph: &'a Glyph) -> Option<Vec<&'a crate::model::Stroke>> {
    fn copied<'a>(
        font: &'a Font,
        part: &'a Glyph,
        place: kurbo::Affine,
        into: &mut Vec<&'a crate::model::Stroke>,
        depth: usize,
    ) -> bool {
        if depth > 32
            || part
                .strokes
                .iter()
                .any(|s| s.skeleton.to_bezpath().is_err())
        {
            return false;
        }
        into.extend(part.strokes.iter());
        if !part.shapes.is_empty() {
            let [a, b, c, d, _, dy] = place.as_coeffs();
            if a != 1.0 || b != 0.0 || c != 0.0 || d != 1.0 || dy != 0.0 {
                return false;
            }
        }
        for c in &part.components {
            if crate::parts::is_mark(font, &c.base)
                || font.glyphs.get(&c.base).is_some_and(|b| b.baked)
            {
                continue;
            }
            let Some(base) = font.glyphs.get(&c.base) else {
                return false;
            };
            if !copied(font, base, place * c.affine(), into, depth + 1) {
                return false;
            }
        }
        true
    }
    let mut out: Vec<&crate::model::Stroke> = glyph.strokes.iter().collect();
    for c in &glyph.components {
        let Some(base) = font.glyphs.get(&c.base) else {
            continue;
        };
        if crate::parts::part_drawn(font, glyph, c).0 != crate::parts::PartDrawn::Skeleton {
            continue;
        }
        let mut part = Vec::new();
        if copied(font, base, c.affine(), &mut part, 0) {
            out.extend(part);
        }
    }
    Some(out)
}

/// The stamp of each stroke of `drawing`, the glyph that the expander draws
/// `glyph` from. A stroke of a part is stamped as the part stores it, so a
/// part that the composer moves or squeezes keeps its stamps.
fn drawing_stamps(font: &Font, glyph: &Glyph, drawing: &Glyph) -> Vec<String> {
    match source_strokes(font, glyph) {
        Some(sources) if sources.len() == drawing.strokes.len() => {
            sources.into_iter().map(stroke_stamp).collect()
        }
        _ => drawing.strokes.iter().map(stroke_stamp).collect(),
    }
}

/// The stamps of every stroke that draws `glyph` in `font`.
fn stamps_of(font: &Font, glyph: &Glyph) -> std::collections::BTreeSet<String> {
    match source_strokes(font, glyph) {
        Some(sources) => sources.into_iter().map(stroke_stamp).collect(),
        None => {
            let (drawn, _) = crate::parts::drawn_and_placed(font, glyph);
            drawn
                .as_ref()
                .unwrap_or(glyph)
                .strokes
                .iter()
                .map(stroke_stamp)
                .collect()
        }
    }
}

/// The strokes of `drawing` as the expander draws them under `style`: each
/// skeleton slanted as the glyph is, and the width of the pen that draws
/// it, at the glyph's share of the style's pen. `glyph` is the glyph that
/// `drawing` draws, whose parts give the strokes their stamps.
fn frames(font: &Font, glyph: &Glyph, drawing: &Glyph, style: &Style) -> Vec<Frame> {
    let metrics = &font.metrics;
    let stamps = drawing_stamps(font, glyph, drawing);
    let slant = metrics.slant_of(drawing);
    // An ideograph is drawn at a share of the pen that the expander derives
    // from its white. That share is remembered beside its drawing.
    let share = if drawing.pen.is_none() && drawing.pen_scale.is_none() {
        crate::expand::drawn_pen_scale(drawing, style, metrics, &ExpandOptions::default())
            .unwrap_or(1.0)
    } else {
        1.0
    };
    drawing
        .strokes
        .iter()
        .zip(stamps)
        .filter_map(|(stroke, stamp)| {
            let path = slant * stroke.skeleton.to_bezpath().ok()?;
            let segs: Vec<PathSeg> = path.segments().collect();
            if segs.is_empty() {
                return None;
            }
            let lens: Vec<f64> = segs.iter().map(|s| s.arclen(ACCURACY)).collect();
            let total = lens.iter().sum();
            let unit = crate::expand::effective_pen(drawing, stroke, style).width * share;
            Some(Frame {
                id: stroke.id.clone(),
                stamp,
                segs,
                lens,
                total,
                unit,
            })
        })
        .collect()
}

/// The stroke that draws the outline point `p`, and the point's anchor on
/// it. A point on the edge of a stroke lies half its pen from its skeleton,
/// and it lies outside every other stroke, so the stroke that draws it is
/// the one to whose skeleton it lies nearest for the stroke's width.
fn anchor_of(frames: &[Frame], p: Point) -> Option<(usize, OverrideAnchor)> {
    let mut best: Option<(usize, f64)> = None;
    for (i, frame) in frames.iter().enumerate() {
        let Some(on) = frame.nearest(p) else {
            continue;
        };
        let ratio = on.distance / (frame.unit / 2.0).max(1e-9);
        if best.is_none_or(|(_, b)| ratio < b) {
            best = Some((i, ratio));
        }
    }
    let (i, _) = best?;
    Some((i, frames[i].anchor(p)?))
}

// ---------------------------------------------------------------------------
// The points of an outline.

/// One subpath of an outline as its elements, starting with its move.
#[derive(Clone)]
struct Sub {
    els: Vec<PathEl>,
    closed: bool,
}

impl Sub {
    /// The number of drawing elements after the move, the close left out.
    fn segs(&self) -> usize {
        self.els
            .iter()
            .skip(1)
            .filter(|e| !matches!(e, PathEl::ClosePath))
            .count()
    }

    fn start(&self) -> Point {
        match self.els.first() {
            Some(PathEl::MoveTo(p)) => *p,
            _ => Point::ZERO,
        }
    }

    /// Whether the last element draws back to the start itself, so that its
    /// end is the start point again.
    fn explicitly_closed(&self) -> bool {
        let segs = self.segs();
        self.closed && segs > 0 && self.els[segs].end_point() == Some(self.start())
    }

    /// How many on-curve points the subpath has.
    fn nodes(&self) -> usize {
        let segs = self.segs();
        if self.explicitly_closed() {
            segs
        } else {
            segs + 1
        }
    }

    fn point(&self, k: usize) -> Point {
        if k == 0 {
            self.start()
        } else {
            self.els[k].end_point().unwrap_or(Point::ZERO)
        }
    }

    /// The element that arrives at point `k`.
    fn in_el(&self, k: usize) -> Option<usize> {
        if k >= 1 {
            Some(k)
        } else if self.explicitly_closed() {
            Some(self.segs())
        } else {
            None
        }
    }

    /// The element that leaves point `k`.
    fn out_el(&self, k: usize) -> Option<usize> {
        (k < self.segs()).then_some(k + 1)
    }

    /// The handle of point `k` on the side `handle`, if a curve leaves or
    /// arrives there.
    fn handle(&self, k: usize, handle: OverrideHandle) -> Option<Point> {
        match handle {
            OverrideHandle::In => match self.els.get(self.in_el(k)?)? {
                PathEl::CurveTo(_, p2, _) => Some(*p2),
                _ => None,
            },
            OverrideHandle::Out => match self.els.get(self.out_el(k)?)? {
                PathEl::CurveTo(p1, _, _) => Some(*p1),
                _ => None,
            },
        }
    }

    /// The direction in which the outline arrives at point `k`, and the one
    /// in which it leaves it.
    fn tangents(&self, k: usize) -> (Option<Vec2>, Option<Vec2>) {
        let p = self.point(k);
        let n = self.nodes();
        let prev = || {
            if k > 0 {
                Some(self.point(k - 1))
            } else if self.closed && n > 1 {
                Some(self.point(n - 1))
            } else {
                None
            }
        };
        let next = || {
            if k + 1 < n {
                Some(self.point(k + 1))
            } else if self.closed && n > 1 {
                Some(self.point(0))
            } else {
                None
            }
        };
        let arrive = self
            .handle(k, OverrideHandle::In)
            .filter(|h| h.distance(p) > 1e-9)
            .or_else(prev)
            .map(|q| p - q);
        let leave = self
            .handle(k, OverrideHandle::Out)
            .filter(|h| h.distance(p) > 1e-9)
            .or_else(next)
            .map(|q| q - p);
        (arrive, leave)
    }

    /// Move point `k` (with its handles), or only one of its handles, by `d`.
    fn shift(&mut self, k: usize, handle: Option<OverrideHandle>, d: Vec2) {
        fn moved_end(el: &mut PathEl, d: Vec2) {
            match el {
                PathEl::MoveTo(p) | PathEl::LineTo(p) => *p += d,
                PathEl::QuadTo(_, p) => *p += d,
                PathEl::CurveTo(_, _, p) => *p += d,
                PathEl::ClosePath => {}
            }
        }
        let in_el = self.in_el(k);
        let out_el = self.out_el(k);
        let explicit = self.explicitly_closed();
        let segs = self.segs();
        let move_in = |els: &mut Vec<PathEl>| {
            if let Some(PathEl::CurveTo(_, p2, _)) = in_el.and_then(|i| els.get_mut(i)) {
                *p2 += d;
            }
        };
        let move_out = |els: &mut Vec<PathEl>| {
            if let Some(PathEl::CurveTo(p1, _, _)) = out_el.and_then(|i| els.get_mut(i)) {
                *p1 += d;
            }
        };
        match handle {
            Some(OverrideHandle::In) => move_in(&mut self.els),
            Some(OverrideHandle::Out) => move_out(&mut self.els),
            None => {
                if k == 0 {
                    moved_end(&mut self.els[0], d);
                    if explicit {
                        moved_end(&mut self.els[segs], d);
                    }
                } else {
                    moved_end(&mut self.els[k], d);
                }
                move_in(&mut self.els);
                move_out(&mut self.els);
            }
        }
    }

    fn path(&self) -> BezPath {
        BezPath::from_vec(self.els.clone())
    }
}

/// The subpaths of one contour.
fn subs(path: &BezPath) -> Vec<Sub> {
    let mut out: Vec<Sub> = Vec::new();
    for el in path.elements() {
        match el {
            PathEl::MoveTo(_) => out.push(Sub {
                els: vec![*el],
                closed: false,
            }),
            PathEl::ClosePath => {
                if let Some(last) = out.last_mut() {
                    last.closed = true;
                    last.els.push(*el);
                }
            }
            _ => {
                if let Some(last) = out.last_mut() {
                    last.els.push(*el);
                }
            }
        }
    }
    out
}

/// An outline taken apart into its subpaths, so that points can move.
struct Points {
    contours: Vec<Vec<Sub>>,
}

/// Which point of an outline: its contour, its subpath, and its number on
/// the subpath.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct NodeId {
    contour: usize,
    sub: usize,
    k: usize,
}

impl Points {
    fn of(outline: &[Contour]) -> Result<Points> {
        let contours = outline
            .iter()
            .map(|c| Ok(subs(&c.path.to_bezpath()?)))
            .collect::<Result<Vec<_>>>()?;
        Ok(Points { contours })
    }

    fn sub(&self, n: NodeId) -> &Sub {
        &self.contours[n.contour][n.sub]
    }

    fn all(&self) -> impl Iterator<Item = (NodeId, Point)> + '_ {
        self.contours
            .iter()
            .enumerate()
            .flat_map(|(contour, subs)| {
                subs.iter().enumerate().flat_map(move |(sub, s)| {
                    (0..s.nodes()).map(move |k| (NodeId { contour, sub, k }, s.point(k)))
                })
            })
    }

    /// The outline point nearest to `p`, and how far it lies.
    fn nearest(&self, p: Point) -> Option<(NodeId, Point, f64)> {
        let mut best: Option<(NodeId, Point, f64)> = None;
        for (id, q) in self.all() {
            let d = q.distance(p);
            if best.is_none_or(|(_, _, b)| d < b) {
                best = Some((id, q, d));
            }
        }
        best
    }

    fn contours(&self, outline: &[Contour], touched: &[usize]) -> Vec<Contour> {
        outline
            .iter()
            .enumerate()
            .map(|(i, c)| {
                if !touched.contains(&i) {
                    return c.clone();
                }
                let mut path = BezPath::new();
                for sub in &self.contours[i] {
                    for el in sub.path().elements() {
                        path.push(*el);
                    }
                }
                Contour {
                    path: SvgPath::from_bezpath(&crate::stored_outline::grid_path(&path)),
                }
            })
            .collect()
    }
}

// ---------------------------------------------------------------------------
// Where each override lands.

/// Why an override moves nothing in the glyph's drawing as it stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum StaleReason {
    #[serde(rename = "its stroke is not in the drawing any more")]
    StrokeGone,
    #[serde(rename = "its stroke was redrawn since the override was made")]
    StrokeRedrawn,
    #[serde(rename = "no outline point lies near its place")]
    NoPointNear,
    #[serde(rename = "its point has no such handle: the outline runs straight there")]
    NoHandle,
    #[serde(rename = "another override moves the same point")]
    Taken,
}

impl StaleReason {
    /// The words that the reply shows, the same as its JSON.
    pub fn as_str(self) -> &'static str {
        match self {
            StaleReason::StrokeGone => "its stroke is not in the drawing any more",
            StaleReason::StrokeRedrawn => "its stroke was redrawn since the override was made",
            StaleReason::NoPointNear => "no outline point lies near its place",
            StaleReason::NoHandle => {
                "its point has no such handle: the outline runs straight there"
            }
            StaleReason::Taken => "another override moves the same point",
        }
    }
}

/// An override as it stands in the glyph's drawing: what it is, where its
/// anchor lies now, and which point it moves, if any.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct OverrideState {
    pub id: u32,
    /// The anchor as `glyph override add --at` takes it: the stroke, how far
    /// along it, and the side (`stem@0.25:left`).
    pub anchor: String,
    /// The side of its stroke that the point lies on.
    pub side: OverrideSide,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handle: Option<OverrideHandle>,
    /// The width in units of the pen that draws the stroke in this style.
    /// The override's numbers are stored in widths of this pen.
    pub pen: f64,
    /// The move in units, in this style: `[dx, dy]`.
    pub by: [f64; 2],
    /// Where the anchor lies in the drawing now: `[x, y]`. `None` when its
    /// stroke is gone.
    pub place: Option<[f64; 2]>,
    /// The outline point that the override moves, where the drawing puts it
    /// before the move (`None` when the override is stale).
    pub point: Option<[f64; 2]>,
    /// How far that point lies from the anchor's place, in units.
    pub off_by: Option<f64>,
    /// Where the point (or its handle) lands after the move.
    pub moved_to: Option<[f64; 2]>,
    /// Why the override moves nothing, when it is stale.
    pub stale: Option<StaleReason>,
    /// The outline point nearest to the place, for a stale override whose
    /// stroke is still drawn: `glyph override add --id <id> --at` with it
    /// anchors the override there again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nearest: Option<[f64; 2]>,
}

fn xy(p: Point) -> [f64; 2] {
    [round2(p.x), round2(p.y)]
}

fn round2(v: f64) -> f64 {
    let v = (v * 100.0).round() / 100.0;
    if v == 0.0 { 0.0 } else { v }
}

/// One override resolved against a drawing: the point that it moves, or
/// why it moves none.
struct Landing {
    node: Option<NodeId>,
    state: OverrideState,
    delta: Vec2,
}

fn land(overrides: &[OutlineOverride], frames: &[Frame], points: &Points) -> Vec<Landing> {
    let mut taken: Vec<(NodeId, Option<OverrideHandle>)> = Vec::new();
    let mut out = Vec::with_capacity(overrides.len());
    for o in overrides {
        // The stroke with the override's stamp; among strokes of the same
        // shape (a part placed twice), the one with its id.
        let stamped = || frames.iter().filter(|f| f.stamp == o.at.stamp);
        let frame = stamped()
            .find(|f| f.id == o.at.stroke)
            .or_else(|| stamped().next());
        let unit = frame.map_or(0.0, |f| f.unit);
        let delta = Vec2::new(o.by[0], o.by[1]) * unit;
        let mut state = OverrideState {
            id: o.id,
            anchor: o.at.label(),
            side: o.at.side(),
            handle: o.handle,
            pen: round2(unit),
            by: [round2(delta.x), round2(delta.y)],
            place: None,
            point: None,
            off_by: None,
            moved_to: None,
            stale: None,
            nearest: None,
        };
        let Some(frame) = frame else {
            state.stale = Some(if frames.iter().any(|f| f.id == o.at.stroke) {
                StaleReason::StrokeRedrawn
            } else {
                StaleReason::StrokeGone
            });
            out.push(Landing {
                node: None,
                state,
                delta,
            });
            continue;
        };
        let place = frame.place(&o.at);
        state.place = Some(xy(place));
        let found = points.nearest(place);
        let node = match found {
            Some((node, q, d)) if d <= hold(frame.unit) => {
                state.off_by = Some(round2(d));
                if taken.contains(&(node, o.handle)) {
                    state.stale = Some(StaleReason::Taken);
                    None
                } else {
                    let from = match o.handle {
                        None => Some(q),
                        Some(h) => points.sub(node).handle(node.k, h),
                    };
                    match from {
                        Some(from) => {
                            state.point = Some(xy(q));
                            state.moved_to = Some(xy(from + delta));
                            taken.push((node, o.handle));
                            Some(node)
                        }
                        None => {
                            state.stale = Some(StaleReason::NoHandle);
                            None
                        }
                    }
                }
            }
            other => {
                state.stale = Some(StaleReason::NoPointNear);
                state.nearest = other.map(|(_, q, _)| xy(q));
                state.off_by = other.map(|(_, _, d)| round2(d));
                None
            }
        };
        out.push(Landing { node, state, delta });
    }
    out
}

fn moved(points: &mut Points, landings: &[Landing], overrides: &[OutlineOverride]) -> Vec<usize> {
    let mut touched = Vec::new();
    for (landing, o) in landings.iter().zip(overrides) {
        if let Some(node) = landing.node {
            points.contours[node.contour][node.sub].shift(node.k, o.handle, landing.delta);
            if !touched.contains(&node.contour) {
                touched.push(node.contour);
            }
        }
    }
    touched
}

/// The apply step of the drawing: `contours`, the glyph's own drawing as the
/// expander made it from `drawing` under `style`, with `overrides` applied.
/// An override that finds no point moves nothing. An outline that cannot be
/// read back is left as drawn.
pub(crate) fn apply(
    font: &Font,
    glyph: &Glyph,
    drawing: &Glyph,
    style: &Style,
    contours: Vec<Contour>,
) -> Vec<Contour> {
    if glyph.overrides.is_empty() {
        return contours;
    }
    let Ok(mut points) = Points::of(&contours) else {
        return contours;
    };
    let frames = frames(font, glyph, drawing, style);
    let landings = land(&glyph.overrides, &frames, &points);
    let touched = moved(&mut points, &landings, &glyph.overrides);
    if touched.is_empty() {
        return contours;
    }
    points.contours(&contours, &touched)
}

/// The glyph's own drawing before its overrides, and the glyph that the
/// expander draws it from (its strokes with those of the parts drawn from
/// their skeleton), as [`crate::expand`] makes them.
fn raw_drawing(font: &Font, glyph: &Glyph) -> Result<(Glyph, Vec<Contour>)> {
    let style = font.style_of(glyph);
    let (drawn, _) = crate::parts::drawn_and_placed(font, glyph);
    let drawn = drawn.unwrap_or_else(|| glyph.clone());
    let drawing = crate::crowded_stems::relieved(font, &drawn, style)?.unwrap_or(drawn);
    let contours =
        crate::expand::expand_glyph(&drawing, style, &font.metrics, &ExpandOptions::default())?;
    Ok((drawing, contours))
}

/// Every override of `glyph` as it stands in the glyph's drawing in `font`,
/// in the order stored.
pub fn states(font: &Font, glyph: &Glyph) -> Result<Vec<OverrideState>> {
    if glyph.overrides.is_empty() {
        return Ok(Vec::new());
    }
    let (drawing, contours) = raw_drawing(font, glyph)?;
    let points = Points::of(&contours)?;
    let frames = frames(font, glyph, &drawing, font.style_of(glyph));
    Ok(land(&glyph.overrides, &frames, &points)
        .into_iter()
        .map(|l| l.state)
        .collect())
}

/// The point of `glyph`'s drawing (before its overrides) nearest to
/// `(x, y)`, within a few units, and the anchor that an override of it
/// takes. An editor shows this under the pointer before a drag; `None` when
/// no outline point lies there.
pub fn anchor_at(
    font: &Font,
    glyph: &Glyph,
    x: f64,
    y: f64,
) -> Result<Option<(OverrideAnchor, [f64; 2])>> {
    let (drawing, contours) = raw_drawing(font, glyph)?;
    let points = Points::of(&contours)?;
    let frames = frames(font, glyph, &drawing, font.style_of(glyph));
    let Some((_, q, d)) = points.nearest(Point::new(x, y)) else {
        return Ok(None);
    };
    if d > PICK {
        return Ok(None);
    }
    Ok(anchor_of(&frames, q).map(|(_, a)| (a, xy(q))))
}

/// The drawing of `glyph` in `font` with `overrides` in place of its own:
/// its skeleton drawn with its pen, then the overrides applied. It is a pure
/// function of the skeleton, the pen and the overrides, and stores nothing.
/// Empty `overrides` give the drawing as the strokes alone draw it.
pub fn drawn_with(
    font: &Font,
    glyph: &Glyph,
    overrides: &[OutlineOverride],
) -> Result<Vec<Contour>> {
    let with = Glyph {
        overrides: overrides.to_vec(),
        ..glyph.clone()
    };
    crate::expand::expand_in(font, &with, &ExpandOptions::default())
}

// ---------------------------------------------------------------------------
// The points that an editor shows.

/// One move that an override makes at an outline point: of the point itself
/// (with its handles), or of one of its handles.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PointMove {
    /// The override that makes the move.
    pub id: u32,
    /// The handle that moves, when the override moves a handle and not the
    /// point.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handle: Option<OverrideHandle>,
    /// The move in units, in this style: `[dx, dy]`.
    pub by: [f64; 2],
}

/// One on-curve point of a glyph's drawn outline, as the point editor shows
/// it and `glyph override list --points` lists it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct OutlinePoint {
    /// The contour that the point lies on, from 0, in the order of the
    /// glyph's outline.
    pub contour: usize,
    /// The point's number on its contour, from 0, in the order in which the
    /// outline runs.
    pub point: usize,
    /// Where the point stands, its overrides applied: `[x, y]`. `glyph
    /// override add --at` takes it as `x,y`.
    pub at: [f64; 2],
    /// The handle of the curve that arrives at the point, where the outline
    /// arrives in a curve.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handle_in: Option<[f64; 2]>,
    /// The handle of the curve that leaves the point, where the outline
    /// leaves in a curve.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handle_out: Option<[f64; 2]>,
    /// The place on a stroke that an override of the point is anchored to,
    /// as `glyph override add --at` takes it (`stem@0.25:left`). `None` for
    /// a point that no stroke draws.
    pub anchor: Option<String>,
    /// The stroke that draws the point.
    pub stroke: Option<String>,
    /// The side of the stroke that the point lies on.
    pub side: Option<OverrideSide>,
    /// How far along the stroke the point lies: 0 at its start, 1 at its end.
    pub t: Option<f64>,
    /// The overrides that move the point or its handles, in the order stored.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub moves: Vec<PointMove>,
}

/// The outline points of a glyph and its overrides as they stand, read off
/// one drawing.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OutlinePoints {
    /// Every on-curve point of the glyph's own drawing, contour by contour,
    /// in the order in which the outline runs.
    pub points: Vec<OutlinePoint>,
    /// Every override, as [`states`] gives it. A stale one moves no point,
    /// so no point lists it.
    pub overrides: Vec<OverrideState>,
}

/// Every on-curve point of the drawing of `glyph`, with its handles, its
/// anchor and the overrides that move it, and every override as it stands.
/// The drawing is made once for both. A baked glyph, or one that no stroke
/// draws, has none: its outline is the source, and the editor's handles move
/// it.
pub fn outline_points(font: &Font, glyph: &Glyph) -> Result<OutlinePoints> {
    if glyph.baked || (glyph.strokes.is_empty() && glyph.components.is_empty()) {
        return Ok(OutlinePoints::default());
    }
    let (drawing, contours) = raw_drawing(font, glyph)?;
    let points = Points::of(&contours)?;
    let frames = frames(font, glyph, &drawing, font.style_of(glyph));
    let landings = land(&glyph.overrides, &frames, &points);
    let mut after = Points {
        contours: points.contours.clone(),
    };
    moved(&mut after, &landings, &glyph.overrides);
    let mut out = Vec::new();
    let mut last = None;
    let mut number = 0;
    for (node, q) in points.all() {
        if last != Some(node.contour) {
            last = Some(node.contour);
            number = 0;
        }
        let sub = after.sub(node);
        let anchor = anchor_of(&frames, q).map(|(_, a)| a);
        let moves = landings
            .iter()
            .zip(&glyph.overrides)
            .filter(|(l, _)| l.node == Some(node))
            .map(|(l, o)| PointMove {
                id: o.id,
                handle: o.handle,
                by: l.state.by,
            })
            .collect();
        out.push(OutlinePoint {
            contour: node.contour,
            point: number,
            at: xy(sub.point(node.k)),
            handle_in: sub.handle(node.k, OverrideHandle::In).map(xy),
            handle_out: sub.handle(node.k, OverrideHandle::Out).map(xy),
            anchor: anchor.as_ref().map(OverrideAnchor::label),
            stroke: anchor.as_ref().map(|a| a.stroke.clone()),
            side: anchor.as_ref().map(OverrideAnchor::side),
            t: anchor.as_ref().map(|a| round2(a.t)),
            moves,
        });
        number += 1;
    }
    Ok(OutlinePoints {
        points: out,
        overrides: landings.into_iter().map(|l| l.state).collect(),
    })
}

/// A drag of one outline point (or one of its handles) in an editor, from
/// the press to the release. It is read off the drawing once, when the drag
/// starts. Each move of the pointer then draws the glyph with the move in
/// place, and stores nothing. The release stores the move with
/// [`add_op`], as one change.
#[derive(Debug, Clone)]
pub struct Drag {
    overrides: Vec<OutlineOverride>,
    index: usize,
    base: [f64; 2],
    unit: f64,
}

impl Drag {
    /// Start a drag of the point that `at` names in `glyph`'s drawing in
    /// `font`, or of its `handle`. A point that an override already moves
    /// takes the drag on top of that move.
    pub fn start(
        font: &Font,
        glyph: &Glyph,
        at: &At,
        handle: Option<OverrideHandle>,
    ) -> Result<Drag> {
        not_baked(glyph)?;
        let (drawing, contours) = raw_drawing(font, glyph)?;
        let points = Points::of(&contours)?;
        let frames = frames(font, glyph, &drawing, font.style_of(glyph));
        let landings = land(&glyph.overrides, &frames, &points);
        let picked = pick(glyph, &frames, &points, &landings, at, handle)?;
        let mut overrides = glyph.overrides.clone();
        let index = match picked.moved_by {
            Some(i) => i,
            None => {
                let id = overrides.iter().map(|o| o.id).max().unwrap_or(0) + 1;
                overrides.push(OutlineOverride {
                    id,
                    at: picked.anchor.clone(),
                    by: [0.0, 0.0],
                    handle,
                });
                overrides.len() - 1
            }
        };
        let stroke = &overrides[index].at.stroke;
        let unit = frames
            .iter()
            .find(|f| &f.id == stroke)
            .map_or(1.0, |f| f.unit.max(1e-9));
        Ok(Drag {
            base: overrides[index].by,
            overrides,
            index,
            unit,
        })
    }

    /// The drawing of `glyph` with the dragged point moved `by` units from
    /// where the drag started, as [`drawn_with`] draws it.
    pub fn drawn(&self, font: &Font, glyph: &Glyph, by: [f64; 2]) -> Result<Vec<Contour>> {
        let mut overrides = self.overrides.clone();
        overrides[self.index].by = [
            self.base[0] + by[0] / self.unit,
            self.base[1] + by[1] / self.unit,
        ];
        drawn_with(font, glyph, &overrides)
    }
}

/// How far apart two outlines lie, in units: the largest distance from a
/// point on the edge of either to the nearest edge of the other (their
/// Hausdorff distance, read on the edges cut into pieces a quarter unit
/// from the curves). 0 for the same drawing; infinite when only one of the
/// two draws anything. [`crate::skeleton::mismatch`] gives the other view:
/// how much of the ink differs, as a share of its area.
pub fn outline_distance(a: &[Contour], b: &[Contour]) -> Result<f64> {
    fn pieces(outline: &[Contour]) -> Result<Vec<(Point, Point)>> {
        let mut out = Vec::new();
        for c in outline {
            let path = c.path.to_bezpath()?;
            let (mut start, mut last) = (Point::ZERO, Point::ZERO);
            kurbo::flatten(path.elements().iter().copied(), 0.25, |el| match el {
                PathEl::MoveTo(p) => {
                    start = p;
                    last = p;
                }
                PathEl::LineTo(p) => {
                    out.push((last, p));
                    last = p;
                }
                PathEl::ClosePath => {
                    out.push((last, start));
                    last = start;
                }
                _ => {}
            });
        }
        Ok(out)
    }
    fn to_piece(p: Point, (a, b): (Point, Point)) -> f64 {
        let ab = b - a;
        let len = ab.hypot2();
        let t = if len > 1e-18 {
            ((p - a).dot(ab) / len).clamp(0.0, 1.0)
        } else {
            0.0
        };
        p.distance(a + ab * t)
    }
    fn farthest(from: &[(Point, Point)], to: &[(Point, Point)]) -> f64 {
        let mut worst: f64 = 0.0;
        for &(p, _) in from {
            let mut best = f64::INFINITY;
            for &piece in to {
                // A piece whose box lies further than the best so far
                // cannot be nearer.
                let (a, b) = piece;
                let dx = (a.x.min(b.x) - p.x).max(p.x - a.x.max(b.x)).max(0.0);
                let dy = (a.y.min(b.y) - p.y).max(p.y - a.y.max(b.y)).max(0.0);
                if dx.max(dy) >= best {
                    continue;
                }
                best = best.min(to_piece(p, piece));
            }
            worst = worst.max(best);
        }
        worst
    }
    let (pa, pb) = (pieces(a)?, pieces(b)?);
    Ok(match (pa.is_empty(), pb.is_empty()) {
        (true, true) => 0.0,
        (true, false) | (false, true) => f64::INFINITY,
        _ => farthest(&pa, &pb).max(farthest(&pb, &pa)),
    })
}

// ---------------------------------------------------------------------------
// Overrides that go with their stroke.

/// The strokes of each glyph that a change names, as they stood before it
/// (see [`before_change`]).
pub(crate) struct Anchored {
    glyphs: Vec<(String, Vec<crate::model::Stroke>)>,
}

fn own_stamps(strokes: &[crate::model::Stroke]) -> Vec<String> {
    let mut stamps: Vec<String> = strokes.iter().map(stroke_stamp).collect();
    stamps.sort();
    stamps
}

/// What [`drop_unanchored`] compares against after `op`: the strokes of each
/// glyph that `op` names. `None` for a batch, whose ops are
/// each compared on their own, and for a change of the whole font, which
/// moves no skeleton.
pub(crate) fn before_change(font: &Font, op: &Op) -> Option<Anchored> {
    if matches!(op, Op::Batch { .. }) {
        return None;
    }
    let names = crate::dependents::glyphs_of(op);
    if names.is_empty() {
        return None;
    }
    Some(Anchored {
        glyphs: names
            .iter()
            .filter_map(|n| font.glyphs.get(*n))
            .map(|g| (g.name.clone(), g.strokes.clone()))
            .collect(),
    })
}

/// Take away, after a change, every override whose stroke the change
/// reshaped, scaled or deleted: in the glyphs that the change names, and in
/// every glyph that draws one of them from its skeleton. Returns the ops that
/// put the overrides back, for the change's undo. They run after the rest of
/// the undo, once the strokes are back. An override on a stroke that the
/// change left as it was stays, however the drawing moved. The glyphs built
/// on a reshaped one are found among the few that hold overrides, so the
/// change's index of users is never built for this.
pub(crate) fn drop_unanchored(
    font: &mut Font,
    before: Option<Anchored>,
    following: &mut crate::dependents::Following,
) -> Vec<Op> {
    let Some(before) = before else {
        return Vec::new();
    };
    let mut candidates: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let mut reshaped: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for (name, was) in &before.glyphs {
        match font.glyphs.get(name) {
            Some(g) => {
                if !g.overrides.is_empty() {
                    candidates.insert(name.clone());
                }
                // Strokes that compare equal have equal stamps; only strokes
                // that moved are stamped again.
                if g.strokes != *was && own_stamps(&g.strokes) != own_stamps(was) {
                    reshaped.insert(name.clone());
                }
            }
            None => {
                reshaped.insert(name.clone());
            }
        }
    }
    // The glyphs that hold overrides are read once in a change, and a glyph
    // that this op gave overrides joins them.
    if let Some(held) = &mut following.overridden {
        held.extend(candidates.iter().cloned());
    }
    if !reshaped.is_empty() {
        let held = following.overridden.get_or_insert_with(|| {
            font.glyphs
                .values()
                .filter(|g| !g.overrides.is_empty())
                .map(|g| g.name.clone())
                .collect()
        });
        for name in held.iter() {
            if let Some(g) = font.glyphs.get(name)
                && !g.overrides.is_empty()
                && built_on_any(font, g, &reshaped)
            {
                candidates.insert(name.clone());
            }
        }
    }
    let mut restores = Vec::new();
    for name in candidates {
        let Some(g) = font.glyphs.get(&name) else {
            continue;
        };
        if g.baked {
            continue;
        }
        let stamps = stamps_of(font, g);
        if g.overrides.iter().all(|o| stamps.contains(&o.at.stamp)) {
            continue;
        }
        let prev = g.overrides.clone();
        let kept: Vec<OutlineOverride> = prev
            .iter()
            .filter(|o| stamps.contains(&o.at.stamp))
            .cloned()
            .collect();
        if let Some(g) = font.glyphs.get_mut(&name) {
            g.overrides = kept;
        }
        restores.push(Op::SetOverrides {
            glyph: name,
            overrides: prev,
        });
    }
    restores
}

/// Whether `glyph` places one of `names` as a part, at any depth.
fn built_on_any(font: &Font, glyph: &Glyph, names: &std::collections::BTreeSet<String>) -> bool {
    let mut stack: Vec<(&Glyph, usize)> = vec![(glyph, 0)];
    while let Some((g, depth)) = stack.pop() {
        for c in &g.components {
            if names.contains(&c.base) {
                return true;
            }
            if depth < 32
                && let Some(part) = font.glyphs.get(&c.base)
            {
                stack.push((part, depth + 1));
            }
        }
    }
    false
}

/// `inverse` with `restores` after it (see [`drop_unanchored`]).
pub(crate) fn with_overrides_put_back(inverse: Op, restores: Vec<Op>) -> Op {
    if restores.is_empty() {
        return inverse;
    }
    let mut ops = Vec::with_capacity(restores.len() + 1);
    ops.push(inverse);
    ops.extend(restores);
    Op::Batch { label: None, ops }
}

/// An override that a change took away, with the reason in words.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DroppedOverride {
    pub glyph: String,
    pub id: u32,
    /// Its anchor, as `glyph override list` showed it.
    pub anchor: String,
    pub reason: String,
}

/// Every override of `font`, by glyph, to compare with after a change (see
/// [`dropped_since`]).
pub fn held(font: &Font) -> Vec<(String, Vec<OutlineOverride>)> {
    font.glyphs
        .values()
        .filter(|g| !g.overrides.is_empty())
        .map(|g| (g.name.clone(), g.overrides.clone()))
        .collect()
}

/// The overrides in `held` (taken before a change) that `font` no longer
/// has, each with the reason: its stroke was redrawn or deleted.
pub fn dropped_since(held: &[(String, Vec<OutlineOverride>)], font: &Font) -> Vec<DroppedOverride> {
    let mut out = Vec::new();
    for (name, was) in held {
        let now = font.glyphs.get(name);
        for o in was {
            if now.is_some_and(|g| g.overrides.iter().any(|n| n.id == o.id && n.at == o.at)) {
                continue;
            }
            // An override taken away on purpose (`glyph override clear`) is
            // no longer anchored to anything to explain.
            let reason = match now {
                None => format!("`{name}` was deleted, so its override was dropped"),
                Some(g) if g.overrides.iter().any(|n| n.id == o.id) => continue,
                Some(g) => {
                    let (drawn, _) = crate::parts::drawn_and_placed(font, g);
                    let still = drawn
                        .as_ref()
                        .unwrap_or(g)
                        .strokes
                        .iter()
                        .any(|s| s.id == o.at.stroke);
                    if !still {
                        format!(
                            "its stroke `{}` was deleted, so the override was dropped",
                            o.at.stroke
                        )
                    } else if stamps_of(font, g).contains(&o.at.stamp) {
                        continue;
                    } else {
                        format!(
                            "its stroke `{}` was redrawn, so the override was dropped",
                            o.at.stroke
                        )
                    }
                }
            };
            out.push(DroppedOverride {
                glyph: name.clone(),
                id: o.id,
                anchor: o.at.label(),
                reason,
            });
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Adding, changing and clearing overrides.

/// Where `glyph override add --at` puts an override.
#[derive(Debug, Clone, PartialEq)]
pub enum At {
    /// A point of the drawn outline, as `glyph show` lists it.
    Point(f64, f64),
    /// A place on a stroke: `stem@0.25:left`, or `stem@end` for the tip of
    /// its end.
    Stroke {
        stroke: String,
        t: f64,
        side: OverrideSide,
    },
}

impl At {
    /// Read `x,y` or `<stroke>@<t>:<side>` (`<stroke>@start`, `<stroke>@end`).
    pub fn parse(text: &str) -> Result<At> {
        let bad = || {
            Error::new(
                ErrorCode::Validation,
                format!("`{text}` is neither a point nor a place on a stroke"),
            )
            .with_hint(
                "Pass a point of the outline as x,y (`120,340`), or a place on a stroke as \
                 <stroke>@<t>:<side> (`stem@0.5:left`, `stem@end`); `glyph show` lists the \
                 outline and the strokes.",
            )
        };
        let text = text.trim();
        if let Some((stroke, rest)) = text.rsplit_once('@') {
            if stroke.trim().is_empty() {
                return Err(bad());
            }
            let stroke = stroke.trim().to_owned();
            let (t, side) = match rest.trim() {
                "start" => (0.0, OverrideSide::Start),
                "end" => (1.0, OverrideSide::End),
                rest => {
                    let (t, side) = rest.split_once(':').ok_or_else(bad)?;
                    let t: f64 = t.trim().parse().map_err(|_| bad())?;
                    let side = match side.trim() {
                        "left" => OverrideSide::Left,
                        "right" => OverrideSide::Right,
                        "start" => OverrideSide::Start,
                        "end" => OverrideSide::End,
                        _ => return Err(bad()),
                    };
                    if !(0.0..=1.0).contains(&t) {
                        return Err(Error::new(
                            ErrorCode::Validation,
                            format!("`{text}` lies off its stroke: t must be from 0 to 1"),
                        )
                        .with_hint("0 is the stroke's start and 1 its end."));
                    }
                    (t, side)
                }
            };
            return Ok(At::Stroke { stroke, t, side });
        }
        let (x, y) = text.split_once(',').ok_or_else(bad)?;
        let x: f64 = x.trim().parse().map_err(|_| bad())?;
        let y: f64 = y.trim().parse().map_err(|_| bad())?;
        if !(x.is_finite() && y.is_finite()) {
            return Err(bad());
        }
        Ok(At::Point(x, y))
    }
}

/// What `glyph override add` did.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Added {
    /// The override that was added or changed.
    pub id: u32,
    /// Whether an override that moved the same point (or handle) was changed
    /// rather than a new one added.
    pub changed: bool,
    /// The drawn point that it moves, before the move.
    pub point: [f64; 2],
    /// Where the point or its handle lands.
    pub moved_to: [f64; 2],
}

fn not_baked(glyph: &Glyph) -> Result<()> {
    if glyph.baked {
        return Err(Error::new(
            ErrorCode::Validation,
            format!(
                "`{}` is baked: its outline is the source, so there is no drawing to override",
                glyph.name
            ),
        )
        .with_hint(format!(
            "Edit the outline itself with `glyph set-outline {0}`, or run `glyph unbake {0}` \
             to draw it from its strokes again.",
            glyph.name
        )));
    }
    if glyph.strokes.is_empty() && glyph.components.is_empty() {
        return Err(Error::new(
            ErrorCode::Validation,
            format!(
                "`{}` has no strokes, so no point of it can be anchored",
                glyph.name
            ),
        )
        .with_hint(format!(
            "Give it a skeleton first (`glyph set-skeleton {}`).",
            glyph.name
        )));
    }
    Ok(())
}

/// The change that stores `overrides` on `glyph`, named in the person's
/// words for the history and the Undo item.
fn named_change(glyph: &str, what: String, overrides: Vec<OutlineOverride>) -> Op {
    Op::Batch {
        label: Some(what),
        ops: vec![Op::SetOverrides {
            glyph: glyph.to_owned(),
            overrides,
        }],
    }
}

/// The change that `glyph override add` makes: move the outline point that
/// `at` names by `by` (in units of the drawing as it stands), or one of its
/// handles. An override that already moves the same point (or handle)
/// takes the move on top of its own. With `id`, that override changes:
/// `at` anchors it at another point, and `by` adds to its move.
pub fn add_op(
    font: &Font,
    name: &str,
    at: Option<&At>,
    by: Option<[f64; 2]>,
    handle: Option<OverrideHandle>,
    id: Option<u32>,
) -> Result<(Op, Added)> {
    let glyph = font.glyph(name)?;
    not_baked(glyph)?;
    if let Some(by) = by
        && !(by[0].is_finite() && by[1].is_finite())
    {
        return Err(Error::new(
            ErrorCode::Validation,
            "the move must be two numbers, dx,dy",
        ));
    }
    let (drawing, contours) = raw_drawing(font, glyph)?;
    let points = Points::of(&contours)?;
    let frames = frames(font, glyph, &drawing, font.style_of(glyph));
    let landings = land(&glyph.overrides, &frames, &points);
    let mut overrides = glyph.overrides.clone();

    // The override that changes, when one is named.
    let named = match id {
        Some(id) => Some(
            overrides
                .iter()
                .position(|o| o.id == id)
                .ok_or_else(|| no_such_override(glyph, id))?,
        ),
        None => None,
    };
    let handle = match (named, handle) {
        (Some(i), None) => overrides[i].handle,
        (_, h) => h,
    };
    // The point that `at` names, in the drawing as it stands, and the
    // override that already moves it.
    let picked = match at {
        Some(at) => Some(pick(glyph, &frames, &points, &landings, at, handle)?),
        None => None,
    };
    let (index, changed) = match (named, &picked) {
        (Some(i), _) => (Some(i), true),
        (None, Some(p)) => match p.moved_by {
            Some(i) => (Some(i), true),
            None => (None, false),
        },
        (None, None) => {
            return Err(Error::new(
                ErrorCode::Validation,
                "`glyph override add` needs a point to move",
            )
            .with_hint(
                "Pass --at x,y (a point of the outline) or --id of an override to change.",
            ));
        }
    };
    if index.is_none() && by.is_none() {
        return Err(Error::new(
            ErrorCode::Validation,
            "`glyph override add` needs a move for a new override",
        )
        .with_hint("Pass --by dx,dy in units, for example --by 8,0."));
    }
    let unit_of = |stroke: &str| {
        frames
            .iter()
            .find(|f| f.id == stroke)
            .map_or(1.0, |f| f.unit.max(1e-9))
    };
    let new_id = overrides.iter().map(|o| o.id).max().unwrap_or(0) + 1;
    let (the_id, summary) = match index {
        Some(i) => {
            let o = &mut overrides[i];
            if let Some(p) = &picked
                && p.moved_by != Some(i)
            {
                o.at = p.anchor.clone();
            }
            o.handle = handle;
            if let Some(by) = by {
                let unit = unit_of(&o.at.stroke);
                o.by = [
                    stored(o.by[0] + by[0] / unit),
                    stored(o.by[1] + by[1] / unit),
                ];
            }
            (o.id, format!("change override {} of {name}", o.id))
        }
        None => {
            let Some(p) = &picked else {
                return Err(Error::new(ErrorCode::Internal, "no point was picked"));
            };
            let by = by.unwrap_or([0.0, 0.0]);
            let unit = unit_of(&p.anchor.stroke);
            overrides.push(OutlineOverride {
                id: new_id,
                at: p.anchor.clone(),
                by: [stored(by[0] / unit), stored(by[1] / unit)],
                handle,
            });
            let what = match handle {
                Some(h) => format!("override the {} handle of a point of {name}", h.word()),
                None => format!("override a point of {name}"),
            };
            (new_id, what)
        }
    };
    // Where the override lands once it is stored, read off the same drawing.
    let after = land(&overrides, &frames, &points);
    let landed = overrides
        .iter()
        .zip(&after)
        .find(|(o, _)| o.id == the_id)
        .map(|(_, l)| l.state.clone())
        .ok_or_else(|| Error::new(ErrorCode::Internal, "the override went missing"))?;
    let (Some(point), Some(moved_to)) = (landed.point, landed.moved_to) else {
        return Err(Error::new(
            ErrorCode::Validation,
            format!(
                "the override would move nothing in `{name}`: {}",
                landed
                    .stale
                    .map_or("it finds no point", StaleReason::as_str)
            ),
        )
        .with_hint("Pick another point of the outline, or leave out --handle."));
    };
    Ok((
        named_change(name, summary, overrides),
        Added {
            id: the_id,
            changed,
            point,
            moved_to,
        },
    ))
}

/// The point that `at` names in a drawing, with its anchor, and the
/// override that already moves it (or the same handle of it).
struct Picked {
    anchor: OverrideAnchor,
    moved_by: Option<usize>,
}

fn pick(
    glyph: &Glyph,
    frames: &[Frame],
    points: &Points,
    landings: &[Landing],
    at: &At,
    handle: Option<OverrideHandle>,
) -> Result<Picked> {
    let name = &glyph.name;
    let node = match at {
        At::Point(x, y) => {
            let p = Point::new(*x, *y);
            // The point as the person sees it: moved by its override, if one
            // moves it.
            let shown = |node: NodeId, q: Point| -> Point {
                landings
                    .iter()
                    .zip(&glyph.overrides)
                    .find(|(l, o)| l.node == Some(node) && o.handle.is_none())
                    .map_or(q, |(l, _)| q + l.delta)
            };
            let mut best: Option<(NodeId, Point, f64)> = None;
            for (node, q) in points.all() {
                let d = shown(node, q).distance(p);
                if best.is_none_or(|(_, _, b)| d < b) {
                    best = Some((node, q, d));
                }
            }
            match best {
                Some((node, _, d)) if d <= PICK => node,
                Some((node, q, d)) => {
                    let s = shown(node, q);
                    return Err(Error::new(
                        ErrorCode::Validation,
                        format!(
                            "no point of the outline of `{name}` lies at {x},{y}: the nearest is \
                             at {},{}, {} units away",
                            round2(s.x),
                            round2(s.y),
                            round2(d)
                        ),
                    )
                    .with_hint(format!(
                        "Pass an on-curve point as `glyph show {name}` lists it in the outline, \
                         for example --at {},{}.",
                        round2(s.x),
                        round2(s.y)
                    )));
                }
                None => return Err(no_points(name)),
            }
        }
        At::Stroke { stroke, t, side } => {
            let frame = frames.iter().find(|f| &f.id == stroke).ok_or_else(|| {
                let ids: Vec<&str> = frames.iter().map(|f| f.id.as_str()).collect();
                Error::new(
                    ErrorCode::NotFound,
                    format!("`{name}` has no stroke `{stroke}`"),
                )
                .with_hint(format!("Its strokes are {}.", ids.join(", ")))
            })?;
            let (t, across, along) = match side {
                OverrideSide::Left => (*t, 0.5, 0.0),
                OverrideSide::Right => (*t, -0.5, 0.0),
                OverrideSide::Start => (0.0, 0.0, -0.5),
                OverrideSide::End => (1.0, 0.0, 0.5),
            };
            let anchor = OverrideAnchor {
                stroke: stroke.clone(),
                t,
                across,
                along,
                stamp: frame.stamp.clone(),
            };
            let place = frame.place(&anchor);
            match points.nearest(place) {
                Some((node, _, d)) if d <= frame.unit.max(PICK) => node,
                Some((_, q, d)) => {
                    return Err(Error::new(
                        ErrorCode::Validation,
                        format!(
                            "no point of the outline of `{name}` lies near {}: the nearest lies \
                             {} units away, at {},{}",
                            at_label(at),
                            round2(d),
                            round2(q.x),
                            round2(q.y)
                        ),
                    )
                    .with_hint(format!(
                        "Pass that point as --at {},{}, or another place on the stroke.",
                        round2(q.x),
                        round2(q.y)
                    )));
                }
                None => return Err(no_points(name)),
            }
        }
    };
    if let Some(h) = handle
        && points.sub(node).handle(node.k, h).is_none()
    {
        let q = points.sub(node).point(node.k);
        let (arrives, other) = match h {
            OverrideHandle::In => ("arrives at", "out"),
            OverrideHandle::Out => ("leaves", "in"),
        };
        return Err(Error::new(
            ErrorCode::Validation,
            format!(
                "the point at {},{} of `{name}` has no `{}` handle: the outline {arrives} it in a \
                 straight line",
                round2(q.x),
                round2(q.y),
                h.word()
            ),
        )
        .with_hint(format!(
            "Move the point itself (leave out --handle), or its handle on the other side \
             (--handle {other})."
        )));
    }
    let moved_by = landings
        .iter()
        .zip(&glyph.overrides)
        .position(|(l, o)| l.node == Some(node) && o.handle == handle);
    let q = points.sub(node).point(node.k);
    let anchor = match moved_by {
        Some(i) => glyph.overrides[i].at.clone(),
        None => anchor_of(frames, q)
            .map(|(_, a)| a)
            .ok_or_else(|| no_points(name))?,
    };
    Ok(Picked { anchor, moved_by })
}

fn at_label(at: &At) -> String {
    match at {
        At::Point(x, y) => format!("{x},{y}"),
        At::Stroke { stroke, t, side } => format!("{stroke}@{t}:{}", side.word()),
    }
}

fn no_points(name: &str) -> Error {
    Error::new(
        ErrorCode::Validation,
        format!("`{name}` draws no outline point to move"),
    )
    .with_hint(format!("Run `glyph show {name}` to see what it draws."))
}

fn no_such_override(glyph: &Glyph, id: u32) -> Error {
    let ids: Vec<String> = glyph.overrides.iter().map(|o| o.id.to_string()).collect();
    let hint = if ids.is_empty() {
        format!("`{}` has no overrides yet.", glyph.name)
    } else {
        format!(
            "Its overrides are {}; `glyph override list {}` shows them.",
            ids.join(", "),
            glyph.name
        )
    };
    Error::new(
        ErrorCode::NotFound,
        format!("`{}` has no override {id}", glyph.name),
    )
    .with_hint(hint)
}

/// The change that `glyph override clear` makes: take away the overrides
/// `ids` of `name`, or all of them.
pub fn clear_op(font: &Font, name: &str, ids: Option<&[u32]>) -> Result<Op> {
    let glyph = font.glyph(name)?;
    if glyph.overrides.is_empty() {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("`{name}` has no overrides to clear"),
        )
        .with_hint(format!(
            "`glyph override add {name} --at x,y --by dx,dy` adds one."
        )));
    }
    let (kept, what) = match ids {
        Some(ids) if !ids.is_empty() => {
            if let Some(missing) = ids
                .iter()
                .find(|id| !glyph.overrides.iter().any(|o| o.id == **id))
            {
                return Err(no_such_override(glyph, *missing));
            }
            let kept: Vec<OutlineOverride> = glyph
                .overrides
                .iter()
                .filter(|o| !ids.contains(&o.id))
                .cloned()
                .collect();
            let what = match ids {
                [one] => format!("clear override {one} of {name}"),
                _ => format!("clear {} overrides of {name}", ids.len()),
            };
            (kept, what)
        }
        _ => (Vec::new(), format!("clear the overrides of {name}")),
    };
    Ok(named_change(name, what, kept))
}

/// Check a list of overrides before it is stored: numbers that are numbers,
/// ids that differ, and anchors on a stroke.
pub(crate) fn validate(overrides: &[OutlineOverride]) -> Result<()> {
    let mut seen = std::collections::BTreeSet::new();
    for o in overrides {
        if o.id == 0 || !seen.insert(o.id) {
            return Err(Error::new(
                ErrorCode::Validation,
                format!("override ids must be distinct and from 1; {} is not", o.id),
            ));
        }
        let numbers = [o.at.t, o.at.across, o.at.along, o.by[0], o.by[1]];
        if numbers.iter().any(|v| !v.is_finite()) || !(0.0..=1.0).contains(&o.at.t) {
            return Err(Error::new(
                ErrorCode::Validation,
                format!(
                    "override {} has a number that is not finite, or t outside 0 to 1",
                    o.id
                ),
            ));
        }
        if o.at.stroke.trim().is_empty() {
            return Err(Error::new(
                ErrorCode::Validation,
                format!("override {} names no stroke", o.id),
            ));
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Overrides found again on strokes that moved (see `crate::skeleton_fit`).

/// Where an override must bring its point (or its handle) in a drawing: the
/// place that it moved the point to in the drawing as it stood. A fit that
/// moves the skeleton keeps these places and anchors each override again on
/// the moved strokes.
#[derive(Debug, Clone)]
pub(crate) struct Aim {
    /// The override's number, kept by the override that takes the aim on.
    pub id: u32,
    /// The anchor as it stood. Its stroke id, and its place along and across
    /// the stroke, find the point again on the moved stroke.
    pub at: OverrideAnchor,
    pub handle: Option<OverrideHandle>,
    /// Where the point (or the handle) must land, in units.
    pub to: Point,
}

/// The aims of every override of `glyph` that moves a point in its drawing,
/// and the overrides that move nothing, apart.
pub(crate) fn aims(font: &Font, glyph: &Glyph) -> Result<(Vec<Aim>, Vec<OutlineOverride>)> {
    let shown = states(font, glyph)?;
    let mut aims = Vec::new();
    let mut idle = Vec::new();
    for (o, s) in glyph.overrides.iter().zip(shown) {
        match s.moved_to {
            Some([x, y]) if s.stale.is_none() => aims.push(Aim {
                id: o.id,
                at: o.at.clone(),
                handle: o.handle,
                to: Point::new(x, y),
            }),
            _ => idle.push(o.clone()),
        }
    }
    Ok((aims, idle))
}

/// What [`aimed`] makes of a glyph whose strokes moved.
pub(crate) struct Aimed {
    /// The overrides that the glyph needs to reach its aims: one for each aim
    /// that the drawing misses by more than the tolerance, anchored on the
    /// strokes as they are drawn now, then those passed to keep.
    pub overrides: Vec<OutlineOverride>,
    /// For each aim, the move in units that the drawing still needs to reach
    /// it. `None` when no point of the drawing lies near the aim's place.
    pub left: Vec<Option<Vec2>>,
    /// The drawing with `overrides` applied.
    pub outline: Vec<Contour>,
    /// The drawing without overrides.
    pub plain: Vec<Contour>,
}

/// The overrides that bring the drawing of `glyph` (its own overrides left
/// out) to `aims`, each anchored again on the stroke that its aim names, as
/// that stroke is drawn now. An aim that the drawing reaches within
/// `tolerance` units needs no override. `keep` are overrides that stay as
/// they are (on strokes that did not move), added after the new ones.
pub(crate) fn aimed(
    font: &Font,
    glyph: &Glyph,
    aims: &[Aim],
    keep: &[OutlineOverride],
    tolerance: f64,
) -> Result<Aimed> {
    let plain_glyph = Glyph {
        overrides: Vec::new(),
        ..glyph.clone()
    };
    let (drawing, plain) = raw_drawing(font, &plain_glyph)?;
    let points = Points::of(&plain)?;
    let frames = frames(font, &plain_glyph, &drawing, font.style_of(glyph));
    let mut overrides: Vec<OutlineOverride> = Vec::new();
    let mut left = Vec::with_capacity(aims.len());
    for aim in aims {
        let Some(frame) = frames.iter().find(|f| f.id == aim.at.stroke) else {
            left.push(None);
            continue;
        };
        let place = frame.place(&aim.at);
        let node = match points.nearest(place) {
            Some((node, _, d)) if d <= hold(frame.unit).max(frame.unit) => node,
            _ => {
                left.push(None);
                continue;
            }
        };
        let q = points.sub(node).point(node.k);
        let from = match aim.handle {
            None => Some(q),
            Some(h) => points.sub(node).handle(node.k, h),
        };
        let Some(from) = from else {
            left.push(None);
            continue;
        };
        let need = aim.to - from;
        left.push(Some(need));
        if need.hypot() <= tolerance {
            continue;
        }
        let Some(anchor) = frame.anchor(q) else {
            continue;
        };
        let unit = frame.unit.max(1e-9);
        overrides.push(OutlineOverride {
            id: aim.id,
            at: anchor,
            by: [stored(need.x / unit), stored(need.y / unit)],
            handle: aim.handle,
        });
    }
    overrides.extend(keep.iter().cloned());
    overrides.sort_by_key(|o| o.id);
    let outline = if overrides.is_empty() {
        plain.clone()
    } else {
        let mut moved_points = Points {
            contours: points.contours.clone(),
        };
        let landings = land(&overrides, &frames, &points);
        let touched = moved(&mut moved_points, &landings, &overrides);
        moved_points.contours(&plain, &touched)
    };
    Ok(Aimed {
        overrides,
        left,
        outline,
        plain,
    })
}

/// The glyph's own drawing with its overrides applied: its strokes and the
/// parts drawn from their skeleton, without the parts and marks placed by
/// their outline, which no override moves.
pub(crate) fn own_drawing(font: &Font, glyph: &Glyph) -> Result<Vec<Contour>> {
    let (drawing, contours) = raw_drawing(font, glyph)?;
    Ok(apply(font, glyph, &drawing, font.style_of(glyph), contours))
}

/// Every on-curve point of the drawing of `glyph` without its overrides,
/// with the anchor that an override of it takes (`None` for a point that no
/// stroke draws).
pub(crate) fn plain_points(
    font: &Font,
    glyph: &Glyph,
) -> Result<Vec<(Point, Option<OverrideAnchor>)>> {
    let plain_glyph = Glyph {
        overrides: Vec::new(),
        ..glyph.clone()
    };
    let (drawing, plain) = raw_drawing(font, &plain_glyph)?;
    let points = Points::of(&plain)?;
    let frames = frames(font, &plain_glyph, &drawing, font.style_of(glyph));
    Ok(points
        .all()
        .map(|(_, q)| (q, anchor_of(&frames, q).map(|(_, a)| a)))
        .collect())
}

// ---------------------------------------------------------------------------
// What the review says about overrides.

/// The angle in degrees under which a point counts as smooth: its outline
/// arrives and leaves in the same direction.
const SMOOTH_DEG: f64 = 2.0;
/// The angle in degrees over which a smooth point that an override moved
/// counts as a kink.
const KINK_DEG: f64 = 6.0;

fn turn_deg(a: Vec2, b: Vec2) -> f64 {
    a.cross(b).atan2(a.dot(b)).abs().to_degrees()
}

/// The review's remarks on the overrides of `glyph`: an override that finds
/// no point (`override_stale`), one whose move makes the outline cross
/// itself (`override_crosses`), and one that turns a smooth point into a
/// corner (`override_kink`). Nothing for a glyph without overrides.
pub fn findings(font: &Font, glyph: &Glyph) -> Vec<Finding> {
    if glyph.overrides.is_empty() || glyph.baked {
        return Vec::new();
    }
    let Ok((drawing, contours)) = raw_drawing(font, glyph) else {
        return Vec::new();
    };
    let Ok(points) = Points::of(&contours) else {
        return Vec::new();
    };
    let frames = frames(font, glyph, &drawing, font.style_of(glyph));
    let landings = land(&glyph.overrides, &frames, &points);
    let mut after = Points {
        contours: points.contours.clone(),
    };
    moved(&mut after, &landings, &glyph.overrides);
    let name = &glyph.name;
    let mut out = Vec::new();
    for (landing, o) in landings.iter().zip(&glyph.overrides) {
        let s = &landing.state;
        let Some(node) = landing.node else {
            let reason = s.stale.map_or("it finds no point", StaleReason::as_str);
            let (message, fix) = match (s.stale, s.nearest) {
                (Some(StaleReason::NoPointNear), Some([x, y])) => (
                    format!(
                        "override {} of `{name}` ({}) moves nothing: {reason}; the nearest point \
                         lies {} units away, at {x},{y}",
                        o.id,
                        s.anchor,
                        s.off_by.unwrap_or(0.0)
                    ),
                    format!("glyph override add {name} --id {} --at {x},{y}", o.id),
                ),
                _ => (
                    format!(
                        "override {} of `{name}` ({}) moves nothing: {reason}",
                        o.id, s.anchor
                    ),
                    format!("glyph override clear {name} --id {}", o.id),
                ),
            };
            out.push(Finding {
                code: "override_stale".into(),
                severity: Severity::Medium,
                message,
                fix,
            });
            continue;
        };
        let sub = after.sub(node);
        if let Some(at) = crossing(&after, node, o.handle) {
            out.push(Finding {
                code: "override_crosses".into(),
                severity: Severity::High,
                message: format!(
                    "override {} of `{name}` ({}) makes the outline cross itself near {},{}",
                    o.id,
                    s.anchor,
                    round2(at.x),
                    round2(at.y)
                ),
                fix: format!(
                    "glyph override add {name} --id {} --by {},{}",
                    o.id,
                    round2(-s.by[0] / 2.0),
                    round2(-s.by[1] / 2.0)
                ),
            });
        }
        // A point that the drawing makes smooth stays smooth.
        let was = points.sub(node).tangents(node.k);
        let now = sub.tangents(node.k);
        if let ((Some(a0), Some(b0)), (Some(a1), Some(b1))) = (was, now)
            && turn_deg(a0, b0) <= SMOOTH_DEG
            && turn_deg(a1, b1) >= KINK_DEG
        {
            let q = sub.point(node.k);
            let fix = smoothing_fix(name, sub, node.k, o.handle)
                .unwrap_or_else(|| format!("glyph override clear {name} --id {}", o.id));
            out.push(Finding {
                code: "override_kink".into(),
                severity: Severity::Low,
                message: format!(
                    "override {} of `{name}` ({}) turns the smooth point at {},{} into a corner of \
                     {}°",
                    o.id,
                    s.anchor,
                    round2(q.x),
                    round2(q.y),
                    round2(turn_deg(a1, b1))
                ),
                fix,
            });
        }
    }
    out
}

/// The command that smooths point `k` again by turning the handle that the
/// override left alone into line with the one it moved.
fn smoothing_fix(name: &str, sub: &Sub, k: usize, moved: Option<OverrideHandle>) -> Option<String> {
    let p = sub.point(k);
    let (keep, turn) = match moved {
        Some(OverrideHandle::In) => (OverrideHandle::In, OverrideHandle::Out),
        Some(OverrideHandle::Out) => (OverrideHandle::Out, OverrideHandle::In),
        None => return None,
    };
    let kept = sub.handle(k, keep)?;
    let turned = sub.handle(k, turn)?;
    let dir = (p - kept) / (p - kept).hypot().max(1e-9);
    let dir = if keep == OverrideHandle::In {
        dir
    } else {
        -dir
    };
    let target = p + dir * (turned - p).hypot();
    let d = target - turned;
    Some(format!(
        "glyph override add {name} --at {},{} --handle {} --by {},{}",
        round2(p.x),
        round2(p.y),
        turn.word(),
        round2(d.x),
        round2(d.y)
    ))
}

/// Where the curves next to a moved point (or handle) cross another part of
/// the outline, if they do.
fn crossing(points: &Points, node: NodeId, handle: Option<OverrideHandle>) -> Option<Point> {
    let sub = points.sub(node);
    let mut mine: Vec<usize> = Vec::new();
    if handle != Some(OverrideHandle::Out)
        && let Some(i) = sub.in_el(node.k)
    {
        mine.push(i);
    }
    if handle != Some(OverrideHandle::In)
        && let Some(i) = sub.out_el(node.k)
    {
        mine.push(i);
    }
    // Element `i` of a subpath (from 1), cut into short straight pieces. The
    // close draws the line back to the start.
    let pieces = |s: &Sub, i: usize| -> Vec<(Point, Point)> {
        let Some(from) = i.checked_sub(1).and_then(|j| s.els[j].end_point()) else {
            return Vec::new();
        };
        let seg = match s.els.get(i) {
            Some(PathEl::ClosePath) if from.distance(s.start()) > 1e-9 => {
                PathSeg::Line(kurbo::Line::new(from, s.start()))
            }
            Some(PathEl::LineTo(p)) => PathSeg::Line(kurbo::Line::new(from, *p)),
            Some(PathEl::QuadTo(a, p)) => PathSeg::Quad(kurbo::QuadBez::new(from, *a, *p)),
            Some(PathEl::CurveTo(a, b, p)) => {
                PathSeg::Cubic(kurbo::CubicBez::new(from, *a, *b, *p))
            }
            _ => return Vec::new(),
        };
        let steps = 24;
        (0..steps)
            .map(|j| {
                let (t0, t1) = (j as f64 / steps as f64, (j + 1) as f64 / steps as f64);
                (seg.eval(t0), seg.eval(t1))
            })
            .collect()
    };
    let own: Vec<(usize, Vec<(Point, Point)>)> =
        mine.iter().map(|&i| (i, pieces(sub, i))).collect();
    for (ci, subs) in points.contours.iter().enumerate() {
        for (si, other) in subs.iter().enumerate() {
            let same = ci == node.contour && si == node.sub;
            for j in 1..other.els.len() {
                let theirs = pieces(other, j);
                for (i, mine) in &own {
                    // A curve does not cross itself here; its neighbours meet
                    // it at their shared point, which `shared` leaves out.
                    if same && j == *i {
                        continue;
                    }
                    for a in mine {
                        for b in &theirs {
                            if let Some(at) = cross(*a, *b) {
                                let shared = [a.0, a.1]
                                    .iter()
                                    .any(|p| [b.0, b.1].iter().any(|q| p.distance(*q) < 1e-6));
                                if !shared {
                                    return Some(at);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    None
}

/// Where two line pieces cross, if they cross strictly inside both.
fn cross(a: (Point, Point), b: (Point, Point)) -> Option<Point> {
    let r = a.1 - a.0;
    let s = b.1 - b.0;
    let denom = r.cross(s);
    if denom.abs() < 1e-12 {
        return None;
    }
    let q = b.0 - a.0;
    let t = q.cross(s) / denom;
    let u = q.cross(r) / denom;
    let eps = 1e-6;
    (t > eps && t < 1.0 - eps && u > eps && u < 1.0 - eps).then(|| a.0 + r * t)
}

// Why not the CLI or the UI: the anchor arithmetic, the point bookkeeping and
// the distance between two outlines are rules about numbers that no command
// shows one at a time; the CLI tests check what they add up to.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn frame(d: &str, unit: f64) -> Frame {
        let path = BezPath::from_svg(d).unwrap();
        let segs: Vec<PathSeg> = path.segments().collect();
        let lens: Vec<f64> = segs.iter().map(|s| s.arclen(ACCURACY)).collect();
        let total = lens.iter().sum();
        Frame {
            id: "stem".into(),
            stamp: String::new(),
            segs,
            lens,
            total,
            unit,
        }
    }

    #[test]
    fn an_anchor_finds_its_point_again_at_a_heavier_pen() {
        let f = frame("M 100 0 L 100 500", 80.0);
        // The left edge of an upright stem, halfway up.
        let a = f.anchor(Point::new(60.0, 250.0)).unwrap();
        assert_eq!(a.side(), OverrideSide::Left);
        assert!((a.t - 0.5).abs() < 1e-6 && (a.across - 0.5).abs() < 1e-6);
        let heavier = frame("M 100 0 L 100 500", 120.0);
        let p = heavier.place(&a);
        assert!(
            (p.x - 40.0).abs() < 1e-6 && (p.y - 250.0).abs() < 1e-6,
            "{p:?}"
        );
        // A point past the end lies at the end.
        let tip = f.anchor(Point::new(100.0, 540.0)).unwrap();
        assert_eq!(tip.side(), OverrideSide::End);
        assert!((heavier.place(&tip).y - 560.0).abs() < 1e-6);
    }

    #[test]
    fn a_point_moves_with_its_handles_and_the_close_follows_the_start() {
        let path = BezPath::from_svg("M 0 0 C 10 0 20 10 20 20 L 0 20 C -5 10 -5 5 0 0 Z").unwrap();
        let mut sub = subs(&path).remove(0);
        assert!(sub.explicitly_closed());
        assert_eq!(sub.nodes(), 3);
        sub.shift(0, None, Vec2::new(1.0, 2.0));
        let moved = sub.path().to_svg();
        assert_eq!(moved, "M1,2 C11,2 20,10 20,20 L0,20 C-5,10 -4,7 1,2 Z");
        // Only one handle.
        sub.shift(1, Some(OverrideHandle::In), Vec2::new(0.0, -10.0));
        assert_eq!(
            sub.handle(1, OverrideHandle::In),
            Some(Point::new(20.0, 0.0))
        );
        assert_eq!(sub.handle(1, OverrideHandle::Out), None);
    }

    #[test]
    fn the_anchor_text_reads_back() {
        assert_eq!(At::parse("12.5, -3").unwrap(), At::Point(12.5, -3.0));
        assert_eq!(
            At::parse("heng-2@0.25:right").unwrap(),
            At::Stroke {
                stroke: "heng-2".into(),
                t: 0.25,
                side: OverrideSide::Right
            }
        );
        assert_eq!(
            At::parse("stem@end").unwrap(),
            At::Stroke {
                stroke: "stem".into(),
                t: 1.0,
                side: OverrideSide::End
            }
        );
        assert!(At::parse("stem@1.5:left").is_err());
        assert!(At::parse("stem").is_err());
    }

    #[test]
    fn the_distance_of_two_outlines_is_their_largest_gap() {
        let square = |x: f64| Contour {
            path: SvgPath::new(format!(
                "M{x},0 L{},0 L{},100 L{x},100 Z",
                x + 100.0,
                x + 100.0
            )),
        };
        assert_eq!(
            outline_distance(&[square(0.0)], &[square(0.0)]).unwrap(),
            0.0
        );
        let d = outline_distance(&[square(0.0)], &[square(3.0)]).unwrap();
        assert!((d - 3.0).abs() < 1e-9, "{d}");
        assert!(outline_distance(&[square(0.0)], &[]).unwrap().is_infinite());
    }

    #[test]
    fn two_pieces_cross_only_inside_both() {
        let a = (Point::new(0.0, 0.0), Point::new(10.0, 10.0));
        let b = (Point::new(0.0, 10.0), Point::new(10.0, 0.0));
        assert!(cross(a, b).is_some());
        let c = (Point::new(10.0, 10.0), Point::new(20.0, 0.0));
        assert!(cross(a, c).is_none());
    }
}
