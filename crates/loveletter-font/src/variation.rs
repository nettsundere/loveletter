//! Draw the masters and make them compatible. Every master is the same set
//! of skeletons, expanded with the master's own style. The union step cannot
//! promise the same point structure twice. So before a variable build, every
//! contour of every master is resampled to one structure, matched to the
//! default master's.

use std::collections::BTreeMap;

use kurbo::{BezPath, ParamCurve, ParamCurveArclen, PathSeg, Point, Shape};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::expand::{ExpandOptions, expand_with_style};
use crate::model::{Contour, Font, Glyph, Master, Pen, StrokeRules, Style, SvgPath, Terminal};
use crate::{Error, ErrorCode, Result};

/// A glyph the masters cannot interpolate, and why.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Incompatible {
    pub glyph: String,
    pub master: String,
    pub reason: String,
}

/// The font drawn with `style` in place of its own: the same skeletons, with
/// every derived glyph expanded again. A glyph with a pen of its own keeps
/// that pen, scaled with the new weight.
fn drawn_with_style(font: &Font, style: &Style) -> Result<Font> {
    drawn_with(font, style, &ExpandOptions::default())
}

/// `drawn_with_style`, expanded with `opts`.
fn drawn_with(font: &Font, style: &Style, opts: &ExpandOptions) -> Result<Font> {
    let mut drawn = font.clone();
    drawn.style = style.clone();
    // Scale every pen first, then draw every glyph. So a part placed in a
    // glyph (the `O` of `Ø`, the `E` under `É`) is drawn at the new weight,
    // with its own pen already scaled.
    let ratio = pen_ratio(font.style.pen.width, style);
    for glyph in drawn.glyphs.values_mut() {
        scale_own_pen(glyph, ratio);
    }
    let mut outlines = Vec::new();
    for glyph in drawn.glyphs.values() {
        // A generated terminal symbol is generated again at this pen.
        let terminal = crate::terminal::redrawn(font, glyph, style)?;
        if let Some(outline) =
            terminal.map_or_else(|| redrawn(&drawn, glyph, style, opts), |o| Ok(Some(o)))?
        {
            outlines.push((glyph.name.clone(), outline));
        }
    }
    for (name, outline) in outlines {
        drawn.glyph_mut(&name)?.outline = outline;
    }
    Ok(drawn)
}

fn pen_ratio(own_pen_width: f64, style: &Style) -> f64 {
    style.pen.width / own_pen_width.max(1e-9)
}

fn scale_own_pen(glyph: &mut Glyph, ratio: f64) {
    if glyph.baked {
        return;
    }
    if let Some(pen) = glyph.pen.as_mut() {
        pen.width *= ratio;
    }
}

/// The outline of `glyph` drawn with `style`, its parts taken from `font`:
/// `None` for a baked glyph, which keeps its outline, and for one with
/// nothing to draw from.
fn redrawn(
    font: &Font,
    glyph: &Glyph,
    style: &Style,
    opts: &ExpandOptions,
) -> Result<Option<Vec<Contour>>> {
    if glyph.baked || (glyph.strokes.is_empty() && glyph.components.is_empty()) {
        return Ok(None);
    }
    expand_with_style(font, glyph, style, opts).map(Some)
}

/// One glyph as loveletter draws it at `location`: the same skeleton,
/// expanded with the style interpolated there. The result equals what
/// `interpolate` gives for that glyph, without expanding the rest of the font
/// again. An editor that shows one glyph calls this on every move of a
/// slider.
pub fn interpolate_glyph(
    font: &Font,
    glyph: &Glyph,
    location: &BTreeMap<String, f64>,
) -> Result<Glyph> {
    let style = interpolated_style(font, location);
    let mut drawn = glyph.clone();
    scale_own_pen(&mut drawn, pen_ratio(font.style.pen.width, &style));
    let terminal = crate::terminal::redrawn(font, glyph, &style)?;
    if let Some(outline) = terminal.map_or_else(
        || redrawn(font, &drawn, &style, &ExpandOptions::default()),
        |o| Ok(Some(o)),
    )? {
        drawn.outline = outline;
    }
    Ok(drawn)
}

/// The font drawn as `master`: the same skeletons, with the master's style.
pub fn master_font(font: &Font, master: &Master) -> Result<Font> {
    let mut drawn = drawn_with_style(font, &master.style)?;
    drawn.info.style_name = master.name.clone();
    Ok(drawn)
}

/// The sources of a variable build: the font at its own style, then every
/// master. In each source, every stroke is drawn as its own contours. Merged
/// outlines change their contours where strokes meet at one weight and not
/// at another (the dots of `ä` touch in a bold, and the parts of `%` run
/// together). Overlapping contours, one set for each stroke, keep one
/// structure at every weight, and a renderer fills the overlaps as one shape.
pub fn variable_sources(font: &Font) -> Result<Vec<Font>> {
    let opts = ExpandOptions {
        merge_strokes: false,
        ..ExpandOptions::default()
    };
    let mut sources = vec![drawn_with(font, &font.style, &opts)?];
    for master in &font.masters {
        let mut drawn = drawn_with(font, &master.style, &opts)?;
        drawn.info.style_name = master.name.clone();
        sources.push(drawn);
    }
    Ok(sources)
}

/// The font drawn at `location` on its axes: the skeletons re-expanded with
/// the style interpolated there, the way `master_font` draws a named master.
/// `location` may name any point between the masters, not just one of them.
pub fn interpolate(font: &Font, location: &BTreeMap<String, f64>) -> Result<Font> {
    drawn_with_style(font, &interpolated_style(font, location))
}

/// Whether `location` is the font's own point on its axes: every axis at
/// its default (a missing axis counts as its default). At that point the
/// font is drawn as it is, and an editor edits its skeletons. Anywhere else,
/// the drawing is an interpolation.
pub fn is_default_location(font: &Font, location: &BTreeMap<String, f64>) -> bool {
    font.axes.iter().all(|axis| {
        location
            .get(&axis.name)
            .is_none_or(|v| (v - axis.default).abs() < 1e-9)
    })
}

/// The style at `location`, interpolated between the masters that bracket
/// each axis. A missing axis falls back to its default and a value outside
/// the axis is clamped. At a master's exact location the result is that
/// master's style; at every axis's default it is the font's own style.
pub fn interpolated_style(font: &Font, location: &BTreeMap<String, f64>) -> Style {
    if font.axes.is_empty() {
        return font.style.clone();
    }
    // The default master sits at every axis's default, drawn with the font's
    // own style.
    let mut points: Vec<(BTreeMap<String, f64>, Style)> =
        Vec::with_capacity(font.masters.len() + 1);
    points.push((font.default_location(), font.style.clone()));
    for master in &font.masters {
        points.push((master.location.clone(), master.style.clone()));
    }
    let target: BTreeMap<String, f64> = font
        .axes
        .iter()
        .map(|axis| {
            let value = location
                .get(&axis.name)
                .copied()
                .unwrap_or(axis.default)
                .clamp(axis.minimum, axis.maximum);
            (axis.name.clone(), value)
        })
        .collect();

    // One interpolated style per axis. A font with a single axis gets that
    // axis's own interpolation. With several axes, the styles are averaged.
    let mut styles: Vec<Style> = Vec::with_capacity(font.axes.len());
    for axis in &font.axes {
        let x = target[&axis.name];
        let mut lower: Option<(f64, &Style)> = None;
        let mut upper: Option<(f64, &Style)> = None;
        for (loc, style) in &points {
            let v = loc.get(&axis.name).copied().unwrap_or(axis.default);
            if v <= x && lower.is_none_or(|(lv, _)| v >= lv) {
                lower = Some((v, style));
            }
            if v >= x && upper.is_none_or(|(uv, _)| v <= uv) {
                upper = Some((v, style));
            }
        }
        styles.push(match (lower, upper) {
            (Some((lv, lo)), Some((uv, hi))) if uv > lv => {
                let t = ((x - lv) / (uv - lv)).clamp(0.0, 1.0);
                lerp_style(lo, hi, t)
            }
            (Some((_, lo)), _) => lo.clone(),
            (None, Some((_, hi))) => hi.clone(),
            (None, None) => font.style.clone(),
        });
    }
    average_styles(&styles)
}

/// The average of the per-axis styles: numeric fields are averaged, enum
/// fields come from the first. One style passes through unchanged.
fn average_styles(styles: &[Style]) -> Style {
    match styles {
        [] => Style::default(),
        [one] => one.clone(),
        many => {
            let n = many.len() as f64;
            let mean = |f: fn(&Style) -> f64| many.iter().map(f).sum::<f64>() / n;
            Style {
                pen: Pen {
                    shape: many[0].pen.shape,
                    width: mean(|s| s.pen.width),
                    contrast: mean(|s| s.pen.contrast),
                    angle_deg: mean(|s| s.pen.angle_deg),
                    join: many[0].pen.join,
                    speed: mean(|s| s.pen.speed),
                    hairline: many[0].pen.hairline,
                    shade: many[0].pen.shade,
                },
                rules: StrokeRules {
                    terminal_default: many[0].rules.terminal_default,
                    stem_scale: mean(|s| s.rules.stem_scale),
                    hairline_ratio: mean(|s| s.rules.hairline_ratio),
                    overshoot: mean(|s| s.rules.overshoot),
                    join_thinning: mean(|s| s.rules.join_thinning),
                    serifs: many[0].rules.serifs,
                    overshoot_zones: many[0].rules.overshoot_zones,
                    ink_traps: many[0].rules.ink_traps,
                    narrow_where_crowded: many[0].rules.narrow_where_crowded,
                    apex: many[0].rules.apex,
                },
            }
        }
    }
}

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

fn lerp_pen(a: &Pen, b: &Pen, t: f64) -> Pen {
    Pen {
        shape: if t < 0.5 { a.shape } else { b.shape },
        width: lerp(a.width, b.width, t),
        contrast: lerp(a.contrast, b.contrast, t),
        angle_deg: lerp(a.angle_deg, b.angle_deg, t),
        join: if t < 0.5 { a.join } else { b.join },
        speed: lerp(a.speed, b.speed, t),
        hairline: lerp_some(a.hairline, b.hairline, t),
        shade: lerp_some(a.shade, b.shade, t),
    }
}

/// Blend two optional numbers when both are given. Otherwise the nearer
/// side's number is used (a pointed pen's hairline exists only on a pointed
/// pen).
fn lerp_some(a: Option<f64>, b: Option<f64>, t: f64) -> Option<f64> {
    match (a, b) {
        (Some(x), Some(y)) => Some(lerp(x, y, t)),
        _ if t < 0.5 => a,
        _ => b,
    }
}

fn lerp_terminal(a: &Terminal, b: &Terminal, t: f64) -> Terminal {
    match (a, b) {
        (Terminal::Flat { angle_deg: x }, Terminal::Flat { angle_deg: y }) => Terminal::Flat {
            angle_deg: lerp(*x, *y, t),
        },
        (Terminal::Ball { scale: x }, Terminal::Ball { scale: y }) => Terminal::Ball {
            scale: lerp(*x, *y, t),
        },
        (
            Terminal::Serif {
                reach: r0,
                depth: d0,
            },
            Terminal::Serif {
                reach: r1,
                depth: d1,
            },
        ) => Terminal::Serif {
            reach: lerp(*r0, *r1, t),
            depth: lerp(*d0, *d1, t),
        },
        (
            Terminal::BracketedSerif {
                reach: r0,
                depth: d0,
                bracket: b0,
            },
            Terminal::BracketedSerif {
                reach: r1,
                depth: d1,
                bracket: b1,
            },
        ) => Terminal::BracketedSerif {
            reach: lerp(*r0, *r1, t),
            depth: lerp(*d0, *d1, t),
            bracket: lerp(*b0, *b1, t),
        },
        (
            Terminal::WedgeSerif {
                reach: r0,
                depth: d0,
            },
            Terminal::WedgeSerif {
                reach: r1,
                depth: d1,
            },
        ) => Terminal::WedgeSerif {
            reach: lerp(*r0, *r1, t),
            depth: lerp(*d0, *d1, t),
        },
        (
            Terminal::Beak {
                reach: r0,
                depth: d0,
                side,
            },
            Terminal::Beak {
                reach: r1,
                depth: d1,
                side: other,
            },
        ) if side == other => Terminal::Beak {
            reach: lerp(*r0, *r1, t),
            depth: lerp(*d0, *d1, t),
            side: *side,
        },
        (
            Terminal::Flare {
                scale: s0,
                length: l0,
            },
            Terminal::Flare {
                scale: s1,
                length: l1,
            },
        ) => Terminal::Flare {
            scale: lerp(*s0, *s1, t),
            length: lerp(*l0, *l1, t),
        },
        _ => {
            if t < 0.5 {
                *a
            } else {
                *b
            }
        }
    }
}

fn lerp_rules(a: &StrokeRules, b: &StrokeRules, t: f64) -> StrokeRules {
    StrokeRules {
        terminal_default: lerp_terminal(&a.terminal_default, &b.terminal_default, t),
        stem_scale: lerp(a.stem_scale, b.stem_scale, t),
        hairline_ratio: lerp(a.hairline_ratio, b.hairline_ratio, t),
        overshoot: lerp(a.overshoot, b.overshoot, t),
        join_thinning: lerp(a.join_thinning, b.join_thinning, t),
        // Where serifs go is a choice, not a quantity, so the nearer master's
        // choice is used.
        serifs: if t < 0.5 { a.serifs } else { b.serifs },
        overshoot_zones: lerp_zones(a, b, t),
        ink_traps: if t < 0.5 { a.ink_traps } else { b.ink_traps },
        narrow_where_crowded: if t < 0.5 {
            a.narrow_where_crowded
        } else {
            b.narrow_where_crowded
        },
        apex: if t < 0.5 { a.apex } else { b.apex },
    }
}

/// Each zone's overshoot, interpolated between the masters' overshoots. A
/// master without zones overshoots every line by its one number.
fn lerp_zones(a: &StrokeRules, b: &StrokeRules, t: f64) -> Option<crate::model::OvershootZones> {
    if a.overshoot_zones.is_none() && b.overshoot_zones.is_none() {
        return None;
    }
    let mut zones = crate::model::OvershootZones::default();
    for zone in crate::model::Zone::ALL {
        let set = |r: &StrokeRules| r.overshoot_zones.and_then(|z| z.get(zone));
        if set(a).is_some() || set(b).is_some() {
            zones.set(
                zone,
                Some(lerp(a.overshoot_at(zone), b.overshoot_at(zone), t)),
            );
        }
    }
    Some(zones)
}

fn lerp_style(a: &Style, b: &Style, t: f64) -> Style {
    Style {
        pen: lerp_pen(&a.pen, &b.pen, t),
        rules: lerp_rules(&a.rules, &b.rules, t),
    }
}

/// The name every surface uses for the font's own style, next to the masters.
pub const DEFAULT_MASTER: &str = "Default";

/// The font drawn as the master called `name`; `Default` (or the font's own
/// style name) is the font as it is. The error for a missing master names
/// it in plain words.
pub fn drawn_as(font: &Font, name: &str) -> Result<Font> {
    if name == DEFAULT_MASTER || name == font.info.style_name {
        return Ok(font.clone());
    }
    match font.masters.iter().find(|m| m.name == name) {
        Some(master) => master_font(font, master),
        None => {
            let known: Vec<&str> = std::iter::once(DEFAULT_MASTER)
                .chain(font.masters.iter().map(|m| m.name.as_str()))
                .collect();
            Err(
                Error::new(ErrorCode::NotFound, format!("no master called `{name}`"))
                    .with_hint(format!("The masters are: {}.", known.join(", ")))
                    .with_detail("master", name),
            )
        }
    }
}

/// Give every master the default's point structure, glyph by glyph.
///
/// Contours are paired in drawing order. A counter that closes in one master
/// (or opens in one, where the stroke runs into itself) is kept there as a
/// hole shrunk to a point inside the ink, so the counter closes smoothly
/// along the axis instead of breaking the glyph. Glyphs that still cannot be
/// paired (a part that is missing, a hole whose point would fall outside the
/// ink) are left alone and reported.
pub fn match_structures(fonts: &mut [Font]) -> Result<Vec<Incompatible>> {
    let mut problems = Vec::new();
    let Some(default) = fonts.first() else {
        return Ok(problems);
    };
    let names: Vec<String> = default.glyph_order.clone();
    for name in names {
        let mut sources: Vec<Vec<BezPath>> = Vec::with_capacity(fonts.len());
        let mut missing = false;
        for font in fonts.iter() {
            match font.glyphs.get(&name) {
                Some(g) => sources.push(normalised_contours(&g.outline)?),
                None => {
                    if sources.is_empty() {
                        break;
                    }
                    problems.push(Incompatible {
                        glyph: name.clone(),
                        master: font.info.style_name.clone(),
                        reason: "glyph missing".into(),
                    });
                    missing = true;
                }
            }
        }
        if missing || sources.len() != fonts.len() {
            continue;
        }
        // A sliver of a counter this thin, enclosed where a heavy stroke runs
        // into itself, counts as ink: it may be filled rather than paired.
        let sliver = 0.012 * f64::from(fonts[0].metrics.upm);
        let slots = match pair_contours(&sources, sliver) {
            Ok(slots) => slots,
            Err((k, reason)) => {
                problems.push(Incompatible {
                    glyph: name.clone(),
                    master: fonts[k].info.style_name.clone(),
                    reason,
                });
                continue;
            }
        };
        let mut outlines: Vec<Vec<Contour>> = vec![Vec::new(); fonts.len()];
        for slot in &slots {
            for (k, path) in compatible_contour(slot).into_iter().enumerate() {
                outlines[k].push(Contour {
                    path: SvgPath::from_bezpath(&path),
                });
            }
        }
        for (font, outline) in fonts.iter_mut().zip(outlines) {
            if let Some(g) = font.glyphs.get_mut(&name) {
                g.outline = outline;
            }
        }
    }
    Ok(problems)
}

/// One contour across the sources: its path in each, or where it is missing
/// (a counter closed there) the point it shrinks to.
#[derive(Clone)]
enum Part {
    Drawn(BezPath),
    Shrunk(Point),
}

/// Pair every source's contours with the default's, in drawing order. A
/// hole may be missing from a source when its middle lies in that source's
/// ink, or when it is a sliver no wider than `sliver`. In that case a sliver
/// of paper is filled everywhere, and a sliver of ink is dropped. Anything
/// else that is missing is an error, which names the source and the reason.
fn pair_contours(
    sources: &[Vec<BezPath>],
    sliver: f64,
) -> std::result::Result<Vec<Vec<Part>>, (usize, String)> {
    let mut slots: Vec<Vec<Option<BezPath>>> = sources[0]
        .iter()
        .map(|c| {
            let mut slot = vec![None; sources.len()];
            slot[0] = Some(c.clone());
            slot
        })
        .collect();
    for (k, contours) in sources.iter().enumerate().skip(1) {
        let reps: Vec<&BezPath> = slots
            .iter()
            .filter_map(|slot| slot.iter().flatten().next())
            .collect();
        let Some(steps) = align(&reps, contours, sliver) else {
            return Err((
                k,
                format!(
                    "{} contours against {} in the default, and not only counters closing",
                    contours.len(),
                    sources[0].len()
                ),
            ));
        };
        let mut next: Vec<Vec<Option<BezPath>>> = Vec::with_capacity(slots.len());
        let mut old = slots.into_iter();
        for step in steps {
            match step {
                Step::Both(j) => {
                    let mut slot = old.next().unwrap_or_else(|| vec![None; sources.len()]);
                    slot[k] = Some(contours[j].clone());
                    next.push(slot);
                }
                Step::OnlySlot => {
                    next.push(old.next().unwrap_or_else(|| vec![None; sources.len()]));
                }
                Step::OnlySource(j) => {
                    let mut slot = vec![None; sources.len()];
                    slot[k] = Some(contours[j].clone());
                    next.push(slot);
                }
            }
        }
        slots = next;
    }
    let mut out = Vec::with_capacity(slots.len());
    for slot in slots {
        let Some(rep) = slot.iter().flatten().next().cloned() else {
            continue;
        };
        let middle = inner_point(&rep);
        let thin = slot.iter().flatten().all(|c| is_sliver(c, sliver));
        let outside = slot.iter().enumerate().any(|(k, path)| {
            path.is_none() && sources[k].iter().map(|c| c.winding(middle)).sum::<i32>() == 0
        });
        let island = slot.iter().flatten().all(|c| c.area() > 0.0);
        if thin && (outside || island) {
            continue;
        }
        let mut parts = Vec::with_capacity(slot.len());
        for (k, path) in slot.into_iter().enumerate() {
            match path {
                Some(path) => parts.push(Part::Drawn(start_like(&rep, &path))),
                None => {
                    let ink: i32 = sources[k].iter().map(|c| c.winding(middle)).sum();
                    if ink == 0 {
                        return Err((
                            k,
                            "a counter opens or closes where this master has no ink".into(),
                        ));
                    }
                    parts.push(Part::Shrunk(middle));
                }
            }
        }
        out.push(parts);
    }
    Ok(out)
}

#[derive(Clone, Copy)]
enum Step {
    Both(usize),
    OnlySlot,
    OnlySource(usize),
}

/// Whether the contour is no wider than `sliver` on average: twice its area
/// divided by its perimeter.
fn is_sliver(c: &BezPath, sliver: f64) -> bool {
    2.0 * c.area().abs() / c.perimeter(0.5).max(1e-9) <= sliver
}

/// The cheapest pairing of `a` with `b` that keeps the order of both.
/// Contours pair when they turn the same way, at a cost of how far apart
/// their middles are. A hole may go unpaired at a fixed cost. So may a sliver
/// of ink, which a heavy pen leaves beside its stroke on a tight turn. Every
/// other outer ring must be paired.
fn align(a: &[&BezPath], b: &[BezPath], sliver: f64) -> Option<Vec<Step>> {
    const UNPAIRED_HOLE: f64 = 3.0;
    let (n, m) = (a.len(), b.len());
    let mid_a: Vec<Point> = a.iter().map(|c| inner_point(c)).collect();
    let mid_b: Vec<Point> = b.iter().map(inner_point).collect();
    let hole = |c: &BezPath| c.area() < 0.0;
    let pair = |i: usize, j: usize| {
        if hole(a[i]) != hole(&b[j]) {
            f64::INFINITY
        } else {
            mid_a[i].distance(mid_b[j]) / 100.0
        }
    };
    let unpaired = |c: &BezPath| {
        if hole(c) || is_sliver(c, sliver) {
            UNPAIRED_HOLE
        } else {
            f64::INFINITY
        }
    };
    let skip_a = |i: usize| unpaired(a[i]);
    let skip_b = |j: usize| unpaired(&b[j]);
    let mut cost = vec![vec![f64::INFINITY; m + 1]; n + 1];
    cost[0][0] = 0.0;
    for i in 0..=n {
        for j in 0..=m {
            let here = cost[i][j];
            if !here.is_finite() {
                continue;
            }
            if i < n && j < m {
                let c = here + pair(i, j);
                if c < cost[i + 1][j + 1] {
                    cost[i + 1][j + 1] = c;
                }
            }
            if i < n {
                let c = here + skip_a(i);
                if c < cost[i + 1][j] {
                    cost[i + 1][j] = c;
                }
            }
            if j < m {
                let c = here + skip_b(j);
                if c < cost[i][j + 1] {
                    cost[i][j + 1] = c;
                }
            }
        }
    }
    if !cost[n][m].is_finite() {
        return None;
    }
    let mut steps = Vec::with_capacity(n.max(m));
    let (mut i, mut j) = (n, m);
    let close = |x: f64, y: f64| (x - y).abs() <= 1e-9 * x.abs().max(1.0);
    while i > 0 || j > 0 {
        if i > 0 && j > 0 && close(cost[i][j], cost[i - 1][j - 1] + pair(i - 1, j - 1)) {
            steps.push(Step::Both(j - 1));
            i -= 1;
            j -= 1;
        } else if i > 0 && close(cost[i][j], cost[i - 1][j] + skip_a(i - 1)) {
            steps.push(Step::OnlySlot);
            i -= 1;
        } else if j > 0 {
            steps.push(Step::OnlySource(j - 1));
            j -= 1;
        } else {
            return None;
        }
    }
    steps.reverse();
    Some(steps)
}

/// A point well inside the contour's own area: its centroid when that falls
/// inside, else the middle of the widest run across its middle height.
fn inner_point(path: &BezPath) -> Point {
    let mut pts: Vec<Point> = Vec::new();
    kurbo::flatten(path.elements().iter().copied(), 0.5, |el| match el {
        kurbo::PathEl::MoveTo(p) | kurbo::PathEl::LineTo(p) => pts.push(p),
        _ => {}
    });
    let (mut a, mut cx, mut cy) = (0.0, 0.0, 0.0);
    for (i, p) in pts.iter().enumerate() {
        let q = pts[(i + 1) % pts.len()];
        let cross = p.x * q.y - q.x * p.y;
        a += cross;
        cx += (p.x + q.x) * cross;
        cy += (p.y + q.y) * cross;
    }
    let bounds = path.bounding_box();
    if a.abs() > 1e-9 {
        let c = Point::new(cx / (3.0 * a), cy / (3.0 * a));
        if path.winding(c) != 0 {
            return c;
        }
    }
    let y = bounds.center().y;
    let mut xs: Vec<f64> = Vec::new();
    for (i, p) in pts.iter().enumerate() {
        let q = pts[(i + 1) % pts.len()];
        if (p.y <= y && q.y > y) || (q.y <= y && p.y > y) {
            xs.push(p.x + (y - p.y) * (q.x - p.x) / (q.y - p.y));
        }
    }
    xs.sort_by(f64::total_cmp);
    xs.as_chunks::<2>()
        .0
        .iter()
        .max_by(|u, v| (u[1] - u[0]).total_cmp(&(v[1] - v[0])))
        .map_or(bounds.center(), |w| Point::new((w[0] + w[1]) / 2.0, y))
}

/// One contour drawn alike in every source: the same on-curve points, with a
/// shrunk counter as those points gathered at its middle. The contour is
/// fitted alike when the sources share their corners and extrema, within the
/// accuracy that the static build keeps. Otherwise it is resampled to evenly
/// spaced smooth points.
fn compatible_contour(slot: &[Part]) -> Vec<BezPath> {
    let drawn: Vec<BezPath> = slot
        .iter()
        .filter_map(|p| match p {
            Part::Drawn(path) => Some(path.clone()),
            Part::Shrunk(_) => None,
        })
        .collect();
    let accuracy = ExpandOptions::default().refit_accuracy;
    if let Some(fitted) = crate::expand::boolean::refit_alike(&drawn, accuracy) {
        let shape = fitted.first().cloned().unwrap_or_default();
        let mut fitted = fitted.into_iter();
        return slot
            .iter()
            .map(|part| match part {
                Part::Drawn(_) => fitted.next().unwrap_or_default(),
                Part::Shrunk(at) => gathered(&shape, *at),
            })
            .collect();
    }
    let rep = drawn.first();
    let n = rep.map_or(12, |c| {
        ((c.perimeter(0.1) / 10.0).ceil() as usize).clamp(12, 400)
    });
    slot.iter()
        .map(|part| match part {
            Part::Drawn(path) => resample(path, n),
            Part::Shrunk(at) => {
                let mut out = BezPath::new();
                out.move_to(*at);
                for _ in 0..n {
                    out.curve_to(*at, *at, *at);
                }
                out.close_path();
                out
            }
        })
        .collect()
}

/// `shape`'s structure with every point at `at`: a counter shrunk shut.
fn gathered(shape: &BezPath, at: Point) -> BezPath {
    let els = shape.elements().iter().map(|el| match el {
        kurbo::PathEl::MoveTo(_) => kurbo::PathEl::MoveTo(at),
        kurbo::PathEl::LineTo(_) => kurbo::PathEl::LineTo(at),
        kurbo::PathEl::QuadTo(..) => kurbo::PathEl::QuadTo(at, at),
        kurbo::PathEl::CurveTo(..) => kurbo::PathEl::CurveTo(at, at, at),
        kurbo::PathEl::ClosePath => kurbo::PathEl::ClosePath,
    });
    BezPath::from_vec(els.collect())
}

/// Contours in the order that the drawing made them (stroke by stroke, each
/// outer ring before its holes). Every master has the same order, since all
/// masters draw the same skeletons. Each contour starts at its
/// topmost-then-leftmost point.
/// Every contour keeps its own turning direction: a hole turns against its
/// outer ring, and turning it to match would fill the counter.
fn normalised_contours(outline: &[Contour]) -> Result<Vec<BezPath>> {
    outline
        .iter()
        .map(|c| Ok(rotate_to_top(&c.path.to_bezpath()?)))
        .collect()
}

/// `path`, started at the place that matches where `like` starts: the
/// cyclic shift that brings the two closest, compared at evenly spaced
/// points. The topmost point is not enough: at one weight a round join is the
/// top, and at another weight a flat cut is.
fn start_like(like: &BezPath, path: &BezPath) -> BezPath {
    const N: usize = 64;
    let (Some(a), Some(b)) = (spaced(like, N), spaced(path, N)) else {
        return path.clone();
    };
    let shift = (0..N)
        .min_by(|&s, &t| {
            let cost =
                |s: usize| -> f64 { (0..N).map(|i| a[i].distance_squared(b[(i + s) % N])).sum() };
            cost(s).total_cmp(&cost(t))
        })
        .unwrap_or(0);
    if shift == 0 {
        return path.clone();
    }
    let segs: Vec<PathSeg> = path.segments().collect();
    let lengths: Vec<f64> = segs.iter().map(|s| s.arclen(0.1)).collect();
    let total: f64 = lengths.iter().sum();
    let mut target = total * shift as f64 / N as f64;
    for (i, (seg, len)) in segs.iter().zip(&lengths).enumerate() {
        if target > *len && i + 1 < segs.len() {
            target -= len;
            continue;
        }
        let t = if *len > 0.0 {
            seg.inv_arclen(target.clamp(0.0, *len), 0.1)
        } else {
            0.0
        };
        let (head, tail) = (seg.subsegment(0.0..t), seg.subsegment(t..1.0));
        let mut out = BezPath::new();
        out.move_to(tail.start());
        out.push(tail.as_path_el());
        for k in 1..segs.len() {
            out.push(segs[(i + k) % segs.len()].as_path_el());
        }
        if t > 1e-9 {
            out.push(head.as_path_el());
        }
        out.close_path();
        return out;
    }
    path.clone()
}

/// `n` points evenly spaced along the closed path from its start.
fn spaced(path: &BezPath, n: usize) -> Option<Vec<Point>> {
    let mut pts: Vec<Point> = Vec::new();
    kurbo::flatten(path.elements().iter().copied(), 0.25, |el| match el {
        kurbo::PathEl::MoveTo(p) | kurbo::PathEl::LineTo(p) => pts.push(p),
        _ => {}
    });
    let first = *pts.first()?;
    pts.push(first);
    let mut acc = vec![0.0];
    for w in pts.windows(2) {
        acc.push(acc[acc.len() - 1] + w[0].distance(w[1]));
    }
    let total = *acc.last()?;
    if total <= 0.0 {
        return None;
    }
    let mut out = Vec::with_capacity(n);
    let mut j = 0;
    for k in 0..n {
        let want = total * k as f64 / n as f64;
        while j + 1 < acc.len() - 1 && acc[j + 1] < want {
            j += 1;
        }
        let span = (acc[j + 1] - acc[j]).max(1e-12);
        out.push(pts[j].lerp(pts[j + 1], ((want - acc[j]) / span).clamp(0.0, 1.0)));
    }
    Some(out)
}

fn rotate_to_top(path: &BezPath) -> BezPath {
    let segs: Vec<PathSeg> = path.segments().collect();
    if segs.is_empty() {
        return path.clone();
    }
    let start = (0..segs.len())
        .max_by(|&a, &b| {
            let (pa, pb) = (segs[a].start(), segs[b].start());
            pa.y.total_cmp(&pb.y).then(pb.x.total_cmp(&pa.x))
        })
        .unwrap_or(0);
    let mut out = BezPath::new();
    out.move_to(segs[start].start());
    for i in 0..segs.len() {
        out.push(segs[(start + i) % segs.len()].as_path_el());
    }
    out.close_path();
    out
}

/// `n` points spaced evenly along the ring, joined by smooth cubics.
fn resample(path: &BezPath, n: usize) -> BezPath {
    let segs: Vec<PathSeg> = path.segments().collect();
    let lengths: Vec<f64> = segs.iter().map(|s| s.arclen(0.1)).collect();
    let total: f64 = lengths.iter().sum();
    if segs.is_empty() || total <= 0.0 {
        return path.clone();
    }
    let mut points: Vec<Point> = Vec::with_capacity(n);
    for k in 0..n {
        let target = total * k as f64 / n as f64;
        let mut acc = 0.0;
        let mut placed = None;
        let last = segs.len() - 1;
        for (i, (seg, len)) in segs.iter().zip(&lengths).enumerate() {
            if target <= acc + len || i == last {
                let local = if *len > 0.0 {
                    seg.inv_arclen((target - acc).clamp(0.0, *len), 0.1)
                } else {
                    0.0
                };
                placed = Some(seg.eval(local));
                break;
            }
            acc += len;
        }
        points.push(placed.unwrap_or_else(|| segs[0].start()));
    }
    let m = points.len();
    let mut out = BezPath::new();
    out.move_to(points[0]);
    for i in 0..m {
        let p0 = points[(i + m - 1) % m];
        let p1 = points[i];
        let p2 = points[(i + 1) % m];
        let p3 = points[(i + 2) % m];
        let c1 = p1 + (p2 - p0) / 6.0;
        let c2 = p2 - (p3 - p1) / 6.0;
        out.curve_to(c1, c2, p2);
    }
    out.close_path();
    out
}

// Why not the CLI or the UI: no reply shows the style or the drawing at a place between the
// masters. The CLI shows them only inside a variable build or a picture of one.
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::expand::expand_glyph;
    use crate::model::{Axis, Metrics};

    /// A one-axis font: the default master at Weight 400 (pen 80) and a Bold
    /// master at Weight 700 (pen 130).
    fn weight_font() -> Font {
        let mut font = Font::new("Test", "Regular", Metrics::default());
        font.axes = vec![Axis {
            name: "Weight".into(),
            tag: "wght".into(),
            minimum: 400.0,
            default: 400.0,
            maximum: 700.0,
        }];
        let mut bold = font.style.clone();
        bold.pen.width = 130.0;
        font.masters = vec![Master {
            name: "Bold".into(),
            location: [("Weight".to_owned(), 700.0)].into_iter().collect(),
            style: bold,
        }];
        font
    }

    fn at(weight: f64) -> BTreeMap<String, f64> {
        [("Weight".to_owned(), weight)].into_iter().collect()
    }

    #[test]
    fn halfway_is_linear_between_default_and_master() {
        let font = weight_font();
        assert!((interpolated_style(&font, &at(550.0)).pen.width - 105.0).abs() < 1e-9);
    }

    #[test]
    fn at_a_master_is_that_masters_style() {
        let font = weight_font();
        assert!((interpolated_style(&font, &at(700.0)).pen.width - 130.0).abs() < 1e-9);
    }

    #[test]
    fn at_the_default_is_the_fonts_own_style() {
        let font = weight_font();
        assert!((interpolated_style(&font, &BTreeMap::new()).pen.width - 80.0).abs() < 1e-9);
    }

    #[test]
    fn one_glyph_interpolates_as_the_whole_font_does() {
        let mut font = weight_font();
        let mut l = crate::model::Glyph::new("l", vec!['l'], 300.0);
        l.strokes = vec![crate::model::Stroke {
            flourish: None,
            id: "stem".into(),
            role: crate::model::StrokeRole::Stem,
            skeleton: SvgPath::new("M 90 700 L 90 0"),
            start: None,
            end: None,
            width: crate::model::WidthProfile::Uniform,
        }];
        font.insert_glyph(l);
        let whole = interpolate(&font, &at(700.0)).unwrap();
        let one = interpolate_glyph(&font, font.glyph("l").unwrap(), &at(700.0)).unwrap();
        assert_eq!(whole.glyph("l").unwrap().outline, one.outline);
        assert_ne!(one.outline, font.glyph("l").unwrap().outline);
        // At the default location the glyph is drawn as the font draws it.
        let same = interpolate_glyph(&font, font.glyph("l").unwrap(), &BTreeMap::new()).unwrap();
        let own = expand_glyph(
            font.glyph("l").unwrap(),
            &font.style,
            &font.metrics,
            &ExpandOptions::default(),
        )
        .unwrap();
        assert_eq!(same.outline, own);
    }

    #[test]
    fn the_default_location_is_where_the_font_is_its_own() {
        let font = weight_font();
        assert!(is_default_location(&font, &BTreeMap::new()));
        assert!(is_default_location(&font, &at(400.0)));
        assert!(!is_default_location(&font, &at(401.0)));
        let plain = Font::new("Plain", "Regular", Metrics::default());
        assert!(is_default_location(&plain, &at(700.0)));
    }

    #[test]
    fn beyond_the_range_clamps_to_the_nearest_master() {
        let font = weight_font();
        assert!((interpolated_style(&font, &at(900.0)).pen.width - 130.0).abs() < 1e-9);
        assert!((interpolated_style(&font, &at(0.0)).pen.width - 80.0).abs() < 1e-9);
    }
}
