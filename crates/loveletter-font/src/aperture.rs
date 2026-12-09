//! Open or close the mouth of a letter such as `c`, `e`, `a` or `s`. Its
//! terminals follow their own curve: they are cut back to open the mouth, or
//! extended to close it. The amount is in x-heights, the unit in which
//! `measure` reports the aperture and `font distance` gives its advice. The
//! amount is reached by measuring: the ends move, the glyph is expanded again
//! and measured, and the move is corrected until the mouth has changed by the
//! amount that was asked for.

use kurbo::{BezPath, ParamCurve, ParamCurveArclen, ParamCurveDeriv, ParamCurveNearest, PathSeg};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::measure::measure_glyph;
use crate::model::{Font, Glyph, Stroke, SvgPath};
use crate::ops::{Op, apply};
use crate::{Error, ErrorCode, Result};

/// The result of the aperture change on one glyph, in x-heights.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApertureChange {
    pub glyph: String,
    pub before: f64,
    pub after: f64,
    /// The change that was asked for; `after - before` is the change that was reached.
    pub asked: f64,
    /// Why the change fell short of what was asked, when it did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// The stroke ends that moved, as `stroke:start` or `stroke:end`.
    pub terminals: Vec<String>,
}

/// How close the measured change must come to the requested change, in
/// x-heights. The aperture is measured to hundredths.
const TOLERANCE: f64 = 0.01;

/// A glyph that was left as it was when several were asked for, and why.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApertureSkipped {
    pub glyph: String,
    pub reason: String,
}

/// The op that changes each glyph's aperture by `by` x-heights (positive
/// opens, negative closes) as one step, and each glyph's measure before and
/// after. With several glyphs, a glyph that cannot be moved is skipped with
/// its reason. With one glyph, a glyph that cannot be moved is refused.
pub fn aperture_op(
    font: &Font,
    glyphs: &[String],
    by: f64,
) -> Result<(Op, Vec<ApertureChange>, Vec<ApertureSkipped>)> {
    if !by.is_finite() || by == 0.0 {
        return Err(Error::new(
            ErrorCode::Validation,
            "the aperture change must be a number other than 0",
        )
        .with_hint("Give `--by` in x-heights: positive opens the mouth, negative closes it, for example `--by -0.05`."));
    }
    if glyphs.is_empty() {
        return Err(Error::new(ErrorCode::Validation, "name at least one glyph")
            .with_hint("For example `glyph aperture c e a s --by 0.05`."));
    }
    let mut ops = Vec::new();
    let mut changes = Vec::new();
    let mut skipped = Vec::new();
    let mut first_refusal = None;
    for name in glyphs {
        match glyph_aperture(font, name, by) {
            Ok((strokes, change)) => {
                ops.push(Op::SetStrokes {
                    glyph: name.clone(),
                    strokes,
                });
                changes.push(change);
            }
            // A glyph that does not exist is a typo, not a shape to skip.
            Err(e) if glyphs.len() > 1 && font.glyph(name).is_ok() => {
                skipped.push(ApertureSkipped {
                    glyph: name.clone(),
                    reason: e.message.clone(),
                });
                first_refusal.get_or_insert(e);
            }
            Err(e) => return Err(e),
        }
    }
    if ops.is_empty() {
        return Err(first_refusal
            .unwrap_or_else(|| Error::new(ErrorCode::Validation, "name at least one glyph")));
    }
    let op = if ops.len() == 1 {
        ops.remove(0)
    } else {
        let names: Vec<&str> = changes.iter().map(|c| c.glyph.as_str()).collect();
        Op::Batch {
            label: Some(format!("aperture of {}", names.join(", "))),
            ops,
        }
    };
    Ok((op, changes, skipped))
}

fn glyph_aperture(font: &Font, name: &str, by: f64) -> Result<(Vec<Stroke>, ApertureChange)> {
    let glyph = font.glyph(name)?;
    if glyph.baked {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("glyph `{name}` is baked; its strokes do not drive it"),
        )
        .with_hint("Run `glyph unbake` (or `glyph extract-strokes`) first."));
    }
    let Some(before) = measure_glyph(font, glyph)?.aperture else {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("glyph `{name}` has no mouth to open or close"),
        )
        .with_hint(
            "The aperture belongs to open letters such as c, e, a and s; `glyph measure` shows it.",
        ));
    };
    let pen_width = glyph.pen_under(&font.style.pen).width;
    let ends = terminals(glyph, pen_width)?;
    if ends.is_empty() {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("glyph `{name}` has no curved stroke end to move"),
        )
        .with_hint("Its mouth is drawn by stroke ends that meet other strokes; move them with `glyph set-skeleton`."));
    }
    let measure_at = |cut: f64| -> Result<Option<(Vec<Stroke>, f64)>> {
        let Some(strokes) = cut_ends(glyph, &ends, cut, pen_width)? else {
            return Ok(None);
        };
        let mut trial = font.clone();
        if apply(
            &mut trial,
            &Op::SetStrokes {
                glyph: name.to_owned(),
                strokes: strokes.clone(),
            },
        )
        .is_err()
        {
            return Ok(None);
        }
        let aperture = measure_glyph(&trial, trial.glyph(name)?)?.aperture;
        Ok(aperture.map(|a| (strokes, a)))
    };
    // Each end moves about half as far as the mouth changes, so start there.
    // The mouth grows with the cut, but it is measured only to hundredths. So
    // instead of trusting a slope, widen the cut until it passes the target
    // (or until the mouth can no longer be measured), then halve the bracket.
    let x_height = font.metrics.x_height.max(1.0);
    let mut cut = by * x_height / 2.0;
    let (mut short, mut past): (f64, Option<f64>) = (0.0, None);
    let mut best: Option<(Vec<Stroke>, f64)> = None;
    for _ in 0..16 {
        match measure_at(cut)? {
            Some((strokes, after)) => {
                let change = after - before;
                let better = best
                    .as_ref()
                    .is_none_or(|(_, b)| (change - by).abs() < (b - before - by).abs());
                if better {
                    best = Some((strokes, after));
                }
                if (change - by).abs() <= TOLERANCE {
                    break;
                }
                if change * by.signum() > by.abs() {
                    past = Some(cut);
                } else {
                    short = cut;
                }
            }
            // Too far: the end ran out of curve, or the mouth can no longer
            // be measured.
            None => past = Some(cut),
        }
        cut = match past {
            Some(p) => (short + p) / 2.0,
            None => cut * 2.0,
        };
    }
    let Some((strokes, after)) = best.filter(|(_, a)| (a - before).abs() > TOLERANCE / 2.0) else {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("moving the stroke ends of `{name}` does not change its mouth"),
        )
        .with_hint("Draw its terminals with `glyph set-skeleton`, or try a smaller `--by`."));
    };
    Ok((
        strokes,
        ApertureChange {
            glyph: name.to_owned(),
            before,
            after,
            asked: by,
            note: ((after - before - by).abs() > TOLERANCE).then(|| {
                format!(
                    "reached {:.2} of the {by} asked, the nearest this drawing comes: its mouth is read in steps, or the terminals leave the side it is read from",
                    after - before
                )
            }),
            terminals: ends
                .iter()
                .map(|(i, at_start)| {
                    format!(
                        "{}:{}",
                        glyph.strokes[*i].id,
                        if *at_start { "start" } else { "end" }
                    )
                })
                .collect(),
        },
    ))
}

/// The stroke ends that are terminals. A terminal is a free end of a stroke
/// that curves somewhere (a bowl's end may finish in a straight run, as the
/// terminals of a serif face do). It touches no other stroke except its own
/// ornaments (a join is not a terminal).
pub(crate) fn terminals(glyph: &Glyph, pen_width: f64) -> Result<Vec<(usize, bool)>> {
    let paths: Vec<BezPath> = glyph
        .strokes
        .iter()
        .map(|s| s.skeleton.to_bezpath())
        .collect::<Result<_>>()?;
    let mut ends = Vec::new();
    for (i, path) in paths.iter().enumerate() {
        let segs: Vec<PathSeg> = path.segments().collect();
        if segs.is_empty() || !open_single(path) {
            continue;
        }
        if segs.iter().all(|s| matches!(s, PathSeg::Line(_))) || is_ornament(path, pen_width) {
            continue;
        }
        for at_start in [true, false] {
            let point = end_point(&segs, at_start);
            let touches = paths.iter().enumerate().any(|(j, other)| {
                j != i
                    && !is_ornament(other, pen_width)
                    && other
                        .segments()
                        .any(|s| s.nearest(point, 0.1).distance_sq.sqrt() < pen_width)
            });
            if !touches {
                ends.push((i, at_start));
            }
        }
    }
    Ok(ends)
}

/// A short stroke that decorates an end rather than drawing the letter: a
/// beak, a cap or a flange drawn as its own stroke.
fn is_ornament(path: &BezPath, pen_width: f64) -> bool {
    path.segments().map(|s| s.arclen(0.1)).sum::<f64>() < pen_width * 3.0
}

pub(crate) fn end_point(segs: &[PathSeg], at_start: bool) -> kurbo::Point {
    if at_start {
        segs[0].start()
    } else {
        segs[segs.len() - 1].end()
    }
}

/// The ornaments on the end at `point`: strokes that touch it and are short
/// enough to be a beak or a cap.
pub(crate) fn ornaments_at(
    glyph: &Glyph,
    point: kurbo::Point,
    pen_width: f64,
) -> Result<Vec<usize>> {
    let mut out = Vec::new();
    for (j, s) in glyph.strokes.iter().enumerate() {
        let path = s.skeleton.to_bezpath()?;
        if is_ornament(&path, pen_width)
            && path
                .segments()
                .any(|seg| seg.nearest(point, 0.1).distance_sq.sqrt() < pen_width)
        {
            out.push(j);
        }
    }
    Ok(out)
}

/// One open subpath: the only shape whose ends are terminals.
fn open_single(path: &BezPath) -> bool {
    let els = path.elements();
    els.iter()
        .filter(|e| matches!(e, kurbo::PathEl::MoveTo(_)))
        .count()
        == 1
        && !els.iter().any(|e| matches!(e, kurbo::PathEl::ClosePath))
}

/// The strokes with each chosen end cut back by `cut` units along its curve
/// (positive) or extended along it (negative). `None` when a cut would use
/// up a whole segment.
fn cut_ends(
    glyph: &Glyph,
    ends: &[(usize, bool)],
    cut: f64,
    pen_width: f64,
) -> Result<Option<Vec<Stroke>>> {
    let mut strokes = glyph.strokes.clone();
    for &(i, at_start) in ends {
        let path = strokes[i].skeleton.to_bezpath()?;
        let mut segs: Vec<PathSeg> = path.segments().collect();
        let before = end_point(&segs, at_start);
        // Cutting back removes whole segments first (a straight run before
        // the curve), then cuts into the segment where it stops. Extending
        // continues the last segment along its own direction.
        let mut left = cut;
        while left > 0.0 && segs.len() > 1 {
            let k = if at_start { 0 } else { segs.len() - 1 };
            let length = segs[k].arclen(0.1);
            if left < length * 0.9 {
                break;
            }
            segs.remove(k);
            left -= length;
        }
        let k = if at_start { 0 } else { segs.len() - 1 };
        let Some(seg) = moved_end(segs[k], at_start, left) else {
            return Ok(None);
        };
        segs[k] = seg;
        // The end's ornaments (a beak, a cap) move with it.
        let moved = end_point(&segs, at_start) - before;
        for j in ornaments_at(glyph, before, pen_width)? {
            if j != i {
                let o = strokes[j].skeleton.to_bezpath()?;
                strokes[j].skeleton =
                    SvgPath::from_bezpath(&round_path(&(kurbo::Affine::translate(moved) * o)));
            }
        }
        let mut out = BezPath::new();
        out.move_to(segs[0].start());
        for s in &segs {
            match s {
                PathSeg::Line(l) => out.line_to(l.p1),
                PathSeg::Quad(q) => out.quad_to(q.p1, q.p2),
                PathSeg::Cubic(c) => out.curve_to(c.p1, c.p2, c.p3),
            }
        }
        strokes[i].skeleton = SvgPath::from_bezpath(&round_path(&out));
    }
    Ok(Some(strokes))
}

/// One segment with an end moved along its own curve by `cut` units.
fn moved_end(seg: PathSeg, at_start: bool, cut: f64) -> Option<PathSeg> {
    let length = seg.arclen(0.1);
    if cut >= length * 0.9 {
        return None;
    }
    let range = if cut >= 0.0 {
        if at_start {
            seg.inv_arclen(cut, 0.1)..1.0
        } else {
            0.0..seg.inv_arclen(length - cut, 0.1)
        }
    } else {
        // Extended past the end: the curve's own equation continues it.
        let speed = |t: f64| match seg {
            PathSeg::Line(l) => l.deriv().eval(t).to_vec2().hypot(),
            PathSeg::Quad(q) => q.deriv().eval(t).to_vec2().hypot(),
            PathSeg::Cubic(c) => c.deriv().eval(t).to_vec2().hypot(),
        };
        if at_start {
            let s = speed(0.0).max(1e-9);
            (cut / s)..1.0
        } else {
            let s = speed(1.0).max(1e-9);
            0.0..(1.0 - cut / s)
        }
    };
    if range.end - range.start > 2.0 {
        return None;
    }
    Some(seg.subsegment(range))
}

fn round_path(path: &BezPath) -> BezPath {
    let r = |p: kurbo::Point| {
        kurbo::Point::new((p.x * 10.0).round() / 10.0, (p.y * 10.0).round() / 10.0)
    };
    let mut out = BezPath::new();
    for el in path.elements() {
        match *el {
            kurbo::PathEl::MoveTo(p) => out.move_to(r(p)),
            kurbo::PathEl::LineTo(p) => out.line_to(r(p)),
            kurbo::PathEl::QuadTo(a, b) => out.quad_to(r(a), r(b)),
            kurbo::PathEl::CurveTo(a, b, c) => out.curve_to(r(a), r(b), r(c)),
            kurbo::PathEl::ClosePath => out.close_path(),
        }
    }
    out
}

// Why not the CLI or the UI: carrying a curve on past its end is arithmetic, and the CLI's
// replies round it away.
#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn an_end_carried_on_stays_on_its_circle() {
        let path = SvgPath::new("arc(0,0,100,100,0,60)").to_bezpath().unwrap();
        let seg = path.segments().next().unwrap();
        let longer = moved_end(seg, false, -20.0).unwrap();
        let end = longer.end();
        assert!((end.to_vec2().hypot() - 100.0).abs() < 1.0, "{end:?}");
        assert!(longer.arclen(0.1) > seg.arclen(0.1) + 15.0);
        let shorter = moved_end(seg, true, 20.0).unwrap();
        assert!((shorter.arclen(0.1) - (seg.arclen(0.1) - 20.0)).abs() < 0.5);
    }
}
