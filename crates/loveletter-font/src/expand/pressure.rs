//! The pressure of a pointed pen, worked out from the direction in which the
//! stroke travels.
//!
//! A pointed nib or a brush has a round tip, and its width depends on how
//! hard the writer presses. A writer presses on the way down. The tines
//! spread on a downstroke and close on an upstroke, and the writer draws a
//! sideways join with the nib barely touching. The skeleton records no
//! pressure. So this module derives it from the skeleton's direction of
//! travel, compared with the shade axis (straight down, or down the slant of
//! an italic). The nib does not open or close at once: the pressure changes
//! gradually over an easing distance along the stroke. A shade therefore
//! swells and fades along a bowl, and a turn tighter than the easing distance
//! gets less of it than a long downstroke. The result is a width profile laid
//! over the stroke's own profile, so speed, join thinning and the stroke's
//! own widths still apply.

use kurbo::{BezPath, Vec2};

use super::speed::Samples;
use super::sweep::width_at;
use crate::model::WidthProfile;

/// The direction of travel, as the cosine of its angle to the shade axis, at
/// which pressure starts (`LIGHT`) and at which the nib is fully open
/// (`FULL`). A sideways or rising stroke is a hairline; a stroke within about
/// 25 degrees of the axis is full.
const LIGHT: f64 = 0.2;
const FULL: f64 = 0.9;

/// The width profile of a stroke drawn with a pointed pen. The width is
/// `hairline` (a fraction of the pen width) where there is no pressure. It is
/// the full pen where the stroke travels along `axis` (the direction in which
/// a downstroke runs). `shade` sets how quickly the width changes along the
/// stroke (0 slow, 1 quick). Returns `None` when the stroke is too short to
/// travel (a dot is a dab of the pressed tip) or when the hairline is the
/// whole pen; the stroke is then drawn as before.
pub fn pressed_profile(
    skeleton: &BezPath,
    base: &WidthProfile,
    hairline: f64,
    shade: f64,
    pen_width: f64,
    axis: Vec2,
) -> Option<WidthProfile> {
    if pen_width <= 0.0 || hairline >= 1.0 || axis.hypot() < 1e-9 {
        return None;
    }
    let path = Samples::of(skeleton)?;
    let total = path.total();
    if total < pen_width * 0.5 {
        return None;
    }
    let axis = axis / axis.hypot();
    let n = path.points.len();
    let closed = path.points[0].distance(path.points[n - 1]) < 1e-6;
    let window = pen_width * 0.25;
    let raw: Vec<f64> = (0..n)
        .map(|i| {
            let (_, heading) = path.turn_and_heading(i, window);
            smooth((heading.dot(axis) - LIGHT) / (FULL - LIGHT))
        })
        .collect();
    // Each sample represents the arc halfway to its neighbours, so that uneven
    // sampling does not give one part of the stroke more weight than another.
    let spans: Vec<f64> = (0..n)
        .map(|i| {
            let before = if i > 0 {
                path.arcs[i - 1]
            } else {
                path.arcs[0]
            };
            let after = path.arcs[(i + 1).min(n - 1)];
            ((after - before) / 2.0).max(1e-6)
        })
        .collect();
    // The easing distance: how far along the stroke the nib takes to open or
    // close. A quick shade follows within a third of the pen width, a slow
    // one over one and a half pen widths.
    let reach = pen_width * (0.3 + 1.2 * (1.0 - shade.clamp(0.0, 1.0)));
    let gauss = |d: f64| (-0.5 * (d / reach).powi(2)).exp();
    // Past a free end, the code assumes that the pen runs on in the direction
    // it was going, so an end keeps its own pressure. A stroke that sets off
    // sideways into a downstroke starts as a hairline and swells. It does not
    // take the downstroke's weight at its very tip.
    let step = reach / 8.0;
    let beyond = |from_end: f64| -> f64 {
        (1..=24)
            .map(|k| gauss(from_end + step * f64::from(k)) * step)
            .sum()
    };
    let keys = (0..n)
        .map(|i| {
            let here = path.arcs[i];
            let (mut sum, mut weight) = (0.0, 0.0);
            for j in 0..n {
                let mut d = (path.arcs[j] - here).abs();
                if closed {
                    d = d.min(total - d);
                }
                if d > reach * 3.0 {
                    continue;
                }
                let w = gauss(d) * spans[j];
                sum += raw[j] * w;
                weight += w;
            }
            if !closed {
                for (end, from_end) in [(raw[0], here), (raw[n - 1], total - here)] {
                    let w = beyond(from_end);
                    sum += end * w;
                    weight += w;
                }
            }
            let pressure = if weight > 0.0 { sum / weight } else { raw[i] };
            let factor = hairline + (1.0 - hairline) * pressure;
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

// Why not the CLI or the UI: the CLI shows only whole outlines, where the easing and the
// hairline floor mix with everything else. These tests read the pressure at one point.
#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    const DOWN: Vec2 = Vec2::new(0.0, -1.0);

    fn at(profile: &WidthProfile, t: f64) -> f64 {
        width_at(profile, t)
    }

    #[test]
    fn a_downstroke_is_full_and_an_upstroke_is_a_hairline() {
        let down = BezPath::from_svg("M 0 600 L 0 0").expect("path");
        let up = BezPath::from_svg("M 0 0 L 0 600").expect("path");
        let side = BezPath::from_svg("M 0 0 L 600 0").expect("path");
        let w = WidthProfile::Uniform;
        let d = pressed_profile(&down, &w, 0.25, 0.5, 80.0, DOWN).expect("down");
        let u = pressed_profile(&up, &w, 0.25, 0.5, 80.0, DOWN).expect("up");
        let s = pressed_profile(&side, &w, 0.25, 0.5, 80.0, DOWN).expect("side");
        assert!((at(&d, 0.5) - 1.0).abs() < 1e-6, "{}", at(&d, 0.5));
        assert!((at(&u, 0.5) - 0.25).abs() < 1e-6, "{}", at(&u, 0.5));
        assert!((at(&s, 0.5) - 0.25).abs() < 1e-6, "{}", at(&s, 0.5));
    }

    #[test]
    fn the_swell_grows_over_the_ease_not_in_a_step() {
        // Up, then straight down: the width climbs over the turn.
        let path = BezPath::from_svg("M 0 0 L 0 600 L 1 0").expect("path");
        let p =
            pressed_profile(&path, &WidthProfile::Uniform, 0.2, 0.5, 80.0, DOWN).expect("profile");
        let near = [0.48, 0.5, 0.52].map(|t| at(&p, t));
        assert!(near[0] < near[1] && near[1] < near[2], "{near:?}");
        assert!(near[0] > 0.2 && near[2] < 1.0, "{near:?}");
        // A quick shade changes more sharply at a turn than a slow one.
        let quick =
            pressed_profile(&path, &WidthProfile::Uniform, 0.2, 1.0, 80.0, DOWN).expect("quick");
        assert!(
            at(&quick, 0.52) > near[2],
            "{} {}",
            at(&quick, 0.52),
            near[2]
        );
    }

    #[test]
    fn a_dot_is_left_alone() {
        let dot = BezPath::from_svg("M 0 0 L 0 1").expect("path");
        assert!(pressed_profile(&dot, &WidthProfile::Uniform, 0.2, 0.5, 80.0, DOWN).is_none());
    }
}
