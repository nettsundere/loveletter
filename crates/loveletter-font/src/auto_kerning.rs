//! Kerning that follows the font's shapes. A `kern auto` run over the whole font
//! turns it on, and the font records how the run was made ([`AutoKerning`]). From
//! then on, after a change that moves ink or kerning policy, loveletter kerns the
//! affected glyphs again in the same way. The session adds that kerning to the
//! change's own history entry, so undo stays exact and the table never goes stale.
//!
//! An upgrade of the tool never changes the table of a finished font. The
//! font records the version of the measurement that made its table
//! ([`KERN_MEASURE`]). While that version differs from this tool's, the table stays
//! as it is until a person runs `kern auto` again ([`KerningState`]).

use crate::Result;
use crate::layout::{KERN_GROUP_LEFT, KERN_GROUP_RIGHT};
use crate::model::{AutoKerning, Font};
use crate::ops::{Op, Reply};
use crate::session::REKERN_MOST;
use crate::spacing::{
    AutoKern, KERN_MEASURE, KernModel, auto_kern_with, effective_voice, kern_pairs_with,
    representative,
};
use crate::word_spacing::{trim_to_words, word_pairs, words_hold};

/// Whether a font's kerning follows its shapes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case", tag = "state")]
pub enum KerningState {
    /// After a change that moves ink or kerning policy, loveletter kerns the
    /// affected glyphs again.
    Follows,
    /// The table stays as it is: the whole font was never kerned by
    /// measurement, or `kern auto --off` turned the following off.
    Stopped,
    /// The table was made by a version of the measurement (`made_by`; 0 means
    /// before versions were recorded) that differs from this tool's (`measure`). So the
    /// table stays as it is until `kern auto` kerns the font again. From then on,
    /// the kerning follows the shapes.
    Waits { made_by: u32, measure: u32 },
}

/// The next step for a font whose kerning waits.
pub const KERNING_WAITS_HINT: &str = "Run `kern auto` to kern the font by this tool's measure; its kerning then follows its shapes again.";

impl KerningState {
    pub fn of(font: &Font) -> KerningState {
        match &font.auto_kerning {
            None => KerningState::Stopped,
            Some(run) if run.measure == KERN_MEASURE => KerningState::Follows,
            Some(run) => KerningState::Waits {
                made_by: run.measure,
                measure: KERN_MEASURE,
            },
        }
    }

    pub fn follows(self) -> bool {
        self == KerningState::Follows
    }

    /// Why the kerning waits, in plain words. The next step is
    /// [`KERNING_WAITS_HINT`]. `None` unless the kerning waits.
    pub fn waits_because(self) -> Option<String> {
        match self {
            KerningState::Waits { made_by: 0, .. } => Some(
                "this font's kerning was made by an earlier measure than this tool's: the table stays as it is"
                    .to_owned(),
            ),
            KerningState::Waits { made_by, measure } => Some(format!(
                "this font's kerning was made by measure {made_by} and this tool's is {measure}: the table stays as it is"
            )),
            _ => None,
        }
    }
}

/// A run over the whole font: the kerning, and what trimming it to words did.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AutoKernRun {
    pub kerning: AutoKern,
    /// The number of class pairs that the run would have kerned but that no word
    /// contains. They are left out of the table. It is 0 unless the run trims to words.
    pub dropped: usize,
    /// How many words were used, and from which lists (`en`, `ru`, `zh`,
    /// `own`). Both are empty unless the run trims to words.
    pub words: usize,
    pub lists: Vec<String>,
}

/// `kern auto` over the whole font, with the settings in `run` and the model `m`
/// (the font's effective voice, or a reference font's), as ops for one batch. The run
/// makes kerning follow the shapes. When the font does not already follow this
/// exact run, the first op records the run. The inverse of that op undoes it
/// together with the kerns.
pub fn auto_kern_run(m: &KernModel, font: &Font, run: &AutoKerning) -> Result<AutoKernRun> {
    run.validate()?;
    let mut kerning = auto_kern_with(m, font, run.tightness, None)?;
    let (mut dropped, mut words, mut lists) = (0, 0, Vec::new());
    if run.words {
        let pairs = word_pairs(font, &run.own_words)?;
        dropped = trim_to_words(font, &mut kerning, &pairs);
        words = pairs.words;
        lists = pairs.lists;
    }
    if font.auto_kerning.as_ref() != Some(run) {
        kerning.ops.insert(
            0,
            Op::SetAutoKerning {
                run: Some(run.clone()),
            },
        );
    }
    // The run writes every pair again, most of them unchanged. Keep only
    // the ops that change the font. So a second run produces no ops, and a run
    // after a change of voice produces ops only for the pairs that moved.
    kerning.ops = least_ops(font, std::mem::take(&mut kerning.ops));
    Ok(AutoKernRun {
        kerning,
        dropped,
        words,
        lists,
    })
}

/// The smallest subset of `ops` that leaves the font's kerning where all of `ops`
/// would leave it. Of the ops on one pair or one class, only the last one counts,
/// and only when it changes what the font holds. The function works on the ops and
/// the font's tables alone, and applies nothing. So a run on a large font that
/// writes every one of its pairs again costs nothing extra.
fn least_ops(font: &Font, ops: Vec<Op>) -> Vec<Op> {
    #[derive(Hash, PartialEq, Eq)]
    enum Key<'a> {
        Pair(&'a str, &'a str),
        Class(&'a str),
    }
    fn key(op: &Op) -> Option<Key<'_>> {
        match op {
            Op::SetKern { left, right, .. } => Some(Key::Pair(left, right)),
            Op::SetGroup { name, .. } => Some(Key::Class(name)),
            _ => None,
        }
    }
    let mut last: std::collections::HashMap<Key<'_>, usize> =
        std::collections::HashMap::with_capacity(ops.len());
    for (i, op) in ops.iter().enumerate() {
        if let Some(key) = key(op) {
            last.insert(key, i);
        }
    }
    let changes = |op: &Op| match op {
        Op::SetKern {
            left,
            right,
            value,
            by_hand,
        } => {
            let now = font
                .kerning
                .get(left)
                .and_then(|row| row.get(right))
                .copied();
            now != *value || font.kerned_by_hand(left, right) != (*by_hand && value.is_some())
        }
        Op::SetGroup { name, members } => {
            font.groups.get(name).map_or(&[][..], Vec::as_slice) != members.as_slice()
        }
        Op::SetAutoKerning { run } => font.auto_kerning != *run,
        Op::SetVoice { voice } => font.voice != *voice,
        _ => true,
    };
    let keep: Vec<bool> = ops
        .iter()
        .enumerate()
        .map(|(i, op)| key(op).is_none_or(|key| last.get(&key) == Some(&i)) && changes(op))
        .collect();
    drop(last);
    ops.into_iter()
        .zip(keep)
        .filter_map(|(op, keep)| keep.then_some(op))
        .collect()
}

/// What a change requires of a font whose kerning follows its shapes.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Follow {
    /// Nothing: the change moves neither ink nor policy, or it is a kerning
    /// run of its own, or it is a batch that moves ink and sets kerning itself.
    Nothing,
    /// An edit: these glyphs are kerned again.
    Glyphs(Vec<String>),
    /// A sweep: the whole font is kerned again.
    Whole,
    /// Hand pairs or the voice changed. Kern the whole font again when the
    /// effective voice moved; otherwise kern only the pairs handed back.
    Policy,
}

fn flat<'a>(op: &'a Op, out: &mut Vec<&'a Op>) {
    match op {
        Op::Batch { ops, .. } => ops.iter().for_each(|o| flat(o, out)),
        other => out.push(other),
    }
}

fn is_class(side: &str) -> bool {
    side.starts_with(KERN_GROUP_LEFT) || side.starts_with(KERN_GROUP_RIGHT)
}

/// Whether `op` changes where a glyph's ink sits against its advance.
fn moves_ink(op: &Op) -> bool {
    matches!(
        op,
        Op::SetStrokes { .. }
            | Op::TransformGlyph { .. }
            | Op::SetSegmentCurve { .. }
            | Op::SetGlyphPen { .. }
            | Op::SetPenScale { .. }
            | Op::SetGlyphApex { .. }
            | Op::SetAdvance { .. }
            | Op::SetSidebearings { .. }
            | Op::SetComponents { .. }
            | Op::SetShapes { .. }
            | Op::Bake { .. }
            | Op::Unbake { .. }
            | Op::ExtractStrokes { .. }
            | Op::DeriveGlyph { .. }
            | Op::SetOutline { .. }
            | Op::RestoreGlyph { .. }
    )
}

/// Whether `op` redraws most of the font, or moves the lines between which the
/// measurement works: the pen and stroke rules, a script's style, the metrics.
fn sweeps(op: &Op) -> bool {
    matches!(
        op,
        Op::SetStyle { .. } | Op::SetScriptStyle { .. } | Op::SetMetrics { .. }
    )
}

/// What `op` requires of the kerning. `op` took the font from `before` to `after`
/// with `reply`. The answer is nothing when kerning does not follow the shapes.
pub(crate) fn follow(before: &Font, after: &Font, op: &Op, reply: &Reply) -> Follow {
    if after.auto_kerning.is_none() {
        return Follow::Nothing;
    }
    let mut ops = Vec::new();
    flat(op, &mut ops);
    // A change that kerns by measurement, or sets how kerning follows, is a
    // kerning run of its own, so nothing is added to it.
    let own_run = ops.iter().any(|o| match o {
        Op::SetAutoKerning { .. } => true,
        Op::SetGroup { name, .. } => is_class(name),
        Op::SetKern {
            left,
            right,
            value,
            by_hand,
        } => !by_hand && (value.is_some() || !before.kerned_by_hand(left, right)),
        _ => false,
    });
    if own_run {
        return Follow::Nothing;
    }
    let policy = ops.iter().any(|o| {
        matches!(
            o,
            Op::SetVoice { .. } | Op::SetKern { .. } | Op::SetKernMark { .. }
        )
    });
    let ink = ops.iter().any(|o| moves_ink(o));
    let sweep = ops.iter().any(|o| sweeps(o));
    // A batch that moves ink and also sets kerning decides its own
    // kerning, so loveletter kerns nothing behind its back.
    if policy && (ink || sweep) {
        return Follow::Nothing;
    }
    if sweep {
        return Follow::Whole;
    }
    if ink {
        let changed: Vec<String> = match reply {
            Reply::Changed { glyphs } => glyphs.clone(),
            Reply::Glyph { glyph } => vec![glyph.name.clone()],
        };
        // A joined form is never kerned, so adding, redrawing or removing one
        // requires nothing of the kerning.
        let joined_form = |name: &String| {
            [before, after].iter().any(|f| {
                f.glyphs
                    .get(name)
                    .is_some_and(|g| crate::cursive::JoinForm::of_glyph(g).is_some())
            })
        };
        // A variant is kerned as its letter is, so drawing it again requires nothing.
        let variant = |name: &String| {
            [before, after]
                .iter()
                .any(|f| crate::natural_variation::is_variant(f, name))
        };
        let changed: Vec<String> = changed
            .into_iter()
            .filter(|n| !joined_form(n) && !variant(n))
            .collect();
        return match changed.len() {
            0 => Follow::Nothing,
            n if n <= REKERN_MOST => Follow::Glyphs(changed),
            _ => Follow::Whole,
        };
    }
    if policy {
        return Follow::Policy;
    }
    Follow::Nothing
}

/// The ops that bring the kerning of `after` in line with what `follow`
/// requires. `op` took the font from `before` to `after`.
pub(crate) fn follow_ops(follow: &Follow, before: &Font, after: &Font, op: &Op) -> Result<Vec<Op>> {
    let Some(run) = &after.auto_kerning else {
        return Ok(Vec::new());
    };
    let whole = |voice: &crate::model::Voice| -> Result<Vec<Op>> {
        let m = KernModel::default().voiced(voice);
        Ok(auto_kern_run(&m, after, run)?.kerning.ops)
    };
    match follow {
        Follow::Nothing => Ok(Vec::new()),
        // An edit is kerned the way a whole run kerns it. The classes are found
        // again from the shapes, so a glyph drawn back to its old shape returns to
        // its old class. A hand pair on a class follows each of its members wherever
        // they go, and the members' own pairs are measured again. The pairs already
        // measured are kept (see `kern_pairs`), so the run measures only the edited
        // glyph's pairs anew. Only what moved is written.
        Follow::Glyphs(_) | Follow::Whole => whole(&effective_voice(after)?.0),
        Follow::Policy => {
            let (was, _) = effective_voice(before)?;
            let (now, _) = effective_voice(after)?;
            // The first `?` or `!` kerned by hand, or the last one handed back,
            // turns the measured kerning of sentence marks on or off. Then every
            // such pair is measured again.
            let marks_turn = crate::spacing::kerns_a_sentence_mark_by_hand(before)
                != crate::spacing::kerns_a_sentence_mark_by_hand(after);
            if was != now || marks_turn {
                return whole(&now);
            }
            // The voice is unchanged. Only a pair handed back to the measurement
            // needs its value, and only for a side that is not in a class. A glyph
            // in a class takes its class's value again.
            let mut ops = Vec::new();
            flat(op, &mut ops);
            let in_class = |prefix: &str, side: &str| {
                !is_class(side)
                    && after.groups.iter().any(|(g, members)| {
                        g.starts_with(prefix) && members.iter().any(|n| n == side)
                    })
            };
            let words = if run.words {
                Some(word_pairs(after, &run.own_words)?)
            } else {
                None
            };
            let members_of = |side: &str| -> Vec<String> {
                after
                    .groups
                    .get(side)
                    .cloned()
                    .unwrap_or_else(|| vec![side.to_owned()])
            };
            let m = KernModel::default().voiced(&now);
            let mut back = Vec::new();
            for o in ops {
                let Op::SetKern {
                    left,
                    right,
                    value: None,
                    ..
                } = o
                else {
                    continue;
                };
                if !before.kerned_by_hand(left, right)
                    || after
                        .kerning
                        .get(left)
                        .is_some_and(|row| row.contains_key(right))
                    || in_class(KERN_GROUP_LEFT, left)
                    || in_class(KERN_GROUP_RIGHT, right)
                {
                    continue;
                }
                if words
                    .as_ref()
                    .is_some_and(|w| !words_hold(after, &members_of, &w.weight, left, right))
                {
                    continue;
                }
                let (Some(l), Some(r)) =
                    (representative(after, left), representative(after, right))
                else {
                    continue;
                };
                if let Some(value) = kern_pairs_with(&m, after, &[(l, r)], run.tightness)?[0] {
                    back.push(Op::SetKern {
                        left: left.clone(),
                        right: right.clone(),
                        value: Some(value),
                        by_hand: false,
                    });
                }
            }
            Ok(back)
        }
    }
}
