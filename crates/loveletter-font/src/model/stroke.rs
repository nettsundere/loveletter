use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{SvgPath, Terminal};
use crate::{Error, ErrorCode, Result};

/// One stroke of a glyph: a skeleton path swept by the pen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Stroke {
    /// Stable name within the glyph, for example `stem` or `bowl`.
    pub id: String,
    #[serde(default)]
    pub role: StrokeRole,
    pub skeleton: SvgPath,
    #[serde(default)]
    pub start: Option<Terminal>,
    #[serde(default)]
    pub end: Option<Terminal>,
    #[serde(default)]
    pub width: WidthProfile,
    /// The flourish that `glyph flourish` gave the stroke: the stroke that it
    /// added (a canopy) or the one that it reshaped (an under-sweep, a longer
    /// bar). `glyph flourish --remove` reads it to take the flourish off
    /// again. `None` for every other stroke, and for a flourish drawn by
    /// hand.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flourish: Option<Flourish>,
}

/// The kinds of flourish that `glyph flourish` draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FlourishKind {
    /// A stroke that curls at the left of a capital and sweeps over the
    /// letters that follow it. It ends rising, so a pointed pen ends it as
    /// a hairline.
    Canopy,
    /// The turn of a descender (g, j, y) made into a wide loop under the
    /// letter before it.
    Undersweep,
    /// A crossbar with free ends (t) made longer, with a slight wave, so
    /// that it reaches a little past the letters beside it.
    Bar,
}

impl FlourishKind {
    /// Every kind, in the order in which a glyph is tried for them.
    pub const ALL: [FlourishKind; 3] = [
        FlourishKind::Canopy,
        FlourishKind::Undersweep,
        FlourishKind::Bar,
    ];

    /// The name as the JSON and the command line spell it.
    pub fn id(self) -> &'static str {
        match self {
            FlourishKind::Canopy => "canopy",
            FlourishKind::Undersweep => "undersweep",
            FlourishKind::Bar => "bar",
        }
    }
}

/// What `glyph flourish` did to a stroke (see [`Stroke::flourish`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Flourish {
    pub kind: FlourishKind,
    /// How far the flourish reaches, as a factor of its usual size.
    pub reach: f64,
    /// The skeleton that the stroke had before the flourish reshaped it.
    /// `None` for a stroke that the flourish added.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plain: Option<SvgPath>,
}

impl Stroke {
    pub fn validate(&self) -> Result<()> {
        if self.id.trim().is_empty() {
            return Err(Error::new(
                ErrorCode::Validation,
                "stroke id must not be empty",
            ));
        }
        if self.skeleton.is_empty() {
            return Err(Error::new(
                ErrorCode::Validation,
                format!("stroke `{}` has an empty skeleton", self.id),
            ));
        }
        self.skeleton.to_bezpath()?;
        self.width.validate()
    }
}

/// The part that a stroke plays in its letter. The Latin roles set the pen
/// width by the font's rules. The Han kinds (横 竖 撇 捺 点 提 折 钩) also give
/// the stroke its shape. A stroke of a Han kind that sets no width or end of
/// its own is drawn with the kind's width and end, relative to the pen, and
/// every corner on it turns as a 折. A Han kind names how the stroke ends,
/// as its Chinese name does: 横折钩 is a `gou` whose skeleton turns at the
/// 折. The JSON also accepts a Han kind by its character (`"撇"` for
/// `"pie"`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum StrokeRole {
    /// Stem: a main vertical or diagonal (l, n, v), at the rules' stem scale.
    #[default]
    Stem,
    /// Bowl: a round stroke (o, the bowl of b), overshooting its lines.
    Bowl,
    /// Arm: a stroke leaving a stem (E's arms, k's legs), at the pen width.
    Arm,
    /// Hairline: a thin stroke, at the rules' hairline ratio.
    Hairline,
    /// Crossbar: a bar across stems (H, e, t), at the pen width.
    Crossbar,
    /// Flourish: a stroke that only decorates the letter (a canopy over a
    /// capital, a swash), at the pen width. In a joined font the letter is
    /// never entered or left by it, wherever it stands among the strokes.
    Flourish,
    /// Join: a stroke that only joins the letter to its neighbours in a
    /// joined font (a lead-in from the left, a tail out to the right), drawn
    /// as a stem. A letter that starts a word is drawn without its join at
    /// the start, one that ends a word without its join at the end.
    Join,
    /// 横 héng, horizontal: level, left to right; the pen's contrast keeps it lighter than a 竖.
    #[serde(alias = "横")]
    Heng,
    /// 竖 shù, vertical: top to bottom at full weight.
    #[serde(alias = "竖")]
    Shu,
    /// 撇 piě, left-falling: sweeps down to the left and tapers to a point.
    #[serde(alias = "撇")]
    Pie,
    /// 捺 nà, right-falling: swells down to the right and ends in a wide foot cut flat.
    #[serde(alias = "捺")]
    Na,
    /// 点 diǎn, dot: a short teardrop, narrow where it starts and full where it ends.
    #[serde(alias = "点")]
    Dian,
    /// 提 tí, rising: a short stroke up to the right, from a heavy start to a point.
    #[serde(alias = "提")]
    Ti,
    /// 折 zhé, turn: a stroke that turns a corner (横折 竖折), with a clean square shoulder.
    #[serde(alias = "折")]
    Zhe,
    /// 钩 gōu, hook: the skeleton's last piece flicks out to a point (竖钩 横折钩 卧钩); a one-piece skeleton hooks over its last fifth.
    #[serde(alias = "钩")]
    Gou,
}

impl StrokeRole {
    /// Every role, Latin first and then the Han kinds in their
    /// traditional order (横 竖 撇 捺 点 提 折 钩), in the order of a menu.
    pub const ALL: [StrokeRole; 15] = [
        StrokeRole::Stem,
        StrokeRole::Bowl,
        StrokeRole::Arm,
        StrokeRole::Hairline,
        StrokeRole::Crossbar,
        StrokeRole::Flourish,
        StrokeRole::Join,
        StrokeRole::Heng,
        StrokeRole::Shu,
        StrokeRole::Pie,
        StrokeRole::Na,
        StrokeRole::Dian,
        StrokeRole::Ti,
        StrokeRole::Zhe,
        StrokeRole::Gou,
    ];

    /// Whether this is a Han stroke kind, which shapes the stroke as well
    /// as naming it.
    pub fn is_han(self) -> bool {
        !matches!(
            self,
            StrokeRole::Stem
                | StrokeRole::Bowl
                | StrokeRole::Arm
                | StrokeRole::Hairline
                | StrokeRole::Crossbar
                | StrokeRole::Flourish
                | StrokeRole::Join
        )
    }

    /// The name as the JSON spells it: `stem`, `pie`.
    pub fn id(self) -> &'static str {
        match self {
            StrokeRole::Stem => "stem",
            StrokeRole::Bowl => "bowl",
            StrokeRole::Arm => "arm",
            StrokeRole::Hairline => "hairline",
            StrokeRole::Crossbar => "crossbar",
            StrokeRole::Flourish => "flourish",
            StrokeRole::Join => "join",
            StrokeRole::Heng => "heng",
            StrokeRole::Shu => "shu",
            StrokeRole::Pie => "pie",
            StrokeRole::Na => "na",
            StrokeRole::Dian => "dian",
            StrokeRole::Ti => "ti",
            StrokeRole::Zhe => "zhe",
            StrokeRole::Gou => "gou",
        }
    }

    /// The English name, which is also the caption's key in the apps.
    pub fn word(self) -> &'static str {
        match self {
            StrokeRole::Stem => "Stem",
            StrokeRole::Bowl => "Bowl",
            StrokeRole::Arm => "Arm",
            StrokeRole::Hairline => "Hairline",
            StrokeRole::Crossbar => "Crossbar",
            StrokeRole::Flourish => "Flourish",
            StrokeRole::Join => "Join",
            StrokeRole::Heng => "横 héng, horizontal",
            StrokeRole::Shu => "竖 shù, vertical",
            StrokeRole::Pie => "撇 piě, left-falling",
            StrokeRole::Na => "捺 nà, right-falling",
            StrokeRole::Dian => "点 diǎn, dot",
            StrokeRole::Ti => "提 tí, rising",
            StrokeRole::Zhe => "折 zhé, turn",
            StrokeRole::Gou => "钩 gōu, hook",
        }
    }

    /// The role, written as the JSON writes it (`pie`) or by its Chinese
    /// name (`撇`). None for anything else.
    pub fn parse(text: &str) -> Option<StrokeRole> {
        let text = text.trim();
        StrokeRole::ALL.into_iter().find(|r| {
            r.id().eq_ignore_ascii_case(text)
                || (r.is_han() && r.word().split(' ').next() == Some(text))
        })
    }
}

/// How the width changes along the skeleton.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum WidthProfile {
    #[default]
    Uniform,
    /// `(t, factor)` pairs, t from 0 to 1 along the skeleton, factor relative to the pen width.
    Keyframes { keys: Vec<(f64, f64)> },
    /// Keyframes that say what the stroke is in a regular weight, and the
    /// steps that turn them into what each style draws: constants and
    /// functions of the face's weight, slant and contrast
    /// ([`crate::width_rules`]). So one drawing is right in every weight:
    /// with `{"rule": "bowl"}` the bowl of `a` is whole in a Regular, where
    /// it would read thin otherwise, and thinned in a Bold, where it would
    /// clot. No keys stand for the whole pen.
    Pipeline {
        #[serde(default)]
        keys: Vec<(f64, f64)>,
        steps: Vec<crate::width_rules::WidthStep>,
    },
}

impl WidthProfile {
    /// The profile with every width factor multiplied by `by`. A uniform
    /// profile becomes a flat pair of keyframes holding the factor, since
    /// the pen alone cannot express "the whole pen times this".
    pub fn scaled(&self, by: f64) -> WidthProfile {
        if (by - 1.0).abs() < 1e-9 {
            return self.clone();
        }
        match self {
            WidthProfile::Uniform => WidthProfile::Keyframes {
                keys: vec![(0.0, by), (1.0, by)],
            },
            WidthProfile::Keyframes { keys } => WidthProfile::Keyframes {
                keys: keys.iter().map(|(t, f)| (*t, f * by)).collect(),
            },
            WidthProfile::Pipeline { keys, steps } => WidthProfile::Pipeline {
                keys: if keys.is_empty() {
                    vec![(0.0, by), (1.0, by)]
                } else {
                    keys.iter().map(|(t, f)| (*t, f * by)).collect()
                },
                steps: steps.clone(),
            },
        }
    }

    /// The profile's keyframes, whichever kind it is; none for a uniform one.
    pub fn keys(&self) -> &[(f64, f64)] {
        match self {
            WidthProfile::Uniform => &[],
            WidthProfile::Keyframes { keys } | WidthProfile::Pipeline { keys, .. } => keys,
        }
    }

    /// Whether the profile is a pipeline, whose width follows the style.
    pub fn is_pipeline(&self) -> bool {
        matches!(self, WidthProfile::Pipeline { .. })
    }

    /// The profile as a style draws it: plain keyframes, with the steps of
    /// a pipeline worked into each key. Any other profile is itself.
    pub fn drawn_in(&self, face: &crate::width_rules::Face) -> WidthProfile {
        match self {
            WidthProfile::Pipeline { keys, steps } => {
                let whole = [(0.0, 1.0), (1.0, 1.0)];
                let keys: &[(f64, f64)] = if keys.is_empty() { &whole } else { keys };
                WidthProfile::Keyframes {
                    keys: keys
                        .iter()
                        .map(|(t, f)| (*t, crate::width_rules::through(steps, *t, *f, face)))
                        .collect(),
                }
            }
            other => other.clone(),
        }
    }

    pub fn validate(&self) -> Result<()> {
        if let WidthProfile::Pipeline { steps, .. } = self {
            for step in steps {
                step.validate()?;
            }
        }
        if let WidthProfile::Keyframes { keys } | WidthProfile::Pipeline { keys, .. } = self {
            for (t, f) in keys {
                if !((0.0..=1.0).contains(t) && f.is_finite() && *f > 0.0) {
                    return Err(Error::new(
                        ErrorCode::Validation,
                        "width keyframes need t in 0..=1 and a factor greater than 0",
                    ));
                }
            }
        }
        Ok(())
    }
}
