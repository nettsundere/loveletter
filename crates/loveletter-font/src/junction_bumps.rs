//! Bumps, notches and steps where strokes meet, as they show at display
//! sizes.
//!
//! The legibility check reads a letter at 16 px, where a lump of four
//! units is under a tenth of a pixel. At 200–300 px the same lump is a
//! pixel or more, and the eye notices it. The faults are these:
//! - a round join that sticks out past the thinned legs that it joins (a
//!   knob on the apex of A or д);
//! - the dip from thinning under a flat-cut apex (a pinch);
//! - a round end that pokes out of the stroke that it lands on (a lump on
//!   the shoulder of r);
//! - the top of a bowl a few units off the top of the stem that it starts
//!   from (the step at Р's top-left).
//!
//! This module reads each fault off the outline's curvature near where the
//! strokes meet. For each point along the outline, it measures how far the
//! point lies off the chord between its neighbours a quarter pen either
//! way. The point can lie outward (a convex bend) or inward (a concave
//! one). A clean junction bends one way: a corner, a crotch, a round end. A
//! bump bends out between two inward bends, and a notch bends in between
//! two outward ones. A step bends out and in again, and the edge goes on in
//! the same direction after it. A fault smaller than a pixel at 300 px per
//! em is not reported.
//!
//! Each remark names the strokes that meet there and the setting that
//! fixes it: an apex drawn as the style requires (`apex` in the stroke
//! rules), a round end set flat where it lands on a stroke, or the skeleton
//! moved so that one stroke's edge lies on the other's.

use kurbo::{BezPath, ParamCurve, PathSeg, Point, Shape, Vec2};

use crate::Result;
use crate::model::{Apex, Font, Glyph, Terminal};
use crate::review::{Finding, Severity};

/// The largest display size that this pass looks at, in pixels per em. A
/// bend under one pixel at this size is not reported.
const DISPLAY_PX: f64 = 300.0;

/// How far a point's chord reaches on either side, as a fraction of the pen
/// width.
const CHORD: f64 = 0.25;

/// How far around a junction the outline is read, as a fraction of the pen
/// width.
const AROUND: f64 = 0.9;

/// How far on either side of a bend the search for opposite bends goes, as
/// a fraction of the pen width.
const FLANK: f64 = 0.7;

/// Two strokes' edges further apart than this, as a fraction of the pen
/// width, are drawn that way on purpose (a slab or a beak that sticks out
/// past its stroke). They are not a step.
const MOST_STEP: f64 = 0.2;

/// A bend this small (units) is the outline's own wobble, not a bend.
const BEND_NOISE: f64 = 0.05;

/// An outward bend that turns the outline by more than this (degrees) is a
/// corner or a round end. It is not a lump that the edge continues past.
const NOTCH_TURN_DEG: f64 = 40.0;

/// How close a stroke's end must lie to another stroke's centreline to land
/// on it, as a fraction of the pen width.
pub(crate) const LANDS: f64 = 0.6;

/// A stroke that turns by more than this (degrees) goes back the way it
/// came. An example is the retraced top of a cursive r or n, which the pen
/// rounds over with a cap as wide as the stroke. (See
/// `apex::LEGS_APART_DEG`: under it, such a turn is not an apex.)
const DOUBLES_BACK_DEG: f64 = 168.0;

/// Where two strokes meet, or one turns sharply.
#[derive(Debug, Clone)]
enum Meeting {
    /// The sharp point of one stroke, or of two strokes' ends drawn to it.
    Apex {
        strokes: Vec<String>,
        apex: crate::apex::ApexAt,
    },
    /// A stroke leaves from the round cap where another doubles back over
    /// itself (the flag of a cursive r leaving the top of its stem). `way`
    /// points out of the ink past the turn.
    Shoulder {
        stroke: String,
        leaving: String,
        at_start: bool,
        way: Vec2,
    },
    /// A stroke's end lies on another stroke.
    Lands {
        stroke: String,
        at_start: bool,
        end: Option<Terminal>,
        onto: String,
    },
}

#[derive(Debug, Clone)]
struct Junction {
    at: Point,
    meeting: Meeting,
}

/// What the outline does at a junction.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Fault {
    Bump,
    Notch,
    Step,
}

impl Fault {
    fn code(self) -> &'static str {
        match self {
            Fault::Bump => "junction_bump",
            Fault::Notch => "junction_notch",
            Fault::Step => "junction_step",
        }
    }

    fn word(self) -> &'static str {
        match self {
            Fault::Bump => "a bump",
            Fault::Notch => "a notch",
            Fault::Step => "a step",
        }
    }
}

pub(crate) fn segments(path: &BezPath) -> Vec<PathSeg> {
    path.segments().collect()
}

pub(crate) fn is_closed(segs: &[PathSeg]) -> bool {
    segs.first()
        .zip(segs.last())
        .is_some_and(|(a, b)| a.start().distance(b.end()) < 1e-6)
}

/// The nearest a point comes to a skeleton, sampled.
pub(crate) fn distance_to(segs: &[PathSeg], p: Point) -> f64 {
    let mut best = f64::INFINITY;
    for seg in segs {
        for k in 0..=24 {
            let q = seg.eval(f64::from(k) / 24.0);
            best = best.min(q.distance(p));
        }
    }
    best
}

/// Every place the glyph's strokes meet: apexes, and ends that land on
/// another stroke.
fn junctions(font: &Font, glyph: &Glyph) -> Vec<Junction> {
    let pen = font.pen_of(glyph);
    let skeletons: Vec<BezPath> = glyph
        .strokes
        .iter()
        .map(|s| s.skeleton.to_bezpath().unwrap_or_default())
        .collect();
    let pens = vec![pen.clone(); glyph.strokes.len()];
    let mut out: Vec<Junction> = Vec::new();
    for a in crate::apex::apexes(&glyph.strokes, &skeletons, &pens) {
        let strokes = glyph
            .strokes
            .iter()
            .zip(&skeletons)
            .filter(|(_, sk)| distance_to(&segments(sk), a.at) < pen.width * 0.1)
            .map(|(s, _)| s.id.clone())
            .collect();
        out.push(Junction {
            at: a.at,
            meeting: Meeting::Apex { strokes, apex: a },
        });
    }
    let segs: Vec<Vec<PathSeg>> = skeletons.iter().map(segments).collect();
    for (i, stroke) in glyph.strokes.iter().enumerate() {
        if segs[i].is_empty() || is_closed(&segs[i]) {
            continue;
        }
        for (at_start, p) in [
            (true, segs[i][0].start()),
            (false, segs[i][segs[i].len() - 1].end()),
        ] {
            // An apex already names this end.
            if out.iter().any(|j| j.at.distance(p) < pen.width * 0.4) {
                continue;
            }
            if let Some(other) = lands_on(&segs, i, p, pen.width).map(|j| &glyph.strokes[j]) {
                out.push(Junction {
                    at: p,
                    meeting: Meeting::Lands {
                        stroke: stroke.id.clone(),
                        at_start,
                        end: if at_start { stroke.start } else { stroke.end },
                        onto: other.id.clone(),
                    },
                });
            }
        }
    }
    out.extend(shoulders(glyph, &segs, pen.width));
    out
}

/// The stroke that the point `p`, an end of stroke `i`, lands on: the nearest
/// other stroke whose centreline passes within [`LANDS`] of a pen width.
fn lands_on(segs: &[Vec<PathSeg>], i: usize, p: Point, pen: f64) -> Option<usize> {
    segs.iter()
        .enumerate()
        .filter(|(j, _)| *j != i)
        .map(|(j, other)| (distance_to(other, p), j))
        .filter(|(d, _)| *d <= pen * LANDS)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, j)| j)
}

/// For each stroke of the glyph, whether its start and its end land on
/// another stroke, as this module reads a landing. A closed stroke has no
/// ends. The review asks this before it holds an end to the font's rule: a
/// cut end that lies inside another stroke's ink is not an end that a
/// reader sees.
pub(crate) fn landed_ends(font: &Font, glyph: &Glyph) -> Vec<[bool; 2]> {
    let pen = font.pen_of(glyph).width;
    let segs: Vec<Vec<PathSeg>> = glyph
        .strokes
        .iter()
        .map(|s| segments(&s.skeleton.to_bezpath().unwrap_or_default()))
        .collect();
    segs.iter()
        .enumerate()
        .map(|(i, own)| {
            let (Some(first), Some(last)) = (own.first(), own.last()) else {
                return [false, false];
            };
            if is_closed(own) {
                return [false, false];
            }
            [first.start(), last.end()].map(|p| lands_on(&segs, i, p, pen).is_some())
        })
        .collect()
}

/// The unit vector along `v`, or `None` for a zero one.
pub(crate) fn unit(v: Vec2) -> Option<Vec2> {
    let l = v.hypot();
    (l > 1e-9).then(|| v / l)
}

/// Where a stroke doubles back over itself and another stroke's end leaves
/// from the turn. The cap there is the doubled stroke's full width, and the
/// stroke that leaves it may be thinner.
fn shoulders(glyph: &Glyph, segs: &[Vec<PathSeg>], pen: f64) -> Vec<Junction> {
    let mut out = Vec::new();
    for (i, stroke) in glyph.strokes.iter().enumerate() {
        for k in 1..segs[i].len() {
            let (Some(u_in), Some(u_out)) = (
                unit(segs[i][k - 1].end() - segs[i][k - 1].eval(0.98)),
                unit(segs[i][k].eval(0.02) - segs[i][k].start()),
            ) else {
                continue;
            };
            let turn = u_in.dot(u_out).clamp(-1.0, 1.0).acos().to_degrees();
            let Some(way) = unit(u_in - u_out).filter(|_| turn >= DOUBLES_BACK_DEG) else {
                continue;
            };
            let at = segs[i][k].start();
            for (j, other) in glyph.strokes.iter().enumerate() {
                let (Some(first), Some(last)) = (segs[j].first(), segs[j].last()) else {
                    continue;
                };
                if j == i || is_closed(&segs[j]) {
                    continue;
                }
                for (at_start, end) in [(true, first.start()), (false, last.end())] {
                    if end.distance(at) < pen * 0.4 {
                        out.push(Junction {
                            at,
                            meeting: Meeting::Shoulder {
                                stroke: stroke.id.clone(),
                                leaving: other.id.clone(),
                                at_start,
                                way,
                            },
                        });
                    }
                }
            }
        }
    }
    out
}

/// The leaving stroke's centreline from its end at the turn, as points,
/// each with the arc length up to it.
fn walk_from(segs: &[PathSeg], at_start: bool) -> Vec<(f64, Point)> {
    let mut points: Vec<Point> = Vec::new();
    for seg in segs {
        for k in 0..=32 {
            let p = seg.eval(f64::from(k) / 32.0);
            if points.last().is_none_or(|q| q.distance(p) > 1e-9) {
                points.push(p);
            }
        }
    }
    if !at_start {
        points.reverse();
    }
    let mut run = 0.0;
    let mut out = Vec::with_capacity(points.len());
    for (k, p) in points.iter().enumerate() {
        if k > 0 {
            run += points[k - 1].distance(*p);
        }
        out.push((run, *p));
    }
    out
}

/// At a shoulder, how far the doubled stroke's round cap sticks out past
/// the stroke that leaves it. This is measured on the cap's side (past the
/// turn; the other side runs into the stroke's body). The function compares
/// the cap's reach from the turn with the leaving stroke's half-width at
/// its neck, a quarter to three fifths of a pen along it.
/// It counts as a lump only when the edge comes back out after the neck,
/// or when the cap ends abruptly. (The cap ends abruptly when the leaving
/// stroke is already as thin as it stays, a third of a pen out.) An edge
/// that tapers from the cap is intended. Returns the size and the point
/// that the cap reaches.
fn shoulder_fault(
    edges: &[(Point, Point)],
    leaving: &[PathSeg],
    at_start: bool,
    at: Point,
    way: Vec2,
    pen: f64,
    least: f64,
) -> Option<(f64, Point)> {
    use crate::apex::ray_to_edge;
    let walk = walk_from(leaving, at_start);
    let (Some(&(_, first)), Some(&(length, _))) = (walk.get(1), walk.last()) else {
        return None;
    };
    let out_of = unit(first - walk[0].1)?;
    let n = Vec2::new(-out_of.y, out_of.x);
    let n = if n.dot(way) >= 0.0 { n } else { -n };
    // The cap's reach past the leaving stroke's centreline. A stroke that
    // leaves from the cap's edge rather than its middle has less of the cap
    // beside it.
    let cap = ray_to_edge(edges, at, n).filter(|r| *r < pen * 1.5)? - (walk[0].1 - at).dot(n);
    // The leaving stroke's half-width on the cap's side, `s` pens along it.
    let reading = |s: f64| -> Option<f64> {
        let d = s * pen;
        if d > length - pen * 0.3 {
            return None;
        }
        let k = walk.iter().position(|(run, _)| *run >= d)?;
        let (p, q) = (
            walk[k.saturating_sub(1)].1,
            walk[(k + 1).min(walk.len() - 1)].1,
        );
        let t = unit(q - p)?;
        let m = Vec2::new(-t.y, t.x);
        let m = if m.dot(n) >= 0.0 { m } else { -m };
        ray_to_edge(edges, walk[k].1, m).filter(|h| *h < pen)
    };
    let least_of = |from: f64, to: f64| -> Option<f64> {
        (0..=8)
            .filter_map(|k| reading(from + (to - from) * f64::from(k) / 8.0))
            .reduce(f64::min)
    };
    let along = least_of(0.7, 1.0)?;
    let neck = least_of(0.25, 0.6)?.min(along);
    let early = reading(0.35)?;
    let size = cap - neck;
    let necked = along - neck >= least * 0.5;
    let abrupt = early <= along + (cap - along) * 0.5;
    let reach = walk[0].1 + n * cap;
    (size >= least && size <= pen * 0.6 && (necked || abrupt)).then_some((size, reach))
}

/// One ring of the outline, resampled every `step` units, with the side
/// that the ink is on.
struct Ring {
    points: Vec<Point>,
    /// True when the ink lies to the left of the way the ring runs.
    ink_left: bool,
}

fn rings(outline: &BezPath, step: f64) -> Vec<Ring> {
    let mut polylines: Vec<Vec<Point>> = Vec::new();
    kurbo::flatten(outline.elements().iter().copied(), 0.1, |el| match el {
        kurbo::PathEl::MoveTo(p) => polylines.push(vec![p]),
        kurbo::PathEl::LineTo(p) => {
            if let Some(r) = polylines.last_mut() {
                r.push(p);
            }
        }
        _ => {}
    });
    let mut out = Vec::new();
    for mut poly in polylines {
        if poly.len() < 3 {
            continue;
        }
        if poly[0].distance(poly[poly.len() - 1]) > 1e-9 {
            poly.push(poly[0]);
        }
        let mut points = Vec::new();
        let mut carry = 0.0;
        for w in poly.windows(2) {
            let (a, b) = (w[0], w[1]);
            let len = a.distance(b);
            let mut t = carry;
            while t < len {
                points.push(a.lerp(b, t / len));
                t += step;
            }
            carry = t - len;
        }
        if points.len() < 8 {
            continue;
        }
        // Which side the ink is on: a little to the left of one point.
        let k = points.len() / 2;
        let along = points[(k + 1) % points.len()] - points[k];
        let left = Vec2::new(-along.y, along.x);
        let probe = points[k] + left / left.hypot().max(1e-9) * (step * 0.5);
        let ink_left = outline.winding(probe) != 0;
        out.push(Ring { points, ink_left });
    }
    out
}

/// How far each point lies off the chord between its neighbours `m`
/// samples away on either side. Positive where the outline bends out of
/// the ink, negative where it bends in.
fn bends(ring: &Ring, m: usize) -> Vec<f64> {
    let n = ring.points.len();
    // A ring shorter than the chord (a dot, a speck) is read at its own size.
    let m = m.min(n / 4).max(1);
    (0..n)
        .map(|k| {
            let a = ring.points[(k + n - m) % n];
            let b = ring.points[(k + m) % n];
            let p = ring.points[k];
            let chord = b - a;
            let len = chord.hypot();
            if len < 1e-9 {
                return 0.0;
            }
            // Positive cross: p lies left of the chord.
            let off = chord.cross(p - a) / len;
            // Out of the ink is the side that the ink is not on.
            if ring.ink_left { -off } else { off }
        })
        .collect()
}

/// The biggest fault that the outline shows within `around` of `at`, with
/// its size in units. A fault is either a bend one way between bends the
/// other way (a bump or a notch), or two opposite bends after which the edge
/// goes on in the same direction (a step).
fn fault_near(
    ring: &Ring,
    f: &[f64],
    at: Point,
    around: f64,
    flank: usize,
    least: f64,
    most_step: f64,
) -> Option<(Fault, f64, Point)> {
    let n = ring.points.len();
    let near: Vec<usize> = (0..n)
        .filter(|&k| ring.points[k].distance(at) <= around)
        .collect();
    let mut best: Option<(Fault, f64, Point)> = None;
    let mut keep = |fault: Fault, size: f64, p: Point| {
        if size >= least && best.is_none_or(|(_, s, _)| size > s) {
            best = Some((fault, size, p));
        }
    };
    for &k in &near {
        // A local peak of the bend, out or in.
        let here = f[k];
        let (prev, next) = (f[(k + n - 1) % n], f[(k + 1) % n]);
        let peak_out = here > 0.0 && here >= prev && here >= next;
        let peak_in = here < 0.0 && here <= prev && here <= next;
        if !(peak_out || peak_in) {
            continue;
        }
        let sign = here.signum();
        // The strongest opposite bend on each side, within the flank.
        let opposite = |dir: isize| -> Option<(usize, f64)> {
            (1..=flank)
                .map(|d| {
                    let j = (k as isize + dir * d as isize).rem_euclid(n as isize) as usize;
                    (j, f[j])
                })
                .filter(|(_, v)| v.signum() == -sign)
                .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
        };
        let (Some((a, fa)), Some((b, fb))) = (opposite(-1), opposite(1)) else {
            // One-sided: a step, when the edge runs the same way before and
            // after.
            for dir in [-1isize, 1] {
                if let Some((j, fj)) = opposite(dir) {
                    let size = step_size(ring, k, j, flank);
                    // Further off is drawn that way on purpose: a slab or a
                    // beak that sticks out past the stroke that it ends.
                    if fj.abs() >= least * 0.5 && here.abs() >= least * 0.5 && size <= most_step {
                        keep(Fault::Step, size, ring.points[k]);
                    }
                }
            }
            continue;
        };
        if fa.abs() < BEND_NOISE || fb.abs() < BEND_NOISE {
            continue;
        }
        // Where a stroke lands on another, a dent between two outward bends
        // is the landing stroke thinning into the joint, as intended. A
        // crotch bends in sharply. Only a lump is reported. A round end or a
        // corner bends out the same way, and a bump is a lump that the edge
        // continues past.
        if peak_in {
            continue;
        }
        if peak_out && turn_between(ring, a, b) > NOTCH_TURN_DEG {
            continue;
        }
        // How far the peak lies off the line between its opposite bends.
        let (pa, pb, p) = (ring.points[a], ring.points[b], ring.points[k]);
        let chord = pb - pa;
        let len = chord.hypot();
        if len < 1e-9 {
            continue;
        }
        let size = (chord.cross(p - pa) / len).abs();
        keep(if peak_out { Fault::Bump } else { Fault::Notch }, size, p);
    }
    best
}

/// How far the outline turns between `a` and `b`, read off its direction at
/// each point, in degrees.
fn turn_between(ring: &Ring, a: usize, b: usize) -> f64 {
    let n = ring.points.len();
    let way = |i: usize| ring.points[(i + 1) % n] - ring.points[(i + n - 1) % n];
    let (u, v) = (way(a), way(b));
    if u.hypot() < 1e-9 || v.hypot() < 1e-9 {
        return 0.0;
    }
    (u.dot(v) / (u.hypot() * v.hypot()))
        .clamp(-1.0, 1.0)
        .acos()
        .to_degrees()
}

/// How far apart the two edge lines on either side of a step lie: the edge
/// before the first bend and the edge after the second, each read over the
/// flank. This applies when they run the same way (within 15 degrees);
/// otherwise the result is 0.
fn step_size(ring: &Ring, k: usize, j: usize, flank: usize) -> f64 {
    let n = ring.points.len() as isize;
    let at = |i: isize| ring.points[i.rem_euclid(n) as usize];
    let (lo, hi) = if k <= j || (k as isize - j as isize) > n / 2 {
        (k as isize, j as isize)
    } else {
        (j as isize, k as isize)
    };
    let (lo, hi) = (lo.min(hi), lo.max(hi));
    let f = flank as isize;
    let before = (at(lo - f), at(lo - f / 3));
    let after = (at(hi + f / 3), at(hi + f));
    let (u, v) = (before.1 - before.0, after.1 - after.0);
    if u.hypot() < 1e-9 || v.hypot() < 1e-9 {
        return 0.0;
    }
    let (u, v) = (u / u.hypot(), v / v.hypot());
    if u.dot(v) < 15f64.to_radians().cos() {
        return 0.0;
    }
    // The second edge's distance from the first edge's line.
    u.cross(after.0 - before.0).abs()
}

/// The fix for a fault at a meeting, as a command with what to do.
fn fix_for(
    font: &Font,
    glyph: &Glyph,
    junction: &Junction,
    fault: Fault,
    size: f64,
    looks: Option<Apex>,
    at: Point,
) -> String {
    let name = &glyph.name;
    match &junction.meeting {
        Meeting::Shoulder {
            stroke,
            leaving,
            at_start,
            ..
        } => {
            // The leaving end, moved out toward the cap's edge by the size
            // of the lump, so that its edge continues from the cap's.
            let end = glyph
                .strokes
                .iter()
                .find(|s| &s.id == leaving)
                .and_then(|s| s.skeleton.to_bezpath().ok())
                .and_then(|path| {
                    let segs = segments(&path);
                    if *at_start {
                        segs.first().map(|s| s.start())
                    } else {
                        segs.last().map(|s| s.end())
                    }
                })
                .unwrap_or(junction.at);
            let to = unit(at - end).map_or(end, |n| end + n * size);
            format!(
                "glyph set-skeleton {name} with `{leaving}`'s {} moved {} units to ({}, {}), so its edge runs on from the round top of `{stroke}` instead of under it",
                if *at_start { "start" } else { "end" },
                tidy(size),
                tidy(to.x),
                tidy(to.y)
            )
        }
        Meeting::Apex { .. } => {
            let apex = looks.unwrap_or(Apex::Round);
            let mut rules = font.style.rules.clone();
            rules.apex = Some(apex);
            let json = serde_json::to_string(&rules).unwrap_or_default();
            let word = serde_json::to_value(apex)
                .ok()
                .and_then(|v| v.as_str().map(str::to_owned))
                .unwrap_or_default();
            let own = format!(
                "glyph set-apex {name} --kind {word} (this glyph's apexes drawn {word} with the legs at full weight up to them; round, flat or pointed as the letter wants)"
            );
            // The style's rule does not apply to a glyph that draws its
            // apexes its own way.
            if glyph.apex.is_some() {
                own
            } else {
                format!(
                    "{own}, or font set-style --rules '{json}' (every apex in the style drawn {word})"
                )
            }
        }
        Meeting::Lands {
            stroke,
            at_start,
            end,
            onto,
        } => {
            let at = if *at_start { "start" } else { "end" };
            let round = matches!(end, Some(Terminal::Round) | Some(Terminal::Ball { .. }))
                || (end.is_none()
                    && matches!(
                        font.style_of(glyph).rules.terminal_default,
                        Terminal::Round | Terminal::Ball { .. }
                    ));
            if round && fault != Fault::Step {
                format!(
                    "glyph set-end {name} --stroke {stroke} --at {at} --kind butt (the round end pokes out of `{onto}`; a cut end lies inside it)"
                )
            } else {
                format!(
                    "glyph set-skeleton {name} with `{stroke}`'s {at} moved {} units so its edge lies on `{onto}`'s",
                    tidy(size)
                )
            }
        }
    }
}

/// What makes the fault, in a designer's words.
fn why(junction: &Junction, fault: Fault) -> &'static str {
    match (&junction.meeting, fault) {
        (Meeting::Shoulder { .. }, _) => {
            "a lump on the shoulder: the round top where the stroke turns back on itself stands wider than the stroke that leaves it, with a neck on that side only"
        }
        (Meeting::Apex { .. }, Fault::Bump) => {
            "a knob: the ink past the point stands wider than the legs just under it, which the joint thinned against clotting"
        }
        (Meeting::Apex { .. }, _) => {
            "a pinch: the legs narrow under the point, where the joint thins against clotting and its outer edges dip"
        }
        (Meeting::Lands { .. }, Fault::Bump) => {
            "a lump where the outline should run on along the stroke it lands on"
        }
        (Meeting::Lands { .. }, Fault::Notch) => {
            "a dent where the outline should run on along the stroke it lands on"
        }
        (Meeting::Lands { .. }, Fault::Step) => {
            "the two strokes' edges are off by that much where they should run on as one"
        }
    }
}

pub(crate) fn tidy(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

fn place(junction: &Junction) -> String {
    match &junction.meeting {
        Meeting::Shoulder {
            stroke, leaving, ..
        } => format!("where `{leaving}` leaves the turn of `{stroke}`"),
        Meeting::Apex { strokes, .. } if strokes.len() > 1 => format!(
            "where {} meet in an apex",
            strokes
                .iter()
                .map(|s| format!("`{s}`"))
                .collect::<Vec<_>>()
                .join(" and ")
        ),
        Meeting::Apex { strokes, .. } => match strokes.first() {
            Some(s) => format!("at the apex of `{s}`"),
            None => "at an apex".to_owned(),
        },
        Meeting::Lands {
            stroke,
            at_start,
            onto,
            ..
        } => format!(
            "where `{stroke}`'s {} lands on `{onto}`",
            if *at_start { "start" } else { "end" }
        ),
    }
}

/// At an apex, what the outline does beside the point. It is a knob where
/// the ink past the point (a round join, round ends) is wider than the legs
/// just under it, which the joint's thinning narrowed. It is a pinch where
/// the legs narrow under a point cut flat. The function reads along each
/// leg's outer edge, from a pen and a quarter back (full weight) to the
/// point.
fn apex_fault(
    edges: &[(Point, Point)],
    a: &crate::apex::ApexAt,
    least: f64,
) -> Option<(Fault, f64, Point, Apex)> {
    use crate::apex::ray_to_edge;
    let mut worst: Option<(Fault, f64, Point, Apex)> = None;
    let beyond = ray_to_edge(edges, a.at, a.out)
        .filter(|b| *b < a.pen * 3.0)
        .unwrap_or(0.0);
    for way in a.legs {
        let n = Vec2::new(-way.y, way.x);
        let normal = if n.dot(a.out) >= 0.0 { n } else { -n };
        // A ray that runs further than a pen has left the leg (through a
        // counter, across the letter), so it gives no reading.
        let half_at = |d: f64| -> Option<(f64, Point)> {
            let from = a.at - way * (a.pen * d);
            ray_to_edge(edges, from, normal)
                .filter(|h| *h < a.pen)
                .map(|h| (h, from + normal * h))
        };
        let Some((full, _)) = half_at(1.25) else {
            continue;
        };
        let Some((cap, _)) = half_at(0.05) else {
            continue;
        };
        // Read the neck where the leg's outer edge still lies under the
        // point. Any nearer, a ray leaves through the cut of a flat apex.
        let rise = normal.dot(a.out) / way.dot(a.out).max(1e-3);
        let from = (0.15f64).max(full * rise.max(0.0) / a.pen + 0.05).min(0.9);
        let neck = (0..=24)
            .filter_map(|k| half_at(from + (1.0 - from) * f64::from(k) / 24.0))
            .min_by(|x, y| x.0.total_cmp(&y.0));
        let Some((neck, at)) = neck else {
            continue;
        };
        // Past the point, ink as wide as the legs: a disc or round ends.
        let (fault, size) = if beyond > neck * 0.5 && cap - neck >= least {
            (Fault::Bump, cap - neck)
        } else {
            (Fault::Notch, full - neck)
        };
        // What the apex looks like now, so the fix keeps it: cut at the
        // point, drawn out past it, or rounded over.
        let looks = if beyond < full * 0.3 {
            Apex::Flat
        } else if beyond > full * 1.6 {
            Apex::Pointed
        } else {
            Apex::Round
        };
        if size >= least && worst.is_none_or(|(_, s, _, _)| size > s) {
            worst = Some((fault, size, at, looks));
        }
    }
    worst
}

/// What the eye notices at display sizes where the glyph's strokes meet:
/// one remark per place, for the biggest fault there, each with its fix.
/// `glyph` and `font` are in the frame that the letters are drawn in (see
/// `Font::upright`). A joined form, a natural variant or a ligature is
/// drawn from its letters, so faults in their drawing are reported on the
/// letters.
pub fn findings(font: &Font, glyph: &Glyph) -> Result<Vec<Finding>> {
    if glyph.strokes.is_empty() || glyph.outline.is_empty() || glyph.baked {
        return Ok(Vec::new());
    }
    if crate::cursive::JoinForm::of_glyph(glyph).is_some()
        || crate::natural_variation::is_variant(font, &glyph.name)
        || !glyph.ligature_of.is_empty()
    {
        return Ok(Vec::new());
    }
    let found = junctions(font, glyph);
    if found.is_empty() {
        return Ok(Vec::new());
    }
    let pen = font.pen_of(glyph).width;
    if pen <= 0.0 {
        return Ok(Vec::new());
    }
    let upm = f64::from(font.metrics.upm);
    let px = upm / DISPLAY_PX;
    let step = (upm / 1000.0).max(0.5);
    let mut outline = BezPath::new();
    for c in &glyph.outline {
        outline.extend(c.path.to_bezpath()?);
    }
    let edges = crate::apex::segments_of(&glyph.outline)?;
    let rings = rings(&outline, step);
    let m = ((pen * CHORD / step).round() as usize).max(2);
    let flank = ((pen * FLANK / step).round() as usize).max(m);
    let bent: Vec<Vec<f64>> = rings.iter().map(|r| bends(r, m)).collect();
    let mut out = Vec::new();
    let mut said: Vec<Point> = Vec::new();
    for junction in &found {
        let worst = match &junction.meeting {
            Meeting::Apex { apex, .. } => apex_fault(&edges, apex, px)
                .map(|(fault, size, at, looks)| (fault, size, at, Some(looks))),
            Meeting::Lands { .. } => rings
                .iter()
                .zip(&bent)
                .filter_map(|(ring, f)| {
                    fault_near(
                        ring,
                        f,
                        junction.at,
                        pen * AROUND,
                        flank,
                        px,
                        pen * MOST_STEP,
                    )
                })
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(fault, size, at)| (fault, size, at, None)),
            Meeting::Shoulder {
                leaving,
                at_start,
                way,
                ..
            } => glyph
                .strokes
                .iter()
                .find(|s| &s.id == leaving)
                .and_then(|s| s.skeleton.to_bezpath().ok())
                .and_then(|path| {
                    shoulder_fault(
                        &edges,
                        &segments(&path),
                        *at_start,
                        junction.at,
                        *way,
                        pen,
                        px,
                    )
                })
                .map(|(size, at)| (Fault::Bump, size, at, None)),
        };
        let Some((fault, size, at, looks)) = worst else {
            continue;
        };
        // Two strokes landing on each other are one place.
        if said.iter().any(|p| p.distance(at) < pen * 0.3) {
            continue;
        }
        said.push(at);
        out.push(Finding {
            code: fault.code().to_owned(),
            severity: Severity::Low,
            message: format!(
                "`{}` shows {} of {} units at ({}, {}) {} ({:.1} px at 300 px a em): {}",
                glyph.name,
                fault.word(),
                tidy(size),
                tidy(at.x),
                tidy(at.y),
                place(junction),
                size / px,
                why(junction, fault),
            ),
            fix: fix_for(font, glyph, junction, fault, size, looks, at),
        });
    }
    Ok(out)
}
