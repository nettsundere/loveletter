//! `glyph transform`: a glyph's drawing scaled across and up, with both of
//! its sidebearings kept.
//!
//! The scale applies to what the glyph is drawn from: the skeleton of its
//! strokes, the places of its shapes, its parts and its anchors. A mark that
//! the glyph places (a dot, an accent) moves with the drawing and keeps its
//! size, as the pen keeps its width. A baked glyph has no skeleton, so its
//! outline is scaled.
//!
//! loveletter then draws the glyph again and slides it, so that its left
//! sidebearing is what it was. The advance changes by as much as the width
//! of the ink, so the right sidebearing is what it was too. In a monospace
//! font the advance is the cell, so the ink keeps its centre instead.
//!
//! In an italic, the scale applies to the glyph as it stands upright (see
//! [`crate::model::Font::upright`]). A narrower letter therefore still leans
//! at the font's angle.

use kurbo::{Affine, Point, Rect};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::model::{Font, Glyph, SvgPath, validate_advance};
use crate::stored_outline::{grid_path, on_grid};
use crate::{Error, ErrorCode, Result};

/// The point that a glyph is scaled about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TransformOrigin {
    /// The left edge of the ink, on the baseline. A letter scaled up keeps
    /// standing on the line.
    #[default]
    Left,
    /// The middle of the ink. A sign scaled up stays centred on its line.
    Centre,
}

/// The smallest and the largest scale that a transform takes.
pub const SCALES: (f64, f64) = (0.1, 10.0);

/// Refuse a scale that is not a number between [`SCALES`]. `field` names
/// the scale as the op does (`scale_x`), and `axis` says it in words
/// (`across`).
pub fn validate_scale(field: &str, axis: &str, scale: f64) -> Result<()> {
    if scale.is_finite() && (SCALES.0..=SCALES.1).contains(&scale) {
        return Ok(());
    }
    Err(Error::new(
        ErrorCode::Validation,
        format!(
            "the scale {axis} must be a factor between {} and {}",
            SCALES.0, SCALES.1
        ),
    )
    .with_detail(field, scale)
    .with_hint("Give a factor: 0.9 makes the glyph a tenth narrower, 1.1 a tenth wider."))
}

/// Scale the glyph `name` of `font` by `scale_x` across and `scale_y` up,
/// about `about`, and keep its sidebearings (see the module). On an error
/// the glyph may be half changed: the caller puts it back.
pub(crate) fn transform(
    font: &mut Font,
    name: &str,
    scale_x: f64,
    scale_y: f64,
    about: TransformOrigin,
) -> Result<()> {
    validate_scale("scale_x", "across", scale_x)?;
    validate_scale("scale_y", "up", scale_y)?;
    let glyph = font.glyph(name)?;
    if glyph.structure.is_some() && !glyph.baked {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("`{name}` is composed from its structure, so its layout places its parts"),
        )
        .with_detail("glyph", name)
        .with_hint(format!(
            "Scale one of its parts instead (`glyph show {name}` lists them): the characters \
             built on the part follow it. To scale this character alone, bake it first \
             (`glyph bake {name}`): its outline is then scaled, and it no longer follows its parts."
        )));
    }
    let no_ink = || {
        Error::new(
            ErrorCode::Validation,
            format!("`{name}` has no ink to scale"),
        )
        .with_detail("glyph", name)
        .with_hint("Draw the glyph first (`glyph set-skeleton`, `glyph derive`).")
    };
    let (left, right) = glyph.sidebearings()?.ok_or_else(no_ink)?;
    let width = glyph.advance - left - right;
    let upright = font.upright_glyph(glyph);
    let bounds = ink_bounds(&upright)?.ok_or_else(no_ink)?;
    let origin = match about {
        TransformOrigin::Left => Point::new(bounds.x0, 0.0),
        TransformOrigin::Centre => bounds.center(),
    };
    let to_origin = origin.to_vec2();
    // The scale in the frame where the glyph stands upright, and the same
    // scale in the frame where it leans.
    let scale = Affine::translate(to_origin)
        * Affine::scale_non_uniform(scale_x, scale_y)
        * Affine::translate(-to_origin);
    let lean = font.metrics.slant_of(glyph);
    let leaning = lean * scale * lean.inverse();
    // Each part's frame: a part placed on the upright glyph, or a mark seated
    // on the leaning one (see `parts::placed_as_drawn`). A mark keeps its
    // size and moves with the point that it is placed at.
    let parts: Vec<(Affine, Option<Point>)> = glyph
        .components
        .iter()
        .map(|c| {
            let frame = if crate::parts::placed_as_drawn(font, c) {
                scale
            } else {
                leaning
            };
            let placed_at = crate::parts::is_mark(font, &c.base).then(|| {
                let seat = font
                    .glyphs
                    .get(&c.base)
                    .and_then(|mark| mark.mark_anchors().next())
                    .map_or(Point::ORIGIN, |(_, a)| Point::new(a.x, a.y));
                c.affine() * seat
            });
            (frame, placed_at)
        })
        .collect();
    let monospace = font.monospace.is_some();
    let mut g = glyph.clone();
    for s in &mut g.strokes {
        s.skeleton = SvgPath::from_bezpath(&grid_path(&(scale * s.skeleton.to_bezpath()?)));
        // The skeleton that a flourish keeps for taking it off scales too.
        if let Some(plain) = s.flourish.as_mut().and_then(|f| f.plain.as_mut()) {
            *plain = SvgPath::from_bezpath(&grid_path(&(scale * plain.to_bezpath()?)));
        }
    }
    for shape in &mut g.shapes {
        let (x, y) = shape.centre();
        let to = scale * Point::new(x, y);
        shape.shift_x(to.x - x);
        shape.shift_y(to.y - y);
    }
    for (c, (frame, placed_at)) in g.components.iter_mut().zip(parts) {
        let placed = match placed_at {
            Some(at) => Affine::translate((frame * at) - at) * c.affine(),
            None => frame * c.affine(),
        };
        let mut coeffs = placed.as_coeffs();
        coeffs[4] = on_grid(coeffs[4]);
        coeffs[5] = on_grid(coeffs[5]);
        c.transform = coeffs;
    }
    // A mark's own `_` anchor is where it is seated, which stands upright
    // with its drawing; every other anchor leans with the outline.
    for a in &mut g.anchors {
        let frame = if a.name.starts_with('_') {
            scale
        } else {
            leaning
        };
        let to = frame * Point::new(a.x, a.y);
        (a.x, a.y) = (on_grid(to.x), on_grid(to.y));
    }
    if g.baked {
        for contour in &mut g.outline {
            contour.path =
                SvgPath::from_bezpath(&grid_path(&(leaning * contour.path.to_bezpath()?)));
        }
    }
    crate::ops::mark_designed(&mut g);
    let baked = g.baked;
    font.insert_glyph(g);
    if !baked {
        crate::ops::reexpand(font, name)?;
    }
    let g = font.glyph_mut(name)?;
    let (new_left, new_right) = g.sidebearings()?.ok_or_else(no_ink)?;
    let new_width = g.advance - new_left - new_right;
    let (shift, advance) = if monospace {
        let centre = left + width / 2.0;
        (centre - (new_left + new_width / 2.0), g.advance)
    } else {
        (left - new_left, on_grid(left + new_width + right))
    };
    validate_advance(advance)?;
    g.shift_x(shift)?;
    g.advance = advance;
    Ok(())
}

/// The box of the glyph's ink, from its outline.
fn ink_bounds(glyph: &Glyph) -> Result<Option<Rect>> {
    let mut all = kurbo::BezPath::new();
    for c in &glyph.outline {
        all.extend(c.path.to_bezpath()?);
    }
    if all.elements().is_empty() {
        return Ok(None);
    }
    Ok(Some(kurbo::Shape::bounding_box(&all)))
}

/// What a transform moved the glyph by, for a reply: its advance and the
/// width of its ink before and after, and the sidebearings that it kept.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Transformed {
    pub advance_before: f64,
    pub advance: f64,
    pub ink_width_before: f64,
    pub ink_width: f64,
    /// The left and right sidebearings after the transform.
    pub sidebearings: [f64; 2],
}

impl Transformed {
    /// The glyph `before` and `after` the transform, measured. `None` when
    /// either has no ink.
    pub fn between(before: &Glyph, after: &Glyph) -> Result<Option<Transformed>> {
        let (Some((l0, r0)), Some((l1, r1))) = (before.sidebearings()?, after.sidebearings()?)
        else {
            return Ok(None);
        };
        Ok(Some(Transformed {
            advance_before: before.advance,
            advance: after.advance,
            ink_width_before: round(before.advance - l0 - r0),
            ink_width: round(after.advance - l1 - r1),
            sidebearings: [round(l1), round(r1)],
        }))
    }
}

fn round(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}
