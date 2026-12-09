//! What the person sees in the joins, and the join measure that is fitted
//! to it.
//!
//! `font join check` scores a pair from what it can measure:
//!
//! - how the halves meet;
//! - the ink that the join runs through;
//! - the white space between the letters;
//! - the ink at the seam.
//!
//! How much each of those matters is a guess until a person looks. So the
//! person marks pairs good or bad, with a comment if they like (`font join
//! mark`, the thumbs in the Join Check sheet). The measure then learns from
//! the marks (`font join learn`). loveletter fits the weight of each
//! feature so that every pair marked bad scores worse than every pair
//! marked good. The fit stays close to the measure's own weights, so a
//! handful of marks moves the weights only as far as needed. With no
//! learned weights, the measure uses its own.
//!
//! A mark belongs to its pair and to the drawings that the person judged.
//! Each mark keeps a fingerprint of both letters as they were drawn. Once
//! either letter is redrawn, the mark is stale: loveletter keeps and shows
//! it, and the pair waits for a new judgement. A mark also keeps the values
//! that the measure took from the pair when the mark was made. So the
//! measure can still learn what the person saw after the pair is redrawn or
//! corrected. A stale mark from before marks kept these values is left out
//! of learning.
//!
//! Marking is not the only judgement. A correction is one too. A person
//! who does one of these has looked at the pair and found it wanting:
//!
//! - kerns a joined pair by hand;
//! - sets apart a letter that joined (say, a capital that the engine joined);
//! - redraws a joined form by hand.
//!
//! A person who undoes a change that joined a letter, or that drew a
//! letter's forms again (`font join on --glyph`), shows that the engine
//! drew it wrong. Such a correction records a bad mark of its own
//! ([`implied_marks`]) on the pair as it stood. The mark goes in the same
//! history entry as the correction, so undoing the correction withdraws
//! its mark. A redraw of a letter is not a verdict on any pair and records
//! nothing.
//!
//! Every mark records who made it: the session's actor. The surfaces
//! ([`PERSON`]: `cli`, `gui-macos`, `gui-gtk`, `gui-windows`) are the person's own hands.
//! A session under any other name is an agent that named itself. loveletter
//! keeps an agent's marks apart: it counts and shows them, but the measure
//! never learns from them, and they never replace the person's marks.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::cursive::PairScore;
use crate::model::{Font, Glyph};
use crate::ops::Op;
use crate::{Error, ErrorCode, Result};

/// The surfaces that a person works through, by the names that sessions
/// give themselves. A mark made under any of these names is the person's
/// own. A session under any other name (`--actor claude`) belongs to an
/// agent, since each agent names itself, and its marks are kept apart. A
/// mark with no actor comes from before marks recorded one, and it counts
/// as the person's.
pub const PERSON: [&str; 4] = [CLI, MACOS_APP, LINUX_APP, WINDOWS_APP];

/// The name that the CLI gives its sessions when no `--actor` names one.
pub const CLI: &str = "cli";
/// The name that the macOS app gives its sessions.
pub const MACOS_APP: &str = "gui-macos";
/// The name that the Linux app gives its sessions.
pub const LINUX_APP: &str = "gui-gtk";
/// The name that the Windows app gives its sessions.
pub const WINDOWS_APP: &str = "gui-windows";

/// Whether marks made under this actor are the person's own.
pub fn is_person(actor: &str) -> bool {
    actor.is_empty() || PERSON.contains(&actor)
}

/// The actor of a mark, as replies show it: `unknown` for a mark from
/// before marks recorded one.
fn actor_name(actor: &str) -> String {
    if actor.is_empty() {
        "unknown".into()
    } else {
        actor.to_owned()
    }
}

/// What the person said about a pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum JoinVerdict {
    Good,
    Bad,
}

/// A pair of joined letters that the person judged by eye.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct JoinMark {
    pub left: String,
    pub right: String,
    pub verdict: JoinVerdict,
    /// The person's comment on the pair, in their own words. Empty when
    /// there is none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    /// Who made the mark: the session's actor (`cli`, `gui-macos`,
    /// `gui-gtk`, or the name that an agent gave itself with `--actor`).
    /// Empty for a mark from before marks recorded their maker.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub actor: String,
    /// The correction that implied the mark, in the words that the history
    /// uses (`kern o k = -40`, `set T apart`). Empty for a mark made by
    /// hand (`font join mark`, the thumbs in the Join Check sheet).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub implied_by: String,
    /// The values that the measure took from the pair when it was marked,
    /// by feature (see [`FEATURES`]). They record what the person judged,
    /// so the measure can still learn from the mark after the pair is
    /// redrawn or corrected. Empty for a mark from before marks kept
    /// features.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub features: BTreeMap<String, f64>,
    /// The fingerprints of the two letters' drawings when the pair was
    /// marked. Once either fingerprint differs, the mark is stale.
    pub drawings: [String; 2],
}

impl JoinMark {
    /// Whether the mark was made by hand, not implied by a correction.
    pub fn by_hand(&self) -> bool {
        self.implied_by.is_empty()
    }

    /// Whether the measure learns from the mark. That is true for a
    /// person's own mark that either kept its features or is on a pair
    /// still drawn as it was. An agent's mark is kept apart. A stale mark
    /// from before marks kept features has nothing left to teach.
    pub fn teaches(&self, font: &Font) -> bool {
        is_person(&self.actor) && (!self.features.is_empty() || !is_stale(font, self))
    }
}

/// The weights of the join measure, fitted to the person's marks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct JoinWeights {
    /// The weight of each feature in a pair's score, by its key (see
    /// [`FEATURES`]). A feature that is not named keeps the measure's own
    /// weight.
    pub weights: BTreeMap<String, f64>,
    /// How many marks the weights were learned from.
    pub marks: usize,
}

impl JoinWeights {
    /// Refuse weights that would make scores meaningless.
    pub fn validate(&self) -> Result<()> {
        if self
            .weights
            .values()
            .any(|w| !w.is_finite() || *w < 0.0 || *w > 1e6)
        {
            return Err(Error::new(
                ErrorCode::Validation,
                "a join weight must be a number from 0 up",
            )
            .with_hint("Run `font join learn` to fit the weights to your marks."));
        }
        Ok(())
    }
}

/// One value that the join measure takes from a pair.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Feature {
    /// Its key in a pair's `features` and in the learned weights.
    pub key: &'static str,
    /// What it is, in the user's words.
    pub name: &'static str,
    /// Its weight in the measure's own score. It is 1 for the terms that
    /// the measure always summed, and 0 for those that it reads only for
    /// learning.
    pub weight: f64,
}

/// Every value that the join measure takes from a pair, in the order in
/// which the weights are fitted. The first eight add up to the measure's
/// own score.
pub const FEATURES: [Feature; 16] = [
    Feature {
        key: "angle",
        name: "the halves meet at an angle",
        weight: 1.0,
    },
    Feature {
        key: "offset",
        name: "the halves meet off each other's line",
        weight: 1.0,
    },
    Feature {
        key: "curvature",
        name: "the bend changes at the seam",
        weight: 1.0,
    },
    Feature {
        key: "pen_width",
        name: "the pen changes at the seam",
        weight: 1.0,
    },
    Feature {
        key: "crossing",
        name: "the join runs through ink",
        weight: 1.0,
    },
    Feature {
        key: "crowding",
        name: "the join runs close beside ink",
        weight: 1.0,
    },
    Feature {
        key: "too_close",
        name: "the letters stand closer than usual",
        weight: 1.0,
    },
    Feature {
        key: "too_far",
        name: "the letters stand further apart than usual",
        weight: 1.0,
    },
    Feature {
        key: "dark_seam",
        name: "more ink at the seam than in the letters",
        weight: 0.0,
    },
    Feature {
        key: "light_seam",
        name: "less ink at the seam than in the letters",
        weight: 0.0,
    },
    Feature {
        key: "doubled",
        name: "two strokes run side by side within a pen",
        weight: 0.0,
    },
    Feature {
        key: "underline",
        name: "the join runs flat along the baseline",
        weight: 0.0,
    },
    Feature {
        key: "ragged",
        name: "the ink steps or spurs where the halves meet",
        weight: 0.0,
    },
    Feature {
        key: "turn",
        name: "the connecting stroke turns a long way",
        weight: 0.0,
    },
    Feature {
        key: "join_length",
        name: "the join is long for the space it crosses",
        weight: 0.0,
    },
    Feature {
        key: "weight_dip",
        name: "the stroke thins along the join",
        weight: 0.0,
    },
];

/// The weights that a pair's score is summed with. A learned weight
/// replaces the measure's own weight. `None` while nothing was learned, and
/// then the score is exactly the measure's own sum.
pub(crate) fn weights_in_use(font: &Font) -> Option<Vec<f64>> {
    let learned = font.join_weights.as_ref()?;
    Some(
        FEATURES
            .iter()
            .map(|f| learned.weights.get(f.key).copied().unwrap_or(f.weight))
            .collect(),
    )
}

/// A pair's features in [`FEATURES`] order. A feature that was not
/// measured is 0.
fn vector(features: &BTreeMap<String, f64>) -> Vec<f64> {
    FEATURES
        .iter()
        .map(|f| features.get(f.key).copied().unwrap_or(0.0))
        .collect()
}

/// A pair's score under `weights`.
pub(crate) fn weighted(features: &BTreeMap<String, f64>, weights: &[f64]) -> f64 {
    vector(features)
        .iter()
        .zip(weights)
        .map(|(x, w)| x * w)
        .sum()
}

/// FNV-1a, which gives the same hash on every machine and in every build.
pub(crate) fn fnv(h: &mut u64, bytes: &[u8]) {
    for b in bytes {
        *h ^= u64::from(*b);
        *h = h.wrapping_mul(0x0100_0000_01b3);
    }
}

/// A fingerprint of how a letter is drawn. It covers the strokes, the
/// letter's own pen, the advance, and the outline when the letter has no
/// strokes. A redraw changes the fingerprint, but a kern, a note or a mark
/// does not.
pub fn drawing_of(glyph: &Glyph) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    fnv(
        &mut h,
        serde_json::to_string(&glyph.strokes)
            .unwrap_or_default()
            .as_bytes(),
    );
    fnv(
        &mut h,
        serde_json::to_string(&(&glyph.pen, &glyph.pen_scale))
            .unwrap_or_default()
            .as_bytes(),
    );
    fnv(&mut h, &glyph.advance.to_bits().to_le_bytes());
    if glyph.strokes.is_empty() {
        for c in &glyph.outline {
            fnv(&mut h, c.path.as_str().as_bytes());
        }
    }
    format!("{h:016x}")
}

/// The glyph that a letter refers to. The letter is a glyph name, or a
/// character that the font maps.
pub fn letter<'a>(font: &'a Font, name: &str) -> Result<&'a Glyph> {
    if let Some(g) = font.glyphs.get(name) {
        return Ok(g);
    }
    let mut chars = name.chars();
    if let (Some(c), None) = (chars.next(), chars.next())
        && let Some(g) = font.glyphs.values().find(|g| g.unicodes.contains(&c))
    {
        return Ok(g);
    }
    Err(Error::new(
        ErrorCode::NotFound,
        format!("the font has no letter `{name}`"),
    )
    .with_hint(
        "Name a joined letter by its glyph name or its character, as `font join check` lists them.",
    ))
}

/// Whether the drawing of either letter changed since the pair was marked.
pub fn is_stale(font: &Font, mark: &JoinMark) -> bool {
    let now = |name: &str| font.glyphs.get(name).map(drawing_of);
    now(&mark.left).as_deref() != Some(mark.drawings[0].as_str())
        || now(&mark.right).as_deref() != Some(mark.drawings[1].as_str())
}

/// The mark on a pair, if the pair has one.
pub fn mark_of<'a>(font: &'a Font, left: &str, right: &str) -> Option<&'a JoinMark> {
    font.join_marks
        .iter()
        .find(|m| m.left == left && m.right == right)
}

/// The values that the join measure takes from `left`·`right` as the font
/// draws the pair now, by feature. `None` when the pair does not join,
/// because then there is nothing to measure.
pub fn pair_features(font: &Font, left: &str, right: &str) -> Option<BTreeMap<String, f64>> {
    let check = crate::cursive::join_check(font, None).ok()?;
    check
        .pairs
        .into_iter()
        .find(|p| p.left == left && p.right == right && !p.broken)
        .map(|p| p.features)
}

/// Refuse a change to a mark that the person made, when `actor` is an
/// agent. An agent's judgement never replaces a person's.
fn keep_the_persons_mark(font: &Font, left: &str, right: &str, actor: &str) -> Result<()> {
    if is_person(actor) {
        return Ok(());
    }
    if let Some(m) = mark_of(font, left, right)
        && is_person(&m.actor)
        && !is_stale(font, m)
    {
        return Err(Error::new(
            ErrorCode::Validation,
            format!(
                "`{left}`·`{right}` carries {}'s mark, and an agent's mark cannot replace a person's",
                actor_name(&m.actor)
            ),
        )
        .with_hint(
            "Leave the pair to the person, or mark another: `font join check` shows whose mark each pair carries.",
        ));
    }
    Ok(())
}

/// The op that marks `left`·`right` with `verdict` and the person's `note`,
/// as `actor`. With `None`, the op takes the pair's mark away. Marking a
/// pair again replaces its mark, and the new mark covers the drawings as
/// they are now. Returns an error when the font's letters do not join,
/// when either letter is missing, or when an agent would replace a
/// person's mark.
pub fn mark_op(
    font: &Font,
    left: &str,
    right: &str,
    verdict: Option<JoinVerdict>,
    note: &str,
    actor: &str,
) -> Result<Op> {
    if !crate::cursive::is_joined(font) {
        return Err(Error::new(
            ErrorCode::Validation,
            "the font's letters do not join, so there is no join to mark",
        )
        .with_hint("Run `font join on` first."));
    }
    let l = letter(font, left)?;
    let r = letter(font, right)?;
    keep_the_persons_mark(font, &l.name, &r.name, actor)?;
    let mark = verdict.map(|verdict| JoinMark {
        left: l.name.clone(),
        right: r.name.clone(),
        verdict,
        note: note.trim().to_owned(),
        actor: actor.to_owned(),
        implied_by: String::new(),
        features: pair_features(font, &l.name, &r.name).unwrap_or_default(),
        drawings: [drawing_of(l), drawing_of(r)],
    });
    if mark.is_none() && mark_of(font, &l.name, &r.name).is_none() {
        return Err(Error::new(
            ErrorCode::NotFound,
            format!("`{}`·`{}` carries no mark", l.name, r.name),
        )
        .with_hint("Run `font join marks` to see the marked pairs."));
    }
    Ok(Op::SetJoinMark {
        left: l.name.clone(),
        right: r.name.clone(),
        mark,
    })
}

/// What a thumb in the Join Check sheet does. It marks the pair with
/// `verdict` as `actor`. When the pair already carries that verdict, it
/// takes the mark away instead. The existing verdict counts when it is a
/// hand mark on the current drawings, or a mark from a correction. The ops
/// are the same as those of `font join mark`.
pub fn toggle_op(
    font: &Font,
    left: &str,
    right: &str,
    verdict: JoinVerdict,
    actor: &str,
) -> Result<Op> {
    let same = mark_of(font, left, right)
        .is_some_and(|m| m.verdict == verdict && (!m.by_hand() || !is_stale(font, m)));
    mark_op(font, left, right, (!same).then_some(verdict), "", actor)
}

/// A correction to a pair or to a letter's joins, found in an op. A
/// correction implies a mark (see [`implied_marks`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Correction {
    /// A letter set to join, to stand apart, or to join as its shape
    /// allows (`glyph join`). It counts as a verdict on the pairs whose
    /// joins go away.
    Letter(String),
    /// The person set by hand which alternate entry form each pair takes.
    Alternates,
    /// A pair kerned by hand (`kern set`, the Kern sheet).
    Kern(String, String),
    /// A joined form redrawn by hand (its strokes, a curve, its pen, its
    /// shapes or its outline), by the form's name. It counts as a verdict
    /// on the pairs of its letter that came out differently.
    Form(String),
    /// A letter's joined forms drawn again by `font join on --glyph`, by
    /// the letter. It is a correction only when the person undoes it. It
    /// then counts as a verdict on the pairs that the undo changes back.
    Redraw(String),
}

/// The name of the joined form that `op` redraws by hand. Only the name
/// is checked here. Whether the glyph really is a joined form is checked
/// against the font when the marks are worked out.
fn form_redrawn(op: &Op) -> Option<&String> {
    let name = match op {
        Op::SetStrokes { glyph, .. }
        | Op::TransformGlyph { glyph, .. }
        | Op::SetSegmentCurve { glyph, .. }
        | Op::SetGlyphPen { glyph, .. }
        | Op::SetShapes { glyph, .. }
        | Op::Bake { glyph }
        | Op::Unbake { glyph }
        | Op::ExtractStrokes { glyph }
        | Op::SetOutline { glyph, .. } => glyph,
        _ => return None,
    };
    crate::cursive::JoinForm::of_name(name).map(|_| name)
}

/// The letter whose forms the one-letter run `op` drew again (`font join
/// on --glyph o`, which records an undo step named `redraw o joined
/// forms`).
fn letter_redrawn(op: &Op) -> Option<String> {
    let Op::Batch {
        label: Some(label), ..
    } = op
    else {
        return None;
    };
    if crate::cursive::joining_run(op).is_some() || !crate::cursive::label_draws_joins(Some(label))
    {
        return None;
    }
    label
        .strip_prefix("redraw ")
        .and_then(|l| l.strip_suffix(" joined forms"))
        .map(str::to_owned)
}

/// The corrections that undoing `op` makes. Undoing a letter's joining
/// takes its joins away, as setting it apart would. Undoing a one-letter
/// run shows that the engine drew it wrong. Undoing the person's own
/// correction (a hand kern, hand alternates, a form redrawn by hand) only
/// withdraws the marks that the correction made. It takes back the
/// person's own drawing, not the engine's, and leaves the font exactly as
/// it was.
pub fn undo_corrections_of(op: &Op) -> Vec<Correction> {
    if let Some(letter) = letter_redrawn(op) {
        return vec![Correction::Redraw(letter)];
    }
    corrections_of(op)
        .into_iter()
        .filter(|c| matches!(c, Correction::Letter(_)))
        .collect()
}

/// The corrections that `op` makes: the op itself, or the steps of a batch
/// at any depth. Some examples of batches:
///
/// - a letter set apart comes with its forms deleted;
/// - a hand kern comes with its notes;
/// - a recorded change comes with the kerning that followed it and the
///   marks that it implied.
///
/// A joining run (`font join on|off`) redraws every pair and counts as a
/// verdict on none. A kern that the measure set counts as none either.
pub fn corrections_of(op: &Op) -> Vec<Correction> {
    if crate::cursive::joining_run(op).is_some() {
        return Vec::new();
    }
    match op {
        Op::Batch { ops, .. } => ops.iter().flat_map(corrections_of).collect(),
        Op::SetGlyphJoins { glyph, .. } => vec![Correction::Letter(glyph.clone())],
        Op::SetJoinAlternates { .. } => vec![Correction::Alternates],
        op if form_redrawn(op).is_some() => form_redrawn(op)
            .map(|name| Correction::Form(name.clone()))
            .into_iter()
            .collect(),
        Op::SetKern {
            left,
            right,
            by_hand: true,
            ..
        } => vec![Correction::Kern(left.clone(), right.clone())],
        _ => Vec::new(),
    }
}

/// The marks that the corrections imply, as ops to fold into the same
/// change. Each is a bad mark by `actor`, implied by `implied_by` (the
/// change's summary). It goes on each pair that the person corrected, as
/// the pair stood in `before`, with the features that the measure took
/// from it then. Which pairs a correction covers:
///
/// - a letter's correction: the joined pairs with the letter on the left
///   that no longer join in `after`;
/// - a hand kern: its pair, when the kern changed;
/// - alternates set by hand: each pair whose form changed.
///
/// An agent's correction leaves the person's own fresh marks alone. The
/// list is empty in a font whose letters do not join.
pub fn implied_marks(
    before: &Font,
    after: &Font,
    corrections: &[Correction],
    actor: &str,
    implied_by: &str,
) -> Vec<Op> {
    if corrections.is_empty() || !crate::cursive::is_joined(before) {
        return Vec::new();
    }
    let Ok(was) = crate::cursive::join_check(before, None) else {
        return Vec::new();
    };
    let now = crate::cursive::join_check(after, None).ok();
    let joins_now = |l: &str, r: &str| {
        now.as_ref().is_some_and(|c| {
            c.pairs
                .iter()
                .any(|p| p.left == l && p.right == r && !p.broken)
        })
    };
    let kern =
        |font: &Font, l: &str, r: &str| font.kerning.get(l).and_then(|row| row.get(r)).copied();
    let form = |font: &Font, l: &str, r: &str| {
        (
            crate::cursive::alternate_after(font, r, l, false).map(str::to_owned),
            crate::cursive::alternate_after(font, r, l, true).map(str::to_owned),
        )
    };
    // The letter whose joined form a correction redrew, if the glyph is a
    // joined form.
    let form_letter = |name: &str| -> Option<String> {
        [before, after].iter().find_map(|f| {
            f.glyphs
                .get(name)
                .and_then(crate::cursive::JoinForm::of_glyph)
                .map(|(letter, _)| letter.to_owned())
        })
    };
    let redrawn: Vec<String> = corrections
        .iter()
        .filter_map(|c| match c {
            Correction::Form(name) => form_letter(name),
            Correction::Redraw(letter) => Some(letter.clone()),
            _ => None,
        })
        .collect();
    // Whether the pair came out differently: it no longer joins, or the
    // measure gives it different values.
    let moved = |p: &PairScore| -> bool {
        now.as_ref().is_none_or(|c| {
            c.pairs
                .iter()
                .find(|q| q.left == p.left && q.right == p.right)
                .is_none_or(|q| q.broken || q.features != p.features)
        })
    };
    let judged = |p: &PairScore| -> bool {
        if (redrawn.contains(&p.left) || redrawn.contains(&p.right)) && moved(p) {
            return true;
        }
        corrections.iter().any(|c| match c {
            Correction::Letter(g) => p.left == *g && !joins_now(&p.left, &p.right),
            Correction::Kern(l, r) => {
                p.left == *l && p.right == *r && kern(before, l, r) != kern(after, l, r)
            }
            Correction::Alternates => {
                form(before, &p.left, &p.right) != form(after, &p.left, &p.right)
            }
            Correction::Form(_) | Correction::Redraw(_) => false,
        })
    };
    let mut ops = Vec::new();
    for p in was.pairs.iter().filter(|p| !p.broken && judged(p)) {
        if keep_the_persons_mark(before, &p.left, &p.right, actor).is_err() {
            continue;
        }
        let (Some(l), Some(r)) = (before.glyphs.get(&p.left), before.glyphs.get(&p.right)) else {
            continue;
        };
        ops.push(Op::SetJoinMark {
            left: p.left.clone(),
            right: p.right.clone(),
            mark: Some(JoinMark {
                left: p.left.clone(),
                right: p.right.clone(),
                verdict: JoinVerdict::Bad,
                note: String::new(),
                actor: actor.to_owned(),
                implied_by: implied_by.to_owned(),
                features: p.features.clone(),
                drawings: [drawing_of(l), drawing_of(r)],
            }),
        });
    }
    ops
}

/// The op that takes every mark away, as one undo step. `None` when there
/// is no mark. An agent (an `actor` that is not a person's surface) takes
/// away only its own marks. An agent may never clear the person's marks.
pub fn clear_op(font: &Font, actor: &str) -> Option<Op> {
    let ops: Vec<Op> = font
        .join_marks
        .iter()
        .filter(|m| is_person(actor) || m.actor == actor)
        .map(|m| Op::SetJoinMark {
            left: m.left.clone(),
            right: m.right.clone(),
            mark: None,
        })
        .collect();
    (!ops.is_empty()).then(|| Op::Batch {
        label: Some("clear join marks".into()),
        ops,
    })
}

/// A marked pair, as `font join marks` lists it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MarkedPair {
    pub left: String,
    pub right: String,
    pub verdict: JoinVerdict,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    /// Who made the mark: `cli`, `gui-macos`, `gui-gtk`, an agent's name,
    /// or `unknown` for a mark from before marks recorded their maker.
    pub actor: String,
    /// The correction that implied the mark. Empty for a mark made by hand.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub implied_by: String,
    /// Whether the measure learns from the mark. It learns from a person's
    /// mark, and keeps an agent's mark apart. A stale mark from before marks
    /// kept features has nothing left to teach.
    pub teaches: bool,
    /// Either letter was redrawn since the mark was made by hand, so the
    /// person should judge the pair again. A mark that a correction implied
    /// covers the pair as it stood, and it never asks for a new judgement.
    pub stale: bool,
}

/// One actor's marks, as `font join marks` and `font join learn` count
/// them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ActorMarks {
    pub actor: String,
    pub good: usize,
    pub bad: usize,
    pub by_hand: usize,
    pub implied: usize,
    /// Whether the measure learns from this actor's marks. It learns from
    /// a person's own marks (the surfaces `cli`, `gui-macos`, `gui-gtk`),
    /// and keeps an agent's marks apart.
    pub teaches: bool,
}

/// Every actor's marks, by name, in `marks`.
fn by_actor(marks: &[&JoinMark]) -> Vec<ActorMarks> {
    let mut rows: Vec<ActorMarks> = Vec::new();
    for m in marks {
        let name = actor_name(&m.actor);
        let row = match rows.iter_mut().find(|r| r.actor == name) {
            Some(row) => row,
            None => {
                rows.push(ActorMarks {
                    actor: name,
                    good: 0,
                    bad: 0,
                    by_hand: 0,
                    implied: 0,
                    teaches: is_person(&m.actor),
                });
                rows.last_mut()
                    .unwrap_or_else(|| unreachable!("just pushed"))
            }
        };
        match m.verdict {
            JoinVerdict::Good => row.good += 1,
            JoinVerdict::Bad => row.bad += 1,
        }
        if m.by_hand() {
            row.by_hand += 1;
        } else {
            row.implied += 1;
        }
    }
    rows
}

/// What `font join marks` replies.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct JoinMarks {
    pub marks: Vec<MarkedPair>,
    /// The marks that the measure learns from, by verdict.
    pub good: usize,
    pub bad: usize,
    /// The marks made by hand, and the ones that corrections implied.
    pub by_hand: usize,
    pub implied: usize,
    /// Marks by agents, which the measure does not learn from.
    pub kept_apart: usize,
    /// Every actor's marks, by name.
    pub by_actor: Vec<ActorMarks>,
    /// Marks made by hand on pairs that were redrawn since.
    pub stale: usize,
    /// Whether `font join check` scores with weights learned from marks.
    pub learned: bool,
    /// What to do next, in the user's words.
    pub next: String,
}

/// Every mark on the font, with whether it is stale and who made it.
pub fn marks(font: &Font) -> JoinMarks {
    let marks: Vec<MarkedPair> = font
        .join_marks
        .iter()
        .map(|m| MarkedPair {
            left: m.left.clone(),
            right: m.right.clone(),
            verdict: m.verdict,
            note: m.note.clone(),
            actor: actor_name(&m.actor),
            implied_by: m.implied_by.clone(),
            teaches: m.teaches(font),
            stale: m.by_hand() && is_stale(font, m),
        })
        .collect();
    let count = |v: JoinVerdict| marks.iter().filter(|m| m.verdict == v && m.teaches).count();
    let (good, bad) = (count(JoinVerdict::Good), count(JoinVerdict::Bad));
    let stale = marks.iter().filter(|m| m.stale).count();
    let by_hand = marks.iter().filter(|m| m.implied_by.is_empty()).count();
    let kept_apart = font
        .join_marks
        .iter()
        .filter(|m| !is_person(&m.actor))
        .count();
    let next = if stale > 0 {
        format!(
            "{stale} marked pair(s) were redrawn since: look at them again and mark them (`font join mark <left> <right> good|bad`)"
        )
    } else if good == 0 || bad == 0 {
        "mark at least one pair good and one bad (`font join mark <left> <right> good|bad`), then run `font join learn`".into()
    } else {
        "run `font join learn` to fit the join measure to these marks".into()
    };
    JoinMarks {
        implied: marks.len() - by_hand,
        marks,
        good,
        bad,
        by_hand,
        kept_apart,
        by_actor: by_actor(&font.join_marks.iter().collect::<Vec<_>>()),
        stale,
        learned: font.join_weights.is_some(),
        next,
    }
}

/// The rank of a marked pair before and after learning.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MarkRanking {
    pub left: String,
    pub right: String,
    pub verdict: JoinVerdict,
    pub score_before: f64,
    /// 1 is the worst pair of the font.
    pub rank_before: usize,
    pub score_after: f64,
    pub rank_after: usize,
}

/// How much one feature weighs in the learned measure.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct FeatureWeight {
    pub feature: String,
    /// What it is, in the user's words.
    pub name: String,
    /// Its weight in a pair's score.
    pub weight: f64,
    /// Its fraction of the spread of scores across the font's pairs, with
    /// the learned weights (`share`) and with the measure's own weights
    /// (`share_before`). The list puts first what the person's eye weighs
    /// most.
    pub share: f64,
    pub share_before: f64,
}

/// A pair that the person did not mark, but that the learned measure ranks
/// with the bad ones.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ProbablyBad {
    pub left: String,
    pub right: String,
    pub score: f64,
    pub rank_before: usize,
    pub rank_after: usize,
    /// The feature that weighs most in its score now.
    pub because: String,
}

/// What `font join learn` replies.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Learned {
    /// The fitted weights, which `font join check` now scores with.
    pub weights: JoinWeights,
    /// The fraction of bad/good mark pairs in which the bad one scores
    /// worse. One value uses the weights that were in use before, the
    /// other the learned ones. A value of 1 means all of them.
    pub agreement_before: f64,
    pub agreement_after: f64,
    /// How many marks were learned from, and how many were left out. The
    /// marks left out are of three kinds:
    ///
    /// - agents' marks, kept apart;
    /// - stale marks from before marks kept features;
    /// - marks on pairs that do not join (these score as broken).
    pub marks_used: usize,
    /// Of the marks used, the ones made by hand and the ones that
    /// corrections implied.
    pub by_hand: usize,
    pub implied: usize,
    pub marks_kept_apart: usize,
    /// Marks made by hand on pairs that were redrawn since. The measure
    /// still learns from them where their features were kept.
    pub marks_stale: usize,
    pub marks_unscored: usize,
    /// Every actor's marks, by name, with whether the measure learns from
    /// them.
    pub by_actor: Vec<ActorMarks>,
    /// The features that the person's eye weighs most, heaviest first.
    pub weighs_most: Vec<FeatureWeight>,
    /// Every marked pair before and after.
    pub marked: Vec<MarkRanking>,
    /// Pairs that nobody marked but that now score as badly as a pair
    /// marked bad. They are probably bad too, and the person should check
    /// them. The list holds the worst [`PROBABLY_BAD`] of them.
    pub probably_bad: Vec<ProbablyBad>,
    /// How many unmarked pairs score as badly as a pair marked bad.
    pub probably_bad_count: usize,
    /// What to do next, in the user's words.
    pub next: String,
}

/// The most pairs listed as probably bad.
pub const PROBABLY_BAD: usize = 20;

/// Fit the join measure to the person's marks. The fit finds the weights
/// under which every pair marked bad scores worse than every pair marked
/// good, and keeps them as near the measure's own weights as it can. The
/// measure learns from the features that a mark kept, which record what
/// the person saw even after the pair was redrawn or corrected. For a mark
/// that kept none, it uses the pair as drawn now. Agents' marks are kept
/// apart. Returns an error without at least one mark of each verdict to
/// learn from.
pub fn learn(font: &Font) -> Result<Learned> {
    let mut plain = font.clone();
    plain.join_weights = None;
    let check = crate::cursive::join_check(&plain, None)?;
    let rows: Vec<&PairScore> = check.pairs.iter().filter(|p| !p.broken).collect();
    // First the font's pairs as drawn now, then one row for each mark that
    // kept the features that the person judged.
    let mut x: Vec<Vec<f64>> = rows.iter().map(|p| vector(&p.features)).collect();
    let index = |l: &str, r: &str| rows.iter().position(|p| p.left == l && p.right == r);
    let (mut bad, mut good) = (Vec::new(), Vec::new());
    let (mut stale, mut unscored, mut kept_apart) = (0, 0, 0);
    let (mut by_hand, mut implied) = (0, 0);
    for m in &font.join_marks {
        if m.by_hand() && is_stale(font, m) {
            stale += 1;
        }
        if !is_person(&m.actor) {
            kept_apart += 1;
            continue;
        }
        let row = if !m.features.is_empty() {
            x.push(vector(&m.features));
            x.len() - 1
        } else if is_stale(font, m) {
            unscored += 1;
            continue;
        } else if let Some(i) = index(&m.left, &m.right) {
            i
        } else {
            unscored += 1;
            continue;
        };
        match m.verdict {
            JoinVerdict::Bad => bad.push(row),
            JoinVerdict::Good => good.push(row),
        }
        if m.by_hand() {
            by_hand += 1;
        } else {
            implied += 1;
        }
    }
    if bad.is_empty() || good.is_empty() {
        let apart = if kept_apart > 0 {
            format!("; {kept_apart} mark(s) by agents are kept apart")
        } else {
            String::new()
        };
        return Err(Error::new(
            ErrorCode::Validation,
            format!(
                "learning needs at least one pair marked good and one marked bad that join; there are {} good and {} bad{apart}",
                good.len(),
                bad.len(),
            ),
        )
        .with_hint("Mark pairs with `font join mark <left> <right> good|bad`, then run `font join learn` again. A pair redrawn since it was marked counts once it is marked again; an agent's marks (`--actor`) do not teach."));
    }
    let defaults: Vec<f64> = FEATURES.iter().map(|f| f.weight).collect();
    let before = weights_in_use(font).unwrap_or_else(|| defaults.clone());
    let learned = fit(&x, &bad, &good, &defaults);
    let score = |w: &[f64], i: usize| -> f64 { x[i].iter().zip(w).map(|(a, b)| a * b).sum() };
    let agreement = |w: &[f64]| -> f64 {
        let mut right = 0usize;
        for &b in &bad {
            for &g in &good {
                if score(w, b) > score(w, g) {
                    right += 1;
                }
            }
        }
        right as f64 / (bad.len() * good.len()) as f64
    };
    let round = |v: f64, k: f64| (v * k).round() / k;
    // Every row's score, and every pair's rank among the font's pairs. The
    // broken pairs rank first, as join check lists them.
    let broken = check.pairs.len() - rows.len();
    let ranks = |w: &[f64]| -> (Vec<f64>, Vec<usize>) {
        let s: Vec<f64> = (0..x.len()).map(|i| score(w, i)).collect();
        let pairs = &s[..rows.len()];
        let r = pairs
            .iter()
            .map(|v| broken + 1 + pairs.iter().filter(|o| *o > v).count())
            .collect();
        (s, r)
    };
    let (s0, r0) = ranks(&before);
    let (s1, r1) = ranks(&learned);
    let spread = spreads(&x);
    let share = |w: &[f64]| -> Vec<f64> {
        let u: Vec<f64> = w.iter().zip(&spread).map(|(a, b)| a * b).collect();
        let total: f64 = u.iter().sum();
        u.iter()
            .map(|v| if total > 0.0 { v / total } else { 0.0 })
            .collect()
    };
    let (share0, share1) = (share(&before), share(&learned));
    let mut weighs_most: Vec<FeatureWeight> = FEATURES
        .iter()
        .enumerate()
        .filter(|(i, _)| share1[*i] > 0.005 || share0[*i] > 0.005)
        .map(|(i, f)| FeatureWeight {
            feature: f.key.into(),
            name: f.name.into(),
            weight: round(learned[i], 1e4),
            share: round(share1[i], 1e3),
            share_before: round(share0[i], 1e3),
        })
        .collect();
    weighs_most.sort_by(|a, b| b.share.total_cmp(&a.share));
    let marked: Vec<MarkRanking> = font
        .join_marks
        .iter()
        .filter_map(|m| {
            let i = index(&m.left, &m.right)?;
            Some(MarkRanking {
                left: m.left.clone(),
                right: m.right.clone(),
                verdict: m.verdict,
                score_before: round(s0[i], 1e3),
                rank_before: r0[i],
                score_after: round(s1[i], 1e3),
                rank_after: r1[i],
            })
        })
        .collect();
    let line = bad.iter().map(|&i| s1[i]).fold(f64::INFINITY, f64::min);
    let mut probably: Vec<usize> = (0..rows.len())
        .filter(|&i| s1[i] >= line && mark_of(font, &rows[i].left, &rows[i].right).is_none())
        .collect();
    probably.sort_by(|a, b| s1[*b].total_cmp(&s1[*a]));
    let probably_bad_count = probably.len();
    let probably_bad: Vec<ProbablyBad> = probably
        .into_iter()
        .take(PROBABLY_BAD)
        .map(|i| {
            let heaviest = (0..FEATURES.len())
                .max_by(|a, b| (x[i][*a] * learned[*a]).total_cmp(&(x[i][*b] * learned[*b])))
                .map_or("", |k| FEATURES[k].name);
            ProbablyBad {
                left: rows[i].left.clone(),
                right: rows[i].right.clone(),
                score: round(s1[i], 1e3),
                rank_before: r0[i],
                rank_after: r1[i],
                because: heaviest.into(),
            }
        })
        .collect();
    let (agreement_before, agreement_after) = (agreement(&before), agreement(&learned));
    let next = if agreement_after < 1.0 {
        "some pairs marked bad still score better than some marked good: what the eye sees there is not yet among the features; mark more pairs, or tell the tool what differs (`note add`)".into()
    } else if !probably_bad.is_empty() {
        "look at the pairs listed as probably bad and mark them good or bad, then run `font join learn` again".into()
    } else {
        "`font join check` now scores with these weights; `font join learn --forget` goes back to the measure's own".into()
    };
    Ok(Learned {
        weights: JoinWeights {
            weights: FEATURES
                .iter()
                .zip(&learned)
                .map(|(f, w)| (f.key.to_owned(), round(*w, 1e6)))
                .collect(),
            marks: bad.len() + good.len(),
        },
        agreement_before: round(agreement_before, 1e3),
        agreement_after: round(agreement_after, 1e3),
        marks_used: bad.len() + good.len(),
        by_hand,
        implied,
        marks_kept_apart: kept_apart,
        marks_stale: stale,
        marks_unscored: unscored,
        by_actor: by_actor(&font.join_marks.iter().collect::<Vec<_>>()),
        weighs_most,
        marked,
        probably_bad,
        probably_bad_count,
        next,
    })
}

/// How widely each feature varies over the pairs: its standard deviation,
/// or 1 where it does not vary.
fn spreads(x: &[Vec<f64>]) -> Vec<f64> {
    let n = x.len().max(1) as f64;
    (0..FEATURES.len())
        .map(|f| {
            let mean = x.iter().map(|r| r[f]).sum::<f64>() / n;
            let var = x.iter().map(|r| (r[f] - mean).powi(2)).sum::<f64>() / n;
            if var.sqrt() > 1e-9 { var.sqrt() } else { 1.0 }
        })
        .collect()
}

/// The strengths of the pull toward the measure's own weights, strongest
/// first. The fit keeps the strongest pull that orders the marks as well as
/// any weaker one.
const PULLS: [f64; 7] = [1.0, 0.3, 0.1, 0.03, 0.01, 0.003, 0.001];
const STEPS: usize = 600;

/// Fit weights to the marks. The fit minimises a pairwise logistic ranking
/// loss over every bad/good pair of rows, with an L2 pull toward
/// `defaults`. It solves this by projected gradient descent on the features
/// scaled to their spread. The weights stay at 0 or above, so a feature
/// never makes a join look better. The fit then scales the scores so that
/// their median over the font equals the measure's own, so that thresholds
/// keep their meaning.
pub fn fit(x: &[Vec<f64>], bad: &[usize], good: &[usize], defaults: &[f64]) -> Vec<f64> {
    let n = defaults.len();
    let spread = spreads(x);
    let z = |i: usize| -> Vec<f64> { (0..n).map(|f| x[i][f] / spread[f]).collect() };
    let diffs: Vec<Vec<f64>> = bad
        .iter()
        .flat_map(|&b| {
            let zb = z(b);
            good.iter().map(move |&g| (b, g, zb.clone()))
        })
        .map(|(_, g, zb)| {
            let zg = z(g);
            (0..n).map(|f| zb[f] - zg[f]).collect()
        })
        .collect();
    let u0: Vec<f64> = (0..n).map(|f| defaults[f] * spread[f]).collect();
    let ordered = |u: &[f64]| -> usize {
        diffs
            .iter()
            .filter(|d| d.iter().zip(u).map(|(a, b)| a * b).sum::<f64>() > 0.0)
            .count()
    };
    let mut best: Option<(usize, Vec<f64>)> = None;
    for pull in PULLS {
        let mut u = u0.clone();
        // The step is no larger than the curvature allows. The curvature
        // of the loss is at most a quarter of the largest squared difference.
        let biggest = diffs
            .iter()
            .map(|d| d.iter().map(|v| v * v).sum::<f64>())
            .fold(0.0, f64::max);
        let step = 1.0 / (biggest / 4.0 + pull);
        for _ in 0..STEPS * 4 {
            let mut grad: Vec<f64> = (0..n).map(|f| pull * (u[f] - u0[f])).collect();
            for d in &diffs {
                let m: f64 = d.iter().zip(&u).map(|(a, b)| a * b).sum();
                // d/dm of ln(1 + e^-m) is -1 / (1 + e^m).
                let k = -1.0 / (1.0 + m.exp()) / diffs.len() as f64;
                for f in 0..n {
                    grad[f] += k * d[f];
                }
            }
            for f in 0..n {
                u[f] = (u[f] - step * grad[f]).max(0.0);
            }
        }
        let got = ordered(&u);
        if best.as_ref().is_none_or(|(b, _)| got > *b) {
            best = Some((got, u));
        }
        if got == diffs.len() {
            break;
        }
    }
    let u = best.map_or(u0.clone(), |(_, u)| u);
    let median = |w: &[f64]| -> f64 {
        let mut s: Vec<f64> = x
            .iter()
            .map(|r| r.iter().zip(w).map(|(a, b)| a * b).sum())
            .collect();
        s.sort_by(f64::total_cmp);
        s.get(s.len() / 2).copied().unwrap_or(0.0)
    };
    let mut w: Vec<f64> = (0..n).map(|f| u[f] / spread[f]).collect();
    let (m0, m1) = (median(defaults), median(&w));
    if m0 > 1e-9 && m1 > 1e-9 {
        w.iter_mut().for_each(|v| *v *= m0 / m1);
    }
    w
}

// Why not the CLI or the UI: the test fits rows made by hand. The CLI test reaches the fit
// only through a real font, where it cannot choose the rows.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fit_orders_marked_bad_above_marked_good() {
        // Feature 0 contradicts the person's verdicts, and the other
        // feature agrees with them.
        let mut x = vec![vec![0.0; FEATURES.len()]; 6];
        for (i, (a, b)) in [
            (5.0, 0.0),
            (4.0, 0.2),
            (1.0, 3.0),
            (0.5, 2.5),
            (2.0, 1.0),
            (2.0, 1.2),
        ]
        .iter()
        .enumerate()
        {
            x[i][0] = *a;
            x[i][10] = *b;
        }
        let defaults: Vec<f64> = FEATURES.iter().map(|f| f.weight).collect();
        let w = fit(&x, &[2, 3], &[0, 1], &defaults);
        let s = |i: usize| -> f64 { x[i].iter().zip(&w).map(|(a, b)| a * b).sum() };
        assert!(s(2).min(s(3)) > s(0).max(s(1)), "{w:?}");
        assert!(w.iter().all(|v| *v >= 0.0));
    }
}
