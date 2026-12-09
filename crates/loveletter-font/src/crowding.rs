//! A glyph that crowds itself: a terminal, a bar or an arm drawn so close to
//! another part of the same letter that the white between them looks like a
//! crack, not a space ("S and З look too connected").
//!
//! The measure works on the outline. It finds the narrowest white between two
//! points of the contour that lie far apart along it. Two points near each
//! other along the outline form one corner or one crotch, not two parts that
//! crowd. The same holds for two points far apart along the outline when the
//! white between them only narrows into the point where the two sides meet
//! (two strokes of an ideograph meeting at a sharp angle).

use kurbo::{BezPath, PathEl, Point, Shape};

/// Curves are turned into polygons that stay this close to the curve, in
/// units.
const FLATTEN: f64 = 0.25;
/// The spacing of samples along the outline, as a fraction of the pen width.
const SAMPLE: f64 = 1.0 / 8.0;
/// Two points closer than this along the outline, as a fraction of the pen
/// width, belong to one corner or crotch. At three pen widths, a crotch
/// narrower than about 20 degrees would still measure under the crowding
/// line. Letters do not have such a crotch.
const ALONG: f64 = 3.0;

/// The narrowest white between two parts of one glyph.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Crowding {
    /// The width of the white, in units.
    pub width: f64,
    /// Its two sides and its middle.
    pub a: Point,
    pub b: Point,
    pub at: Point,
}

struct Sample {
    ring: usize,
    /// The polygon point that the sample lies after.
    index: usize,
    along: f64,
    p: Point,
}

/// How full of white a crotch is, compared with a slot as wide as its mouth.
/// The fill is the area divided by the length of the outline. A wedge that
/// narrows to a point has a fill of about a quarter of its mouth's width. A
/// slot of even width (two strokes running side by side, joined at one end)
/// has a fill of half its width.
const CROTCH_FILL: f64 = 0.35;

/// Whether the white between two samples of one ring is a crotch. In a
/// crotch, the outline between the samples (the shorter way round) runs into
/// the point where the two sides meet and back out. It never opens wider than
/// the white across.
///
/// Close that stretch of outline with the line between the samples, and look
/// at the area that it bounds:
///
/// - a wedge has an area of about the width across times a quarter of its
///   length;
/// - two strokes running side by side, joined at one end, bound a slot of
///   half (a crack all along);
/// - a crack between two parts of a letter (an arm short of its stem) bounds
///   a counter at least as tall as the stroke.
fn is_crotch(poly: &[Point], perimeter: f64, s: &Sample, t: &Sample, width: f64) -> bool {
    let n = poly.len();
    let (first, last, run) = if s.along <= t.along {
        (s, t, t.along - s.along)
    } else {
        (t, s, s.along - t.along)
    };
    // The way from `first` to `last` forward, or from `last` forward
    // round to `first`, whichever is shorter.
    let (from, to, length) = if run <= perimeter - run {
        (first, last, run)
    } else {
        (last, first, perimeter - run)
    };
    let mut points = vec![from.p];
    let mut i = (from.index + 1) % n;
    let end = (to.index + 1) % n;
    let mut guard = 0;
    while i != end && guard < n {
        points.push(poly[i]);
        i = (i + 1) % n;
        guard += 1;
    }
    points.push(to.p);
    let area = points
        .iter()
        .zip(points.iter().cycle().skip(1))
        .map(|(a, b)| a.x * b.y - b.x * a.y)
        .sum::<f64>()
        .abs()
        / 2.0;
    length > 0.0 && area / length <= width * CROTCH_FILL
}

/// An outline's winding number, computed as [`Shape::winding`] computes it
/// (the sum of the numbers of the segments). The difference is that it asks
/// only the segments that can count. A segment counts only for a point within
/// the height of its control points and not left of them all. The box of its
/// control points answers that without solving the curve. The result is the
/// same number at a fraction of the cost. This matters because the crowding
/// pass asks for it thousands of times on one outline.
struct Winding {
    /// Each segment on its own (an open path of one segment, whose winding
    /// number is that segment's), with the box of its control points.
    segments: Vec<(BezPath, kurbo::Rect)>,
}

impl Winding {
    /// A tiny margin past the box of the control points. A point inside the
    /// margin still asks the segment. So a curve that is evaluated a rounding
    /// error outside its own hull counts as it does for [`Shape::winding`].
    const SLACK: f64 = 1e-6;

    fn of(path: &BezPath) -> Winding {
        use kurbo::PathSeg;
        let segments = path
            .segments()
            .map(|seg| {
                let mut one = BezPath::new();
                let hull = match seg {
                    PathSeg::Line(l) => {
                        one.move_to(l.p0);
                        one.line_to(l.p1);
                        kurbo::Rect::from_points(l.p0, l.p1)
                    }
                    PathSeg::Quad(q) => {
                        one.move_to(q.p0);
                        one.quad_to(q.p1, q.p2);
                        kurbo::Rect::from_points(q.p0, q.p1).union_pt(q.p2)
                    }
                    PathSeg::Cubic(c) => {
                        one.move_to(c.p0);
                        one.curve_to(c.p1, c.p2, c.p3);
                        kurbo::Rect::from_points(c.p0, c.p1)
                            .union_pt(c.p2)
                            .union_pt(c.p3)
                    }
                };
                (one, hull.inflate(Self::SLACK, Self::SLACK))
            })
            .collect();
        Winding { segments }
    }

    fn winding(&self, p: Point) -> i32 {
        self.segments
            .iter()
            .filter(|(_, hull)| p.y >= hull.y0 && p.y <= hull.y1 && p.x >= hull.x0)
            .map(|(one, _)| one.winding(p))
            .sum()
    }
}

/// The narrowest white between two parts of the outline, when it is narrower
/// than `limit`. `None` otherwise.
pub(crate) fn narrowest_white(path: &BezPath, pen: f64, limit: f64) -> Option<Crowding> {
    let mut polygons: Vec<Vec<Point>> = Vec::new();
    kurbo::flatten(path.elements().iter().copied(), FLATTEN, |el| match el {
        PathEl::MoveTo(p) => polygons.push(vec![p]),
        PathEl::LineTo(p) => {
            if let Some(poly) = polygons.last_mut() {
                poly.push(p);
            }
        }
        _ => {}
    });
    polygons.retain(|p| p.len() >= 3);
    let step = (pen * SAMPLE).max(1.0);
    let mut samples = Vec::new();
    let mut perimeters = Vec::with_capacity(polygons.len());
    for (ring, poly) in polygons.iter().enumerate() {
        let n = poly.len();
        let mut along = 0.0;
        let mut next = 0.0;
        for i in 0..n {
            let (a, b) = (poly[i], poly[(i + 1) % n]);
            let len = (b - a).hypot();
            while next <= along + len {
                let t = if len > 0.0 { (next - along) / len } else { 0.0 };
                samples.push(Sample {
                    ring,
                    index: i,
                    along: next,
                    p: a.lerp(b, t),
                });
                next += step;
            }
            along += len;
        }
        perimeters.push(along);
    }
    let min_along = pen * ALONG;
    let ink = Winding::of(path);
    let mut best: Option<Crowding> = None;
    // Only samples closer than `limit` across can crowd. The samples are
    // sorted by x, and each is compared with the ones within `limit` to its
    // right.
    samples.sort_by(|a, b| a.p.x.total_cmp(&b.p.x));
    for i in 0..samples.len() {
        for j in (i + 1)..samples.len() {
            let (s, t) = (&samples[i], &samples[j]);
            if t.p.x - s.p.x >= limit {
                break;
            }
            let width = (s.p - t.p).hypot();
            if width < 1.0 || width >= limit || best.is_some_and(|b| width >= b.width) {
                continue;
            }
            if s.ring == t.ring {
                let d = (s.along - t.along).abs();
                if d.min(perimeters[s.ring] - d) < min_along {
                    continue;
                }
            }
            // The line between them must be white all the way across. Then
            // the two sides face each other over a gap, not through the stroke
            // between them.
            let white = [0.2, 0.5, 0.8]
                .iter()
                .all(|&k| ink.winding(s.p.lerp(t.p, k)) == 0);
            if white
                && !(s.ring == t.ring
                    && is_crotch(&polygons[s.ring], perimeters[s.ring], s, t, width))
            {
                best = Some(Crowding {
                    width,
                    a: s.p,
                    b: t.p,
                    at: s.p.midpoint(t.p),
                });
            }
        }
    }
    best
}

// Why not the CLI or the UI: the tests read the width of the white that the measure finds,
// and the review reports only where a crack is, after its own filters. The quick winding
// count is an inner speed-up that only a timing would show.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn path(d: &str) -> BezPath {
        BezPath::from_svg(d).unwrap()
    }

    #[test]
    fn an_arm_stopping_just_short_of_its_own_stem_is_a_crack() {
        // Two parts: a stem, and an arm whose end stops 8 short of it.
        let two = path("M 0 0 L 80 0 L 80 500 L 0 500 Z M 88 200 L 400 200 L 400 280 L 88 280 Z");
        let c = narrowest_white(&two, 80.0, 40.0).unwrap();
        assert!((c.width - 8.0).abs() < 1.5, "{c:?}");
    }

    #[test]
    fn a_corner_and_a_crotch_are_not_crowding() {
        // An L: its inner corner has white on both sides close together,
        // but along the outline they are one corner.
        let l = path("M 0 0 L 400 0 L 400 80 L 80 80 L 80 500 L 0 500 Z");
        assert!(narrowest_white(&l, 80.0, 40.0).is_none());
        // A V: its crotch narrows to nothing at the vertex.
        let v = path("M 0 500 L 200 0 L 400 500 L 320 500 L 200 200 L 80 500 Z");
        assert!(narrowest_white(&v, 80.0, 40.0).is_none());
    }

    #[test]
    fn a_long_sharp_crotch_is_one_crotch_and_a_slot_or_an_arm_short_of_its_stem_is_not() {
        // Two strokes meeting at about eight degrees. The white between them
        // stays under the crowding line for more than three pen widths along
        // the outline, yet it only narrows into the point where they meet.
        let v = path("M 0 -80 L 600 -80 L 600 0 L 0 0 L 600 84.3 L 588.9 163.5 L -11.1 79.2 Z");
        let sharp = narrowest_white(&v, 80.0, 28.0);
        assert!(sharp.is_none(), "{sharp:?}");
        // An arm joined to its stem at the top and stopping 8 short of it
        // lower down. The white between them is a crack, though one outline
        // runs round both.
        let r = path(
            "M 0 0 L 80 0 L 80 400 L 400 400 L 400 300 L 88 300 L 88 220 L 480 220 L 480 480 L 0 480 Z",
        );
        let crack = narrowest_white(&r, 80.0, 28.0);
        assert!(
            crack.is_some_and(|c| (c.width - 8.0).abs() < 1.5),
            "{crack:?}"
        );
        // Two bars side by side, 10 apart, joined by a stem at one end: a
        // slot of even width is a crack all along, not a crotch.
        let slot = path(
            "M 0 0 L 80 0 L 80 300 L 600 300 L 600 380 L 80 380 L 80 390 L 600 390 L 600 470 L 0 470 Z",
        );
        let crack = narrowest_white(&slot, 80.0, 28.0);
        assert!(
            crack.is_some_and(|c| (c.width - 10.0).abs() < 1.5),
            "{crack:?}"
        );
    }

    #[test]
    fn an_open_counter_is_not_crowding() {
        // A c-like shape with a generous mouth.
        let c = path("M 0 0 L 400 0 L 400 80 L 80 80 L 80 420 L 400 420 L 400 500 L 0 500 Z");
        assert!(narrowest_white(&c, 80.0, 40.0).is_none());
    }

    #[test]
    fn the_quick_winding_is_the_outlines_own() {
        // Unit: this is a speed-up of an inner step of the measure. The CLI
        // shows it only as time. At every point of a grid over curves, lines
        // and the points where they meet, the fast count must equal the
        // winding number that the outline itself reports.
        let o = path(
            "M 250 -10 C 390 -10 500 100 500 250 C 500 400 390 510 250 510 \
             C 110 510 0 400 0 250 C 0 100 110 -10 250 -10 Z \
             M 250 70 Q 80 70 80 250 Q 80 430 250 430 L 420 250 Z",
        );
        let quick = Winding::of(&o);
        for i in -4..=104 {
            for j in -4..=104 {
                let p = Point::new(f64::from(i) * 5.0, f64::from(j) * 5.0 - 10.0);
                assert_eq!(quick.winding(p), o.winding(p), "{p:?}");
            }
        }
    }
}
