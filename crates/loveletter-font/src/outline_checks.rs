//! What the eye sees on a drawn outline that stem and counter measurements
//! miss: a step where an arm meets a stem, a chipped corner, a sliver of ink
//! or white, a stroke end poking through the bar that it should stop in,
//! and a mouth drawn narrower than its siblings' mouths. These are read off
//! the outline that the font ships, so the review names what a person would
//! circle on a proof.

use std::f64::consts::FRAC_PI_2;

use kurbo::{
    Affine, BezPath, Line, ParamCurve, ParamCurveArclen, ParamCurveDeriv, ParamCurveNearest,
    PathEl, PathSeg, Point, Shape, Vec2,
};

use crate::expand::effective_pen;
use crate::measure::{ink_runs_at_x, ink_runs_at_y};
use crate::model::{Font, Glyph, GlyphStatus, Pen, PenShape, SvgPath, Terminal};
use crate::review::{Finding, Severity};
use crate::{Error, ErrorCode, Result};

/// Curves are read as polygons this close to the curve, in units.
const FLATTEN: f64 = 0.25;
/// A vertex turning less than this is part of a curve, not a corner.
const QUIET_TURN: f64 = 8.0 * std::f64::consts::PI / 180.0;
/// Turning vertices closer than this along the outline are one corner.
const CORNER_MERGE: f64 = 1.5;
/// A corner turns at least this much.
const CORNER_TURN: f64 = 35.0 * std::f64::consts::PI / 180.0;
/// A point within a unit of a line is on it: the outline is refitted to a
/// quarter unit, so a difference of one unit comes from measuring, not from
/// drawing.
const ON_LINE: f64 = 1.0;
/// The smallest defect worth a remark, as a fraction of the em: a pixel at
/// 400 pixels to the em, where a proof is read.
const VISIBLE: f64 = 1.0 / 400.0;
/// The outline on both sides of a step runs within 15 degrees of parallel
/// (this is the cosine).
const PARALLEL: f64 = 0.966;
/// A jog between a convex and a concave corner, shorter than this fraction
/// of the pen width, is a step or a chip. Dusha Grotesk's steps were 0.06
/// of the pen width. A stroke end drawn past another (a bar's stub) has the
/// same corners and starts around 0.19, so the threshold sits between. A
/// slab serif's short sides are skipped by their position, not by their size.
const STEP_MAX: f64 = 0.15;
/// A convex corner sharper than this (an inside angle under 30 degrees)...
const SPIKE_TURN: f64 = 150.0 * std::f64::consts::PI / 180.0;
/// ...with both of its sides shorter than this fraction of the pen width is
/// a sliver. A miter's point has long sides.
const SPIKE_REACH: f64 = 0.5;
/// A contour smaller than a square of this fraction of the pen width is a
/// speck.
pub(crate) const SPECK: f64 = 0.25;
/// A contour whose mean thickness is under this fraction of the pen width
/// is a sliver: no stroke that the pen draws is that thin.
pub(crate) const THIN: f64 = 0.08;
/// A stroke end pokes through when it runs past the far edge of the stroke
/// that it stops on by more than a visible amount and less than this
/// fraction of the pen width. Further is a drawn extension (the bar of an
/// `f` or a `ѣ`), not an accident. Dusha Grotesk's stems poked 0.06 of the
/// pen width, and its `ѣ` bar runs on 0.19 by design.
const POKE_MAX: f64 = 0.15;
/// A mouth under this fraction of its siblings' mouths looks shut beside them.
const MOUTH_RATIO: f64 = 0.6;
/// White between two parts of one letter, narrower than this fraction of
/// the pen width, looks like a crack. Calibrated on Нефтяночка: every letter
/// that the owner accepted keeps at least 0.5 of the pen width (ы 0.53,
/// ю 0.68, М 0.73). The base pipe of its first wordmarks came within 1 unit
/// of a foot, and a cap came within 12 units of its flare stack. The
/// owner's "S and З look too connected" sat at 1.25 to 1.9 pen widths of
/// white beside a swollen drip. That was mass, not a crack, and no white
/// width alone separates it from letters that the owner kept.
const CROWDED: f64 = 0.35;

fn tidy(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

fn whole(v: f64) -> f64 {
    v.round() + 0.0
}

thread_local! {
    /// What every position that the checks report is taken through: nothing
    /// but while [`reporting_through`] runs.
    static REPORTED_THROUGH: std::cell::Cell<Affine> =
        const { std::cell::Cell::new(Affine::IDENTITY) };
}

/// Run `f` while every position that the checks report is taken through
/// `place`. A part checked where a glyph draws it is measured in that glyph,
/// and its positions are reported on the part's own drawing, where its fix
/// moves its strokes.
pub(crate) fn reporting_through<T>(place: Affine, f: impl FnOnce() -> T) -> T {
    let before = REPORTED_THROUGH.with(|r| r.replace(place));
    let out = f();
    REPORTED_THROUGH.with(|r| r.set(before));
    out
}

/// A position as the checks report it, in whole units.
fn shown_at(at: Point) -> (f64, f64) {
    let p = REPORTED_THROUGH.with(std::cell::Cell::get) * at;
    (whole(p.x), whole(p.y))
}

/// The outline's visible defects as review findings. `already` holds what
/// the review has reported, so a mouth that the aperture remark named is
/// not named twice.
pub(crate) fn findings(
    font: &Font,
    glyph: &Glyph,
    pen: f64,
    already: &[Finding],
    han: bool,
) -> Result<Vec<Finding>> {
    Ok(located(font, glyph, pen, already, han)?
        .into_iter()
        .map(|l| l.finding)
        .collect())
}

/// A finding of the outline checks and the points of the outline that it
/// was read at, in the glyph's own units: the two sides of ink for a crack,
/// one point for a step, a chip, a sliver or a poke, and none for a mouth.
#[derive(Debug, Clone)]
pub(crate) struct Located {
    pub(crate) finding: Finding,
    pub(crate) at: Vec<Point>,
}

/// [`findings`], each with the points that it was read at.
pub(crate) fn located(
    font: &Font,
    glyph: &Glyph,
    pen: f64,
    already: &[Finding],
    han: bool,
) -> Result<Vec<Located>> {
    // A placeholder is the template's sketch, not the font's drawing; the
    // review already reports that.
    if glyph.status == GlyphStatus::Placeholder {
        return Ok(Vec::new());
    }
    let name = &glyph.name;
    let path = outline_of(glyph)?;
    let rings = rings(&path);
    let skeletons = glyph
        .strokes
        .iter()
        .map(|s| s.skeleton.to_bezpath())
        .collect::<Result<Vec<_>>>()?;
    let mut out: Vec<Located> = Vec::new();

    // Pokes first: a poke also shows as a step, and its fix is exact.
    let pokes = pokes(font, glyph, &skeletons, &path, pen);
    let mut reported: Vec<Point> = Vec::new();
    for poke in &pokes {
        // A full head set down on a hairline bar runs past it by its own
        // width; the thin bar's junction is not a poke (see `thin_junction`).
        if han && thin_junction(glyph, font, &skeletons, poke.at, pen) {
            continue;
        }
        reported.push(poke.at);
        let stroke = &glyph.strokes[poke.stroke].id;
        let other = &glyph.strokes[poke.other].id;
        let mut strokes = glyph.strokes.clone();
        if poke.on_line {
            // The end sits on a line the font keeps (a cap height, the
            // baseline): the crossed stroke moves out to meet it.
            let slid = Affine::translate(-poke.back) * skeletons[poke.other].clone();
            strokes[poke.other].skeleton = SvgPath::from_bezpath(&slid);
        } else {
            let moved = shortened(&skeletons[poke.stroke], poke.at_start, poke.back);
            strokes[poke.stroke].skeleton = SvgPath::from_bezpath(&moved);
        }
        out.push(Located {
            at: vec![poke.at],
            finding: Finding {
                code: "stroke_pokes_through".into(),
                severity: Severity::Medium,
                message: format!(
                    "stroke `{stroke}` pokes {} units past the edge of `{other}`",
                    tidy(poke.excess)
                ),
                fix: format!(
                    "glyph set-skeleton {name} --strokes '{}'",
                    serde_json::to_string(&strokes)
                        .map_err(|e| Error::new(ErrorCode::Internal, e.to_string()))?
                ),
            },
        });
    }

    let serif_ends = serif_ends(font, glyph, &skeletons);
    let visible = f64::from(font.metrics.upm) * VISIBLE;
    for ring in &rings {
        // A speck or a thread: a whole contour that no pen stroke would leave.
        let across = if ring.area.abs() < (pen * SPECK).powi(2) {
            Some(ring.bbox.width().min(ring.bbox.height()))
        } else if 2.0 * ring.area.abs() / ring.perimeter < pen * THIN {
            Some(2.0 * ring.area.abs() / ring.perimeter)
        } else {
            None
        };
        if let Some(across) = across {
            let at = ring.bbox.center();
            let what = if ring.hole { "white" } else { "ink" };
            out.push(Located {
                at: vec![at],
                finding: Finding {
                    code: "outline_sliver".into(),
                    severity: Severity::Medium,
                    message: {
                        let (x, y) = shown_at(at);
                        format!(
                            "a sliver of {what} at ({x}, {y}), {} units across",
                            tidy(across)
                        )
                    },
                    fix: sliver_fix(glyph, &skeletons, at, pen, ring.hole),
                },
            });
            reported.push(at);
            continue;
        }
        let corners = corners(ring);
        let m = corners.len();
        if m < 2 {
            continue;
        }
        let gap = |a: &Corner, b: &Corner| (b.pos - a.pos).rem_euclid(ring.perimeter);
        let mut spikes = vec![false; m];
        for i in 0..m {
            let (prev, here, next) = (
                &corners[(i + m - 1) % m],
                &corners[i],
                &corners[(i + 1) % m],
            );
            let (before, after) = (gap(prev, here), gap(here, next));
            if here.turn > SPIKE_TURN
                && before.max(after) >= visible
                && before <= pen * SPIKE_REACH
                && after <= pen * SPIKE_REACH
            {
                spikes[i] = true;
                if near(&reported, here.at, pen) || near(&serif_ends, here.at, pen * 1.5) {
                    continue;
                }
                out.push(Located {
                    at: vec![here.at],
                    finding: Finding {
                        code: "outline_sliver".into(),
                        severity: Severity::Medium,
                        message: {
                            let (x, y) = shown_at(here.at);
                            format!(
                                "a spike {} units long sticks out at ({x}, {y})",
                                tidy((before + after) / 2.0)
                            )
                        },
                        fix: sliver_fix(glyph, &skeletons, here.at, pen, false),
                    },
                });
                reported.push(here.at);
            }
        }
        // A chip: a corner with a bite out of it, three corners turning
        // convex, concave, convex (or the reverse) inside a few units.
        let mut used = spikes.clone();
        if m >= 3 {
            for i in 0..m {
                let (a, b, c) = (&corners[i], &corners[(i + 1) % m], &corners[(i + 2) % m]);
                let span = gap(a, c);
                let depth = gap(a, b).min(gap(b, c));
                if used[i]
                    || used[(i + 1) % m]
                    || used[(i + 2) % m]
                    || a.turn.signum() != c.turn.signum()
                    || a.turn.signum() == b.turn.signum()
                    || span > pen * STEP_MAX
                    || depth < visible
                {
                    continue;
                }
                for k in 0..3 {
                    used[(i + k) % m] = true;
                }
                let at = b.at;
                if near(&reported, at, pen)
                    || near(&serif_ends, at, pen * 1.5)
                    || hairline_junction(han, glyph, font, &skeletons, at, pen)
                {
                    continue;
                }
                out.push(Located {
                    at: vec![at],
                    finding: Finding {
                        code: "outline_chip".into(),
                        severity: Severity::Medium,
                        message: {
                            let (x, y) = shown_at(at);
                            format!(
                                "the corner at ({x}, {y}) is chipped {} units deep",
                                tidy(depth)
                            )
                        },
                        fix: flush_fix(glyph, &skeletons, at, pen),
                    },
                });
                reported.push(at);
            }
        }
        // A step: the outline runs on in the same direction after a short
        // jog, one side a hair proud of the other. Where it turns away (a
        // bowl leaving its stem), the jog is the join, not a step.
        for i in 0..m {
            let j = (i + 1) % m;
            let (a, b) = (&corners[i], &corners[j]);
            let size = gap(a, b);
            if used[i]
                || used[j]
                || a.turn.signum() == b.turn.signum()
                || !(visible..=pen * STEP_MAX).contains(&size)
                || a.before.dot(b.after) < PARALLEL
            {
                continue;
            }
            let at = a.at.midpoint(b.at);
            if near(&reported, at, pen)
                || near(&serif_ends, at, pen * 1.5)
                || hairline_junction(han, glyph, font, &skeletons, at, pen)
            {
                continue;
            }
            let meeting = strokes_near(glyph, &skeletons, at, pen);
            let (x, y) = shown_at(at);
            let message = match meeting[..] {
                [a, b, ..] => format!(
                    "the outline steps {} units at ({x}, {y}) where `{a}` meets `{b}`",
                    tidy(size)
                ),
                _ => format!("the outline steps {} units at ({x}, {y})", tidy(size)),
            };
            out.push(Located {
                at: vec![at],
                finding: Finding {
                    code: "outline_step".into(),
                    severity: Severity::Medium,
                    message,
                    fix: flush_fix(glyph, &skeletons, at, pen),
                },
            });
            reported.push(at);
        }
    }

    if !already.iter().any(|f| f.code == "aperture_closed")
        && let Some(finding) = narrow_mouth(font, glyph, &path, pen)?
    {
        out.push(Located {
            finding,
            at: Vec::new(),
        });
    }

    // Two parts of the letter nearly touch, and the white between them looks
    // like a crack. A glyph built from components overlaps them where they
    // meet (a cedilla runs into its C), and the overlap renders as one ink.
    // So the white is read on the shape as it renders.
    let ink = if glyph.components.is_empty() {
        path.clone()
    } else {
        as_rendered(&path)
    };
    if let Some(c) = crate::crowding::narrowest_white(&ink, pen, pen * CROWDED)
        && !near(&reported, c.at, pen)
        && !hairline_junction(han, glyph, font, &skeletons, c.at, pen)
    {
        let meeting = strokes_near(glyph, &skeletons, c.a, pen)
            .into_iter()
            .chain(strokes_near(glyph, &skeletons, c.b, pen))
            .fold(Vec::<&str>::new(), |mut v, id| {
                if !v.contains(&id) {
                    v.push(id);
                }
                v
            });
        let (x, y) = shown_at(c.at);
        let fix = if let Some(fix) = in_component(glyph) {
            fix
        } else if glyph.strokes.is_empty() {
            format!("glyph set-outline {name} with the two sides at ({x}, {y}) drawn further apart")
        } else {
            match meeting[..] {
                [a, b, ..] => format!(
                    "glyph set-skeleton {name} with `{a}` and `{b}` drawn further apart at ({x}, {y})"
                ),
                _ => format!(
                    "glyph set-skeleton {name} with the strokes at ({x}, {y}) drawn further apart"
                ),
            }
        };
        out.push(Located {
            at: vec![c.a, c.b],
            finding: Finding {
            code: "self_crowding".into(),
            severity: Severity::Medium,
            message: format!(
                "two parts of `{name}` come within {} units of each other at ({x}, {y}), under {}% of the pen: the white reads as a crack",
                tidy(c.width),
                whole(CROWDED * 100.0)
            ),
            fix,
            },
        });
    }
    Ok(out)
}

fn near(points: &[Point], at: Point, within: f64) -> bool {
    points.iter().any(|p| (*p - at).hypot() < within)
}

/// Whether the glyph is drawn with a hairline face (Song or Kai). The pen
/// draws a 横 at a fraction of its width, so the jog or gap between two
/// strokes at a junction is the strokes' own width, not a step, a chip or a
/// crack. A sans keeps every finding that it had.
fn thin_face(han: bool, font: &Font, glyph: &Glyph) -> bool {
    han && crate::stroke_role::han_style(&font.pen_of(glyph)) != crate::stroke_role::HanStyle::Sans
}

/// Whether a junction at `at` is a natural hairline meeting: the face is a
/// hairline one (Song or Kai), and either two strokes meet there (their
/// unlike widths make the jog or gap) or the glyph is drawn from components
/// (whose junction is the components' own). A sans keeps every finding that
/// it had.
fn hairline_junction(
    han: bool,
    glyph: &Glyph,
    font: &Font,
    skeletons: &[BezPath],
    at: Point,
    pen: f64,
) -> bool {
    thin_face(han, font, glyph)
        && (!glyph.components.is_empty() || strokes_near(glyph, skeletons, at, pen).len() >= 2)
}

/// Whether a hairline stroke runs through `at`. Under a high-contrast nib, a
/// 横 (or a 折's level piece) is drawn at a fraction of the pen's width. The
/// jog or narrow white that its thin ink leaves at a junction is the
/// stroke's own width, not a step, a chip or a crack. A full-width stroke's
/// junction is still reported, so the sans keeps every finding that it had.
fn thin_junction(glyph: &Glyph, font: &Font, skeletons: &[BezPath], at: Point, pen: f64) -> bool {
    glyph
        .strokes
        .iter()
        .zip(skeletons)
        .any(|(stroke, skeleton)| {
            let drawn = effective_pen(glyph, stroke, font.style_of(glyph));
            skeleton.segments().any(|seg| {
                let near = seg.nearest(at, 1e-3);
                if near.distance_sq > pen * pen {
                    return false;
                }
                let Some(d) = direction(&seg, near.t) else {
                    return false;
                };
                drawn_half(&drawn, d) < pen * 0.375
            })
        })
}

/// Half the stroke's drawn width across its direction of travel `d`: the
/// pen's mark along the stroke's normal, or the brush's pressure, read off
/// how far `d` runs down the shade axis. That is enough to tell a hairline
/// 横 from a full 竖.
fn drawn_half(pen: &Pen, d: Vec2) -> f64 {
    if pen.shape == PenShape::Pointed {
        let (hairline, _) = pen.pressure().unwrap_or((1.0, 0.5));
        // A downstroke is full, a sideways run the hairline; the exact
        // ease does not matter here, only the two ends.
        let down = d.y.abs();
        return pen.width / 2.0 * (hairline + (1.0 - hairline) * down);
    }
    crate::stroke_role::pen_half_extent(pen, Vec2::new(-d.y, d.x))
}

/// One closed polygon of the outline, with the side its ink lies on.
pub(crate) struct Ring {
    pub(crate) points: Vec<Point>,
    /// Signed, positive counter-clockwise.
    pub(crate) area: f64,
    pub(crate) perimeter: f64,
    pub(crate) bbox: kurbo::Rect,
    /// White inside ink: a counter.
    pub(crate) hole: bool,
}

pub(crate) fn rings(path: &BezPath) -> Vec<Ring> {
    let mut polygons: Vec<Vec<Point>> = Vec::new();
    kurbo::flatten(path.elements().iter().copied(), FLATTEN, |el| match el {
        PathEl::MoveTo(p) => polygons.push(vec![p]),
        PathEl::LineTo(p) => {
            if let Some(poly) = polygons.last_mut()
                && poly.last().is_none_or(|q| (*q - p).hypot() > 1e-6)
            {
                poly.push(p);
            }
        }
        _ => {}
    });
    for poly in &mut polygons {
        while poly.len() > 1 && (poly[0] - poly[poly.len() - 1]).hypot() <= 1e-6 {
            poly.pop();
        }
    }
    polygons.retain(|p| p.len() >= 3);
    let mut rings: Vec<Ring> = polygons
        .iter()
        .map(|points| {
            let n = points.len();
            let mut area = 0.0;
            let mut perimeter = 0.0;
            for i in 0..n {
                let (a, b) = (points[i], points[(i + 1) % n]);
                area += a.x * b.y - b.x * a.y;
                perimeter += (b - a).hypot();
            }
            let bbox = points
                .iter()
                .fold(kurbo::Rect::from_points(points[0], points[0]), |r, p| {
                    r.union_pt(*p)
                });
            Ring {
                points: points.clone(),
                area: area / 2.0,
                perimeter,
                bbox,
                hole: false,
            }
        })
        .collect();
    // A counter lies wholly inside the ink around it. A contour that only
    // overlaps another (a part placed across a stem's foot, the ogonek of
    // į) has points outside it. So a ring is white when most of its points,
    // taken along it, are inside an odd number of the others. The one point
    // that it happens to start at does not decide.
    for i in 0..rings.len() {
        let n = rings[i].points.len();
        let probes = n.min(8);
        let inside_odd = (0..probes)
            .filter(|k| {
                let probe = rings[i].points[k * n / probes];
                (0..rings.len())
                    .filter(|&j| j != i && inside(&rings[j].points, probe))
                    .count()
                    % 2
                    == 1
            })
            .count();
        rings[i].hole = 2 * inside_odd > probes;
    }
    rings
}

/// Even-odd point in polygon.
pub(crate) fn inside(polygon: &[Point], p: Point) -> bool {
    let n = polygon.len();
    let mut odd = false;
    for i in 0..n {
        let (a, b) = (polygon[i], polygon[(i + 1) % n]);
        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x) {
            odd = !odd;
        }
    }
    odd
}

/// A place where the outline turns: `turn` in radians, positive where the
/// ink is convex; `pos` is how far along the outline it sits; `before` and
/// `after` are the directions the outline runs into and out of it.
struct Corner {
    at: Point,
    turn: f64,
    pos: f64,
    before: Vec2,
    after: Vec2,
}

/// A run of turning vertices close enough to read as one corner.
struct Cluster {
    turn: f64,
    sharpest: usize,
    first: usize,
    last: usize,
}

fn corners(ring: &Ring) -> Vec<Corner> {
    let points = &ring.points;
    let n = points.len();
    // Ink on the left of travel makes a left turn convex: an outer contour
    // run counter-clockwise, or a counter run clockwise.
    let convex = if (ring.area > 0.0) != ring.hole {
        1.0
    } else {
        -1.0
    };
    let mut pos = Vec::with_capacity(n);
    let mut along = 0.0;
    for i in 0..n {
        pos.push(along);
        along += (points[(i + 1) % n] - points[i]).hypot();
    }
    let edge_into = |i: usize| points[i] - points[(i + n - 1) % n];
    let turns: Vec<f64> = (0..n)
        .map(|i| {
            let before = edge_into(i);
            let after = edge_into((i + 1) % n);
            before.cross(after).atan2(before.dot(after)) * convex
        })
        .collect();
    // Start after the longest edge so no corner is cut in two by the seam.
    let start = (0..n)
        .max_by(|&a, &b| edge_into(a).hypot().total_cmp(&edge_into(b).hypot()))
        .unwrap_or(0);
    let mut out = Vec::new();
    let close = |c: Option<Cluster>, out: &mut Vec<Corner>| {
        if let Some(c) = c
            && c.turn.abs() >= CORNER_TURN
        {
            out.push(Corner {
                at: points[c.sharpest],
                turn: c.turn,
                pos: pos[c.sharpest],
                before: edge_into(c.first).normalize(),
                after: edge_into((c.last + 1) % n).normalize(),
            });
        }
    };
    let mut cluster: Option<Cluster> = None;
    for k in 0..n {
        let i = (start + k) % n;
        if turns[i].abs() < QUIET_TURN {
            continue;
        }
        cluster = match cluster {
            Some(mut c) if (pos[i] - pos[c.last]).rem_euclid(ring.perimeter) < CORNER_MERGE => {
                if turns[i].abs() > turns[c.sharpest].abs() {
                    c.sharpest = i;
                }
                c.turn += turns[i];
                c.last = i;
                Some(c)
            }
            other => {
                close(other, &mut out);
                Some(Cluster {
                    turn: turns[i],
                    sharpest: i,
                    first: i,
                    last: i,
                })
            }
        };
    }
    close(cluster, &mut out);
    out
}

/// Where strokes drawn with slab serifs end, and where an ornament stroke
/// (a flange, a beak, a cap drawn as its own short stroke) sits: their short
/// sides are drawn, not stepped.
fn serif_ends(font: &Font, glyph: &Glyph, skeletons: &[BezPath]) -> Vec<Point> {
    let default = font.style_of(glyph).rules.terminal_default;
    let mut out = Vec::new();
    for (stroke, skeleton) in glyph.strokes.iter().zip(skeletons) {
        let ornament = is_ornament(font, glyph, stroke, skeleton);
        for at_start in [true, false] {
            let terminal = if at_start { stroke.start } else { stroke.end }.unwrap_or(default);
            if (ornament || matches!(terminal, Terminal::Serif { .. }))
                && let Some((p, _)) = end_of(skeleton, at_start)
            {
                out.push(p);
            }
        }
    }
    out
}

/// A stroke shorter than three pen widths and drawn thinner than half the
/// pen width is an ornament drawn as a stroke: a flange, a beak, the cap on
/// a terminal. A bar ends across it and a stroke runs through it by design,
/// so neither is a poke nor a step. A short arm at full weight (Ъ's flag,
/// Ѣ's bar) is the letter's own stroke and can still poke.
fn is_ornament(
    font: &Font,
    glyph: &Glyph,
    stroke: &crate::model::Stroke,
    skeleton: &BezPath,
) -> bool {
    let pen = effective_pen(glyph, stroke, font.style_of(glyph)).width;
    let thickest = match &stroke.width {
        crate::model::WidthProfile::Uniform => 1.0,
        crate::model::WidthProfile::Keyframes { keys }
        | crate::model::WidthProfile::Pipeline { keys, .. } => {
            keys.iter().map(|(_, f)| *f).fold(0.0, f64::max)
        }
    };
    let length: f64 = skeleton.segments().map(|s| s.arclen(0.5)).sum();
    length < 3.0 * pen && thickest <= 0.5
}

/// The ids of the strokes whose skeletons pass within `reach` of `at`,
/// nearest first.
pub(crate) fn strokes_near<'a>(
    glyph: &'a Glyph,
    skeletons: &[BezPath],
    at: Point,
    reach: f64,
) -> Vec<&'a str> {
    let mut near: Vec<(f64, &str)> = glyph
        .strokes
        .iter()
        .zip(skeletons)
        .filter_map(|(stroke, skeleton)| {
            let d = skeleton
                .segments()
                .map(|seg| seg.nearest(at, 1e-3).distance_sq)
                .reduce(f64::min)?
                .sqrt();
            (d <= reach).then_some((d, stroke.id.as_str()))
        })
        .collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    near.into_iter().map(|(_, id)| id).collect()
}

fn sliver_fix(glyph: &Glyph, skeletons: &[BezPath], at: Point, pen: f64, hole: bool) -> String {
    let name = &glyph.name;
    let (x, y) = shown_at(at);
    if let Some(fix) = in_component(glyph) {
        return fix;
    }
    if glyph.strokes.is_empty() {
        return format!("glyph set-outline {name} without the sliver at ({x}, {y})");
    }
    let meeting = strokes_near(glyph, skeletons, at, pen);
    let which = match meeting[..] {
        [a, b, ..] => format!("`{a}` and `{b}`"),
        [a] => format!("`{a}`"),
        [] => format!("the strokes near ({x}, {y})"),
    };
    if hole {
        format!("glyph set-skeleton {name} with {which} either overlapping or clearly apart")
    } else {
        format!("glyph set-skeleton {name} with {which} overlapping by more than a sliver")
    }
}

/// The command that fixes a step or a chip at `at`.
fn flush_fix(glyph: &Glyph, skeletons: &[BezPath], at: Point, pen: f64) -> String {
    let name = &glyph.name;
    let (x, y) = shown_at(at);
    if let Some(fix) = in_component(glyph) {
        return fix;
    }
    if glyph.strokes.is_empty() {
        return format!("glyph set-outline {name} with the outline at ({x}, {y}) drawn straight");
    }
    match strokes_near(glyph, skeletons, at, pen)[..] {
        [a, b, ..] => format!(
            "glyph set-skeleton {name} with `{a}` ended flush on the edge of `{b}`, or both drawn with one pen"
        ),
        _ => format!("glyph set-skeleton {name} with the strokes near ({x}, {y}) meeting flush"),
    }
}

/// For a glyph drawn only from components, the base where the defect is
/// drawn. That base's own review names the strokes.
fn in_component(glyph: &Glyph) -> Option<String> {
    if !glyph.strokes.is_empty() || glyph.components.is_empty() {
        return None;
    }
    let mut bases: Vec<&str> = glyph.components.iter().map(|c| c.base.as_str()).collect();
    bases.dedup();
    Some(
        bases
            .iter()
            .map(|b| format!("glyph review {b}"))
            .collect::<Vec<_>>()
            .join(", "),
    )
}

/// The unit direction a path runs at `t` on `seg`.
fn direction(seg: &PathSeg, t: f64) -> Option<Vec2> {
    let mut d = seg.to_cubic().deriv().eval(t).to_vec2();
    if d.hypot() < 1e-9 {
        d = seg.eval((t + 0.01).min(1.0)) - seg.eval((t - 0.01).max(0.0));
    }
    (d.hypot() > 1e-9).then(|| d.normalize())
}

/// A skeleton's end and the direction pointing out of the stroke there.
fn end_of(skeleton: &BezPath, at_start: bool) -> Option<(Point, Vec2)> {
    if at_start {
        let seg = skeleton.segments().next()?;
        Some((seg.start(), -direction(&seg, 0.0)?))
    } else {
        let seg = skeleton.segments().last()?;
        Some((seg.end(), direction(&seg, 1.0)?))
    }
}

/// The skeleton with one end moved by `by`, and the control point beside it
/// moved with it, so the stroke leaves in the same direction.
pub(crate) fn shortened(skeleton: &BezPath, at_start: bool, by: Vec2) -> BezPath {
    let mut elements = skeleton.elements().to_vec();
    if at_start {
        if let Some(PathEl::MoveTo(p)) = elements.first_mut() {
            *p += by;
        }
        if let Some(PathEl::CurveTo(c, _, _) | PathEl::QuadTo(c, _)) = elements.get_mut(1) {
            *c += by;
        }
    } else {
        let last = elements
            .iter()
            .rposition(|e| !matches!(e, PathEl::ClosePath))
            .unwrap_or(0);
        match elements.get_mut(last) {
            Some(PathEl::CurveTo(_, c, p)) => {
                *c += by;
                *p += by;
            }
            Some(PathEl::QuadTo(_, p) | PathEl::LineTo(p) | PathEl::MoveTo(p)) => *p += by,
            _ => {}
        }
    }
    BezPath::from_vec(elements)
}

struct Poke {
    stroke: usize,
    at_start: bool,
    other: usize,
    excess: f64,
    /// The end's move that makes it flush.
    back: Vec2,
    at: Point,
    /// The end sits on one of the font's lines, so the other stroke moves.
    on_line: bool,
}

/// Stroke ends that cross the stroke they stop on and come out the other
/// side by a sliver. Measured on the outline, along the ending stroke: how
/// far ink runs past the crossing through the stroke itself, compared with
/// how far the crossed stroke's own ink runs beside it.
fn pokes(font: &Font, glyph: &Glyph, skeletons: &[BezPath], path: &BezPath, pen: f64) -> Vec<Poke> {
    let default = font.style_of(glyph).rules.terminal_default;
    let visible = f64::from(font.metrics.upm) * VISIBLE;
    let mut out = Vec::new();
    let ornaments: Vec<bool> = glyph
        .strokes
        .iter()
        .zip(skeletons)
        .map(|(s, k)| is_ornament(font, glyph, s, k))
        .collect();
    for (i, stroke) in glyph.strokes.iter().enumerate() {
        if ornaments[i] {
            continue;
        }
        let own_half = effective_pen(glyph, stroke, font.style_of(glyph)).width / 2.0;
        for at_start in [true, false] {
            let terminal = if at_start { stroke.start } else { stroke.end }.unwrap_or(default);
            if matches!(terminal, Terminal::Serif { .. }) {
                continue;
            }
            let Some((p, d)) = end_of(&skeletons[i], at_start) else {
                continue;
            };
            let line = Line::new(p - d * pen, p);
            let mut crossing: Option<(f64, usize, Point, Vec2)> = None;
            for (j, other) in skeletons.iter().enumerate() {
                if j == i || ornaments[j] {
                    continue;
                }
                for seg in other.segments() {
                    for hit in seg.intersect_line(line) {
                        if !(0.0..=1.0).contains(&hit.segment_t) {
                            continue;
                        }
                        let Some(along) = direction(&seg, hit.segment_t) else {
                            continue;
                        };
                        // Roughly across: a stroke running along another
                        // is a join, not an end on a bar.
                        if d.cross(along).abs() < 0.7 {
                            continue;
                        }
                        let c = line.eval(hit.line_t);
                        let s = (p - c).hypot();
                        if crossing.is_none_or(|b| s < b.0) {
                            crossing = Some((s, j, c, along));
                        }
                    }
                }
            }
            let Some((_, j, c, along)) = crossing else {
                continue;
            };
            // A frame with the crossing at the origin and the stroke's end
            // straight up.
            let frame = Affine::rotate(FRAC_PI_2 - d.atan2()) * Affine::translate(-c.to_vec2());
            let seen = frame * path.clone();
            let Some(reach) = run_top(&seen, Point::ZERO) else {
                continue;
            };
            let mut edge: Option<f64> = None;
            for side in [1.0, -1.0] {
                let probe = c + along * side * (own_half + pen * 0.35);
                let Some((q, beside)) = skeletons[j]
                    .segments()
                    .map(|seg| {
                        let t = seg.nearest(probe, 1e-3).t;
                        (seg.eval(t), direction(&seg, t))
                    })
                    .min_by(|a, b| (a.0 - probe).hypot().total_cmp(&(b.0 - probe).hypot()))
                else {
                    continue;
                };
                // The crossed stroke stops before it gets beside this one,
                // or bends there (a bowl leaving its bar), so its edge
                // beside this one is no guide to its edge at the crossing.
                if (q - probe).hypot() > pen * 0.5
                    || beside.is_none_or(|b| b.dot(along).abs() < 0.98)
                {
                    continue;
                }
                let q = frame * q;
                if let Some(top) = run_top(&seen, q) {
                    let e = top - q.y;
                    edge = Some(edge.map_or(e, |x: f64| x.max(e)));
                }
            }
            let Some(edge) = edge else {
                continue;
            };
            let excess = reach - edge;
            if (visible..=pen * POKE_MAX).contains(&excess) {
                out.push(Poke {
                    stroke: i,
                    at_start,
                    other: j,
                    excess,
                    back: -d * excess,
                    at: p,
                    on_line: on_a_line(font, p, d),
                });
            }
        }
    }
    out
}

/// An upright stroke ending on the baseline, x-height, cap height,
/// ascender or descender.
fn on_a_line(font: &Font, p: Point, d: Vec2) -> bool {
    let m = &font.metrics;
    d.y.abs() > 0.9
        && [0.0, m.x_height, m.cap_height, m.ascender, m.descender]
            .iter()
            .any(|line| (p.y - line).abs() <= ON_LINE)
}

/// The top of the ink run through `at` along the vertical line there.
fn run_top(path: &BezPath, at: Point) -> Option<f64> {
    ink_runs_at_x(path, at.x)
        .into_iter()
        .find(|(a, b)| *a <= at.y + 0.5 && at.y - 0.5 <= *b)
        .map(|(_, b)| b)
}

/// The narrowest white passage from a side of the glyph into a counter
/// open to that side, in units: between two runs of ink on a column near
/// the side, where the white at that height reaches the side and meets ink
/// inward. `None` when no side is open.
fn mouth(path: &BezPath, pen: f64) -> Option<f64> {
    let bbox = path.bounding_box();
    if bbox.width() <= 2.0 * pen {
        return None;
    }
    let deepest = (bbox.width() / 2.0).min(pen * 2.5);
    let mut narrowest: Option<f64> = None;
    for right in [true, false] {
        let mut depth = pen * 0.1;
        while depth <= deepest {
            let x = if right {
                bbox.x1 - depth
            } else {
                bbox.x0 + depth
            };
            for pair in ink_runs_at_x(path, x).windows(2) {
                let (low, high) = (pair[0].1, pair[1].0);
                let across = ink_runs_at_y(path, (low + high) / 2.0);
                let outward = across
                    .iter()
                    .any(|(a, b)| if right { *b > x } else { *a < x });
                // Ink inward, and a pen of white before it: a mouth leads
                // into a counter, a nook beside a knob does not.
                let inward = across
                    .iter()
                    .filter(|(a, b)| if right { *b < x } else { *a > x })
                    .map(|(a, b)| if right { x - b } else { a - x })
                    .reduce(f64::min)
                    .is_some_and(|white| white >= pen);
                if !outward && inward {
                    narrowest = Some(narrowest.map_or(high - low, |n| n.min(high - low)));
                }
            }
            depth += pen * 0.1;
        }
    }
    narrowest
}

/// Open letters that share a mouth's shape and size, so that each is
/// compared with its own kind: an `e`'s eye is narrower than a `c`'s by design,
/// and a capital's mouth is not a lowercase one scaled.
const MOUTH_FAMILIES: &[&[char]] = &[
    &['c', '\u{441}'],
    &['C', '\u{421}'],
    &['e', '\u{435}', '\u{451}'],
    &['s', '\u{455}'],
    &['S', '\u{405}'],
    &['a', '\u{430}'],
    &['G'],
    &['\u{44D}'],
    &['\u{42D}'],
    &['\u{437}'],
    &['\u{417}', '3'],
];

fn family_of(glyph: &Glyph) -> Option<&'static [char]> {
    MOUTH_FAMILIES
        .iter()
        .copied()
        .find(|family| glyph.unicodes.iter().any(|c| family.contains(c)))
}

/// The outline as a renderer fills it: overlapping contours as one shape,
/// counters still holes.
fn as_rendered(path: &BezPath) -> BezPath {
    let mut out = BezPath::new();
    for polygon in crate::expand::union(std::slice::from_ref(path), 0.05) {
        for ring in polygon {
            let mut points = ring.iter().map(|p| kurbo::Point::new(p[0], p[1]));
            if let Some(first) = points.next() {
                out.move_to(first);
                points.for_each(|p| out.line_to(p));
                out.close_path();
            }
        }
    }
    out
}

pub(crate) fn outline_of(glyph: &Glyph) -> Result<BezPath> {
    let mut path = BezPath::new();
    for c in &glyph.outline {
        path.extend(c.path.to_bezpath()?);
    }
    Ok(path)
}

/// An open letter whose mouth nearly shuts: narrower than half the pen, so
/// the white is thinner than the ink around it, or far narrower than the
/// same letter's in the font's other scripts (the `е` shut beside an open
/// `e`).
fn narrow_mouth(font: &Font, glyph: &Glyph, path: &BezPath, pen: f64) -> Result<Option<Finding>> {
    let Some(family) = family_of(glyph) else {
        return Ok(None);
    };
    if glyph.outline.is_empty() {
        return Ok(None);
    }
    // Measured on the letter's body: the dots of ё stand apart from it, and
    // they are no part of its mouth (see `measure::letter_body`).
    let Some(own) = mouth(&crate::measure::letter_body(path), pen) else {
        return Ok(None);
    };
    let name = &glyph.name;
    // The runnable fix when strokes drive the glyph: open the mouth by the
    // white it lacks, in the x-heights `glyph aperture` takes (a mouth read
    // centre to centre grows as its white does). A baked glyph is drawn by hand.
    let fix = |target: f64| {
        if glyph.baked || glyph.strokes.is_empty() {
            format!("glyph set-skeleton {name} with the terminals drawn further apart")
        } else {
            let by = ((target - own) / font.metrics.x_height.max(1.0) * 100.0).ceil() / 100.0;
            format!("glyph aperture {name} --by {}", by.max(0.01))
        }
    };
    if own < pen * 0.5 {
        return Ok(Some(Finding {
            code: "mouth_narrow".into(),
            severity: Severity::Medium,
            message: format!(
                "the mouth of `{name}` opens {} units, less than half the pen's {}",
                tidy(own),
                tidy(pen)
            ),
            fix: fix(pen * 0.5),
        }));
    }
    let mut siblings = Vec::new();
    for other in font.ordered_glyphs() {
        if other.name == glyph.name
            || other.outline.is_empty()
            || !other.unicodes.iter().any(|c| family.contains(c))
        {
            continue;
        }
        let other_pen = other.pen_under(&font.style_of(other).pen).width;
        if let Some(m) = mouth(&crate::measure::letter_body(&outline_of(other)?), other_pen) {
            siblings.push(m);
        }
    }
    if siblings.is_empty() {
        return Ok(None);
    }
    siblings.sort_by(f64::total_cmp);
    let median = siblings[siblings.len() / 2];
    if own >= median * MOUTH_RATIO {
        return Ok(None);
    }
    Ok(Some(Finding {
        code: "mouth_narrow".into(),
        severity: Severity::Medium,
        message: format!(
            "the mouth of `{name}` opens {} units where the same letter elsewhere in the font opens {}",
            tidy(own),
            tidy(median)
        ),
        fix: fix(median),
    }))
}

/// A stroke end deeper than this fraction of the pen width inside a counter
/// is drawn that way on purpose (a Q's tail starting inside its bowl). A
/// hand that ran a lead-in past the bowl stops within this depth.
const END_IN_COUNTER_MAX: f64 = 0.25;
/// A stroke end at this fraction of the pen width from a counter's edge, or
/// inside the counter, is checked: its own ink (a round cap) reaches in from
/// there. An end further out is on the stroke that closes the counter. What
/// its cap adds on the far side is how any stroke leaves a stem.
const END_NEAR_COUNTER: f64 = 0.25;

/// Stroke ends that stop in a counter that the glyph's other strokes close,
/// instead of on the stroke that closes it. An example is the o's lead-in,
/// run to the inner edge of its bowl. Its end then shows inside the counter:
/// a dot of ink where a pointed pen's hairline ends round, and in a word,
/// the join into it.
///
/// The check reads the ink:
/// - the counter is the hole that the outline has with that stroke left out;
/// - the end sits in that hole, or within its own cap of the hole's edge;
/// - the stroke comes into the counter from outside (a stroke wholly inside
///   one, the c of ©, the bar of a θ, is drawn that way);
/// - the amount is how far the glyph's ink reaches into that counter beside
///   the end.
///
/// The fix ends the stroke on the skeleton of the stroke that it should stop on.
pub(crate) fn ends_in_counter(font: &Font, glyph: &Glyph, pen: f64) -> Result<Vec<Finding>> {
    let mut out = Vec::new();
    if glyph.status == GlyphStatus::Placeholder || glyph.baked || glyph.strokes.len() < 2 {
        return Ok(out);
    }
    let name = &glyph.name;
    let path = outline_of(glyph)?;
    let holes: Vec<Ring> = rings(&path).into_iter().filter(|r| r.hole).collect();
    if holes.is_empty() {
        return Ok(out);
    }
    let skeletons = glyph
        .strokes
        .iter()
        .map(|s| s.skeleton.to_bezpath())
        .collect::<Result<Vec<_>>>()?;
    let visible = f64::from(font.metrics.upm) * VISIBLE;
    let options = crate::expand::ExpandOptions::default();
    // The strokes that the pen writes the letter with, dots left out: the
    // first is the one that a join enters by, the last the one it leaves by.
    let writing: Vec<usize> = (0..glyph.strokes.len())
        .filter(|&i| {
            let b = skeletons[i].bounding_box();
            b.width().max(b.height()) >= pen
        })
        .collect();
    let first_writing = writing.first().copied().unwrap_or(usize::MAX);
    let last_writing = writing.last().copied().unwrap_or(usize::MAX);
    for (i, stroke) in glyph.strokes.iter().enumerate() {
        if is_ornament(font, glyph, stroke, &skeletons[i]) {
            continue;
        }
        let samples: Vec<Point> = skeletons[i]
            .segments()
            .flat_map(|seg| (0..=16).map(move |k| seg.eval(f64::from(k) / 16.0)))
            .collect();
        // The counters the other strokes close.
        let mut without = glyph.clone();
        without.strokes.remove(i);
        let Ok(outline) = crate::expand::expand_in(font, &without, &options) else {
            continue;
        };
        let mut rest = BezPath::new();
        for c in &outline {
            rest.extend(c.path.to_bezpath()?);
        }
        let counters: Vec<Ring> = rings(&rest).into_iter().filter(|r| r.hole).collect();
        if counters.is_empty() {
            continue;
        }
        for at_start in [true, false] {
            let Some((p, _)) = end_of(&skeletons[i], at_start) else {
                continue;
            };
            // The end sits in the counter, or near enough its edge for the
            // end's own ink (a cap half a pen across) to reach in.
            let Some(counter) = counters.iter().find(|r| {
                inside(&r.points, p) || polygon_distance(&r.points, p) <= pen * END_NEAR_COUNTER
            }) else {
                continue;
            };
            let depth = if inside(&counter.points, p) {
                polygon_distance(&counter.points, p)
            } else {
                0.0
            };
            if depth > pen * END_IN_COUNTER_MAX
                || samples.iter().all(|q| inside(&counter.points, *q))
            {
                continue;
            }
            // How far the ink reaches in: the glyph's own counter edge near
            // the end, measured from the counter as the other strokes draw it.
            let reach = holes
                .iter()
                .flat_map(|h| h.points.iter())
                .filter(|q| (**q - p).hypot() <= pen * 1.5 && inside(&counter.points, **q))
                .map(|q| polygon_distance(&counter.points, *q))
                .fold(0.0, f64::max);
            if reach < visible {
                continue;
            }
            // The stroke that it should stop on: the nearest other skeleton.
            let Some((j, q)) = skeletons
                .iter()
                .enumerate()
                .filter(|(j, _)| *j != i)
                .filter_map(|(j, k)| {
                    k.segments()
                        .map(|seg| {
                            let n = seg.nearest(p, 1e-3);
                            (n.distance_sq, seg.eval(n.t))
                        })
                        .min_by(|a, b| a.0.total_cmp(&b.0))
                        .map(|(d, q)| (d, j, q))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .map(|(_, j, q)| (j, q))
            else {
                continue;
            };
            let mut strokes = glyph.strokes.clone();
            strokes[i].skeleton = SvgPath::from_bezpath(&shortened(&skeletons[i], at_start, q - p));
            let which = if at_start { "starts" } else { "ends" };
            // In a joined font the join into the letter ends where its
            // lead-in ends, and the join out of it starts where its lead-out
            // starts: there, inside the counter.
            let joined = crate::cursive::is_joined(font) && crate::cursive::joinable(glyph);
            let shows = if joined && !at_start && i == first_writing {
                "a join into it ends there, inside the counter"
            } else if joined && at_start && i == last_writing {
                "a join out of it starts there, inside the counter"
            } else {
                "the end shows inside the counter"
            };
            out.push(Finding {
                code: "stroke_end_in_counter".into(),
                severity: Severity::Medium,
                message: format!(
                    "stroke `{}` {which} {} units inside the counter instead of on `{}`: {shows}",
                    stroke.id,
                    tidy(reach),
                    glyph.strokes[j].id
                ),
                fix: format!(
                    "glyph set-skeleton {name} --strokes '{}'",
                    serde_json::to_string(&strokes)
                        .map_err(|e| Error::new(ErrorCode::Internal, e.to_string()))?
                ),
            });
        }
    }
    Ok(out)
}

/// The distance from `p` to the nearest edge of a polygon.
fn polygon_distance(polygon: &[Point], p: Point) -> f64 {
    let n = polygon.len();
    (0..n)
        .map(|i| {
            let (a, b) = (polygon[i], polygon[(i + 1) % n]);
            let ab = b - a;
            let len2 = ab.hypot2();
            let t = if len2 > 1e-12 {
                ((p - a).dot(ab) / len2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            (p - (a + ab * t)).hypot()
        })
        .fold(f64::INFINITY, f64::min)
}

// Why not the CLI or the UI: moves up to the CLI: `glyph set-outline` (or `batch --ops`) can
// draw each baked defect, and `glyph review` names it; the CLI tests check a template glyph
// and one broken copy so far.
#[cfg(test)]
mod tests {
    //! Defects are drawn as baked outlines, so they stay defects whatever the
    //! expander learns to tidy.
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::model::{Contour, Join, Metrics, Pen, PenShape, Stroke, StrokeRole};
    use crate::review::review_glyph;

    fn stroke(id: &str, d: &str) -> Stroke {
        Stroke {
            flourish: None,
            id: id.into(),
            role: StrokeRole::Stem,
            skeleton: SvgPath::new(d),
            start: None,
            end: None,
            width: Default::default(),
        }
    }

    /// Put the glyph in the font, its outline drawn from its strokes unless
    /// it is baked, and review it.
    fn reviewed(font: &mut Font, mut glyph: Glyph) -> Vec<Finding> {
        glyph.status = GlyphStatus::Derived;
        let name = glyph.name.clone();
        let expand = !glyph.baked && !glyph.strokes.is_empty();
        font.insert_glyph(glyph);
        if expand {
            let outline = crate::expand::expand_named(font, &name, &Default::default()).unwrap();
            font.glyph_mut(&name).unwrap().outline = outline;
        }
        let glyph = font.glyph(&name).unwrap().clone();
        review_glyph(font, &glyph).unwrap()
    }

    fn drawn(name: &str, unicodes: Vec<char>, strokes: Vec<Stroke>) -> Glyph {
        let mut glyph = Glyph::new(name, unicodes, 600.0);
        glyph.strokes = strokes;
        glyph
    }

    /// The glyph with this outline baked in over its strokes.
    fn baked(mut glyph: Glyph, d: &str) -> Glyph {
        glyph.outline = vec![Contour {
            path: SvgPath::new(d),
        }];
        glyph.baked = !glyph.strokes.is_empty();
        glyph
    }

    fn outlined(name: &str, unicodes: Vec<char>, d: &str) -> Glyph {
        baked(Glyph::new(name, unicodes, 600.0), d)
    }

    fn coded<'a>(findings: &'a [Finding], code: &str) -> Vec<&'a Finding> {
        findings.iter().filter(|f| f.code == code).collect()
    }

    const SEEN: [&str; 5] = [
        "outline_step",
        "outline_chip",
        "outline_sliver",
        "stroke_pokes_through",
        "mouth_narrow",
    ];

    fn seen(findings: &[Finding]) -> Vec<&Finding> {
        findings
            .iter()
            .filter(|f| SEEN.contains(&f.code.as_str()))
            .collect()
    }

    fn strokes_in(fix: &str) -> Vec<Stroke> {
        let (_, json) = fix.split_once("--strokes '").unwrap();
        serde_json::from_str(json.trim_end_matches('\'')).unwrap()
    }

    /// Dusha Grotesk's Т, as the owner found it: a pen 128 wide with 0.24
    /// contrast draws the bar 97.28 thick, so a bar centred at 643.7 tops
    /// out at 692.34 while the stem runs on to the cap height at 700.
    fn dusha_te(bar_y: f64) -> Glyph {
        let flat = Some(Terminal::Flat { angle_deg: 90.0 });
        let mut stem = stroke("stem", "M249,700 L249,0");
        stem.start = flat;
        stem.end = flat;
        let mut arm = stroke("arm", &format!("M29,{bar_y} L469,{bar_y}"));
        arm.role = StrokeRole::Arm;
        arm.start = flat;
        arm.end = flat;
        let mut glyph = drawn("Te-cy", vec!['\u{422}'], vec![stem, arm]);
        glyph.pen = Some(Pen {
            shape: PenShape::Ellipse,
            width: 128.0,
            contrast: 0.24,
            angle_deg: 0.0,
            join: Join::Miter,
            speed: 0.0,
            hairline: None,
            shade: None,
        });
        glyph
    }

    /// The Т's outline: the stem 128 wide, the bar 97.28 deep about `bar_y`.
    fn dusha_te_outline(bar_y: f64) -> String {
        let (low, high) = (bar_y - 48.64, bar_y + 48.64);
        if high >= 700.0 {
            format!("M185,0 L313,0 L313,{low} L469,{low} L469,700 L29,700 L29,{low} L185,{low} Z")
        } else {
            format!(
                "M185,0 L313,0 L313,{low} L469,{low} L469,{high} L313,{high} L313,700 L185,700 L185,{high} L29,{high} L29,{low} L185,{low} Z"
            )
        }
    }

    #[test]
    fn a_stem_poking_through_its_bar_is_named_with_the_amount_and_a_fix() {
        let mut font = Font::new("T", "R", Metrics::default());
        let findings = reviewed(&mut font, baked(dusha_te(643.7), &dusha_te_outline(643.7)));
        let [poke] = coded(&findings, "stroke_pokes_through")[..] else {
            panic!("one poke: {findings:?}");
        };
        assert_eq!(
            poke.message,
            "stroke `stem` pokes 7.7 units past the edge of `arm`"
        );
        assert_eq!(poke.severity, Severity::Medium);
        // The stem ends on the cap height, so the bar moves up to meet it.
        let fixed = strokes_in(&poke.fix);
        let arm = fixed[1].skeleton.to_bezpath().unwrap();
        let y = arm.segments().next().unwrap().start().y;
        assert!((y - 651.36).abs() < 0.05, "bar moved to {y}");
        assert_eq!(fixed[0], dusha_te(643.7).strokes[0]);
        // The same jog is not named twice.
        assert!(coded(&findings, "outline_step").is_empty(), "{findings:?}");
    }

    #[test]
    fn a_bar_flush_with_the_stem_end_is_quiet() {
        let mut font = Font::new("T", "R", Metrics::default());
        let findings = reviewed(
            &mut font,
            baked(dusha_te(651.36), &dusha_te_outline(651.36)),
        );
        assert!(seen(&findings).is_empty(), "{findings:?}");
        // Drawn by the expander, whatever it does at the join, the bar that
        // the fix asks for leaves nothing to report.
        let findings = reviewed(&mut font, dusha_te(651.36));
        assert!(seen(&findings).is_empty(), "{findings:?}");
    }

    #[test]
    fn a_stem_end_off_the_lines_is_shortened_instead() {
        let mut font = Font::new("T", "R", Metrics::default());
        // A foot 72 deep about 300, the stem 80 wide ending at 256, off
        // every line: 8 below the foot.
        let glyph = drawn(
            "t",
            vec![],
            vec![
                stroke("stem", "M 200 600 L 200 256"),
                stroke("foot", "M 60 300 L 400 300"),
            ],
        );
        let findings = reviewed(
            &mut font,
            baked(
                glyph.clone(),
                "M60,264 L160,264 L160,256 L240,256 L240,264 L400,264 L400,336 L240,336 L240,600 L160,600 L160,336 L60,336 Z",
            ),
        );
        let [poke] = coded(&findings, "stroke_pokes_through")[..] else {
            panic!("one poke: {findings:?}");
        };
        assert_eq!(
            poke.message,
            "stroke `stem` pokes 8 units past the edge of `foot`"
        );
        let fixed = strokes_in(&poke.fix);
        assert_eq!(fixed[1], glyph.strokes[1]);
        let stem = fixed[0].skeleton.to_bezpath().unwrap();
        let end = stem.segments().last().unwrap().end();
        assert!((end - Point::new(200.0, 264.0)).hypot() < 1e-9, "{end:?}");
        // Ended there, the outline is flush.
        let mut after = glyph;
        after.strokes = fixed;
        let findings = reviewed(
            &mut font,
            baked(
                after,
                "M60,264 L400,264 L400,336 L240,336 L240,600 L160,600 L160,336 L60,336 Z",
            ),
        );
        assert!(seen(&findings).is_empty(), "{findings:?}");
    }

    #[test]
    fn a_crossbar_drawn_past_its_stem_is_design_not_a_poke() {
        let mut font = Font::new("T", "R", Metrics::default());
        // The bar of an `f` runs a pen past the stem on purpose.
        let glyph = drawn(
            "f",
            vec![],
            vec![
                stroke("stem", "M 200 0 L 200 600"),
                stroke("bar", "M 100 460 L 400 460"),
            ],
        );
        let findings = reviewed(&mut font, glyph);
        assert!(seen(&findings).is_empty(), "{findings:?}");
    }

    #[test]
    fn an_arm_short_of_the_stem_top_leaves_a_step() {
        let mut font = Font::new("T", "R", Metrics::default());
        // The arm starts at the stem's right edge, centred 40 under its top:
        // 72 deep, its top is 4 short of the stem's.
        let strokes = vec![
            stroke("stem", "M 100 0 L 100 500"),
            stroke("arm", "M 140 460 L 300 460"),
        ];
        let step = baked(
            drawn("gamma", vec![], strokes.clone()),
            "M60,0 L140,0 L140,424 L300,424 L300,496 L140,496 L140,500 L60,500 Z",
        );
        let findings = reviewed(&mut font, step);
        let [step] = coded(&findings, "outline_step")[..] else {
            panic!("one step: {findings:?}");
        };
        assert_eq!(
            step.message,
            "the outline steps 4 units at (140, 498) where `arm` meets `stem`"
        );
        assert_eq!(step.severity, Severity::Medium);
        assert!(step.fix.starts_with("glyph set-skeleton gamma"), "{step:?}");

        let flush = baked(
            drawn("gamma", vec![], strokes),
            "M60,0 L140,0 L140,428 L300,428 L300,500 L60,500 Z",
        );
        let findings = reviewed(&mut font, flush);
        assert!(seen(&findings).is_empty(), "{findings:?}");
    }

    #[test]
    fn a_chipped_corner_is_a_step_in_an_outline_alone() {
        let mut font = Font::new("T", "R", Metrics::default());
        let chipped = outlined(
            "box",
            vec![],
            "M 0 0 L 300 0 L 300 294 L 294 294 L 294 300 L 0 300 Z",
        );
        let findings = reviewed(&mut font, chipped);
        let [chip] = coded(&findings, "outline_chip")[..] else {
            panic!("one chip: {findings:?}");
        };
        assert_eq!(
            chip.message,
            "the corner at (294, 294) is chipped 6 units deep"
        );
        assert_eq!(
            chip.fix,
            "glyph set-outline box with the outline at (294, 294) drawn straight"
        );
        assert!(coded(&findings, "outline_step").is_empty(), "{findings:?}");

        let square = outlined("box", vec![], "M 0 0 L 300 0 L 300 300 L 0 300 Z");
        let findings = reviewed(&mut font, square);
        assert!(seen(&findings).is_empty(), "{findings:?}");
    }

    #[test]
    fn specks_and_spikes_are_slivers() {
        let mut font = Font::new("T", "R", Metrics::default());
        let speck = outlined(
            "box",
            vec![],
            "M 0 0 L 300 0 L 300 300 L 0 300 Z M 400 100 L 405 100 L 405 105 L 400 105 Z",
        );
        let findings = reviewed(&mut font, speck);
        let [sliver] = coded(&findings, "outline_sliver")[..] else {
            panic!("one sliver: {findings:?}");
        };
        assert_eq!(
            sliver.message,
            "a sliver of ink at (403, 103), 5 units across"
        );

        // A pinhole of white left where two strokes nearly meet.
        let pinhole = outlined(
            "box",
            vec![],
            "M 0 0 L 300 0 L 300 300 L 0 300 Z M 100 100 L 100 104 L 104 104 L 104 100 Z",
        );
        let findings = reviewed(&mut font, pinhole);
        let [sliver] = coded(&findings, "outline_sliver")[..] else {
            panic!("one sliver: {findings:?}");
        };
        assert!(
            sliver
                .message
                .starts_with("a sliver of white at (102, 102)"),
            "{sliver:?}"
        );

        // A thin spike off the top edge.
        let spike = outlined(
            "box",
            vec![],
            "M 0 0 L 300 0 L 300 300 L 152 300 L 150 330 L 148 300 L 0 300 Z",
        );
        let findings = reviewed(&mut font, spike);
        let slivers = coded(&findings, "outline_sliver");
        assert_eq!(slivers.len(), 1, "{findings:?}");
        assert!(
            slivers[0]
                .message
                .starts_with("a spike 30.1 units long sticks out at (150, 330)"),
            "{slivers:?}"
        );
        assert!(coded(&findings, "outline_step").is_empty(), "{findings:?}");
    }

    #[test]
    fn round_and_rectangular_pens_draw_clean_letters() {
        for shape in [PenShape::Ellipse, PenShape::Round, PenShape::Rect] {
            let mut font = Font::new("T", "R", Metrics::default());
            font.style.pen.shape = shape;
            let o = drawn(
                "o",
                vec!['o'],
                vec![stroke(
                    "bowl",
                    "M 300 40 C 184 40 90 134 90 250 C 90 366 184 460 300 460 C 416 460 510 366 510 250 C 510 134 416 40 300 40 Z",
                )],
            );
            let findings = reviewed(&mut font, o);
            assert!(seen(&findings).is_empty(), "{shape:?}: {findings:?}");
            let h = drawn(
                "h",
                vec!['h'],
                vec![
                    stroke("stem", "M 100 0 L 100 700"),
                    stroke(
                        "arch",
                        "M 100 400 C 150 470 200 500 280 500 C 380 500 420 440 420 360 L 420 0",
                    ),
                ],
            );
            let findings = reviewed(&mut font, h);
            assert!(seen(&findings).is_empty(), "{shape:?}: {findings:?}");
        }
    }

    #[test]
    fn a_small_slab_serif_is_drawn_not_stepped() {
        let mut font = Font::new("T", "R", Metrics::default());
        let serif = Some(Terminal::Serif {
            reach: 0.15,
            depth: 0.2,
        });
        let mut stem = stroke("stem", "M 200 0 L 200 700");
        stem.start = serif;
        stem.end = serif;
        let findings = reviewed(&mut font, drawn("I", vec!['I'], vec![stem]));
        assert!(seen(&findings).is_empty(), "{findings:?}");
    }

    /// A squared `c` 80 thick with lips on the right, its mouth between
    /// `low` and `high`.
    fn squared_c(name: &str, unicode: char, low: f64, high: f64) -> Glyph {
        outlined(
            name,
            vec![unicode],
            &format!(
                "M0,0 L400,0 L400,{low} L320,{low} L320,80 L80,80 L80,320 L320,320 L320,{high} L400,{high} L400,400 L0,400 Z"
            ),
        )
    }

    #[test]
    fn a_mouth_nearly_shut_is_named_against_the_pen() {
        let mut font = Font::new("T", "R", Metrics::default());
        let findings = reviewed(&mut font, squared_c("c", 'c', 185.0, 215.0));
        let [narrow] = coded(&findings, "mouth_narrow")[..] else {
            panic!("one mouth remark: {findings:?}");
        };
        assert_eq!(
            narrow.message,
            "the mouth of `c` opens 30 units, less than half the pen's 80"
        );
        assert_eq!(
            narrow.fix,
            "glyph set-skeleton c with the terminals drawn further apart"
        );
        let findings = reviewed(&mut font, squared_c("c", 'c', 120.0, 280.0));
        assert!(seen(&findings).is_empty(), "{findings:?}");
    }

    #[test]
    fn a_drawn_mouth_nearly_shut_gets_the_aperture_command_that_opens_it() {
        let mut font = Font::new("T", "R", Metrics::default());
        // The squared `c` drawn by a pen: its lips end 30 units apart.
        let bowl = stroke(
            "bowl",
            "M 360 185 L 360 40 L 40 40 L 40 360 L 360 360 L 360 215",
        );
        let findings = reviewed(&mut font, drawn("c", vec!['c'], vec![bowl]));
        let Some(narrow) = coded(&findings, "mouth_narrow").into_iter().next() else {
            panic!("a mouth remark: {findings:?}");
        };
        assert!(
            narrow.fix.starts_with("glyph aperture c --by "),
            "{}",
            narrow.fix
        );
        let by: f64 = narrow.fix.rsplit(' ').next().unwrap().parse().unwrap();
        assert!(by > 0.0, "{}", narrow.fix);
    }

    #[test]
    fn a_mouth_is_read_against_the_same_letter_in_another_script() {
        let mut font = Font::new("T", "R", Metrics::default());
        reviewed(&mut font, squared_c("c", 'c', 120.0, 280.0));
        let findings = reviewed(&mut font, squared_c("es-cy", '\u{441}', 170.0, 230.0));
        let [narrow] = coded(&findings, "mouth_narrow")[..] else {
            panic!("one mouth remark: {findings:?}");
        };
        assert_eq!(
            narrow.message,
            "the mouth of `es-cy` opens 60 units where the same letter elsewhere in the font opens 160"
        );
        // A different letter is no sibling: an `s`'s mouth is its own.
        let findings = reviewed(&mut font, squared_c("s", 's', 170.0, 230.0));
        assert!(coded(&findings, "mouth_narrow").is_empty(), "{findings:?}");
    }

    fn keyframed(mut s: Stroke, factor: f64) -> Stroke {
        s.width = crate::model::WidthProfile::Keyframes {
            keys: vec![(0.0, factor), (1.0, factor)],
        };
        s
    }

    #[test]
    fn a_thin_beak_across_a_bar_end_is_drawn_not_a_poke() {
        // Нефтяночка's T: the bar ends on two beaks drawn as thin strokes;
        // measured against a beak's centreline, the bar seemed to poke 10.1.
        let mut font = Font::new("T", "R", Metrics::default());
        let flat = Some(Terminal::Flat { angle_deg: 90.0 });
        let mut bar = stroke("bar", "M24,672.4 L544,672.4");
        bar.role = StrokeRole::Crossbar;
        bar.start = flat;
        bar.end = flat;
        let serif = Some(Terminal::Serif {
            reach: 0.42,
            depth: 0.22,
        });
        let mut stem = stroke("stem", "M284,700 L284,0");
        stem.start = serif;
        stem.end = serif;
        let mut glyph = drawn(
            "T",
            vec!['T'],
            vec![
                bar,
                stem,
                keyframed(stroke("bar-start-beak", "M34.1,700 L34.1,603.4"), 0.22),
                keyframed(stroke("bar-end-beak", "M533.9,700 L533.9,603.4"), 0.22),
            ],
        );
        glyph.pen = Some(Pen {
            shape: PenShape::Ellipse,
            width: 92.0,
            contrast: 0.4,
            angle_deg: 12.0,
            join: Join::Round,
            speed: 0.0,
            hairline: None,
            shade: None,
        });
        let findings = reviewed(&mut font, glyph);
        assert!(
            coded(&findings, "stroke_pokes_through").is_empty(),
            "{findings:?}"
        );
        assert!(coded(&findings, "outline_step").is_empty(), "{findings:?}");
    }

    #[test]
    fn a_short_arm_at_full_weight_still_pokes() {
        // Dusha Grotesk's Ъ: its flag is short but drawn with the pen, so
        // the stem poking 7.7 past it is the letter's own defect.
        let mut font = Font::new("T", "R", Metrics::default());
        let mut te = dusha_te(643.7);
        te.name = "Hardsign-cy".into();
        te.unicodes = vec!['\u{42a}'];
        if let Some(arm) = te.strokes.iter_mut().find(|s| s.id == "arm") {
            arm.skeleton = SvgPath::new("M50,643.7 L249,643.7");
            arm.start = None;
            arm.end = None;
        }
        // Baked as the owner's font has it: the expander now keeps such a
        // join flush, the outline on disk does not.
        let te = baked(
            te,
            "M185,0 L313,0 L313,700 L185,700 L185,692.34 L50,692.34 L50,595.06 L185,595.06 Z",
        );
        let findings = reviewed(&mut font, te);
        assert_eq!(
            coded(&findings, "stroke_pokes_through").len(),
            1,
            "{findings:?}"
        );
    }

    #[test]
    fn an_arm_stopping_just_short_of_its_stem_is_a_crack_and_a_clean_letter_is_quiet() {
        let mut font = Font::new("T", "R", Metrics::default());
        let cracked = outlined(
            "k",
            vec!['k'],
            "M0,0 L80,0 L80,500 L0,500 Z M88,200 L400,200 L400,280 L88,280 Z",
        );
        let findings = reviewed(&mut font, cracked);
        let [crack] = coded(&findings, "self_crowding")[..] else {
            panic!("one crack: {findings:?}");
        };
        assert!(
            crack.message.contains("within 8 units"),
            "{}",
            crack.message
        );
        assert!(
            crack.fix.starts_with("glyph set-outline k"),
            "{}",
            crack.fix
        );
        let apart = outlined(
            "k",
            vec!['k'],
            "M0,0 L80,0 L80,500 L0,500 Z M160,200 L400,200 L400,280 L160,280 Z",
        );
        assert!(coded(&reviewed(&mut font, apart), "self_crowding").is_empty());
    }

    #[test]
    fn a_bowls_side_and_a_junction_are_no_stem_but_a_baked_stem_off_the_pen_is() {
        // Why here: the CLI reviews whole template letters, where a stem
        // and its bowl stand together. What counts as a stem is decided on
        // strokes drawn one at a time.
        let mut font = Font::new("T", "R", Metrics::default());
        // A b: a stem with a bowl that joins it at the top and the foot.
        // Its curved side is wider than the pen on any scan, and where
        // the bowl runs along the stem the two read as one: neither is a
        // stem off the pen.
        let b = drawn(
            "b",
            vec!['b'],
            vec![
                stroke("stem", "M100,0 L100,700"),
                stroke(
                    "bowl",
                    "M100,480 C300,480 420,400 420,250 C420,100 300,20 100,20",
                ),
            ],
        );
        let findings = reviewed(&mut font, b);
        assert!(coded(&findings, "stem_off_pen").is_empty(), "{findings:?}");
        // A Y: two diagonals into a stem; the legs cut by the scan read
        // wide, the stem below reads as the pen.
        let y = drawn(
            "Y",
            vec!['Y'],
            vec![
                stroke("stem", "M300,0 L300,350"),
                stroke("left", "M40,700 L300,350"),
                stroke("right", "M560,700 L300,350"),
            ],
        );
        let findings = reviewed(&mut font, y);
        assert!(coded(&findings, "stem_off_pen").is_empty(), "{findings:?}");
        // A baked l whose stem was drawn at 120 under a pen of 80 is one.
        let l = baked(
            drawn("l", vec!['l'], vec![stroke("stem", "M100,0 L100,700")]),
            "M40,0 L160,0 L160,700 L40,700 Z",
        );
        let findings = reviewed(&mut font, l);
        assert_eq!(coded(&findings, "stem_off_pen").len(), 1, "{findings:?}");
    }

    #[test]
    fn crossing_diagonals_are_no_stem_to_weigh() {
        // A scan through an X's crossing reads a width that is no stem.
        let mut font = Font::new("T", "R", Metrics::default());
        let x = drawn(
            "X",
            vec!['X'],
            vec![stroke("a", "M40,0 L560,700"), stroke("b", "M40,700 L560,0")],
        );
        let findings = reviewed(&mut font, x);
        assert!(coded(&findings, "stem_off_pen").is_empty(), "{findings:?}");
    }
}
