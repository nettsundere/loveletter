//! New metric lines, with the glyphs moved onto them.
//!
//! Changing the x-height alone only moves the guides. `remap_op` also moves
//! every drawing with the lines, zone by zone (see `zones`):
//!
//! - a lowercase letter's top lands on the new x-height;
//! - a capital's top lands on the new cap height;
//! - each part of a ligature lands on its own lines.
//!
//! Skeletons, baked outlines, anchors, standalone shapes and component
//! offsets all move. Status and pens do not. The change is one op, so one
//! undo takes the lines and the glyphs back together.
//!
//! Placeholders stay where they are. A placeholder never changes, because it
//! is the template's reference drawing, not the font's glyph. Once a glyph is
//! derived or drawn, it belongs to the font and moves with the lines like any
//! other.

use kurbo::Point;

use crate::model::{
    Anchor, Contour, Font, Glyph, GlyphStatus, Metrics, Shape, SvgPath, mark_of_glyph,
};
use crate::ops::Op;
use crate::zones::{GlyphZones, map_path};
use crate::{Error, ErrorCode, Result};

/// Set `metrics` and move every glyph onto the new lines, as one change.
pub fn remap_op(font: &Font, metrics: &Metrics) -> Result<Op> {
    metrics.validate()?;
    let from = &font.metrics;
    if (from.x_height - metrics.x_height).abs() < 1e-9
        && (from.cap_height - metrics.cap_height).abs() < 1e-9
        && (from.ascender - metrics.ascender).abs() < 1e-9
        && (from.descender - metrics.descender).abs() < 1e-9
    {
        return Err(Error::new(
            ErrorCode::Validation,
            "the lines are where they were, so there is nothing to move",
        )
        .with_hint("Pass a new --x-height, --cap-height, --ascender or --descender."));
    }
    let mut ops = vec![Op::SetMetrics {
        metrics: metrics.clone(),
    }];
    // Marks are left alone: a mark is drawn around its own origin, and a
    // component places it. That component's offset moves with the glyph that
    // places the mark. Placeholders are left alone too, because a placeholder
    // never changes.
    for glyph in font
        .ordered_glyphs()
        .filter(|g| mark_of_glyph(&g.name).is_none())
        .filter(|g| g.status != GlyphStatus::Placeholder)
    {
        let moved = remap_glyph(font, glyph, from, metrics)?;
        if &moved != glyph {
            ops.push(Op::RestoreGlyph { glyph: moved });
        }
    }
    Ok(Op::Batch {
        label: Some(format!("move {} glyphs to the new lines", ops.len() - 1)),
        ops,
    })
}

/// One glyph moved from `from` lines onto `to` lines.
pub fn remap_glyph(font: &Font, glyph: &Glyph, from: &Metrics, to: &Metrics) -> Result<Glyph> {
    let zones = GlyphZones::of(font, glyph, from, to);
    let map = |p: Point| zones.map(p);
    let mut out = glyph.clone();
    for stroke in &mut out.strokes {
        stroke.skeleton = SvgPath::from_bezpath(&map_path(&stroke.skeleton.to_bezpath()?, map));
    }
    if glyph.baked {
        out.outline = glyph
            .outline
            .iter()
            .map(|c| {
                Ok(Contour {
                    path: SvgPath::from_bezpath(&map_path(&c.path.to_bezpath()?, map)),
                })
            })
            .collect::<Result<_>>()?;
    } else if !glyph.strokes.is_empty() || !glyph.components.is_empty() || !glyph.shapes.is_empty()
    {
        // The outline is cleared here. It is drawn again from the moved
        // strokes once the change has been applied.
        out.outline = Vec::new();
    }
    out.anchors = glyph
        .anchors
        .iter()
        .map(|a| {
            let p = map(Point::new(a.x, a.y));
            Anchor {
                name: a.name.clone(),
                x: p.x,
                y: p.y,
            }
        })
        .collect();
    for shape in &mut out.shapes {
        move_centre(shape, map);
    }
    for component in &mut out.components {
        let t = &mut component.transform;
        let p = map(Point::new(t[4], t[5]));
        t[5] = p.y;
    }
    Ok(out)
}

fn move_centre(shape: &mut Shape, map: impl Fn(Point) -> Point) {
    match shape {
        Shape::Circle { cx, cy, .. }
        | Shape::Ellipse { cx, cy, .. }
        | Shape::Arc { cx, cy, .. }
        | Shape::Drop { cx, cy, .. }
        | Shape::Flame { cx, cy, .. }
        | Shape::Rectangle { cx, cy, .. } => {
            let p = map(Point::new(*cx, *cy));
            *cy = p.y;
        }
        Shape::Polygon { points } => {
            for point in points {
                point[1] = map(Point::new(point[0], point[1])).y;
            }
        }
    }
}
