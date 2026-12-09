//! Turning a traced raster crop into the font's own contours.
//!
//! A tracer hands back rings in the crop's pixel space, y down, in whatever
//! winding and order it chooses. The page itself is often among them. This
//! module is the one place that decides what those rings mean: which are ink,
//! which are holes, and where the ink lands in the glyph's own coordinates.

use kurbo::{Affine, BezPath, PathEl};

use crate::expand::boolean::flatten_rings;
use crate::model::{Contour, SvgPath};

/// How finely a ring is flattened for the topology decisions. Finer than the
/// eye can see at sheet resolutions.
const FLATTEN_TOLERANCE: f64 = 0.5;

/// Where traced ink goes: font units per pixel, the advance it is centred in,
/// and the pixel row that becomes the baseline (the font's y = 0).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    /// Font units per pixel of the crop.
    pub scale: f64,
    /// The glyph's advance, which the ink is centred in.
    pub advance: f64,
    /// The crop row that lands on the baseline.
    pub baseline: f64,
}

/// Contours for one glyph from the ink rings of a traced crop.
///
/// `rings` are the ink's rings in the crop's own pixel space, y down, in any
/// winding and any order. Each ring is flipped into the font's y-up space,
/// scaled and centred in the advance, with its ink bottom on the baseline.
/// The nesting of the rings sets what is a hole. The outermost ring is ink, a
/// ring inside it is a hole, and a ring inside that is ink again. So a counter
/// survives whatever the tracer's winding, and rings that merely touch stay as
/// they are.
pub fn outline_from_rings(rings: &[BezPath], place: &Placement) -> Vec<Contour> {
    // Each traced ring, with the polygon that is used to decide what it means.
    // A tracer leaves slivers behind on a soft edge: rings with no extent at
    // all. A sliver is dropped, rather than allowed to throw the letter away.
    let mut pieces: Vec<(BezPath, Vec<[f64; 2]>)> = Vec::new();
    for ring in rings {
        for piece in subpaths(ring) {
            let mut flat = flatten_rings(&piece, FLATTEN_TOLERANCE);
            if let Some(poly) = flat.pop()
                && poly.len() >= 3
            {
                pieces.push((piece, poly));
            }
        }
    }
    if pieces.is_empty() {
        return Vec::new();
    }

    // Flip, scale, and set the ink on the baseline.
    let place_affine = Affine::translate((0.0, place.baseline * place.scale))
        * Affine::scale(place.scale)
        * Affine::FLIP_Y;
    let placed: Vec<BezPath> = pieces
        .iter()
        .map(|(piece, _)| place_affine * piece)
        .collect();

    // Centre the whole drawing in the advance.
    let ink = placed
        .iter()
        .flat_map(|path| flatten_rings(path, FLATTEN_TOLERANCE))
        .flatten()
        .fold(None::<(f64, f64)>, |acc, p| {
            Some(match acc {
                None => (p[0], p[0]),
                Some((lo, hi)) => (lo.min(p[0]), hi.max(p[0])),
            })
        });
    let dx = match ink {
        Some((lo, hi)) => place.advance / 2.0 - (lo + hi) / 2.0,
        None => 0.0,
    };
    let centre = Affine::translate((dx, 0.0));

    let mut out = Vec::with_capacity(placed.len());
    for (i, (_, poly)) in pieces.iter().enumerate() {
        // What a ring is depends on what holds it: the outermost is ink, a
        // ring inside it is a hole, a ring inside that is ink again.
        let depth = pieces
            .iter()
            .enumerate()
            .filter(|(j, (_, other))| *j != i && contains(other, poly[0]))
            .count();
        let ink = depth % 2 == 0;
        let path = centre * &placed[i];
        // The winding is read after the flip into font units, since the flip
        // sets which way round is which. This matches the font's own
        // convention: ink rings run one way and holes the other, whatever the
        // tracer chose.
        let placed_flat = flatten_rings(&path, FLATTEN_TOLERANCE);
        let area = placed_flat.first().map_or(0.0, |r| signed_area(r));
        let path = if (area > 0.0) == ink {
            path
        } else {
            path.reverse_subpaths()
        };
        out.push(Contour {
            path: SvgPath::from_bezpath(&path),
        });
    }
    out
}

/// The closed subpaths of a path, each as its own path.
fn subpaths(path: &BezPath) -> Vec<BezPath> {
    let mut out: Vec<BezPath> = Vec::new();
    for el in path.elements() {
        match el {
            PathEl::MoveTo(p) => out.push([PathEl::MoveTo(*p)].into_iter().collect()),
            other => {
                if let Some(current) = out.last_mut() {
                    current.push(*other);
                }
            }
        }
    }
    out.retain(|p| p.elements().len() >= 3);
    out
}

/// Twice the signed area of a ring, by the shoelace formula: positive one way
/// round, negative the other.
fn signed_area(poly: &[[f64; 2]]) -> f64 {
    let mut area = 0.0;
    for i in 0..poly.len() {
        let p = poly[i];
        let q = poly[(i + 1) % poly.len()];
        area += p[0] * q[1] - q[0] * p[1];
    }
    area / 2.0
}

/// Whether a point lies inside a ring, by casting a ray and counting the
/// edges it crosses.
fn contains(poly: &[[f64; 2]], point: [f64; 2]) -> bool {
    let mut inside = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let (xi, yi) = (poly[i][0], poly[i][1]);
        let (xj, yj) = (poly[j][0], poly[j][1]);
        if (yi > point[1]) != (yj > point[1])
            && point[0] < (xj - xi) * (point[1] - yi) / (yj - yi) + xi
        {
            inside = !inside;
        }
        j = i;
    }
    inside
}

// Why not the CLI or the UI: these tests hand the module rings in any winding and order, as a
// tracer may. No picture given to a command makes each of these cases on cue.
#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use super::*;

    fn square(x0: f64, y0: f64, x1: f64, y1: f64) -> BezPath {
        let mut p = BezPath::new();
        p.move_to((x0, y0));
        p.line_to((x1, y0));
        p.line_to((x1, y1));
        p.line_to((x0, y1));
        p.close_path();
        p
    }

    /// The rings of a contour set, flattened, for measuring tests.
    fn rings_of(contours: &[Contour]) -> Vec<Vec<[f64; 2]>> {
        contours
            .iter()
            .flat_map(|c| flatten_rings(&c.path.to_bezpath().unwrap(), 0.5))
            .collect()
    }

    fn bbox(rings: &[Vec<[f64; 2]>]) -> (f64, f64, f64, f64) {
        rings.iter().flatten().fold(
            (f64::MAX, f64::MAX, f64::MIN, f64::MIN),
            |(x0, y0, x1, y1), p| (x0.min(p[0]), y0.min(p[1]), x1.max(p[0]), y1.max(p[1])),
        )
    }

    #[test]
    fn a_traced_square_lands_centred_with_its_bottom_on_the_baseline() {
        let place = Placement {
            scale: 10.0,
            advance: 200.0,
            baseline: 10.0,
        };
        let out = outline_from_rings(&[square(0.0, 0.0, 10.0, 10.0)], &place);
        assert_eq!(out.len(), 1);
        let (x0, y0, x1, y1) = bbox(&rings_of(&out));
        // Ten pixels at ten units a pixel, sitting on the baseline.
        assert!((y0 - 0.0).abs() < 1e-6, "bottom is on the baseline");
        assert!((y1 - 100.0).abs() < 1e-6, "and it is a hundred units tall");
        // Centred in a two-hundred unit advance: fifty units each side.
        assert!((x0 - 50.0).abs() < 1e-6, "centred: {x0}");
        assert!((x1 - 150.0).abs() < 1e-6, "centred: {x1}");
    }

    #[test]
    fn a_ring_inside_a_ring_becomes_a_counter() {
        let place = Placement {
            scale: 1.0,
            advance: 40.0,
            baseline: 20.0,
        };
        let out = outline_from_rings(
            &[square(0.0, 0.0, 20.0, 20.0), square(5.0, 5.0, 15.0, 15.0)],
            &place,
        );
        assert_eq!(out.len(), 2);
        let areas: Vec<f64> = rings_of(&out).iter().map(|r| signed_area(r)).collect();
        assert!(
            areas[0] > 0.0 && areas[1] < 0.0,
            "outer ink, inner hole: {areas:?}"
        );
    }

    #[test]
    fn a_ring_wound_the_other_way_is_turned_back() {
        let place = Placement {
            scale: 1.0,
            advance: 20.0,
            baseline: 0.0,
        };
        let backwards = square(0.0, 0.0, 10.0, 10.0).reverse_subpaths();
        let out = outline_from_rings(&[backwards], &place);
        let area = signed_area(&rings_of(&out)[0]);
        // In the crop's y-down space, a square drawn clockwise turns
        // counter-clockwise once it is in font units. Either way, the outer
        // ring must end up in the font's own winding.
        assert!(area > 0.0, "outer ring kept positive: {area}");
    }

    #[test]
    fn a_sliver_on_a_soft_edge_does_not_throw_the_letter_away() {
        let place = Placement {
            scale: 1.0,
            advance: 40.0,
            baseline: 20.0,
        };
        // A ring with no extent, as a tracer leaves behind along a blurred
        // edge next to a real letter.
        let sliver: BezPath = [
            PathEl::MoveTo((3.0, 3.0).into()),
            PathEl::LineTo((3.5, 3.5).into()),
            PathEl::ClosePath,
        ]
        .into_iter()
        .collect();
        let out = outline_from_rings(&[square(0.0, 0.0, 20.0, 20.0), sliver], &place);
        assert_eq!(out.len(), 1, "the letter is still there");
        let (x0, y0, x1, y1) = bbox(&rings_of(&out));
        assert!((x1 - x0 - 20.0).abs() < 1e-6 && (y1 - y0 - 20.0).abs() < 1e-6);
    }

    #[test]
    fn two_letters_are_two_ink_rings_centred_together() {
        let place = Placement {
            scale: 1.0,
            advance: 100.0,
            baseline: 10.0,
        };
        let out = outline_from_rings(
            &[square(0.0, 0.0, 10.0, 10.0), square(40.0, 0.0, 50.0, 10.0)],
            &place,
        );
        assert_eq!(out.len(), 2);
        let areas: Vec<f64> = rings_of(&out).iter().map(|r| signed_area(r)).collect();
        assert!(areas.iter().all(|a| *a > 0.0), "both are ink: {areas:?}");
        let (x0, _, x1, _) = bbox(&rings_of(&out));
        // The ink spans x 0..50, so centring it in a hundred leaves 25
        // units of white on each side.
        assert!((x0 - 25.0).abs() < 1e-6, "the pair is centred: {x0}");
        assert!((x1 - 75.0).abs() < 1e-6, "the pair is centred: {x1}");
    }
}
