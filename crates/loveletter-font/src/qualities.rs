//! Ten numbers that express a font's qualities, in the order that a type
//! designer looks at them. Together they are the font's numeric signature,
//! so a person can compare two fonts side by side without pixels.

use schemars::JsonSchema;
use serde::Serialize;

use crate::measure::{PercentileFan, TerminalMeasure, measure_font, percentiles_of};
use crate::model::{Font, Terminal};

/// #1 Proportions: the metric lines as ratios of the upm.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct Proportions {
    pub x_height_to_upm: f64,
    pub cap_height_to_upm: f64,
    pub ascender_to_upm: f64,
    pub descender_to_upm: f64,
}

/// #2 Stem weight: how heavy the vertical strokes are.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct StemWeight {
    pub pen_width_to_upm: f64,
    /// Mean vertical stem across the glyphs, in font units.
    pub mean: f64,
    /// Spread of stem widths: how consistent the weight is.
    pub stddev: f64,
    /// How many glyphs the spread of stem widths was read from.
    pub count: usize,
    /// Median stem (p50), and the 10th/90th percentile tails, in font units.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub median: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p10: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p90: Option<f64>,
    /// The full p5/10/25/50/75/90/95 fan, reported only with `--detailed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fan: Option<PercentileFan>,
}

/// #3 Contrast: how much thinner the thin strokes are than the thick.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct Contrast {
    /// The pen's rule: 0 is monoline, 1 a hairline.
    pub pen_contrast: f64,
    /// 1 minus the mean thinnest horizontal over the mean stem, read off the
    /// outlines: what the rule actually drew.
    pub measured: f64,
}

/// #6 Aperture: how open the open counters are.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct Aperture {
    /// Mean opening of the open letters (`c e a s` and similar), in x-heights.
    pub mean_x_heights: Option<f64>,
    /// How many open letters the mean was read from.
    pub glyphs: usize,
}

/// #4 Set width: how wide the alphabet runs.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct SetWidth {
    pub mean_advance_to_upm: f64,
    pub stddev_advance_to_upm: f64,
    /// How many glyphs the spread of advances was read from.
    pub count: usize,
    /// Median advance, and the 10th/90th percentile tails, as fractions of the upm.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub median_advance_to_upm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p10_advance_to_upm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p90_advance_to_upm: Option<f64>,
    /// The full p5/10/25/50/75/90/95 fan, reported only with `--detailed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fan: Option<PercentileFan>,
}

/// #5 Sidebearings: the left/right rhythm and its spread.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct SidebearingRhythm {
    pub left_mean: f64,
    pub left_stddev: f64,
    pub right_mean: f64,
    pub right_stddev: f64,
    /// How many glyphs each side was read from (the same for left and right).
    pub count: usize,
    /// Median sidebearing, and the 10th/90th percentile tails, in font units.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left_median: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left_p10: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left_p90: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub right_median: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub right_p10: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub right_p90: Option<f64>,
    /// The full p5/10/25/50/75/90/95 fan per side, reported only with
    /// `--detailed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left_fan: Option<PercentileFan>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub right_fan: Option<PercentileFan>,
}

/// #7 Overshoot: how far round shapes pass the metric lines.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct Overshoot {
    /// The font's rule, in font units.
    pub rule: f64,
    /// Mean measured overshoot of round glyphs, in font units.
    pub measured_mean: f64,
}

/// #8 Stress and slant.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct Stress {
    /// Pen angle, degrees counter-clockwise from horizontal.
    pub pen_angle_deg: f64,
    /// Italic angle, negative leans right.
    pub italic_angle_deg: f64,
}

/// #9 Terminals and joins.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct Terminals {
    /// The font's default terminal: butt, round, square, flat, ball, serif.
    pub default: String,
    /// Serif reach, as a fraction of the pen width, when the default is a serif.
    pub serif_reach: Option<f64>,
    /// Serif depth, as a fraction of the pen width.
    pub serif_depth: Option<f64>,
    /// Ball scale, as a fraction of the pen width, when the default is a ball.
    pub ball_scale: Option<f64>,
    /// How much a corner or crossing narrows, 0 to 0.9.
    pub join_thinning: f64,
}

/// #10 Kerning and letter-fit.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct KerningFigure {
    /// Number of stored kerning pairs: the sample that the magnitudes are read from.
    pub pairs: usize,
    /// Mean absolute kern value, in font units.
    pub mean_magnitude: f64,
    /// Largest absolute kern value.
    pub max_magnitude: f64,
    /// Median absolute kern value, and the 10th/90th percentile tails, in
    /// font units.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub median_magnitude: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p10_magnitude: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p90_magnitude: Option<f64>,
    /// The full p5/10/25/50/75/90/95 fan, reported only with `--detailed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fan: Option<PercentileFan>,
}

/// The ink's optical balance, glyph by glyph: the centre of gravity that
/// `font balance` reads, as the raw bias from the middle of each glyph's em
/// cell.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct MassCenter {
    /// How many glyphs the bias was read from.
    pub count: usize,
    /// Mean bias across the glyphs, in font units (positive right, up).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mean_x_bias: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mean_y_bias: Option<f64>,
    /// How far the ink sits off the cell centre, per glyph (the distance of
    /// the bias), as median and the 10th/90th percentile tails, in font units.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub distance_median: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub distance_p10: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub distance_p90: Option<f64>,
    /// The full p5/10/25/50/75/90/95 fan of the off-centre distance,
    /// reported only with `--detailed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub distance_fan: Option<PercentileFan>,
}

/// The font's numeric signature: ten qualities, most comparable across fonts.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct FontQualities {
    pub proportions: Proportions,
    pub stem_weight: StemWeight,
    pub contrast: Contrast,
    pub set_width: SetWidth,
    pub sidebearings: SidebearingRhythm,
    pub aperture: Aperture,
    pub overshoot: Overshoot,
    pub stress: Stress,
    pub terminals: Terminals,
    pub kerning: KerningFigure,
    pub mass_center: MassCenter,
    /// The terminal shapes read off the outlines, beside what the style
    /// declares under `terminals`: how many stroke feet count as serifed, and
    /// the mean flare. So the same question has an answer for a shipping font
    /// that declares nothing.
    pub terminals_measured: TerminalMeasure,
}

/// Round to a tenth of a font unit: what the eye can tell, and clean JSON.
fn tidy(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

fn terminal_kind(t: &Terminal) -> &'static str {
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

/// The ten numbers. Most come from the existing measurement; terminals and
/// kerning are read straight off the style and the kern table. `detailed`
/// adds the full p5/10/25/50/75/90/95 fan beside the main median and
/// p10/p90.
pub fn qualities(font: &Font, detailed: bool) -> crate::Result<FontQualities> {
    let m = &font.metrics;
    let upm = f64::from(m.upm);
    let measure = measure_font(font)?;

    let mean_stddev = |s: &crate::measure::Spread| -> (f64, f64) {
        (s.mean.unwrap_or(0.0), s.stddev.unwrap_or(0.0))
    };
    let (stem_mean, stem_stddev) = mean_stddev(&measure.vertical_stem);
    let thin_mean = measure.horizontal_stem.mean.unwrap_or(stem_mean);
    let measured_contrast = if stem_mean > 0.0 {
        (1.0 - thin_mean / stem_mean).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let (left_mean, left_stddev) = mean_stddev(&measure.left_sidebearing);
    let (right_mean, right_stddev) = mean_stddev(&measure.right_sidebearing);
    let stem_fan = if detailed {
        measure.vertical_stem.fan.clone()
    } else {
        None
    };
    let left_fan = if detailed {
        measure.left_sidebearing.fan.clone()
    } else {
        None
    };
    let right_fan = if detailed {
        measure.right_sidebearing.fan.clone()
    } else {
        None
    };

    let advances: Vec<f64> = font
        .ordered_glyphs()
        // A mark takes no room on the line: the set width is that of the
        // letters.
        .filter(|g| (!g.outline.is_empty() || g.name == "space") && !g.is_mark() && g.advance > 0.0)
        .map(|g| g.advance)
        .collect();
    let advance_mean = advances.iter().sum::<f64>() / advances.len().max(1) as f64;
    let advance_stddev = (advances
        .iter()
        .map(|a| (a - advance_mean).powi(2))
        .sum::<f64>()
        / advances.len().max(1) as f64)
        .sqrt();
    let mut advance_ratios: Vec<f64> = advances.iter().map(|a| a / upm).collect();
    advance_ratios.sort_by(|a, b| a.total_cmp(b));
    let advance_fan = percentiles_of(&advance_ratios);

    // Round glyphs overshoot. The rule is the design's intent, and the
    // measure is what the outlines actually do. Only letters whose top is a
    // round shape count: the top of b and d is the end of their stem, which
    // in no face sits on a line.
    let round = ["o", "O", "c", "e", "p", "q"];
    let overshoots: Vec<f64> = round
        .iter()
        .filter_map(|n| font.glyph(n).ok())
        .filter_map(|g| crate::measure::measure_glyph(font, g).ok())
        .filter_map(|g| g.overshoot_top)
        .collect();
    let measured_overshoot = overshoots.iter().sum::<f64>() / overshoots.len().max(1) as f64;

    let default = &font.style.rules.terminal_default;
    let (serif_reach, serif_depth, ball_scale) = match default {
        Terminal::Serif { reach, depth } => (Some(*reach), Some(*depth), None),
        Terminal::Ball { scale } => (None, None, Some(*scale)),
        _ => (None, None, None),
    };

    let (aperture_mean, aperture_glyphs) = crate::measure::aperture_mean(font)?;

    let mut kern_values: Vec<f64> = font
        .kerning
        .values()
        .flat_map(|inner| inner.values())
        .map(|v| v.abs())
        .collect();
    kern_values.sort_by(|a, b| a.total_cmp(b));
    let pairs = kern_values.len();
    let mean_magnitude = kern_values.iter().sum::<f64>() / pairs.max(1) as f64;
    let max_magnitude = kern_values.last().copied().unwrap_or(0.0);
    let kern_fan = percentiles_of(&kern_values);

    // The ink's centre of gravity, per glyph with ink, as `font balance`
    // reads it. This is the raw bias of the centroid from the cell centre, in
    // font units, before the pull of a quarter against the weight.
    let mut biases_x = Vec::new();
    let mut biases_y = Vec::new();
    let mut distances = Vec::new();
    for glyph in font
        .ordered_glyphs()
        .filter(|g| !g.is_mark() && g.advance > 0.0)
    {
        if let Some(bias) = crate::han_balance::mass_center_bias(font, glyph)? {
            biases_x.push(bias.x);
            biases_y.push(bias.y);
            distances.push(bias.hypot());
        }
    }
    let mass_count = distances.len();
    let mean_bias = |values: &[f64]| -> Option<f64> {
        if mass_count == 0 {
            None
        } else {
            Some(tidy(values.iter().sum::<f64>() / mass_count as f64))
        }
    };
    let mean_x_bias = mean_bias(&biases_x);
    let mean_y_bias = mean_bias(&biases_y);
    distances.sort_by(|a, b| a.total_cmp(b));
    let distance_fan = percentiles_of(&distances);
    let distance_fan = PercentileFan {
        p5: distance_fan.p5.map(tidy),
        p10: distance_fan.p10.map(tidy),
        p25: distance_fan.p25.map(tidy),
        p50: distance_fan.p50.map(tidy),
        p75: distance_fan.p75.map(tidy),
        p90: distance_fan.p90.map(tidy),
        p95: distance_fan.p95.map(tidy),
    };

    Ok(FontQualities {
        proportions: Proportions {
            x_height_to_upm: m.x_height / upm,
            cap_height_to_upm: m.cap_height / upm,
            ascender_to_upm: m.ascender / upm,
            descender_to_upm: m.descender / upm,
        },
        stem_weight: StemWeight {
            pen_width_to_upm: font.style.pen.width / upm,
            mean: stem_mean,
            stddev: stem_stddev,
            count: measure.vertical_stem.count,
            median: measure.vertical_stem.median,
            p10: measure.vertical_stem.p10,
            p90: measure.vertical_stem.p90,
            fan: stem_fan,
        },
        contrast: Contrast {
            pen_contrast: font.style.pen.contrast,
            measured: (measured_contrast * 1000.0).round() / 1000.0,
        },
        set_width: SetWidth {
            mean_advance_to_upm: advance_mean / upm,
            stddev_advance_to_upm: advance_stddev / upm,
            count: advances.len(),
            median_advance_to_upm: advance_fan.p50,
            p10_advance_to_upm: advance_fan.p10,
            p90_advance_to_upm: advance_fan.p90,
            fan: detailed.then_some(advance_fan),
        },
        sidebearings: SidebearingRhythm {
            left_mean,
            left_stddev,
            right_mean,
            right_stddev,
            count: measure.left_sidebearing.count,
            left_median: measure.left_sidebearing.median,
            left_p10: measure.left_sidebearing.p10,
            left_p90: measure.left_sidebearing.p90,
            right_median: measure.right_sidebearing.median,
            right_p10: measure.right_sidebearing.p10,
            right_p90: measure.right_sidebearing.p90,
            left_fan,
            right_fan,
        },
        aperture: Aperture {
            mean_x_heights: aperture_mean,
            glyphs: aperture_glyphs,
        },
        overshoot: Overshoot {
            rule: font.style.rules.overshoot,
            measured_mean: measured_overshoot,
        },
        stress: Stress {
            pen_angle_deg: font.style.pen.angle_deg,
            italic_angle_deg: m.italic_angle,
        },
        terminals: Terminals {
            default: terminal_kind(default).to_owned(),
            serif_reach,
            serif_depth,
            ball_scale,
            join_thinning: font.style.rules.join_thinning,
        },
        kerning: KerningFigure {
            pairs,
            mean_magnitude,
            max_magnitude,
            median_magnitude: kern_fan.p50,
            p10_magnitude: kern_fan.p10,
            p90_magnitude: kern_fan.p90,
            fan: detailed.then_some(kern_fan),
        },
        mass_center: MassCenter {
            count: mass_count,
            mean_x_bias,
            mean_y_bias,
            distance_median: distance_fan.p50,
            distance_p10: distance_fan.p10,
            distance_p90: distance_fan.p90,
            distance_fan: detailed.then_some(distance_fan),
        },
        terminals_measured: measure.terminals_measured.clone(),
    })
}
