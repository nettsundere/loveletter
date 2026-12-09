//! Ink traps: a notch cut into the ink at an acute inside corner, the
//! crotch where a branch leaves a stem (the shoulders of n, m, h, r; the
//! crotches of k, v, w, x, y). Ink that spreads on soft paper, or a small
//! size rendered dark, fills the corner first, and the letter clogs there.
//! The notch gives the spreading ink somewhere to go. At the size that the
//! notch is meant for, the corner looks sharp.
//!
//! Crotches are found on the drawn outline, not on the skeleton. A corner is
//! acute where the white wedge between its two edges is narrow, whatever
//! strokes made it. So a join that the skeleton does not name (a serif's
//! bracket, a part's edge against a stroke) is treated the same way. A right
//! angle (T, E, L) is not a crotch and keeps its corner. The notch is sized
//! to the pen width.

use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::float::single::SingleFloatOverlay;
use kurbo::{BezPath, PathEl, Point, Shape, Vec2};

use crate::Result;
use crate::expand::boolean::{Polygon, flatten_rings, refit};
use crate::model::{Contour, SvgPath};

/// The white wedge at an inside corner narrower than this is a crotch.
const ACUTE_DEG: f64 = 80.0;
/// How far along each edge the corner's angle is measured, as a fraction of
/// the pen width.
const READ: f64 = 0.3;
/// The notch's depth into the ink and its width at the mouth, as fractions
/// of the pen width. The notch is deep and narrow, like the crotches of Bell
/// Centennial.
const DEPTH: f64 = 0.35;
const WIDTH: f64 = 0.18;

/// A crotch found on the outline: its corner and the way into the ink.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Crotch {
    pub at: Point,
    pub into_ink: Vec2,
    /// The white wedge's angle, in degrees.
    pub angle_deg: f64,
}

fn rings_of(contours: &[Contour]) -> Result<(BezPath, Vec<Vec<Point>>)> {
    let mut all = BezPath::new();
    for c in contours {
        all.extend(c.path.to_bezpath()?);
    }
    let mut rings: Vec<Vec<Point>> = Vec::new();
    kurbo::flatten(all.elements().iter().copied(), 0.5, |el| match el {
        PathEl::MoveTo(p) => rings.push(vec![p]),
        PathEl::LineTo(p) => {
            if let Some(r) = rings.last_mut() {
                r.push(p);
            }
        }
        _ => {}
    });
    for r in &mut rings {
        if r.len() > 1 && (r[0] - r[r.len() - 1]).hypot() < 1e-6 {
            r.pop();
        }
    }
    rings.retain(|r| r.len() >= 3);
    Ok((all, rings))
}

/// The point `d` units along the ring from vertex `i`, forward or back.
fn walk(ring: &[Point], i: usize, d: f64, forward: bool) -> Point {
    let n = ring.len();
    let mut left = d;
    let mut at = i;
    for _ in 0..n {
        let next = if forward {
            (at + 1) % n
        } else {
            (at + n - 1) % n
        };
        let step = (ring[next] - ring[at]).hypot();
        if step >= left {
            return ring[at].lerp(ring[next], left / step.max(1e-12));
        }
        left -= step;
        at = next;
    }
    ring[at]
}

/// Every acute inside corner of the outline, one per corner.
pub fn crotches(contours: &[Contour], pen: f64) -> Result<Vec<Crotch>> {
    let (all, rings) = rings_of(contours)?;
    let reach = (pen * READ).max(2.0);
    let mut found: Vec<Crotch> = Vec::new();
    for ring in &rings {
        let mut here: Vec<(usize, Crotch)> = Vec::new();
        for i in 0..ring.len() {
            let p = ring[i];
            let a = walk(ring, i, reach, false);
            let b = walk(ring, i, reach, true);
            let (u, v) = (a - p, b - p);
            if u.hypot() < reach * 0.5 || v.hypot() < reach * 0.5 {
                continue;
            }
            // An inside corner has white between its two edges.
            if all.winding(a.midpoint(b)) != 0 || all.winding(p.lerp(a.midpoint(b), 0.3)) != 0 {
                continue;
            }
            let cos = (u.dot(v) / (u.hypot() * v.hypot())).clamp(-1.0, 1.0);
            let angle = cos.acos().to_degrees();
            if angle >= ACUTE_DEG {
                continue;
            }
            let into = -(u / u.hypot() + v / v.hypot());
            if into.hypot() < 1e-9 {
                continue;
            }
            here.push((
                i,
                Crotch {
                    at: p,
                    into_ink: into / into.hypot(),
                    angle_deg: angle,
                },
            ));
        }
        // One notch per corner: the sharpest point of each run of
        // neighbouring candidates.
        let mut kept: Vec<Crotch> = Vec::new();
        for (_, c) in &here {
            if let Some(k) = kept.iter_mut().find(|k| (k.at - c.at).hypot() < reach) {
                if c.angle_deg < k.angle_deg {
                    *k = *c;
                }
            } else {
                kept.push(*c);
            }
        }
        found.extend(kept);
    }
    Ok(found)
}

/// The outline with a notch cut into every crotch, sized to `pen`; the
/// outline unchanged when it has no crotch.
pub fn notched(contours: Vec<Contour>, pen: f64) -> Result<Vec<Contour>> {
    if pen <= 0.0 || contours.is_empty() {
        return Ok(contours);
    }
    let found = crotches(&contours, pen)?;
    if found.is_empty() {
        return Ok(contours);
    }
    let mut ink: Vec<Vec<[f64; 2]>> = Vec::new();
    for c in &contours {
        ink.extend(flatten_rings(&c.path.to_bezpath()?, 0.05));
    }
    let (depth, width) = (pen * DEPTH, pen * WIDTH);
    let notches: Vec<Vec<[f64; 2]>> = found
        .iter()
        .map(|c| {
            let across = Vec2::new(-c.into_ink.y, c.into_ink.x) * (width / 2.0);
            // The mouth starts a little out in the white so the cut is clean.
            let mouth = c.at - c.into_ink * (width / 2.0);
            let tip = c.at + c.into_ink * depth;
            [mouth + across, tip, mouth - across]
                .iter()
                .map(|p| [p.x, p.y])
                .collect()
        })
        .collect();
    let cut: Vec<Polygon> = ink.overlay(&notches, OverlayRule::Difference, FillRule::NonZero);
    let mut out = Vec::new();
    for polygon in &cut {
        for path in refit(polygon, 0.25, None) {
            out.push(Contour {
                path: SvgPath::from_bezpath(&path),
            });
        }
    }
    Ok(out)
}
