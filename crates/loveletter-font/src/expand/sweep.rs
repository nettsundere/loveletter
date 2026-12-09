//! Sweep one skeleton with a pen. Round and elliptical pens go through
//! kurbo's stroker (an ellipse is a circle under an affine map, and Minkowski
//! sums commute with affine maps). Rectangular pens use a convex hull for each segment.

use kurbo::{Affine, BezPath, ParamCurve, ParamCurveArclen, PathEl, PathSeg, Point, Shape, Vec2};

use super::ExpandOptions;
use crate::model::{Pen, PenShape, Stroke, Terminal, WidthProfile};

/// How the ends of one stroke are finished, beyond the terminals that the stroke carries.
#[derive(Debug, Clone, Copy)]
pub(super) struct Ends {
    /// The style's end, for an end that has no terminal.
    pub default: Terminal,
    /// For the start and the end: whether the drawing names the line of the end's flat
    /// terminal, because the stroke carries that terminal itself. Such a line is a place,
    /// and the end stays behind it. A flat cut that a rule gives to every end of a kind,
    /// whichever way each end runs, is only the shape of the end's face (see
    /// [`holding_normal`]).
    pub names_line: [bool; 2],
}

/// Sweep `skeleton` with `pen`. Inside each sharp corner of the stroke's own (one that
/// turns by more than `craft::CORNER_DEGREES`), the stroke is drawn thinner by
/// `inner_thinning`, a fraction of the half width, on the inner side only.
pub(super) fn sweep_stroke(
    skeleton: &BezPath,
    stroke: &Stroke,
    pen: &Pen,
    ends: Ends,
    inner_thinning: f64,
    meetings: &[(f64, bool, bool)],
    opts: &ExpandOptions,
) -> Vec<BezPath> {
    let start = stroke.start.unwrap_or(ends.default);
    let end = stroke.end.unwrap_or(ends.default);
    // The ribbon (the band that the pen sweeps) ends square under a serif or a flare; the
    // serif or the flare is a separate body.
    let cap = |t: Terminal| {
        if t.is_serif() || matches!(t, Terminal::Flare { .. }) {
            Terminal::Butt
        } else {
            t
        }
    };
    let (start_cap, end_cap) = (cap(start), cap(end));
    // The caller has already extended the skeleton past its flat cuts (see
    // `draw_as`); the cut lines are found from its original ends.
    let reach = pen.width * FLAT_REACH;
    let [start_named, end_named] = ends.names_line;
    let flat_start = flat_cut(skeleton, start, pen, (true, start_named), reach);
    let flat_end = flat_cut(skeleton, end, pen, (false, end_named), reach);
    let mut out = match pen.shape {
        PenShape::Round | PenShape::Ellipse | PenShape::Pointed => sweep_offset(
            skeleton,
            &stroke.width,
            pen,
            [start_cap, end_cap],
            [flat_start, flat_end],
            Turns {
                hook: stroke.role == crate::model::StrokeRole::Gou,
                inner_thinning,
                meetings,
            },
            opts,
        ),
        PenShape::Rect => sweep_rect(skeleton, &stroke.width, pen, opts),
    };
    // A rect pen is stamped, not offset, so its cuts are clips: all of the body on the wrong
    // side of the line is removed. (A curved stroke that returns past its own cut line keeps
    // only the offset pens' local cut.) The body is rotated so that the cut runs level, then
    // clipped, then rotated back.
    if pen.shape == PenShape::Rect {
        for cut in flat_start.into_iter().chain(flat_end).flatten() {
            let level = Affine::rotate(Vec2::new(0.0, 1.0).atan2() - cut.normal.atan2())
                * Affine::translate(-cut.origin.to_vec2());
            let back = level.inverse();
            let window = kurbo::Rect::new(-1e6, 0.0, 1e6, 1e6);
            out = out
                .iter()
                .filter_map(|b| {
                    super::boolean::clip(
                        &(level * b.clone()),
                        window,
                        opts.flatten_tolerance,
                        opts.refit_accuracy,
                    )
                })
                .map(|b| back * b)
                .collect();
        }
    }
    // Terminals that kurbo's caps cannot express are separate bodies.
    let segs: Vec<PathSeg> = skeleton.segments().collect();
    if let (Some(first), Some(last)) = (segs.first(), segs.last()) {
        for (terminal, at, factor) in [
            (start, first.start(), width_at(&stroke.width, 0.0)),
            (end, last.end(), width_at(&stroke.width, 1.0)),
        ] {
            if let Terminal::Ball { scale } = terminal {
                let r = pen.width * factor * scale / 2.0;
                out.push(circle(at, r));
            }
        }
    }
    out
}

/// A point along the skeleton, with its global parameter.
#[derive(Debug, Clone, Copy)]
struct Sample {
    p: Point,
    t: f64,
}

/// Points along `path`, dense enough for `tolerance`, with each segment's
/// first sample index so joins can be placed at the junctions.
fn sample_path(path: &BezPath, tolerance: f64) -> (Vec<Sample>, Vec<usize>) {
    let segs: Vec<PathSeg> = path.segments().collect();
    let n = segs.len().max(1) as f64;
    let mut samples: Vec<Sample> = Vec::new();
    let mut junctions = Vec::new();
    for (i, seg) in segs.iter().enumerate() {
        let len = seg.arclen(0.1);
        let count = ((len / tolerance.max(0.5).sqrt() / 3.0).ceil() as usize).clamp(2, 400);
        if i > 0 {
            junctions.push(samples.len());
        }
        for k in 0..count {
            let local = k as f64 / count as f64;
            samples.push(Sample {
                p: seg.eval(local),
                t: (i as f64 + local) / n,
            });
        }
    }
    if let Some(last) = segs.last() {
        samples.push(Sample {
            p: last.end(),
            t: 1.0,
        });
    }
    (samples, junctions)
}

/// How a stroke's own corners are drawn: whether its last corner is a hook (a 钩), cut across
/// instead of joined, and how much thinner the stroke is drawn inside a sharp corner.
#[derive(Debug, Clone, Copy)]
struct Turns<'a> {
    hook: bool,
    inner_thinning: f64,
    /// Where the stroke meets another and closes a wedge with it (see
    /// `craft::meeting_sides`): the side inside the wedge is drawn thinner by
    /// `inner_thinning` of the half width, as inside a corner.
    meetings: &'a [(f64, bool, bool)],
}

/// Sweep a round or elliptical pen with any width profile. Offset the sampled centre line
/// on both sides by the local half width, fill the corners with joins, and fill the ends
/// with `caps` (start, end). An ellipse is a circle under an affine map, and Minkowski sums
/// commute with affine maps, so the work happens in the circle's space. A `hook` (a 钩) has
/// its last corner cut across instead of joined with the pen's join.
fn sweep_offset(
    skeleton: &BezPath,
    profile: &WidthProfile,
    pen: &Pen,
    caps: [Terminal; 2],
    flats: [EndCuts; 2],
    turns: Turns<'_>,
    opts: &ExpandOptions,
) -> Vec<BezPath> {
    let Turns {
        hook,
        inner_thinning,
        meetings,
    } = turns;
    let [start, end] = caps;
    let squash = pen_squash(pen);
    let map = Affine::rotate(pen.angle_deg.to_radians()) * Affine::scale_non_uniform(1.0, squash);
    let inverse = map.inverse();
    let mut pre = skeleton.clone();
    pre.apply_affine(inverse);
    let (mut samples, junctions) = sample_path(&pre, opts.flatten_tolerance);
    if samples.len() < 2 {
        if let Some(only) = samples.first() {
            let mut dot = circle(only.p, pen.width * width_at(profile, 0.0) / 2.0);
            dot.apply_affine(map);
            return vec![dot];
        }
        return Vec::new();
    }
    let closed = samples[0].p.distance(samples[samples.len() - 1].p) < 1e-6
        || matches!(pre.elements().last(), Some(PathEl::ClosePath));
    let widths = Widths::of(profile);
    let half = |t: f64| pen.width * widths.at(t) / 2.0;

    // Square caps: the line runs half a width further at each end.
    if !closed {
        if start == Terminal::Square {
            let d = samples[1].p - samples[0].p;
            if d.hypot() > 1e-9 {
                samples[0].p -= d / d.hypot() * half(0.0);
            }
        }
        if end == Terminal::Square {
            let m = samples.len();
            let d = samples[m - 1].p - samples[m - 2].p;
            if d.hypot() > 1e-9 {
                samples[m - 1].p += d / d.hypot() * half(1.0);
            }
        }
    }

    // The corners: each junction where the direction turns, with the
    // directions in and out. A junction between two pieces that meet along the same tangent
    // is not a corner.
    let m = samples.len();
    let segs: Vec<PathSeg> = pre.segments().collect();
    let corners: Vec<(usize, Vec2, Vec2)> = junctions
        .iter()
        .enumerate()
        .filter_map(|(k, &index)| {
            let (before, after) = (segs.get(k)?, segs.get(k + 1)?);
            let d_in = seg_tangent(before, 1.0);
            let d_out = seg_tangent(after, 0.0);
            if d_in.hypot() < 1e-9 || d_out.hypot() < 1e-9 {
                return None;
            }
            let (u_in, u_out) = (d_in / d_in.hypot(), d_out / d_out.hypot());
            let turn = u_in.cross(u_out);
            if turn.abs() < 1e-4 && u_in.dot(u_out) > 0.0 {
                return None;
            }
            Some((index, u_in, u_out))
        })
        .collect();
    // An open stroke is offset one piece at a time, corner to corner, and each piece uses its
    // own tangent at the corner. The pieces overlap on the inside, and the join body fills the
    // outside. One tangent across a corner (a central difference) would set the offset points
    // along the pieces. At a sharp turn (a hook leaving its stem), it would throw the ribbon
    // out past the join. A closed ring is one band.
    let mut runs: Vec<(usize, usize)> = Vec::new();
    if closed {
        runs.push((0, m - 1));
    } else {
        let mut start = 0;
        for &(index, _, _) in &corners {
            if index > start {
                runs.push((start, index));
                start = index;
            }
        }
        runs.push((start, m - 1));
    }
    let tangent_at = |i: usize, a: usize, b: usize| -> Vec2 {
        let prev = if i == a {
            if closed {
                samples[m - 2].p
            } else {
                samples[i].p
            }
        } else {
            samples[i - 1].p
        };
        let next = if i == b {
            if closed { samples[1].p } else { samples[i].p }
        } else {
            samples[i + 1].p
        };
        let d = next - prev;
        if d.hypot() < 1e-9 {
            Vec2::new(1.0, 0.0)
        } else {
            d / d.hypot()
        }
    };
    // Inside each sharp corner, the inner side of both pieces comes in by up to
    // `inner_thinning` of the half width, eased over most of a pen width along the stroke.
    // The outer side and the round join keep the full width, so the outer edge runs on
    // without a dent.
    let arc: Vec<f64> = samples
        .iter()
        .scan((0.0, samples[0].p), |(total, last), s| {
            *total += last.distance(s.p);
            *last = s.p;
            Some(*total)
        })
        .collect();
    let sharp: Vec<(usize, bool)> = if inner_thinning > 0.0 {
        corners
            .iter()
            .filter(|(_, u_in, u_out)| {
                u_in.dot(*u_out) < super::craft::CORNER_DEGREES.to_radians().cos()
            })
            .map(|&(index, u_in, u_out)| (index, u_in.cross(u_out) > 0.0))
            .collect()
    } else {
        Vec::new()
    };
    // Each meeting at the sample nearest to it, with its closed sides.
    let met: Vec<(usize, bool, bool)> = if inner_thinning > 0.0 {
        meetings
            .iter()
            .filter_map(|&(t, l, r)| {
                let index = (0..samples.len()).min_by(|&a, &b| {
                    (samples[a].t - t)
                        .abs()
                        .total_cmp(&(samples[b].t - t).abs())
                })?;
                Some((index, l, r))
            })
            .collect()
    } else {
        Vec::new()
    };
    let window = pen.width * 0.9;
    let inner_cut = |i: usize, h: f64| -> (f64, f64) {
        let (mut left, mut right) = (0.0_f64, 0.0_f64);
        for &(index, l, r) in &met {
            let dip = (1.0 - (arc[i] - arc[index]).abs() / window).clamp(0.0, 1.0);
            let cut = h * inner_thinning * dip * dip * (3.0 - 2.0 * dip);
            if l {
                left = left.max(cut);
            }
            if r {
                right = right.max(cut);
            }
        }
        for &(index, turns_left) in &sharp {
            let dip = (1.0 - (arc[i] - arc[index]).abs() / window).clamp(0.0, 1.0);
            let cut = h * inner_thinning * dip * dip * (3.0 - 2.0 * dip);
            if turns_left {
                left = left.max(cut);
            } else {
                right = right.max(cut);
            }
        }
        (left, right)
    };
    let mut sides: Vec<(Vec<Point>, Vec<Point>)> = runs
        .iter()
        .map(|&(a, b)| {
            let mut left: Vec<Point> = Vec::with_capacity(b + 1 - a);
            let mut right: Vec<Point> = Vec::with_capacity(b + 1 - a);
            for (i, s) in samples.iter().enumerate().take(b + 1).skip(a) {
                let t = tangent_at(i, a, b);
                let normal = Vec2::new(-t.y, t.x);
                let h = half(s.t);
                let (cut_left, cut_right) = inner_cut(i, h);
                left.push(s.p + normal * (h - cut_left));
                right.push(s.p - normal * (h - cut_right));
            }
            (left, right)
        })
        .collect();
    // Flat cuts: each edge of the ribbon stops where it crosses the cut
    // line, and the closing line between the two crossings is the cut. The
    // skeleton was pushed past the line, so the crossing is near the end and
    // nothing further along the stroke is touched. An end that is cut square
    // first is cut by its line after that (see `flat_cut`).
    if !closed {
        if let Some((left, right)) = sides.first_mut() {
            for cut in flats[0].into_iter().flatten() {
                trim_end(left, right, &map, cut, true);
            }
        }
        if let Some((left, right)) = sides.last_mut() {
            for cut in flats[1].into_iter().flatten() {
                trim_end(left, right, &map, cut, false);
            }
        }
    }
    let mut bodies = Vec::new();
    for (left, right) in &sides {
        let mut ribbon = BezPath::new();
        if closed {
            // Two rings of opposite orientation: the non-zero fill leaves the band.
            ribbon.move_to(left[0]);
            for p in &left[1..] {
                ribbon.line_to(*p);
            }
            ribbon.close_path();
            ribbon.move_to(right[m - 1]);
            for p in right[..m - 1].iter().rev() {
                ribbon.line_to(*p);
            }
            ribbon.close_path();
        } else {
            ribbon.move_to(left[0]);
            for p in &left[1..] {
                ribbon.line_to(*p);
            }
            for p in right.iter().rev() {
                ribbon.line_to(*p);
            }
            ribbon.close_path();
        }
        bodies.push(ribbon);
    }

    // Joins at the corners between segments. A hook's own corner, where
    // the flick leaves the stroke, is cut across rather than mitred: a
    // mitre on so sharp a turn would spike out past the foot of the stroke.
    for (k, &(index, u_in, u_out)) in corners.iter().enumerate() {
        let corner = samples[index].p;
        let h = half(samples[index].t);
        let join = if hook && k + 1 == corners.len() {
            crate::model::Join::Bevel
        } else {
            pen.join
        };
        bodies.push(join_body(corner, u_in, u_out, h, join));
    }
    if !closed {
        if start == Terminal::Round {
            bodies.push(circle(samples[0].p, half(0.0)));
        }
        if end == Terminal::Round {
            bodies.push(circle(samples[m - 1].p, half(1.0)));
        }
    }
    for b in &mut bodies {
        b.apply_affine(map);
    }
    bodies
}

/// How far a corner's join body reaches back into the two pieces that it joins, in units.
/// The pieces end on the corner's own line, so a wedge cut exactly to them shares two edges
/// with them. When those edges lie a millionth of a unit apart, the union keeps the wedge as
/// a separate contour. The outline then has a wedge touching the stroke, which an
/// anti-aliased rasteriser shows as a hairline seam. With a unit of overlap, the union
/// merges the wedge into the stroke.
const JOIN_OVERLAP: f64 = 1.0;

/// The body that fills the outside of a corner: a disc, a bevel wedge, or a
/// mitre (falling back to a bevel past a mitre length of 2.5 half-widths).
/// A wedge reaches [`JOIN_OVERLAP`] back into both pieces, inside their ink,
/// so it merges with them.
fn join_body(corner: Point, u_in: Vec2, u_out: Vec2, h: f64, join: crate::model::Join) -> BezPath {
    let outer = if u_in.cross(u_out) > 0.0 { -1.0 } else { 1.0 };
    let n_in = Vec2::new(-u_in.y, u_in.x) * outer;
    let n_out = Vec2::new(-u_out.y, u_out.x) * outer;
    let a = corner + n_in * h;
    let b = corner + n_out * h;
    // Back along each piece, and a little in from its outer edge.
    let reach = JOIN_OVERLAP.min(h * 0.25);
    let into_in = [
        corner - u_in * reach,
        a - u_in * reach - n_in * (reach * 0.5),
    ];
    let into_out = [
        b + u_out * reach - n_out * (reach * 0.5),
        corner + u_out * reach,
    ];
    let wedge = |outside: &[Point]| {
        let mut points = into_in.to_vec();
        points.extend_from_slice(outside);
        points.extend_from_slice(&into_out);
        polygon(&points)
    };
    match join {
        crate::model::Join::Round => circle(corner, h),
        crate::model::Join::Bevel => wedge(&[a, b]),
        crate::model::Join::Miter => {
            let cos_half = ((1.0 + u_in.dot(u_out)) / 2.0).max(0.0).sqrt();
            let miter_length = if cos_half > 1e-6 {
                1.0 / cos_half
            } else {
                f64::INFINITY
            };
            // Sharper than this, a miter would spike far past the corner
            // (the apex of A or W), so it is bevelled instead, as in type.
            if miter_length > 2.5 {
                return wedge(&[a, b]);
            }
            let bisector = n_in + n_out;
            let tip = corner + bisector / bisector.hypot().max(1e-9) * (h * miter_length);
            wedge(&[a, tip, b])
        }
    }
}

/// A slab serif at `tip`: level across a stem or a diagonal, upright
/// across an arm, and level again where an upright one would poke past
/// the font's vertical `room`. `inward` points into the stroke.
pub(super) fn serif_slab(
    tip: Point,
    inward: Vec2,
    stroke_width: f64,
    reach: f64,
    depth: f64,
    pen_width: f64,
    room: (f64, f64),
) -> BezPath {
    let half = stroke_width / 2.0 + reach * pen_width;
    let thick = depth * pen_width;
    let upright_fits = tip.y - half >= room.0 && tip.y + half <= room.1;
    if inward.x.abs() < 0.5 || !upright_fits {
        let dy = thick * inward.y.signum();
        polygon(&[
            Point::new(tip.x - half, tip.y),
            Point::new(tip.x + half, tip.y),
            Point::new(tip.x + half, tip.y + dy),
            Point::new(tip.x - half, tip.y + dy),
        ])
    } else {
        let dx = thick * inward.x.signum();
        polygon(&[
            Point::new(tip.x, tip.y - half),
            Point::new(tip.x, tip.y + half),
            Point::new(tip.x + dx, tip.y + half),
            Point::new(tip.x + dx, tip.y - half),
        ])
    }
}

fn polygon(points: &[Point]) -> BezPath {
    let mut p = BezPath::new();
    if let Some(first) = points.first() {
        p.move_to(*first);
        for q in &points[1..] {
            p.line_to(*q);
        }
        p.close_path();
    }
    p
}

/// Where and which way a flat terminal cuts, in the glyph's own space: the
/// line through `origin` across `normal`, keeping the side `normal` points to.
#[derive(Debug, Clone, Copy)]
struct FlatCut {
    origin: Point,
    normal: Vec2,
}

/// The cuts of one end of a stroke, in the order in which they are made.
type EndCuts = [Option<FlatCut>; 2];

/// Cut one end of a ribbon by a line: the two edges (in the pen's own space,
/// mapped to font space by `map`) and the end face between them lose what
/// lies on the far side of the line.
/// - Both edges start past the line: each stops where it crosses the line.
/// - One edge starts past the line: that edge stops at its crossing, and the
///   end face stops where it crosses the line. The cut then runs from the
///   one crossing to the other, and the rest of the end face stays.
/// - Neither does: the line does not reach the end, and nothing changes.
fn trim_end(
    left: &mut Vec<Point>,
    right: &mut Vec<Point>,
    map: &Affine,
    cut: FlatCut,
    at_start: bool,
) {
    let side = |p: Point| -> f64 { (*map * p - cut.origin).dot(cut.normal) };
    let tip = |edge: &[Point]| if at_start { edge.first() } else { edge.last() }.copied();
    let (Some(l), Some(r)) = (tip(left), tip(right)) else {
        return;
    };
    let (a, b) = (side(l), side(r));
    // A corner that lies on the line is on the kept side: the end face of
    // an end cut square runs through the line's own origin.
    let past = |s: f64| s < -1e-9;
    match (past(a), past(b)) {
        (false, false) => {}
        (true, true) => {
            trim_to_line(left, map, cut, at_start);
            trim_to_line(right, map, cut, at_start);
        }
        (left_past, _) => {
            // Where the end face crosses the line.
            let (from, s_from, to, s_to) = if left_past {
                (l, a, r, b)
            } else {
                (r, b, l, a)
            };
            let on_face = from + (to - from) * (s_from / (s_from - s_to));
            let edge = if left_past { left } else { right };
            if trim_to_line(edge, map, cut, at_start) {
                if at_start {
                    edge.insert(0, on_face);
                } else {
                    edge.push(on_face);
                }
            }
        }
    }
}

/// Shorten one edge of a ribbon (in the pen's own space, mapped to font
/// space by `map`) to where it crosses the cut line, from the given end.
/// An edge that never reaches the line is left alone. Says whether the edge
/// was shortened.
fn trim_to_line(edge: &mut Vec<Point>, map: &Affine, cut: FlatCut, at_start: bool) -> bool {
    let side = |p: Point| -> f64 { (*map * p - cut.origin).dot(cut.normal) };
    let n = edge.len();
    if n < 2 {
        return false;
    }
    // Walk in from the end until a point on the kept side.
    let order: Vec<usize> = if at_start {
        (0..n).collect()
    } else {
        (0..n).rev().collect()
    };
    let Some(k) = order.iter().position(|&i| side(edge[i]) >= 0.0) else {
        return false;
    };
    if k == 0 {
        return false;
    }
    let (inside, outside) = (edge[order[k]], edge[order[k - 1]]);
    let (a, b) = (side(inside), side(outside));
    let t = if (a - b).abs() < 1e-12 {
        0.0
    } else {
        a / (a - b)
    };
    let crossing = inside + (outside - inside) * t;
    if at_start {
        edge.drain(..order[k]);
        edge.insert(0, crossing);
    } else {
        edge.truncate(order[k] + 1);
        edge.push(crossing);
    }
    true
}

/// The normal (pointing into the stroke) of the line a flat terminal cuts
/// along, for an end whose unit tangent into the stroke is `inward`. The
/// line lies `angle_deg` from level in the glyph's own space, whatever the
/// pen: 0 cuts level, 90 upright. A line that would run along the stroke,
/// or within [`STEEPEST_CUT`] of it, cuts square across it instead, and the
/// line then only holds the end on its side (see [`holding_normal`]). `None`
/// where the pen's own butt end is already that cut, so nothing needs
/// trimming.
pub(super) fn cut_normal(inward: Vec2, angle_deg: f64, pen: &Pen) -> Option<Vec2> {
    let (normal, along) = line_normal(inward, angle_deg);
    if along.abs() >= STEEPEST_CUT {
        return Some(normal * along.signum());
    }
    // Square across. A butt end is square in the pen's space; it stays
    // square in the glyph's only when the pen is round or the stroke runs
    // along one of the pen's axes.
    if butt_is_square(inward, pen) {
        None
    } else {
        Some(inward)
    }
}

/// The normal of the line that lies `angle_deg` from level, and how much of
/// it runs along `inward`: the sine of the angle between the line and the
/// stroke, with the sign of the side that the stroke leaves on.
fn line_normal(inward: Vec2, angle_deg: f64) -> (Vec2, f64) {
    let a = angle_deg.to_radians();
    let normal = Vec2::new(-a.sin(), a.cos());
    (normal, normal.dot(inward))
}

/// The normal (pointing into the stroke) of a flat terminal's line where the
/// end is cut square across the stroke because the line runs within
/// [`STEEPEST_CUT`] of it. The square cut is the end's face, and the line
/// cuts off the corner of that face which stands past it: the start of a
/// bowl under a headline leaves 29 degrees below level, and cut square alone
/// its corner stood half a pen above the line. `None` where the line is the
/// cut itself, and where it runs along the stroke and so names no side.
///
/// Only a line that the drawing names holds an end so (see
/// [`Ends::names_line`]). A serif rule cuts every curved end upright. On the
/// breve, whose ends rise 8 degrees from upright, that line runs down the
/// middle of each arm, and held behind it the breve lost the outer half of
/// both arms. The line rule cuts every open end on a line of the font level.
/// The arm of k arrives on the x-height 9 degrees from level, and held under
/// that line it lost the upper half of its end.
fn holding_normal(inward: Vec2, angle_deg: f64) -> Option<Vec2> {
    let (normal, along) = line_normal(inward, angle_deg);
    (along.abs() > 1e-6 && along.abs() < STEEPEST_CUT).then(|| normal * along.signum())
}

/// Whether the pen's butt end is square to a stroke running along `dir`
/// once mapped into the glyph's space.
fn butt_is_square(dir: Vec2, pen: &Pen) -> bool {
    let squash = pen_squash(pen);
    if matches!(pen.shape, PenShape::Round | PenShape::Pointed) || (1.0 - squash).abs() < 1e-9 {
        return true;
    }
    let axis = Vec2::new(
        pen.angle_deg.to_radians().cos(),
        pen.angle_deg.to_radians().sin(),
    );
    let d = dir / dir.hypot().max(1e-12);
    d.cross(axis).abs() < 1e-6 || d.dot(axis).abs() < 1e-6
}

/// How much the pen's thin axis is squashed against its thick one.
fn pen_squash(pen: &Pen) -> f64 {
    match pen.shape {
        PenShape::Round | PenShape::Pointed => 1.0,
        PenShape::Ellipse | PenShape::Rect => (1.0 - pen.contrast).max(0.02),
    }
}

/// Half the thickness of the pen's mark across a stroke, measured along
/// `normal` (a unit vector): the support function of the pen's shape.
pub(super) fn half_extent(pen: &Pen, width: f64, normal: Vec2) -> f64 {
    let squash = pen_squash(pen);
    let a = pen.angle_deg.to_radians();
    let (e1, e2) = (Vec2::new(a.cos(), a.sin()), Vec2::new(-a.sin(), a.cos()));
    let (along, across) = (normal.dot(e1), normal.dot(e2) * squash);
    let half = width / 2.0;
    match pen.shape {
        PenShape::Round | PenShape::Pointed => half,
        PenShape::Ellipse => half * along.hypot(across),
        PenShape::Rect => half * (along.abs() + across.abs()),
    }
}

fn flat_cut(
    skeleton: &BezPath,
    terminal: Terminal,
    pen: &Pen,
    (at_start, names_line): (bool, bool),
    extended_by: f64,
) -> EndCuts {
    let Terminal::Flat { angle_deg } = terminal else {
        return [None, None];
    };
    let Some((tip, inward)) = inward_at(skeleton, at_start) else {
        return [None, None];
    };
    let face = cut_normal(inward, angle_deg, pen);
    // The skeleton was pushed out only for a cut that trims the pen's own
    // end (see `extend_for_flats`). The original end then sits `extended_by`
    // back along the tangent. Both cuts run through that end.
    let origin = if face.is_some() {
        tip + inward * extended_by
    } else {
        tip
    };
    let held = names_line
        .then(|| holding_normal(inward, angle_deg))
        .flatten();
    [face, held].map(|normal| {
        Some(FlatCut {
            origin,
            normal: normal?,
        })
    })
}

/// The sine of the smallest angle between a flat cut and the stroke that it
/// cuts: 30 degrees. A cut at that angle is twice as long as the stroke is
/// wide. A flatter cut leaves a spike: an upright cut on the breve's ends,
/// which rise 8 degrees from upright, drew two horns taller than the breve.
/// Such an end is cut square across the stroke, which ends the spike. Where
/// the drawing names the line, the end is then cut by the line too, which
/// keeps it on its side of the line.
pub(super) const STEEPEST_CUT: f64 = 0.5;

/// How far past its original end a skeleton is pushed for a level cut, as
/// a fraction of the pen width: enough for the cap to cross the cut line,
/// little enough that the cut stays clear of the stroke's own body nearby
/// (the terminal of e sits under the bowl's right side).
pub(super) const FLAT_REACH: f64 = 0.75;

/// One end of a skeleton and the unit tangent leading into the stroke there.
pub(super) fn inward_at(skeleton: &BezPath, at_start: bool) -> Option<(Point, Vec2)> {
    let segs: Vec<PathSeg> = skeleton.segments().collect();
    let (tip, d) = if at_start {
        let s = *segs.first()?;
        (s.start(), seg_tangent(&s, 0.0))
    } else {
        let s = *segs.last()?;
        (s.end(), -seg_tangent(&s, 1.0))
    };
    (d.hypot() > 1e-9).then(|| (tip, d / d.hypot()))
}

/// Push the skeleton's ends out along their tangents by `by`, so a flat cut
/// has pen body to trim on both sides of the corner. `start` and `end` are
/// the ends' flat cut angles, if they have one.
pub(super) fn extend_for_flats(
    skeleton: &BezPath,
    by: f64,
    pen: &Pen,
    start: Option<f64>,
    end: Option<f64>,
) -> BezPath {
    let cuts = |at_start: bool, angle: Option<f64>| {
        angle.is_some_and(|angle| {
            inward_at(skeleton, at_start)
                .is_some_and(|(_, inward)| cut_normal(inward, angle, pen).is_some())
        })
    };
    let (start, end) = (cuts(true, start), cuts(false, end));
    if !start && !end {
        return skeleton.clone();
    }
    let segs: Vec<PathSeg> = skeleton.segments().collect();
    let (Some(first), Some(last)) = (segs.first(), segs.last()) else {
        return skeleton.clone();
    };
    let mut els: Vec<PathEl> = skeleton.elements().to_vec();
    if start {
        let d = seg_tangent(first, 0.0);
        let p = first.start() - d / d.hypot() * by;
        if let Some(PathEl::MoveTo(origin)) = els.first().copied() {
            els[0] = PathEl::MoveTo(p);
            els.insert(1, PathEl::LineTo(origin));
        }
    }
    if end {
        let d = seg_tangent(last, 1.0);
        let p = last.end() + d / d.hypot() * by;
        if matches!(els.last(), Some(PathEl::ClosePath)) {
            els.pop();
        }
        els.push(PathEl::LineTo(p));
    }
    BezPath::from_vec(els)
}

/// `profile` (laid along `before`, with t by segment) laid along `after`, which is the same
/// skeleton after [`extend_for_flats`] pushed it out at one end or both. Each push adds one
/// segment. The stroke keeps its widths where they were, and its end widths continue along
/// each push.
pub(super) fn profile_after_extension(
    profile: &WidthProfile,
    before: &BezPath,
    after: &BezPath,
) -> WidthProfile {
    let WidthProfile::Keyframes { keys } = profile else {
        return profile.clone();
    };
    let n = before.segments().count();
    let m = after.segments().count();
    if n == 0 || m <= n {
        return profile.clone();
    }
    let first = |p: &BezPath| p.segments().next().map(|s| s.start());
    let pushed_start = usize::from(first(before) != first(after));
    WidthProfile::Keyframes {
        keys: keys
            .iter()
            .map(|(t, f)| ((t * n as f64 + pushed_start as f64) / m as f64, *f))
            .collect(),
    }
}

pub(super) fn seg_tangent(seg: &PathSeg, t: f64) -> Vec2 {
    use kurbo::ParamCurveDeriv;
    match seg {
        PathSeg::Line(l) => l.deriv().eval(t).to_vec2(),
        PathSeg::Quad(q) => q.deriv().eval(t).to_vec2(),
        PathSeg::Cubic(c) => c.deriv().eval(t).to_vec2(),
    }
}

pub(super) fn width_at(profile: &WidthProfile, t: f64) -> f64 {
    Widths::of(profile).at(t)
}

/// A width profile made ready to be read many times: its keys in order of
/// `t`, as a stable sort leaves them. The sweep reads a width at every
/// sample, and a pointed pen's profile holds a key for every sample too. So
/// the keys are put in order once per stroke, not once per sample.
pub(super) struct Widths<'a> {
    keys: std::borrow::Cow<'a, [(f64, f64)]>,
    /// No key is NaN, so the keys can be searched by halving.
    halving: bool,
}

impl<'a> Widths<'a> {
    pub(super) fn of(profile: &'a WidthProfile) -> Widths<'a> {
        let keys: std::borrow::Cow<'a, [(f64, f64)]> = match profile {
            WidthProfile::Uniform => std::borrow::Cow::Borrowed(&[]),
            WidthProfile::Keyframes { keys } | WidthProfile::Pipeline { keys, .. }
                if keys.is_sorted_by(|a, b| a.0.total_cmp(&b.0).is_le()) =>
            {
                std::borrow::Cow::Borrowed(keys)
            }
            WidthProfile::Keyframes { keys } | WidthProfile::Pipeline { keys, .. } => {
                let mut copy = keys.clone();
                copy.sort_by(|a, b| a.0.total_cmp(&b.0));
                std::borrow::Cow::Owned(copy)
            }
        };
        let halving = keys.iter().all(|k| !k.0.is_nan());
        Widths { keys, halving }
    }

    /// The width at `t`, as a fraction of the pen: the keys' widths joined by
    /// straight lines, and held level past the first and the last key.
    pub(super) fn at(&self, t: f64) -> f64 {
        let keys = &self.keys[..];
        let Some(first) = keys.first() else {
            return 1.0;
        };
        if t <= first.0 {
            return first.1;
        }
        // With no NaN among the keys or in `t`, the first key at or past
        // `t` is found by halving. It is the key that the walk stops at, so
        // both give the same width.
        let found = if self.halving && !t.is_nan() {
            let i = keys.partition_point(|k| k.0 < t);
            keys.get(i).map(|&b| (keys[i - 1], b))
        } else {
            keys.windows(2).find(|w| t <= w[1].0).map(|w| (w[0], w[1]))
        };
        match found {
            Some(((t0, w0), (t1, w1))) => {
                let span = (t1 - t0).max(1e-9);
                let u = (t - t0) / span;
                w0 + (w1 - w0) * u
            }
            None => keys[keys.len() - 1].1,
        }
    }
}

/// Sweep a rectangular (chisel) pen. Along each flattened piece of the skeleton, the pen's
/// mark is the convex hull of the pen's rectangle placed at the piece's two ends (a rectangle
/// that grows or shrinks along the piece sweeps exactly that hull). The stroke is the union
/// of those hulls.
///
/// This function builds the union's outline as one chain, so the boolean step gets one body
/// per stroke instead of one per piece. The chain is the sum of the hulls' boundaries, minus
/// the rectangle at every inner sample point. That rectangle lies in both hulls that meet
/// there, so the sum counts its boundary twice, and the outline needs it once. The edges that
/// the two hulls share cancel exactly. What is left winds at least once round every point of
/// the union and not at all round any other point, however the stroke turns and its width
/// changes. So a non-zero fill of the chain is the union. Given one hull at a time, the union
/// step would merge each hull into everything before it: hundreds of passes over a growing
/// outline per piece.
fn sweep_rect(
    skeleton: &BezPath,
    profile: &WidthProfile,
    pen: &Pen,
    opts: &ExpandOptions,
) -> Vec<BezPath> {
    let rot = Affine::rotate(pen.angle_deg.to_radians());
    let squash = pen_squash(pen);
    let widths = Widths::of(profile);
    // The pen's corners counter-clockwise, placed at a sample.
    let rect_at = |s: &Sample| -> [Point; 4] {
        let w = pen.width * widths.at(s.t);
        let (half_w, half_h) = (w / 2.0, w * squash / 2.0);
        [
            (-half_w, -half_h),
            (half_w, -half_h),
            (half_w, half_h),
            (-half_w, half_h),
        ]
        .map(|(x, y)| s.p + (rot * Point::new(x, y) - Point::ZERO))
    };
    let (samples, _) = sample_path(skeleton, opts.flatten_tolerance);
    let rects: Vec<[Point; 4]> = samples.iter().map(rect_at).collect();
    let Some(first) = rects.first() else {
        return Vec::new();
    };
    if rects.len() == 1 {
        // A dot: just the pen itself.
        return vec![polygon(first)];
    }
    let hulls: Vec<Vec<Point>> = rects
        .windows(2)
        .map(|w| convex_hull(w[0].iter().chain(&w[1]).copied().collect()))
        .filter(|hull| hull.len() >= 3)
        .collect();
    let mut chain = Chain::default();
    for hull in &hulls {
        chain.add(hull, 1);
    }
    let inner = rects.len() - 2;
    for rect in rects.iter().skip(1).take(inner) {
        chain.add(rect, -1);
    }
    match chain.rings() {
        Some(rings) => {
            let mut body = BezPath::new();
            for ring in &rings {
                body.extend(polygon(ring).elements().iter().copied());
            }
            vec![body]
        }
        // A chain that does not close (two corners meant to be one point
        // came out a hair apart): the hulls themselves, one body each.
        None => hulls.iter().map(|hull| polygon(hull)).collect(),
    }
}

/// A sum of the boundaries of closed polygons, as directed edges, each with a count. An edge
/// added the other way round subtracts one from the count. Edges between
/// the same two points cancel only when the points are the same to the
/// bit, which they are when both come from the same placed corner.
#[derive(Default)]
struct Chain {
    /// Every distinct point, in order of first appearance; `index` finds
    /// a point's place by its bits.
    points: Vec<Point>,
    index: std::collections::HashMap<(u64, u64), usize>,
    /// Net count of the edge from the lower index to the higher.
    edges: std::collections::HashMap<(usize, usize), i32>,
    /// The edges in order of first appearance, for a fixed walking order.
    order: Vec<(usize, usize)>,
}

impl Chain {
    fn point(&mut self, p: Point) -> usize {
        let key = (p.x.to_bits(), p.y.to_bits());
        if let Some(&i) = self.index.get(&key) {
            return i;
        }
        self.points.push(p);
        self.index.insert(key, self.points.len() - 1);
        self.points.len() - 1
    }

    /// Add a closed polygon's boundary `times` over (negative: the other
    /// way round).
    fn add(&mut self, ring: &[Point], times: i32) {
        let ids: Vec<usize> = ring.iter().map(|p| self.point(*p)).collect();
        for k in 0..ids.len() {
            let (a, b) = (ids[k], ids[(k + 1) % ids.len()]);
            if a == b {
                continue;
            }
            let (key, sign) = if a < b {
                ((a, b), times)
            } else {
                ((b, a), -times)
            };
            let count = self.edges.entry(key).or_insert_with(|| {
                self.order.push(key);
                0
            });
            *count += sign;
        }
    }

    /// The remaining edges linked into closed rings, each point at most
    /// once per ring. `None` if they do not link up (every point should
    /// have as many edges leaving as arriving).
    fn rings(&self) -> Option<Vec<Vec<Point>>> {
        let mut out: Vec<Vec<usize>> = vec![Vec::new(); self.points.len()];
        for &key in &self.order {
            let count = self.edges[&key];
            let (from, to) = if count > 0 { key } else { (key.1, key.0) };
            for _ in 0..count.abs() {
                out[from].push(to);
            }
        }
        // Walk from the lowest point with an edge left; take edges from the
        // back so a point left as it was found is left as it was found.
        for list in &mut out {
            list.reverse();
        }
        let mut rings = Vec::new();
        for start in 0..out.len() {
            while !out[start].is_empty() {
                let mut ring = vec![start];
                let mut at = start;
                loop {
                    let next = out[at].pop()?;
                    if next == start {
                        break;
                    }
                    ring.push(next);
                    at = next;
                }
                rings.push(ring);
            }
        }
        Some(
            rings
                .iter()
                .map(|ring| ring.iter().map(|&i| self.points[i]).collect())
                .collect(),
        )
    }
}

fn circle(center: Point, r: f64) -> BezPath {
    kurbo::Circle::new(center, r.max(0.01)).to_path(0.01)
}

/// Andrew's monotone chain. Returns the hull counter-clockwise, keeping
/// every input point that lies on it (a point on a straight run of the
/// hull too, so two hulls sharing a run meet at the same points) and
/// taking repeated points exactly as repeats.
fn convex_hull(mut pts: Vec<Point>) -> Vec<Point> {
    pts.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    pts.dedup_by(|a, b| a.x == b.x && a.y == b.y);
    if pts.len() < 3 {
        return pts;
    }
    let cross = |o: Point, a: Point, b: Point| (a - o).cross(b - o);
    let mut lower: Vec<Point> = Vec::new();
    for p in &pts {
        while lower.len() >= 2 && cross(lower[lower.len() - 2], lower[lower.len() - 1], *p) < 0.0 {
            lower.pop();
        }
        lower.push(*p);
    }
    let mut upper: Vec<Point> = Vec::new();
    for p in pts.iter().rev() {
        while upper.len() >= 2 && cross(upper[upper.len() - 2], upper[upper.len() - 1], *p) < 0.0 {
            upper.pop();
        }
        upper.push(*p);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

// Why not the CLI or the UI: no reply shows the hull, or a width between two keyframes, on
// its own; the outline mixes them with the rest of the expansion.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hull_of_a_square_cloud_is_the_square() {
        let cloud = vec![
            Point::new(0.0, 0.0),
            Point::new(1.0, 0.0),
            Point::new(1.0, 1.0),
            Point::new(0.0, 1.0),
            Point::new(0.5, 0.5),
        ];
        let hull = convex_hull(cloud);
        assert_eq!(hull.len(), 4);
    }

    fn square(cx: f64, cy: f64, half: f64) -> [Point; 4] {
        [
            Point::new(cx - half, cy - half),
            Point::new(cx + half, cy - half),
            Point::new(cx + half, cy + half),
            Point::new(cx - half, cy + half),
        ]
    }

    fn signed_area(ring: &[Point]) -> f64 {
        (0..ring.len())
            .map(|i| {
                ring[i]
                    .to_vec2()
                    .cross(ring[(i + 1) % ring.len()].to_vec2())
            })
            .sum::<f64>()
            / 2.0
    }

    #[test]
    #[allow(clippy::expect_used)]
    fn chain_of_hulls_along_a_line_is_one_ring_without_the_shared_edges() {
        // Three stamps of a 2x2 square at x = 0, 10, 20: two hulls sharing
        // the middle square, whose boundary is counted once in each hull
        // and taken off once, so the chain is the 22x2 band alone.
        let rects = [
            square(0.0, 0.0, 1.0),
            square(10.0, 0.0, 1.0),
            square(20.0, 0.0, 1.0),
        ];
        let mut chain = Chain::default();
        for w in rects.windows(2) {
            chain.add(&convex_hull(w[0].iter().chain(&w[1]).copied().collect()), 1);
        }
        chain.add(&rects[1], -1);
        let rings = chain.rings().expect("the chain closes");
        assert_eq!(rings.len(), 1, "{rings:?}");
        assert!((signed_area(&rings[0]) - 44.0).abs() < 1e-9, "{rings:?}");
        assert!(
            rings[0]
                .iter()
                .all(|p| [-1.0, 1.0, 9.0, 11.0, 19.0, 21.0].contains(&p.x)),
            "{rings:?}"
        );
    }

    #[test]
    #[allow(clippy::expect_used)]
    fn chain_round_a_closed_square_is_a_band_with_a_hole() {
        // A 1x1 pen stamped round a 10x10 square, corner to corner: the
        // outer ring turns one way, the hole the other, and between them
        // lies the band of the four hulls.
        let corners = [
            (0.0, 0.0),
            (10.0, 0.0),
            (10.0, 10.0),
            (0.0, 10.0),
            (0.0, 0.0),
        ];
        let rects: Vec<[Point; 4]> = corners.iter().map(|&(x, y)| square(x, y, 0.5)).collect();
        let mut chain = Chain::default();
        for w in rects.windows(2) {
            chain.add(&convex_hull(w[0].iter().chain(&w[1]).copied().collect()), 1);
        }
        for rect in &rects[1..rects.len() - 1] {
            chain.add(rect, -1);
        }
        let rings = chain.rings().expect("the chain closes");
        let mut body = BezPath::new();
        for ring in &rings {
            body.extend(polygon(ring).elements().iter().copied());
        }
        let filled = super::super::boolean::union(&[body], 0.05);
        assert_eq!(filled.len(), 1, "{filled:?}");
        assert_eq!(filled[0].len(), 2, "{filled:?}");
        let area = |ring: &[[f64; 2]]| {
            signed_area(
                &ring
                    .iter()
                    .map(|p| Point::new(p[0], p[1]))
                    .collect::<Vec<_>>(),
            )
            .abs()
        };
        let band = 11.0 * 11.0 - 9.0 * 9.0;
        let got = area(&filled[0][0]) - area(&filled[0][1]);
        assert!((got - band).abs() < 1e-6, "{got} {filled:?}");
    }

    #[test]
    fn width_profile_interpolates_between_keyframes() {
        let p = WidthProfile::Keyframes {
            keys: vec![(0.0, 1.0), (1.0, 3.0)],
        };
        assert!((width_at(&p, 0.5) - 2.0).abs() < 1e-9);
        assert!((width_at(&p, -1.0) - 1.0).abs() < 1e-9);
        assert!((width_at(&p, 2.0) - 3.0).abs() < 1e-9);
    }
}
