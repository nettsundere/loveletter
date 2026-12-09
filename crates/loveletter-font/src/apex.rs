//! Apexes: the sharp points of a letter, drawn the way that the style asks.
//!
//! An apex is where a stroke turns back on itself (the top of A and Л, the
//! foot of V, the joints of M and N). It is also where the ends of two
//! strokes meet at a sharp angle (the legs of a д drawn as two strokes). The
//! pen draws an apex the way that its join or the ends' terminals happen to
//! come out: a round disc, a bevel, or two flat cuts. A flat-topped д or a
//! pointed A is a decision about the whole style, not about one skeleton. So
//! the style's rules hold that decision ([`crate::model::StrokeRules::apex`]),
//! and loveletter reshapes the drawn outline at each apex. First it clears
//! any ink that the pen left past the point. Then it puts on the apex that
//! the rules ask for:
//! - flat adds nothing, and cuts where the skeleton turns;
//! - round adds a disc as wide as the strokes are there;
//! - pointed carries the strokes' outer edges on until they meet.
//!
//! The skeleton is never redrawn, so the letter keeps its shape and every
//! other style keeps its own apexes.
//!
//! Loveletter reads the skeletons to find where the apexes are. It reads the
//! outline to find how wide the strokes are at them (after any thinning). So
//! the disc and the point meet the strokes' edges without a step or a knob.

use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::float::single::SingleFloatOverlay;
use kurbo::{BezPath, ParamCurve, ParamCurveDeriv, PathSeg, Point, Vec2};

use crate::Result;
use crate::expand::boolean::{Polygon, flatten_rings, refit};
use crate::model::{Apex, Contour, Pen, Stroke, SvgPath};

/// A corner that turns by more than this (degrees) is an apex. The strokes
/// on either side meet at under 80 degrees, as at the top of A or the foot
/// of V. A right angle (L, the corners of E) is a corner, not an apex. This
/// is the same turn at which a corner thins (see `expand::craft`).
const APEX_TURN_DEG: f64 = 100.0;

/// Legs that are closer than this (degrees) run together rather than to a
/// point. Such a place has an end, not an apex. One example is a stroke that
/// goes back the way that it came (the retraced top of a cursive n). Another
/// is two strokes that arrive side by side (the bowls of B meeting at the
/// waist).
const LEGS_APART_DEG: f64 = 12.0;

/// How close the ends of two strokes must lie to count as one apex, as a
/// fraction of the narrower pen width. Such ends were drawn to meet.
const ENDS_MEET: f64 = 0.35;

/// One apex. It holds the point where the skeleton turns, and the way out of
/// the ink there (the bisector, pointing away from the strokes). It also
/// holds the direction in which each of the two strokes enters the apex: a
/// unit vector along its centreline toward the point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ApexAt {
    pub at: Point,
    pub out: Vec2,
    pub legs: [Vec2; 2],
    /// The narrower pen of the two strokes, which sets how far to look.
    pub pen: f64,
}

fn unit(v: Vec2) -> Option<Vec2> {
    let l = v.hypot();
    (l > 1e-9).then(|| v / l)
}

fn tangent(seg: &PathSeg, t: f64) -> Vec2 {
    match seg {
        PathSeg::Line(l) => l.deriv().eval(t).to_vec2(),
        PathSeg::Quad(q) => q.deriv().eval(t).to_vec2(),
        PathSeg::Cubic(c) => c.deriv().eval(t).to_vec2(),
    }
}

fn is_closed(segs: &[PathSeg]) -> bool {
    segs.first()
        .zip(segs.last())
        .is_some_and(|(a, b)| a.start().distance(b.end()) < 1e-6)
}

/// Every apex of a drawing. `skeletons` holds the skeletons as they are
/// drawn (slanted), one for each stroke, with each stroke's pen. The corners
/// of a Han stroke are its 折 and 钩. They are drawn as the stroke's kind has
/// them, and they are not apexes.
pub fn apexes(strokes: &[Stroke], skeletons: &[BezPath], pens: &[Pen]) -> Vec<ApexAt> {
    let mut found: Vec<ApexAt> = Vec::new();
    // Ends of open strokes: (stroke, point, the way out of the stroke there).
    let mut ends: Vec<(usize, Point, Vec2)> = Vec::new();
    for (i, skeleton) in skeletons.iter().enumerate() {
        let Some(stroke) = strokes.get(i) else {
            continue;
        };
        if stroke.role.is_han() {
            continue;
        }
        let pen = pens.get(i).map_or(0.0, |p| p.width);
        let segs: Vec<PathSeg> = skeleton.segments().collect();
        if segs.is_empty() {
            continue;
        }
        for k in 1..segs.len() {
            let (Some(u_in), Some(u_out)) = (
                unit(tangent(&segs[k - 1], 1.0)),
                unit(tangent(&segs[k], 0.0)),
            ) else {
                continue;
            };
            let turn = u_in.dot(u_out).clamp(-1.0, 1.0).acos().to_degrees();
            if turn <= APEX_TURN_DEG || turn >= 180.0 - LEGS_APART_DEG {
                continue;
            }
            let Some(out) = unit(u_in - u_out) else {
                continue;
            };
            found.push(ApexAt {
                at: segs[k].start(),
                out,
                legs: [u_in, -u_out],
                pen,
            });
        }
        if !is_closed(&segs) {
            let (first, last) = (segs[0], segs[segs.len() - 1]);
            if let Some(d) = unit(tangent(&first, 0.0)) {
                ends.push((i, first.start(), -d));
            }
            if let Some(d) = unit(tangent(&last, 1.0)) {
                ends.push((i, last.end(), d));
            }
        }
    }
    // The ends of two strokes that are drawn to one point at a sharp angle.
    for (a, &(i, p, t)) in ends.iter().enumerate() {
        for &(j, q, u) in &ends[a + 1..] {
            if i == j {
                continue;
            }
            let pen = pens
                .get(i)
                .map_or(0.0, |p| p.width)
                .min(pens.get(j).map_or(0.0, |p| p.width));
            if pen <= 0.0 || p.distance(q) > pen * ENDS_MEET {
                continue;
            }
            let angle = t.dot(u).clamp(-1.0, 1.0).acos().to_degrees();
            if angle >= 180.0 - APEX_TURN_DEG || angle <= LEGS_APART_DEG {
                continue;
            }
            let Some(out) = unit(t + u) else {
                continue;
            };
            found.push(ApexAt {
                at: p.midpoint(q),
                out,
                legs: [t, u],
                pen,
            });
        }
    }
    found
}

/// The outline's rings, flattened, for measuring.
pub(crate) fn segments_of(contours: &[Contour]) -> Result<Vec<(Point, Point)>> {
    let mut out = Vec::new();
    for c in contours {
        for ring in flatten_rings(&c.path.to_bezpath()?, 0.1) {
            for k in 0..ring.len() {
                let a = ring[k];
                let b = ring[(k + 1) % ring.len()];
                out.push((Point::new(a[0], a[1]), Point::new(b[0], b[1])));
            }
        }
    }
    Ok(out)
}

/// How far a ray from `from` along `dir` runs before it leaves the ink:
/// the nearest crossing of the outline's edges. `None` when it crosses none.
pub(crate) fn ray_to_edge(edges: &[(Point, Point)], from: Point, dir: Vec2) -> Option<f64> {
    let mut best: Option<f64> = None;
    for &(a, b) in edges {
        let s = b - a;
        let denom = dir.cross(s);
        if denom.abs() < 1e-12 {
            continue;
        }
        let q = a - from;
        let t = q.cross(s) / denom;
        let u = q.cross(dir) / denom;
        if t > 1e-6 && (0.0..=1.0).contains(&u) && best.is_none_or(|b| t < b) {
            best = Some(t);
        }
    }
    best
}

/// How far back along each leg its full width is read, and how far the
/// outer edge is carried on into the apex, in pen widths. This reaches past
/// the stretch over which a joint thins (see `expand::craft`). So a thinned
/// joint does not leave a dent under a round apex, or a step under a pointed
/// one.
const LEG_BACK: f64 = 1.25;

/// One leg of an apex as the outline draws it: the unit normal from its
/// centreline to its outer edge, and its half-width at full weight.
struct Leg {
    normal: Vec2,
    half: f64,
}

/// The legs' outer edges, measured on the outline back along each leg,
/// clear of the joint's thinning. `None` when the outline does not hold
/// the apex (when a part is drawn over it, or a stroke is too short to
/// measure).
fn legs_of(edges: &[(Point, Point)], apex: &ApexAt) -> Option<[Leg; 2]> {
    let back = apex.pen * LEG_BACK;
    let leg = |toward: Vec2| -> Option<Leg> {
        // The outer side of a leg is the side that the way out leans toward,
        // away from the other leg.
        let n = Vec2::new(-toward.y, toward.x);
        let normal = if n.dot(apex.out) >= 0.0 { n } else { -n };
        let from = apex.at - toward * back;
        let half = ray_to_edge(edges, from, normal)?;
        (half > 1e-3 && half < apex.pen * 1.5).then_some(Leg { normal, half })
    };
    Some([leg(apex.legs[0])?, leg(apex.legs[1])?])
}

fn ring_of(points: &[Point]) -> Vec<[f64; 2]> {
    points.iter().map(|p| [p.x, p.y]).collect()
}

/// A disc as a ring, for the overlay.
fn disc(centre: Point, r: f64) -> Vec<[f64; 2]> {
    let n = 48;
    (0..n)
        .map(|k| {
            let a = std::f64::consts::TAU * f64::from(k) / f64::from(n);
            [centre.x + r * a.cos(), centre.y + r * a.sin()]
        })
        .collect()
}

/// Where two lines meet, each a point and a direction.
fn meet(p: Point, d: Vec2, q: Point, e: Vec2) -> Option<Point> {
    let denom = d.cross(e);
    if denom.abs() < 1e-9 {
        return None;
    }
    let t = (q - p).cross(e) / denom;
    Some(p + d * t)
}

/// The outline with every apex drawn as `apex` asks. The outline stays as
/// it was when the style leaves apexes to the pen, or when the drawing has
/// none.
pub fn shaped(
    contours: Vec<Contour>,
    strokes: &[Stroke],
    skeletons: &[BezPath],
    pens: &[Pen],
    apex: Option<Apex>,
) -> Result<Vec<Contour>> {
    let Some(apex) = apex else {
        return Ok(contours);
    };
    if contours.is_empty() {
        return Ok(contours);
    }
    let found = apexes(strokes, skeletons, pens);
    if found.is_empty() {
        return Ok(contours);
    }
    let edges = segments_of(&contours)?;
    // Carry the legs' outer edges on into the apex at full weight, clear the
    // ink past the cut, and then put the apex on.
    let mut edges_on: Vec<Vec<[f64; 2]>> = Vec::new();
    let mut clear: Vec<Vec<[f64; 2]>> = Vec::new();
    let mut add: Vec<Vec<[f64; 2]>> = Vec::new();
    for a in &found {
        let Some(legs) = legs_of(&edges, a) else {
            continue;
        };
        let h = (legs[0].half + legs[1].half) / 2.0;
        // The outer side of each leg up to the point, from its centreline
        // to its full-weight edge. The inner side keeps its thinning, so that
        // the crotch stays open.
        let back = a.pen * LEG_BACK;
        for (leg, way) in legs.iter().zip(a.legs) {
            let edge = leg.normal * leg.half;
            edges_on.push(ring_of(&[
                a.at,
                a.at - way * back,
                a.at - way * back + edge,
                a.at + edge,
            ]));
        }
        // The cut. For a round or a pointed apex, it runs across the way out.
        // For a flat apex, it is level at a top or a foot and upright at a
        // side, as a flat stroke end is cut.
        let out = match apex {
            Apex::Flat if a.out.y.abs() >= a.out.x.abs() => Vec2::new(0.0, a.out.y.signum()),
            Apex::Flat => Vec2::new(a.out.x.signum(), 0.0),
            _ => a.out,
        };
        let across = Vec2::new(-out.y, out.x);
        // Everything past the cut, within reach of the apex: the disc, a
        // bevel or a mitre that the pen left, and the strokes' corners that
        // stick out past it. The reach is far enough to take a mitre (2.5
        // half-widths) and near enough to leave the rest of the letter. A
        // flat apex is cut at the point. A round or a pointed apex is cut
        // where the legs' outer edges reach the side of the point. So the
        // edges run into the disc or the point with no step.
        let from = match apex {
            Apex::Round | Apex::Pointed => legs
                .iter()
                .map(|l| (l.normal * l.half).dot(out))
                .fold(f64::INFINITY, f64::min)
                .max(0.0),
            Apex::Flat => 0.0,
        };
        let base = a.at + out * from;
        let (wide, deep) = (h * 4.0, h * 3.0);
        clear.push(ring_of(&[
            base + across * wide,
            base + across * wide + out * deep,
            base - across * wide + out * deep,
            base - across * wide,
        ]));
        match apex {
            Apex::Flat => {}
            Apex::Round => add.push(disc(a.at, h)),
            Apex::Pointed => {
                // Each leg's outer edge, carried on past the point.
                let edge = |k: usize| (a.at + legs[k].normal * legs[k].half, a.legs[k]);
                let ((p, d), (q, e)) = (edge(0), edge(1));
                let Some(tip) = meet(p, d, q, e) else {
                    continue;
                };
                // A point further out than six half-widths would be a
                // spike, not an apex, so the apex stays as cut.
                if tip.distance(a.at) > h * 6.0 {
                    continue;
                }
                add.push(ring_of(&[a.at, p, tip, q]));
            }
        }
    }
    if clear.is_empty() {
        return Ok(contours);
    }
    let mut ink: Vec<Vec<[f64; 2]>> = Vec::new();
    for c in &contours {
        ink.extend(flatten_rings(&c.path.to_bezpath()?, 0.05));
    }
    let carried: Vec<Polygon> = ink.overlay(&edges_on, OverlayRule::Union, FillRule::NonZero);
    let cut: Vec<Polygon> = carried.overlay(&clear, OverlayRule::Difference, FillRule::NonZero);
    let shaped: Vec<Polygon> = if add.is_empty() {
        cut
    } else {
        cut.overlay(&add, OverlayRule::Union, FillRule::NonZero)
    };
    let mut out = Vec::new();
    for polygon in &shaped {
        for path in refit(polygon, 0.25, None) {
            out.push(Contour {
                path: SvgPath::from_bezpath(&path),
            });
        }
    }
    Ok(out)
}
