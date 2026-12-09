//! Union of stroke bodies. Curves are flattened, i_overlay resolves overlaps
//! and self-intersections, and the polygons are refit to cubics.

use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::float::simplify::SimplifyShape;
use i_overlay::float::single::SingleFloatOverlay;
use kurbo::{BezPath, PathEl};

/// A closed polygon: outer ring first, holes after. Points in font units.
pub type Polygon = Vec<Vec<[f64; 2]>>;

pub(crate) fn flatten_rings(path: &BezPath, tolerance: f64) -> Vec<Vec<[f64; 2]>> {
    let mut rings: Vec<Vec<[f64; 2]>> = Vec::new();
    let mut current: Vec<[f64; 2]> = Vec::new();
    let push = |current: &mut Vec<[f64; 2]>, rings: &mut Vec<Vec<[f64; 2]>>| {
        if current.len() >= 3 {
            rings.push(std::mem::take(current));
        } else {
            current.clear();
        }
    };
    kurbo::flatten(path.elements().iter().copied(), tolerance, |el| match el {
        PathEl::MoveTo(p) => {
            push(&mut current, &mut rings);
            current.push([p.x, p.y]);
        }
        PathEl::LineTo(p) => {
            if current
                .last()
                .is_none_or(|l| (l[0] - p.x).abs() > 1e-9 || (l[1] - p.y).abs() > 1e-9)
            {
                current.push([p.x, p.y]);
            }
        }
        PathEl::ClosePath => push(&mut current, &mut rings),
        _ => {}
    });
    push(&mut current, &mut rings);
    rings
}

/// A ring smaller than this, in square units, is not part of the drawing. It
/// comes from rounding in the union where a stroke grazes itself (the tip of
/// the loop of み left a counter 1.5 units across). A rasteriser shows it as
/// a speck of white in the ink, or of ink in the white.
const SPECK_AREA: f64 = 1.0;

fn ring_area(ring: &[[f64; 2]]) -> f64 {
    let n = ring.len();
    (0..n)
        .map(|i| {
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum::<f64>()
        / 2.0
}

/// The polygons without the specks that a union leaves (see [`SPECK_AREA`]).
/// A polygon whose outer ring is a speck is removed, and so is a hole that
/// is a speck.
pub fn without_specks(mut polygons: Vec<Polygon>) -> Vec<Polygon> {
    polygons.retain(|polygon| {
        polygon
            .first()
            .is_some_and(|outer| ring_area(outer).abs() >= SPECK_AREA)
    });
    for polygon in &mut polygons {
        let mut first = true;
        polygon.retain(|ring| std::mem::take(&mut first) || ring_area(ring).abs() >= SPECK_AREA);
    }
    polygons
}

/// The polygons with every hole too small to read filled with ink. Such a hole is a speck
/// of white in a clot, where the ink of crowded strokes closes round a white that no
/// narrowing within the pen can open. The review reports it as a sliver, by the same two
/// measures: an area under a square of [`SPECK`](crate::outline_checks::SPECK) of the pen
/// width, or a mean thickness under [`THIN`](crate::outline_checks::THIN) of it.
pub fn without_unreadable_holes(mut polygons: Vec<Polygon>, pen: f64) -> Vec<Polygon> {
    let least_area = (pen * crate::outline_checks::SPECK).powi(2);
    let least_thickness = pen * crate::outline_checks::THIN;
    let readable = |ring: &[[f64; 2]]| {
        let area = ring_area(ring).abs();
        let n = ring.len();
        let perimeter: f64 = (0..n)
            .map(|i| {
                let (a, b) = (ring[i], ring[(i + 1) % n]);
                (b[0] - a[0]).hypot(b[1] - a[1])
            })
            .sum();
        area >= least_area && perimeter > 0.0 && 2.0 * area / perimeter >= least_thickness
    };
    for polygon in &mut polygons {
        let mut first = true;
        polygon.retain(|ring| std::mem::take(&mut first) || readable(ring));
    }
    polygons
}

/// Union every body. Each body is first resolved on its own with the
/// non-zero rule (so a stroke body's inner and outer rings become a ring
/// shape), then accumulated with a true union so orientation differences
/// between bodies can never cancel out.
///
/// The forms of one letter are drawn from the same strokes, except for an
/// end or two. So their unions run through the same bodies in the same order
/// before they differ. A join run unions about 14 bodies per form, and two
/// thirds of those steps (over half the points) start from a union that an
/// earlier form already made. The union of each step is kept, keyed by
/// exactly what it was made from (see `steps`), and a later form continues
/// from it. The result is the same as the steps would make again.
pub fn union(bodies: &[BezPath], tolerance: f64) -> Vec<Polygon> {
    let mut acc: std::sync::Arc<Vec<Polygon>> = Default::default();
    // The number of the kept step that `acc` holds, when it holds one.
    let mut made_by: Option<u64> = None;
    for body in bodies {
        let rings = flatten_rings(body, tolerance);
        if rings.is_empty() {
            continue;
        }
        let step = steps::Step::new(made_by, tolerance, rings);
        if let Some((id, kept)) = steps::get(&step) {
            (acc, made_by) = (kept, Some(id));
            continue;
        }
        let resolved: Vec<Polygon> = step.rings().simplify_shape(FillRule::NonZero);
        acc = std::sync::Arc::new(if acc.is_empty() {
            resolved
        } else {
            acc.overlay(&resolved, OverlayRule::Union, FillRule::NonZero)
        });
        made_by = steps::keep(step, &acc);
    }
    std::sync::Arc::unwrap_or_clone(acc)
}

/// The unions that [`union`] made recently, one step at a time. Each step is
/// keyed by the step before it (the number of the kept union that it started
/// from) and by the rings of the body that it added. The keys are compared
/// bit for bit, so a step is reused only when it was made from exactly the
/// same input. Numbers are never given out twice, so a step whose start was
/// dropped is never mistaken for another step. Two generations are kept,
/// each holding up to `BYTES` of points. When the newer one is full, the
/// older one is dropped, so the steps of recently drawn forms stay.
mod steps {
    use std::collections::HashMap;
    use std::hash::{DefaultHasher, Hash, Hasher};
    use std::sync::{Arc, Mutex, OnceLock};

    use super::Polygon;

    /// The points that a generation holds, in bytes. A join run on a large
    /// font reuses most of its steps within a few thousand steps of where
    /// they were made. On Lords Connected, the family run retires 422 G
    /// instructions with no steps kept, 371 G with generations of 16 MB,
    /// 363 G with 32 MB, and 361 G with 48 MB.
    const BYTES: usize = 32 << 20;

    pub(super) struct Step {
        after: Option<u64>,
        tolerance: u64,
        rings: Vec<Vec<[f64; 2]>>,
        hash: u64,
    }

    impl Step {
        pub(super) fn new(after: Option<u64>, tolerance: f64, rings: Vec<Vec<[f64; 2]>>) -> Step {
            let mut h = DefaultHasher::new();
            after.hash(&mut h);
            tolerance.to_bits().hash(&mut h);
            for ring in &rings {
                ring.len().hash(&mut h);
                for p in ring {
                    p[0].to_bits().hash(&mut h);
                    p[1].to_bits().hash(&mut h);
                }
            }
            Step {
                after,
                tolerance: tolerance.to_bits(),
                rings,
                hash: h.finish(),
            }
        }

        pub(super) fn rings(&self) -> &Vec<Vec<[f64; 2]>> {
            &self.rings
        }

        fn same(&self, other: &Step) -> bool {
            let same_ring = |a: &Vec<[f64; 2]>, b: &Vec<[f64; 2]>| {
                a.len() == b.len()
                    && a.iter().zip(b).all(|(p, q)| {
                        p[0].to_bits() == q[0].to_bits() && p[1].to_bits() == q[1].to_bits()
                    })
            };
            self.after == other.after
                && self.tolerance == other.tolerance
                && self.rings.len() == other.rings.len()
                && self
                    .rings
                    .iter()
                    .zip(&other.rings)
                    .all(|(a, b)| same_ring(a, b))
        }

        fn bytes(&self, made: &[Polygon]) -> usize {
            let points: usize = self.rings.iter().map(Vec::len).sum::<usize>()
                + made.iter().flatten().map(Vec::len).sum::<usize>();
            points * std::mem::size_of::<[f64; 2]>() + 64
        }
    }

    struct Kept {
        step: Step,
        id: u64,
        made: Arc<Vec<Polygon>>,
    }

    #[derive(Default)]
    struct Generation {
        steps: HashMap<u64, Vec<Kept>>,
        bytes: usize,
    }

    impl Generation {
        fn find(&self, step: &Step) -> Option<(u64, Arc<Vec<Polygon>>)> {
            self.steps
                .get(&step.hash)?
                .iter()
                .find(|k| k.step.same(step))
                .map(|k| (k.id, k.made.clone()))
        }
    }

    #[derive(Default)]
    struct Memory {
        newer: Generation,
        older: Generation,
        next_id: u64,
    }

    fn memory() -> &'static Mutex<Memory> {
        static MEMORY: OnceLock<Mutex<Memory>> = OnceLock::new();
        MEMORY.get_or_init(Default::default)
    }

    pub(super) fn get(step: &Step) -> Option<(u64, Arc<Vec<Polygon>>)> {
        let kept = memory().lock().ok()?;
        kept.newer.find(step).or_else(|| kept.older.find(step))
    }

    /// Keep `made`, the union that `step` makes, and give it its number.
    /// `None` when the memory is not available (the cache is only ever a
    /// shortcut).
    pub(super) fn keep(step: Step, made: &Arc<Vec<Polygon>>) -> Option<u64> {
        let bytes = step.bytes(made);
        let mut kept = memory().lock().ok()?;
        let memory = &mut *kept;
        if memory.newer.bytes + bytes > BYTES {
            memory.older = std::mem::take(&mut memory.newer);
        }
        let id = memory.next_id;
        memory.next_id += 1;
        memory.newer.bytes += bytes;
        memory.newer.steps.entry(step.hash).or_default().push(Kept {
            step,
            id,
            made: made.clone(),
        });
        Some(id)
    }
}

/// Keep only the part of `body` inside `rect`, as one path holding every
/// resulting ring, so a later non-zero union still sees holes as holes.
pub fn clip(body: &BezPath, rect: kurbo::Rect, tolerance: f64, accuracy: f64) -> Option<BezPath> {
    let window = vec![
        [rect.x0, rect.y0],
        [rect.x1, rect.y0],
        [rect.x1, rect.y1],
        [rect.x0, rect.y1],
    ];
    overlay_with(body, &window, OverlayRule::Intersect, tolerance, accuracy)
}

fn overlay_with(
    body: &BezPath,
    region: &[[f64; 2]],
    rule: OverlayRule,
    tolerance: f64,
    accuracy: f64,
) -> Option<BezPath> {
    let rings = flatten_rings(body, tolerance);
    if rings.is_empty() {
        return None;
    }
    let resolved: Vec<Polygon> = rings.simplify_shape(FillRule::NonZero);
    let window: Vec<Polygon> = vec![vec![region.to_vec()]];
    let kept = resolved.overlay(&window, rule, FillRule::NonZero);
    let mut out = BezPath::new();
    for polygon in &kept {
        for ring in refit(polygon, accuracy, None) {
            out.extend(ring.elements().iter().copied());
        }
    }
    (!out.elements().is_empty()).then_some(out)
}

/// Turn one polygon (outer ring plus holes) into one closed Bézier path per
/// ring, the way a type designer draws it: on-curve points at the corners,
/// at the ends of straight runs and at the extrema (horizontal and vertical
/// tangents), smooth cubics between them, each within `accuracy` font units
/// of the ring. Every ring keeps its turning direction, so holes stay holes.
///
/// This code does not use kurbo's `simplify_bezpath`. With its default
/// options any turn over about 0.06° counts as a corner. Every vertex of a
/// flattened ring is then a corner, and the fit returns the polygon:
/// hundreds of lines per letter.
///
/// `pen` is the pen width that the outline was drawn with, when the caller
/// knows it. The spike pass then drops a reversal thinner than a pen. `None`
/// keeps the pass that does not depend on the pen (for a ring refit by
/// another path, such as an offset).
pub fn refit(polygon: &Polygon, accuracy: f64, pen: Option<f64>) -> Vec<BezPath> {
    polygon
        .iter()
        .filter_map(|ring| fit::ring(ring, accuracy, pen))
        .collect()
}

/// The same contour drawn at several weights (each a closed path starting
/// at the same place on the letter), refit alike: one on-curve structure,
/// curves where the drawing curves, each within `accuracy` of its own
/// drawing. `None` when the drawings do not share their corners and extrema.
pub(crate) fn refit_alike(paths: &[BezPath], accuracy: f64) -> Option<Vec<BezPath>> {
    let rings: Vec<Vec<[f64; 2]>> = paths
        .iter()
        .map(|p| {
            let mut rings = flatten_rings(p, 0.05);
            (rings.len() == 1).then(|| rings.remove(0))
        })
        .collect::<Option<_>>()?;
    fit::rings_alike(&rings, accuracy)
}

/// The curve fit behind `refit`: split a flattened ring at its real corners,
/// straight runs and extrema, then fit each run with as few cubics as the
/// accuracy allows (Schneider's least-squares fit with fixed end tangents).
mod fit {
    use kurbo::{BezPath, CubicBez, ParamCurve, ParamCurveDeriv, Point, Vec2};

    /// A turn this sharp at one vertex is a corner whatever its neighbours do.
    const SHARP_DEG: f64 = 25.0;
    /// A turn over this is a corner when the vertices beside it barely turn:
    /// a flattened curve spreads its turning evenly, a corner concentrates it.
    const CORNER_DEG: f64 = 12.0;
    /// A reversal (a turn past 90°) this shallow is a candidate for the
    /// sliver a shallow crossing leaves; a steeper one is a real corner.
    const SHALLOW_REVERSAL_DEG: f64 = 100.0;

    #[derive(Clone, Copy, PartialEq)]
    enum Kind {
        /// A point the fit passes near, not an on-curve point.
        Plain,
        /// An on-curve point where the outline turns.
        Corner,
        /// An on-curve point the outline passes through smoothly, with its
        /// tangent (unit, in the ring's direction of travel).
        Smooth(Vec2),
    }

    #[derive(Clone, Copy)]
    struct Node {
        p: Point,
        kind: Kind,
    }

    fn turn_deg(a: Point, b: Point, c: Point) -> f64 {
        let (u, v) = (b - a, c - b);
        u.cross(v).atan2(u.dot(v)).abs().to_degrees()
    }

    pub(super) fn ring(ring: &[[f64; 2]], accuracy: f64, pen: Option<f64>) -> Option<BezPath> {
        let accuracy = accuracy.max(1e-3);
        let pts = dedupe(ring, accuracy * 0.2, pen);
        if pts.len() < 3 {
            return None;
        }
        let nodes = classify(&pts, accuracy, true);
        let mut splits: Vec<usize> = (0..nodes.len())
            .filter(|&i| nodes[i].kind != Kind::Plain)
            .collect();
        let mut nodes = nodes;
        if splits.is_empty() {
            let n = nodes.len();
            let t = centre_tangent(nodes[n - 1].p, nodes[0].p, nodes[1].p);
            nodes[0].kind = Kind::Smooth(t);
            splits.push(0);
        }
        let n = nodes.len();
        let mut path = BezPath::new();
        path.move_to(nodes[splits[0]].p);
        for k in 0..splits.len() {
            let from = splits[k];
            let to = splits[(k + 1) % splits.len()];
            let len = if to > from { to - from } else { to + n - from };
            let run: Vec<Node> = (0..=len).map(|j| nodes[(from + j) % n]).collect();
            fit_run(&run, accuracy, &mut path);
        }
        path.close_path();
        Some(path)
    }

    /// The ring without repeated points or a repeated closing point.
    fn dedupe(ring: &[[f64; 2]], min_step: f64, pen: Option<f64>) -> Vec<Point> {
        let mut kept: Vec<Point> = Vec::with_capacity(ring.len());
        for p in ring {
            let p = Point::new(p[0], p[1]);
            if kept.last().is_some_and(|l| l.distance(p) < min_step) {
                continue;
            }
            kept.push(p);
        }
        while kept.len() > 1
            && let (Some(first), Some(last)) = (kept.first(), kept.last())
            && first.distance(*last) < min_step
        {
            kept.pop();
        }
        drop_spikes(&mut kept, min_step, pen);
        kept
    }

    /// Drop vertices that add no area:
    ///
    /// - points within `min_step` of the line through their neighbours: the
    ///   seams where the boolean cut a straight edge, and their jitter, which
    ///   would otherwise count as corners and extrema;
    /// - the tips of antennas, where the ring runs out and back along itself.
    ///   The boolean leaves these where two bodies graze. Such a tip has no
    ///   ink, and keeping it would fold the fitted outline over.
    ///
    /// With `pen` known, the pass also drops a shallow reversal: a turn past
    /// 90° but not past [`SHALLOW_REVERSAL_DEG`], whose bend spans less than
    /// half a pen. It is the sliver that the boolean leaves where two strokes
    /// cross at a shallow angle, and it is thinner than a pen. A genuine
    /// corner stays: it is either a steeper turn (a crotch, over
    /// [`SHALLOW_REVERSAL_DEG`]) or it spans the stroke (its chord is about
    /// the pen width).
    ///
    /// Each pass walks the ring once and drops a vertex as soon as it is
    /// found off, so the next vertex is judged against the one before the
    /// dropped one. The ring is kept as a list linked both ways, so a drop
    /// costs nothing: taking each vertex out of a vector moved the rest of
    /// it, and that copying was most of the fit's time on a densely
    /// flattened ring.
    fn drop_spikes(pts: &mut Vec<Point>, min_step: f64, pen: Option<f64>) {
        const NONE: usize = usize::MAX;
        let flat = min_step;
        let n = pts.len();
        // The vertices still in the ring, in order: `head` to `tail` along
        // `next`, and back along `prev`. The ring closes from `tail` to `head`.
        let mut next: Vec<usize> = (1..=n).map(|i| if i == n { NONE } else { i }).collect();
        let mut prev: Vec<usize> = (0..n).map(|i| if i == 0 { NONE } else { i - 1 }).collect();
        let (mut head, mut tail, mut count) = (0, n.wrapping_sub(1), n);
        let mut changed = true;
        while changed && count > 3 {
            changed = false;
            let mut at = head;
            while at != NONE && count > 3 {
                let before = if prev[at] == NONE { tail } else { prev[at] };
                let after = if next[at] == NONE { head } else { next[at] };
                let (a, b, c) = (pts[before], pts[at], pts[after]);
                let chord = c - a;
                let len = chord.hypot();
                let dot = (b - a).dot(c - b);
                let off = if len < min_step {
                    // Out and straight back: the tip of an antenna.
                    dot < 0.0
                } else {
                    // An extreme point stays: dropping it would shave the
                    // top or the side of the letter, however little. (Not
                    // the tip of an antenna, where the travel turns back.)
                    let extreme = dot > 0.0
                        && ((b.y - a.y) * (c.y - b.y) < 0.0 || (b.x - a.x) * (c.x - b.x) < 0.0);
                    let sliver = pen.is_some_and(|pen| {
                        dot < 0.0 && turn_deg(a, b, c) < SHALLOW_REVERSAL_DEG && len < pen * 0.5
                    });
                    sliver || (!extreme && (b - a).cross(chord).abs() / len < flat)
                };
                let following = next[at];
                if off {
                    match prev[at] {
                        NONE => head = following,
                        p => next[p] = following,
                    }
                    match following {
                        NONE => tail = prev[at],
                        f => prev[f] = prev[at],
                    }
                    count -= 1;
                    changed = true;
                }
                at = following;
            }
        }
        if count < n {
            let mut kept = Vec::with_capacity(count);
            let mut at = head;
            while at != NONE {
                kept.push(pts[at]);
                at = next[at];
            }
            *pts = kept;
        }
    }

    /// Mark corners, the ends of straight runs and the extrema, inserting a
    /// point where an extremum falls between two vertices.
    /// `lines` marks the ends of straight runs as on-curve points; a fit
    /// shared between weights leaves them out, since a run straight at one
    /// weight may be a long flat curve at another.
    fn classify(pts: &[Point], accuracy: f64, lines: bool) -> Vec<Node> {
        let n = pts.len();
        let at = |i: usize| pts[i % n];
        let prev = |i: usize| (i + n - 1) % n;
        let seg_len: Vec<f64> = (0..n).map(|k| at(k).distance(at(k + 1))).collect();
        let turn: Vec<f64> = (0..n)
            .map(|i| turn_deg(at(prev(i)), at(i), at(i + 1)))
            .collect();
        // A flattened curve gives segments of even length; a segment much
        // longer than a neighbour and long in itself is a straight run of the
        // exact outline (a curve flat enough to flatten to a piece that long
        // is within the flattening of a line). Two such runs meeting without
        // a corner are a gentle curve flattened, not two lines.
        let long = 120.0 * accuracy;
        let mut line: Vec<bool> = (0..n)
            .map(|k| {
                let l = seg_len[k];
                lines && l >= long && l >= 3.0 * seg_len[prev(k)].min(seg_len[(k + 1) % n])
            })
            .collect();
        let gentle: Vec<usize> = (0..n)
            .filter(|&i| line[prev(i)] && line[i] && turn[i] < CORNER_DEG)
            .collect();
        for i in gentle {
            line[prev(i)] = false;
            line[i] = false;
        }
        let mut nodes: Vec<Node> = pts
            .iter()
            .map(|&p| Node {
                p,
                kind: Kind::Plain,
            })
            .collect();
        for i in 0..n {
            let beside = turn[prev(i)].max(turn[(i + 1) % n]);
            let at_line = line[i] || line[prev(i)];
            let corner = turn[i] >= SHARP_DEG
                || (turn[i] >= CORNER_DEG && (at_line || beside < 0.5 * turn[i]));
            if corner {
                nodes[i].kind = Kind::Corner;
            } else if line[i] {
                nodes[i].kind = Kind::Smooth((at(i + 1) - at(i)).normalize());
            } else if line[prev(i)] {
                nodes[i].kind = Kind::Smooth((at(i) - at(prev(i))).normalize());
            }
        }
        // Extrema: where the direction of travel reverses in x or in y by
        // more than one unit (jitter along a near-straight edge does not
        // count). The
        // on-curve point goes at the apex of the parabola through the vertex
        // and its neighbours, with an exactly horizontal or vertical tangent.
        let mut inserts: Vec<(usize, Node)> = Vec::new();
        for axis in [1usize, 0] {
            let coord = |p: Point| if axis == 1 { p.y } else { p.x };
            for i in turning_points(pts, coord, 4.0 * accuracy) {
                if nodes[i].kind != Kind::Plain {
                    continue;
                }
                let (a, b, c) = (at(prev(i)), at(i), at(i + 1));
                let strict = (coord(b) - coord(a)) * (coord(c) - coord(b)) < 0.0;
                match apex(a, b, c, axis).filter(|_| strict) {
                    // Where the vertex's neighbours lie far apart on one side
                    // (a short step onto a long, nearly level edge), the
                    // parabola through the three bows far past the ring. The
                    // vertex itself is then the extremum: an apex several units
                    // off the ring would draw the edge bowed in or out.
                    Some((_, p, tangent)) if off_ring(a, b, c, p) > accuracy => {
                        nodes[i] = Node {
                            p: b,
                            kind: Kind::Smooth(tangent),
                        };
                    }
                    Some((t, p, tangent)) => {
                        let node = Node {
                            p,
                            kind: Kind::Smooth(tangent),
                        };
                        if t.abs() < 1e-3 * a.distance(c).max(1e-9) {
                            nodes[i] = node;
                        } else if t < 0.0 {
                            inserts.push((prev(i), node));
                        } else {
                            inserts.push((i, node));
                        }
                    }
                    None => {
                        // On a level run: the tangent lies along the run.
                        let along = if axis == 1 { c.x - a.x } else { c.y - a.y };
                        if along.abs() > 1e-9 {
                            let t = if axis == 1 {
                                Vec2::new(along.signum(), 0.0)
                            } else {
                                Vec2::new(0.0, along.signum())
                            };
                            nodes[i].kind = Kind::Smooth(t);
                        }
                    }
                }
            }
        }
        // Insert after vertex `k`, highest index first, so that the earlier
        // indices stay valid.
        inserts.sort_by_key(|(k, _)| std::cmp::Reverse(*k));
        for (k, node) in inserts {
            nodes.insert(k + 1, node);
        }
        drop_crowded_extrema(&mut nodes, accuracy);
        nodes
    }

    /// Where `coord` turns back along the closed ring, each turn at least
    /// `h` deep on both sides: the highest and lowest points between them.
    fn turning_points(pts: &[Point], coord: impl Fn(Point) -> f64, h: f64) -> Vec<usize> {
        let n = pts.len();
        let c = |i: usize| coord(pts[i % n]);
        let Some(start) = (0..n).max_by(|&a, &b| c(a).total_cmp(&c(b))) else {
            return Vec::new();
        };
        let mut out = vec![start];
        let mut falling = true;
        let mut cand = start;
        for step in 1..=n {
            let i = (start + step) % n;
            if falling {
                if c(i) < c(cand) {
                    cand = i;
                } else if c(i) > c(cand) + h {
                    out.push(cand);
                    falling = false;
                    cand = i;
                }
            } else if c(i) > c(cand) {
                cand = i;
            } else if c(i) < c(cand) - h {
                out.push(cand);
                falling = true;
                cand = i;
            }
        }
        out.sort_unstable();
        out.dedup();
        out
    }

    /// How far `p` lies from the two edges a→b and b→c of the ring.
    fn off_ring(a: Point, b: Point, c: Point, p: Point) -> f64 {
        use kurbo::ParamCurveNearest;
        kurbo::Line::new(a, b)
            .nearest(p, 1e-9)
            .distance_sq
            .min(kurbo::Line::new(b, c).nearest(p, 1e-9).distance_sq)
            .sqrt()
    }

    /// An extremum very close to another on-curve point adds a point and a
    /// sliver of curve for nothing: the neighbour already fixes that place.
    fn drop_crowded_extrema(nodes: &mut [Node], accuracy: f64) {
        let n = nodes.len();
        let near = 4.0 * accuracy;
        for i in 0..n {
            if !matches!(nodes[i].kind, Kind::Smooth(_)) {
                continue;
            }
            let crowded = [(i + n - 1) % n, (i + 1) % n].iter().any(|&j| {
                matches!(nodes[j].kind, Kind::Corner) && nodes[j].p.distance(nodes[i].p) < near
            });
            if crowded {
                nodes[i].kind = Kind::Plain;
            }
        }
    }

    /// The apex in `axis` of the parabola through `a`, `b`, `c` (parameter by
    /// chord length, `b` at zero): its parameter, point and unit tangent.
    fn apex(a: Point, b: Point, c: Point, axis: usize) -> Option<(f64, Point, Vec2)> {
        let (ta, tc) = (-a.distance(b), b.distance(c));
        let quad = |fa: f64, fb: f64, fc: f64| {
            // f(t) = fb + c1 t + c2 t²
            let (ya, yc) = (fa - fb, fc - fb);
            let det = ta * tc * (tc - ta);
            if det.abs() < 1e-12 {
                return None;
            }
            let c2 = (yc * ta - ya * tc) / det;
            let c1 = (ya * tc * tc - yc * ta * ta) / det;
            Some((c1, c2))
        };
        let (xc1, xc2) = quad(a.x, b.x, c.x)?;
        let (yc1, yc2) = quad(a.y, b.y, c.y)?;
        let (c1, c2) = if axis == 1 { (yc1, yc2) } else { (xc1, xc2) };
        if c2.abs() < 1e-12 {
            return None;
        }
        let t = (-c1 / (2.0 * c2)).clamp(ta, tc);
        let p = Point::new(b.x + xc1 * t + xc2 * t * t, b.y + yc1 * t + yc2 * t * t);
        let along = if axis == 1 {
            xc1 + 2.0 * xc2 * t
        } else {
            yc1 + 2.0 * yc2 * t
        };
        if along.abs() < 1e-9 {
            return None;
        }
        let tangent = if axis == 1 {
            Vec2::new(along.signum(), 0.0)
        } else {
            Vec2::new(0.0, along.signum())
        };
        Some((t, p, tangent))
    }

    /// Tangent at `b` of the parabola through `a`, `b`, `c`, along a→c.
    fn centre_tangent(a: Point, b: Point, c: Point) -> Vec2 {
        let (da, dc) = (a.distance(b).max(1e-9), b.distance(c).max(1e-9));
        let d = (b - a) * (dc / (da * (da + dc))) + (c - b) * (da / (dc * (da + dc)));
        unit_or(d, c - a)
    }

    fn unit_or(v: Vec2, fallback: Vec2) -> Vec2 {
        if v.hypot() > 1e-12 {
            v.normalize()
        } else if fallback.hypot() > 1e-12 {
            fallback.normalize()
        } else {
            Vec2::new(1.0, 0.0)
        }
    }

    /// The tangent leaving `pts[0]` along the run, from a parabola through
    /// the corner and two points a little way along.
    fn one_sided(pts: &[Point], accuracy: f64) -> Vec2 {
        let q0 = pts[0];
        let step = 4.0 * accuracy;
        let mut picked: Vec<Point> = Vec::with_capacity(2);
        let mut walked = 0.0;
        let mut want = step;
        for w in pts.windows(2) {
            walked += w[0].distance(w[1]);
            if walked >= want {
                picked.push(w[1]);
                want = walked + step;
                if picked.len() == 2 {
                    break;
                }
            }
        }
        match picked.as_slice() {
            [q1, q2] => {
                let (s1, s2) = (q0.distance(*q1), q0.distance(*q2));
                if s2 - s1 < 1e-9 {
                    return unit_or(*q1 - q0, pts[pts.len() - 1] - q0);
                }
                // Derivative at 0 of the parabola through (0,q0) (s1,q1) (s2,q2).
                let d = (q0.to_vec2() * (-(s1 + s2) / (s1 * s2)))
                    + q1.to_vec2() * (s2 / (s1 * (s2 - s1)))
                    - q2.to_vec2() * (s1 / (s2 * (s2 - s1)));
                unit_or(d, *q1 - q0)
            }
            [q1] => unit_or(*q1 - q0, pts[pts.len() - 1] - q0),
            _ => unit_or(pts[pts.len() - 1] - q0, pts[1] - q0),
        }
    }

    /// The tangents with which a run leaves its start and enters its end
    /// (the end tangent points back into the run), and whether the run is
    /// straight.
    fn run_ends(run: &[Node], pts: &[Point], accuracy: f64) -> (Vec2, Vec2, bool) {
        let last = pts.len() - 1;
        let chord = pts[last] - pts[0];
        let start = match run[0].kind {
            Kind::Smooth(t) => t,
            _ => one_sided(pts, accuracy),
        };
        let end = match run[last].kind {
            Kind::Smooth(t) => -t,
            _ => {
                let back: Vec<Point> = pts.iter().rev().copied().collect();
                one_sided(&back, accuracy)
            }
        };
        // A run within half the accuracy of its chord is a line, unless a
        // smooth end leaves it at an angle (the run is then the flat start of
        // a curve). A corner's own tangent estimate does not count against a
        // line: on a short straight edge, that estimate measures the
        // boolean's rounding, not a curve.
        let along = |t: Vec2, c: Vec2| t.cross(c).abs() <= 0.18 * t.dot(c).abs() && t.dot(c) > 0.0;
        let smooth_along =
            |kind: Kind, t: Vec2| !matches!(kind, Kind::Smooth(_)) || along(t, chord);
        let line = pts.len() == 2
            || (smooth_along(run[0].kind, start)
                && smooth_along(run[last].kind, -end)
                && straight(pts, accuracy));
        (start, end, line)
    }

    /// Fit one run between two on-curve points and append it to `path`.
    fn fit_run(run: &[Node], accuracy: f64, path: &mut BezPath) {
        let pts: Vec<Point> = run.iter().map(|n| n.p).collect();
        let (start, end, line) = run_ends(run, &pts, accuracy);
        if line {
            path.line_to(pts[pts.len() - 1]);
            return;
        }
        let mut cubics = Vec::new();
        cubic_fit(&pts, start, end, accuracy, &mut cubics, 0);
        for c in cubics {
            path.curve_to(c.p1, c.p2, c.p3);
        }
    }

    /// The same contour drawn at several weights, fitted alike: one on-curve
    /// point structure for all, each within `accuracy` of its own ring, so a
    /// variable font can interpolate them. `None` when the rings do not share
    /// their corners and extrema; the caller then needs another way.
    pub(super) fn rings_alike(rings: &[Vec<[f64; 2]>], accuracy: f64) -> Option<Vec<BezPath>> {
        let accuracy = accuracy.max(1e-3);
        let mut rings_nodes: Vec<Vec<Node>> = Vec::with_capacity(rings.len());
        for ring in rings {
            let begin = Point::new(ring.first()?[0], ring.first()?[1]);
            let pts = dedupe(ring, accuracy * 0.2, None);
            if pts.len() < 3 {
                return None;
            }
            let mut nodes = classify(&pts, accuracy, false);
            // Every ring starts where its contour did (the same place at
            // every weight), so the on-curve point nearest it comes first.
            let first = (0..nodes.len())
                .filter(|&i| nodes[i].kind != Kind::Plain)
                .min_by(|&a, &b| {
                    nodes[a]
                        .p
                        .distance(begin)
                        .total_cmp(&nodes[b].p.distance(begin))
                })?;
            nodes.rotate_left(first);
            rings_nodes.push(nodes);
        }
        // The weights need not agree on every corner and extremum (an edge
        // that leans back has an extremum at one weight and not another).
        // The on-curve points are paired by their position along the ring.
        // Where a weight lacks one, a smooth point is added to that weight at
        // that position.
        let slots = pair_points(&rings_nodes);
        let mut drawn: Vec<(Vec<Node>, Vec<usize>)> = Vec::with_capacity(rings.len());
        for (k, nodes) in rings_nodes.into_iter().enumerate() {
            let nodes = with_points_at(nodes, &slots, k);
            let splits: Vec<usize> = (0..nodes.len())
                .filter(|&i| nodes[i].kind != Kind::Plain)
                .collect();
            drawn.push((nodes, splits));
        }
        let count = drawn.first()?.1.len();
        if drawn
            .iter()
            .any(|(_, s)| s.len() != count || s.first() != Some(&0))
        {
            return None;
        }
        let mut paths: Vec<BezPath> = drawn
            .iter()
            .map(|(nodes, s)| {
                let mut path = BezPath::new();
                path.move_to(nodes[s[0]].p);
                path
            })
            .collect();
        for k in 0..count {
            let runs: Vec<Vec<Node>> = drawn
                .iter()
                .map(|(nodes, s)| {
                    let n = nodes.len();
                    let (from, to) = (s[k], s[(k + 1) % count]);
                    let len = if to > from { to - from } else { to + n - from };
                    (0..=len).map(|j| nodes[(from + j) % n]).collect()
                })
                .collect();
            let pts: Vec<Vec<Point>> = runs
                .iter()
                .map(|r| r.iter().map(|n| n.p).collect())
                .collect();
            let ends: Vec<(Vec2, Vec2, bool)> = runs
                .iter()
                .zip(&pts)
                .map(|(r, p)| run_ends(r, p, accuracy))
                .collect();
            if ends.iter().all(|e| e.2) {
                for (path, p) in paths.iter_mut().zip(&pts) {
                    path.line_to(p[p.len() - 1]);
                }
                continue;
            }
            let t0: Vec<Vec2> = ends.iter().map(|e| e.0).collect();
            let t1: Vec<Vec2> = ends.iter().map(|e| e.1).collect();
            let mut out: Vec<Vec<CubicBez>> = vec![Vec::new(); pts.len()];
            joint_fit(pts, &t0, &t1, accuracy, &mut out, 0);
            for (path, cubics) in paths.iter_mut().zip(out) {
                for c in cubics {
                    path.curve_to(c.p1, c.p2, c.p3);
                }
            }
        }
        for path in &mut paths {
            path.close_path();
        }
        Some(paths)
    }

    /// Where each on-curve point sits along its ring, from the first, as a
    /// fraction of the ring's length.
    fn shares(nodes: &[Node]) -> Vec<f64> {
        let n = nodes.len();
        let mut acc = vec![0.0; n + 1];
        for i in 0..n {
            acc[i + 1] = acc[i] + nodes[i].p.distance(nodes[(i + 1) % n].p);
        }
        let total = acc[n].max(1e-9);
        acc.truncate(n);
        acc.iter().map(|a| a / total).collect()
    }

    /// The on-curve points of every weight paired into slots: for each slot,
    /// its fraction along the ring in each weight that has it.
    fn pair_points(rings: &[Vec<Node>]) -> Vec<Vec<Option<f64>>> {
        const UNPAIRED: f64 = 2.0;
        let on_curve = |nodes: &[Node]| -> Vec<(f64, Vec2)> {
            let share = shares(nodes);
            let n = nodes.len();
            (0..n)
                .filter(|&i| nodes[i].kind != Kind::Plain)
                .map(|i| {
                    let dir = match nodes[i].kind {
                        Kind::Smooth(t) => t,
                        _ => unit_or(nodes[(i + 1) % n].p - nodes[i].p, Vec2::new(1.0, 0.0)),
                    };
                    (share[i], dir)
                })
                .collect()
        };
        let weights = rings.len();
        let mut slots: Vec<(f64, Vec2, Vec<Option<f64>>)> = on_curve(&rings[0])
            .into_iter()
            .map(|(f, d)| {
                let mut at = vec![None; weights];
                at[0] = Some(f);
                (f, d, at)
            })
            .collect();
        for (k, nodes) in rings.iter().enumerate().skip(1) {
            let points = on_curve(nodes);
            let (n, m) = (slots.len(), points.len());
            let pair = |i: usize, j: usize| {
                let (f, d, _) = &slots[i];
                let (g, e) = points[j];
                (f - g).abs() / 0.02 + d.dot(e).clamp(-1.0, 1.0).acos().to_degrees() / 30.0
            };
            let mut cost = vec![vec![f64::INFINITY; m + 1]; n + 1];
            cost[0][0] = 0.0;
            for i in 0..=n {
                for j in 0..=m {
                    let here = cost[i][j];
                    if i < n && j < m {
                        cost[i + 1][j + 1] = cost[i + 1][j + 1].min(here + pair(i, j));
                    }
                    if i < n {
                        cost[i + 1][j] = cost[i + 1][j].min(here + UNPAIRED);
                    }
                    if j < m {
                        cost[i][j + 1] = cost[i][j + 1].min(here + UNPAIRED);
                    }
                }
            }
            let mut next: Vec<(f64, Vec2, Vec<Option<f64>>)> = Vec::with_capacity(n.max(m));
            let (mut i, mut j) = (n, m);
            let same = |x: f64, y: f64| (x - y).abs() <= 1e-9 * x.abs().max(1.0);
            while i > 0 || j > 0 {
                if i > 0 && j > 0 && same(cost[i][j], cost[i - 1][j - 1] + pair(i - 1, j - 1)) {
                    let mut slot = slots[i - 1].clone();
                    slot.2[k] = Some(points[j - 1].0);
                    next.push(slot);
                    i -= 1;
                    j -= 1;
                } else if i > 0 && same(cost[i][j], cost[i - 1][j] + UNPAIRED) {
                    next.push(slots[i - 1].clone());
                    i -= 1;
                } else {
                    let (g, e) = points[j - 1];
                    let mut at = vec![None; weights];
                    at[k] = Some(g);
                    next.push((g, e, at));
                    j -= 1;
                }
            }
            next.reverse();
            slots = next;
        }
        slots.into_iter().map(|(_, _, at)| at).collect()
    }

    /// Weight `k`'s ring with an on-curve point added for every slot it
    /// lacks, placed between its neighbouring paired points in proportion.
    fn with_points_at(nodes: Vec<Node>, slots: &[Vec<Option<f64>>], k: usize) -> Vec<Node> {
        let reference = |slot: &Vec<Option<f64>>| slot.iter().flatten().next().copied();
        let mut wanted: Vec<f64> = Vec::new();
        for (s, slot) in slots.iter().enumerate() {
            if slot[k].is_some() {
                continue;
            }
            let Some(here) = reference(slot) else {
                continue;
            };
            // The nearest slots on each side that this weight has, measured
            // as fractions along the ring of the weight that the reference
            // comes from.
            let before = slots[..s].iter().rev().find(|o| o[k].is_some());
            let after = slots[s + 1..].iter().find(|o| o[k].is_some());
            let own = |o: Option<&Vec<Option<f64>>>, end: f64| -> (f64, f64) {
                o.and_then(|o| Some((o[k]?, reference(o)?)))
                    .unwrap_or((end, end))
            };
            let (b_own, b_ref) = own(before, 0.0);
            let (a_own, a_ref) = own(after, 1.0);
            let t = if a_ref - b_ref > 1e-9 {
                ((here - b_ref) / (a_ref - b_ref)).clamp(0.0, 1.0)
            } else {
                0.5
            };
            wanted.push(b_own + (a_own - b_own) * t);
        }
        if wanted.is_empty() {
            return nodes;
        }
        let share = shares(&nodes);
        let n = nodes.len();
        let mut out: Vec<Node> = Vec::with_capacity(n + wanted.len());
        let mut w = 0;
        wanted.sort_by(f64::total_cmp);
        for i in 0..n {
            out.push(nodes[i]);
            let end = if i + 1 < n { share[i + 1] } else { 1.0 };
            while w < wanted.len() && wanted[w] < end {
                let f = wanted[w];
                let (a, b) = (nodes[i].p, nodes[(i + 1) % n].p);
                let t = if end - share[i] > 1e-12 {
                    ((f - share[i]) / (end - share[i])).clamp(0.0, 1.0)
                } else {
                    0.5
                };
                let p = a.lerp(b, t);
                let last = out.len() - 1;
                if t < 1e-6 && out[last].kind == Kind::Plain {
                    // Right on a vertex: that vertex becomes the point.
                    let before = nodes[(i + n - 1) % n].p;
                    out[last].kind = Kind::Smooth(centre_tangent(before, a, b));
                } else {
                    out.push(Node {
                        p,
                        kind: Kind::Smooth(unit_or(b - a, Vec2::new(1.0, 0.0))),
                    });
                }
                w += 1;
            }
        }
        out
    }

    /// One cubic per weight, each with its own end tangents; split them all
    /// at the same fraction of their length until every one is within `tol`.
    fn joint_fit(
        pts: Vec<Vec<Point>>,
        t0: &[Vec2],
        t1: &[Vec2],
        tol: f64,
        out: &mut [Vec<CubicBez>],
        depth: usize,
    ) {
        let fits: Vec<(CubicBez, f64, usize)> = pts
            .iter()
            .zip(t0.iter().zip(t1))
            .map(|(p, (a, b))| one_cubic(p, *a, *b, tol))
            .collect();
        let worst = (0..fits.len()).max_by(|&a, &b| fits[a].1.total_cmp(&fits[b].1));
        let Some(w) = worst.filter(|&w| fits[w].1 > tol && depth < 24) else {
            for (o, f) in out.iter_mut().zip(fits) {
                o.push(f.0);
            }
            return;
        };
        let share = {
            let u = chord_params(&pts[w]);
            u[fits[w].2]
        };
        let mut lefts = Vec::with_capacity(pts.len());
        let mut rights = Vec::with_capacity(pts.len());
        let mut mids = Vec::with_capacity(pts.len());
        for p in pts {
            let mut p = p;
            let u = chord_params(&p);
            let i = if p.len() > 2 {
                (1..p.len() - 1)
                    .min_by(|&a, &b| (u[a] - share).abs().total_cmp(&(u[b] - share).abs()))
                    .unwrap_or(1)
            } else {
                p.insert(1, p[0].lerp(p[1], share.clamp(0.1, 0.9)));
                1
            };
            mids.push(if p.len() > 2 {
                centre_tangent(p[i - 1], p[i], p[i + 1])
            } else {
                unit_or(p[1] - p[0], Vec2::new(1.0, 0.0))
            });
            lefts.push(p[..=i].to_vec());
            rights.push(p[i..].to_vec());
        }
        let back: Vec<Vec2> = mids.iter().map(|t| -*t).collect();
        joint_fit(lefts, t0, &back, tol, out, depth + 1);
        joint_fit(rights, &mids, t1, tol, out, depth + 1);
    }

    /// The best single cubic through `pts` with these end tangents: the
    /// cubic, its error, and where that error is worst.
    fn one_cubic(pts: &[Point], t0: Vec2, t1: Vec2, tol: f64) -> (CubicBez, f64, usize) {
        let last = pts.len() - 1;
        let (p0, p3) = (pts[0], pts[last]);
        if pts.len() == 2 {
            return (two_point(p0, p3, t0, t1, tol), 0.0, 1);
        }
        let mut u = chord_params(pts);
        let mut bez = generate(pts, &u, t0, t1);
        let (mut err, mut split) = max_error(pts, &bez, &u);
        if err > tol && err <= tol * 4.0 {
            for _ in 0..8 {
                u = reparameterise(pts, &u, &bez);
                let b = generate(pts, &u, t0, t1);
                let (e, s) = max_error(pts, &b, &u);
                bez = b;
                (err, split) = (e, s);
                if err <= tol {
                    break;
                }
            }
        }
        (bez, err, split.clamp(1, last.max(2) - 1))
    }

    fn straight(pts: &[Point], accuracy: f64) -> bool {
        let (a, b) = (pts[0], pts[pts.len() - 1]);
        let d = b - a;
        let len = d.hypot();
        len > 1e-9
            && pts
                .iter()
                .all(|p| ((*p - a).cross(d) / len).abs() <= accuracy * 0.5)
    }

    fn chord_params(pts: &[Point]) -> Vec<f64> {
        let mut u = Vec::with_capacity(pts.len());
        let mut acc = 0.0;
        u.push(0.0);
        for w in pts.windows(2) {
            acc += w[0].distance(w[1]);
            u.push(acc);
        }
        let total = acc.max(1e-12);
        u.iter_mut().for_each(|v| *v /= total);
        u
    }

    /// Schneider's fit: one cubic with the given end tangents (`t1` points
    /// back into the run), split at the worst point until within `tol`.
    fn cubic_fit(
        pts: &[Point],
        t0: Vec2,
        t1: Vec2,
        tol: f64,
        out: &mut Vec<CubicBez>,
        depth: usize,
    ) {
        let last = pts.len() - 1;
        let (p0, p3) = (pts[0], pts[last]);
        if pts.len() == 2 {
            out.push(two_point(p0, p3, t0, t1, tol));
            return;
        }
        let mut u = chord_params(pts);
        let mut bez = generate(pts, &u, t0, t1);
        let (mut err, mut split) = max_error(pts, &bez, &u);
        if err <= tol {
            out.push(bez);
            return;
        }
        if err <= tol * 4.0 {
            for _ in 0..8 {
                u = reparameterise(pts, &u, &bez);
                bez = generate(pts, &u, t0, t1);
                (err, split) = max_error(pts, &bez, &u);
                if err <= tol {
                    out.push(bez);
                    return;
                }
            }
        }
        if depth > 48 {
            out.push(bez);
            return;
        }
        let split = split.clamp(1, last - 1);
        let tc = centre_tangent(pts[split - 1], pts[split], pts[split + 1]);
        cubic_fit(&pts[..=split], t0, -tc, tol, out, depth + 1);
        cubic_fit(&pts[split..], tc, t1, tol, out, depth + 1);
    }

    /// A cubic over one straight piece of the ring, leaving and arriving
    /// along the tangents when that stays within `tol` of the piece, else
    /// straight along it: a long segment of the ring is straight.
    fn two_point(p0: Point, p3: Point, t0: Vec2, t1: Vec2, tol: f64) -> CubicBez {
        let d = p0.distance(p3) / 3.0;
        let bent = CubicBez::new(p0, p0 + t0 * d, p3 + t1 * d, p3);
        let chord = kurbo::Line::new(p0, p3);
        let strays = [0.25, 0.5, 0.75].iter().any(|&t| {
            kurbo::ParamCurveNearest::nearest(&chord, bent.eval(t), 1e-9).distance_sq > tol * tol
        });
        if strays {
            CubicBez::new(p0, p0.lerp(p3, 1.0 / 3.0), p0.lerp(p3, 2.0 / 3.0), p3)
        } else {
            bent
        }
    }

    fn bernstein(u: f64) -> [f64; 4] {
        let m = 1.0 - u;
        [m * m * m, 3.0 * u * m * m, 3.0 * u * u * m, u * u * u]
    }

    fn generate(pts: &[Point], u: &[f64], t0: Vec2, t1: Vec2) -> CubicBez {
        let last = pts.len() - 1;
        let (p0, p3) = (pts[0], pts[last]);
        let (mut c00, mut c01, mut c11, mut x0, mut x1) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for (p, &ui) in pts.iter().zip(u) {
            let b = bernstein(ui);
            let (a0, a1) = (t0 * b[1], t1 * b[2]);
            c00 += a0.dot(a0);
            c01 += a0.dot(a1);
            c11 += a1.dot(a1);
            let tmp = p.to_vec2() - (p0.to_vec2() * (b[0] + b[1]) + p3.to_vec2() * (b[2] + b[3]));
            x0 += a0.dot(tmp);
            x1 += a1.dot(tmp);
        }
        let det = c00 * c11 - c01 * c01;
        let seg = p0.distance(p3);
        let (mut al, mut ar) = if det.abs() > 1e-12 {
            ((x0 * c11 - x1 * c01) / det, (c00 * x1 - c01 * x0) / det)
        } else {
            (0.0, 0.0)
        };
        let eps = 1e-6 * seg;
        if al < eps || ar < eps || al > 1.5 * seg || ar > 1.5 * seg {
            al = seg / 3.0;
            ar = seg / 3.0;
        }
        CubicBez::new(p0, p0 + t0 * al, p3 + t1 * ar, p3)
    }

    fn max_error(pts: &[Point], bez: &CubicBez, u: &[f64]) -> (f64, usize) {
        let mut worst = (0.0, pts.len() / 2);
        let last = pts.len() - 1;
        for i in 0..last {
            if i > 0 {
                let d = bez.eval(u[i]).distance(pts[i]);
                if d > worst.0 {
                    worst = (d, i);
                }
            }
            // Between two points the curve must not leave the segment either:
            // a long straight piece of the ring has no points to check.
            let mid = bez.eval(0.5 * (u[i] + u[i + 1]));
            let line = kurbo::Line::new(pts[i], pts[i + 1]);
            let d = kurbo::ParamCurveNearest::nearest(&line, mid, 1e-9)
                .distance_sq
                .sqrt();
            if d > worst.0 {
                worst = (d, if i == 0 { 1 } else { i });
            }
        }
        worst
    }

    fn reparameterise(pts: &[Point], u: &[f64], bez: &CubicBez) -> Vec<f64> {
        let d1 = bez.deriv();
        let d2 = d1.deriv();
        pts.iter()
            .zip(u)
            .map(|(p, &t)| {
                let q = bez.eval(t) - *p;
                let q1 = d1.eval(t).to_vec2();
                let q2 = d2.eval(t).to_vec2();
                let den = q1.dot(q1) + q.dot(q2);
                if den.abs() < 1e-12 {
                    t
                } else {
                    (t - q.dot(q1) / den).clamp(0.0, 1.0)
                }
            })
            .collect()
    }
}

// Why not the CLI or the UI: the tests give paths made by hand to the union and the refit,
// and check the area and the shape of the result. No command takes a raw path to unite.
#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;
    use kurbo::Shape;

    fn square(x: f64, y: f64, s: f64) -> BezPath {
        kurbo::Rect::new(x, y, x + s, y + s).to_path(0.01)
    }

    #[test]
    fn union_of_two_overlapping_squares_has_the_right_area() {
        let polys = union(&[square(0.0, 0.0, 10.0), square(5.0, 0.0, 10.0)], 0.05);
        assert_eq!(polys.len(), 1);
        let rings = refit(&polys[0], 0.25, None);
        assert_eq!(rings.len(), 1);
        let area = rings[0].area().abs();
        assert!((area - 150.0).abs() < 1.0, "area {area}");
    }

    /// Distance from `p` to the closed polyline `ring`.
    fn to_ring(p: kurbo::Point, ring: &[[f64; 2]]) -> f64 {
        let n = ring.len();
        (0..n)
            .map(|i| {
                let a = kurbo::Point::new(ring[i][0], ring[i][1]);
                let b = kurbo::Point::new(ring[(i + 1) % n][0], ring[(i + 1) % n][1]);
                let d = b - a;
                let t = ((p - a).dot(d) / d.hypot2().max(1e-18)).clamp(0.0, 1.0);
                p.distance(a + d * t)
            })
            .fold(f64::INFINITY, f64::min)
    }

    fn flat(path: &BezPath) -> Vec<kurbo::Point> {
        let mut pts = Vec::new();
        kurbo::flatten(path.elements().iter().copied(), 0.01, |el| match el {
            PathEl::MoveTo(p) | PathEl::LineTo(p) => pts.push(p),
            _ => {}
        });
        pts
    }

    fn crosses(pts: &[kurbo::Point]) -> bool {
        let n = pts.len();
        let seg = |i: usize| kurbo::Line::new(pts[i], pts[(i + 1) % n]);
        (0..n).any(|i| {
            (i + 2..n).any(|j| {
                if (j + 1) % n == i {
                    return false;
                }
                let (a, b) = (seg(i), seg(j));
                let d1 = (a.p1 - a.p0).cross(b.p0 - a.p0);
                let d2 = (a.p1 - a.p0).cross(b.p1 - a.p0);
                let d3 = (b.p1 - b.p0).cross(a.p0 - b.p0);
                let d4 = (b.p1 - b.p0).cross(a.p1 - b.p0);
                d1 * d2 < -1e-9 && d3 * d4 < -1e-9
            })
        })
    }

    /// Every Latin letter swept by a round pen, unioned and refit: the fit
    /// stays within the accuracy of the exact ring both ways, every ring
    /// closes and keeps its turning direction, no ring crosses itself, and a
    /// letter takes tens of on-curve points, not hundreds. No command shows
    /// the fit itself; the built fonts show only its result.
    #[test]
    fn the_refit_is_close_closed_simple_and_sparse() {
        let template = crate::template::builtin("latin-basic").expect("template");
        let accuracy = 0.25;
        let (mut worst, mut points, mut glyphs) = (0.0_f64, 0usize, 0usize);
        for tg in &template.glyphs {
            let bodies: Vec<BezPath> = tg
                .strokes
                .iter()
                .filter_map(|s| s.skeleton.to_bezpath().ok())
                .map(|path| {
                    kurbo::stroke(
                        path.elements().iter().copied(),
                        &kurbo::Stroke::new(80.0),
                        &kurbo::StrokeOpts::default(),
                        0.1,
                    )
                })
                .collect();
            if bodies.is_empty() {
                continue;
            }
            glyphs += 1;
            for polygon in union(&bodies, 0.05) {
                let rings = refit(&polygon, accuracy, None);
                assert_eq!(rings.len(), polygon.len(), "{}: a ring was lost", tg.name);
                for (ring, fitted) in polygon.iter().zip(&rings) {
                    assert!(
                        matches!(fitted.elements().last(), Some(PathEl::ClosePath)),
                        "{}: open contour",
                        tg.name
                    );
                    let exact: f64 = {
                        let mut a = 0.0;
                        for i in 0..ring.len() {
                            let (p, q) = (ring[i], ring[(i + 1) % ring.len()]);
                            a += p[0] * q[1] - q[0] * p[1];
                        }
                        a / 2.0
                    };
                    assert_eq!(
                        exact.signum(),
                        fitted.area().signum(),
                        "{}: the ring turned the other way",
                        tg.name
                    );
                    let samples = flat(fitted);
                    assert!(!crosses(&samples), "{}: the refit crosses itself", tg.name);
                    let out = samples.iter().map(|p| to_ring(*p, ring));
                    let back = ring.iter().map(|p| {
                        let p = kurbo::Point::new(p[0], p[1]);
                        samples
                            .iter()
                            .zip(samples.iter().cycle().skip(1))
                            .map(|(a, b)| {
                                kurbo::ParamCurveNearest::nearest(
                                    &kurbo::Line::new(*a, *b),
                                    p,
                                    1e-9,
                                )
                                .distance_sq
                                .sqrt()
                            })
                            .fold(f64::INFINITY, f64::min)
                    });
                    let deviation = out.chain(back).fold(0.0, f64::max);
                    assert!(
                        deviation <= accuracy + 0.02,
                        "{}: the refit strays {deviation} units",
                        tg.name
                    );
                    worst = worst.max(deviation);
                    points += fitted.segments().count();
                }
            }
        }
        let mean = points as f64 / glyphs as f64;
        eprintln!(
            "refit: {glyphs} glyphs, {mean:.1} on-curve points each, worst deviation {worst:.3}"
        );
        assert!(mean < 40.0, "{mean} on-curve points per glyph");
    }

    #[test]
    fn disjoint_bodies_stay_separate() {
        let polys = union(&[square(0.0, 0.0, 10.0), square(50.0, 0.0, 10.0)], 0.05);
        assert_eq!(polys.len(), 2);
    }

    #[test]
    fn a_stroked_circle_becomes_a_ring_with_a_hole() {
        let circle = kurbo::Circle::new((0.0, 0.0), 100.0).to_path(0.01);
        let body = kurbo::stroke(
            circle.elements().iter().copied(),
            &kurbo::Stroke::new(20.0),
            &kurbo::StrokeOpts::default(),
            0.1,
        );
        let polys = union(&[body], 0.05);
        assert_eq!(polys.len(), 1);
        assert_eq!(polys[0].len(), 2, "outer ring and one hole");
        let rings = refit(&polys[0], 0.25, None);
        let area: f64 = rings.iter().map(|r| r.area()).sum::<f64>().abs();
        let expected = std::f64::consts::PI * (110.0f64.powi(2) - 90.0f64.powi(2));
        assert!(
            (area - expected).abs() / expected < 0.01,
            "area {area} vs {expected}"
        );
    }
}
