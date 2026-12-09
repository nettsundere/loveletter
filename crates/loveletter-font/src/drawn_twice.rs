//! A glyph drawn twice: its own strokes and one of its parts draw the same
//! thing. Strokes and parts may both draw a glyph (`ł` is the part `l` and a
//! stroke of its own), which lets a fixer swap one for the other. But when
//! two fixes each add one, the glyph keeps both and comes out heavier, as
//! a blob: in Sea of Love, 矞 kept both after two fixes in one round, and its
//! 19 users were blobs until the parts were cleared. A part counts as drawn
//! twice when the glyph's own strokes cover most of its ink.

use kurbo::{Affine, BezPath, Rect, Shape};

use crate::expand::ExpandOptions;
use crate::{Font, Glyph, Result};

/// The share of a part's ink that the glyph's strokes must cover for the
/// part to count as drawn twice. The slash of `ł` covers about a tenth of
/// its `l`; a stroke drawn over the same letter covers nearly all of it.
pub const COVERED: f64 = 0.6;

/// The grid that the ink is compared on, cells per side of the part's box.
const CELLS: usize = 40;

/// A part of `glyph` that its own strokes draw again, with the share of the
/// part's ink that they cover.
#[derive(Debug, Clone, PartialEq)]
pub struct DrawnTwice {
    pub part: String,
    pub covered: f64,
}

/// The parts of `glyph` that its own strokes draw again, in the order of its
/// parts. Empty when it has no strokes or no parts.
pub fn parts_drawn_twice(font: &Font, glyph: &Glyph) -> Result<Vec<DrawnTwice>> {
    if glyph.strokes.is_empty() || glyph.components.is_empty() {
        return Ok(Vec::new());
    }
    let own = Glyph {
        components: Vec::new(),
        ..glyph.clone()
    };
    let strokes = crate::expand::expand_glyph(
        &own,
        font.style_of(glyph),
        &font.metrics,
        &ExpandOptions::default(),
    )?;
    let strokes = path_of(strokes.iter().map(|c| &c.path))?;
    let mut found = Vec::new();
    for component in &glyph.components {
        let Some(base) = font.glyphs.get(&component.base) else {
            continue;
        };
        if base.outline.is_empty() {
            continue;
        }
        let mut part = path_of(base.outline.iter().map(|c| &c.path))?;
        part.apply_affine(Affine::new(component.transform));
        let covered = covered_share(&part, &strokes);
        if covered >= COVERED && !found.iter().any(|d: &DrawnTwice| d.part == component.base) {
            found.push(DrawnTwice {
                part: component.base.clone(),
                covered,
            });
        }
    }
    Ok(found)
}

/// One path of every contour, so that holes stay holes (the nonzero rule).
fn path_of<'a>(contours: impl Iterator<Item = &'a crate::model::SvgPath>) -> Result<BezPath> {
    let mut path = BezPath::new();
    for contour in contours {
        path.extend(contour.to_bezpath()?);
    }
    Ok(path)
}

/// The share of `part`'s ink that `over` also inks, read at the centres of
/// a grid over the part's box. 0 for a part with too little ink to read.
fn covered_share(part: &BezPath, over: &BezPath) -> f64 {
    let bounds: Rect = part.bounding_box();
    if bounds.width() <= 0.0 || bounds.height() <= 0.0 {
        return 0.0;
    }
    let (mut inked, mut both) = (0usize, 0usize);
    for row in 0..CELLS {
        for column in 0..CELLS {
            let point = kurbo::Point::new(
                bounds.x0 + (column as f64 + 0.5) * bounds.width() / CELLS as f64,
                bounds.y0 + (row as f64 + 0.5) * bounds.height() / CELLS as f64,
            );
            if part.contains(point) {
                inked += 1;
                if over.contains(point) {
                    both += 1;
                }
            }
        }
    }
    if inked < 8 {
        return 0.0;
    }
    both as f64 / inked as f64
}
