//! What a glyph editor drags: the points of the skeleton (or, for a baked
//! glyph, of the outline), each with a stable name. On-curve points and the
//! Bézier control points beside them are all handles. Moving an on-curve
//! point carries its controls along, unless the caller asks it not to. The
//! shells hit-test, draw and move handles through this module, so the
//! arithmetic is in one place and can be tested without a display.

use kurbo::{BezPath, ParamCurve, PathEl, Point};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::model::{Contour, Glyph, Stroke, SvgPath};
use crate::{Error, ErrorCode, Result};

/// One draggable point.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Handle {
    /// `handle-<stroke id>-<n>` for skeleton points, `handle-c<contour>-<n>` for
    /// outline points of a baked glyph.
    pub id: String,
    pub x: f64,
    pub y: f64,
    /// A point the path passes through, as opposed to a Bézier control point.
    pub on_curve: bool,
    /// Index of the stroke (or contour) and of the point within it.
    pub path: usize,
    pub index: usize,
}

impl Handle {
    /// The value that the accessibility layer reports for the handle: its position.
    pub fn value(&self) -> String {
        format!("{},{}", tidy(self.x), tidy(self.y))
    }
}

fn tidy(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

/// Every point of `path`, in element order.
fn points_of(path: &BezPath) -> Vec<(Point, bool)> {
    let mut out = Vec::new();
    for el in path.elements() {
        match *el {
            PathEl::MoveTo(p) | PathEl::LineTo(p) => out.push((p, true)),
            PathEl::QuadTo(c, p) => {
                out.push((c, false));
                out.push((p, true));
            }
            PathEl::CurveTo(c1, c2, p) => {
                out.push((c1, false));
                out.push((c2, false));
                out.push((p, true));
            }
            PathEl::ClosePath => {}
        }
    }
    out
}

/// The points that a move of `index` carries with it. A control point moves
/// alone. When `linked`, an on-curve point takes the control points on
/// either side of it along (the smooth drag that every editor has). On a
/// closed path whose last segment lands back on the first point, that
/// duplicate end and its control move too, so the ring stays closed.
fn linked_indices(
    path: &BezPath,
    points: &[(Point, bool)],
    index: usize,
    linked: bool,
) -> Vec<usize> {
    let mut out = vec![index];
    let Some(&(at, on_curve)) = points.get(index) else {
        return out;
    };
    if !linked || !on_curve {
        return out;
    }
    let last = points.len().saturating_sub(1);
    let control = |k: usize| points.get(k).is_some_and(|(_, on)| !on);
    if index > 0 && control(index - 1) {
        out.push(index - 1);
    }
    if control(index + 1) {
        out.push(index + 1);
    }
    let closed = matches!(path.elements().last(), Some(PathEl::ClosePath));
    if closed && last > 0 {
        let twin = if index == 0 {
            Some(last)
        } else if index == last {
            Some(0)
        } else {
            None
        };
        if let Some(twin) = twin
            && points[twin].1
            && points[twin].0 == at
        {
            out.push(twin);
            if twin == last && control(last - 1) {
                out.push(last - 1);
            }
            if twin == 0 && control(1) {
                out.push(1);
            }
        }
    }
    out
}

/// The same path with point `index` moved by `(dx, dy)`, together with the
/// points that `linked_indices` names.
fn moved(path: &BezPath, index: usize, dx: f64, dy: f64, linked: bool) -> BezPath {
    let points = points_of(path);
    let carried = linked_indices(path, &points, index, linked);
    let shift = |p: Point, k: usize| {
        if carried.contains(&k) {
            Point::new(p.x + dx, p.y + dy)
        } else {
            p
        }
    };
    let mut k = 0usize;
    let mut out = BezPath::new();
    for el in path.elements() {
        match *el {
            PathEl::MoveTo(p) => {
                out.move_to(shift(p, k));
                k += 1;
            }
            PathEl::LineTo(p) => {
                out.line_to(shift(p, k));
                k += 1;
            }
            PathEl::QuadTo(c, p) => {
                out.quad_to(shift(c, k), shift(p, k + 1));
                k += 2;
            }
            PathEl::CurveTo(c1, c2, p) => {
                out.curve_to(shift(c1, k), shift(c2, k + 1), shift(p, k + 2));
                k += 3;
            }
            PathEl::ClosePath => out.close_path(),
        }
    }
    out
}

/// The handles of a glyph: skeleton points while its strokes define it,
/// outline points once it is baked.
pub fn handles_of(glyph: &Glyph) -> Result<Vec<Handle>> {
    let mut out = Vec::new();
    if glyph.baked {
        for (c, contour) in glyph.outline.iter().enumerate() {
            for (n, (p, on_curve)) in points_of(&contour.path.to_bezpath()?)
                .into_iter()
                .enumerate()
            {
                out.push(Handle {
                    id: format!("handle-c{c}-{n}"),
                    x: p.x,
                    y: p.y,
                    on_curve,
                    path: c,
                    index: n,
                });
            }
        }
    } else {
        for (s, stroke) in glyph.strokes.iter().enumerate() {
            for (n, (p, on_curve)) in points_of(&stroke.skeleton.to_bezpath()?)
                .into_iter()
                .enumerate()
            {
                out.push(Handle {
                    id: format!("handle-{}-{n}", stroke.id),
                    x: p.x,
                    y: p.y,
                    on_curve,
                    path: s,
                    index: n,
                });
            }
        }
    }
    Ok(out)
}

/// What a move produces: the new strokes, or the new outline of a baked glyph.
#[derive(Debug, Clone, PartialEq)]
pub enum Moved {
    Strokes(Vec<Stroke>),
    Outline(Vec<Contour>),
}

/// Move the handle called `id` by `(dx, dy)`. An on-curve point carries the
/// control points beside it, so the curve keeps its shape around the point;
/// a control point moves alone. `move_handle_alone` breaks that link.
pub fn move_handle(glyph: &Glyph, id: &str, dx: f64, dy: f64) -> Result<Moved> {
    move_handle_with(glyph, id, dx, dy, true)
}

/// Move only the handle called `id`, leaving the control points beside an
/// on-curve point where they are (the alt drag in the editors).
pub fn move_handle_alone(glyph: &Glyph, id: &str, dx: f64, dy: f64) -> Result<Moved> {
    move_handle_with(glyph, id, dx, dy, false)
}

fn move_handle_with(glyph: &Glyph, id: &str, dx: f64, dy: f64, linked: bool) -> Result<Moved> {
    let handle = find_handle(glyph, id)?;
    if glyph.baked {
        let mut outline = glyph.outline.clone();
        let contour = &mut outline[handle.path];
        contour.path = SvgPath::from_bezpath(&moved(
            &contour.path.to_bezpath()?,
            handle.index,
            dx,
            dy,
            linked,
        ));
        Ok(Moved::Outline(outline))
    } else {
        let mut strokes = glyph.strokes.clone();
        let stroke = &mut strokes[handle.path];
        stroke.skeleton = SvgPath::from_bezpath(&moved(
            &stroke.skeleton.to_bezpath()?,
            handle.index,
            dx,
            dy,
            linked,
        ));
        Ok(Moved::Strokes(strokes))
    }
}

/// Convert the segment that ends at the on-curve point `handle_index` between
/// a line and a curve. `curve` true turns a line into a cubic whose control
/// points sit at the thirds of the segment; false flattens a curve back to a
/// line. Other segments are copied through untouched.
fn segment_curve(path: &BezPath, handle_index: usize, curve: bool) -> Result<BezPath> {
    let mut k = 0usize;
    let mut prev = Point::ZERO;
    let mut changed = false;
    let mut out = BezPath::new();
    for el in path.elements() {
        match *el {
            PathEl::MoveTo(p) => {
                out.move_to(p);
                prev = p;
                k += 1;
            }
            PathEl::LineTo(p) => {
                if curve && k == handle_index {
                    let c1 = prev + (p - prev) * (1.0 / 3.0);
                    let c2 = prev + (p - prev) * (2.0 / 3.0);
                    out.curve_to(c1, c2, p);
                    changed = true;
                } else {
                    out.line_to(p);
                }
                prev = p;
                k += 1;
            }
            PathEl::QuadTo(c, p) => {
                if !curve && k + 1 == handle_index {
                    out.line_to(p);
                    changed = true;
                } else {
                    out.quad_to(c, p);
                }
                prev = p;
                k += 2;
            }
            PathEl::CurveTo(c1, c2, p) => {
                if !curve && k + 2 == handle_index {
                    out.line_to(p);
                    changed = true;
                } else {
                    out.curve_to(c1, c2, p);
                }
                prev = p;
                k += 3;
            }
            PathEl::ClosePath => out.close_path(),
        }
    }
    if !changed {
        let what = if curve {
            "that segment is not a line"
        } else {
            "that segment is not a curve"
        };
        return Err(Error::new(ErrorCode::Validation, what)
            .with_hint("Pick an on-curve point whose outgoing segment has the other shape."));
    }
    Ok(out)
}

/// Turn the segment ending at the handle `id` into a curve (or back into a
/// line when `curve` is false), for a designer shaping a skeleton.
pub fn set_segment_curve(glyph: &Glyph, id: &str, curve: bool) -> Result<Moved> {
    let handle = find_handle(glyph, id)?;
    if glyph.baked {
        let mut outline = glyph.outline.clone();
        let contour = &mut outline[handle.path];
        contour.path = SvgPath::from_bezpath(&segment_curve(
            &contour.path.to_bezpath()?,
            handle.index,
            curve,
        )?);
        Ok(Moved::Outline(outline))
    } else {
        let mut strokes = glyph.strokes.clone();
        let stroke = &mut strokes[handle.path];
        stroke.skeleton = SvgPath::from_bezpath(&segment_curve(
            &stroke.skeleton.to_bezpath()?,
            handle.index,
            curve,
        )?);
        Ok(Moved::Strokes(strokes))
    }
}

/// The handle called `id`, or a not-found error naming the glyph.
fn find_handle(glyph: &Glyph, id: &str) -> Result<Handle> {
    handles_of(glyph)?
        .into_iter()
        .find(|h| h.id == id)
        .ok_or_else(|| {
            Error::new(
                ErrorCode::NotFound,
                format!("no handle `{id}` on `{}`", glyph.name),
            )
        })
}

/// The path that a handle sits on: a stroke's skeleton, or a baked contour.
fn path_of(glyph: &Glyph, path: usize) -> Result<BezPath> {
    if glyph.baked {
        glyph.outline[path].path.to_bezpath()
    } else {
        glyph.strokes[path].skeleton.to_bezpath()
    }
}

/// The glyph's strokes (or outline) with path `path` replaced by `new`.
fn with_path(glyph: &Glyph, path: usize, new: &BezPath) -> Moved {
    if glyph.baked {
        let mut outline = glyph.outline.clone();
        outline[path].path = SvgPath::from_bezpath(new);
        Moved::Outline(outline)
    } else {
        let mut strokes = glyph.strokes.clone();
        strokes[path].skeleton = SvgPath::from_bezpath(new);
        Moved::Strokes(strokes)
    }
}

/// A path taken apart: where it starts, one element per segment, and
/// whether it closes. Point indices count the way that `points_of` counts, so
/// a handle index names a segment's end (or one of its controls) directly.
struct Segments {
    start: Point,
    segments: Vec<PathEl>,
    closed: bool,
}

impl Segments {
    fn of(path: &BezPath) -> Result<Self> {
        let mut els = path.elements().iter();
        let start = match els.next() {
            Some(PathEl::MoveTo(p)) => *p,
            _ => {
                return Err(Error::new(
                    ErrorCode::Validation,
                    "that path does not start with a move",
                ));
            }
        };
        let mut segments = Vec::new();
        let mut closed = false;
        for el in els {
            if closed {
                return Err(
                    Error::new(ErrorCode::Validation, "that path goes on after closing")
                        .with_hint("Points are added and deleted on one subpath at a time."),
                );
            }
            match *el {
                PathEl::MoveTo(_) => {
                    return Err(Error::new(
                        ErrorCode::Validation,
                        "that path has more than one subpath",
                    )
                    .with_hint("Points are added and deleted on one subpath at a time."));
                }
                PathEl::ClosePath => closed = true,
                seg => segments.push(seg),
            }
        }
        Ok(Segments {
            start,
            segments,
            closed,
        })
    }

    fn point_count(el: &PathEl) -> usize {
        match el {
            PathEl::LineTo(_) => 1,
            PathEl::QuadTo(..) => 2,
            PathEl::CurveTo(..) => 3,
            PathEl::MoveTo(_) | PathEl::ClosePath => 0,
        }
    }

    /// The handle index of the on-curve point that ends segment `k`.
    fn end_index(&self, k: usize) -> usize {
        self.segments[..=k].iter().map(Self::point_count).sum()
    }

    fn end_point(&self, k: usize) -> Point {
        match self.segments[k] {
            PathEl::LineTo(p) | PathEl::QuadTo(_, p) | PathEl::CurveTo(_, _, p) => p,
            PathEl::MoveTo(p) => p,
            PathEl::ClosePath => self.start,
        }
    }

    /// The segment whose end is handle `index`; none for the start or a control.
    fn segment_ending_at(&self, index: usize) -> Option<usize> {
        (0..self.segments.len()).find(|&k| self.end_index(k) == index)
    }

    /// A closed path whose last segment lands back on the start by an
    /// explicit segment, so the start is drawn twice.
    fn returns_to_start(&self) -> bool {
        self.closed
            && self
                .segments
                .len()
                .checked_sub(1)
                .is_some_and(|last| self.end_point(last) == self.start)
    }

    /// How many distinct points the path passes through.
    fn on_curve_count(&self) -> usize {
        1 + self.segments.len() - usize::from(self.returns_to_start())
    }

    fn to_path(&self) -> BezPath {
        let mut out = BezPath::new();
        out.move_to(self.start);
        for seg in &self.segments {
            out.push(*seg);
        }
        if self.closed {
            out.close_path();
        }
        out
    }
}

/// Split the segment that ends at the on-curve handle `id` at its middle.
/// A line gets a new point halfway. A curve is subdivided (de Casteljau), so
/// its shape does not change. The new point takes the handle's index, and the
/// old end moves along. Returns the new handle with the edited glyph.
pub fn add_point(glyph: &Glyph, id: &str) -> Result<(Moved, Handle)> {
    let handle = find_handle(glyph, id)?;
    if !handle.on_curve {
        return Err(
            Error::new(ErrorCode::Validation, format!("`{id}` is a control point")).with_hint(
                "Pick an on-curve point; the segment that ends there is split at its middle.",
            ),
        );
    }
    let mut segs = Segments::of(&path_of(glyph, handle.path)?)?;
    let new_index = match segs.segment_ending_at(handle.index) {
        Some(k) => {
            let prev = if k == 0 {
                segs.start
            } else {
                segs.end_point(k - 1)
            };
            let halves = match segs.segments[k] {
                PathEl::LineTo(p) => {
                    vec![PathEl::LineTo(prev.lerp(p, 0.5)), PathEl::LineTo(p)]
                }
                PathEl::QuadTo(c, p) => {
                    let (l, r) = kurbo::QuadBez::new(prev, c, p).subdivide();
                    vec![PathEl::QuadTo(l.p1, l.p2), PathEl::QuadTo(r.p1, r.p2)]
                }
                PathEl::CurveTo(c1, c2, p) => {
                    let (l, r) = kurbo::CubicBez::new(prev, c1, c2, p).subdivide();
                    vec![
                        PathEl::CurveTo(l.p1, l.p2, l.p3),
                        PathEl::CurveTo(r.p1, r.p2, r.p3),
                    ]
                }
                other => vec![other],
            };
            segs.segments.splice(k..=k, halves);
            // The left half has as many points as the whole had, so its end
            // (the new point) takes the old end's index.
            segs.end_index(k)
        }
        None if segs.closed && !segs.segments.is_empty() && !segs.returns_to_start() => {
            // The closing line, from the last point back to the start.
            let last = segs.segments.len() - 1;
            let mid = segs.end_point(last).lerp(segs.start, 0.5);
            segs.segments.push(PathEl::LineTo(mid));
            segs.end_index(last + 1)
        }
        None => {
            return Err(Error::new(
                ErrorCode::Validation,
                format!("`{id}` starts its path; no segment ends there"),
            )
            .with_hint("Pick the next point along the path."));
        }
    };
    let path = segs.to_path();
    let new = points_of(&path)[new_index].0;
    let prefix = id.rsplit_once('-').map(|(p, _)| p).unwrap_or(id);
    Ok((
        with_path(glyph, handle.path, &path),
        Handle {
            id: format!("{prefix}-{new_index}"),
            x: new.x,
            y: new.y,
            on_curve: true,
            path: handle.path,
            index: new_index,
        },
    ))
}

/// Remove the on-curve point `id`, and join its neighbours with a line. The
/// controls of the curves on either side are removed with it. A closed ring
/// keeps at least three points, and an open stroke keeps two.
pub fn delete_point(glyph: &Glyph, id: &str) -> Result<Moved> {
    let handle = find_handle(glyph, id)?;
    if !handle.on_curve {
        return Err(
            Error::new(ErrorCode::Validation, format!("`{id}` is a control point"))
                .with_hint("Pick an on-curve point; its controls go with it."),
        );
    }
    let mut segs = Segments::of(&path_of(glyph, handle.path)?)?;
    let count = segs.on_curve_count();
    let (what, min) = if segs.closed {
        ("a closed ring", 3)
    } else {
        ("an open stroke", 2)
    };
    if count <= min {
        return Err(Error::new(
            ErrorCode::Validation,
            format!(
                "cannot delete `{id}`: {what} keeps at least {min} points and this one has {count}"
            ),
        )
        .with_hint("Move the point instead, or delete the whole stroke."));
    }
    let last = segs.segments.len() - 1;
    let returned = segs.returns_to_start();
    match segs.segment_ending_at(handle.index) {
        // The start is removed: the path begins at the first segment's end. A
        // segment that returned to the start is removed with it, and the close
        // joins the ends.
        None => {
            if returned {
                segs.segments.pop();
            }
            segs.start = segs.end_point(0);
            segs.segments.remove(0);
        }
        Some(k) if k == last && returned => {
            segs.segments.pop();
            segs.start = segs.end_point(0);
            segs.segments.remove(0);
        }
        // The end of an open stroke, or the point before an implicit close.
        Some(k) if k == last => {
            segs.segments.pop();
        }
        Some(k) => {
            let next = segs.end_point(k + 1);
            segs.segments.splice(k..=k + 1, [PathEl::LineTo(next)]);
        }
    }
    Ok(with_path(glyph, handle.path, &segs.to_path()))
}

// Why not the CLI or the UI: moves up to the CLI: `glyph move-handle`, `glyph curve`,
// `glyph add-point` and `glyph delete-point` take these handle names, and cli.rs tests most
// cases. A closed outline's first point and a delete followed by an add are not there yet.
#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::model::{Stroke, StrokeRole, WidthProfile};

    fn glyph() -> Glyph {
        let mut g = Glyph::new("n", vec![], 580.0);
        g.strokes = vec![
            Stroke {
                flourish: None,
                id: "stem".into(),
                role: StrokeRole::Stem,
                skeleton: SvgPath::new("M 90 500 L 90 0"),
                start: None,
                end: None,
                width: WidthProfile::Uniform,
            },
            Stroke {
                flourish: None,
                id: "arch".into(),
                role: StrokeRole::Bowl,
                skeleton: SvgPath::new("M 90 300 C 90 400 200 460 300 460 L 490 0"),
                start: None,
                end: None,
                width: WidthProfile::Uniform,
            },
        ];
        g
    }

    #[test]
    fn handles_name_every_point_and_moves_touch_only_that_point() {
        let g = glyph();
        let handles = handles_of(&g).unwrap();
        let ids: Vec<&str> = handles.iter().map(|h| h.id.as_str()).collect();
        assert_eq!(
            ids,
            vec![
                "handle-stem-0",
                "handle-stem-1",
                "handle-arch-0",
                "handle-arch-1",
                "handle-arch-2",
                "handle-arch-3",
                "handle-arch-4"
            ]
        );
        assert!(!handles[3].on_curve && handles[5].on_curve);
        assert_eq!(handles[1].value(), "90,0");
        let Moved::Strokes(strokes) = move_handle(&g, "handle-stem-1", 20.0, 0.0).unwrap() else {
            panic!("strokes")
        };
        assert_eq!(strokes[0].skeleton.as_str(), "M90,500 L110,0");
        assert_eq!(strokes[1], g.strokes[1]);
        let Moved::Strokes(strokes) = move_handle(&g, "handle-arch-2", 0.0, -10.0).unwrap() else {
            panic!("strokes")
        };
        assert!(strokes[1].skeleton.as_str().contains("200,450"));
        assert!(move_handle(&g, "handle-nope-0", 1.0, 1.0).is_err());
    }

    #[test]
    fn an_on_curve_point_carries_its_controls_unless_moved_alone() {
        let g = glyph();
        // The arch: M 90 300 C 90 400 200 460 300 460 L 490 0. Its curve ends
        // at handle-arch-3 (300,460) with c2 = handle-arch-2 (200,460) beside
        // it; the line to (490,0) has no control, so nothing else follows.
        let Moved::Strokes(smooth) = move_handle(&g, "handle-arch-3", 10.0, -20.0).unwrap() else {
            panic!("strokes")
        };
        let mut moved_glyph = g.clone();
        moved_glyph.strokes = smooth;
        let values: Vec<String> = handles_of(&moved_glyph)
            .unwrap()
            .iter()
            .map(Handle::value)
            .collect();
        assert_eq!(
            values,
            vec![
                "90,500", "90,0", "90,300", "90,400", "210,440", "310,440", "490,0"
            ]
        );
        // A control point moves by itself, wherever it sits.
        let Moved::Strokes(one) = move_handle(&g, "handle-arch-1", 5.0, 0.0).unwrap() else {
            panic!("strokes")
        };
        assert!(
            one[1]
                .skeleton
                .as_str()
                .starts_with("M90,300 C95,400 200,460 300,460")
        );
        // Alone: the on-curve point leaves its control where it was.
        let Moved::Strokes(alone) = move_handle_alone(&g, "handle-arch-3", 10.0, -20.0).unwrap()
        else {
            panic!("strokes")
        };
        assert!(
            alone[1].skeleton.as_str().contains("200,460 310,440"),
            "{}",
            alone[1].skeleton.as_str()
        );
        // The first point of a stroke carries the control after it.
        let Moved::Strokes(start) = move_handle(&g, "handle-arch-0", 0.0, 10.0).unwrap() else {
            panic!("strokes")
        };
        assert!(
            start[1]
                .skeleton
                .as_str()
                .starts_with("M90,310 C90,410 200,460")
        );
    }

    #[test]
    fn a_closed_outline_stays_closed_when_its_first_point_moves() {
        let mut g = glyph();
        g.baked = true;
        g.strokes.clear();
        // A ring whose last curve lands back on the first point.
        g.outline = vec![Contour {
            path: SvgPath::new("M 0 0 C 10 50 90 50 100 0 C 90 -50 10 -50 0 0 Z"),
        }];
        let Moved::Outline(outline) = move_handle(&g, "handle-c0-0", 0.0, 5.0).unwrap() else {
            panic!("outline")
        };
        let d = outline[0].path.as_str();
        // The start, the control after it, the duplicate end and the control
        // before it all rose by five; the far side did not.
        assert!(
            d.starts_with("M0,5 C10,55 90,50 100,0 C90,-50 10,-45 0,5"),
            "{d}"
        );
    }

    #[test]
    fn a_line_segment_becomes_a_curve_and_back() {
        let g = glyph();
        // The stem is "M 90 500 L 90 0": curve its segment (ends at handle-stem-1).
        let Moved::Strokes(curved) = set_segment_curve(&g, "handle-stem-1", true).unwrap() else {
            panic!("strokes")
        };
        // A cubic curve whose control points sit on the thirds of the vertical.
        let d = curved[0].skeleton.as_str();
        assert!(d.contains('C'), "{d}");
        // The curve has three more handles now: two control points plus the end.
        let mut curved_glyph = g.clone();
        curved_glyph.strokes = curved;
        assert_eq!(handles_of(&curved_glyph).unwrap().len(), 9);
        // Flattening it back: the endpoint is now the third point of the curve.
        let Moved::Strokes(straight) =
            set_segment_curve(&curved_glyph, "handle-stem-3", false).unwrap()
        else {
            panic!("strokes")
        };
        assert_eq!(straight[0].skeleton.as_str(), "M90,500 L90,0");
        // Curving a segment that is already a curve is refused.
        assert!(set_segment_curve(&curved_glyph, "handle-stem-3", true).is_err());
    }

    fn with(g: &Glyph, moved: Moved) -> Glyph {
        let mut out = g.clone();
        match moved {
            Moved::Strokes(strokes) => out.strokes = strokes,
            Moved::Outline(outline) => out.outline = outline,
        }
        out
    }

    #[test]
    fn a_line_split_keeps_its_endpoints_and_puts_the_new_point_halfway() {
        let g = glyph();
        let (moved, new) = add_point(&g, "handle-stem-1").unwrap();
        assert_eq!(new.id, "handle-stem-1");
        assert_eq!(new.value(), "90,250");
        let split = with(&g, moved);
        assert_eq!(split.strokes[0].skeleton.as_str(), "M90,500 L90,250 L90,0");
        let values: Vec<String> = handles_of(&split)
            .unwrap()
            .iter()
            .filter(|h| h.path == 0)
            .map(Handle::value)
            .collect();
        assert_eq!(values, vec!["90,500", "90,250", "90,0"]);
        // A control point, the start of an open stroke and an unknown handle
        // are refused with a way forward.
        let err = add_point(&g, "handle-arch-1").unwrap_err();
        assert!(err.to_string().contains("control point"), "{err}");
        let err = add_point(&g, "handle-arch-0").unwrap_err();
        assert!(err.to_string().contains("starts its path"), "{err}");
        assert!(add_point(&g, "handle-nope-0").is_err());
    }

    #[test]
    fn a_curve_split_keeps_its_shape() {
        let g = glyph();
        // The arch's curve ends at handle-arch-3.
        let before = kurbo::CubicBez::new(
            Point::new(90.0, 300.0),
            Point::new(90.0, 400.0),
            Point::new(200.0, 460.0),
            Point::new(300.0, 460.0),
        );
        let (moved, new) = add_point(&g, "handle-arch-3").unwrap();
        assert_eq!(new.id, "handle-arch-3");
        let split = with(&g, moved);
        let path = split.strokes[1].skeleton.to_bezpath().unwrap();
        let els = path.elements();
        let (PathEl::CurveTo(a1, a2, a3), PathEl::CurveTo(b1, b2, b3)) = (els[1], els[2]) else {
            panic!("two curves: {els:?}")
        };
        let left = kurbo::CubicBez::new(before.p0, a1, a2, a3);
        let right = kurbo::CubicBez::new(a3, b1, b2, b3);
        for i in 0..=100 {
            let t = f64::from(i) / 100.0;
            let want = before.eval(t);
            let got = if t <= 0.5 {
                left.eval(t * 2.0)
            } else {
                right.eval((t - 0.5) * 2.0)
            };
            assert!((want - got).hypot() < 1e-6, "t={t}: {want:?} vs {got:?}");
        }
        // The new point is the curve's middle, and the old end moved along by
        // one curve's worth of points; the line after it is untouched.
        assert_eq!(new.index, 3);
        let handles = handles_of(&split).unwrap();
        assert_eq!(handles.len(), 10);
        // (The stem's two handles come first in the glyph's list.)
        assert_eq!(handles[2 + 6].value(), "300,460");
        assert_eq!(handles[2 + 7].value(), "490,0");
    }

    #[test]
    fn delete_then_add_is_not_identity_but_leaves_a_valid_path() {
        let g = glyph();
        // Deleting the curve's end joins the start to the line's end; the
        // controls go with it.
        let cut = with(&g, delete_point(&g, "handle-arch-3").unwrap());
        assert_eq!(cut.strokes[1].skeleton.as_str(), "M90,300 L490,0");
        let (moved, new) = add_point(&cut, "handle-arch-1").unwrap();
        let back = with(&cut, moved);
        assert_eq!(new.value(), "290,150");
        assert_eq!(back.strokes[1].skeleton.as_str(), "M90,300 L290,150 L490,0");
        assert_ne!(back.strokes[1].skeleton, g.strokes[1].skeleton);
        assert!(back.validate().is_ok());
        assert_eq!(handles_of(&back).unwrap().len(), 5);
        // Deleting the last point of an open stroke removes its segment.
        // Deleting the first point makes the next point the start.
        let tail = with(&back, delete_point(&back, "handle-arch-2").unwrap());
        assert_eq!(tail.strokes[1].skeleton.as_str(), "M90,300 L290,150");
        let head = with(&back, delete_point(&back, "handle-arch-0").unwrap());
        assert_eq!(head.strokes[1].skeleton.as_str(), "M290,150 L490,0");
    }

    #[test]
    fn deleting_below_the_minimum_is_refused_with_the_count() {
        let g = glyph();
        let err = delete_point(&g, "handle-stem-1").unwrap_err();
        assert!(
            err.to_string()
                .contains("an open stroke keeps at least 2 points and this one has 2"),
            "{err}"
        );
        let err = delete_point(&g, "handle-arch-1").unwrap_err();
        assert!(err.to_string().contains("control point"), "{err}");

        let mut ring = glyph();
        ring.baked = true;
        ring.strokes.clear();
        // A ring of four whose last curve lands back on the start.
        ring.outline = vec![Contour {
            path: SvgPath::new(
                "M 0 0 L 100 0 C 120 50 80 100 0 100 L -50 50 C -30 20 -20 10 0 0 Z",
            ),
        }];
        // Deleting the start: the ring begins at the next point, and the
        // curve back to the start is removed. The close joins them by a line.
        let Moved::Outline(outline) = delete_point(&ring, "handle-c0-0").unwrap() else {
            panic!("outline")
        };
        assert_eq!(
            outline[0].path.as_str(),
            "M100,0 C120,50 80,100 0,100 L-50,50 Z"
        );
        // The same by its twin at the end of the ring.
        let Moved::Outline(twin) = delete_point(&ring, "handle-c0-8").unwrap() else {
            panic!("outline")
        };
        assert_eq!(twin, outline);
        // With three points left, the ring keeps them.
        let mut three = ring.clone();
        three.outline = outline;
        let err = delete_point(&three, "handle-c0-4").unwrap_err();
        assert!(
            err.to_string()
                .contains("a closed ring keeps at least 3 points and this one has 3"),
            "{err}"
        );
        // The closing line of a ring can take a point too.
        let (moved, new) = add_point(&three, "handle-c0-0").unwrap();
        assert_eq!(new.value(), "25,25");
        let Moved::Outline(five) = moved else {
            panic!("outline")
        };
        assert_eq!(
            five[0].path.as_str(),
            "M100,0 C120,50 80,100 0,100 L-50,50 L25,25 Z"
        );
    }
}
