//! An outline in the form that a font file stores. A `.glif` stores a contour as
//! a list of points, each on or off the curve, with one list per subpath. A closed
//! contour has no move point and no line back to its start, because closing implies
//! that line. An outline drawn in memory (by the expander, or set by hand) is the
//! same drawing written another way. It has several subpaths in one path, a line
//! back to the start, and numbers as the code that drew it wrote them.
//!
//! The session converts every outline that it is about to save into the stored form.
//! So the file reads back as exactly what the session holds. The app therefore shows
//! the font that the files hold without reading the font back after each save. The
//! format crate writes and reads contours through these same two functions, so the
//! two can never disagree.

use kurbo::{BezPath, PathEl, Point};

use crate::model::{Contour, SvgPath};
use crate::{Error, ErrorCode, Result};

/// The kind of a point on its contour, as UFO names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointKind {
    Move,
    Line,
    OffCurve,
    Curve,
    QCurve,
}

/// One point of a contour, as a `.glif` stores it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StoredPoint {
    pub x: f64,
    pub y: f64,
    pub kind: PointKind,
}

/// The point lists in which a contour is stored, one per subpath. A closed subpath
/// drops its move point, as UFO requires; an open one keeps it. A subpath
/// that draws no point (a lone move closed at once) is not stored at all.
pub fn to_points(contour: &Contour) -> Result<Vec<Vec<StoredPoint>>> {
    let path = contour.path.to_bezpath()?;
    let mut out = Vec::new();
    let mut current = BezPath::new();
    for el in path.elements() {
        if matches!(el, PathEl::MoveTo(_)) && !current.elements().is_empty() {
            out.push(subpath_points(&current));
            current = BezPath::new();
        }
        current.push(*el);
    }
    if !current.elements().is_empty() {
        out.push(subpath_points(&current));
    }
    out.retain(|points| !points.is_empty());
    Ok(out)
}

/// `v` as a file stores a number: a negative zero becomes plain zero. So a
/// point or an anchor on an axis is written `0`, however it was computed
/// (`-1.42 * 0.0` is `-0.0`, and a file would contain `-0`). A drawing
/// computed in two ways then gives the same file.
pub fn without_negative_zero(v: f64) -> f64 {
    if v == 0.0 { 0.0 } else { v }
}

/// The grid that every outline lies on: six decimal places. Two drawings of the
/// same glyph differ by ~5e-14 across runs, because the union and the refit vary
/// a little each time. Rounded to the same grid, they have the same numbers.
/// So a glyph drawn again equals one that was saved and loaded back. Six decimals is
/// far below the refit accuracy (0.25) and below what an eye can see. The
/// half-step of 5e-7 stays inside the 1e-6 of `same_drawing`, so an older
/// full-precision outline still counts as the same drawing.
pub const OUTLINE_GRID: f64 = 1_000_000.0;

/// `v` rounded to the outline grid. A signed zero comes back as plain zero,
/// so `-0.0` and `0.0` never write the same point in two ways.
pub fn on_grid(v: f64) -> f64 {
    let rounded = (v * OUTLINE_GRID).round() / OUTLINE_GRID;
    if rounded == 0.0 { 0.0 } else { rounded }
}

fn grid_point(p: Point) -> Point {
    Point::new(on_grid(p.x), on_grid(p.y))
}

/// `path` with every point on the outline grid.
pub fn grid_path(path: &BezPath) -> BezPath {
    let mut out = BezPath::new();
    for el in path.elements() {
        out.push(match *el {
            PathEl::MoveTo(p) => PathEl::MoveTo(grid_point(p)),
            PathEl::LineTo(p) => PathEl::LineTo(grid_point(p)),
            PathEl::QuadTo(p1, p2) => PathEl::QuadTo(grid_point(p1), grid_point(p2)),
            PathEl::CurveTo(p1, p2, p3) => {
                PathEl::CurveTo(grid_point(p1), grid_point(p2), grid_point(p3))
            }
            PathEl::ClosePath => PathEl::ClosePath,
        });
    }
    out
}

fn subpath_points(path: &BezPath) -> Vec<StoredPoint> {
    let mut points: Vec<StoredPoint> = Vec::new();
    let mut start: Option<Point> = None;
    let mut closed = false;
    let mut last: Option<Point> = None;
    let pt = |p: Point, kind: PointKind| StoredPoint {
        x: without_negative_zero(p.x),
        y: without_negative_zero(p.y),
        kind,
    };
    for el in path.elements() {
        match *el {
            PathEl::MoveTo(p) => {
                start = Some(p);
                last = Some(p);
                points.push(pt(p, PointKind::Move));
            }
            PathEl::LineTo(p) => {
                points.push(pt(p, PointKind::Line));
                last = Some(p);
            }
            PathEl::QuadTo(c, p) => {
                points.push(pt(c, PointKind::OffCurve));
                points.push(pt(p, PointKind::QCurve));
                last = Some(p);
            }
            PathEl::CurveTo(c1, c2, p) => {
                points.push(pt(c1, PointKind::OffCurve));
                points.push(pt(c2, PointKind::OffCurve));
                points.push(pt(p, PointKind::Curve));
                last = Some(p);
            }
            PathEl::ClosePath => closed = true,
        }
    }
    if closed {
        if let (Some(s), Some(l)) = (start, last)
            && (s - l).hypot() > 1e-9
        {
            points.push(pt(s, PointKind::Line));
        }
        // The move point is implied by the last on-curve point of a closed
        // contour.
        if !points.is_empty() {
            points.remove(0);
        }
    }
    points
}

/// The contour a point list draws: a path that starts at an on-curve point
/// and, when closed, ends back where it started.
pub fn from_points(pts: &[StoredPoint]) -> Result<Contour> {
    if pts.is_empty() {
        return Ok(Contour {
            path: SvgPath::default(),
        });
    }
    let open = pts[0].kind == PointKind::Move;
    let mut path = BezPath::new();
    let p = |c: &StoredPoint| Point::new(c.x, c.y);

    // Order the points so the path starts at an on-curve point and, when
    // closed, ends back where it started.
    let ordered: Vec<&StoredPoint> = if open {
        pts.iter().collect()
    } else {
        let last_on = pts
            .iter()
            .rposition(|c| c.kind != PointKind::OffCurve)
            .ok_or_else(|| Error::new(ErrorCode::Format, "closed contour has no on-curve point"))?;
        let mut v: Vec<&StoredPoint> = Vec::with_capacity(pts.len() + 1);
        v.push(&pts[last_on]);
        v.extend(pts[last_on + 1..].iter());
        v.extend(pts[..last_on].iter());
        // The segment back into the start point is implied by Z when it is a
        // line; a curve into the start point must still be written out.
        if pts[last_on].kind != PointKind::Line {
            v.push(&pts[last_on]);
        }
        v
    };

    path.move_to(p(ordered[0]));
    let mut offs: Vec<Point> = Vec::new();
    for c in &ordered[1..] {
        match c.kind {
            PointKind::OffCurve => offs.push(p(c)),
            PointKind::Move | PointKind::Line => {
                offs.clear();
                path.line_to(p(c));
            }
            PointKind::Curve => {
                match offs.len() {
                    2 => path.curve_to(offs[0], offs[1], p(c)),
                    1 => path.quad_to(offs[0], p(c)),
                    _ => path.line_to(p(c)),
                }
                offs.clear();
            }
            PointKind::QCurve => {
                // TrueType implied on-curve points between consecutive
                // off-curves.
                let end = p(c);
                if offs.is_empty() {
                    path.line_to(end);
                } else {
                    for w in offs.windows(2) {
                        let mid = w[0].midpoint(w[1]);
                        path.quad_to(w[0], mid);
                    }
                    if let Some(last) = offs.last() {
                        path.quad_to(*last, end);
                    }
                }
                offs.clear();
            }
        }
    }
    if !open {
        path.close_path();
    }
    Ok(Contour {
        path: SvgPath::from_bezpath(&path),
    })
}

/// `outline` in the form that a font file stores: each subpath becomes a contour of
/// its own, written the way that reading it back writes it. So saving and loading
/// leave it as it is. An outline already in this form comes back equal.
pub fn as_stored(outline: &[Contour]) -> Result<Vec<Contour>> {
    let mut out = Vec::new();
    for contour in outline {
        for points in to_points(contour)? {
            out.push(from_points(&points)?);
        }
    }
    Ok(out)
}

// Why not the CLI or the UI: moves up to the CLI: `glyph set-outline` and `glyph show` already
// show the stored path text, but no CLI test checks these rules yet.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn stored(d: &str) -> Vec<String> {
        as_stored(&[Contour {
            path: SvgPath::new(d),
        }])
        .unwrap()
        .into_iter()
        .map(|c| c.path.0)
        .collect()
    }

    #[test]
    fn a_line_back_to_the_start_is_implied_by_closing() {
        assert_eq!(
            stored("M 0 0 L 100 0 L 100 100 L 0 0 Z"),
            ["M0,0 L100,0 L100,100 Z"]
        );
        assert_eq!(
            stored("M 0 0 L 100 0 L 100 100 Z"),
            ["M0,0 L100,0 L100,100 Z"]
        );
    }

    #[test]
    fn a_curve_back_to_the_start_is_kept() {
        assert_eq!(
            stored("M 0 0 L 100 0 C 100 50 50 50 0 0 Z"),
            ["M0,0 L100,0 C100,50 50,50 0,0 Z"]
        );
    }

    #[test]
    fn subpaths_become_contours_of_their_own_and_open_paths_stay_open() {
        assert_eq!(
            stored("M 0 0 L 100 0 L 100 100 Z M 20 20 L 80 20 L 80 80 Z"),
            ["M0,0 L100,0 L100,100 Z", "M20,20 L80,20 L80,80 Z"]
        );
        assert_eq!(
            stored("M 0 0 C 10 20 30 40 50 60"),
            ["M0,0 C10,20 30,40 50,60"]
        );
        assert_eq!(stored("M 0 0 Q 50 100 100 0 Z"), ["M0,0 Q50,100 100,0 Z"]);
    }

    #[test]
    fn a_negative_zero_is_kept_as_zero() {
        assert_eq!(
            stored("M -0 0 L 100 -0 L 100 100 Z"),
            ["M0,0 L100,0 L100,100 Z"]
        );
        // Computed by arithmetic, as the foot of a mirrored part is.
        let mut path = BezPath::new();
        path.move_to((-1.42 * 0.0, 10.0));
        path.line_to((10.0, -1.42 * 0.0));
        path.line_to((10.0, 10.0));
        path.close_path();
        let once = as_stored(&[Contour {
            path: SvgPath::from_bezpath(&path),
        }])
        .unwrap();
        assert_eq!(once[0].path.0, "M0,10 L10,0 L10,10 Z");
        assert_eq!(as_stored(&once).unwrap(), once);
        assert_eq!(without_negative_zero(-0.0).to_string(), "0");
        assert_eq!(without_negative_zero(-0.5), -0.5);
    }

    #[test]
    fn the_stored_form_is_its_own_stored_form() {
        for d in [
            "M 0 0 L 100 0 L 100 100 L 0 0 Z",
            "M 0 0 L 100 0 C 100 50 50 50 0 0 Z",
            "M 0 0 L 100 0 L 100 100 Z M 20 20 L 80 20 L 80 80 Z",
            "M 0 0 C 10 20 30 40 50 60",
            "M 0.1 0.25 L 100.125 0 L 100 1e-7 Z",
            "M 5 5 Z",
            "",
        ] {
            let once = stored(d);
            let twice: Vec<String> = as_stored(
                &once
                    .iter()
                    .map(|p| Contour {
                        path: SvgPath::new(p.clone()),
                    })
                    .collect::<Vec<_>>(),
            )
            .unwrap()
            .into_iter()
            .map(|c| c.path.0)
            .collect();
            assert_eq!(once, twice, "{d}");
        }
        assert!(stored("M 5 5 Z").is_empty());
        assert!(stored("").is_empty());
    }
}
