//! Shapes drawn exactly from their numbers: true circular arcs (one cubic per
//! quarter turn or less, the standard `4/3·tan(θ/4)` handles), straight flanks
//! tangent to a circle, and flames built from a half circle and two cubics.
//! Every outer contour winds counter-clockwise (y up), and every hole winds
//! clockwise, as in the outlines that the expander draws.

use kurbo::{Affine, BezPath, Point, Vec2};

use crate::model::{
    Component, Font, Glyph, Shape, mark_glyph_name, mark_of_glyph, validate_glyph_name,
};
use crate::ops::Op;
use crate::{Error, ErrorCode, Result};

/// The contours that make up a shape: the outer one first, the holes after.
pub fn shape_contours(shape: &Shape) -> Result<Vec<BezPath>> {
    shape.validate()?;
    Ok(match *shape {
        Shape::Circle { cx, cy, r } => vec![ellipse(Point::new(cx, cy), r, r, 0.0)],
        Shape::Ellipse {
            cx,
            cy,
            rx,
            ry,
            angle_deg,
        } => vec![ellipse(Point::new(cx, cy), rx, ry, angle_deg)],
        Shape::Arc {
            cx,
            cy,
            r,
            width,
            start_deg,
            end_deg,
        } => band(Point::new(cx, cy), r, width, start_deg, end_deg),
        Shape::Drop {
            cx,
            cy,
            r,
            apex,
            angle_deg,
        } => vec![drop(Point::new(cx, cy), r, apex, angle_deg)],
        Shape::Flame {
            cx,
            cy,
            r,
            height,
            lean,
            tongue,
        } => {
            let c = Point::new(cx, cy);
            let mut out = vec![flame(c, r, height, lean)];
            if let Some(t) = tongue {
                // The tongue: the same flame, smaller, and curving the other
                // way. It sits low in the body so that it stays inside, and it
                // is cut out as a hole.
                let inner_c = c + Vec2::new(lean * r * 0.25, r * 0.15);
                out.push(reversed(&flame(inner_c, r * t, height, -lean)));
            }
            out
        }
        Shape::Rectangle {
            cx,
            cy,
            width,
            height,
        } => {
            let (x0, y0) = (cx - width / 2.0, cy - height / 2.0);
            vec![polygon(&[
                [x0, y0],
                [x0 + width, y0],
                [x0 + width, y0 + height],
                [x0, y0 + height],
            ])]
        }
        Shape::Polygon { ref points } => vec![polygon(points)],
    })
}

/// A closed straight-sided contour through `points`, wound counter-clockwise
/// in whichever order the points were given.
fn polygon(points: &[[f64; 2]]) -> BezPath {
    let mut ordered: Vec<[f64; 2]> = points.to_vec();
    if crate::model::polygon_area(points) < 0.0 {
        ordered.reverse();
    }
    let mut p = BezPath::new();
    for (i, [x, y]) in ordered.iter().enumerate() {
        if i == 0 {
            p.move_to((*x, *y));
        } else {
            p.line_to((*x, *y));
        }
    }
    p.close_path();
    p
}

/// Every shape of a glyph, as contours.
pub fn contours_of(shapes: &[Shape]) -> Result<Vec<BezPath>> {
    let mut out = Vec::new();
    for s in shapes {
        out.extend(shape_contours(s)?);
    }
    Ok(out)
}

/// Append to `path` the cubic segments of a circular arc of radius `r` about
/// `c`. The arc runs from angle `a0` to `a1` (radians, counter-clockwise when
/// `a1 > a0`), and the current point of `path` is the arc's start. Each piece
/// spans at most a quarter turn, with handles `4/3·tan(θ/4)·r` long. This is
/// the standard arc, as exact as cubics can draw it.
fn arc_to(path: &mut BezPath, c: Point, rx: f64, ry: f64, a0: f64, a1: f64, map: Affine) {
    let sweep = a1 - a0;
    let pieces = (sweep.abs() / std::f64::consts::FRAC_PI_2 - 1e-9)
        .ceil()
        .max(1.0) as usize;
    let step = sweep / pieces as f64;
    let k = 4.0 / 3.0 * (step / 4.0).tan();
    let at = |a: f64| Point::new(rx * a.cos(), ry * a.sin());
    let tangent = |a: f64| Vec2::new(-rx * a.sin(), ry * a.cos());
    let place = |p: Point| c + (map * p).to_vec2();
    for i in 0..pieces {
        let s = a0 + step * i as f64;
        let e = s + step;
        let p0 = at(s);
        let p3 = at(e);
        path.curve_to(
            place(p0 + tangent(s) * k),
            place(p3 - tangent(e) * k),
            place(p3),
        );
    }
}

fn ellipse(c: Point, rx: f64, ry: f64, angle_deg: f64) -> BezPath {
    let map = Affine::rotate(angle_deg.to_radians());
    let mut p = BezPath::new();
    p.move_to(c + (map * Point::new(rx, 0.0)).to_vec2());
    arc_to(&mut p, c, rx, ry, 0.0, std::f64::consts::TAU, map);
    p.close_path();
    p
}

fn band(c: Point, r: f64, width: f64, start_deg: f64, end_deg: f64) -> Vec<BezPath> {
    let (outer, inner) = (r + width / 2.0, r - width / 2.0);
    let (a0, a1) = if end_deg >= start_deg {
        (start_deg.to_radians(), end_deg.to_radians())
    } else {
        (end_deg.to_radians(), start_deg.to_radians())
    };
    let id = Affine::IDENTITY;
    if a1 - a0 >= std::f64::consts::TAU - 1e-9 {
        // A full turn: the ring and its hole.
        let ring = ellipse(c, outer, outer, 0.0);
        let hole = reversed(&ellipse(c, inner, inner, 0.0));
        return vec![ring, hole];
    }
    let mut p = BezPath::new();
    p.move_to(c + Vec2::new(outer * a0.cos(), outer * a0.sin()));
    arc_to(&mut p, c, outer, outer, a0, a1, id);
    p.line_to(c + Vec2::new(inner * a1.cos(), inner * a1.sin()));
    arc_to(&mut p, c, inner, inner, a1, a0, id);
    p.close_path();
    vec![p]
}

/// The drop. Its apex lies `apex·r` from the centre, in the direction that is
/// `angle_deg` from straight up. The flanks touch the circle where a radius
/// meets them at a right angle, `acos(1/apex)` on either side of the apex
/// direction.
fn drop(c: Point, r: f64, apex: f64, angle_deg: f64) -> BezPath {
    let up = std::f64::consts::FRAC_PI_2 + angle_deg.to_radians();
    let phi = (1.0 / apex).acos();
    let tip = c + Vec2::new(up.cos(), up.sin()) * (apex * r);
    let left = up + phi;
    let right = up - phi + std::f64::consts::TAU;
    let mut p = BezPath::new();
    p.move_to(tip);
    p.line_to(c + Vec2::new(left.cos(), left.sin()) * r);
    arc_to(&mut p, c, r, r, left, right, Affine::IDENTITY);
    p.close_path();
    p
}

/// The flame, made of three parts:
///
/// - the bottom half of a circle;
/// - a convex flank up the left, from the circle's leftmost point;
/// - an S-shaped flank down the right, to the circle's rightmost point.
///
/// Both flanks leave the circle straight up, so the joins are smooth.
fn flame(c: Point, r: f64, height: f64, lean: f64) -> BezPath {
    let h = height * r;
    let tip = c + Vec2::new(lean * r, h);
    let left = c + Vec2::new(-r, 0.0);
    let right = c + Vec2::new(r, 0.0);
    let mut p = BezPath::new();
    p.move_to(tip);
    // The convex flank bulges out to the left and meets the circle going
    // down.
    p.curve_to(
        tip + Vec2::new(-0.45 * r, -0.30 * h),
        left + Vec2::new(0.0, 0.45 * h),
        left,
    );
    arc_to(
        &mut p,
        c,
        r,
        r,
        std::f64::consts::PI,
        std::f64::consts::TAU,
        Affine::IDENTITY,
    );
    // The S-shaped flank leaves the circle straight up and swells out. Then
    // it turns in under the tip, so that the tip leans.
    p.curve_to(
        right + Vec2::new(0.0, 0.55 * h),
        tip + Vec2::new(-0.35 * r, -0.35 * h),
        tip,
    );
    p.close_path();
    p
}

/// The same contour traced the other way round: a hole.
fn reversed(path: &BezPath) -> BezPath {
    use kurbo::PathEl;
    let els = path.elements();
    let Some(PathEl::MoveTo(start)) = els.first().copied() else {
        return path.clone();
    };
    // Collect segments as (from, el) so that each one can be traced
    // backwards.
    let mut segs: Vec<(Point, PathEl)> = Vec::new();
    let mut cur = start;
    for el in &els[1..] {
        match *el {
            PathEl::LineTo(p) => {
                segs.push((cur, *el));
                cur = p;
            }
            PathEl::CurveTo(_, _, p) | PathEl::QuadTo(_, p) => {
                segs.push((cur, *el));
                cur = p;
            }
            _ => {}
        }
    }
    let mut out = BezPath::new();
    out.move_to(cur);
    for (from, el) in segs.iter().rev() {
        match *el {
            PathEl::LineTo(_) => out.line_to(*from),
            PathEl::CurveTo(a, b, _) => out.curve_to(b, a, *from),
            PathEl::QuadTo(a, _) => out.quad_to(a, *from),
            _ => {}
        }
    }
    out.close_path();
    out
}

/// A mark as the font holds it: its name, its shapes, and the glyphs that
/// place it, in the font's order.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct MarkInfo {
    pub name: String,
    pub glyph: String,
    pub shapes: Vec<Shape>,
    pub placed_in: Vec<String>,
}

/// One placement of a mark in a glyph, read back from its component. It holds
/// where the mark's origin lands, its scale and its turn. `index` is the
/// component's position in the glyph.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Placement {
    pub index: usize,
    pub mark: String,
    pub x: f64,
    pub y: f64,
    pub scale: f64,
    pub rotate_deg: f64,
}

/// Every mark of the font.
pub fn mark_list(font: &Font) -> Vec<MarkInfo> {
    font.ordered_glyphs()
        .filter_map(|g| {
            mark_of_glyph(&g.name).map(|m| MarkInfo {
                name: m.to_owned(),
                glyph: g.name.clone(),
                shapes: g.shapes.clone(),
                placed_in: placed_in(font, &g.name),
            })
        })
        .collect()
}

/// The glyphs that place `glyph` as a component, in the font's order.
pub fn placed_in(font: &Font, glyph: &str) -> Vec<String> {
    font.ordered_glyphs()
        .filter(|g| g.components.iter().any(|c| c.base == glyph))
        .map(|g| g.name.clone())
        .collect()
}

/// The marks that a glyph places, in component order. These are the marks
/// that `font mark set` defines and `glyph place-mark` places, and their
/// glyphs are named `_mark.<mark>`.
pub fn placements(font: &Font, glyph: &str) -> Result<Vec<Placement>> {
    Ok(font
        .glyph(glyph)?
        .components
        .iter()
        .enumerate()
        .filter_map(|(index, c)| {
            let mark = mark_of_glyph(&c.base)?;
            let [a, b, _, _, x, y] = c.transform;
            Some(Placement {
                index,
                mark: mark.to_owned(),
                x,
                y,
                scale: a.hypot(b),
                rotate_deg: b.atan2(a).to_degrees(),
            })
        })
        .collect())
}

/// Whether the glyph named `base` is a mark of any kind: a `_mark.<name>`
/// glyph, or a glyph that carries a `_` anchor (a combining accent). A font
/// can hold both kinds at once. `glyph remove-mark` removes either kind,
/// while `glyph remove-part` leaves marks alone.
fn is_mark_base(font: &Font, base: &str) -> bool {
    mark_of_glyph(base).is_some() || font.glyphs.get(base).is_some_and(Glyph::is_mark)
}

/// The placements of the mark `mark` in `glyph`, in component order. A
/// placement is either a `_mark.<mark>` glyph that `glyph place-mark` placed,
/// or a mark glyph (a combining accent) named `mark` and drawn into an
/// accented letter. `glyph remove-mark` removes every placement of either
/// kind.
pub fn placements_of(font: &Font, glyph: &str, mark: &str) -> Result<Vec<Placement>> {
    Ok(font
        .glyph(glyph)?
        .components
        .iter()
        .enumerate()
        .filter_map(|(index, c)| {
            let named = mark_of_glyph(&c.base) == Some(mark)
                || font
                    .glyphs
                    .get(&c.base)
                    .is_some_and(|g| g.is_mark() && g.name == mark);
            if !named {
                return None;
            }
            let [a, b, _, _, x, y] = c.transform;
            Some(Placement {
                index,
                mark: mark.to_owned(),
                x,
                y,
                scale: a.hypot(b),
                rotate_deg: b.atan2(a).to_degrees(),
            })
        })
        .collect())
}

pub fn mark_missing(mark: &str) -> Error {
    Error::new(ErrorCode::NotFound, format!("there is no mark `{mark}`")).with_hint(format!(
        "Define it first: loveletter font mark set {mark} --shape '{{\"kind\":\"drop\",\"r\":45}}'; `font mark list` shows the marks there are."
    ))
}

/// Define a mark, or change it everywhere it is placed: one undo step.
pub fn mark_set_op(font: &Font, mark: &str, shapes: Vec<Shape>) -> Result<Op> {
    let glyph = mark_glyph_name(mark);
    validate_glyph_name(&glyph)?;
    validate_all(&shapes)?;
    let set = Op::SetShapes {
        glyph: glyph.clone(),
        shapes,
    };
    Ok(if font.glyphs.contains_key(&glyph) {
        set
    } else {
        Op::Batch {
            label: Some(format!("set mark {mark}")),
            ops: vec![
                Op::AddGlyph {
                    name: glyph,
                    unicodes: Vec::new(),
                    advance: 0.0,
                },
                set,
            ],
        }
    })
}

/// Delete a mark that no glyph places any more.
pub fn mark_delete_op(font: &Font, mark: &str) -> Result<Op> {
    let glyph = mark_glyph_name(mark);
    if !font.glyphs.contains_key(&glyph) {
        return Err(mark_missing(mark));
    }
    let users = placed_in(font, &glyph);
    if let Some(first) = users.first() {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("mark `{mark}` is still placed in {}", users.join(", ")),
        )
        .with_hint(format!(
            "Take it out first: loveletter glyph remove-mark {first} {mark}"
        )));
    }
    Ok(Op::DeleteGlyph { name: glyph })
}

fn check_placement(scale: f64, rotate_deg: f64, x: f64, y: f64) -> Result<()> {
    if !(scale.is_finite() && scale > 0.0) || ![rotate_deg, x, y].iter().all(|v| v.is_finite()) {
        return Err(Error::new(
            ErrorCode::Validation,
            "--scale must be greater than 0 and --rotate a number",
        )
        .with_hint("E.g. --scale 0.8 --rotate 15."));
    }
    Ok(())
}

/// Place a mark in a glyph, with its origin at `(x, y)`, scaled and turned
/// about that origin. One undo step.
pub fn place_mark_op(
    font: &Font,
    glyph: &str,
    mark: &str,
    (x, y): (f64, f64),
    scale: f64,
    rotate_deg: f64,
) -> Result<Op> {
    check_placement(scale, rotate_deg, x, y)?;
    let base = mark_glyph_name(mark);
    if !font.glyphs.contains_key(&base) {
        return Err(mark_missing(mark));
    }
    let mut components = font.glyph(glyph)?.components.clone();
    components.push(Component::placed(base, x, y, scale, rotate_deg));
    Ok(Op::SetComponents {
        glyph: glyph.to_owned(),
        components,
    })
}

fn placement_missing(glyph: &str, index: usize) -> Error {
    Error::new(
        ErrorCode::Validation,
        format!("glyph `{glyph}` has no placed mark number {}", index + 1),
    )
    .with_hint(format!(
        "Run `loveletter glyph show {glyph}` to see its components."
    ))
}

/// Move, scale or turn one placed mark (component `index`). One undo step.
pub fn move_placement_op(
    font: &Font,
    glyph: &str,
    index: usize,
    (x, y): (f64, f64),
    scale: f64,
    rotate_deg: f64,
) -> Result<Op> {
    check_placement(scale, rotate_deg, x, y)?;
    let mut components = font.glyph(glyph)?.components.clone();
    let Some(c) = components
        .get_mut(index)
        .filter(|c| mark_of_glyph(&c.base).is_some())
    else {
        return Err(placement_missing(glyph, index));
    };
    *c = Component::placed(c.base.clone(), x, y, scale, rotate_deg);
    Ok(Op::SetComponents {
        glyph: glyph.to_owned(),
        components,
    })
}

/// Where the placed mark `index` (a component position) sits on its glyph, in
/// font units. This is the mark's own outline under the placement's
/// transform. A canvas uses it to hit-test and frame a placement. `None` when
/// there is no such placement or the mark draws nothing.
pub fn placement_bounds(font: &Font, glyph: &str, index: usize) -> Option<kurbo::Rect> {
    use kurbo::Shape as _;
    let component = font.glyph(glyph).ok()?.components.get(index)?;
    mark_of_glyph(&component.base)?;
    let mark = font.glyph(&component.base).ok()?;
    let mut bounds: Option<kurbo::Rect> = None;
    for contour in &mark.outline {
        let path = component.affine() * contour.path.to_bezpath().ok()?;
        let b = path.bounding_box();
        bounds = Some(bounds.map_or(b, |r| r.union(b)));
    }
    bounds
}

/// Move the placed mark `index` by `(dx, dy)` font units, and keep its scale
/// and turn. A drag or an arrow key on the canvas calls this. It makes one
/// undo step, the same op that a move in the Marks in Glyph sheet makes.
pub fn nudge_placement_op(
    font: &Font,
    glyph: &str,
    index: usize,
    (dx, dy): (f64, f64),
) -> Result<Op> {
    let placed = placements(font, glyph)?;
    let Some(p) = placed.iter().find(|p| p.index == index) else {
        return Err(placement_missing(glyph, index));
    };
    move_placement_op(
        font,
        glyph,
        index,
        (p.x + dx, p.y + dy),
        p.scale,
        p.rotate_deg,
    )
}

/// Scale the placed mark `index` by `scale_by` and turn it by `rotate_by_deg`
/// (counter-clockwise) about its own origin, and keep its place. A key or a
/// handle drag on the canvas calls this. It makes one undo step, the same op
/// that a move in the Marks in Glyph sheet makes. The scale is rounded to a
/// thousandth. The turn is rounded to a tenth of a degree, within (-180, 180].
pub fn turn_placement_op(
    font: &Font,
    glyph: &str,
    index: usize,
    scale_by: f64,
    rotate_by_deg: f64,
) -> Result<Op> {
    let placed = placements(font, glyph)?;
    let Some(p) = placed.iter().find(|p| p.index == index) else {
        return Err(placement_missing(glyph, index));
    };
    let scale = (p.scale * scale_by * 1000.0).round() / 1000.0;
    let mut turn = ((p.rotate_deg + rotate_by_deg) * 10.0).round() / 10.0;
    turn = turn.rem_euclid(360.0);
    if turn > 180.0 {
        turn -= 360.0;
    }
    move_placement_op(font, glyph, index, (p.x, p.y), scale, turn)
}

/// Take placed marks out of a glyph by component index. One undo step.
pub fn remove_placements_op(font: &Font, glyph: &str, indices: &[usize]) -> Result<Op> {
    let components = font.glyph(glyph)?.components.clone();
    for &i in indices {
        if !components
            .get(i)
            .is_some_and(|c| is_mark_base(font, &c.base))
        {
            return Err(placement_missing(glyph, i));
        }
    }
    Ok(Op::SetComponents {
        glyph: glyph.to_owned(),
        components: components
            .into_iter()
            .enumerate()
            .filter(|(i, _)| !indices.contains(i))
            .map(|(_, c)| c)
            .collect(),
    })
}

/// Refuse a shape list that cannot be drawn, before anything changes.
pub fn validate_all(shapes: &[Shape]) -> Result<()> {
    for (i, s) in shapes.iter().enumerate() {
        s.validate().map_err(|e| {
            Error::new(
                ErrorCode::Validation,
                format!("shape {} ({}): {}", i + 1, s.kind(), e.message),
            )
            .with_hint(
                e.hint
                    .clone()
                    .unwrap_or_else(|| "Check the shape's numbers.".into()),
            )
        })?;
    }
    Ok(())
}

// Why not the CLI or the UI: a reply shows only the path strings of a shape. These tests
// measure how exact it is: tangency, winding, a circle's radius.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use kurbo::{ParamCurve, ParamCurveDeriv, PathSeg, Shape as _};

    fn signed_area(p: &BezPath) -> f64 {
        p.area()
    }

    #[test]
    fn a_circle_is_a_true_circle_within_a_hair() {
        let p = ellipse(Point::new(10.0, 20.0), 50.0, 50.0, 0.0);
        let mut worst: f64 = 0.0;
        for seg in p.segments() {
            for i in 0..=20 {
                let q = seg.eval(i as f64 / 20.0);
                worst = worst.max(((q - Point::new(10.0, 20.0)).hypot() - 50.0).abs());
            }
        }
        // The standard 4-cubic circle is off by at most 0.027% of r.
        assert!(worst < 50.0 * 0.0003, "{worst}");
        assert!(
            signed_area(&p) > 0.0,
            "outer contours wind counter-clockwise"
        );
    }

    #[test]
    fn a_drops_flanks_touch_its_circle_at_a_right_angle() {
        for angle in [0.0, 30.0, -90.0] {
            let c = Point::new(100.0, 200.0);
            let p = drop(c, 45.0, 2.2, angle);
            let segs: Vec<PathSeg> = p.segments().collect();
            // Flank into the circle, and the circle back out to the flank.
            let PathSeg::Line(first) = segs[0] else {
                panic!("the drop starts with a flank")
            };
            let PathSeg::Line(last) = segs[segs.len() - 1] else {
                panic!("the drop ends with a flank")
            };
            for (touch, dir) in [
                (first.p1, first.p1 - first.p0),
                (last.p0, last.p1 - last.p0),
            ] {
                let radius = touch - c;
                assert!((radius.hypot() - 45.0).abs() < 1e-9);
                let cos = radius.dot(dir) / (radius.hypot() * dir.hypot());
                assert!(cos.abs() < 1e-6, "flank not tangent at {angle}°: {cos}");
            }
            // The arc leaves each touch point along the flank's direction.
            let PathSeg::Cubic(arc0) = segs[1] else {
                panic!()
            };
            let d = arc0.deriv().eval(0.0).to_vec2();
            let f = first.p1 - first.p0;
            assert!((d.cross(f)).abs() / (d.hypot() * f.hypot()) < 1e-6);
            // The apex is 2.2 radii out.
            assert!(((first.p0 - c).hypot() - 99.0).abs() < 1e-9);
            assert!(signed_area(&p) > 0.0);
        }
    }

    #[test]
    fn a_flame_with_a_tongue_is_an_outer_ring_and_a_hole_inside_it() {
        let shape = Shape::Flame {
            cx: 0.0,
            cy: 0.0,
            r: 40.0,
            height: 3.0,
            lean: 0.35,
            tongue: Some(0.42),
        };
        let contours = shape_contours(&shape).unwrap();
        assert_eq!(contours.len(), 2);
        assert!(signed_area(&contours[0]) > 0.0, "the body winds outward");
        assert!(signed_area(&contours[1]) < 0.0, "the tongue is a hole");
        let outer = contours[0].bounding_box();
        let inner = contours[1].bounding_box();
        assert!(outer.contains(inner.origin()) && outer.contains(Point::new(inner.x1, inner.y1)));
        // The tip is `height` radii up and leans right.
        assert!((outer.y1 - 120.0).abs() < 1.0, "{outer:?}");
    }

    #[test]
    fn a_full_arc_is_a_ring_and_a_partial_one_a_band() {
        let ring = Shape::Arc {
            cx: 0.0,
            cy: 0.0,
            r: 100.0,
            width: 20.0,
            start_deg: 0.0,
            end_deg: 360.0,
        };
        let c = shape_contours(&ring).unwrap();
        assert_eq!(c.len(), 2);
        assert!(signed_area(&c[0]) > 0.0 && signed_area(&c[1]) < 0.0);
        let half = Shape::Arc {
            cx: 0.0,
            cy: 0.0,
            r: 100.0,
            width: 20.0,
            start_deg: 180.0,
            end_deg: 0.0,
        };
        let c = shape_contours(&half).unwrap();
        assert_eq!(c.len(), 1);
        assert!(signed_area(&c[0]) > 0.0);
        // Half an annulus between radii 90 and 110.
        let expected = std::f64::consts::PI * (110.0_f64.powi(2) - 90.0_f64.powi(2)) / 2.0;
        assert!((signed_area(&c[0]) - expected).abs() / expected < 1e-3);
    }

    #[test]
    fn a_placed_mark_is_framed_where_it_sits_and_a_nudge_keeps_its_scale_and_turn() {
        // Unit: the canvas uses the frame to hit-test and the nudge to drag.
        // Neither number is in a CLI reply.
        use crate::model::{Component, Font, Glyph, mark_glyph_name};
        use crate::ops::apply;
        let mut font = Font::new("T", "Regular", crate::model::Metrics::default());
        let mark = mark_glyph_name("dot");
        for name in [mark.as_str(), "a"] {
            font.insert_glyph(Glyph::new(name, vec![], 500.0));
        }
        let circle = Shape::Circle {
            cx: 0.0,
            cy: 0.0,
            r: 40.0,
        };
        apply(
            &mut font,
            &Op::SetShapes {
                glyph: mark.clone(),
                shapes: vec![circle],
            },
        )
        .unwrap();
        apply(
            &mut font,
            &Op::SetComponents {
                glyph: "a".into(),
                components: vec![Component::placed(mark, 100.0, 600.0, 2.0, 30.0)],
            },
        )
        .unwrap();
        let frame = placement_bounds(&font, "a", 0).unwrap();
        assert!((frame.center().x - 100.0).abs() < 0.5, "{frame:?}");
        assert!((frame.center().y - 600.0).abs() < 0.5, "{frame:?}");
        assert!((frame.width() - 160.0).abs() < 1.0, "{frame:?}");
        assert!(placement_bounds(&font, "a", 1).is_none());

        let nudge = nudge_placement_op(&font, "a", 0, (10.0, -5.0)).unwrap();
        apply(&mut font, &nudge).unwrap();
        let p = &placements(&font, "a").unwrap()[0];
        assert!(
            (p.x - 110.0).abs() < 1e-9 && (p.y - 595.0).abs() < 1e-9,
            "{p:?}"
        );
        assert!((p.scale - 2.0).abs() < 1e-9, "{p:?}");
        assert!((p.rotate_deg - 30.0).abs() < 1e-9, "{p:?}");
        assert!(nudge_placement_op(&font, "a", 3, (1.0, 0.0)).is_err());

        // The mark is scaled and turned about its own origin, so its place
        // stays.
        let turn = turn_placement_op(&font, "a", 0, 1.05, 175.0).unwrap();
        apply(&mut font, &turn).unwrap();
        let p = &placements(&font, "a").unwrap()[0];
        assert!(
            (p.x - 110.0).abs() < 1e-9 && (p.y - 595.0).abs() < 1e-9,
            "{p:?}"
        );
        assert!((p.scale - 2.1).abs() < 1e-6, "{p:?}");
        // 30 + 175 wraps into (-180, 180].
        assert!((p.rotate_deg + 155.0).abs() < 1e-6, "{p:?}");
        assert!(turn_placement_op(&font, "a", 0, 0.0, 0.0).is_err());
        assert!(turn_placement_op(&font, "a", 3, 1.0, 5.0).is_err());
    }

    #[test]
    fn a_mark_changed_once_redraws_every_glyph_that_places_it_and_undoes_as_one() {
        use crate::model::{Component, Font, Glyph, mark_glyph_name};
        use crate::ops::{Op, apply};
        let mut font = Font::new("T", "Regular", crate::model::Metrics::default());
        let mark = mark_glyph_name("drop");
        for name in [mark.as_str(), "a", "b"] {
            font.insert_glyph(Glyph::new(name, vec![], 500.0));
        }
        let drop = |r: f64| Shape::Drop {
            cx: 0.0,
            cy: 0.0,
            r,
            apex: 2.2,
            angle_deg: 0.0,
        };
        apply(
            &mut font,
            &Op::SetShapes {
                glyph: mark.clone(),
                shapes: vec![drop(40.0)],
            },
        )
        .unwrap();
        for (g, x) in [("a", 100.0), ("b", 300.0)] {
            apply(
                &mut font,
                &Op::SetComponents {
                    glyph: g.into(),
                    components: vec![Component::placed(mark.clone(), x, 600.0, 1.0, 0.0)],
                },
            )
            .unwrap();
        }
        let before = (
            font.glyphs["a"].outline.clone(),
            font.glyphs["b"].outline.clone(),
        );
        let (_, inverse) = apply(
            &mut font,
            &Op::SetShapes {
                glyph: mark.clone(),
                shapes: vec![drop(60.0)],
            },
        )
        .unwrap();
        assert_ne!(font.glyphs["a"].outline, before.0);
        assert_ne!(font.glyphs["b"].outline, before.1);
        // The apex of b's drop is 2.2 × 60 above its placement.
        let top = font.glyphs["b"].outline[0]
            .path
            .to_bezpath()
            .unwrap()
            .bounding_box()
            .y1;
        assert!((top - (600.0 + 132.0)).abs() < 1e-6, "{top}");
        apply(&mut font, &inverse).unwrap();
        assert_eq!(font.glyphs["a"].outline, before.0);
        assert_eq!(font.glyphs["b"].outline, before.1);
    }

    #[test]
    fn shapes_wind_the_way_the_expanders_own_outlines_do() {
        use crate::model::{Font, Glyph, Stroke, StrokeRole, SvgPath};
        let font = Font::new("T", "Regular", crate::model::Metrics::default());
        let mut g = Glyph::new("i", vec![], 500.0);
        g.strokes = vec![Stroke {
            flourish: None,
            id: "stem".into(),
            role: StrokeRole::Stem,
            skeleton: SvgPath::new("M 250 0 L 250 500"),
            start: None,
            end: None,
            width: Default::default(),
        }];
        g.shapes = vec![Shape::Circle {
            cx: 250.0,
            cy: 700.0,
            r: 50.0,
        }];
        let outline = crate::expand::expand_glyph(
            &g,
            &font.style,
            &font.metrics,
            &crate::expand::ExpandOptions::default(),
        )
        .unwrap();
        assert_eq!(outline.len(), 2, "the stem and the dot");
        let areas: Vec<f64> = outline
            .iter()
            .map(|c| c.path.to_bezpath().unwrap().area())
            .collect();
        assert!(areas[0].signum() == areas[1].signum(), "{areas:?}");
    }

    #[test]
    fn a_shape_that_cannot_be_drawn_is_refused_with_a_next_step() {
        let bad = Shape::Drop {
            cx: 0.0,
            cy: 0.0,
            r: 10.0,
            apex: 0.9,
            angle_deg: 0.0,
        };
        let e = validate_all(&[bad]).unwrap_err();
        assert!(e.message.contains("apex"), "{}", e.message);
        assert!(e.hint.is_some());
    }

    #[test]
    fn remove_placements_takes_a_combining_accent_out_as_well_as_a_placed_mark() {
        // Unit: the CLI's `glyph remove-mark` proves the round trip to disk.
        // This test fixes the two kinds of mark that the op must treat alike.
        use crate::model::{Anchor, Component, Font, Glyph, mark_glyph_name};
        use crate::ops::apply;

        let mut font = Font::new("T", "Regular", crate::model::Metrics::default());
        // A user mark (placed by `glyph place-mark`) and a combining accent
        // (a glyph that carries a `_top` anchor), both placed in `a`.
        let drop = mark_glyph_name("drop");
        for name in [drop.as_str(), "acutecomb", "a"] {
            font.insert_glyph(Glyph::new(name, vec![], 500.0));
        }
        font.glyph_mut("acutecomb").unwrap().anchors = vec![Anchor {
            name: "_top".into(),
            x: 0.0,
            y: 0.0,
        }];
        apply(
            &mut font,
            &Op::SetComponents {
                glyph: "a".into(),
                components: vec![
                    Component::placed(drop.clone(), 100.0, 600.0, 1.0, 0.0),
                    Component::placed("acutecomb", 250.0, 600.0, 1.0, 0.0),
                ],
            },
        )
        .unwrap();

        // Each is the mark of its own name, and a part is neither.
        assert_eq!(placements_of(&font, "a", "drop").unwrap().len(), 1);
        assert_eq!(placements_of(&font, "a", "acutecomb").unwrap().len(), 1);
        assert!(placements_of(&font, "a", "o").unwrap().is_empty());

        // Removing the accent by index leaves only the placed drop.
        let op = remove_placements_op(&font, "a", &[1]).unwrap();
        apply(&mut font, &op).unwrap();
        assert_eq!(
            font.glyph("a")
                .unwrap()
                .components
                .iter()
                .map(|c| c.base.as_str())
                .collect::<Vec<_>>(),
            vec![drop.as_str()]
        );
    }
}
