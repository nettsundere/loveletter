//! Grow or shrink a drawn outline by a distance, the way ink spreads. Every
//! edge moves out along its normal (in for a negative distance), and a
//! corner stays a corner. A counter closes in as the strokes around it
//! thicken. A counter that closes up altogether disappears instead of
//! turning inside out.
//!
//! kurbo has no offset of a filled shape, but the polygon engine that the
//! union already uses has one. The outline is flattened to rings and
//! resolved with the non-zero rule, so overlapping contours and stray
//! directions count as the ink that the font shows. The rings are then
//! offset with mitred corners and fitted back to cubics with the same
//! accuracy as an expanded stroke.

use i_overlay::core::fill_rule::FillRule;
use i_overlay::float::simplify::SimplifyShape;
use i_overlay::mesh::float::outline::offset::OutlineOffset;
use i_overlay::mesh::float::style::{LineJoin, OutlineStyle};
use kurbo::BezPath;

use crate::Result;
use crate::expand::ExpandOptions;
use crate::expand::boolean::{Polygon, flatten_rings, refit};
use crate::model::{Contour, SvgPath};

/// The sharpest corner that stays sharp, in radians between its two edges.
/// A spike thinner than this is cut flat, the way a punch would leave it,
/// instead of reaching out several times the distance.
const SHARPEST_MITRE: f64 = 0.25;

/// `outline` with every edge moved `distance` font units outward (inward
/// when negative). An empty outline, or one that a negative distance
/// removes entirely, gives no contours.
pub fn offset_outline(outline: &[Contour], distance: f64) -> Result<Vec<Contour>> {
    let opts = ExpandOptions::default();
    let mut path = BezPath::new();
    for contour in outline {
        path.extend(contour.path.to_bezpath()?);
    }
    let rings = flatten_rings(&path, opts.flatten_tolerance);
    if rings.is_empty() {
        return Ok(Vec::new());
    }
    let shapes: Vec<Polygon> = rings.simplify_shape(FillRule::NonZero);
    let grown: Vec<Polygon> = if distance == 0.0 {
        shapes
    } else {
        let style = OutlineStyle::new(distance).line_join(LineJoin::Miter(SHARPEST_MITRE));
        shapes.outline(&style)
    };
    Ok(grown
        .iter()
        .flat_map(|polygon| refit(polygon, opts.refit_accuracy, None))
        .map(|path| Contour {
            path: SvgPath::from_bezpath(&path),
        })
        .filter(|c| !c.path.is_empty())
        .collect())
}

// Why not the CLI or the UI: the CLI shows the offset only in whole glyphs drawn at another
// weight, where a wrong area or a counter turned inside out looks like a change of design.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use kurbo::Shape;

    fn contour(path: BezPath) -> Contour {
        Contour {
            path: SvgPath::from_bezpath(&path),
        }
    }

    fn area(contours: &[Contour]) -> f64 {
        contours
            .iter()
            .map(|c| c.path.to_bezpath().map(|p| p.area()).unwrap_or(0.0))
            .sum::<f64>()
            .abs()
    }

    fn square(x: f64, y: f64, s: f64) -> BezPath {
        kurbo::Rect::new(x, y, x + s, y + s).to_path(0.01)
    }

    #[test]
    fn a_square_grows_by_the_distance_on_every_side_and_keeps_its_corners() {
        let grown = offset_outline(&[contour(square(0.0, 0.0, 100.0))], 10.0).unwrap();
        assert_eq!(grown.len(), 1);
        let bbox = grown[0].path.to_bezpath().unwrap().bounding_box();
        assert!(
            (bbox.x0 + 10.0).abs() < 0.5 && (bbox.y1 - 110.0).abs() < 0.5,
            "{bbox:?}"
        );
        assert!(
            (area(&grown) - 120.0 * 120.0).abs() < 30.0,
            "{}",
            area(&grown)
        );
    }

    #[test]
    fn a_negative_distance_shrinks_and_a_counter_widens() {
        let mut ring = square(0.0, 0.0, 300.0);
        // A hole drawn the other way round, as a font draws a counter.
        let hole = kurbo::Rect::new(100.0, 100.0, 200.0, 200.0).to_path(0.01);
        ring.extend(reverse(&hole));
        let thinner = offset_outline(&[contour(ring)], -10.0).unwrap();
        let expected = 280.0 * 280.0 - 120.0 * 120.0;
        assert!(
            (area(&thinner) - expected).abs() < 60.0,
            "{}",
            area(&thinner)
        );
    }

    #[test]
    fn a_counter_that_closes_up_is_gone_rather_than_inside_out() {
        let mut ring = square(0.0, 0.0, 300.0);
        let hole = kurbo::Rect::new(140.0, 100.0, 160.0, 200.0).to_path(0.01);
        ring.extend(reverse(&hole));
        let grown = offset_outline(&[contour(ring)], 15.0).unwrap();
        assert_eq!(grown.len(), 1, "the 20-unit counter is filled");
        assert!(
            (area(&grown) - 330.0 * 330.0).abs() < 60.0,
            "{}",
            area(&grown)
        );
    }

    fn reverse(path: &BezPath) -> BezPath {
        let pts: Vec<kurbo::Point> = path
            .elements()
            .iter()
            .filter_map(|el| match el {
                kurbo::PathEl::MoveTo(p) | kurbo::PathEl::LineTo(p) => Some(*p),
                _ => None,
            })
            .collect();
        let mut out = BezPath::new();
        for (i, p) in pts.iter().rev().enumerate() {
            if i == 0 {
                out.move_to(*p);
            } else {
                out.line_to(*p);
            }
        }
        out.close_path();
        out
    }
}
