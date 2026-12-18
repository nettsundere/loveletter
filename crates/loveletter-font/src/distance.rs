//! Taste as a number: how far this font is from a reference that the person
//! picks, per quality and in total. The signature is the ten qualities that
//! `font qualities` reports. The reference is a shipping font read back as a
//! font of outlines, so both sides are measured with the same scan lines over
//! the same characters. Some qualities are rules of ours (the terminal kind,
//! the pen angle, join thinning), and the reference has only outlines. For
//! those, the quality is measured on the outline, and the reply says so.

use std::collections::BTreeMap;

use kurbo::{Affine, BezPath, Shape};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::layout::kern_value;
use crate::measure::{ink_runs_at_x, ink_runs_at_y, measure_font, measure_glyph};
use crate::model::{Font, Glyph, Terminal, Weights};
use crate::{Error, ErrorCode, Result};

/// The axes of the distance, in the order that a designer reaches for them.
pub const AXES: [&str; 11] = [
    "proportions",
    "stem_weight",
    "contrast",
    "set_width",
    "sidebearings",
    "aperture",
    "overshoot",
    "stress",
    "terminals",
    "joins",
    "kerning",
];

/// The size that a font is cut for. A text cut and a display cut of the same
/// design differ the same way at every foundry. A text cut opens the
/// apertures, spaces wider, raises the x-height and lowers the contrast. A
/// display cut does the reverse. The preset reweights those axes, so that the
/// distance does not count a display cut as wrong for being tight.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum OpticalSize {
    #[default]
    Text,
    Display,
}

impl OpticalSize {
    /// The word that the CLI takes.
    pub fn word(self) -> &'static str {
        match self {
            OpticalSize::Text => "text",
            OpticalSize::Display => "display",
        }
    }

    pub fn parse(word: &str) -> Result<Self> {
        match word {
            "text" => Ok(OpticalSize::Text),
            "display" => Ok(OpticalSize::Display),
            other => Err(Error::new(
                ErrorCode::Validation,
                format!("`{other}` is not an optical size"),
            )
            .with_hint("Use text or display.")),
        }
    }

    /// The size that the brief asks for. The words display, poster or
    /// headline ask for a display cut; everything else is set for text.
    pub fn from_brief(brief: &str) -> Self {
        let lower = brief.to_lowercase();
        let has = |word: &str| {
            lower
                .split(|c: char| !c.is_alphanumeric())
                .any(|w| w == word)
        };
        if has("display") || has("poster") || has("headline") || has("titling") {
            OpticalSize::Display
        } else {
            OpticalSize::Text
        }
    }

    /// The factor by which the preset multiplies each axis's weight.
    pub fn factors(self) -> Weights {
        let (open, tight) = match self {
            OpticalSize::Text => (2.0, 0.5),
            OpticalSize::Display => (0.5, 2.0),
        };
        Weights::from([
            ("aperture".to_owned(), open),
            ("sidebearings".to_owned(), open),
            ("proportions".to_owned(), open),
            ("contrast".to_owned(), tight),
        ])
    }
}

/// One quality, both fonts, and how far apart they are.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DistanceAxis {
    pub quality: String,
    pub ours: Value,
    pub theirs: Value,
    /// The normalised difference, never negative.
    pub delta: f64,
    pub weight: f64,
    /// `delta` times `weight`: the amount that the axis adds to the total.
    pub weighted: f64,
    /// Why the axis counts the way it does: the unit that the delta is in.
    pub normalisation: String,
    /// The command that moves this axis toward the reference.
    pub lever: String,
    /// Set when a side was measured on an outline instead of a rule, and
    /// explains how.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approximate: Option<String>,
}

/// An axis worth moving, largest first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Lever {
    pub quality: String,
    pub weighted: f64,
    pub lever: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Distance {
    /// The characters that both fonts have, which every axis was measured over.
    pub characters: usize,
    pub axes: Vec<DistanceAxis>,
    /// The weighted sum over every axis.
    pub total: f64,
    /// The axes that add most to the total, largest first, each with its lever.
    pub largest: Vec<Lever>,
    /// The weights in force, with the size preset already applied.
    pub weights: Weights,
    /// The optical size that the axes were weighted for.
    pub size: OpticalSize,
    /// The factor by which the size preset multiplied each axis.
    pub size_factors: Weights,
    /// Placeholders left out of our side. They keep the template's look and
    /// pen, so counting them would keep the distance above zero however the
    /// designed glyphs are drawn. 0 when the font has nothing else to measure.
    #[serde(default)]
    pub placeholders_excluded: usize,
}

/// The numbers that one side of the comparison is made of, all in units that
/// do not depend on the em.
struct Signature {
    x_height: f64,
    cap_height: f64,
    ascender: f64,
    descender: f64,
    /// Mean measured stem, as a fraction of the em.
    stem: f64,
    /// The pen width that the rules use, as a fraction of the em. For a
    /// reference it is the stem.
    pen: f64,
    /// 1 minus the thinnest horizontal over the thickest vertical: 0 is
    /// monoline.
    contrast: f64,
    set_width: f64,
    sidebearing: f64,
    overshoot: f64,
    pen_angle: f64,
    italic_angle: f64,
    aperture: Option<f64>,
    terminal: String,
    join_thinning: Option<f64>,
    kern_pairs: usize,
    kern_mean: f64,
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

fn glyph_for<'a>(font: &'a Font, chars: &[char]) -> Option<&'a Glyph> {
    chars
        .iter()
        .find_map(|c| font.ordered_glyphs().find(|g| g.unicodes.contains(c)))
        .filter(|g| !g.outline.is_empty())
}

fn outline(glyph: &Glyph) -> Result<BezPath> {
    let mut all = BezPath::new();
    for c in &glyph.outline {
        all.extend(c.path.to_bezpath()?);
    }
    Ok(all)
}

/// The end of a stem, measured on the outline of `l` (or `I`, `i`): how the
/// ink runs where the stroke stops.
/// - Flat cuts (butt, square, a level cut) count as one kind.
/// - A round end narrows toward the cut.
/// - A serif or a ball is wider than the stem at half a stem width in.
/// - A ball narrows toward the cut, and a serif does not.
fn terminal_from_outline(font: &Font) -> Result<Option<String>> {
    let Some(glyph) = glyph_for(font, &['l', 'I', 'i', '1']) else {
        return Ok(None);
    };
    let path = outline(glyph)?;
    let bbox = path.bounding_box();
    let mid_y = bbox.y0 + (font.metrics.x_height - bbox.y0).max(bbox.height() * 0.5) * 0.5;
    let runs = ink_runs_at_y(&path, mid_y);
    // The stem is the run under the middle of the ink.
    let centre_x = (bbox.x0 + bbox.x1) / 2.0;
    let Some((s0, s1)) = runs.iter().copied().min_by(|a, b| {
        let da = ((a.0 + a.1) / 2.0 - centre_x).abs();
        let db = ((b.0 + b.1) / 2.0 - centre_x).abs();
        da.total_cmp(&db)
    }) else {
        return Ok(None);
    };
    let stem = s1 - s0;
    if stem <= 0.0 {
        return Ok(None);
    }
    let stem_centre = (s0 + s1) / 2.0;
    let width_at = |y: f64| {
        ink_runs_at_y(&path, y)
            .iter()
            .find(|(a, b)| *a <= stem_centre && stem_centre <= *b)
            .map(|(a, b)| b - a)
            .unwrap_or(0.0)
    };
    let shallow = width_at(bbox.y0 + stem * 0.06);
    let deep = width_at(bbox.y0 + stem * 0.5);
    if deep <= 0.0 {
        return Ok(None);
    }
    let narrows = shallow / deep < 0.8;
    Ok(Some(
        match (deep > stem * 1.1, narrows) {
            (true, true) => "ball",
            (true, false) => "serif",
            (false, true) => "round",
            (false, false) => "butt",
        }
        .to_owned(),
    ))
}

/// Flat cuts look the same on an outline whatever their name, so they match.
fn terminal_class(kind: &str) -> &str {
    match kind {
        "butt" | "square" | "flat" => "flat",
        other => other,
    }
}

fn terminal_word(t: &Terminal) -> &'static str {
    match t {
        Terminal::Butt | Terminal::Bare => "butt",
        Terminal::Round => "round",
        Terminal::Square => "square",
        Terminal::Flat { .. } => "flat",
        Terminal::Ball { .. } => "ball",
        Terminal::Serif { .. }
        | Terminal::BracketedSerif { .. }
        | Terminal::WedgeSerif { .. }
        | Terminal::Beak { .. } => "serif",
        Terminal::Flare { .. } => "flare",
    }
}

/// The pen's angle, measured on the ring of `o` (or `O`, `0`). The direction
/// in which the ring is thinnest is the direction that the nib is held in. A
/// font with almost no contrast has no angle.
fn pen_angle_from_outline(font: &Font, contrast: f64) -> Result<Option<f64>> {
    if contrast < 0.05 {
        return Ok(Some(0.0));
    }
    let Some(glyph) = glyph_for(font, &['o', 'O', '0']) else {
        return Ok(None);
    };
    let path = outline(glyph)?;
    let bbox = path.bounding_box();
    let centre = bbox.center();
    let mut thinnest: Option<(f64, f64)> = None;
    for step in 0..18 {
        let phi = f64::from(step) * 10.0;
        let turned = Affine::translate(centre.to_vec2())
            * Affine::rotate(-phi.to_radians())
            * Affine::translate(-centre.to_vec2())
            * path.clone();
        // Above the centre, the first run that the vertical line meets is the ring.
        let Some(thickness) = ink_runs_at_x(&turned, centre.x)
            .iter()
            .filter(|(a, _)| *a >= centre.y)
            .map(|(a, b)| b - a)
            .next()
        else {
            continue;
        };
        // A ring that is thinner by less than a unit counts as equally thin,
        // so the font's own rounding (a build's integer points) does not turn
        // the nib.
        if thinnest.is_none_or(|(t, _)| thickness < t - 1.0) {
            thinnest = Some((thickness, phi));
        }
    }
    // The vertical line through the turned ring samples the original
    // direction phi + 90. The ring is thinnest across the nib, so the nib's
    // long axis is phi itself, folded into (-90, 90].
    Ok(thinnest.map(|(_, phi)| if phi > 90.0 { phi - 180.0 } else { phi }))
}

/// How much the strokes of `X` (or `x`) thin where they cross, compared with
/// their width in the legs: 0 keeps the width, more narrows. A crossing
/// shows a join on the outside, while a bar meeting a stem hides the join in
/// the stem.
fn join_thinning_from_outline(font: &Font) -> Result<Option<f64>> {
    let Some(glyph) = glyph_for(font, &['X', 'x']) else {
        return Ok(None);
    };
    let path = outline(glyph)?;
    let bbox = path.bounding_box();
    // The legs, well below the crossing: two runs, one per diagonal.
    let legs = ink_runs_at_y(&path, bbox.y0 + bbox.height() * 0.12);
    let [(a0, a1), (b0, b1)] = legs[..] else {
        return Ok(None);
    };
    let leg = ((a1 - a0) + (b1 - b0)) / 2.0;
    if leg <= 0.0 {
        return Ok(None);
    }
    // The crossing: the height where the diagonals are one run at its narrowest.
    let mut crossing: Option<f64> = None;
    for step in 0..=40 {
        let y = bbox.y0 + bbox.height() * (0.3 + 0.4 * f64::from(step) / 40.0);
        if let [(x0, x1)] = ink_runs_at_y(&path, y)[..] {
            let w = x1 - x0;
            if crossing.is_none_or(|c| w < c) {
                crossing = Some(w);
            }
        }
    }
    Ok(crossing.map(|c| (1.0 - c / leg).clamp(0.0, 0.9)))
}

/// Non-zero kerning pairs among the font's glyphs that carry a code point,
/// as they appear when a shipping font's `kern` feature is read back: the
/// count and the mean magnitude.
fn kerning_figure(font: &Font) -> (usize, f64) {
    let names: Vec<&str> = font
        .ordered_glyphs()
        .filter(|g| !g.unicodes.is_empty())
        .map(|g| g.name.as_str())
        .collect();
    if font.kerning.is_empty() {
        return (0, 0.0);
    }
    let mut pairs = 0usize;
    let mut sum = 0.0;
    for l in &names {
        for r in &names {
            let v = kern_value(font, l, r);
            if v != 0.0 {
                pairs += 1;
                sum += v.abs();
            }
        }
    }
    (pairs, sum / pairs.max(1) as f64)
}

/// The top (or bottom) of the first of `chars` that the font draws, in font
/// units. This is a metric line measured on a flat-ended letter, the same way
/// on a font of rules and on a font of outlines. `None` when none of them is
/// drawn.
fn edge_of(font: &Font, chars: &[char], top: bool) -> Result<Option<f64>> {
    let Some(glyph) = glyph_for(font, chars) else {
        return Ok(None);
    };
    let bbox = outline(glyph)?.bounding_box();
    Ok(Some(if top { bbox.y1 } else { bbox.y0 }))
}

/// The thinnest horizontal of the round letters, in font units. It is the
/// median over the letters drawn, so one odd shape does not decide the
/// contrast. Letters whose bowl meets a stem (b d p q) are left out: their
/// thinnest horizontal is where the bowl joins the stem, which the join's
/// thinning sets, not the pen.
fn thin_stroke(font: &Font) -> Result<Option<f64>> {
    let mut thins: Vec<f64> = Vec::new();
    for c in ['o', 'e', 'c', 'O', 'C', 'G', 'S', 's'] {
        let Some(glyph) = glyph_for(font, &[c]) else {
            continue;
        };
        let measured = measure_glyph(font, glyph)?;
        if let Some(thin) = measured.horizontal_stems.iter().copied().reduce(f64::min)
            && thin > 0.0
        {
            thins.push(thin);
        }
    }
    thins.sort_by(|a, b| a.total_cmp(b));
    Ok(thins.get(thins.len() / 2).copied())
}

fn signature(font: &Font, from_rules: bool) -> Result<Signature> {
    let upm = f64::from(font.metrics.upm);
    let m = measure_font(font).map_err(|e| {
        Error::new(ErrorCode::Validation, e.message)
            .with_hint("Both fonts need drawn glyphs: run `glyph derive --all` first.")
    })?;
    let stem = m.vertical_stem.mean.unwrap_or(0.0);
    let thin = thin_stroke(font)?.unwrap_or(stem);
    let contrast = if stem > 0.0 {
        ((1.0 - thin / stem).clamp(0.0, 1.0) * 100.0).round() / 100.0
    } else {
        0.0
    };
    // The x-height and cap height are the design's lines. Both fonts carry
    // them in their tables, and `font set-metrics` moves them. The ascender
    // and descender in a table follow line-spacing conventions instead, so
    // they are measured where the letters put them: the flat top of `l`, the
    // flat bottom of `p`.
    let x_height = font.metrics.x_height;
    let cap_height = font.metrics.cap_height;
    let ascender = edge_of(font, &['l', 'h', 'd'], true)?.unwrap_or(font.metrics.ascender);
    let descender = edge_of(font, &['p', 'q'], false)?.unwrap_or(font.metrics.descender);
    let (aperture, _) = crate::measure::aperture_mean(font)?;
    // A mark takes no room on the line, so the set width counts only letters.
    let advances: Vec<f64> = font
        .ordered_glyphs()
        .filter(|g| {
            // The word space counts by its code point, not by its name: a
            // built font read back may name the glyph otherwise.
            (!g.outline.is_empty() || g.unicodes.contains(&' ')) && !g.is_mark() && g.advance > 0.0
        })
        .map(|g| g.advance)
        .collect();
    let set_width = advances.iter().sum::<f64>() / advances.len().max(1) as f64;
    let sidebearing =
        (m.left_sidebearing.mean.unwrap_or(0.0) + m.right_sidebearing.mean.unwrap_or(0.0)) / 2.0;
    let overshoots: Vec<f64> = ['o', 'O', 'c', 'e', 'C', 'G', 'S', 's']
        .iter()
        .filter_map(|c| glyph_for(font, &[*c]))
        .filter_map(|g| measure_glyph(font, g).ok())
        .filter_map(|g| g.overshoot_top)
        .collect();
    let overshoot = overshoots.iter().sum::<f64>() / overshoots.len().max(1) as f64;
    let (kern_pairs, kern_mean) = kerning_figure(font);
    let (pen, pen_angle, terminal) = if from_rules {
        // The pens that the measured glyphs are drawn with. A designed glyph
        // may carry its own pen, so the font style's pen can be one that no
        // letter uses.
        let pens: Vec<f64> = font
            .ordered_glyphs()
            .filter(|g| !g.outline.is_empty())
            .map(|g| font.pen_of(g).width)
            .collect();
        let pen = if pens.is_empty() {
            font.style.pen.width
        } else {
            pens.iter().sum::<f64>() / pens.len() as f64
        };
        // The end as drawn, measured the same way as the reference's. A
        // round style cuts a stem level where it ends on a metric line (the
        // foot of `l`), and its build shows that cut, not the rule.
        let terminal = match terminal_from_outline(font)? {
            Some(drawn) => drawn,
            None => terminal_word(&font.style.rules.terminal_default).to_owned(),
        };
        (pen, Some(font.style.pen.angle_deg), terminal)
    } else {
        (
            stem,
            pen_angle_from_outline(font, contrast)?,
            terminal_from_outline(font)?.unwrap_or_else(|| "unknown".into()),
        )
    };
    Ok(Signature {
        x_height: x_height / upm,
        cap_height: cap_height / upm,
        ascender: ascender / upm,
        descender: descender / upm,
        stem: stem / upm,
        pen: pen / upm,
        contrast,
        set_width: set_width / upm,
        sidebearing: sidebearing / upm,
        overshoot: overshoot / upm,
        pen_angle: pen_angle.unwrap_or(0.0),
        italic_angle: font.metrics.italic_angle,
        aperture,
        terminal,
        join_thinning: join_thinning_from_outline(font)?,
        kern_pairs,
        kern_mean: kern_mean / upm,
    })
}

/// A copy of `font` holding only the glyphs that carry one of `chars`, so
/// both sides of a comparison are measured over the same alphabet.
fn restricted(font: &Font, chars: &[char]) -> Font {
    let mut out = font.clone();
    let keep: Vec<String> = font
        .ordered_glyphs()
        .filter(|g| g.unicodes.iter().any(|c| chars.contains(c)))
        .map(|g| g.name.clone())
        .collect();
    out.glyph_order.retain(|n| keep.contains(n));
    out.glyphs.retain(|n, _| keep.contains(n));
    out
}

fn pen_json(font: &Font, change: impl FnOnce(&mut crate::model::Pen)) -> String {
    let mut pen = font.style.pen.clone();
    change(&mut pen);
    serde_json::to_string(&pen).unwrap_or_default()
}

fn rules_json(font: &Font, change: impl FnOnce(&mut crate::model::StrokeRules)) -> String {
    let mut rules = font.style.rules.clone();
    change(&mut rules);
    serde_json::to_string(&rules).unwrap_or_default()
}

fn tidy(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

/// The distance from `ours` to `theirs`, a reference read back as a font of
/// outlines (its glyphs named and coded by character). Every axis is
/// measured over the characters that both fonts have.
pub fn distance(
    ours: &Font,
    theirs: &Font,
    weights: &Weights,
    size: OpticalSize,
) -> Result<Distance> {
    crate::model::validate_weights(weights)?;
    let size_factors = size.factors();
    let their_chars: Vec<char> = theirs
        .ordered_glyphs()
        .flat_map(|g| g.unicodes.iter().copied())
        .collect();
    let shared: Vec<char> = ours
        .ordered_glyphs()
        .flat_map(|g| g.unicodes.iter().copied())
        .filter(|c| their_chars.contains(c))
        .collect();
    if shared.is_empty() {
        return Err(Error::new(
            ErrorCode::Validation,
            "the two fonts have no character in common",
        )
        .with_hint("Compare against a font that covers this font's script."));
    }
    let mut ours_shared = restricted(ours, &shared);
    // Placeholders show the template, not the design. Measure only the drawn
    // glyphs, unless nothing else is drawn yet.
    let placeholders: Vec<String> = ours_shared
        .ordered_glyphs()
        // A placeholder that draws the template's shape; an empty one (the
        // space) is the same in any font and stays.
        .filter(|g| g.status == crate::model::GlyphStatus::Placeholder && !g.strokes.is_empty())
        .map(|g| g.name.clone())
        .collect();
    let drawn = ours_shared
        .ordered_glyphs()
        .any(|g| g.status != crate::model::GlyphStatus::Placeholder && !g.outline.is_empty());
    let placeholders_excluded = if drawn {
        ours_shared
            .glyph_order
            .retain(|n| !placeholders.contains(n));
        ours_shared.glyphs.retain(|n, _| !placeholders.contains(n));
        placeholders.len()
    } else {
        0
    };
    let theirs_shared = restricted(theirs, &shared);
    let o = signature(&ours_shared, true)?;
    let t = signature(&theirs_shared, false)?;
    let upm = f64::from(ours.metrics.upm);
    let weight = |axis: &str| {
        weights.get(axis).copied().unwrap_or(1.0) * size_factors.get(axis).copied().unwrap_or(1.0)
    };

    let mut axes = Vec::new();
    let mut push = |quality: &str,
                    ours: Value,
                    theirs: Value,
                    delta: f64,
                    normalisation: &str,
                    lever: String,
                    approximate: Option<String>| {
        let w = weight(quality);
        let delta = round3(delta.abs());
        axes.push(DistanceAxis {
            quality: quality.into(),
            ours,
            theirs,
            delta,
            weight: w,
            weighted: round3(delta * w),
            normalisation: normalisation.into(),
            lever,
            approximate,
        });
    };

    // 1. Proportions: the four metric lines as fractions of the em.
    let proportions = (o.x_height - t.x_height).abs()
        + (o.cap_height - t.cap_height).abs()
        + (o.ascender - t.ascender).abs()
        + (o.descender - t.descender).abs();
    push(
        "proportions",
        json!({ "x_height_to_upm": round3(o.x_height), "cap_height_to_upm": round3(o.cap_height), "ascender_to_upm": round3(o.ascender), "descender_to_upm": round3(o.descender) }),
        json!({ "x_height_to_upm": round3(t.x_height), "cap_height_to_upm": round3(t.cap_height), "ascender_to_upm": round3(t.ascender), "descender_to_upm": round3(t.descender) }),
        proportions / 4.0,
        "mean difference of x-height and cap height (from the tables) and ascender and descender (read off `l` and `p`) as fractions of the em",
        format!(
            "font set-metrics --x-height {} --cap-height {}",
            tidy(t.x_height * upm),
            tidy(t.cap_height * upm)
        ),
        None,
    );

    // 2. Stem weight: the measured stems, in units of our pen width.
    let stem_delta = if o.pen > 0.0 {
        (o.stem - t.stem) / o.pen
    } else {
        0.0
    };
    // The lever scales the pen that the measured glyphs are drawn with.
    let wanted_pen = if o.stem > 0.0 {
        o.pen * upm * t.stem / o.stem
    } else {
        o.pen * upm
    };
    push(
        "stem_weight",
        json!({ "stem_to_upm": round3(o.stem), "pen_width_to_upm": round3(o.pen) }),
        json!({ "stem_to_upm": round3(t.stem) }),
        stem_delta,
        "difference of the mean vertical stem, as a fraction of the em, in units of our pen width",
        format!(
            "font set-style --pen '{}'",
            pen_json(ours, |p| p.width = tidy(wanted_pen))
        ),
        None,
    );

    // 3. Contrast: thin over thick, both measured.
    push(
        "contrast",
        json!({ "measured": round3(o.contrast), "pen_contrast": ours.style.pen.contrast }),
        json!({ "measured": round3(t.contrast) }),
        o.contrast - t.contrast,
        "difference of 1 minus the thinnest horizontal of the round letters over the mean stem, measured on both fonts",
        format!(
            "font set-style --pen '{}'",
            pen_json(ours, |p| {
                p.contrast =
                    round3((ours.style.pen.contrast + (t.contrast - o.contrast)).clamp(0.0, 1.0));
                if p.contrast > 0.0 && p.shape == crate::model::PenShape::Round {
                    p.shape = crate::model::PenShape::Ellipse;
                }
            })
        ),
        Some(
            "thin and thick are both read off scanlines through the outlines, so a build's \
             refit of every curve as quadratics moves the ratio by up to a hundredth"
                .into(),
        ),
    );

    // 4. Set width: the mean advance as a fraction of the em. The spacing
    // rule gives a stem `tightness` pen widths of white, and round or open
    // shapes less. The code measures on this font's own glyphs how much less,
    // on average. From that follows the tightness that matches the
    // reference's mean.
    let share = crate::spacing::rule_share(ours)?.unwrap_or(0.6);
    let tightness_for_width = if o.pen > 0.0 && share > 0.0 {
        t.sidebearing / (share * o.pen)
    } else {
        0.6
    };
    push(
        "set_width",
        json!({ "mean_advance_to_upm": round3(o.set_width) }),
        json!({ "mean_advance_to_upm": round3(t.set_width) }),
        o.set_width - t.set_width,
        "difference of the mean advance as a fraction of the em",
        if ours.monospace.is_some() {
            format!("font set-monospace --advance {}", tidy(t.set_width * upm))
        } else {
            format!(
                "font space --tightness {}",
                round3(tightness_for_width.clamp(0.1, 2.0))
            )
        },
        None,
    );

    // 5. Sidebearings: the mean white beside the ink as a fraction of the em.
    push(
        "sidebearings",
        json!({ "mean_to_upm": round3(o.sidebearing) }),
        json!({ "mean_to_upm": round3(t.sidebearing) }),
        o.sidebearing - t.sidebearing,
        "difference of the mean left and right sidebearing as a fraction of the em",
        format!(
            "font space --tightness {}",
            round3(tightness_for_width.clamp(0.1, 2.0))
        ),
        None,
    );

    // 6. Aperture: how open the open letters are, in x-heights.
    let (aperture_delta, aperture_ours, aperture_theirs) = match (o.aperture, t.aperture) {
        (Some(a), Some(b)) => (a - b, json!(round3(a)), json!(round3(b))),
        (a, b) => (0.0, json!(a), json!(b)),
    };
    push(
        "aperture",
        json!({ "mean_x_heights": aperture_ours }),
        json!({ "mean_x_heights": aperture_theirs }),
        aperture_delta,
        "difference of the mean mouth of the open letters (c, e, a, s and their kin), in x-heights, measured on both fonts",
        {
            // The open letters whose terminals the strokes still define: the
            // ones that `glyph aperture` can move.
            let open: Vec<&str> = ours
                .ordered_glyphs()
                .filter(|g| {
                    !g.baked
                        && !g.strokes.is_empty()
                        && g.unicodes
                            .iter()
                            .any(|c| crate::measure::APERTURE_LETTERS.contains(c))
                })
                .map(|g| g.name.as_str())
                .collect();
            if open.is_empty() {
                format!(
                    "glyph set-skeleton c (then e, a, s) with the terminals {} by about {} of the x-height",
                    if aperture_delta < 0.0 {
                        "drawn further apart"
                    } else {
                        "drawn closer"
                    },
                    round3(aperture_delta.abs())
                )
            } else {
                format!(
                    "glyph aperture {} --by {}",
                    open.join(" "),
                    round3(-aperture_delta)
                )
            }
        },
        Some(
            "the mouth is read off the outline of the open letters on both fonts: the white between a terminal and the far side of its bowl"
                .into(),
        ),
    );

    // 7. Overshoot: how far the round letters pass the lines, measured.
    push(
        "overshoot",
        json!({ "measured_to_upm": round3(o.overshoot), "rule": ours.style.rules.overshoot }),
        json!({ "measured_to_upm": round3(t.overshoot) }),
        o.overshoot - t.overshoot,
        "difference of the mean overshoot of the round letters as a fraction of the em",
        format!(
            "font set-style --rules '{}'",
            rules_json(ours, |r| r.overshoot = tidy(
                (ours.style.rules.overshoot + (t.overshoot - o.overshoot) * upm).max(0.0)
            ))
        ),
        None,
    );

    // 7. Stress: the pen angle and the slant, in degrees.
    push(
        "stress",
        json!({ "pen_angle_deg": o.pen_angle, "italic_angle_deg": o.italic_angle }),
        json!({ "pen_angle_deg": t.pen_angle, "italic_angle_deg": t.italic_angle }),
        ((o.pen_angle - t.pen_angle).abs() + (o.italic_angle - t.italic_angle).abs()) / 90.0,
        "pen angle plus italic angle, in degrees over a right angle",
        format!(
            "font set-style --pen '{}' and font set-metrics --italic-angle {}",
            pen_json(ours, |p| p.angle_deg = t.pen_angle),
            t.italic_angle
        ),
        Some(
            "the reference's pen angle is the direction its `o` is thinnest in; its italic angle is from its tables"
                .into(),
        ),
    );

    // 8. Terminals: the same kind of stroke end, or not.
    let terminal_delta =
        if t.terminal == "unknown" || terminal_class(&o.terminal) == terminal_class(&t.terminal) {
            0.0
        } else {
            1.0
        };
    let wanted_terminal = match t.terminal.as_str() {
        "round" => Terminal::Round,
        "ball" => Terminal::Ball { scale: 1.15 },
        "serif" => Terminal::Serif {
            reach: 0.9,
            depth: 0.35,
        },
        _ => Terminal::Butt,
    };
    push(
        "terminals",
        json!({ "default": o.terminal }),
        json!({ "default": t.terminal }),
        terminal_delta,
        "1 when the terminal kind differs (butt, square and flat cuts count as one kind), else 0",
        format!(
            "font set-style --rules '{}'",
            rules_json(ours, |r| r.terminal_default = wanted_terminal)
        ),
        Some(
            "the reference's terminal is read off the end of the stem of its `l`: a flat cut, a round end, a serif or a ball"
                .into(),
        ),
    );

    // 9. Joins: how much the arch of `n` thins where it leaves the stem,
    // measured the same way on both fonts.
    let (join_delta, join_ours, join_theirs) = match (o.join_thinning, t.join_thinning) {
        (Some(a), Some(b)) => (a - b, json!(round3(a)), json!(round3(b))),
        (a, b) => (0.0, json!(a.map(round3)), json!(b.map(round3))),
    };
    push(
        "joins",
        json!({ "measured": join_ours, "rule": ours.style.rules.join_thinning }),
        json!({ "measured": join_theirs }),
        join_delta,
        "difference of how much the strokes of `X` narrow where they cross, against their width in the legs, 0 to 0.9, measured on both fonts",
        format!(
            "font set-style --rules '{}'",
            rules_json(ours, |r| r.join_thinning = round3(
                (ours.style.rules.join_thinning - join_delta).clamp(0.0, 0.9)
            ))
        ),
        Some(
            "join thinning is read off the crossing of `X` on both fonts: the width where the strokes cross over their width in the legs"
                .into(),
        ),
    );

    // 10. Kerning: how many pairs, and how strong, relative to each other.
    let pair_delta = (o.kern_pairs as f64 - t.kern_pairs as f64).abs()
        / (o.kern_pairs.max(t.kern_pairs).max(1)) as f64;
    let mean_delta = (o.kern_mean - t.kern_mean).abs() / o.kern_mean.max(t.kern_mean).max(1e-9);
    let kern_delta = if o.kern_pairs == 0 && t.kern_pairs == 0 {
        0.0
    } else {
        (pair_delta + mean_delta) / 2.0
    };
    push(
        "kerning",
        json!({ "pairs": o.kern_pairs, "mean_magnitude_to_upm": round3(o.kern_mean) }),
        json!({ "pairs": t.kern_pairs, "mean_magnitude_to_upm": round3(t.kern_mean) }),
        kern_delta,
        "half the relative difference in non-zero pair count plus half the relative difference in mean magnitude (as a fraction of the em), over the shared characters",
        // Kerning depends on the spacing, so a font spaced differently from
        // the reference is spaced first and kerned after. More kerning cannot
        // reach a reference that carries fewer pairs than `kern auto` writes.
        // The lever says so, and points to the kerning weight.
        if t.kern_pairs == 0 && o.kern_pairs > 0 {
            "the reference carries no kern pairs: kern delete the pairs, or leave them and weigh kerning 0 (--weights '{\"kerning\":0}')".into()
        } else if o.kern_pairs > t.kern_pairs.max(1) * 3 {
            "the reference kerns far fewer pairs: kern delete the pairs it does without, or font import-kerning --against the reference and kern delete the rest".into()
        } else if (o.sidebearing - t.sidebearing).abs() > 0.005 {
            format!(
                "font space --tightness {}, then kern auto --tightness 0.6",
                round3(tightness_for_width.clamp(0.1, 2.0))
            )
        } else {
            "kern auto --tightness 0.6 (or font import-kerning --against the reference)".into()
        },
        None,
    );

    let total = round3(axes.iter().map(|a| a.weighted).sum());
    let mut largest: Vec<Lever> = axes
        .iter()
        .filter(|a| a.weighted > 0.0)
        .map(|a| Lever {
            quality: a.quality.clone(),
            weighted: a.weighted,
            lever: a.lever.clone(),
        })
        .collect();
    largest.sort_by(|a, b| b.weighted.total_cmp(&a.weighted));
    largest.truncate(3);
    let mut full_weights: Weights = BTreeMap::new();
    for axis in AXES {
        full_weights.insert(axis.into(), weight(axis));
    }
    Ok(Distance {
        characters: shared.len(),
        axes,
        total,
        largest,
        weights: full_weights,
        size,
        size_factors,
        placeholders_excluded,
    })
}
