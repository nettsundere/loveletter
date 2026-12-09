//! Round dots overshoot their lines as bowls do. This covers a period, the
//! dots of a colon or an ellipsis, and the dot under `!` and `?`. A round
//! shape that rests exactly on the baseline looks perched beside an `o` or
//! an `e` that dips under it. So the style's overshoot rule (see
//! [`StrokeRules::overshoot_at`]) moves a dot past the line it sits on, by
//! the same amount that a bowl reaches past it there. A dot is moved whole,
//! never stretched, so it stays round. In an italic it moves along the
//! slant, so it stays over the stroke that it was drawn under.
//!
//! The review uses the same measurement to report a dot drawn by hand (an
//! outline, a baked glyph) that rests exactly on the baseline while the
//! round letters dip: [`findings`].

use kurbo::{Affine, BezPath, Point, Rect, Shape as _, Vec2};

use crate::Result;
use crate::model::{Font, Glyph, Metrics, Shape, StrokeRules, Terminal, Zone};
use crate::review::{Finding, Severity};

/// How deep into a shape its end is measured, as a fraction of its height.
/// At that depth, a round end is narrow and a flat one is as wide as the
/// shape.
const END_DEPTH: f64 = 0.05;
/// A round end's width at [`END_DEPTH`], as a fraction of the shape's width:
/// a circle's is 0.44. Over the upper bound the end is flat (a square dot, a
/// cut stem); under the lower bound it is a point (a drop's apex, a tail).
const ROUND_END: std::ops::RangeInclusive<f64> = 0.2..=0.7;

/// Which ends of an ink shape are round, judged by its width just inside
/// each end: `(bottom, top)`.
fn round_ends(paths: &[BezPath]) -> (bool, bool) {
    let Some(bounds) = bounds(paths) else {
        return (false, false);
    };
    let (w, h) = (bounds.width(), bounds.height());
    if w <= 0.0 || h <= 0.0 {
        return (false, false);
    }
    let round_at =
        |y: f64| chord(paths, y).is_some_and(|(lo, hi)| ROUND_END.contains(&((hi - lo) / w)));
    (
        round_at(bounds.y0 + END_DEPTH * h),
        round_at(bounds.y1 - END_DEPTH * h),
    )
}

fn bounds(paths: &[BezPath]) -> Option<Rect> {
    paths
        .iter()
        .map(|p| p.bounding_box())
        .reduce(|a, b| a.union(b))
}

/// The leftmost and rightmost ink of `paths` at height `y`.
fn chord(paths: &[BezPath], y: f64) -> Option<(f64, f64)> {
    let mut xs: Vec<f64> = Vec::new();
    for path in paths {
        let mut start: Option<Point> = None;
        let mut last: Option<Point> = None;
        let mut cross = |a: Point, b: Point| {
            if (a.y - y) * (b.y - y) <= 0.0 && (a.y - b.y).abs() > 1e-9 {
                xs.push(a.x + (b.x - a.x) * (y - a.y) / (b.y - a.y));
            }
        };
        kurbo::flatten(path.elements().iter().copied(), 0.1, |el| match el {
            kurbo::PathEl::MoveTo(p) => {
                start = Some(p);
                last = Some(p);
            }
            kurbo::PathEl::LineTo(p) => {
                if let Some(a) = last {
                    cross(a, p);
                }
                last = Some(p);
            }
            kurbo::PathEl::ClosePath => {
                if let (Some(a), Some(b)) = (last, start) {
                    cross(a, b);
                }
                last = start;
            }
            _ => {}
        });
    }
    let lo = xs.iter().copied().reduce(f64::min)?;
    let hi = xs.iter().copied().reduce(f64::max)?;
    Some((lo, hi))
}

/// How near the baseline a dot's round bottom must come for the dot to
/// count as resting on it. The limit is as near as a bowl's (the rule's
/// largest overshoot and two units), or a third of the dot's own height.
/// A dot can be placed for one pen and drawn with another. For example, a
/// template's period under a lighter pen floats above the line by the
/// width that the pen lost. A dot that is a third of its height off the
/// line still looks as if it rests on it, not raised.
const DOT_REACH: f64 = 0.3;

/// How far to move a round ink shape so that its round bottom dips under
/// the baseline that it rests on, by the baseline's overshoot. `None` when
/// it rests on no line, its bottom is not round, it already dips that far,
/// or the rule has no overshoot there.
/// Only the baseline counts. A dot rests on it (the period, the colon's
/// lower dot, the dot of `!`). Over a letter or at a capital's height, a
/// dot is placed, not set on a line.
fn rise_to_overshoot(paths: &[BezPath], rules: &StrokeRules) -> Option<f64> {
    let b = bounds(paths)?;
    let (round_bottom, _) = round_ends(paths);
    let o = rules.overshoot_at(Zone::Baseline);
    let reach = (rules.overshoot_most() + 2.0).max(DOT_REACH * b.height());
    // Only ever down. A heavier pen may already put a dot further under the
    // line than the rule does; that dot dips with the bowls that the same
    // pen draws.
    (round_bottom && o > 0.0 && b.y0.abs() <= reach)
        .then_some(-o - b.y0)
        .filter(|dy| *dy < -1e-6)
}

/// The move that shifts a point `dy` up along the font's upright: straight
/// up in a roman, along the slant in an italic.
fn along(slant: Affine, dy: f64) -> Affine {
    let v: Vec2 = (slant * Point::new(0.0, dy)) - (slant * Point::ZERO);
    Affine::translate(v)
}

/// Whether stroke `i` of `skeletons` (as drawn, leaning with the font) is
/// a dot. A dot is drawn shorter than its pen, with both ends round, so its
/// ink is the pen's own round mark. It is also clear of every other stroke.
/// A comma drawn as a dot and a tail keeps its round head: the head moves
/// with the comma or not at all.
pub(crate) fn is_dot(
    skeletons: &[BezPath],
    i: usize,
    start: Option<Terminal>,
    end: Option<Terminal>,
    pen: f64,
) -> bool {
    let Some(b) = skeletons.get(i).map(|s| s.bounding_box()) else {
        return false;
    };
    let alone = || {
        skeletons
            .iter()
            .enumerate()
            .filter(|(j, _)| *j != i)
            .all(|(_, other)| {
                let mut clear = true;
                kurbo::flatten(other.elements().iter().copied(), 0.5, |el| {
                    if let kurbo::PathEl::MoveTo(p) | kurbo::PathEl::LineTo(p) = el
                        && (p - b.center()).hypot() < pen
                    {
                        clear = false;
                    }
                });
                clear
            })
    };
    b.width().max(b.height()) < pen
        && matches!(start, Some(Terminal::Round))
        && matches!(end, Some(Terminal::Round))
        && alone()
}

/// Whether a glyph is set on the lines of text, so that a dot of it resting
/// on the baseline is moved under it. This holds for an encoded glyph, an
/// alternate (`period.ss01` stands where the period would), or a natural
/// variant (`period.v2`). A part (a glyph that other glyphs place) and a
/// mark are drawn around the point where they are placed, not on the lines.
pub(crate) fn set_in_text(glyph: &Glyph) -> bool {
    !glyph.is_mark()
        && (!glyph.unicodes.is_empty()
            || glyph.alternate.is_some()
            || crate::natural_variation::variant_of(&glyph.name).is_some())
}

/// Move a dot's swept `bodies` past the line that it sits on, as the
/// style's overshoot moves a bowl.
pub(crate) fn overshoot_dot(bodies: &mut [BezPath], metrics: &Metrics, rules: &StrokeRules) {
    if let Some(dy) = rise_to_overshoot(bodies, rules) {
        let at = along(metrics.slant(), dy);
        for body in bodies.iter_mut() {
            *body = at * body.clone();
        }
    }
}

/// Move a round shape (a circle, an ellipse, a drop, a flame) past the line
/// that its round end sits on. A shape with straight sides, a band and a
/// ring are left where their numbers put them.
pub(crate) fn overshoot_shape(
    shape: &Shape,
    contours: &mut [BezPath],
    metrics: &Metrics,
    rules: &StrokeRules,
) {
    if !matches!(
        shape,
        Shape::Circle { .. } | Shape::Ellipse { .. } | Shape::Drop { .. } | Shape::Flame { .. }
    ) {
        return;
    }
    if let Some(dy) = rise_to_overshoot(contours, rules) {
        let at = along(metrics.slant(), dy);
        for c in contours.iter_mut() {
            *c = at * c.clone();
        }
    }
}

/// What the review reports about a dot that rests exactly on the baseline
/// while the style's overshoot rule moves round shapes under it. Such a dot
/// is drawn as an outline (an import, a baked glyph) or as a stroke that
/// the rule cannot recognise as a dot. The review reports it only for a
/// glyph set in text (see [`set_in_text`]: a mark is drawn around its
/// anchor, and a part where it is placed, not on the lines). It reports
/// each such dot once.
pub(crate) fn findings(font: &Font, glyph: &Glyph) -> Result<Vec<Finding>> {
    let o = font.style_of(glyph).rules.overshoot_at(Zone::Baseline);
    if o < 1.0 || !set_in_text(glyph) || font.full_width(glyph) {
        return Ok(Vec::new());
    }
    let rings: Vec<BezPath> = glyph
        .outline
        .iter()
        .map(|c| c.path.to_bezpath())
        .collect::<Result<_>>()?;
    let boxes: Vec<Rect> = rings.iter().map(|r| r.bounding_box()).collect();
    // A dot is no wider or taller than two pens, and no hole of another ring.
    let size = 2.0 * font.pen_of(glyph).width;
    let name = &glyph.name;
    let mut out = Vec::new();
    for (i, ring) in rings.iter().enumerate() {
        let b = boxes[i];
        let hole = boxes.iter().enumerate().any(|(j, other)| {
            j != i && other.contains(b.origin()) && other.contains(Point::new(b.x1, b.y1))
        });
        if hole || b.width().max(b.height()) > size || b.y0.abs() > 0.5 {
            continue;
        }
        if !round_ends(std::slice::from_ref(ring)).0 {
            continue;
        }
        let down = o.round();
        let x = b.center().x.round();
        out.push(Finding {
            code: "round_dot_on_baseline".into(),
            severity: Severity::Low,
            message: format!(
                "the round dot of `{name}` at x {x} rests exactly on the baseline where the font's round shapes dip {down} under it: beside an `o` it looks perched"
            ),
            fix: if glyph.baked || (glyph.strokes.is_empty() && glyph.shapes.is_empty()) {
                format!("glyph set-outline {name} with the dot moved {down} units down")
            } else {
                format!(
                    "glyph set-skeleton {name} with the dot drawn as a stroke shorter than the pen, round at both ends and clear of the others, so the overshoot carries it; or moved {down} units down"
                )
            },
        });
    }
    Ok(out)
}

// Why not the CLI or the UI: the CLI tests show that a template's period dips and that the
// review names a dot drawn on the line. These tests fix which shapes count as round, which is
// geometry that no reply shows.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::StrokeRules;

    fn circle(cx: f64, cy: f64, r: f64) -> BezPath {
        kurbo::Circle::new((cx, cy), r).to_path(0.1)
    }

    #[test]
    fn a_circle_is_round_at_both_ends_and_a_square_at_neither() {
        assert_eq!(round_ends(&[circle(0.0, 0.0, 40.0)]), (true, true));
        let square = Rect::new(0.0, 0.0, 80.0, 80.0).to_path(0.1);
        assert_eq!(round_ends(&[square]), (false, false));
    }

    #[test]
    fn a_dot_on_the_baseline_moves_down_by_the_baseline_overshoot() {
        let metrics = Metrics::default();
        let rules = StrokeRules::default();
        let mut bodies = vec![circle(100.0, 40.0, 40.0)];
        overshoot_dot(&mut bodies, &metrics, &rules);
        let b = bodies[0].bounding_box();
        let want = -rules.overshoot_at(Zone::Baseline);
        assert!((b.y0 - want).abs() < 1e-6, "{b:?}");
        assert!((b.height() - 80.0).abs() < 1e-6, "it stays round: {b:?}");
        // Moved again, it stays where it is.
        overshoot_dot(&mut bodies, &metrics, &rules);
        assert!((bodies[0].bounding_box().y0 - want).abs() < 1e-6);
    }

    #[test]
    fn a_dot_off_every_line_stays_put() {
        let metrics = Metrics::default();
        let rules = StrokeRules::default();
        let mut bodies = vec![circle(100.0, 250.0, 40.0)];
        overshoot_dot(&mut bodies, &metrics, &rules);
        assert_eq!(
            bodies[0].bounding_box().y0,
            circle(100.0, 250.0, 40.0).bounding_box().y0
        );
    }
}
