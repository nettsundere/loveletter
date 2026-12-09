//! What a font aims at in the weight of its ideographs. There are two aims,
//! and a font chooses one:
//!
//! - **Even colour.** Each ideograph gets its own pen scale, so that its ink
//!   meets the median of the set (`font even`). The review reports a dark or
//!   a light spot in the line (`too_dense`, `too_light`).
//! - **One pen.** Every ideograph is drawn with the style's pen, as a person
//!   chose. A dense character then sets a darker grey than a simple one, on
//!   purpose. The review reports no dark or light spot, and `font even`
//!   refuses to undo the choice.
//!
//! A font that never chose aims at even colour, as every font did before
//! the choice existed. Both aims keep the white between strokes: a crowded
//! character is still drawn with a thinner pen (see `expand`).
//!
//! Choosing one pen also removes, in the same undo step, every pen scale
//! that `font even` or an earlier pass stored on an ideograph, or on a form
//! of one that characters place whole (`uni7AF9.top`). Otherwise the
//! font would say one pen while each ideograph kept the pen of its old
//! levelling. Two kinds of pen stay, because a person set them: a most that
//! a glyph may be drawn at (`glyph set-pen-scale --at-most`), and a pen of a
//! glyph's own (`glyph set-pen`). The reply lists both with the command that
//! frees each.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::han_evenness::{PEN_SCALE_BAND, ideograph};
use crate::model::{Font, Glyph};
use crate::ops::Op;
use crate::{Error, ErrorCode, Result};

/// What the font aims at in the weight of its ideographs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WeightPolicy {
    /// Each ideograph's ink meets the set's median, through a pen scale of
    /// its own within the band (`font even`).
    #[default]
    EvenColour,
    /// Every ideograph is drawn with the style's pen.
    OnePen,
}

impl WeightPolicy {
    /// Whether this is even colour, the aim of a font that never chose.
    pub fn is_even_colour(&self) -> bool {
        *self == WeightPolicy::EvenColour
    }

    /// The policy's name on the command line: `even-colour` or `one-pen`.
    pub fn name(self) -> &'static str {
        match self {
            WeightPolicy::EvenColour => "even-colour",
            WeightPolicy::OnePen => "one-pen",
        }
    }
}

/// The font's weight policy, as `font weight-policy` reports it.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct WeightPolicyReport {
    /// `even_colour` (the policy of a font that never chose) or `one_pen`.
    pub policy: WeightPolicy,
    /// Under even colour, the range of pen scales that `font even` keeps
    /// each ideograph in. Outside it a stroke vanishes or a counter clogs at
    /// text size, so the range is fixed by measurement. `None` under one pen.
    pub band: Option<[f64; 2]>,
    /// Whether the review reports dark and light spots (`too_dense`,
    /// `too_light`) and `font score` an uneven colour. Only under even
    /// colour.
    pub colour_checks: bool,
    /// What the policy means for the font, in a sentence.
    pub means: String,
    /// The pen scales that choosing one pen removed from this style's
    /// ideographs, in the same undo step. Each glyph is now drawn with the
    /// style's pen. Only in the reply of that choice; a dry run lists what
    /// it would remove.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub cleared: Vec<ClearedPenScale>,
    /// Under one pen, every ideograph that this style still draws with
    /// another pen than the style's, with why and the command that brings
    /// it back to the style's pen. Empty under even colour.
    pub off_the_pen: Vec<OffThePen>,
    /// The command that chooses the other policy, or under one pen the one
    /// that removes the stored pen scales that are left.
    pub next_step: String,
}

/// An ideograph, or a form of one, whose stored pen scale choosing one pen
/// removed.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct ClearedPenScale {
    pub glyph: String,
    #[serde(rename = "char", skip_serializing_if = "Option::is_none")]
    pub ch: Option<char>,
    /// The share of the style's pen that the glyph was drawn with.
    pub pen_scale: f64,
}

/// Why an ideograph is drawn with another pen than its style's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum OffThePenKind {
    /// A pen scale that no person marked: what `font even` stores. Choosing
    /// one pen removes it, and the review reports one that is left
    /// (`off_one_pen`).
    PenScale,
    /// The most that a person allowed the glyph (`glyph set-pen-scale
    /// --at-most`). Choosing one pen keeps it, and the review does not ask
    /// for more.
    AtMost,
    /// A pen of the glyph's own (`glyph set-pen`). Choosing one pen keeps
    /// it, and the review reports it (`off_one_pen`).
    OwnPen,
}

/// An ideograph, or a form of one, that a style draws with another pen than
/// its own while the font draws every ideograph with one pen.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct OffThePen {
    pub glyph: String,
    #[serde(rename = "char", skip_serializing_if = "Option::is_none")]
    pub ch: Option<char>,
    pub kind: OffThePenKind,
    /// The width of the pen that the glyph is drawn with, in font units.
    pub pen_width: f64,
    /// The width of the style's pen, in font units.
    pub style_pen_width: f64,
    /// Why the glyph has that pen, in a sentence.
    pub why: String,
    /// The command that draws it with the style's pen.
    pub fix: String,
}

/// What `font weight-policy` reports for `font` under `policy`: the
/// policy that it has, or the one that a choice gives it. `cleared` holds the
/// pen scales that the choice removed, and those glyphs no longer count as
/// drawn off the pen.
pub fn report(
    font: &Font,
    policy: WeightPolicy,
    cleared: Vec<ClearedPenScale>,
) -> WeightPolicyReport {
    match policy {
        WeightPolicy::EvenColour => WeightPolicyReport {
            policy: WeightPolicy::EvenColour,
            band: Some([PEN_SCALE_BAND.0, PEN_SCALE_BAND.1]),
            colour_checks: true,
            means: "Each ideograph's ink should meet the set's median. `font even` gives each \
                    one the pen scale that does it, and the review reports a dark or a light \
                    spot."
                .into(),
            cleared,
            off_the_pen: Vec::new(),
            next_step: "`font weight-policy one-pen` draws every ideograph with the style's \
                        pen and stops the review asking for even colour."
                .into(),
        },
        WeightPolicy::OnePen => {
            let off_the_pen: Vec<OffThePen> = off_the_pen(font)
                .into_iter()
                .filter(|o| {
                    o.kind != OffThePenKind::PenScale || !cleared.iter().any(|c| c.glyph == o.glyph)
                })
                .collect();
            let left = off_the_pen
                .iter()
                .filter(|o| o.kind == OffThePenKind::PenScale)
                .count();
            let next_step = if left > 0 {
                format!(
                    "`font weight-policy one-pen` removes the {left} pen scales that keep \
                     ideographs of this style off the style's pen."
                )
            } else {
                "`font weight-policy even-colour` aims at an even colour again; `font even` \
                 then levels it."
                    .into()
            };
            WeightPolicyReport {
                policy: WeightPolicy::OnePen,
                band: None,
                colour_checks: false,
                means: "Every ideograph is drawn with the style's pen, so a dense character \
                        sets a darker grey on purpose. The review reports no dark or light \
                        spot, and `font even` refuses to run."
                    .into(),
                cleared,
                off_the_pen,
                next_step,
            }
        }
    }
}

/// What choosing a policy changes in one style.
#[derive(Debug, Clone, PartialEq)]
pub struct Choice {
    /// The change, as one undo step; `None` when the style has the policy
    /// and no pen scale is left to remove.
    pub op: Option<Op>,
    /// The pen scales that the change removes.
    pub cleared: Vec<ClearedPenScale>,
    /// Under one pen, the pens that a person set and the change keeps: a
    /// most below the whole pen, or a pen of a glyph's own.
    pub kept: Vec<OffThePen>,
}

/// The label of the change that chooses one pen, and the summary that
/// `history` gives it.
const ONE_PEN_LABEL: &str = "draw every ideograph with one pen";

/// What choosing `policy` changes in `font`. Choosing even colour records
/// the choice. Choosing one pen records it and removes every pen scale that
/// keeps an ideograph off the style's pen, as one undo step. A most that a
/// person set, and a pen of a glyph's own, stay. In a font that has chosen
/// one pen already, the change removes the scales that are left.
pub fn choose(font: &Font, policy: WeightPolicy) -> Choice {
    let record = Op::SetWeightPolicy { policy };
    if policy.is_even_colour() {
        return Choice {
            op: (font.weight_policy != policy).then_some(record),
            cleared: Vec::new(),
            kept: Vec::new(),
        };
    }
    let kept: Vec<OffThePen> = off_the_pen(font)
        .into_iter()
        .filter(|o| o.kind != OffThePenKind::PenScale)
        .collect();
    let mut cleared: Vec<ClearedPenScale> = font
        .ordered_glyphs()
        .filter(|g| stored_scale(font, g).is_some())
        .map(|g| ClearedPenScale {
            glyph: g.name.clone(),
            ch: g.unicodes.first().copied(),
            pen_scale: g.pen_scale.unwrap_or(1.0),
        })
        .collect();
    // A batch defers the layout of composed characters to its end. Before
    // each op, it lays out again the op's character if a part of it moved
    // earlier in the batch, one character at a time. So the characters come
    // before the parts that they are built from, and no op finds a part that
    // moved: the batch lays every character out once, at its end. In glyph
    // order the parts came first, and in a levelled Italic those layouts
    // took 836 of the batch's 1,201 seconds.
    let depth = part_depths(font);
    cleared.sort_by_key(|c| std::cmp::Reverse(depth.get(c.glyph.as_str()).copied().unwrap_or(0)));
    let op = if cleared.is_empty() {
        (font.weight_policy != policy).then_some(record)
    } else {
        // The record of the choice comes first, even in a font that chose
        // one pen before: it carries the choice to the family's other
        // styles, each of which removes its own scales (see
        // `family::carry`).
        let mut ops = Vec::with_capacity(cleared.len() + 1);
        ops.push(record);
        ops.extend(cleared.iter().map(|c| Op::SetPenScale {
            glyph: c.glyph.clone(),
            scale: None,
            at_most: false,
        }));
        Some(Op::Batch {
            label: Some(ONE_PEN_LABEL.into()),
            ops,
        })
    };
    Choice { op, cleared, kept }
}

/// How many pen scales the font still stores on its ideographs after it
/// chose one pen: those that choosing one pen again removes. Zero under even
/// colour. The apps show the choice as mixed while some are left.
pub fn scales_left(font: &Font) -> usize {
    if font.weight_policy.is_even_colour() {
        return 0;
    }
    font.glyphs
        .values()
        .filter(|g| stored_scale(font, g).is_some())
        .count()
}

/// The op that gives the font this policy, as [`choose`] makes it, or
/// `None` when there is nothing to change.
pub fn set_op(font: &Font, policy: WeightPolicy) -> Option<Op> {
    choose(font, policy).op
}

/// The policy that `op` chooses, when it is the change that [`choose`]
/// makes: the record of a choice alone, or a batch that opens with it and
/// removes pen scales. Each style of a family works out its own part of such
/// a change.
pub fn chosen_by(op: &Op) -> Option<WeightPolicy> {
    match op {
        Op::SetWeightPolicy { policy } => Some(*policy),
        Op::Batch { ops, .. } => match ops.split_first() {
            Some((Op::SetWeightPolicy { policy }, rest))
                if rest.iter().all(|o| {
                    matches!(
                        o,
                        Op::SetPenScale {
                            scale: None,
                            at_most: false,
                            ..
                        }
                    )
                }) =>
            {
                Some(*policy)
            }
            _ => None,
        },
        _ => None,
    }
}

/// How many levels of parts each glyph is built on: 0 for a glyph that
/// places no other, one more than its deepest part for the rest. A part
/// counts whether the glyph places it or a composed character is drawn apart
/// from it (see `han_compose::drawn_apart_parts`). A glyph comes after every
/// part that it is built on when glyphs are ordered by this number.
fn part_depths(font: &Font) -> std::collections::HashMap<&str, usize> {
    // Parts nest a few levels deep. The bound stops a cycle of parts, which
    // a font can hold while it is being drawn.
    const DEEPEST: usize = 16;
    fn depth<'a>(
        font: &'a Font,
        name: &'a str,
        known: &mut std::collections::HashMap<&'a str, usize>,
        level: usize,
    ) -> usize {
        if let Some(d) = known.get(name) {
            return *d;
        }
        let Some(glyph) = font.glyphs.get(name) else {
            return 0;
        };
        if level >= DEEPEST {
            return 0;
        }
        let apart = crate::han_compose::drawn_apart_parts(font, glyph);
        let mut deepest = None;
        for base in glyph
            .components
            .iter()
            .map(|c| c.base.as_str())
            .chain(apart.iter().map(String::as_str))
        {
            let Some((base, _)) = font.glyphs.get_key_value(base) else {
                continue;
            };
            let d = depth(font, base.as_str(), known, level + 1);
            deepest = Some(deepest.map_or(d, |m: usize| m.max(d)));
        }
        let d = deepest.map_or(0, |m| m + 1);
        known.insert(glyph.name.as_str(), d);
        d
    }
    let mut known = std::collections::HashMap::new();
    for glyph in font
        .glyphs
        .values()
        .filter(|g| stored_scale(font, g).is_some())
    {
        depth(font, glyph.name.as_str(), &mut known, 0);
    }
    known
}

/// The pen scale that `glyph` stores, when it is of the ideographs (see
/// [`of_the_ideographs`]) and follows its style's pen at a share that no
/// person marked as a most. Choosing one pen removes such a scale.
fn stored_scale(font: &Font, glyph: &Glyph) -> Option<f64> {
    (!glyph.pen_scale_at_most && of_the_ideographs(font, glyph))
        .then_some(glyph.pen_scale)
        .flatten()
}

/// Whether the weight policy reaches `glyph`: an ideograph, or a form of
/// one without a code point of its own (`uni7AF9.top`, the top form of 竹;
/// `uni7530.left`; a form that `glyph position-form` states). A character
/// places such a form whole, drawn with the form's own pen. So a pen scale
/// left on the form shows inside every character that places it.
pub fn of_the_ideographs(font: &Font, glyph: &Glyph) -> bool {
    if ideograph(glyph) {
        return true;
    }
    if !glyph.unicodes.is_empty() {
        return false;
    }
    let base = match &glyph.position_form {
        Some(form) => form.of.as_str(),
        None => glyph.name.split('.').next().unwrap_or_default(),
    };
    if base == glyph.name {
        return false;
    }
    // A form of a character that the font does not draw itself is still a
    // part of the ideographs: its name gives the character (`uni2298F`).
    match font.glyphs.get(base) {
        Some(base) => ideograph(base),
        None => base
            .strip_prefix("uni")
            .filter(|hex| hex.len() == 4 || hex.len() == 5)
            .and_then(|hex| u32::from_str_radix(hex, 16).ok())
            .and_then(char::from_u32)
            .is_some_and(|c| crate::score::script_of_char(c) == Some("han")),
    }
}

/// Every ideograph of `font` that is drawn with another pen than its
/// style's: a stored pen scale, a most below the whole pen, or a pen of its
/// own. A font of even colour draws such pens on purpose; under one pen,
/// these are what the review and `font weight-policy` report.
pub fn off_the_pen(font: &Font) -> Vec<OffThePen> {
    font.ordered_glyphs()
        .filter(|g| of_the_ideographs(font, g))
        .filter_map(|g| off_the_pen_of(font, g))
        .collect()
}

/// Why `glyph` is drawn with another pen than its style's, if it is.
pub fn off_the_pen_of(font: &Font, glyph: &Glyph) -> Option<OffThePen> {
    let style_pen = &font.style_of(glyph).pen;
    let style_pen_width = style_pen.width;
    // A placeholder's own pen is its template's, not a person's. Accepting
    // the placeholder (`glyph derive`) clears it, and the glyph then follows
    // the style's pen, so the policy leaves that pen to the acceptance. Its
    // stored scale counts like any other.
    let own_pen = glyph.pen.is_some() && glyph.status != crate::model::GlyphStatus::Placeholder;
    let pen_width = if own_pen {
        font.pen_of(glyph).width
    } else {
        glyph.share_of(style_pen).width
    };
    let name = &glyph.name;
    let (kind, why, fix) = if own_pen {
        (
            OffThePenKind::OwnPen,
            "it has a pen of its own (`glyph set-pen`), so a change of the style's pen does \
             not reach it"
                .to_owned(),
            format!("glyph clear-pen {name}"),
        )
    } else {
        let scale = glyph.pen_scale?;
        if glyph.pen_scale_at_most {
            (
                OffThePenKind::AtMost,
                format!(
                    "a person set {scale} of the style's pen as the most that it may be drawn \
                     at (`glyph set-pen-scale --at-most`)"
                ),
                format!("glyph set-pen-scale {name} --scale 1"),
            )
        } else {
            (
                OffThePenKind::PenScale,
                format!("it keeps a pen scale of {scale} from an earlier levelling of the colour"),
                format!(
                    "glyph set-pen-scale {name} --scale 1 (or font weight-policy one-pen: \
                     every ideograph of the style at once)"
                ),
            )
        }
    };
    Some(OffThePen {
        glyph: name.clone(),
        ch: glyph.unicodes.first().copied(),
        kind,
        pen_width,
        style_pen_width,
        why,
        fix,
    })
}

/// What the review says about an ideograph, or a form of one, that its
/// style draws with another pen than the style's, while the font draws every ideograph with
/// one pen (`off_one_pen`):
/// - a stored pen scale gets a remark of medium weight, since nobody chose
///   the grey that it sets;
/// - a pen of the glyph's own gets a low one, since a person set it;
/// - a most that a person set (`glyph set-pen-scale --at-most`) gets none,
///   since the review never asks for more than that most.
///
/// Under even colour, each such pen is part of the levelling, and the review
/// says nothing about it.
pub(crate) fn finding(font: &Font, glyph: &Glyph) -> Option<crate::review::Finding> {
    use crate::review::{Finding, Severity};
    if font.weight_policy.is_even_colour() || !of_the_ideographs(font, glyph) {
        return None;
    }
    let off = off_the_pen_of(font, glyph)?;
    let widths = format!(
        "its pen is {} wide where the style's pen is {}",
        off.pen_width, off.style_pen_width
    );
    let (severity, message) = match off.kind {
        OffThePenKind::AtMost => return None,
        OffThePenKind::PenScale => {
            let grey = if off.pen_width > off.style_pen_width {
                "darker"
            } else {
                "lighter"
            };
            (
                Severity::Medium,
                format!(
                    "{widths}: {}. The font draws every ideograph with one pen (`font \
                     weight-policy`), so this one sets a {grey} grey than the characters \
                     beside it",
                    off.why
                ),
            )
        }
        OffThePenKind::OwnPen => (
            Severity::Low,
            format!(
                "{widths}: {}. The font draws every ideograph with one pen (`font \
                 weight-policy`)",
                off.why
            ),
        ),
    };
    Some(Finding {
        code: "off_one_pen".into(),
        severity,
        message,
        fix: off.fix,
    })
}

/// Refuse to level the colour of a font that chose one pen: `font even`
/// would undo the choice, ideograph by ideograph.
pub(crate) fn refuse_to_level(font: &Font) -> Result<()> {
    if font.weight_policy.is_even_colour() {
        return Ok(());
    }
    Err(Error::new(
        ErrorCode::Validation,
        "the font draws every ideograph with one pen (`font weight-policy`), and levelling the \
         colour would undo that choice",
    )
    .with_hint(
        "Run `font weight-policy even-colour` first if the set should have an even colour \
         instead.",
    ))
}
