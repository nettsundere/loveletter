//! Smoothing a recovered skeleton. The medial axis that is read off a raster
//! steps from cell to cell. Every step that the ink does not have is a wobble
//! that the pen would draw. The wobble is smaller than the stroke's own
//! width, so the amount to remove is scaled to that width. The axis is
//! averaged over a quarter of the width; a bend tighter than that is hidden
//! inside the ink anyway. Then it is fitted with as few cubics as stay within
//! a fiftieth of the width of it. There is no setting: a hairline is smoothed
//! over a hairline's width, and a stem over a stem's width.

use kurbo::{BezPath, Point, Vec2};

/// The axis is averaged over this fraction of the stroke's width (a
/// Gaussian's sigma).
const SMOOTH_OVER: f64 = 0.25;
/// The fitted curves stay within this fraction of the width of the axis.
const FIT_WITHIN: f64 = 0.02;
/// Samples along the axis, as a fraction of the width.
const STEP: f64 = 1.0 / 16.0;
/// A turn sharper than this over a quarter of the width is a corner that the
/// fit keeps (the elbow of a k's arm), not a bend that it rounds.
const CORNER_DEG: f64 = 50.0;

fn length(pts: &[Point]) -> f64 {
    pts.windows(2).map(|w| (w[1] - w[0]).hypot()).sum()
}

/// `pts` at an even step along their length (closing the ring when
/// `closed`), first and last kept.
pub(crate) fn resample(pts: &[Point], closed: bool, step: f64) -> Vec<Point> {
    let mut path: Vec<Point> = pts.to_vec();
    if closed && let Some(&first) = pts.first() {
        path.push(first);
    }
    let total = length(&path);
    if path.len() < 2 || total <= 0.0 || step <= 0.0 {
        return pts.to_vec();
    }
    let count = ((total / step).ceil() as usize).max(2);
    let step = total / count as f64;
    let mut out = Vec::with_capacity(count + 1);
    let mut seg = 0;
    let mut seg_start = 0.0;
    for k in 0..=count {
        let at = k as f64 * step;
        while seg + 1 < path.len() - 1 && seg_start + (path[seg + 1] - path[seg]).hypot() < at {
            seg_start += (path[seg + 1] - path[seg]).hypot();
            seg += 1;
        }
        let len = (path[seg + 1] - path[seg]).hypot();
        let u = if len > 0.0 {
            ((at - seg_start) / len).clamp(0.0, 1.0)
        } else {
            0.0
        };
        out.push(path[seg].lerp(path[seg + 1], u));
    }
    if closed {
        out.pop();
    }
    out
}

/// The axis averaged over `SMOOTH_OVER` of `width`. A plain average pulls
/// a bend inward, so a bowl would shrink a little at every pass. Instead the
/// average is taken twice and the difference is given back ("twicing"). The
/// cell-sized steps disappear, and the bends keep their size. An open axis
/// keeps its ends where they are: the window shrinks toward them, so an end
/// is never pulled inward.
pub(crate) fn smooth(pts: &[Point], closed: bool, width: f64) -> Vec<Point> {
    let step = (width * STEP).max(0.25);
    let even = resample(pts, closed, step);
    if even.len() < 5 {
        return even;
    }
    let once = gauss(&even, closed, width * SMOOTH_OVER / step);
    let twice = gauss(&once, closed, width * SMOOTH_OVER / step);
    even.iter()
        .zip(&once)
        .zip(&twice)
        .enumerate()
        .map(|(i, ((p, a), b))| {
            if !closed && (i == 0 || i + 1 == even.len()) {
                *p
            } else {
                (a.to_vec2() * 2.0 - b.to_vec2()).to_point()
            }
        })
        .collect()
}

/// A Gaussian average of evenly spaced points, `sigma` in samples.
fn gauss(even: &[Point], closed: bool, sigma: f64) -> Vec<Point> {
    let n = even.len();
    let sigma = sigma.max(1.0);
    let reach = (3.0 * sigma).ceil() as usize;
    let weights: Vec<f64> = (0..=reach)
        .map(|k| (-(k as f64).powi(2) / (2.0 * sigma * sigma)).exp())
        .collect();
    (0..n)
        .map(|i| {
            let r = if closed {
                reach.min(n / 2)
            } else {
                reach.min(i).min(n - 1 - i)
            };
            let mut sum = even[i].to_vec2() * weights[0];
            let mut total = weights[0];
            for (k, w) in weights.iter().enumerate().take(r + 1).skip(1) {
                let (a, b) = if closed {
                    ((i + k) % n, (i + n - k) % n)
                } else {
                    (i + k, i - k)
                };
                sum += (even[a].to_vec2() + even[b].to_vec2()) * *w;
                total += 2.0 * w;
            }
            (sum / total).to_point()
        })
        .collect()
}

/// Where the axis turns sharper than `CORNER_DEG` within a quarter of the
/// width: the sharpest point of each such turn, by index.
fn corners(pts: &[Point], closed: bool, width: f64, step: f64) -> Vec<usize> {
    let n = pts.len();
    if n < 5 {
        return Vec::new();
    }
    let k = ((width * 0.25 / step).round() as usize).clamp(1, n / 4);
    let turn = |i: usize| -> Option<f64> {
        let (a, b) = if closed {
            (pts[(i + n - k) % n], pts[(i + k) % n])
        } else if i >= k && i + k < n {
            (pts[i - k], pts[i + k])
        } else {
            return None;
        };
        let (u, v) = (pts[i] - a, b - pts[i]);
        if u.hypot() < 1e-9 || v.hypot() < 1e-9 {
            return None;
        }
        Some(u.cross(v).atan2(u.dot(v)).abs().to_degrees())
    };
    let turns: Vec<Option<f64>> = (0..n).map(turn).collect();
    let sharp = |i: usize| turns[i].is_some_and(|a| a > CORNER_DEG);
    let mut out = Vec::new();
    let mut i = 0;
    while i < n {
        if sharp(i) {
            let mut best = i;
            let mut j = i;
            while j < n && sharp(j) {
                if turns[j] > turns[best] {
                    best = j;
                }
                j += 1;
            }
            out.push(best);
            i = j;
        } else {
            i += 1;
        }
    }
    out
}

/// The direction of the axis at point `i`, read over `reach` points each
/// way (one way only at an end or at a corner, so a corner stays sharp).
fn tangent(pts: &[Point], i: usize, reach: usize, from: usize, to: usize) -> Vec2 {
    let lo = i.saturating_sub(reach).max(from);
    let hi = (i + reach).min(to);
    let d = pts[hi] - pts[lo];
    if d.hypot() < 1e-12 {
        Vec2::ZERO
    } else {
        d.normalize()
    }
}

/// The cubic from point `i` to point `j` leaving and arriving along the
/// axis, and how far the points between stray from it.
fn piece(pts: &[Point], tangents: &[Vec2], i: usize, j: usize) -> (kurbo::CubicBez, f64) {
    let (p0, p3) = (pts[i], pts[j]);
    let reach = (p3 - p0).hypot() / 3.0;
    let c = kurbo::CubicBez::new(p0, p0 + tangents[i] * reach, p3 - tangents[j] * reach, p3);
    let total: f64 = pts[i..=j].windows(2).map(|w| (w[1] - w[0]).hypot()).sum();
    let mut run = 0.0;
    let mut worst: f64 = 0.0;
    for k in i + 1..j {
        run += (pts[k] - pts[k - 1]).hypot();
        let u = if total > 0.0 { run / total } else { 0.5 };
        worst = worst.max((kurbo::ParamCurve::eval(&c, u) - pts[k]).hypot());
    }
    (c, worst)
}

/// The smooth axis `pts` (already averaged), drawn with as few cubics as
/// stay within `FIT_WITHIN` of `width` of it. Each cubic leaves and arrives
/// along the axis, so the cubics join smoothly, and corners are kept. The
/// handles of every piece point along the axis and reach a third of its
/// chord, so a piece cannot fold back on itself.
pub(crate) fn fit_smooth(pts: &[Point], closed: bool, width: f64) -> BezPath {
    let step = (width * STEP).max(0.25);
    let mut even = resample(pts, closed, step);
    let mut path = BezPath::new();
    let Some(&start) = even.first() else {
        return path;
    };
    path.move_to(start);
    if even.len() < 4 {
        for p in &even[1..] {
            path.line_to(*p);
        }
        return path;
    }
    let mut breaks = corners(&even, closed, width, step);
    if closed {
        // A ring starts at its sharpest corner, or anywhere, and comes back.
        let first = breaks.first().copied().unwrap_or(0);
        even.rotate_left(first);
        let n = even.len();
        breaks = breaks.iter().map(|b| (b + n - first) % n).collect();
        even.push(even[0]);
        breaks.push(n);
        path = BezPath::new();
        path.move_to(even[0]);
    }
    let last = even.len() - 1;
    breaks.retain(|&b| b > 0 && b < last);
    breaks.sort_unstable();
    breaks.dedup();
    breaks.push(last);
    let reach = ((width * 0.125 / step).round() as usize).max(1);
    let accuracy = (width * FIT_WITHIN).max(0.5);
    let mut from = 0;
    for &to in &breaks {
        let tangents: Vec<Vec2> = (0..even.len())
            .map(|i| {
                if i < from || i > to {
                    Vec2::ZERO
                } else {
                    tangent(&even, i, reach, from, to)
                }
            })
            .collect();
        let mut i = from;
        while i < to {
            // The farthest point the piece can reach and stay close.
            let mut j = i + 1;
            let mut best = piece(&even, &tangents, i, j).0;
            let mut probe = i + 2;
            while probe <= to {
                let (c, err) = piece(&even, &tangents, i, probe);
                if err > accuracy {
                    break;
                }
                best = c;
                j = probe;
                probe += 1;
            }
            path.curve_to(best.p1, best.p2, best.p3);
            i = j;
        }
        from = to;
    }
    if closed {
        path.close_path();
    }
    path
}
