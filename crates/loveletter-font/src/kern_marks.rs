//! Who kerned each pair by hand, and whether it teaches the voice.
//!
//! A pair kerned by hand is a judgement. The person looked at the pair as
//! the measure (or someone before them) left it, and found it wanting. So
//! loveletter records every such correction as a mark, by itself, in the
//! same change as the kern, with no extra button to press. These corrections
//! are `kern set`, an answer in the Kerning Check, the Kern sheet, and `kern
//! delete` on a pair that the measure kerned (a 0 kept by hand). The mark
//! records who made it (the session's actor) and what the pair had before.
//! Undoing the kern removes the mark with it.
//!
//! The mark exists because the voice learns from the hand pairs (see
//! `voice_learning`), and only the person's own pairs teach it. An agent
//! kerns in a session under any name except the person's surfaces (see
//! [`crate::join_marks::PERSON`]). A pair that an agent kerned is kept in the
//! font, kept by `kern auto`, listed and counted, but kept apart from
//! learning. That lasts until the person marks it good (`kern mark <left>
//! <right> good`, or Teach the Voice in the Kerning Voice sheet). Then it is
//! theirs and teaches like their own. A hand pair from before pairs recorded
//! who set them has no mark, and it counts as the person's, as it always did.
//!
//! Marks follow their pairs. A kerning run that regroups the classes moves
//! each hand pair onto the new classes that contain its members, and the
//! mark moves with it. A pair handed back to the measure loses its mark in
//! the same change.
//!
//! Undoing a `kern auto` right after it ran is a judgement too: a vote
//! against the measure's values (see [`crate::spacing::KernVote`]). The same
//! rule holds. The undo records who made it ([`note_undo`]), and only the
//! person's undo teaches ([`undo_votes`]). An agent that undoes a run only
//! kept the table as it was, and nothing more is read into it.

use std::collections::BTreeSet;
use std::path::Path;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::join_marks::is_person;
use crate::layout::{KERN_GROUP_LEFT, KERN_GROUP_RIGHT};
use crate::model::Font;
use crate::ops::{Op, Reply};
use crate::{Error, ErrorCode, Result};

/// Who kerned a pair by hand, and what it had before.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct KernMark {
    /// The pair's sides, as the table names them (a glyph or a class).
    pub left: String,
    pub right: String,
    /// Who set it: the session's actor (`cli`, `gui-macos`, `gui-gtk`, or
    /// the name an agent gave itself with `--actor`).
    pub actor: String,
    /// The kern that text showed for the pair before it was set by hand
    /// (through its classes too, 0 for none). Absent on a mark from before
    /// this value was recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub was: Option<f64>,
    /// The person who marked an agent's pair good, so it teaches the voice
    /// as theirs (`kern mark <left> <right> good`); empty otherwise.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub taught_by: String,
}

impl KernMark {
    /// Whether the pair teaches the voice: the person set it, or the
    /// person marked an agent's pair good.
    pub fn teaches(&self) -> bool {
        is_person(&self.actor) || !self.taught_by.is_empty()
    }
}

/// The mark on the hand pair `left`·`right`, by its sides.
pub fn mark_of<'a>(font: &'a Font, left: &str, right: &str) -> Option<&'a KernMark> {
    font.kern_marks
        .iter()
        .find(|m| m.left == left && m.right == right)
}

/// Whether the hand pair `left`·`right` teaches the voice: the person's
/// own, an agent's pair that the person marked good, or one from before
/// pairs recorded who set them.
pub fn teaches(font: &Font, left: &str, right: &str) -> bool {
    mark_of(font, left, right).is_none_or(KernMark::teaches)
}

/// Apply [`Op::SetKernMark`]: set the mark on `left`·`right`, or with
/// `None` remove it. Returns the reply and the inverse.
pub(crate) fn apply_mark(
    font: &mut Font,
    left: &str,
    right: &str,
    mark: Option<&KernMark>,
) -> Result<(Reply, Op)> {
    if let Some(m) = mark
        && (m.left != left || m.right != right)
    {
        return Err(Error::new(
            ErrorCode::Validation,
            format!(
                "a mark on `{}`·`{}` cannot be set on `{left}`·`{right}`",
                m.left, m.right
            ),
        ));
    }
    let at = font
        .kern_marks
        .iter()
        .position(|m| m.left == left && m.right == right);
    let prev = match (at, mark) {
        (Some(i), Some(m)) => Some(std::mem::replace(&mut font.kern_marks[i], m.clone())),
        (Some(i), None) => Some(font.kern_marks.remove(i)),
        (None, Some(m)) => {
            font.kern_marks.push(m.clone());
            None
        }
        (None, None) => None,
    };
    Ok((
        Reply::Changed { glyphs: vec![] },
        Op::SetKernMark {
            left: left.to_owned(),
            right: right.to_owned(),
            mark: prev,
        },
    ))
}

fn flat<'a>(op: &'a Op, out: &mut Vec<&'a Op>) {
    match op {
        Op::Batch { ops, .. } => ops.iter().for_each(|o| flat(o, out)),
        other => out.push(other),
    }
}

/// The members of a kerning side: a class's, or the glyph itself.
fn members<'a>(font: &'a Font, side: &'a str) -> Vec<&'a str> {
    if side.starts_with(KERN_GROUP_LEFT) || side.starts_with(KERN_GROUP_RIGHT) {
        font.groups
            .get(side)
            .map(|m| m.iter().map(String::as_str).collect())
            .unwrap_or_default()
    } else {
        vec![side]
    }
}

/// The kern that text set in `font` shows for the pair on these sides: the
/// kern of its first members, through their classes too.
fn shown(font: &Font, left: &str, right: &str) -> f64 {
    match (
        crate::spacing::representative(font, left),
        crate::spacing::representative(font, right),
    ) {
        (Some(l), Some(r)) => crate::layout::kern_value(font, &l, &r),
        _ => entry(font, left, right).unwrap_or(0.0),
    }
}

fn entry(font: &Font, left: &str, right: &str) -> Option<f64> {
    font.kerning
        .get(left)
        .and_then(|row| row.get(right))
        .copied()
}

/// The marks that the change `op` implies, as ops to fold into the same
/// change. (`op` took the font from `before` to `after`.)
///
/// - Each pair that it kerned by hand is marked as `actor`'s, with what the
///   pair had before.
/// - Each hand pair that a kerning run moved onto new classes keeps the mark
///   of the pair that it came from.
/// - The mark of each pair that is no longer kerned by hand is removed.
///
/// A pair whose mark `op` sets itself (an undo, a redo, `kern mark`) is left
/// as `op` leaves it.
pub fn implied_marks(before: &Font, after: &Font, op: &Op, actor: &str) -> Vec<Op> {
    let mut ops = Vec::new();
    flat(op, &mut ops);
    let mut decided: BTreeSet<(&str, &str)> = BTreeSet::new();
    let mut set_by_hand: Vec<(&str, &str)> = Vec::new();
    for o in &ops {
        match o {
            Op::SetKernMark { left, right, .. } => {
                decided.insert((left, right));
            }
            Op::SetKern {
                left,
                right,
                value: Some(_),
                by_hand: true,
            } => set_by_hand.push((left, right)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    let mut set = |left: &str, right: &str, mark: Option<KernMark>| {
        if mark_of(after, left, right) != mark.as_ref() {
            out.push(Op::SetKernMark {
                left: left.to_owned(),
                right: right.to_owned(),
                mark,
            });
        }
    };
    // Hand pairs that the change removed, and where a new pair carries one on.
    let gone: Vec<(&str, &str)> = before
        .hand_kerning
        .iter()
        .flat_map(|(l, rights)| rights.iter().map(move |r| (l.as_str(), r.as_str())))
        .filter(|(l, r)| !after.kerned_by_hand(l, r))
        .collect();
    let mut seen: BTreeSet<(&str, &str)> = BTreeSet::new();
    for (left, right) in set_by_hand {
        if decided.contains(&(left, right))
            || !seen.insert((left, right))
            || !after.kerned_by_hand(left, right)
        {
            continue;
        }
        let value = entry(after, left, right);
        // Moved onto a new class: the pair that it came from was removed in
        // the same change, had the same value, and shares members on both
        // sides.
        let carried = (!before.kerned_by_hand(left, right))
            .then(|| {
                gone.iter().find(|(l, r)| {
                    entry(before, l, r) == value
                        && members(before, l)
                            .iter()
                            .any(|m| members(after, left).contains(m))
                        && members(before, r)
                            .iter()
                            .any(|m| members(after, right).contains(m))
                })
            })
            .flatten();
        let mark = match carried {
            Some((l, r)) => mark_of(before, l, r).map(|m| KernMark {
                left: left.to_owned(),
                right: right.to_owned(),
                ..m.clone()
            }),
            None => Some(KernMark {
                left: left.to_owned(),
                right: right.to_owned(),
                actor: actor.to_owned(),
                was: Some(shown(before, left, right)),
                taught_by: String::new(),
            }),
        };
        set(left, right, mark);
    }
    for m in &after.kern_marks {
        if !after.kerned_by_hand(&m.left, &m.right)
            && !decided.contains(&(m.left.as_str(), m.right.as_str()))
        {
            set(&m.left, &m.right, None);
        }
    }
    out
}

/// The person's verdict on a pair's kern, for `kern mark`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KernVerdict {
    /// The kern as it is now is right, and it is the person's own. An
    /// agent's pair teaches the voice from now on. A pair that the measure
    /// kerned is kept at its value by hand.
    Good,
    /// Remove a good mark from an agent's pair: it is kept apart again.
    Clear,
}

/// Refuse an agent: only the person decides which pairs teach the voice.
fn persons_only(actor: &str, left: &str, right: &str) -> Result<()> {
    if is_person(actor) {
        return Ok(());
    }
    Err(Error::new(
        ErrorCode::Validation,
        format!(
            "an agent cannot say which pairs teach the voice: `{left}`·`{right}` stays as it is"
        ),
    )
    .with_hint(format!(
        "Ask the person to run `kern mark {left} {right} good` (or press Teach the Voice in the Kerning Voice sheet); `kern set` keeps your value without teaching."
    )))
}

/// The op that marks `left`·`right` as `verdict` says, as `actor`. `None`
/// when the pair is already marked that way (marking it good again changes
/// nothing). Refused for an agent, and for a pair with no kern to keep or
/// no good mark to remove.
pub fn mark_op(
    font: &Font,
    left: &str,
    right: &str,
    verdict: KernVerdict,
    actor: &str,
) -> Result<Option<Op>> {
    persons_only(actor, left, right)?;
    for side in [left, right] {
        if crate::spacing::representative(font, side).is_none() {
            return Err(Error::new(
                ErrorCode::NotFound,
                format!("the font has no glyph or kerning class `{side}`"),
            )
            .with_hint("Name the sides as `kern list` and `kern marks` list them."));
        }
    }
    let mark = mark_of(font, left, right);
    match verdict {
        KernVerdict::Good if font.kerned_by_hand(left, right) => match mark {
            Some(m) if !m.teaches() => Ok(Some(Op::SetKernMark {
                left: left.to_owned(),
                right: right.to_owned(),
                mark: Some(KernMark {
                    taught_by: actor.to_owned(),
                    ..m.clone()
                }),
            })),
            _ => Ok(None),
        },
        KernVerdict::Good => {
            // Kept by hand at the kern that text shows for it now: setting
            // the kern marks it as the person's.
            let value = entry(font, left, right).unwrap_or_else(|| shown(font, left, right));
            Ok(Some(Op::SetKern {
                left: left.to_owned(),
                right: right.to_owned(),
                value: Some(value),
                by_hand: true,
            }))
        }
        KernVerdict::Clear => match mark {
            Some(m) if !m.taught_by.is_empty() => Ok(Some(Op::SetKernMark {
                left: left.to_owned(),
                right: right.to_owned(),
                mark: Some(KernMark {
                    taught_by: String::new(),
                    ..m.clone()
                }),
            })),
            _ => Err(Error::new(
                ErrorCode::NotFound,
                format!("`{left}`·`{right}` carries no good mark to take back"),
            )
            .with_hint(
                "Only an agent's pair the person marked good can be taken back; `kern delete` hands a pair of your own back to the measure.",
            )),
        },
    }
}

/// The op that marks every agent's pair good, as `actor`, in one undo
/// step: Teach the Voice in the Kerning Voice sheet, `kern marks
/// --teach`. `None` when no pair is kept apart; refused for an agent.
pub fn teach_all_op(font: &Font, actor: &str) -> Result<Option<Op>> {
    if !is_person(actor) {
        return Err(Error::new(
            ErrorCode::Validation,
            "an agent cannot say which pairs teach the voice",
        )
        .with_hint(
            "Ask the person to run `kern marks --teach` (or press Teach the Voice in the Kerning Voice sheet).",
        ));
    }
    let ops: Vec<Op> = font
        .kern_marks
        .iter()
        .filter(|m| !m.teaches() && font.kerned_by_hand(&m.left, &m.right))
        .map(|m| Op::SetKernMark {
            left: m.left.clone(),
            right: m.right.clone(),
            mark: Some(KernMark {
                taught_by: actor.to_owned(),
                ..m.clone()
            }),
        })
        .collect();
    Ok((!ops.is_empty()).then(|| Op::Batch {
        label: Some("teach the voice with the agents' hand pairs".into()),
        ops,
    }))
}

/// A pair kerned by hand as `kern marks` lists it.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct MarkedKern {
    pub left: String,
    pub right: String,
    /// Its kern now.
    pub value: f64,
    /// The kern that text showed for it before it was set by hand; absent
    /// where the pair has no mark.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub was: Option<f64>,
    /// Who set it: `cli`, `gui-macos`, `gui-gtk`, an agent's name, or
    /// `unknown` for a pair from before pairs recorded who set them.
    pub actor: String,
    /// The person who marked an agent's pair good; absent otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub taught_by: Option<String>,
    /// Whether the voice learns from it.
    pub teaches: bool,
}

/// One actor's hand pairs, as `kern marks` counts them.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct ActorKerns {
    pub actor: String,
    pub pairs: usize,
    /// How many of them teach the voice.
    pub teaching: usize,
}

/// The reply of `kern marks`.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct KernMarks {
    /// Every pair kerned by hand, by its sides.
    pub marks: Vec<MarkedKern>,
    /// The pairs the voice learns from.
    pub teaching: usize,
    /// Agents' pairs kept apart from learning.
    pub kept_apart: usize,
    /// Every actor's pairs, by name.
    pub by_actor: Vec<ActorKerns>,
    /// What to do next, in the user's words.
    pub next: String,
}

/// Every pair kerned by hand, with who set it and whether it teaches.
pub fn kern_marks(font: &Font) -> KernMarks {
    let mut marks = Vec::new();
    for (left, rights) in &font.hand_kerning {
        for right in rights {
            let Some(value) = entry(font, left, right) else {
                continue;
            };
            let mark = mark_of(font, left, right);
            marks.push(MarkedKern {
                left: left.clone(),
                right: right.clone(),
                value,
                was: mark.and_then(|m| m.was),
                actor: mark.map_or_else(|| "unknown".to_owned(), |m| m.actor.clone()),
                taught_by: mark
                    .filter(|m| !m.taught_by.is_empty())
                    .map(|m| m.taught_by.clone()),
                teaches: mark.is_none_or(KernMark::teaches),
            });
        }
    }
    let mut by_actor: Vec<ActorKerns> = Vec::new();
    for m in &marks {
        match by_actor.iter_mut().find(|a| a.actor == m.actor) {
            Some(a) => {
                a.pairs += 1;
                a.teaching += usize::from(m.teaches);
            }
            None => by_actor.push(ActorKerns {
                actor: m.actor.clone(),
                pairs: 1,
                teaching: usize::from(m.teaches),
            }),
        }
    }
    let teaching = marks.iter().filter(|m| m.teaches).count();
    let kept_apart = marks.len() - teaching;
    let next = if kept_apart > 0 {
        format!(
            "{kept_apart} pair(s) an agent kerned are kept apart from the voice: look at them and mark the ones you agree with (`kern mark <left> <right> good`, or `kern marks --teach` for all)"
        )
    } else if marks.is_empty() {
        "kern a pair by hand (`kern set`, or answer the Kerning Check: `kern check`) and the voice learns from it".into()
    } else {
        "the voice learns from every pair here: `kern voice show` says what it learned".into()
    };
    KernMarks {
        marks,
        teaching,
        kept_apart,
        by_actor,
        next,
    }
}

/// The file in a font's `.loveletter` folder that records who undid the
/// change waiting to be redone. An undo is a judgement, as a hand pair is,
/// and only the person's undo teaches. So the vote that an undone `kern auto`
/// casts (see [`crate::spacing::KernVote`]) records who cast it. The file is
/// beside the history cursor rather than in the history. An undo moves the
/// cursor and writes no line, and a vote lasts only while that change waits.
const UNDONE_BY: &str = "undone-by";

/// Who undid a change, as the undo left it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct UndoneBy {
    /// The change that was undone. For an undo of several changes, it is the
    /// oldest one, where the cursor now is.
    id: u64,
    /// The session's actor.
    actor: String,
}

/// Record that `actor` undid `undone`, the changes that an undo reverted,
/// oldest first. The oldest is where the cursor now is. An undo calls this
/// once its cursor is written. A file that cannot be written costs only the
/// vote: an undo by unknown hands counts as the person's, as a hand pair from
/// before pairs recorded who set them does. So a failure here does not fail
/// the undo.
pub fn note_undo(dir: &Path, undone: &[crate::session::HistoryEntry], actor: &str) {
    let Some(oldest) = undone.first() else {
        return;
    };
    let record = UndoneBy {
        id: oldest.id,
        actor: actor.to_owned(),
    };
    if let Ok(text) = serde_json::to_string(&record) {
        let _ = std::fs::write(dir.join(UNDONE_BY), text);
    }
}

/// Who undid the change numbered `id`, if the last undo was of that change
/// and recorded who made it.
pub fn undone_by(dir: &Path, id: u64) -> Option<String> {
    let text = std::fs::read_to_string(dir.join(UNDONE_BY)).ok()?;
    let record: UndoneBy = serde_json::from_str(&text).ok()?;
    (record.id == id).then_some(record.actor)
}

/// The votes that the change `undone` casts when it is undone, by whoever
/// the font's `dir` records as undoing it. None when an agent undid it: an
/// agent taking back the measure's kerns may be undoing its own run. Only the
/// person teaches the voice, as only the person's hand pairs do. Otherwise
/// [`crate::spacing::kern_votes_of`]. An undo that was not recorded (one from
/// before undos recorded who made them) counts as the person's.
pub fn undo_votes(
    dir: &Path,
    undone: &crate::session::HistoryEntry,
    font: &Font,
) -> Vec<crate::spacing::KernVote> {
    if undone_by(dir, undone.id).is_some_and(|actor| !is_person(&actor)) {
        return Vec::new();
    }
    crate::spacing::kern_votes_of(&undone.op, font)
}

// Why not the CLI or the UI: a hand pair moves to new classes only when a kerning run
// regroups the classes under it, and no small font makes `kern auto` do that on demand.
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::ops::apply;

    fn font() -> Font {
        let mut font = Font::new("Demo", "Regular", crate::model::Metrics::default());
        for name in ["A", "V"] {
            font.glyphs
                .insert(name.into(), crate::model::Glyph::new(name, vec![], 500.0));
        }
        font
    }

    #[test]
    fn a_carried_hand_pair_keeps_its_mark() {
        let mut before = font();
        before
            .groups
            .insert("public.kern1.A".into(), vec!["A".into()]);
        before
            .groups
            .insert("public.kern2.V".into(), vec!["V".into()]);
        apply(
            &mut before,
            &Op::SetKern {
                left: "public.kern1.A".into(),
                right: "public.kern2.V".into(),
                value: Some(-80.0),
                by_hand: true,
            },
        )
        .unwrap();
        before.kern_marks.push(KernMark {
            left: "public.kern1.A".into(),
            right: "public.kern2.V".into(),
            actor: "claude".into(),
            was: Some(-40.0),
            taught_by: String::new(),
        });
        let mut after = before.clone();
        let run = Op::Batch {
            label: Some("kern auto".into()),
            ops: vec![
                Op::SetGroup {
                    name: "public.kern1.A2".into(),
                    members: vec!["A".into()],
                },
                Op::SetKern {
                    left: "public.kern1.A".into(),
                    right: "public.kern2.V".into(),
                    value: None,
                    by_hand: false,
                },
                Op::SetKern {
                    left: "public.kern1.A2".into(),
                    right: "public.kern2.V".into(),
                    value: Some(-80.0),
                    by_hand: true,
                },
            ],
        };
        apply(&mut after, &run).unwrap();
        let ops = implied_marks(&before, &after, &run, "cli");
        for op in &ops {
            apply(&mut after, op).unwrap();
        }
        let carried = mark_of(&after, "public.kern1.A2", "public.kern2.V").unwrap();
        assert_eq!(carried.actor, "claude");
        assert_eq!(carried.was, Some(-40.0));
        assert!(mark_of(&after, "public.kern1.A", "public.kern2.V").is_none());
        assert!(!teaches(&after, "public.kern1.A2", "public.kern2.V"));
    }
}
