//! The reduced form of a part for the left of a character. loveletter makes it from
//! the part's own drawing, the way a Han face draws one (土 → the 土 of 地, 木 → the 木 of
//! 林). The changes are these:
//! - the part is narrowed to a column about the middle of its em, at the full
//!   height of the face;
//! - its bottom bar becomes a rising tick (提);
//! - its right-falling stroke (捺) is shortened to a dot (点), because a
//!   neighbour on the right leaves no room for it.
//!
//! Composition uses the form that a glyph named for the slot offers (`uni866B.left`),
//! so every character with the part on its left is drawn with that form. The form
//! replaces a squeezed whole part (虫 at a third of its width, with crowded strokes).
//!
//! The wide form of a part serves the top and the bottom of a stacked
//! character (大 in 奈, 目 in 督). It is the part's own drawing set
//! across the full width of the face, in a band as tall as its bars need. A
//! whole part squeezed into such a slot is capped at twice as wide as tall,
//! so it shrinks sideways and the character comes out narrow; the form keeps
//! its width.

use kurbo::{BezPath, PathEl, Point};

use crate::model::{Font, Glyph, GlyphStatus, Stroke, StrokeRole, SvgPath};
use crate::{Error, ErrorCode, Result};

/// How wide a left form is drawn, per 1000 units of em. The part gets a column
/// for its first stem. It gets one stem and its white for each further stem that
/// a line across the part crosses (弓 one, 言 two, 魚 four, 馬 five). So a dense
/// part keeps the white between its stems, and a sparse one narrows like 土 of 地.
const LEFT_COLUMN: f64 = 170.0;
const LEFT_PER_STEM: f64 = 45.0;
/// The smallest and largest fraction of its own width that a left form keeps.
const LEFT_SHARE: (f64, f64) = (0.3, 0.6);
/// The bottom and top of the face that a form fills, in the template's em.
const FACE_BOTTOM: f64 = -55.0;
const FACE_TOP: f64 = 815.0;
/// How tall a wide form is drawn, per 1000 units of em: a band for its first
/// bar, and one bar and its white for each further bar that a line down the
/// part crosses (大 one, 目 four). So a dense part keeps the white between its
/// bars, and a sparse one flattens.
const WIDE_BAND: f64 = 170.0;
const WIDE_PER_BAR: f64 = 45.0;
/// The smallest and largest fraction of its own height that a wide form keeps.
const WIDE_SHARE: (f64, f64) = (0.3, 0.6);
/// The left and right of the face that a wide form fills, in the template's em.
const FACE_LEFT: f64 = 70.0;
const FACE_RIGHT: f64 = 930.0;
/// A bar counts as the part's bottom bar when it lies this low in the part
/// (as a fraction of its height) and reaches this far across it (as a fraction of its width).
const BOTTOM_SHARE: f64 = 0.2;
const BAR_SHARE: f64 = 0.45;

/// The left form of `base`, named `<base>.left`. Its strokes are narrowed and
/// turned the way a Han face turns them. A glyph drawn only by parts or
/// outlines is refused, because it has no strokes to turn.
pub fn left_form(font: &Font, base: &str) -> Result<Glyph> {
    let glyph = font.glyph(base)?;
    let drawing = crate::parts::Drawing::of(font, glyph);
    if drawing.strokes.is_empty() {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("`{base}` has no strokes to make a form from"),
        )
        .with_hint("Draw it with strokes (glyph set-skeleton), or draw its form by hand."));
    }
    let em = crate::han_structure::em_width(font, Some(glyph));
    let scale = f64::from(font.metrics.upm) / 1000.0;
    let paths: Vec<BezPath> = drawing
        .strokes
        .iter()
        .map(|s| s.skeleton.to_bezpath())
        .collect::<Result<_>>()?;
    let bounds = paths
        .iter()
        .map(kurbo::Shape::bounding_box)
        .reduce(|a, b| a.union(b))
        .unwrap_or_default();
    let (x0, x1) = (bounds.x0, bounds.x1);
    let (y0, y1) = (bounds.y0, bounds.y1);
    let (bottom, top) = (FACE_BOTTOM * scale, FACE_TOP * scale);
    let (_, stems) = crate::han_structure::stroke_density(&paths, bounds, font.style.pen.width);
    let wanted = (LEFT_COLUMN + LEFT_PER_STEM * stems as f64) * scale;
    let width = (wanted / (x1 - x0).max(1.0)).clamp(LEFT_SHARE.0, LEFT_SHARE.1);
    let centre = em / 2.0;
    let map = |p: Point| {
        let x = centre + (p.x - (x0 + x1) / 2.0) * width;
        let y = if y1 > y0 {
            bottom + (p.y - y0) / (y1 - y0) * (top - bottom)
        } else {
            p.y
        };
        Point::new(x, y)
    };
    // The bottom bar: the lowest level stroke that reaches across the part.
    let bar = drawing
        .strokes
        .iter()
        .zip(&paths)
        .enumerate()
        .filter(|(_, (s, p))| {
            let b = kurbo::Shape::bounding_box(*p);
            matches!(
                s.role,
                StrokeRole::Heng | StrokeRole::Arm | StrokeRole::Crossbar
            ) && b.height() < (y1 - y0) * 0.05
                && b.y0 <= y0 + (y1 - y0) * BOTTOM_SHARE
                && b.width() >= (x1 - x0) * BAR_SHARE
        })
        .min_by(|a, b| {
            kurbo::Shape::bounding_box(a.1.1)
                .y0
                .total_cmp(&kurbo::Shape::bounding_box(b.1.1).y0)
        })
        .map(|(i, _)| i)
        .filter(|&i| !closes_a_box(&paths, i, font.style.pen.width));
    let reach = 100.0 * scale;
    let strokes: Vec<Stroke> = drawing
        .strokes
        .iter()
        .zip(&paths)
        .enumerate()
        .map(|(i, (stroke, path))| {
            let narrowed = crate::zones::map_path(path, map);
            let (role, skeleton) = if Some(i) == bar {
                // The bar rises to the right, from under the stem.
                let y = map(Point::new(0.0, kurbo::Shape::bounding_box(path).y0)).y;
                let mut tick = BezPath::new();
                tick.move_to((centre - reach, y - 0.5 * reach));
                tick.line_to((centre + reach, y + 1.45 * reach));
                (StrokeRole::Ti, tick)
            } else if stroke.role == StrokeRole::Na {
                // The right-falling stroke becomes short: a dot under its start.
                let start = narrowed
                    .elements()
                    .first()
                    .and_then(PathEl::end_point)
                    .unwrap_or(Point::new(centre, (bottom + top) / 2.0));
                let mut dot = BezPath::new();
                dot.move_to((start.x + 0.2 * reach, start.y - 0.8 * reach));
                dot.line_to((start.x + 0.85 * reach, start.y - 2.05 * reach));
                (StrokeRole::Dian, dot)
            } else {
                (stroke.role, narrowed)
            };
            Stroke {
                role,
                skeleton: SvgPath::from_bezpath(&skeleton),
                ..stroke.clone()
            }
        })
        .collect();
    let mut form = Glyph::new(format!("{base}.left"), Vec::new(), em);
    form.strokes = strokes;
    form.status = GlyphStatus::Derived;
    form.pen_scale = glyph.pen_scale;
    Ok(form)
}

/// Whether the bar at `bar` closes a box: another stroke comes down to each
/// of its ends (the floor of 口, 目, 且, 貝). Such a bar stays a bar on the
/// left, as a Han face draws 目 in 眼; only a free bar (土 in 地, 王 in 理)
/// turns into a rising tick. Turned, the floor of 且 opened into 目.
fn closes_a_box(paths: &[BezPath], bar: usize, pen: f64) -> bool {
    let Some(floor) = paths.get(bar) else {
        return false;
    };
    let ends = |p: &BezPath| -> Vec<Point> {
        let mut points: Vec<Point> = p.elements().iter().filter_map(PathEl::end_point).collect();
        points.dedup();
        points
    };
    let (Some(left), Some(right)) = (ends(floor).first().copied(), ends(floor).last().copied())
    else {
        return false;
    };
    let near = |a: Point, b: Point| (a - b).hypot() <= pen * 1.5;
    let reaches = |end: Point| {
        paths.iter().enumerate().any(|(i, p)| {
            i != bar
                && p.elements()
                    .iter()
                    .filter_map(PathEl::end_point)
                    .any(|q| near(q, end))
        })
    };
    reaches(left) && reaches(right)
}

/// The result of drawing left or wide forms: each form by name, and the part
/// that it is the form of. One undo step adds the forms and composes again
/// every character that has one of the parts in a place that the form serves.
#[derive(Debug, Clone, PartialEq, serde::Serialize, schemars::JsonSchema)]
pub struct DrawnForms {
    /// `<base>.left` or `<base>.wide` for each part, in the order asked.
    pub forms: Vec<DrawnForm>,
    #[serde(skip)]
    pub op: Option<crate::ops::Op>,
}

/// One form drawn.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
pub struct DrawnForm {
    pub form: String,
    pub of: String,
    /// The part as a character, when it is one.
    pub part: Option<char>,
}

/// Draw the left form of each of `parts` (a glyph name, or the character
/// itself), and make it the part's form for the left of a character. Every
/// character composed with the part on its left is then composed again with it.
/// A part that already has a form for the left (氵 for 水, a glyph of the
/// font's own) is refused, and the error names that form. A person redraws a form by hand.
pub fn draw_left_forms(font: &Font, parts: &[String]) -> Result<DrawnForms> {
    use crate::model::{Position, PositionForm};
    let mut forms = Vec::new();
    let mut ops = Vec::new();
    for asked in parts {
        let base = resolve(font, asked)?;
        let part = base.unicodes.first().copied();
        if let Some(c) = part
            && let Ok(chosen) = crate::han_structure::choose(font, c, Position::Left)
            && !chosen.squeezed
            && chosen.glyph != base.name
        {
            return Err(Error::new(
                ErrorCode::Validation,
                format!(
                    "`{}` has a left form already: {}",
                    base.name,
                    chosen.form.unwrap_or(chosen.glyph)
                ),
            )
            .with_hint("Edit that form, or `glyph position-form <form> --clear` it first."));
        }
        let form = left_form(font, &base.name)?;
        if font.glyphs.contains_key(&form.name) {
            return Err(Error::new(
                ErrorCode::Validation,
                format!("a glyph named `{}` is in the font already", form.name),
            )
            .with_hint(format!(
                "Make it the form with `glyph position-form {} --of {} --position left`, or rename it.",
                form.name, base.name
            )));
        }
        forms.push(DrawnForm {
            form: form.name.clone(),
            of: base.name.clone(),
            part,
        });
        ops.push(crate::ops::Op::RestoreGlyph {
            glyph: form.clone(),
        });
        ops.push(crate::ops::Op::SetPositionForm {
            glyph: form.name,
            form: Some(PositionForm {
                of: base.name.clone(),
                position: Position::Left,
            }),
        });
    }
    let op = (!ops.is_empty()).then(|| crate::ops::Op::Batch {
        label: Some(format!(
            "draw left forms of {}",
            forms
                .iter()
                .map(|f| f.part.map_or(f.of.clone(), String::from))
                .collect::<Vec<_>>()
                .join(" ")
        )),
        ops,
    });
    Ok(DrawnForms { forms, op })
}

/// Whether [`draw_left_forms`] can draw a left form of the glyph named
/// `name`: an ideograph drawn with strokes, with no left form yet. The
/// apps offer Draw Left Form for such a glyph.
pub fn offers_left_form(font: &Font, name: &str) -> bool {
    let Some(glyph) = font.glyphs.get(name) else {
        return false;
    };
    if glyph.position_form.is_some()
        || !crate::han_evenness::ideograph(glyph)
        || font.glyphs.contains_key(&format!("{name}.left"))
        || crate::parts::Drawing::of(font, glyph).strokes.is_empty()
    {
        return false;
    }
    glyph.unicodes.first().is_none_or(|&c| {
        crate::han_structure::choose(font, c, crate::model::Position::Left)
            .is_ok_and(|chosen| chosen.squeezed || chosen.glyph == glyph.name)
    })
}

/// The wide form of `base`, named `<base>.wide`: its strokes set across the
/// full width of the face and flattened to a band as tall as its bars need.
/// A glyph drawn only by parts or outlines is refused, because it has no
/// strokes to flatten.
pub fn wide_form(font: &Font, base: &str) -> Result<Glyph> {
    let glyph = font.glyph(base)?;
    let drawing = crate::parts::Drawing::of(font, glyph);
    if drawing.strokes.is_empty() {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("`{base}` has no strokes to make a form from"),
        )
        .with_hint("Draw it with strokes (glyph set-skeleton), or draw its form by hand."));
    }
    let em = crate::han_structure::em_width(font, Some(glyph));
    let scale = f64::from(font.metrics.upm) / 1000.0;
    let paths: Vec<BezPath> = drawing
        .strokes
        .iter()
        .map(|s| s.skeleton.to_bezpath())
        .collect::<Result<_>>()?;
    let bounds = paths
        .iter()
        .map(kurbo::Shape::bounding_box)
        .reduce(|a, b| a.union(b))
        .unwrap_or_default();
    let (x0, x1) = (bounds.x0, bounds.x1);
    let (y0, y1) = (bounds.y0, bounds.y1);
    let (left, right) = (FACE_LEFT / 1000.0 * em, FACE_RIGHT / 1000.0 * em);
    let (bars, _) = crate::han_structure::stroke_density(&paths, bounds, font.style.pen.width);
    let wanted = (WIDE_BAND + WIDE_PER_BAR * bars as f64) * scale;
    let height = (wanted / (y1 - y0).max(1.0)).clamp(WIDE_SHARE.0, WIDE_SHARE.1);
    let middle = (FACE_BOTTOM + FACE_TOP) / 2.0 * scale;
    let map = |p: Point| {
        let x = if x1 > x0 {
            left + (p.x - x0) / (x1 - x0) * (right - left)
        } else {
            p.x
        };
        let y = middle + (p.y - (y0 + y1) / 2.0) * height;
        Point::new(x, y)
    };
    let strokes: Vec<Stroke> = drawing
        .strokes
        .iter()
        .zip(&paths)
        .map(|(stroke, path)| Stroke {
            skeleton: SvgPath::from_bezpath(&crate::zones::map_path(path, map)),
            ..stroke.clone()
        })
        .collect();
    let mut form = Glyph::new(format!("{base}.wide"), Vec::new(), em);
    form.strokes = strokes;
    form.status = GlyphStatus::Derived;
    form.pen_scale = glyph.pen_scale;
    Ok(form)
}

/// Draw the wide form of each of `parts` (a glyph name, or the character
/// itself), and make it the part's form for the top of a character. The
/// bottom of a stack takes a form named `.wide` too. Every character
/// composed with the part in one of those places is then composed again
/// with it. A part that already has a form for the top is refused, and
/// the error names that form.
pub fn draw_wide_forms(font: &Font, parts: &[String]) -> Result<DrawnForms> {
    use crate::model::{Position, PositionForm};
    let mut forms = Vec::new();
    let mut ops = Vec::new();
    for asked in parts {
        let base = resolve(font, asked)?;
        let part = base.unicodes.first().copied();
        if let Some(c) = part
            && let Ok(chosen) = crate::han_structure::choose(font, c, Position::Top)
            && !chosen.squeezed
            && chosen.glyph != base.name
        {
            return Err(Error::new(
                ErrorCode::Validation,
                format!(
                    "`{}` has a form for the top already: {}",
                    base.name,
                    chosen.form.unwrap_or(chosen.glyph)
                ),
            )
            .with_hint("Edit that form, or `glyph position-form <form> --clear` it first."));
        }
        let form = wide_form(font, &base.name)?;
        if font.glyphs.contains_key(&form.name) {
            return Err(Error::new(
                ErrorCode::Validation,
                format!("a glyph named `{}` is in the font already", form.name),
            )
            .with_hint(format!(
                "Make it the form with `glyph position-form {} --of {} --position top`, or rename it.",
                form.name, base.name
            )));
        }
        forms.push(DrawnForm {
            form: form.name.clone(),
            of: base.name.clone(),
            part,
        });
        ops.push(crate::ops::Op::RestoreGlyph {
            glyph: form.clone(),
        });
        ops.push(crate::ops::Op::SetPositionForm {
            glyph: form.name,
            form: Some(PositionForm {
                of: base.name.clone(),
                position: Position::Top,
            }),
        });
    }
    let op = (!ops.is_empty()).then(|| crate::ops::Op::Batch {
        label: Some(format!(
            "draw wide forms of {}",
            forms
                .iter()
                .map(|f| f.part.map_or(f.of.clone(), String::from))
                .collect::<Vec<_>>()
                .join(" ")
        )),
        ops,
    });
    Ok(DrawnForms { forms, op })
}

/// Whether [`draw_wide_forms`] can draw a wide form of the glyph named
/// `name`: an ideograph drawn with strokes, with no form for the top yet.
/// The apps offer Draw Wide Form for such a glyph.
pub fn offers_wide_form(font: &Font, name: &str) -> bool {
    let Some(glyph) = font.glyphs.get(name) else {
        return false;
    };
    if glyph.position_form.is_some()
        || !crate::han_evenness::ideograph(glyph)
        || font.glyphs.contains_key(&format!("{name}.wide"))
        || crate::parts::Drawing::of(font, glyph).strokes.is_empty()
    {
        return false;
    }
    glyph.unicodes.first().is_none_or(|&c| {
        crate::han_structure::choose(font, c, crate::model::Position::Top)
            .is_ok_and(|chosen| chosen.squeezed || chosen.glyph == glyph.name)
    })
}

/// A glyph by name, or the glyph of a character written as itself.
fn resolve<'a>(font: &'a Font, asked: &str) -> Result<&'a Glyph> {
    if let Some(g) = font.glyphs.get(asked) {
        return Ok(g);
    }
    let mut chars = asked.chars();
    if let (Some(c), None) = (chars.next(), chars.next())
        && let Some(g) = crate::han_structure::glyph_for_char(font, c)
    {
        return Ok(g);
    }
    font.glyph(asked)
}
