//! A stroke's width as a pipeline: steps that turn the width that its keys
//! state into the width that a style draws. A step is a constant or a
//! function of one variable of the face: how heavy it is, how far it slants,
//! how much contrast its pen has. So one drawing is right in every style of
//! a family, and nothing is set style by style.
//!
//! The contradiction that the pipeline dissolves: a relation between a
//! stroke and its face gives one description for every weight, but a
//! language of relations turns a letter into a program, which few designers
//! write (Metafont, 1977). Here a relation is data: a named function that
//! was measured from shipping faces, or a line through points that the font
//! states itself. The steps of a stroke are a list, read from first to
//! last.
//!
//! The four named functions were measured on 2026-11-15 in 26 upright
//! faces of five families (Arial, Verdana, Tahoma, Helvetica Neue, Avenir
//! Next), with `font import-ttf` and `glyph measure`. Each is the median of
//! a stroke's thickness over the stem of `n`, by how heavy the face is, and
//! is stated beside what the same stroke is in a regular weight. So a
//! stroke's keys say what it is in a Regular, and the function says how
//! that changes:
//!
//! | heaviness      | faces | bowl | bar  | arch | capital bar |
//! |----------------|-------|------|------|------|-------------|
//! | under 0.10     | 4     | 0.96 | 0.89 | 0.91 | 0.94        |
//! | 0.10 to 0.19   | 7     | 0.95 | 0.79 | 0.85 | 0.93        |
//! | 0.19 to 0.23   | 4     | 0.82 | 0.66 | 0.72 | 0.94        |
//! | 0.23 to 0.29   | 6     | 0.79 | 0.63 | 0.71 | 0.90        |
//! | over 0.29      | 5     | 0.73 | 0.58 | 0.72 | 0.86        |
//!
//! (`bowl`: the left side of `a`; `bar`: the thinnest level stroke of `e`;
//! `arch`: the top of the arch of `n`; `capital bar`: the bar of `H`.)
//!
//! The same faces show no relation to the weight in four other strokes,
//! which are constants, named too: the sides of `o` are 1.03 to 1.06 of
//! the stem (`round`, 1.05), a capital's stem 1.04 to 1.08 (`capital`,
//! 1.06), the diagonal of `v` 0.91 to 0.95 (`diagonal`, 0.93), and the
//! stems of `0` and `1` 1.00 to 1.06 (`figure`, 1.03). A font states any
//! other constant with `times`.
//!
//! Two relations were looked for and not found, so they have no function:
//! the inner stem of `m` is as thick as the outer ones at every weight, and
//! an italic's stem is 0.97 to 1.02 of its upright's whatever the slant.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::model::{Glyph, WidthProfile};
use crate::ops::Op;
use crate::{Error, ErrorCode, Result};

/// A variable of the face that a step may follow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FaceVariable {
    /// How heavy the style is: its pen's width over the x-height. A regular
    /// text face is near 0.17, a bold one near 0.26, a black one over 0.33.
    Weight,
    /// How far the style leans, in degrees from upright, as a positive
    /// number: 12 for a common italic.
    Slant,
    /// The contrast of the style's pen: 0 for a pen that is as thick across
    /// as upright.
    Contrast,
}

/// The variables of the style that draws a glyph.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Face {
    pub weight: f64,
    pub slant: f64,
    pub contrast: f64,
}

impl Face {
    fn value(&self, variable: FaceVariable) -> f64 {
        match variable {
            FaceVariable::Weight => self.weight,
            FaceVariable::Slant => self.slant,
            FaceVariable::Contrast => self.contrast,
        }
    }
}

/// What text faces do with a kind of stroke, measured from them. The first
/// four are functions of the weight, as a multiplier beside the regular
/// weight (1 at a heaviness of 0.17). The last four are constants.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum NamedRule {
    /// A bowl that faces a stem (`a`, `e`, `s`): whole in a regular weight,
    /// thinner as the face grows heavier, or the letter clots.
    Bowl,
    /// A level stroke of a lowercase letter (the bar of `e`, `f`, `t`):
    /// level strokes read heavier than upright ones, more so in a bold.
    Bar,
    /// The top of an arch, where it leaves its stem (`n`, `m`, `h`, `u`).
    Arch,
    /// The bar of a capital (`H`, `A`, `E`).
    CapitalBar,
    /// The side of a round letter (`o`, `c`, `O`): 1.05 of the stem at every
    /// weight, since a curve is at its full thickness in one place only.
    Round,
    /// The stem of a capital: 1.06 of the lowercase stem at every weight.
    Capital,
    /// A diagonal (`v`, `w`, `x`, `y`, `k`): 0.93 of the stem at every
    /// weight.
    Diagonal,
    /// The stem of a figure: 1.03 of the lowercase stem at every weight.
    Figure,
}

impl NamedRule {
    /// The measured points: heaviness, and the multiplier beside a regular.
    fn points(self) -> &'static [(f64, f64)] {
        match self {
            NamedRule::Bowl => &[(0.17, 1.0), (0.21, 0.86), (0.26, 0.83), (0.33, 0.77)],
            NamedRule::Bar => &[
                (0.06, 1.13),
                (0.17, 1.0),
                (0.21, 0.84),
                (0.26, 0.80),
                (0.33, 0.73),
            ],
            NamedRule::Arch => &[(0.06, 1.07), (0.17, 1.0), (0.21, 0.85), (0.33, 0.85)],
            NamedRule::CapitalBar => &[(0.17, 1.0), (0.26, 0.97), (0.33, 0.92)],
            NamedRule::Round => &[(0.17, 1.05)],
            NamedRule::Capital => &[(0.17, 1.06)],
            NamedRule::Diagonal => &[(0.17, 0.93)],
            NamedRule::Figure => &[(0.17, 1.03)],
        }
    }

    /// The multiplier at a heaviness.
    pub fn at(self, weight: f64) -> f64 {
        along(self.points(), weight)
    }
}

/// One step of a stroke's width pipeline. Each step takes the factor that
/// the steps before it left (a fraction of the pen's width) and gives the
/// next one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WidthStep {
    /// Multiply by a constant: `{"times": 0.93}` for a diagonal.
    Times(f64),
    /// Multiply by a measured function of the weight: `{"rule": "bowl"}`.
    Rule(NamedRule),
    /// Multiply by a function of a variable of the face that the font states
    /// itself, as a line through points: `{"of": {"variable": "slant",
    /// "points": [[0, 1], [12, 0.97]]}}`. Before the first point and after
    /// the last, the function keeps their values.
    Of {
        variable: FaceVariable,
        points: Vec<(f64, f64)>,
    },
    /// Never thinner than this fraction of the pen: `{"at_least": 0.6}`
    /// keeps a hairline from vanishing in a black weight.
    AtLeast(f64),
    /// Never thicker than this fraction of the pen: `{"at_most": 1}`.
    AtMost(f64),
    /// Its own steps, only for the keys in a stretch of the stroke, from
    /// `from` to `to` along it (0 at its start, 1 at its end):
    /// `{"within": {"from": 0, "to": 0.5, "steps": [{"rule": "arch"}]}}`.
    /// The keys outside the stretch stay as they are, and the width runs in
    /// a line between a key inside and the next one outside. So the top of
    /// the arch of `n` follows the arch rule while the leg that the same
    /// stroke draws keeps the width of a stem.
    Within {
        from: f64,
        to: f64,
        steps: Vec<WidthStep>,
    },
}

impl WidthStep {
    /// The factor that this step makes of `factor`, the width of the key at
    /// `t` along the stroke, in a style.
    pub fn apply(&self, t: f64, factor: f64, face: &Face) -> f64 {
        match self {
            WidthStep::Times(by) => factor * by,
            WidthStep::Rule(rule) => factor * rule.at(face.weight),
            WidthStep::Of { variable, points } => factor * along(points, face.value(*variable)),
            WidthStep::AtLeast(least) => factor.max(*least),
            WidthStep::AtMost(most) => factor.min(*most),
            WidthStep::Within { from, to, steps } => {
                if (*from..=*to).contains(&t) {
                    through(steps, t, factor, face)
                } else {
                    factor
                }
            }
        }
    }

    pub fn validate(&self) -> Result<()> {
        let positive = |v: f64| v.is_finite() && v > 0.0;
        let fine = match self {
            WidthStep::Times(v) | WidthStep::AtLeast(v) | WidthStep::AtMost(v) => positive(*v),
            WidthStep::Rule(_) => true,
            WidthStep::Of { points, .. } => {
                !points.is_empty()
                    && points.iter().all(|(x, y)| x.is_finite() && positive(*y))
                    && points.is_sorted_by(|a, b| a.0 < b.0)
            }
            WidthStep::Within { from, to, steps } => {
                if !(0.0 <= *from && from <= to && *to <= 1.0) {
                    return Err(Error::new(
                        ErrorCode::Validation,
                        "a stretch of a stroke needs 0 <= from <= to <= 1",
                    ));
                }
                for step in steps {
                    step.validate()?;
                }
                true
            }
        };
        if fine {
            Ok(())
        } else {
            Err(Error::new(
                ErrorCode::Validation,
                "a width step needs a factor greater than 0; a function needs one point or more, in rising order of its variable",
            ))
        }
    }
}

/// The value at `x` of the line through `points`, which rise in x. Before
/// the first point and after the last, the line keeps their values.
fn along(points: &[(f64, f64)], x: f64) -> f64 {
    let (Some(first), Some(last)) = (points.first(), points.last()) else {
        return 1.0;
    };
    if x <= first.0 {
        return first.1;
    }
    if x >= last.0 {
        return last.1;
    }
    for pair in points.windows(2) {
        let ((x0, y0), (x1, y1)) = (pair[0], pair[1]);
        if x <= x1 {
            return y0 + (y1 - y0) * (x - x0) / (x1 - x0);
        }
    }
    last.1
}

/// The factor that `steps` make of `factor`, the width of the key at `t`
/// along the stroke, in a style, read first to last.
pub fn through(steps: &[WidthStep], t: f64, factor: f64, face: &Face) -> f64 {
    steps.iter().fold(factor, |f, step| step.apply(t, f, face))
}

/// The op that gives stroke `stroke` of `glyph` the width `width`: the same
/// `SetStrokes` that a skeleton edit makes, so it is one undo step. The
/// stroke's skeleton, role and ends stay.
pub fn set_width_op(glyph: &Glyph, stroke: &str, width: WidthProfile) -> Result<Op> {
    if glyph.baked {
        return Err(Error::new(
            ErrorCode::Validation,
            format!(
                "glyph `{}` is baked; its strokes do not drive it",
                glyph.name
            ),
        )
        .with_hint("Run `glyph unbake` (or `glyph extract-strokes`) first."));
    }
    let Some(i) = glyph.strokes.iter().position(|s| s.id == stroke) else {
        let known: Vec<&str> = glyph.strokes.iter().map(|s| s.id.as_str()).collect();
        return Err(Error::new(
            ErrorCode::NotFound,
            format!("glyph `{}` has no stroke `{stroke}`", glyph.name),
        )
        .with_hint(if known.is_empty() {
            "It has no strokes yet: add one with `glyph add-stroke`.".to_owned()
        } else {
            format!("Its strokes are: {}.", known.join(", "))
        }));
    };
    width.validate()?;
    let mut strokes = glyph.strokes.clone();
    strokes[i].width = width;
    Ok(Op::SetStrokes {
        glyph: glyph.name.clone(),
        strokes,
    })
}
