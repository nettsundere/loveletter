//! Optical corrections that the expander applies during expansion. Each one depends on local
//! geometry, not on data stored per glyph, so one pen still draws the whole alphabet and
//! every glyph gets the corrections for free.
//!
//! - Overshoot: a curved extreme that lands on a metric line is pushed past it.
//! - Join thinning: a stroke narrows around every corner and every place where it meets
//!   another stroke, so joins do not clot (fill in with a dark blot of ink).
//! - Flush joins: an arm that runs along a stroke's cut end lies with its
//!   outer edge on that cut, whatever either pen is, so the corner has no step
//!   and the end does not poke through.

use kurbo::{
    Affine, BezPath, ParamCurve, ParamCurveArclen, ParamCurveDeriv, ParamCurveNearest, PathEl,
    PathSeg, Point, Rect, Shape, Vec2,
};

use super::NARROWEST;
use crate::model::{Pen, Stroke, Terminal, WidthProfile};

/// Corners that turn by more than this (in degrees) are drawn thinner on their inner side.
/// Ink clots inside the apex of a V and the joints of N and Z, but not at a right angle.
pub(super) const CORNER_DEGREES: f64 = 100.0;
/// Where strokes meet at an angle inside this range (in degrees), ink clots, so the strokes
/// thin there: the diagonals of K, x and k. Strokes that meet at a right angle (the arms of
/// E, the crossbar of t) or merge along a tangent (the flag of б leaving its bowl) do not.
const MEETING_DEGREES: std::ops::Range<f64> = 15.0..75.0;
/// Sample points per segment when looking for crossings.
const SAMPLES: usize = 24;

/// How far from parallel (as the sine of the angle) an arm may lie to a
/// cut end and still be kept flush with it: about 10 degrees.
const FLUSH_PARALLEL: f64 = 0.17;

/// Move straight arms so that their outer edge lies on the level cut ends that land on them
/// at a metric line. Examples are the foot of L on the baseline, and at the cap height the
/// top arm of E and the bar that a stem stops in. The cut end is where the designer put it
/// and where the line is. So the arm is the one that moves: where its edge falls depends on
/// the pen that draws it. Two kinds of end are left alone:
/// - an end that stops in the middle of the arm's thickness (the E's middle arm);
/// - an end off every metric line (the bowl of e diving into its bar). Where that end stops
///   is the designer's choice, and the review reports it when it pokes through.
///
/// `strokes` carry their resolved terminals; only butt and flat ends are cut ends. `lines`
/// are the metric lines that the glyph is drawn to (a small capital's own height among
/// them). `skeletons` are the strokes' skeletons as drawn (slanted, before any extension),
/// and this function moves them in place.
pub fn flush_joins(skeletons: &mut [BezPath], strokes: &[Stroke], pens: &[Pen], lines: &[f64]) {
    // (arm, segment index) -> the shifts requested for that segment.
    let mut asked: Vec<((usize, usize), Vec2)> = Vec::new();
    for (b, stroke) in strokes.iter().enumerate() {
        if is_closed(&skeletons[b]) {
            continue;
        }
        for (at_start, terminal) in [(true, stroke.start), (false, stroke.end)] {
            let Some((tip, inward)) = super::sweep::inward_at(&skeletons[b], at_start) else {
                continue;
            };
            // The cut's normal, pointing out of the stroke.
            let out = match terminal {
                Some(Terminal::Butt) | None => -inward,
                Some(Terminal::Flat { angle_deg }) => {
                    super::sweep::cut_normal(inward, angle_deg, &pens[b]).map_or(-inward, |n| -n)
                }
                _ => continue,
            };
            let on_line = lines.iter().any(|l| (tip.y - l).abs() <= 1.0);
            if out.y.abs() < 0.99 || !on_line {
                continue;
            }
            let reach_along = pens[b].width / 2.0 + 1.0;
            for (a, arm) in skeletons.iter().enumerate() {
                if a == b
                    || is_closed(arm)
                    || arm
                        .elements()
                        .iter()
                        .skip(1)
                        .any(|e| matches!(e, PathEl::MoveTo(_)))
                {
                    continue;
                }
                let segs: Vec<PathSeg> = arm.segments().collect();
                let n = segs.len() as f64;
                for (k, seg) in segs.iter().enumerate() {
                    let PathSeg::Line(line) = seg else {
                        continue;
                    };
                    let run = line.p1 - line.p0;
                    let length = run.hypot();
                    if length < 1e-6 {
                        continue;
                    }
                    let dir = run / length;
                    if dir.dot(out).abs() > FLUSH_PARALLEL {
                        continue;
                    }
                    let along = (tip - line.p0).dot(dir);
                    if !(-reach_along..=length + reach_along).contains(&along) {
                        continue;
                    }
                    let normal = Vec2::new(-dir.y, dir.x);
                    let t = (k as f64 + (along / length).clamp(0.0, 1.0)) / n;
                    let width = pens[a].width * super::sweep::width_at(&strokes[a].width, t);
                    let half = super::sweep::half_extent(&pens[a], width, normal)
                        / normal.dot(out).abs().max(1e-6);
                    // How far the arm's centre line lies back from the cut, into the
                    // stroke. Within the inner half of the arm's thickness, the end stops
                    // inside the arm. Beyond a pen width, it is a different kind of meeting.
                    // Between the two, the arm was placed to lie along the cut, and it moves
                    // until its edge lies on the cut.
                    let back = (tip - line.p0).dot(out);
                    let near = pens[b].width.max(2.0 * half);
                    if !(half / 2.0..=near).contains(&back) {
                        continue;
                    }
                    let shift = back - half;
                    if shift.abs() < 1e-6 {
                        continue;
                    }
                    asked.push(((a, k), out * shift));
                }
            }
        }
    }
    asked.sort_by_key(|(key, _)| *key);
    let mut i = 0;
    while i < asked.len() {
        let key = asked[i].0;
        let group: Vec<Vec2> = asked[i..]
            .iter()
            .take_while(|(k, _)| *k == key)
            .map(|(_, v)| *v)
            .collect();
        i += group.len();
        let shift = group.iter().fold(Vec2::ZERO, |acc, v| acc + *v) / group.len() as f64;
        skeletons[key.0] = shift_segment(&skeletons[key.0], key.1, shift);
    }
}

fn is_closed(path: &BezPath) -> bool {
    matches!(path.elements().last(), Some(PathEl::ClosePath))
        || path
            .segments()
            .next()
            .zip(path.segments().last())
            .is_some_and(|(a, b)| a.start().distance(b.end()) < 1e-6)
}

/// Move segment `k` of a single open subpath by `shift`, both its ends, and
/// the neighbouring control points with them so the curves either side keep
/// their tangents where they meet it.
fn shift_segment(path: &BezPath, k: usize, shift: Vec2) -> BezPath {
    let mut els: Vec<PathEl> = path.elements().to_vec();
    // Element k holds the segment's start point, element k + 1 its end.
    for index in [k, k + 1] {
        let Some(el) = els.get_mut(index) else {
            continue;
        };
        *el = match *el {
            PathEl::MoveTo(p) => PathEl::MoveTo(p + shift),
            PathEl::LineTo(p) => PathEl::LineTo(p + shift),
            PathEl::QuadTo(c, p) if index == k => PathEl::QuadTo(c + shift, p + shift),
            PathEl::CurveTo(c1, c2, p) if index == k => PathEl::CurveTo(c1, c2 + shift, p + shift),
            other => other,
        };
    }
    if let Some(el) = els.get_mut(k + 2) {
        *el = match *el {
            PathEl::QuadTo(c, p) => PathEl::QuadTo(c + shift, p),
            PathEl::CurveTo(c1, c2, p) => PathEl::CurveTo(c1 + shift, c2, p),
            other => other,
        };
    }
    BezPath::from_vec(els)
}

/// Where a skeleton turns a corner sharp enough for ink to clot (as global t, in the form
/// that [`join_positions`] returns).
pub fn corner_positions(skeleton: &BezPath) -> Vec<f64> {
    let segs: Vec<PathSeg> = skeleton.segments().collect();
    let n = segs.len() as f64;
    (1..segs.len())
        .filter(|&i| {
            let out = tangent(&segs[i - 1], 1.0);
            let inn = tangent(&segs[i], 0.0);
            angle_between(out, inn).is_some_and(|angle| angle > CORNER_DEGREES.to_radians())
        })
        .map(|i| i as f64 / n)
        .collect()
}

/// Where along a skeleton (global t in 0..1, `(segment + local) / segments`)
/// it meets `others` or turns a corner.
///
/// `reach` is how far from a stroke's end (in font units, about a pen width)
/// a meeting still counts as being at that end.
pub fn join_positions(skeleton: &BezPath, others: &[BezPath], reach: f64) -> Vec<f64> {
    let segs: Vec<PathSeg> = skeleton.segments().collect();
    if segs.is_empty() {
        return Vec::new();
    }
    let mut found: Vec<f64> = corner_positions(skeleton);

    // Crossings and touches with other skeletons, and with itself away from
    // the neighbouring edges (and, on a closed path, away from the seam).
    let own = sample(&segs);
    let closed = own
        .first()
        .zip(own.last())
        .is_some_and(|(a, b)| a.0.distance(b.0) < 1e-6);
    let edges = own.len().saturating_sub(1);
    let mut targets: Vec<Vec<(Point, f64)>> = others
        .iter()
        .map(|o| sample(&o.segments().collect::<Vec<_>>()))
        .collect();
    targets.push(own.clone());
    let self_index = targets.len() - 1;
    // How far along each target every sample lies, in units. A stroke's end zone is measured
    // along the stroke, not in its parameter. A skeleton pushed past a flat cut (see
    // `sweep::extend_for_flats`) has one more segment there, a whole segment of the parameter
    // although it is short. So in the parameter, the place where the stroke was drawn to end
    // lay a whole segment from its end, and a meeting there counted as the middle of the
    // stroke. The stroke running into it thinned, and two cut strokes meeting at an apex
    // pinched.
    let arcs: Vec<Vec<f64>> = targets.iter().map(|t| arc_lengths(t)).collect();
    // The end zone as a fraction of the parameter range, measured as before. A short stroke
    // (a serif's slab) counts as ending wherever a stroke lands on it, and this keeps it so.
    let end_fractions: Vec<f64> = others
        .iter()
        .chain(std::iter::once(skeleton))
        .map(|o| end_fraction(o, reach))
        .collect();
    let closed_targets: Vec<bool> = others
        .iter()
        .map(is_closed)
        .chain(std::iter::once(is_closed(skeleton)))
        .collect();
    for (which, target) in targets.iter().enumerate() {
        for (i, a) in own.windows(2).enumerate() {
            for (j, b) in target.windows(2).enumerate() {
                if which == self_index {
                    let neighbours = j + 2 >= i && i + 2 >= j;
                    let across_seam =
                        closed && ((i + 2 >= edges && j <= 1) || (j + 2 >= edges && i <= 1));
                    if neighbours || across_seam {
                        continue;
                    }
                }
                if let Some((u, v)) = segments_meet(a[0].0, a[1].0, b[0].0, b[1].0) {
                    let oblique = angle_between(a[1].0 - a[0].0, b[1].0 - b[0].0)
                        .map(|angle| angle.to_degrees())
                        .map(|angle| angle.min(180.0 - angle))
                        .is_some_and(|angle| MEETING_DEGREES.contains(&angle));
                    if !oblique {
                        continue;
                    }
                    let here = a[0].1 + (a[1].1 - a[0].1) * u;
                    let there_t = b[0].1 + (b[1].1 - b[0].1) * v;
                    let arc = &arcs[which];
                    let there = arc[j] + (arc[j + 1] - arc[j]) * v;
                    // Only the stroke that runs into the meeting thins: the arm
                    // of an E narrows where it lands on the stem, the stem
                    // keeps a straight edge. Where the other stroke ends too
                    // (an L built from two strokes, the two legs of a flat-
                    // topped д) neither thins, so outer corners stay crisp.
                    // Crossings thin both.
                    let other_ends = which != self_index
                        && !closed_targets[which]
                        && (is_end(there, arc.last().copied().unwrap_or(0.0), reach)
                            || in_end_zone(there_t, end_fractions[which]));
                    if other_ends {
                        continue;
                    }
                    found.push(here);
                }
            }
        }
    }
    found.sort_by(|a, b| a.total_cmp(b));
    found.dedup_by(|a, b| (*a - *b).abs() < 1e-3);
    found
}

/// Whether the place `t` (global t) of `skeleton` lies within `reach` of one
/// of its ends, measured along the stroke: a meeting there is the stroke
/// arriving on another, not crossing it.
pub fn at_an_end(skeleton: &BezPath, t: f64, reach: f64) -> bool {
    let samples = sample(&skeleton.segments().collect::<Vec<_>>());
    if samples.len() < 2 || is_closed(skeleton) {
        return false;
    }
    let arcs = arc_lengths(&samples);
    let total = arcs.last().copied().unwrap_or(0.0);
    let Some(k) = (0..samples.len()).min_by(|&a, &b| {
        (samples[a].1 - t)
            .abs()
            .total_cmp(&(samples[b].1 - t).abs())
    }) else {
        return false;
    };
    is_end(arcs[k], total, reach)
}

/// A stroke closes a wedge with another where they meet at less than this
/// angle. Ink clots inside such a wedge; a wider one stays open.
const WEDGE_DEGREES: f64 = 95.0;

/// Which sides of the stroke close a wedge with another stroke at each of
/// its `meetings` (global t): `(t, left, right)`, left and right as seen
/// along the stroke. A side is closed where a ray of the stroke away from
/// the meeting and a ray of the other stroke away from it make less than
/// [`WEDGE_DEGREES`]. A stroke that starts on another (the stem of Y under
/// its arms, the leg of R under the bowl) has one ray, and the wedge lies on
/// the side that the other stroke leaves towards. A meeting where no wedge
/// closes is left out: Y's stem meets its arms at about 147°, and thinned
/// there it showed a neck.
pub fn meeting_sides(
    skeleton: &BezPath,
    others: &[BezPath],
    meetings: &[f64],
    reach: f64,
) -> Vec<(f64, bool, bool)> {
    let own = sample(&skeleton.segments().collect::<Vec<_>>());
    if own.len() < 2 {
        return Vec::new();
    }
    let targets: Vec<Vec<(Point, f64)>> = others
        .iter()
        .map(|o| sample(&o.segments().collect::<Vec<_>>()))
        .collect();
    // The rays from `p` along `path`: towards the samples about half a pen
    // either side of the sample nearest to `p`, when there are any.
    let rays = |path: &[(Point, f64)], p: Point| -> Vec<Vec2> {
        let Some((at, _)) = path
            .iter()
            .enumerate()
            .map(|(k, (q, _))| (k, q.distance(p)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
        else {
            return Vec::new();
        };
        let away = |step: isize| -> Option<Vec2> {
            let mut k = at as isize;
            loop {
                k += step;
                let (q, _) = path.get(usize::try_from(k).ok()?)?;
                let d = *q - p;
                if d.hypot() >= reach * 0.5 {
                    return Some(d / d.hypot());
                }
            }
        };
        [away(-1), away(1)].into_iter().flatten().collect()
    };
    meetings
        .iter()
        .filter_map(|&t| {
            let (p, _) = own
                .iter()
                .min_by(|a, b| (a.1 - t).abs().total_cmp(&(b.1 - t).abs()))?;
            let mine = rays(&own, *p);
            let ahead = own
                .iter()
                .find(|(_, u)| *u > t + 1e-6)
                .map(|(q, _)| *q - *p);
            let behind = own
                .iter()
                .rev()
                .find(|(_, u)| *u < t - 1e-6)
                .map(|(q, _)| *p - *q);
            let tangent = ahead.or(behind)?;
            let (mut left, mut right) = (false, false);
            for target in &targets {
                let near = target.iter().any(|(q, _)| q.distance(*p) <= reach);
                if !near {
                    continue;
                }
                for o in rays(target, *p) {
                    let closes = mine
                        .iter()
                        .any(|m| m.dot(o).clamp(-1.0, 1.0).acos().to_degrees() < WEDGE_DEGREES);
                    if closes {
                        if tangent.cross(o) > 0.0 {
                            left = true;
                        } else {
                            right = true;
                        }
                    }
                }
            }
            (left || right).then_some((t, left, right))
        })
        .collect()
}

/// The width profile that thins the stroke by `amount` around `positions`,
/// over a window of `window` font units each side, on top of `base`.
/// Positions and keys are global t values (`(segment + local) / segments`),
/// which is not arc length: the window is measured in units along the path
/// and mapped back, so short segments (flat-cut extensions) do not stretch it.
pub fn thinned_profile(
    skeleton: &BezPath,
    base: &WidthProfile,
    positions: &[f64],
    amount: f64,
    window: f64,
) -> Option<WidthProfile> {
    if positions.is_empty() || amount <= 0.0 {
        return None;
    }
    let segs: Vec<PathSeg> = skeleton.segments().collect();
    let lengths: Vec<f64> = segs.iter().map(|s| s.arclen(0.1)).collect();
    let total: f64 = lengths.iter().sum();
    if total <= 0.0 {
        return None;
    }
    let n = segs.len() as f64;
    // Arc length at global t, taking local t as an arc fraction of its segment.
    let arc_at = |t: f64| -> f64 {
        let scaled = (t.clamp(0.0, 1.0) * n).min(n - 1e-9);
        let index = scaled.floor() as usize;
        let local = scaled - index as f64;
        lengths[..index].iter().sum::<f64>() + local * lengths[index]
    };
    let at: Vec<f64> = positions.iter().map(|p| arc_at(*p)).collect();
    let samples = ((total / 6.0).ceil() as usize).clamp(32, 400);
    let base_widths = super::sweep::Widths::of(base);
    let keys = (0..=samples)
        .map(|i| {
            let t = i as f64 / samples as f64;
            let here = arc_at(t);
            let dip = at
                .iter()
                .map(|p| 1.0 - (here - p).abs() / window)
                .fold(0.0_f64, f64::max)
                .clamp(0.0, 1.0);
            // A smooth bump: ease the dip so it has no corners of its own.
            let eased = dip * dip * (3.0 - 2.0 * dip);
            (t, base_widths.at(t) * (1.0 - amount * eased))
        })
        .collect();
    Some(WidthProfile::Keyframes { keys })
}

/// The least white between two strokes in a row of like marks, as a fraction of the pen
/// width. The letters that the owner accepted keep this much between two parts. (The review
/// reports white under 35% as a crack.)
const ROW_CLEAR: f64 = 0.5;

/// Spread a row of like strokes apart about their middle where `pens` would close the white
/// between them. In such a row, every stroke of the glyph is the same drawing, moved, and
/// clear of the others: the two dots of a dieresis, the two strokes of `"` or `˝`, the
/// commas of `“`. A heavier pen draws each stroke heavier and this function sets them
/// further apart, so the white between them stays at least [`ROW_CLEAR`] of the pen width
/// instead of closing into a crack. A glyph with any other strokes is left as drawn.
pub fn spread_like_strokes(skeletons: &mut [BezPath], strokes: &[Stroke], pens: &[Pen]) {
    open_small_rings(skeletons, pens);
    let n = skeletons.len();
    if n < 2 || strokes.len() != n || pens.len() != n {
        return;
    }
    let first = &skeletons[0];
    let alike = |s: &Stroke| {
        s.role == strokes[0].role
            && s.start == strokes[0].start
            && s.end == strokes[0].end
            && s.width == strokes[0].width
    };
    if !strokes.iter().all(alike) || pens.iter().any(|p| p.width != pens[0].width) {
        return;
    }
    // Each stroke must be the first stroke moved by an offset; otherwise there is no row.
    let start = |p: &BezPath| p.elements().first().and_then(|e| e.end_point());
    let Some(origin) = start(first) else {
        return;
    };
    let mut offsets = Vec::with_capacity(n);
    for path in skeletons.iter() {
        let Some(at) = start(path) else {
            return;
        };
        let d = at - origin;
        if path.elements().len() != first.elements().len()
            || path
                .elements()
                .iter()
                .zip(first.elements())
                .any(|(a, b)| !same_moved(a, b, d))
        {
            return;
        }
        offsets.push(d);
    }
    let pen = pens[0].width;
    let points = |p: &BezPath| -> Vec<Point> {
        let mut out = Vec::new();
        kurbo::flatten(p.elements().iter().copied(), 0.5, |el| {
            if let PathEl::MoveTo(q) | PathEl::LineTo(q) = el {
                out.push(q);
            }
        });
        out
    };
    // The least distance between two skeletons. The white between them is that minus a pen.
    let mut nearest = f64::INFINITY;
    for i in 0..n {
        for j in (i + 1)..n {
            let (a, b) = (points(&skeletons[i]), points(&skeletons[j]));
            for p in &a {
                for q in &b {
                    nearest = nearest.min(p.distance(*q));
                }
            }
        }
    }
    let want = pen * (1.0 + ROW_CLEAR);
    // Skeletons that touch are one shape, not a row; a row already clear
    // keeps its drawing.
    if !nearest.is_finite() || nearest < pen * 0.25 || nearest >= want {
        return;
    }
    // The row opens by the white that it lacks, as a share of the pitch
    // between two strokes of it. For a dot, the gap between two skeletons is
    // the pitch, and the row scales by `want / nearest`. For a wide stroke
    // the gap is a small part of the pitch: two carets 390 apart with their
    // feet 30 apart lack 87 units, not 3.9 times their pitch. Scaled by the
    // gap alone, each caret was thrown 565 units outward (`^^`, 2026-11-24).
    let mut pitch = f64::INFINITY;
    for i in 0..n {
        for j in (i + 1)..n {
            pitch = pitch.min((offsets[i] - offsets[j]).hypot());
        }
    }
    if !pitch.is_finite() || pitch < 1e-9 {
        return;
    }
    let k = 1.0 + (want - nearest) / pitch.max(nearest);
    let middle = offsets.iter().fold(Vec2::ZERO, |m, d| m + *d) / n as f64;
    for (path, d) in skeletons.iter_mut().zip(&offsets) {
        let by = (*d - middle) * (k - 1.0);
        *path = Affine::translate(by) * path.clone();
    }
}

/// A ring whose counter is under this fraction of the pen width closes into a sliver.
const RING_CLOSED: f64 = 0.35;
/// The counter that a ring too small for its pen is opened to, as a fraction of the pen width.
const RING_OPEN: f64 = 0.4;

/// Draw a small closed stroke (the ring of `å`, a degree sign) larger about its middle where
/// `pens` would close its counter into a sliver. A heavier pen then draws the ring wider
/// instead of filling it in.
fn open_small_rings(skeletons: &mut [BezPath], pens: &[Pen]) {
    for (path, pen) in skeletons.iter_mut().zip(pens) {
        if !is_closed(path) {
            continue;
        }
        let b = path.bounding_box();
        let across = b.width().min(b.height());
        let pen = pen.width;
        if across <= 0.0 || across - pen >= RING_CLOSED * pen {
            continue;
        }
        let k = pen * (1.0 + RING_OPEN) / across;
        let c = b.center().to_vec2();
        *path = Affine::translate(c) * Affine::scale(k) * Affine::translate(-c) * path.clone();
    }
}

/// Whether path element `a` is `b` moved by `d`.
fn same_moved(a: &PathEl, b: &PathEl, d: Vec2) -> bool {
    let near = |p: Point, q: Point| (p - (q + d)).hypot() < 1e-6;
    match (a, b) {
        (PathEl::MoveTo(p), PathEl::MoveTo(q)) | (PathEl::LineTo(p), PathEl::LineTo(q)) => {
            near(*p, *q)
        }
        (PathEl::QuadTo(p1, p2), PathEl::QuadTo(q1, q2)) => near(*p1, *q1) && near(*p2, *q2),
        (PathEl::CurveTo(p1, p2, p3), PathEl::CurveTo(q1, q2, q3)) => {
            near(*p1, *q1) && near(*p2, *q2) && near(*p3, *q3)
        }
        (PathEl::ClosePath, PathEl::ClosePath) => true,
        _ => false,
    }
}

/// Two strokes run on into each other where their directions differ by at most this angle
/// (in degrees), either way: one stroke carries the other on.
const CARRIED_DEGREES: f64 = 30.0;

/// The points where stroke `i` of `skeletons` and another stroke carry one another on. That
/// happens where an end of one lies at an end of the other (within `within` units) and both
/// run along the same line there, as a joined letter's entry runs into its bowl. A stroke
/// that leaves another along its middle (the arch of n out of its stem), or lands across it,
/// makes a junction instead. The other stroke covers the ink of a junction.
pub fn carried_on(i: usize, skeletons: &[BezPath], within: f64) -> Vec<Point> {
    let ends = |path: &BezPath| -> Vec<(Point, Vec2)> {
        let segs: Vec<PathSeg> = path.segments().collect();
        match (segs.first(), segs.last()) {
            (Some(first), Some(last)) => vec![
                (first.start(), tangent(first, 0.0)),
                (last.end(), tangent(last, 1.0)),
            ],
            _ => Vec::new(),
        }
    };
    let Some(own) = skeletons.get(i).map(ends) else {
        return Vec::new();
    };
    let parallel = |a: Vec2, b: Vec2| {
        angle_between(a, b).is_some_and(|angle| {
            let angle = angle.to_degrees();
            angle.min(180.0 - angle) <= CARRIED_DEGREES
        })
    };
    let mut out = Vec::new();
    for (j, other) in skeletons.iter().enumerate() {
        if j == i {
            continue;
        }
        for (there, theirs) in ends(other) {
            for (here, mine) in &own {
                if here.distance(there) <= within && parallel(*mine, theirs) {
                    out.push(*here);
                }
            }
        }
    }
    out
}

/// How far from square (as the sine of the angle) an end may land on a
/// stroke and still count as landing across it: strokes meeting closer to
/// parallel run on into one another (the arch of n into its stem).
const LANDS_ACROSS: f64 = 0.7;

/// Whether the end at `at_start` of stroke `i` lands inside another stroke. It does when it
/// lies on that stroke's centre line, across it, and at least the landing pen's half width
/// from its ends. The stroke that such an end lands in covers it, so its cap is never seen.
/// A cap drawn there pokes out of the far side whenever the crossed stroke is thinner than
/// the landing one. An ellipse pen draws its bars thinner than its stems, so a tail set on a
/// bar from below would show a bump above it.
pub fn lands_in(i: usize, at_start: bool, skeletons: &[BezPath], own_half: f64) -> bool {
    let Some((tip, inward)) = super::sweep::inward_at(&skeletons[i], at_start) else {
        return false;
    };
    skeletons.iter().enumerate().any(|(j, other)| {
        if j == i {
            return false;
        }
        let segs: Vec<PathSeg> = other.segments().collect();
        let (Some(first), Some(last)) = (segs.first(), segs.last()) else {
            return false;
        };
        let clear = |p: Point| p.distance(tip) >= own_half;
        if !is_closed(other) && !(clear(first.start()) && clear(last.end())) {
            return false;
        }
        segs.iter().any(|seg| {
            let near = seg.nearest(tip, 1e-3);
            if near.distance_sq > ON_CENTRE * ON_CENTRE {
                return false;
            }
            let along = tangent(seg, near.t);
            let length = along.hypot();
            length > 1e-9 && inward.cross(along / length).abs() >= LANDS_ACROSS
        })
    })
}

/// How far from a stroke's centre line an end may lie and still be on it.
const ON_CENTRE: f64 = 0.5;

/// The least cosine of the turn between two strokes, under which the second still goes on
/// from the end of the first: a turn of 60 degrees. A sharper turn is a corner (the foot of
/// L) or an apex.
const GOES_ON: f64 = 0.5;

/// Whether another stroke goes on past a line from the end at `at_start` of stroke `i`,
/// which stops on that line. It does when an end of the other stroke lies on this end
/// (within [`ON_CENTRE`]), the other stroke leaves it within 60 degrees of the way that this
/// one arrives, and it leaves the line as steeply as a stem does. The leg of қ arrives on
/// the baseline, and the descender goes on under it. `open` tells which ends
/// (start, end) of each stroke take the style's end.
pub fn goes_on_past(
    i: usize,
    at_start: bool,
    skeletons: &[BezPath],
    open: &[(bool, bool)],
) -> bool {
    let Some((tip, inward)) = super::sweep::inward_at(&skeletons[i], at_start) else {
        return false;
    };
    skeletons.iter().enumerate().any(|(j, other)| {
        j != i
            && [true, false].into_iter().any(|other_at_start| {
                let is_open = if other_at_start { open[j].0 } else { open[j].1 };
                is_open
                    && super::sweep::inward_at(other, other_at_start).is_some_and(|(there, on)| {
                        there.distance(tip) <= ON_CENTRE
                            && on.dot(-inward) >= GOES_ON
                            && on.y.abs() * 2.0 >= on.x.abs()
                            && on.y * inward.y < 0.0
                    })
            })
    })
}

/// Push curved extremes that sit on a metric line out by that line's
/// overshoot (see [`StrokeRules::overshoot_at`]). `lines` are the glyph's lines with their
/// overshoots, a small capital's own height among them.
/// `bodies` are the swept pieces of one stroke. `skeleton` shows which extremes are curves
/// (these may overshoot) and which are flat ends (these are left alone).
/// `held` are the points where another stroke carries this one on (a joined letter's entry
/// running into its bowl). The band that they lie in (with `margin` of ink either side)
/// stays put, and only the bowl outside that band stretches to its overshoot, so the two
/// strokes still meet edge to edge.
pub fn overshoot(
    bodies: &mut [BezPath],
    skeleton: &BezPath,
    lines: &[(f64, f64)],
    rules: &crate::model::StrokeRules,
    held: &[Point],
    margin: f64,
) {
    let most = rules.overshoot_most();
    if most <= 0.0 || bodies.is_empty() {
        return;
    }
    let (curve_top, curve_bottom, flat_top, flat_bottom) = skeleton_extremes(skeleton);
    // Only a round extreme overshoots. Where a straight run reaches the same
    // line (the bowl of b or D meeting its stem along the baseline) the
    // extreme is flat, and pushing it would make a lip past the stem.
    let eligible_top = curve_top.is_some_and(|c| flat_top.is_none_or(|f| c > f + 0.5));
    let eligible_bottom = curve_bottom.is_some_and(|c| flat_bottom.is_none_or(|f| c < f - 0.5));
    let bbox = bodies
        .iter()
        .map(|b| b.bounding_box())
        .reduce(|a, b| a.union(b))
        .unwrap_or_default();
    let tolerance = most + 2.0;
    // The nearest line within reach, and how far its zone overshoots.
    let near = |y: f64| {
        lines
            .iter()
            .copied()
            .filter(|(l, _)| (y - l).abs() <= tolerance)
            .min_by(|a, b| (y - a.0).abs().total_cmp(&(y - b.0).abs()))
    };
    let new_top = if eligible_top {
        near(bbox.y1).filter(|(_, o)| *o > 0.0).map(|(l, o)| l + o)
    } else {
        None
    };
    let new_bottom = if eligible_bottom {
        near(bbox.y0).filter(|(_, o)| *o > 0.0).map(|(l, o)| l - o)
    } else {
        None
    };
    if new_top.is_none() && new_bottom.is_none() {
        return;
    }
    let (y0, y1) = (bbox.y0, bbox.y1);
    let (target0, target1) = (new_bottom.unwrap_or(y0), new_top.unwrap_or(y1));
    if (y1 - y0).abs() < 1e-6 {
        return;
    }
    let scale = (target1 - target0) / (y1 - y0);
    let map = Affine::new([1.0, 0.0, 0.0, scale, 0.0, target0 - y0 * scale]);
    if held.is_empty() {
        for body in bodies.iter_mut() {
            *body = map * body.clone();
        }
        return;
    }
    // Held: the band between the held points stays where it is, and only
    // what lies above it (below it) stretches up (down) to the overshoot,
    // so the strokes carried on still meet the bowl edge to edge.
    // The band includes the pen's ink around each held point: `margin` either side.
    let lo = (held.iter().map(|p| p.y).fold(f64::INFINITY, f64::min) - margin).max(y0);
    let hi = (held.iter().map(|p| p.y).fold(f64::NEG_INFINITY, f64::max) + margin).min(y1);
    let stretch = |y: f64| -> f64 {
        if y > hi && y1 - hi > 1e-6 {
            hi + (y - hi) * (target1 - hi) / (y1 - hi)
        } else if y < lo && lo - y0 > 1e-6 {
            lo - (lo - y) * (lo - target0) / (lo - y0)
        } else {
            y
        }
    };
    let moved = |p: Point| Point::new(p.x, stretch(p.y));
    for body in bodies.iter_mut() {
        let elements: Vec<PathEl> = body
            .elements()
            .iter()
            .map(|el| match *el {
                PathEl::MoveTo(p) => PathEl::MoveTo(moved(p)),
                PathEl::LineTo(p) => PathEl::LineTo(moved(p)),
                PathEl::QuadTo(a, p) => PathEl::QuadTo(moved(a), moved(p)),
                PathEl::CurveTo(a, b, p) => PathEl::CurveTo(moved(a), moved(b), moved(p)),
                PathEl::ClosePath => PathEl::ClosePath,
            })
            .collect();
        *body = BezPath::from_vec(elements);
    }
}

/// Highest and lowest points reached by curve segments and by line segments.
fn skeleton_extremes(skeleton: &BezPath) -> (Option<f64>, Option<f64>, Option<f64>, Option<f64>) {
    let (mut curve_top, mut curve_bottom, mut flat_top, mut flat_bottom) =
        (None::<f64>, None::<f64>, None::<f64>, None::<f64>);
    let fold = |slot: &mut Option<f64>, v: f64, higher: bool| {
        *slot = Some(match *slot {
            Some(cur) if higher => cur.max(v),
            Some(cur) => cur.min(v),
            None => v,
        });
    };
    for seg in skeleton.segments() {
        let b: Rect = seg.bounding_box();
        match seg {
            PathSeg::Line(_) => {
                fold(&mut flat_top, b.y1, true);
                fold(&mut flat_bottom, b.y0, false);
            }
            PathSeg::Quad(_) | PathSeg::Cubic(_) => {
                fold(&mut curve_top, b.y1, true);
                fold(&mut curve_bottom, b.y0, false);
            }
        }
    }
    (curve_top, curve_bottom, flat_top, flat_bottom)
}

fn tangent(seg: &PathSeg, t: f64) -> kurbo::Vec2 {
    match seg {
        PathSeg::Line(l) => l.deriv().eval(t).to_vec2(),
        PathSeg::Quad(q) => q.deriv().eval(t).to_vec2(),
        PathSeg::Cubic(c) => c.deriv().eval(t).to_vec2(),
    }
}

fn angle_between(a: kurbo::Vec2, b: kurbo::Vec2) -> Option<f64> {
    let (la, lb) = (a.hypot(), b.hypot());
    if la < 1e-9 || lb < 1e-9 {
        return None;
    }
    Some((a.dot(b) / (la * lb)).clamp(-1.0, 1.0).acos())
}

/// Points along the path with their global t.
fn sample(segs: &[PathSeg]) -> Vec<(Point, f64)> {
    let n = segs.len() as f64;
    let mut out = Vec::with_capacity(segs.len() * SAMPLES + 1);
    for (i, seg) in segs.iter().enumerate() {
        for k in 0..SAMPLES {
            let local = k as f64 / SAMPLES as f64;
            out.push((seg.eval(local), (i as f64 + local) / n));
        }
    }
    if let Some(last) = segs.last() {
        out.push((last.end(), 1.0));
    }
    out
}

/// How far along the sampled path each sample lies, in units, the first
/// at 0.
fn arc_lengths(samples: &[(Point, f64)]) -> Vec<f64> {
    let mut run = 0.0;
    let mut out = Vec::with_capacity(samples.len());
    for (k, (p, _)) in samples.iter().enumerate() {
        if k > 0 {
            run += p.distance(samples[k - 1].0);
        }
        out.push(run);
    }
    out
}

/// The fraction of a skeleton's parameter range that lies within `reach`
/// of either end. Closed paths have no ends.
fn end_fraction(path: &BezPath, reach: f64) -> f64 {
    let segs: Vec<PathSeg> = path.segments().collect();
    if is_closed(path) {
        return 0.0;
    }
    let total: f64 = segs.iter().map(|s| s.arclen(0.1)).sum();
    if total <= 0.0 {
        return 0.0;
    }
    (reach / total).clamp(0.0, 0.5)
}

/// Whether a position along a skeleton (global t) lies within its end zone.
fn in_end_zone(t: f64, end_fraction: f64) -> bool {
    end_fraction > 0.0 && !(end_fraction..=1.0 - end_fraction).contains(&t)
}

/// Whether a place `along` units down a stroke `total` units long lies
/// within `reach` of either of its ends.
fn is_end(along: f64, total: f64, reach: f64) -> bool {
    total > 0.0 && (along <= reach || total - along <= reach)
}

/// Where two straight pieces meet, as fractions along each: `(t on a, u on b)`.
fn segments_meet(a0: Point, a1: Point, b0: Point, b1: Point) -> Option<(f64, f64)> {
    let r = a1 - a0;
    let s = b1 - b0;
    let denom = r.cross(s);
    let qp = b0 - a0;
    const EPS: f64 = 1e-9;
    if denom.abs() < EPS {
        return None;
    }
    let t = qp.cross(s) / denom;
    let u = qp.cross(r) / denom;
    let tol = 1e-6;
    ((-tol..=1.0 + tol).contains(&t) && (-tol..=1.0 + tol).contains(&u))
        .then_some((t.clamp(0.0, 1.0), u.clamp(0.0, 1.0)))
}

/// How much white a Han end keeps from a stroke that it heads toward, and how little white
/// makes it a near miss that joins. Both are fractions of the end's own pen width.
const END_CLEAR: f64 = 0.4;
const END_JOINS: f64 = 0.2;

/// Adjust each Han end (`han`, per stroke, at its start and its end) that heads toward
/// another stroke and stops just short of it. Skeletons drawn for one pen meet exactly at
/// that pen. With a lighter pen, an end that touched now stops a hair short (a crack). With
/// round ends, a cap reaches half a pen past the skeleton into the white.
/// - An end whose ink stops within [`END_JOINS`] of its pen is extended to meet the stroke.
/// - A round end within [`END_CLEAR`] is drawn back until that much stays white.
///
/// An end in open air, or one whose ink already reaches the stroke, is left as drawn.
pub fn settle_near_ends(
    skeletons: &mut [BezPath],
    han: &[(bool, bool)],
    round: &[(bool, bool)],
    pens: &[Pen],
) {
    let originals = skeletons.to_vec();
    for (i, skeleton) in skeletons.iter_mut().enumerate() {
        let (Some(&(han_start, han_end)), Some(&(round_start, round_end)), Some(pen)) =
            (han.get(i), round.get(i), pens.get(i))
        else {
            continue;
        };
        for (at_start, is_han, is_round) in
            [(true, han_start, round_start), (false, han_end, round_end)]
        {
            if !is_han {
                continue;
            }
            let Some((tip, inward)) = super::sweep::inward_at(&originals[i], at_start) else {
                continue;
            };
            let outward = -inward;
            let reach = if is_round { pen.width / 2.0 } else { 0.0 };
            let mut nearest: Option<(f64, f64)> = None;
            for (j, other) in originals.iter().enumerate() {
                if j == i {
                    continue;
                }
                let Some((distance, at)) = other
                    .segments()
                    .map(|seg| {
                        let near = seg.nearest(tip, 1e-3);
                        (near.distance_sq.sqrt(), seg.eval(near.t))
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0))
                else {
                    continue;
                };
                if distance < 1e-9 {
                    continue;
                }
                let other_half = pens.get(j).map_or(pen.width / 2.0, |p| p.width / 2.0);
                // Only a stroke the end heads toward (within 30°).
                let ahead = (at - tip).dot(outward) / distance;
                if ahead < 0.85 {
                    continue;
                }
                // The white between this end's ink and the other's.
                let left = distance - other_half - reach;
                if left > 0.0 && nearest.is_none_or(|(l, _)| left < l) {
                    nearest = Some((left, distance - other_half));
                }
            }
            let Some((left, to_ink)) = nearest else {
                continue;
            };
            if left < END_JOINS * pen.width {
                // Extend the end until its ink meets the stroke.
                *skeleton = extended(skeleton, at_start, to_ink - reach + 1.0);
            } else if is_round && left < END_CLEAR * pen.width {
                *skeleton = trimmed(
                    skeleton,
                    at_start,
                    (END_CLEAR * pen.width - left).min(reach),
                );
            }
        }
    }
}

/// `path` extended by `by` units straight along its tangent at its start or
/// its end.
fn extended(path: &BezPath, at_start: bool, by: f64) -> BezPath {
    if by <= 0.0 || is_closed(path) {
        return path.clone();
    }
    let Some((tip, inward)) = super::sweep::inward_at(path, at_start) else {
        return path.clone();
    };
    let out = tip - inward * by;
    let mut segs: Vec<PathSeg> = path.segments().collect();
    let line = PathSeg::Line(kurbo::Line::new(out, tip));
    if at_start {
        segs.insert(0, line);
    } else {
        segs.push(PathSeg::Line(kurbo::Line::new(tip, out)));
    }
    BezPath::from_path_segments(segs.into_iter())
}

/// `path` shortened by `by` units of length at its start or its end, never
/// by more than half its first or last segment.
fn trimmed(path: &BezPath, at_start: bool, by: f64) -> BezPath {
    let mut segs: Vec<PathSeg> = path.segments().collect();
    if segs.is_empty() || is_closed(path) {
        return path.clone();
    }
    let index = if at_start { 0 } else { segs.len() - 1 };
    let seg = segs[index];
    let length = seg.arclen(1e-3);
    let by = by.min(length / 2.0);
    if by <= 0.0 {
        return path.clone();
    }
    segs[index] = if at_start {
        seg.subsegment(seg.inv_arclen(by, 1e-3)..1.0)
    } else {
        seg.subsegment(0.0..seg.inv_arclen(length - by, 1e-3))
    };
    BezPath::from_path_segments(segs.into_iter())
}

/// The white that a stroke keeps from a stroke running beside it, as a fraction of the pen
/// width: past this, the review reports the gap as a crack.
const BESIDE_CLEAR: f64 = 0.4;
/// How close the ink of a stroke's end must come to the ink of another stroke, as a
/// fraction of the pen width, for the end to meet that stroke.
const MEETS: f64 = 0.25;
/// The least white that the narrowing opens between two strokes, as a fraction of the pen
/// width. Where both strokes drawn at [`NARROWEST`] of their width would leave less, the
/// two strokes meet by design and keep their whole width. A heavier style's skeletons were
/// drawn for a lighter pen: Sea of Love's Regular pen is 0.83 of its Bold pen. Ink that
/// touches in the lighter style still touches at 0.85 of the heavier pen, so the narrowing
/// keeps such a join closed and never turns it into a crack.
const OPENS_AT_LEAST: f64 = 0.1;

/// Two strokes run side by side where their directions differ by less than about 20
/// degrees (the cosine of the angle between them).
const SIDE_BY_SIDE: f64 = 0.94;

/// The ink that one stroke draws before the narrowing: the bodies that the pen sweeps,
/// with its ends and knobs, flattened once per glyph. The narrowing reads from it how far a
/// place on another stroke lies from this ink. The skeleton and the pen's reach only
/// estimate that distance, and they miss the ink of a cap, a knob or a corner.
pub struct Ink {
    /// Each body's rings, as closed polylines.
    bodies: Vec<Vec<Vec<Point>>>,
    bounds: Rect,
}

impl Ink {
    /// The ink of the bodies that one stroke sweeps.
    pub fn of(bodies: &[BezPath]) -> Ink {
        let mut bounds = Rect::new(
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        );
        let bodies: Vec<Vec<Vec<Point>>> = bodies
            .iter()
            .map(|body| {
                let mut rings: Vec<Vec<Point>> = Vec::new();
                kurbo::flatten(body.elements().iter().copied(), 0.5, |el| match el {
                    PathEl::MoveTo(p) => rings.push(vec![p]),
                    PathEl::LineTo(p) => {
                        if let Some(ring) = rings.last_mut() {
                            ring.push(p);
                        }
                    }
                    _ => {}
                });
                rings.retain(|r| r.len() >= 3);
                for p in rings.iter().flatten() {
                    bounds = bounds.union_pt(*p);
                }
                rings
            })
            .filter(|rings| !rings.is_empty())
            .collect();
        Ink { bodies, bounds }
    }

    /// How far `p` lies from the ink: the distance to its edge outside it, and the depth,
    /// as a negative distance, inside it. `None` when the ink lies further than `within`.
    fn distance(&self, p: Point, within: f64) -> Option<f64> {
        if self.bodies.is_empty() || !self.bounds.inflate(within, within).contains(p) {
            return None;
        }
        let mut nearest = f64::INFINITY;
        let mut inside = false;
        for rings in &self.bodies {
            let mut winding = 0;
            for ring in rings {
                for (k, a) in ring.iter().enumerate() {
                    let b = ring[(k + 1) % ring.len()];
                    nearest = nearest.min(kurbo::Line::new(*a, b).nearest(p, 1e-9).distance_sq);
                    if a.y <= p.y {
                        if b.y > p.y && (b - *a).cross(p - *a) > 0.0 {
                            winding += 1;
                        }
                    } else if b.y <= p.y && (b - *a).cross(p - *a) < 0.0 {
                        winding -= 1;
                    }
                }
            }
            inside |= winding != 0;
        }
        let nearest = nearest.sqrt();
        if inside {
            Some(-nearest)
        } else {
            (nearest <= within).then_some(nearest)
        }
    }
}

/// What another stroke is to one place along this stroke, for the narrowing.
#[derive(Clone, Copy)]
enum Beside {
    /// At least [`BESIDE_CLEAR`] of the pen of white lies between their ink, or the other
    /// stroke is far.
    Open,
    /// The strokes meet by design here: their ink comes within [`OPENS_AT_LEAST`] of the pen
    /// across an angle, or so close that both strokes drawn at their least width would leave
    /// under that much between them.
    Touches,
    /// The white between their ink is too narrow, and the other stroke lies to the side:
    /// this stroke narrows by this fraction of its pen to make up its share of the white.
    Crowds(f64),
    /// The white is too narrow, but this place does not narrow: the other stroke lies ahead
    /// or behind (the place nears its end), or it keeps its width here and this stroke
    /// alone cannot open the white.
    Near,
}

/// A glyph's strokes as the narrowing reads them, each list in the order of the strokes:
/// their skeletons, their pens, their own widths, the ink that each draws before the
/// narrowing, and where each keeps its full width.
#[derive(Clone, Copy)]
pub struct GlyphStrokes<'a> {
    pub skeletons: &'a [BezPath],
    pub pens: &'a [Pen],
    pub widths: &'a [WidthProfile],
    pub inks: &'a [Ink],
    pub holds: &'a [Option<Held>],
}

/// Where along a stroke the narrowing keeps the full width: as [`held_along`] finds it.
pub struct Held {
    lengths: Vec<f64>,
    closed: bool,
    /// The places that keep the full width, by how far along the stroke they lie.
    arcs: Vec<f64>,
}

impl Held {
    /// Whether the stroke keeps its full width within `within` of the place `t` along it
    /// (each segment of the stroke is one unit of `t`, as [`relieved_profile`] counts it).
    fn covers(&self, t: f64, within: f64) -> bool {
        let n = self.lengths.len() as f64;
        if n == 0.0 {
            return false;
        }
        let scaled = (t.clamp(0.0, 1.0) * n).min(n - 1e-9);
        let index = scaled.floor() as usize;
        let here = self.lengths[..index].iter().sum::<f64>()
            + (scaled - index as f64) * self.lengths[index];
        let total: f64 = self.lengths.iter().sum();
        self.arcs.iter().any(|h| {
            let d = (h - here).abs();
            let d = if self.closed { d.min(total - d) } else { d };
            d < within
        })
    }
}

/// The places along stroke `i` that keep the full width in a style that narrows where
/// strokes crowd (see [`relieved_profile`]): where another stroke's end lands on it, where
/// its own end lands on another stroke, and its own sharp corners. `full` is the width that
/// the stroke is drawn with before the joins thin it. `None` for a stroke that never
/// narrows: a dot, or a lone closed stroke.
pub fn held_along(
    i: usize,
    skeletons: &[BezPath],
    pens: &[Pen],
    widths: &[WidthProfile],
    full: &WidthProfile,
) -> Option<Held> {
    let skeleton = skeletons.get(i)?;
    let pen = pens.get(i)?.width;
    if is_closed(skeleton) && skeletons.len() < 2 {
        return None;
    }
    let segs: Vec<PathSeg> = skeleton.segments().collect();
    if segs.is_empty() {
        return None;
    }
    let lengths: Vec<f64> = segs.iter().map(|s| s.arclen(0.1)).collect();
    let total: f64 = lengths.iter().sum();
    // A dot is a mark with its own size: it is never thinned, and it never makes another
    // stroke thinner.
    let is_dot =
        |path: &BezPath, pen: f64| path.segments().map(|s| s.arclen(0.1)).sum::<f64>() < pen;
    if total <= 0.0 || is_dot(skeleton, pen) {
        return None;
    }
    let full_widths = super::sweep::Widths::of(full);
    let n = segs.len() as f64;
    let locate = |t: f64| -> (usize, f64) {
        let scaled = (t.clamp(0.0, 1.0) * n).min(n - 1e-9);
        let index = scaled.floor() as usize;
        (index, scaled - index as f64)
    };
    let arc_at = |t: f64| -> f64 {
        let (index, local) = locate(t);
        lengths[..index].iter().sum::<f64>() + local * lengths[index]
    };
    let samples = ((total / (pen / 4.0).max(1.0)).ceil() as usize).clamp(8, 400);
    // Along a closed stroke, the distance is the shorter of the two ways round.
    let closed = is_closed(skeleton);
    let apart = |a: f64, b: f64| {
        let d = (a - b).abs();
        if closed { d.min(total - d) } else { d }
    };
    let floor = BESIDE_CLEAR * pen;
    let half = pen / 2.0;
    let half_of = |j: usize| pens.get(j).map_or(half, |p| p.width / 2.0);
    // Each place along the stroke: its point, its direction (none where the skeleton
    // stalls), and how far along the stroke it lies.
    let places: Vec<(Point, Option<Vec2>, f64)> = (0..=samples)
        .map(|k| {
            let t = k as f64 / samples as f64;
            let (index, local) = locate(t);
            let seg = segs[index];
            let d = super::sweep::seg_tangent(&seg, local);
            let along = (d.hypot() > 1e-9).then(|| d / d.hypot());
            (seg.eval(local), along, arc_at(t))
        })
        .collect();
    // How far a stroke's ink reaches from its skeleton at a place: its half pen times its
    // own width there. A 点 that swells into its end reaches further than its pen.
    let reach_of = |j: usize, t: f64| {
        let factor = if j == i {
            full_widths.at(t)
        } else {
            widths
                .get(j)
                .map_or(1.0, |w| super::sweep::Widths::of(w).at(t))
        };
        half_of(j) * factor
    };
    // The nearest place on a stroke to `p`: how far, where along the stroke, and the point.
    let nearest_on = |path: &BezPath, p: Point| -> Option<(f64, f64, Point)> {
        let count = path.segments().count().max(1) as f64;
        path.segments()
            .enumerate()
            .map(|(index, s)| {
                let near = s.nearest(p, 1e-3);
                (
                    near.distance_sq.sqrt(),
                    (index as f64 + near.t) / count,
                    s.eval(near.t),
                )
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
    };
    // Each end of a stroke: the point, the way the stroke leaves through it, and where it
    // lies along the stroke (0 or 1).
    let ends_of = |path: &BezPath| -> Vec<(Point, Vec2, f64)> {
        let segs: Vec<PathSeg> = path.segments().collect();
        let (Some(first), Some(last)) = (segs.first(), segs.last()) else {
            return Vec::new();
        };
        let unit = |v: Vec2| v / v.hypot().max(1e-9);
        vec![
            (
                first.start(),
                -unit(super::sweep::seg_tangent(first, 0.0)),
                0.0,
            ),
            (last.end(), unit(super::sweep::seg_tangent(last, 1.0)), 1.0),
        ]
    };
    // Whether an end meets a stroke, as a T or a 点 set against a stroke does: the end lies
    // within that stroke's ink, or it heads toward the stroke and its own ink comes within
    // a quarter pen of the stroke's ink. An end that only runs alongside a stroke does not
    // meet it.
    let end_meets = |(end, out, at): (Point, Vec2, f64), own: usize, j: usize, path: &BezPath| {
        nearest_on(path, end).is_some_and(|(d, t, q)| {
            let reach = reach_of(j, t);
            d <= reach + MEETS * pen
                || (d <= reach_of(own, at) + reach + MEETS * pen
                    && d > 1e-9
                    && ((q - end) / d).dot(out) >= 0.5)
        })
    };
    // The ends of other strokes that land on this one, each with how far its ink reaches.
    let landings: Vec<(Point, f64)> = skeletons
        .iter()
        .enumerate()
        .filter(|(j, _)| *j != i)
        .flat_map(|(j, other)| {
            ends_of(other)
                .into_iter()
                .filter(|end| end_meets(*end, j, i, skeleton))
                .map(move |(e, _, t)| (e, reach_of(j, t)))
                .collect::<Vec<_>>()
        })
        .collect();
    // This stroke's own ends that land on another stroke, by how far along the stroke
    // they lie.
    let own_ends: Vec<f64> = if closed {
        Vec::new()
    } else {
        ends_of(skeleton)
            .into_iter()
            .filter(|end| {
                skeletons
                    .iter()
                    .enumerate()
                    .any(|(j, other)| j != i && end_meets(*end, i, j, other))
            })
            .map(|(_, _, t)| t * total)
            .collect()
    };
    // This stroke's own sharp corners, by how far along the stroke they lie: the two legs
    // join there, and legs narrowed at the corner pinch it.
    let corners: Vec<f64> = corner_positions(skeleton).into_iter().map(arc_at).collect();
    // The places that keep the full width.
    let held: Vec<f64> = places
        .iter()
        .filter(|(p, _, arc)| {
            landings
                .iter()
                .any(|(e, other_half)| e.distance(*p) < half + other_half + floor)
                || own_ends.iter().any(|end| apart(*arc, *end) < pen)
                || corners.iter().any(|corner| apart(*arc, *corner) < half)
        })
        .map(|(_, _, arc)| *arc)
        .collect();
    Some(Held {
        lengths,
        closed,
        arcs: held,
    })
}

/// The width profile that narrows stroke `i` where it runs too close beside another, and
/// only along that stretch. Where the white between their ink falls under [`BESIDE_CLEAR`]
/// of the pen width, both strokes thin to make up the missing white, in proportion to their
/// widths. The thinning eases in and out over a pen's length, and it never takes a stroke
/// below [`NARROWEST`] of `full`, the width that it is drawn with before join thinning gave
/// it `base`. Everywhere else the stroke keeps its width: a heavy pen stays heavy where
/// there is room.
///
/// `strokes` gives every stroke of the glyph as the narrowing reads it. The white is
/// measured from this stroke's skeleton to the other stroke's ink, so the ink of a cap, a
/// knob or a corner counts.
///
/// Two kinds of place keep the full width:
/// - A join. Where two strokes come so close that the narrowing could not open
///   [`OPENS_AT_LEAST`] of the pen between them, the stretch is where they join by design
///   (the ear of 阝 running into its stem), not a crowd: opened only part way, it would
///   become a crack. So is a stretch where their ink touches across an angle (a leg
///   arriving at a stem). Ink that touches only because the heavier pen draws two strokes
///   side by side wider is a crowd, and the narrowing opens it (the bars of 隹 squeezed
///   small in 灌).
/// - A meeting end: where another stroke's end lands on this one, and where this stroke's
///   own end lands on another. The end is drawn flush to the stroke that it meets, so a
///   thinner stroke there would open a crack beside the end or let the end poke through.
///   So does a sharp corner of the stroke, where its two legs join. The stroke eases back
///   to its full width over a pen's length before such a place.
///
/// `None` when nothing is close.
pub fn relieved_profile(
    i: usize,
    strokes: &GlyphStrokes,
    base: &WidthProfile,
    full: &WidthProfile,
) -> Option<WidthProfile> {
    let GlyphStrokes {
        skeletons,
        pens,
        widths,
        inks,
        holds,
    } = *strokes;
    let skeleton = skeletons.get(i)?;
    let pen = pens.get(i)?.width;
    let held: &[f64] = &holds.get(i)?.as_ref()?.arcs;
    let segs: Vec<PathSeg> = skeleton.segments().collect();
    let lengths: Vec<f64> = segs.iter().map(|s| s.arclen(0.1)).collect();
    let total: f64 = lengths.iter().sum();
    let is_dot =
        |path: &BezPath, pen: f64| path.segments().map(|s| s.arclen(0.1)).sum::<f64>() < pen;
    let base_widths = super::sweep::Widths::of(base);
    let full_widths = super::sweep::Widths::of(full);
    let n = segs.len() as f64;
    let locate = |t: f64| -> (usize, f64) {
        let scaled = (t.clamp(0.0, 1.0) * n).min(n - 1e-9);
        let index = scaled.floor() as usize;
        (index, scaled - index as f64)
    };
    let arc_at = |t: f64| -> f64 {
        let (index, local) = locate(t);
        lengths[..index].iter().sum::<f64>() + local * lengths[index]
    };
    let samples = ((total / (pen / 4.0).max(1.0)).ceil() as usize).clamp(8, 400);
    // Along a closed stroke, the distance is the shorter of the two ways round.
    let closed = is_closed(skeleton);
    let apart = |a: f64, b: f64| {
        let d = (a - b).abs();
        if closed { d.min(total - d) } else { d }
    };
    let floor = BESIDE_CLEAR * pen;
    let half = pen / 2.0;
    let half_of = |j: usize| pens.get(j).map_or(half, |p| p.width / 2.0);
    // Each place along the stroke: its point, its direction (none where the skeleton
    // stalls), and how far along the stroke it lies.
    let places: Vec<(Point, Option<Vec2>, f64)> = (0..=samples)
        .map(|k| {
            let t = k as f64 / samples as f64;
            let (index, local) = locate(t);
            let seg = segs[index];
            let d = super::sweep::seg_tangent(&seg, local);
            let along = (d.hypot() > 1e-9).then(|| d / d.hypot());
            (seg.eval(local), along, arc_at(t))
        })
        .collect();
    // The stroke's width at each place, as a fraction of its pen, and the least that the
    // narrowing may draw it with there.
    let factors: Vec<f64> = (0..=samples)
        .map(|k| base_widths.at(k as f64 / samples as f64))
        .collect();
    let least_factors: Vec<f64> = (0..=samples)
        .zip(&factors)
        .map(|(k, factor)| factor.min(NARROWEST * full_widths.at(k as f64 / samples as f64)))
        .collect();
    let mut relief = vec![0.0_f64; samples + 1];
    for (j, other) in skeletons.iter().enumerate() {
        if j == i || is_dot(other, 2.0 * half_of(j)) {
            continue;
        }
        // The other stroke's width along it, read where it comes nearest: a 点 that
        // swells into its end reaches further than its pen.
        let their_widths = widths.get(j).map(super::sweep::Widths::of);
        let their_count = other.segments().count().max(1) as f64;
        let beside: Vec<Beside> = places
            .iter()
            .zip(factors.iter().zip(&least_factors))
            .map(|(&(p, along, _), (&factor, &least))| {
                let Some((d, q, their_t, their_along)) = other
                    .segments()
                    .enumerate()
                    .map(|(index, s)| {
                        let near = s.nearest(p, 1e-3);
                        (
                            near.distance_sq.sqrt(),
                            s.eval(near.t),
                            (index as f64 + near.t) / their_count,
                            super::sweep::seg_tangent(&s, near.t),
                        )
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0))
                else {
                    return Beside::Open;
                };
                let their_factor = their_widths.as_ref().map_or(1.0, |w| w.at(their_t));
                // How far each stroke's ink reaches toward the other: an elliptical pen
                // draws a level stroke thinner than an upright one.
                let toward = if d > 1e-9 {
                    (q - p) / d
                } else {
                    Vec2::new(1.0, 0.0)
                };
                let own_full = super::sweep::half_extent(&pens[i], pen, toward);
                let own = own_full * factor;
                let other_half = pens.get(j).map_or(own_full, |o| {
                    super::sweep::half_extent(o, o.width * their_factor, toward)
                });
                // The skeletons give a first estimate. Where it is close, the other
                // stroke's ink gives the white exactly. A place inside that ink touches it.
                if d - own - other_half >= floor + other_half {
                    return Beside::Open;
                }
                let Some(gap) = inks.get(j).and_then(|ink| ink.distance(p, own + floor)) else {
                    return Beside::Open;
                };
                let white = gap - own;
                // Where the other stroke keeps its full width (an end lands on it there),
                // only this stroke narrows, and it takes the whole of the missing white.
                let they_hold = holds
                    .get(j)
                    .and_then(Option::as_ref)
                    .is_none_or(|h| h.covers(their_t, half_of(j)));
                // The white left when this stroke is drawn at the least width that the
                // narrowing gives it, and when the other stroke is too.
                let alone = gap - own_full * least;
                let narrowest = alone + (1.0 - NARROWEST) * other_half;
                // Only strokes that run side by side close their white because the pen is
                // heavier (the bars of 隹). Ink that touches, or all but touches, across an
                // angle is a meeting by design: a leg arriving at a stem, a 捺 passing over a
                // corner.
                let side_by_side = along.is_some_and(|along| {
                    let their = their_along.hypot();
                    their > 1e-9 && (their_along / their).dot(along).abs() >= SIDE_BY_SIDE
                });
                if white >= floor {
                    Beside::Open
                } else if gap <= 0.0
                    || (white < OPENS_AT_LEAST * pen && !side_by_side)
                    || narrowest < OPENS_AT_LEAST * pen
                {
                    Beside::Touches
                } else if they_hold && alone < OPENS_AT_LEAST * pen {
                    // The other stroke keeps its width here, and this one alone cannot
                    // open the white: it keeps its width too, and the white opens where
                    // both strokes are free.
                    Beside::Near
                } else if let Some(along) = along
                    && d > 1e-9
                    && (q - p).cross(along).abs() / d >= 0.5
                {
                    let share = if they_hold {
                        1.0
                    } else {
                        own / (own + other_half)
                    };
                    Beside::Crowds((floor - white) * share / own_full)
                } else {
                    Beside::Near
                }
            })
            .collect();
        // A stretch where the white is too narrow is a crowd, unless the two strokes meet by
        // design somewhere along it: then it is a join.
        let mut k = 0;
        while k < beside.len() {
            if matches!(beside[k], Beside::Open) {
                k += 1;
                continue;
            }
            let from = k;
            while k < beside.len() && !matches!(beside[k], Beside::Open) {
                k += 1;
            }
            let stretch = &beside[from..k];
            if stretch.iter().any(|b| matches!(b, Beside::Touches)) {
                continue;
            }
            for (slot, b) in relief[from..k].iter_mut().zip(stretch) {
                if let Beside::Crowds(by) = b {
                    *slot = slot.max(*by);
                }
            }
        }
    }
    if relief.iter().all(|r| *r < 0.01) {
        return None;
    }
    // Ease each relief over a pen's length either side, so the stroke narrows as a taper,
    // not a notch, and comes back to its full width the same way before a held place.
    let smooth = |x: f64| {
        let x = x.clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    };
    let keys = places
        .iter()
        .enumerate()
        .map(|(k, (_, _, here))| {
            let t = k as f64 / samples as f64;
            let eased = relief
                .iter()
                .zip(&places)
                .map(|(r, (_, _, there))| r * smooth(1.0 - apart(*here, *there) / pen))
                .fold(0.0_f64, f64::max);
            let hold = held
                .iter()
                .map(|h| smooth(apart(*here, *h) / pen))
                .fold(1.0_f64, f64::min);
            let width = base_widths.at(t);
            let least = width.min(NARROWEST * full_widths.at(t));
            (t, (width - eased * hold).max(least))
        })
        .collect();
    Some(WidthProfile::Keyframes { keys })
}
