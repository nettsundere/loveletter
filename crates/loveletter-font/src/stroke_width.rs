//! How wide each stroke of a glyph is drawn. The width is read off the
//! glyph's outline, across the stroke, and set against the width that the
//! pen draws there in full. A style that narrows its strokes where they
//! crowd draws a stroke thinner along a stretch, never below
//! [`crate::expand::NARROWEST`] of its full width. A stroke drawn thinner
//! than that looks lighter than the rest of its glyph, so the review
//! reports it (`stroke_thinned`), and `glyph measure` gives every stroke's
//! narrowest width.
//!
//! The outline is what a reader sees, so the measure holds for any cause:
//! an outline that an older engine drew, a part drawn with a lighter pen, a
//! point moved by hand. Ink only adds to a width: where another stroke runs
//! into this one, the reading across it comes out wider, never thinner. So
//! a thin reading is a thin stroke.

use kurbo::{BezPath, ParamCurve, ParamCurveArclen, PathSeg, Point, Vec2};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::Result;
use crate::model::{Font, Glyph, Pen, Stroke, WidthProfile};
use crate::review::{Finding, Severity};

/// The narrowest width that the outline gives one stroke.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StrokeWidth {
    /// The stroke's id. A stroke of a part that the glyph draws from the
    /// part's skeleton takes the id that it has in the glyph's drawing.
    pub stroke: String,
    /// Where the stroke is narrowest, in font units (x, y).
    pub at: [f64; 2],
    /// The width that the outline gives the stroke there, in font units.
    pub drawn: f64,
    /// The width that the pen draws there in full, in font units.
    pub full: f64,
    /// `drawn` as a fraction of `full`.
    pub fraction: f64,
    /// How long a stretch of the stroke is drawn below
    /// [`crate::expand::NARROWEST`] of its full width, in font units along
    /// the stroke. 0 when no stretch is.
    pub thin_for: f64,
}

/// How far apart the readings along a stroke lie, as a fraction of the pen.
const STEP: f64 = 1.0 / 3.0;
/// How far from each end of a stroke the readings start, as a fraction of
/// the pen. A round end narrows as its cap rounds, and an end drawn flush
/// against another stroke is cut there.
const END_CLEAR: f64 = 1.0;
/// How far from a corner of the stroke the readings stay, as a fraction of
/// the pen. Across a corner, the line of a reading cuts the stroke on a
/// slant.
const CORNER_CLEAR: f64 = 0.5;
/// How far a stroke turns at a corner, in degrees, for the readings to stay
/// clear of it.
const CORNER_TURN: f64 = 20.0;
/// The least width factor of the stroke's own profile at which a reading is
/// taken. Near the tip of a tapered stroke (the tail of a 撇) the width is
/// a few units, and a reading there measures the refit, not the stroke.
const PROFILE_LEAST: f64 = 0.5;
/// How many units of a reading come from the outline's refit and grid, not
/// from the drawing: at least a unit, and a twentieth of the width. Where a
/// stroke narrows and widens again, the refitted curve can bow a few units
/// inside the drawn edge.
const SLACK: f64 = 1.0;
const SLACK_SHARE: f64 = 0.05;
/// How many readings in a row must fall below the floor for a stretch to
/// count as thin: one reading alone can fall on an outline point.
const THIN_READINGS: usize = 2;

/// The narrowest width of every stroke of `glyph`, in the order of the
/// glyph's drawing, read off its stored outline. A stroke too short to read
/// (a dot), and a stroke whose width varies by design (a pointed pen, a pen
/// that paces), gives none.
pub fn stroke_widths(font: &Font, glyph: &Glyph) -> Result<Vec<StrokeWidth>> {
    if glyph.baked || glyph.outline.is_empty() {
        return Ok(Vec::new());
    }
    let upright = font.upright_glyph(glyph);
    let glyph: &Glyph = &upright;
    // A part drawn from its skeleton adds its strokes to the glyph's own.
    let (merged, _) = crate::parts::drawn_and_placed(font, glyph);
    let drawing = merged.as_ref().unwrap_or(glyph);
    if drawing.strokes.is_empty() {
        return Ok(Vec::new());
    }
    let edges = outline_edges(glyph)?;
    let style = font.style_of(glyph);
    // An ideograph with no pen scale of its own is drawn at the scale that the
    // expander derives from its white.
    let scale = if glyph.pen_scale.is_none() && glyph.pen.is_none() {
        font.drawn_pen_scale(glyph)?
    } else {
        1.0
    };
    let skeletons: Vec<BezPath> = drawing
        .strokes
        .iter()
        .map(|s| s.skeleton.to_bezpath())
        .collect::<Result<_>>()?;
    let meets = crate::stroke_role::meets(&skeletons);
    let mut out = Vec::new();
    for (i, (stroke, skeleton)) in drawing.strokes.iter().zip(&skeletons).enumerate() {
        let mut pen = crate::expand::effective_pen(drawing, stroke, style);
        pen.width *= scale;
        if pen.pressure().is_some() || pen.speed > 0.0 || pen.width <= 0.0 {
            continue;
        }
        let profile =
            crate::stroke_role::kind_width(stroke, skeleton, &pen, Vec2::new(0.0, -1.0), meets[i])
                .unwrap_or_else(|| stroke.width.clone());
        if let Some(width) = narrowest(stroke, skeleton, &pen, &profile, &edges) {
            out.push(width);
        }
    }
    Ok(out)
}

/// The review's remark on every stroke that is drawn below
/// [`crate::expand::NARROWEST`] of its full width along a stretch.
pub fn findings(font: &Font, glyph: &Glyph) -> Result<Vec<Finding>> {
    let floor = crate::expand::NARROWEST;
    let name = &glyph.name;
    let stale = font.draw_engine != crate::expand::DRAW_ENGINE;
    Ok(stroke_widths(font, glyph)?
        .into_iter()
        .filter(|w| w.thin_for > 0.0)
        .map(|w| {
            let [x, y] = w.at.map(|v| v.round());
            // An outline that an older engine drew is drawn again by this one,
            // which keeps every stroke at the floor or above. A point moved by
            // hand goes back where the strokes put it.
            let fix = if stale {
                "font redraw".to_owned()
            } else if !glyph.overrides.is_empty() {
                format!("glyph override clear {name}")
            } else {
                format!(
                    "glyph set-skeleton {name} with `{}` given room at ({x}, {y}), so it keeps its full width",
                    w.stroke
                )
            };
            Finding {
                code: "stroke_thinned".into(),
                severity: Severity::Medium,
                message: format!(
                    "stroke `{}` is drawn {} units wide at ({x}, {y}), {} of the {} that the pen draws: below {floor} of it, the stroke looks lighter than the rest of the glyph",
                    w.stroke,
                    tidy(w.drawn),
                    hundredths(w.fraction),
                    tidy(w.full),
                ),
                fix,
            }
        })
        .collect())
}

fn tidy(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

fn hundredths(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// The outline as straight edges, each from one point to the next along its
/// contour.
fn outline_edges(glyph: &Glyph) -> Result<Vec<(Point, Point)>> {
    let mut edges = Vec::new();
    for contour in &glyph.outline {
        let path = contour.path.to_bezpath()?;
        let mut first = None;
        let mut last = None;
        kurbo::flatten(path.elements().iter().copied(), 0.25, |el| match el {
            kurbo::PathEl::MoveTo(p) => {
                if let (Some(a), Some(b)) = (last, first) {
                    edges.push((a, b));
                }
                first = Some(p);
                last = Some(p);
            }
            kurbo::PathEl::LineTo(p) => {
                if let Some(a) = last {
                    edges.push((a, p));
                }
                last = Some(p);
            }
            kurbo::PathEl::ClosePath => {
                if let (Some(a), Some(b)) = (last, first) {
                    edges.push((a, b));
                }
                last = first;
            }
            _ => {}
        });
        if let (Some(a), Some(b)) = (last, first)
            && a != b
        {
            edges.push((a, b));
        }
    }
    Ok(edges)
}

/// The width of the ink across `at` along `normal`: the run of ink that holds
/// `at`, under the nonzero rule, so contours that overlap (a part placed over
/// the strokes) count as one ink. `None` when `at` lies in the white.
fn ink_across(edges: &[(Point, Point)], at: Point, normal: Vec2) -> Option<f64> {
    // Each edge that crosses the line through `at`, with how far along the
    // line it crosses and which way it winds.
    let side = |q: Point| normal.cross(q - at);
    let mut crossings: Vec<(f64, i32)> = Vec::new();
    for &(a, b) in edges {
        let (ha, hb) = (side(a), side(b));
        if (ha > 0.0) == (hb > 0.0) {
            continue;
        }
        let q = a + (b - a) * (ha / (ha - hb));
        crossings.push(((q - at).dot(normal), if hb > ha { 1 } else { -1 }));
    }
    crossings.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut winding = 0;
    let mut start = None;
    for (s, turn) in crossings {
        let was = winding;
        winding += turn;
        if was == 0 && winding != 0 {
            start = Some(s);
        } else if was != 0 && winding == 0 {
            let begun = start.take()?;
            if s >= 0.0 {
                return (begun <= 0.0).then_some(s - begun);
            }
        }
    }
    None
}

/// The narrowest reading of one stroke, and how long a stretch of it lies
/// below the floor.
fn narrowest(
    stroke: &Stroke,
    skeleton: &BezPath,
    pen: &Pen,
    profile: &WidthProfile,
    edges: &[(Point, Point)],
) -> Option<StrokeWidth> {
    let segs: Vec<PathSeg> = skeleton.segments().collect();
    let lengths: Vec<f64> = segs.iter().map(|s| s.arclen(0.1)).collect();
    let total: f64 = lengths.iter().sum();
    let width = pen.width;
    if segs.is_empty() || total < 2.0 * END_CLEAR * width {
        return None;
    }
    let closed = skeleton
        .elements()
        .iter()
        .any(|e| matches!(e, kurbo::PathEl::ClosePath));
    // Where along the stroke its own corners fall.
    let mut corners = Vec::new();
    let mut run = 0.0;
    for (k, pair) in segs.windows(2).enumerate() {
        run += lengths[k];
        let (out, into) = (tangent(&pair[0], 1.0), tangent(&pair[1], 0.0));
        if out.dot(into) < CORNER_TURN.to_radians().cos() {
            corners.push(run);
        }
    }
    let widths = crate::expand::Profile::of(profile);
    let n = segs.len() as f64;
    let floor = crate::expand::NARROWEST;
    let mut least: Option<StrokeWidth> = None;
    let mut thin_for: f64 = 0.0;
    let mut thin_run: Vec<f64> = Vec::new();
    let close_run = |run: &mut Vec<f64>, thin_for: &mut f64| {
        if run.len() >= THIN_READINGS {
            *thin_for = thin_for.max(run[run.len() - 1] - run[0]);
        }
        run.clear();
    };
    let mut before = 0.0;
    for (index, (seg, len)) in segs.iter().zip(&lengths).enumerate() {
        let count = (len / (STEP * width)).ceil().max(1.0) as usize;
        for k in 0..=count {
            let local = k as f64 / count as f64;
            let arc = before + local * len;
            let near_end = !closed && (arc < END_CLEAR * width || total - arc < END_CLEAR * width);
            let near_corner = corners
                .iter()
                .any(|c| (c - arc).abs() < CORNER_CLEAR * width);
            let factor = widths.at((index as f64 + local) / n);
            if near_end || near_corner || factor < PROFILE_LEAST {
                close_run(&mut thin_run, &mut thin_for);
                continue;
            }
            let along = tangent(seg, local);
            let normal = Vec2::new(-along.y, along.x);
            let at = seg.eval(local);
            let full = 2.0 * crate::expand::pen_half_mark(pen, width * factor, normal);
            let Some(drawn) = ink_across(edges, at, normal) else {
                close_run(&mut thin_run, &mut thin_for);
                continue;
            };
            let fraction = drawn / full;
            if least.as_ref().is_none_or(|l| fraction < l.fraction) {
                least = Some(StrokeWidth {
                    stroke: stroke.id.clone(),
                    at: [tidy(at.x), tidy(at.y)],
                    drawn: tidy(drawn),
                    full: tidy(full),
                    fraction: hundredths(fraction),
                    thin_for: 0.0,
                });
            }
            if drawn + SLACK.max(SLACK_SHARE * full) < floor * full {
                thin_run.push(arc);
            } else {
                close_run(&mut thin_run, &mut thin_for);
            }
        }
        before += len;
    }
    close_run(&mut thin_run, &mut thin_for);
    least.map(|l| StrokeWidth {
        thin_for: tidy(thin_for),
        ..l
    })
}

/// The unit tangent of `seg` at `t`.
fn tangent(seg: &PathSeg, t: f64) -> Vec2 {
    let d = match seg {
        PathSeg::Line(l) => l.p1 - l.p0,
        PathSeg::Quad(q) => kurbo::ParamCurveDeriv::deriv(q).eval(t).to_vec2(),
        PathSeg::Cubic(c) => kurbo::ParamCurveDeriv::deriv(c).eval(t).to_vec2(),
    };
    d / d.hypot().max(1e-9)
}
