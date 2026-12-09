//! The speed of the hand along a stroke, inferred from the shape of the
//! stroke.
//!
//! A pen leaves less ink where the hand moves fast and more where it moves
//! slowly. The skeleton records no pressure, so this module infers the speed
//! the way a calligrapher would from a drawing. The hand is slow where the
//! path turns tightly, and at a free start or end, where it sets down or
//! lifts off. It is fast on long straight runs and on upstrokes, and steady
//! on downstrokes. The result is a width profile laid over the stroke's own
//! profile, so contrast, angle and every other part of the pen still apply.

use kurbo::{BezPath, ParamCurve, PathSeg, Point, Vec2};

use super::sweep::width_at;
use crate::model::WidthProfile;

/// The thinnest and the heaviest a stroke gets from speed alone, as a
/// factor of its width. A quick upstroke never vanishes, and a slow end never
/// spreads past twice the pen width.
const THINNEST: f64 = 0.35;
const HEAVIEST: f64 = 2.0;

/// How the `base` profile of the stroke changes when the hand moves at
/// `speed` (0 to 1). Returns `None` when speed is 0 or the stroke has no
/// length; the stroke is then drawn exactly as before. `pen_width` sets the
/// scale of a turn and of a stroke end. `joins` are the places (global t)
/// where the stroke meets another stroke. `plugs` are the points where the
/// letter passes the pen on to its neighbour (its entry and exit). An end at
/// a join or a plug is not a lift.
pub fn paced_profile(
    skeleton: &BezPath,
    base: &WidthProfile,
    speed: f64,
    pen_width: f64,
    joins: &[f64],
    plugs: &[Point],
) -> Option<WidthProfile> {
    if speed <= 0.0 || pen_width <= 0.0 {
        return None;
    }
    let path = Samples::of(skeleton)?;
    let total = path.total();
    let closed = path.points[0].distance(path.points[path.points.len() - 1]) < 1e-6;
    // The hand passes through an end that another stroke meets; it does not
    // set down there. An end at the letter's entry or exit runs on into the
    // next letter.
    let joined = |end: f64, at: Point| {
        joins
            .iter()
            .any(|t| (path.arc_at(*t) - end).abs() < pen_width * 0.5)
            || plugs.iter().any(|p| p.distance(at) < pen_width)
    };
    let last = path.points[path.points.len() - 1];
    let free_start = !closed && !joined(0.0, path.points[0]);
    let free_end = !closed && !joined(total, last);
    // A stroke end slows the hand over about a pen width, less on a short stroke.
    let end_reach = pen_width.min(total / 3.0).max(1e-6);
    // A run reaches full speed after a few pen widths.
    let run_reach = pen_width * 3.0;
    let window = pen_width * 0.5;
    let keys = (0..path.points.len())
        .map(|i| {
            let here = path.arcs[i];
            let (turn, heading) = path.turn_and_heading(i, window);
            // A tight turn is slow: a curve whose radius equals the pen width
            // brings the hand about halfway to a stop.
            let tight = turn * pen_width;
            let curve = tight / (tight + 0.6);
            let from_start = if free_start { here } else { f64::INFINITY };
            let from_end = if free_end {
                total - here
            } else {
                f64::INFINITY
            };
            let to_end = from_start.min(from_end);
            let near_end = smooth(1.0 - to_end / end_reach);
            let into_run = smooth(here.min(total - here) / run_reach);
            let rise = heading.y.max(0.0);
            let fall = (-heading.y).max(0.0);
            // How much heavier than the pen this point gets: ends and turns
            // add ink, and upstrokes and long runs take it away. A straight
            // downstroke has the pen's own weight, so the stems keep the width
            // that the designer chose.
            let straight = 1.0 - curve;
            let heavier = 0.45 * near_end + 0.45 * curve
                - straight * (0.45 * rise + 0.2 * into_run * (1.0 - fall));
            let factor = (1.0 + speed * heavier).clamp(THINNEST, HEAVIEST);
            let t = path.ts[i];
            (t, width_at(base, t) * factor)
        })
        .collect();
    Some(WidthProfile::Keyframes { keys })
}

/// A smooth step from 0 to 1, with no corners of its own.
fn smooth(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Points along a skeleton at the same global t that the sweep uses
/// (`(segment + local) / segments`), with the arc length to each.
pub(super) struct Samples {
    pub(super) points: Vec<Point>,
    pub(super) ts: Vec<f64>,
    pub(super) arcs: Vec<f64>,
}

impl Samples {
    pub(super) fn of(skeleton: &BezPath) -> Option<Samples> {
        let segs: Vec<PathSeg> = skeleton.segments().collect();
        if segs.is_empty() {
            return None;
        }
        let n = segs.len() as f64;
        let mut points = Vec::new();
        let mut ts = Vec::new();
        for (i, seg) in segs.iter().enumerate() {
            let len = kurbo::ParamCurveArclen::arclen(seg, 0.1);
            let count = ((len / 4.0).ceil() as usize).clamp(8, 200);
            for k in 0..count {
                let local = k as f64 / count as f64;
                points.push(seg.eval(local));
                ts.push((i as f64 + local) / n);
            }
        }
        let last = segs[segs.len() - 1].end();
        points.push(last);
        ts.push(1.0);
        let mut arcs = Vec::with_capacity(points.len());
        let mut run = 0.0;
        for (i, p) in points.iter().enumerate() {
            if i > 0 {
                run += p.distance(points[i - 1]);
            }
            arcs.push(run);
        }
        (run > 1e-6).then_some(Samples { points, ts, arcs })
    }

    pub(super) fn total(&self) -> f64 {
        self.arcs[self.arcs.len() - 1]
    }

    /// Arc length at global t.
    fn arc_at(&self, t: f64) -> f64 {
        let i = self.ts.partition_point(|x| *x < t);
        if i == 0 {
            return 0.0;
        }
        if i >= self.ts.len() {
            return self.total();
        }
        let span = (self.ts[i] - self.ts[i - 1]).max(1e-12);
        let u = (t - self.ts[i - 1]) / span;
        self.arcs[i - 1] + (self.arcs[i] - self.arcs[i - 1]) * u
    }

    /// How sharply the path turns at sample `i` (radians per unit, so the
    /// inverse of the radius), and which way it heads there. Both are measured
    /// over `window` on either side, so that a corner between two segments
    /// counts as one tight turn rather than a spike.
    pub(super) fn turn_and_heading(&self, i: usize, window: f64) -> (f64, Vec2) {
        let here = self.arcs[i];
        let back = self.arcs.partition_point(|a| *a < here - window).min(i);
        let ahead = self
            .arcs
            .partition_point(|a| *a <= here + window)
            .saturating_sub(1)
            .max(i);
        let p = self.points[i];
        let before = p - self.points[back];
        let after = self.points[ahead] - p;
        let through = self.points[ahead] - self.points[back];
        let heading = if through.hypot() > 1e-9 {
            through / through.hypot()
        } else {
            Vec2::ZERO
        };
        if before.hypot() < 1e-9 || after.hypot() < 1e-9 {
            return (0.0, heading);
        }
        let angle = before.cross(after).atan2(before.dot(after)).abs();
        let span = (self.arcs[ahead] - self.arcs[back]) / 2.0;
        let turn = if span > 1e-9 { angle / span } else { 0.0 };
        (turn, heading)
    }
}

// Why not the CLI or the UI: the CLI tests check the effect on a whole glyph, but no reply
// shows the speed factor at a point along a stroke.
#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    fn factor_at(profile: &WidthProfile, t: f64) -> f64 {
        width_at(profile, t)
    }

    #[test]
    fn speed_zero_leaves_the_stroke_alone() {
        let path = BezPath::from_svg("M 0 0 L 300 500").expect("path");
        assert!(paced_profile(&path, &WidthProfile::Uniform, 0.0, 80.0, &[], &[]).is_none());
    }

    #[test]
    fn an_upstroke_is_thinner_than_a_downstroke_and_ends_are_heavy() {
        let up = BezPath::from_svg("M 0 0 L 300 600").expect("path");
        let down = BezPath::from_svg("M 300 600 L 0 0").expect("path");
        let p_up = paced_profile(&up, &WidthProfile::Uniform, 0.6, 80.0, &[], &[]).expect("up");
        let p_down =
            paced_profile(&down, &WidthProfile::Uniform, 0.6, 80.0, &[], &[]).expect("down");
        let mid_up = factor_at(&p_up, 0.5);
        let mid_down = factor_at(&p_down, 0.5);
        assert!(mid_up < 0.8, "{mid_up}");
        assert!(mid_up < mid_down, "{mid_up} {mid_down}");
        assert!(factor_at(&p_up, 0.0) > mid_up + 0.2);
        assert!(factor_at(&p_up, 1.0) > mid_up + 0.2);
    }

    #[test]
    fn an_end_joined_to_another_stroke_is_not_a_lift() {
        let path = BezPath::from_svg("M 0 0 L 0 600").expect("path");
        let free = paced_profile(&path, &WidthProfile::Uniform, 0.6, 80.0, &[], &[]).expect("free");
        let met =
            paced_profile(&path, &WidthProfile::Uniform, 0.6, 80.0, &[1.0], &[]).expect("met");
        assert!(factor_at(&met, 1.0) < factor_at(&free, 1.0));
        assert!((factor_at(&met, 0.0) - factor_at(&free, 0.0)).abs() < 1e-9);
    }
}
