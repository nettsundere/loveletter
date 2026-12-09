//! Conversion between SVG path strings (our model) and UFO point lists
//! (norad). The rules of the point form are in the font crate
//! ([`loveletter_font::stored_outline`]). There the session puts an outline
//! into that form before saving it. This module only moves the points into
//! and out of norad's type.

use loveletter_font::stored_outline::{PointKind, StoredPoint, from_points, to_points};
use loveletter_font::{Contour, Result};
use norad::{ContourPoint, PointType};

/// Convert one of our contours to UFO contours, one per subpath. Closed
/// subpaths drop the explicit move point, as UFO requires; open ones keep it.
pub fn svg_to_contours(contour: &Contour) -> Result<Vec<norad::Contour>> {
    Ok(to_points(contour)?
        .into_iter()
        .map(|points| norad::Contour::new(points.iter().map(to_norad).collect(), None))
        .collect())
}

/// Convert a UFO contour back to an SVG path string.
pub fn contour_to_svg(contour: &norad::Contour) -> Result<Contour> {
    let points: Vec<StoredPoint> = contour.points.iter().map(from_norad).collect();
    from_points(&points)
}

fn to_norad(p: &StoredPoint) -> ContourPoint {
    let typ = match p.kind {
        PointKind::Move => PointType::Move,
        PointKind::Line => PointType::Line,
        PointKind::OffCurve => PointType::OffCurve,
        PointKind::Curve => PointType::Curve,
        PointKind::QCurve => PointType::QCurve,
    };
    ContourPoint::new(p.x, p.y, typ, false, None, None)
}

fn from_norad(c: &ContourPoint) -> StoredPoint {
    let kind = match c.typ {
        PointType::Move => PointKind::Move,
        PointType::Line => PointKind::Line,
        PointType::OffCurve => PointKind::OffCurve,
        PointType::Curve => PointKind::Curve,
        PointType::QCurve => PointKind::QCurve,
    };
    StoredPoint {
        x: c.x,
        y: c.y,
        kind,
    }
}
