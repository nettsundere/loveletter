//! Two stroke ends that were drawn to meet and miss each other.
//!
//! A letter drawn in two strokes turns a corner where the end of one stroke
//! meets the end of the other: the bar of an е drawn apart from its bowl.
//! When the two ends lie a few units apart, the stroke that runs past the
//! other one shows its round end beside it, as a lump on the corner. The
//! same corner drawn in one stroke shows nothing.
//!
//! `junction_bumps` reads an end that lands on the body of another stroke.
//! Here two ends lie beside each other, and the outline bends one way all
//! round the lump, as it does round any round end. So this module reads the
//! skeletons instead: how far one stroke runs past the end of the other.
//!
//! It reports an end only when all of this holds:
//! - the two ends lie within [`LANDS`] of a pen width of each other, so they
//!   were drawn to meet;
//! - the other stroke ends on this stroke's centreline (within [`ON_LINE`]
//!   of a pen width), across it;
//! - this stroke runs on past that end by a pixel or more at 300 px per em,
//!   and by no more than [`MOST_PAST`] of a pen width;
//! - its end is drawn round, and the round end reaches out of the other
//!   stroke's ink with no ink beyond it.
//!
//! A stroke that runs half a pen width past the other shows its whole round
//! end, and reads as a bar that overhangs (the top of ∏, the bar of চ). A
//! longer one is a stub (the top of t over its bar). A stroke that leaves
//! another along its length is a branch (the arch of n out of its stem).
//! None of these is reported.

use kurbo::{BezPath, PathEl, PathSeg, Point, Vec2};

use crate::junction_bumps::{LANDS, distance_to, is_closed, segments, tidy, unit};
use crate::model::{Font, Glyph, SvgPath, Terminal};
use crate::review::{Finding, Severity};
use crate::{Error, ErrorCode, Result};

/// The largest display size that this pass looks at, in pixels per em (see
/// `junction_bumps`). A stroke that runs past an end by less than a pixel at
/// this size is not reported.
const DISPLAY_PX: f64 = 300.0;

/// Two strokes whose directions at their ends are closer to one line than
/// this (as the cosine of the angle between them, 40 degrees) do not make a
/// corner: one leaves the other along its length, or carries it on.
const ALONG: f64 = 0.77;

/// The furthest that a stroke runs past the end of another and still shows
/// a lump, as a fraction of the pen width. Up to here less than the round
/// end's half disc stands out, with no straight side, so it reads as a lump
/// and not as the end of a stroke. The lumps that this was set on run 0.24
/// to 0.32 of a pen width (the template's old ё and ә at 0.28, its ∃ and √
/// at 0.26). The shortest bar that a template overhangs on purpose runs
/// 0.38 (the bar of the Bengali চ), and most run 0.5.
const MOST_PAST: f64 = 0.33;

/// How far from this stroke's centreline the other stroke's end may lie, as
/// a fraction of the pen width. Further off, the two ends were not drawn to
/// one point.
const ON_LINE: f64 = 0.25;

/// A round end reaches between these fractions of the pen width past its
/// stroke's last point. Less is a cut end. More is other ink, which covers
/// the end.
const CAP_REACH: (f64, f64) = (0.25, 0.8);

/// One end of an open stroke: its point and the unit vector that points out
/// of the stroke there.
fn end_of(segs: &[PathSeg], at_start: bool) -> Option<(Point, Vec2)> {
    use kurbo::ParamCurve;
    let (first, last) = (segs.first()?, segs.last()?);
    if at_start {
        Some((
            first.start(),
            unit(first.start() - first.eval(0.02)).or_else(|| unit(first.start() - first.end()))?,
        ))
    } else {
        Some((
            last.end(),
            unit(last.end() - last.eval(0.98)).or_else(|| unit(last.end() - last.start()))?,
        ))
    }
}

/// The path with every coordinate rounded to a thousandth of a unit, so
/// that the fix shows no noise from the sum that moved its end.
fn rounded(path: &BezPath) -> BezPath {
    let r = |p: Point| Point::new((p.x * 1e3).round() / 1e3, (p.y * 1e3).round() / 1e3);
    BezPath::from_vec(
        path.elements()
            .iter()
            .map(|el| match *el {
                PathEl::MoveTo(p) => PathEl::MoveTo(r(p)),
                PathEl::LineTo(p) => PathEl::LineTo(r(p)),
                PathEl::QuadTo(a, p) => PathEl::QuadTo(r(a), r(p)),
                PathEl::CurveTo(a, b, p) => PathEl::CurveTo(r(a), r(b), r(p)),
                PathEl::ClosePath => PathEl::ClosePath,
            })
            .collect(),
    )
}

fn word(at_start: bool) -> &'static str {
    if at_start { "start" } else { "end" }
}

/// What the eye notices where two strokes' ends were drawn to meet and one
/// runs past the other: one remark per such end, with the command that
/// moves it onto the other end. `glyph` and `font` are in the frame that the
/// letters are drawn in (see `Font::upright`). A joined form, a natural
/// variant or a ligature is drawn from its letters, so the review reports
/// their drawing on the letters.
pub fn findings(font: &Font, glyph: &Glyph) -> Result<Vec<Finding>> {
    if glyph.strokes.len() < 2 || glyph.outline.is_empty() || glyph.baked {
        return Ok(Vec::new());
    }
    if crate::cursive::JoinForm::of_glyph(glyph).is_some()
        || crate::natural_variation::is_variant(font, &glyph.name)
        || !glyph.ligature_of.is_empty()
    {
        return Ok(Vec::new());
    }
    let pen = font.pen_of(glyph).width;
    if pen <= 0.0 {
        return Ok(Vec::new());
    }
    let px = f64::from(font.metrics.upm) / DISPLAY_PX;
    let skeletons: Vec<BezPath> = glyph
        .strokes
        .iter()
        .map(|s| s.skeleton.to_bezpath())
        .collect::<Result<_>>()?;
    let segs: Vec<Vec<PathSeg>> = skeletons.iter().map(segments).collect();
    // A stroke with ends that can meet: open, and longer than a dot.
    let has_ends = |i: usize| {
        use kurbo::Shape;
        let b = skeletons[i].bounding_box();
        !segs[i].is_empty() && !is_closed(&segs[i]) && b.width().max(b.height()) >= pen
    };
    let drawn = crate::expand::stroke_ends(glyph, font.style_of(glyph), &font.metrics)?;
    let edges = crate::apex::segments_of(&glyph.outline)?;
    let mut out = Vec::new();
    for (i, stroke) in glyph.strokes.iter().enumerate() {
        // A Han stroke's ends are shaped by its kind, and a foot that stands
        // under the bar that closes a box is drawn so.
        if !has_ends(i) || stroke.role.is_han() {
            continue;
        }
        for at_start in [true, false] {
            let Some((tip, outward)) = end_of(&segs[i], at_start) else {
                continue;
            };
            let terminal = drawn
                .get(i)
                .map(|r| if at_start { r.start } else { r.end }.terminal);
            if !matches!(terminal, Some(Terminal::Round | Terminal::Ball { .. })) {
                continue;
            }
            // The round end as the outline draws it: no cut, and no ink
            // beyond it.
            let Some(reach) = crate::apex::ray_to_edge(&edges, tip, outward)
                .filter(|r| (pen * CAP_REACH.0..=pen * CAP_REACH.1).contains(r))
            else {
                continue;
            };
            let top = tip + outward * reach;
            // The end of another stroke that this one runs past, the
            // furthest first.
            let mut worst: Option<(f64, usize, bool, Point)> = None;
            for j in (0..glyph.strokes.len()).filter(|j| *j != i && has_ends(*j)) {
                for other_at_start in [true, false] {
                    let Some((there, other_outward)) = end_of(&segs[j], other_at_start) else {
                        continue;
                    };
                    let past = (tip - there).dot(outward);
                    if tip.distance(there) > pen * LANDS
                        || !(px..=pen * MOST_PAST).contains(&past)
                        || outward.dot(other_outward).abs() > ALONG
                        || distance_to(&segs[i], there) > pen * ON_LINE
                        || distance_to(&segs[j], top) < pen * 0.5 + px
                    {
                        continue;
                    }
                    if worst.is_none_or(|(most, ..)| past > most) {
                        worst = Some((past, j, other_at_start, there));
                    }
                }
            }
            let Some((past, j, other_at_start, there)) = worst else {
                continue;
            };
            let other = &glyph.strokes[j].id;
            let mut strokes = glyph.strokes.clone();
            let moved = crate::outline_checks::shortened(&skeletons[i], at_start, there - tip);
            strokes[i].skeleton = SvgPath::from_bezpath(&rounded(&moved));
            let json = serde_json::to_string(&strokes)
                .map_err(|e| Error::new(ErrorCode::Internal, e.to_string()))?;
            out.push(Finding {
                code: "stroke_ends_miss".to_owned(),
                severity: Severity::Low,
                message: format!(
                    "`{}` shows a lump at ({}, {}): `{}`'s round {} runs {} units past `{other}`'s {} ({:.1} px at 300 px a em). The two ends lie {} units apart, so they were drawn to meet, and the round end stands out beside `{other}` where the outline should turn a corner",
                    glyph.name,
                    tidy(top.x),
                    tidy(top.y),
                    stroke.id,
                    word(at_start),
                    tidy(past),
                    word(other_at_start),
                    past / px,
                    tidy(tip.distance(there)),
                ),
                fix: format!(
                    "glyph set-skeleton {} --strokes '{json}' (`{}`'s {} moved onto `{other}`'s {} at ({}, {}), so the two strokes meet in one point)",
                    glyph.name,
                    stroke.id,
                    word(at_start),
                    word(other_at_start),
                    tidy(there.x),
                    tidy(there.y),
                ),
            });
        }
    }
    Ok(out)
}
