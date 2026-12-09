//! What a font's voice learns from the person.
//!
//! The voice is five numbers, one for each kind of pair. Each number scales
//! the fraction of the pull that the measure kerns that kind of pair by (see
//! `spacing::KernModel`). When the font sets none, loveletter learns the
//! voice from what the person said. That is the pairs that the person set by
//! hand, and the kerns that they took back by undoing a run right after it
//! (see `spacing::KernVote`). Each of these is a target for the kern that the
//! measure gives its pair. Each kind's number is the least-squares scale that
//! comes nearest to its targets. A prior draws it toward the measure's own
//! scale (1).
//!
//! Only the person's own judgements teach the voice. A pair that an agent
//! kerned by hand is kept apart until the person marks it good (see
//! `kern_marks`).
//!
//! This module decides how much a target weighs. A table entry is not a
//! judgement. A pair set by hand on a class reaches every pair of its
//! members. When the classes are gathered again (after a new measure or an
//! edit), the pair is carried onto each new class that holds its members.
//! So one judgement becomes several entries, and no entry weighs more than
//! the others.

use std::collections::HashMap;

use crate::kern_check::{Reading, text_pairs_kept};
use crate::layout::{KERN_GROUP_LEFT, KERN_GROUP_RIGHT};
use crate::model::Font;
use crate::spacing::{KernModel, KernVote, VOICE_PRIOR, VoiceKinds, representative};

/// How a font's voice learns from what the person said.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VoiceLearning {
    /// Weigh each pair set by hand by the fraction of text that it decides.
    /// That fraction covers the pairs of letters whose kern it is, through
    /// its classes, by how often words set them. It is weighed against
    /// `prior` as a fraction of the text of its kind of pair. When this is
    /// false, count each table entry as one pair, against `prior` pairs.
    pub by_text: bool,
    /// The weight behind the measure's own scale. With `by_text`, it is this
    /// fraction of the text of the kind of pair; otherwise it is this many
    /// pairs.
    pub prior: f64,
    /// The ratio of a target to the measure's kern is capped at this value,
    /// and never goes below 0. A value of 0 leaves the ratio as it is.
    pub ratio_most: f64,
    /// A target whose ratio lies further than this from the number being
    /// learned counts that much less, in proportion. A value of 0 counts each
    /// target in full.
    pub huber: f64,
}

impl VoiceLearning {
    /// Each table entry counts as one pair, against [`VOICE_PRIOR`] pairs.
    /// The voice learned this way until the judgements were weighed by text.
    /// A pair set on a class that the classes later split counts once for
    /// every class that it was carried onto.
    pub const COUNTED: VoiceLearning = VoiceLearning {
        by_text: false,
        prior: VOICE_PRIOR,
        ratio_most: 0.0,
        huber: 0.0,
    };

    /// How [`crate::spacing::effective_voice`] learns. Each judgement is
    /// weighed by the text that it decides, against a twentieth of the text
    /// of its kind of pair. A target that lies more than half the measure's
    /// own scale away from the number being learned counts less, in
    /// proportion.
    ///
    /// The numbers come from the lab (loveletter-compile's
    /// `kern_fidelity_lab --learning`). In the lab, every system font answers
    /// with its own table: 120 Latin and 27 Cyrillic fonts, compared with a
    /// voice that never learns. Over 5 to 40 looks, a designer who answers
    /// the Kerning Check removes on average 11.7 points more of the Latin
    /// text's error, and 0.8 more of the Cyrillic. A designer who corrects
    /// the worst pair first removes 17.0 and 1.3 more. That is as much as
    /// counting entries did (10.6 and 16.4, 1.1 and 1.5), within a point.
    /// A single exception (the font's worst pair, answered first) leaves the
    /// rest of the text better on average (−1.5 %). It makes 14 of the 120
    /// Latin fonts worse, by at most 7.9 %, and 4 of the 27 Cyrillic fonts,
    /// by at most 3.3 %. Counting entries made 22 fonts worse, by up to 71 %.
    /// And a judgement carried onto several classes weighs as much as it
    /// weighed whole.
    pub const DEFAULT: VoiceLearning = VoiceLearning {
        by_text: true,
        prior: 0.05,
        ratio_most: 0.0,
        huber: 0.5,
    };
}

/// A pair of letters that no word list holds counts as this fraction of its
/// text. That makes it as rare as the rarest words that the lists keep, set
/// in capitals. So a pair set by hand in a script without a list, or on
/// pairs that words never set, still weighs a little. Its weight grows with
/// the number of pairs that it reaches.
pub const RARE_PAIR: f64 = 1e-7;

/// An undo of a run right after the run is one vote. In each kind of pair
/// that the undo took kerns back from, its votes together weigh this fraction
/// of the weight behind the measure's own scale. That is what one pair weighs
/// against the [`VOICE_PRIOR`] pairs that a counted voice starts from.
pub const UNDO_SHARE_OF_PRIOR: f64 = 1.0 / VOICE_PRIOR;

/// What the fit reads: each target with its weight, and what each target
/// reaches. A target holds the glyphs that its sides are measured by, and the
/// kern that the person wants. For each voice number, the fit also reads the
/// weight behind the measure's own scale.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Lesson {
    pub targets: Vec<(String, String, f64)>,
    pub weights: Vec<f64>,
    /// For each target set by hand (the first `reach.len()` targets): the
    /// number of glyph pairs whose kern it is in text, and their fraction of
    /// the text's gaps, summed over the scripts read.
    pub reach: Vec<(usize, f64)>,
    pub priors: [f64; 5],
    /// The scripts whose word lists were read.
    pub scripts: usize,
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

/// Each glyph's kerning class on one side. This is the first class by name
/// that holds the glyph, which is the class that text layout uses (see
/// `layout::kern_entry`).
fn classes_of<'a>(font: &'a Font, prefix: &str) -> HashMap<&'a str, &'a str> {
    let mut out = HashMap::new();
    for (name, glyphs) in &font.groups {
        if name.starts_with(prefix) {
            for glyph in glyphs {
                out.entry(glyph.as_str()).or_insert(name.as_str());
            }
        }
    }
    out
}

/// The table entry that text layout reads the kern of `left`·`right` from,
/// as `layout::kern_entry` finds it. That is the pair's own entry, else the
/// entry of one glyph with the other's class, else the entry of the two
/// classes.
fn deciding<'a>(
    font: &'a Font,
    left_classes: &HashMap<&str, &'a str>,
    right_classes: &HashMap<&str, &'a str>,
    left: &'a str,
    right: &'a str,
) -> Option<(&'a str, &'a str)> {
    let has = |l: &str, r: &str| font.kerning.get(l).is_some_and(|m| m.contains_key(r));
    let (lc, rc) = (
        left_classes.get(left).copied(),
        right_classes.get(right).copied(),
    );
    if has(left, right) {
        return Some((left, right));
    }
    if let Some(rc) = rc
        && has(left, rc)
    {
        return Some((left, rc));
    }
    if let Some(lc) = lc
        && has(lc, right)
    {
        return Some((lc, right));
    }
    match (lc, rc) {
        (Some(lc), Some(rc)) if has(lc, rc) => Some((lc, rc)),
        _ => None,
    }
}

/// What the person said, as `learning` weighs it.
pub(crate) fn lesson(font: &Font, votes: &[KernVote], learning: &VoiceLearning) -> Lesson {
    let entries: Vec<(&str, &str, f64)> = font
        .hand_kerning
        .iter()
        .flat_map(|(left, rights)| {
            rights.iter().filter_map(move |right| {
                // An agent's pair is kept apart until the person marks it
                // good (see `kern_marks`).
                if !crate::kern_marks::teaches(font, left, right) {
                    return None;
                }
                let value = font.kerning.get(left).and_then(|r| r.get(right))?;
                Some((left.as_str(), right.as_str(), *value))
            })
        })
        .collect();
    let mut out = Lesson::default();
    if !learning.by_text {
        for (left, right, value) in entries {
            let (Some(l), Some(r)) = (representative(font, left), representative(font, right))
            else {
                continue;
            };
            out.targets.push((l, r, value));
            out.weights.push(1.0);
            out.reach.push((1, 0.0));
        }
        for vote in votes {
            out.targets
                .push((vote.left.clone(), vote.right.clone(), vote.kept));
            out.weights.push(vote.weight);
        }
        out.priors = [learning.prior; 5];
        return out;
    }

    // How often text sets each pair of glyphs, summed over the scripts'
    // lists.
    let texts = text_pairs_kept(font, &Reading::MIXED);
    out.scripts = texts.len();
    let mut share: HashMap<(&str, &str), f64> = HashMap::new();
    for text in texts.iter() {
        for ((l, r), s) in &text.share {
            *share.entry((l.as_str(), r.as_str())).or_insert(0.0) += s;
        }
    }
    let kinds = VoiceKinds::of(&KernModel::default(), font);
    // The text of each kind of pair: the pairs that words set, plus every
    // other pair of the kind, counted as a rare pair.
    let mut totals = [0.0f64; 5];
    for ((l, r), s) in &share {
        if let Some(slot) = kinds.slot(l, r) {
            totals[slot] += s;
        }
    }
    let mut sides = [[0.0f64; 3]; 2];
    for glyph in font.glyphs.values().filter(|g| !g.outline.is_empty()) {
        for (side, counts) in sides.iter_mut().enumerate() {
            if let Some(of) = kinds.side(&glyph.name, side) {
                counts[of] += 1.0;
            }
        }
    }
    let pairs_of = |a: usize, b: usize| sides[0][a] * sides[1][b];
    let counts = [
        pairs_of(0, 0),
        pairs_of(0, 1),
        pairs_of(1, 1),
        pairs_of(1, 0),
        pairs_of(0, 2) + pairs_of(1, 2) + pairs_of(2, 0) + pairs_of(2, 1),
    ];
    for (k, total) in totals.iter_mut().enumerate() {
        *total += RARE_PAIR * counts[k];
        out.priors[k] = learning.prior * *total;
    }

    // Weigh each entry by the text whose kern it is. When an entry is
    // carried onto several classes, its parts together weigh what the whole
    // entry weighed.
    let (left_classes, right_classes) = (
        classes_of(font, KERN_GROUP_LEFT),
        classes_of(font, KERN_GROUP_RIGHT),
    );
    for (left, right, value) in entries {
        let (mut pairs, mut text, mut weight) = (0usize, 0.0, 0.0);
        for l in members(font, left) {
            for r in members(font, right) {
                if deciding(font, &left_classes, &right_classes, l, r) != Some((left, right)) {
                    continue;
                }
                let s = share.get(&(l, r)).copied().unwrap_or(0.0);
                pairs += 1;
                text += s;
                weight += s.max(RARE_PAIR);
            }
        }
        let (Some(l), Some(r)) = (representative(font, left), representative(font, right)) else {
            continue;
        };
        if pairs == 0 {
            continue;
        }
        out.targets.push((l, r, value));
        out.weights.push(weight);
        out.reach.push((pairs, text));
    }

    // An undo's votes. Each vote is weighed by how often text sets its pair.
    // In each kind of pair, the votes together weigh what one undo is worth.
    let raw: Vec<(Option<usize>, f64)> = votes
        .iter()
        .map(|v| {
            let s = share
                .get(&(v.left.as_str(), v.right.as_str()))
                .copied()
                .unwrap_or(0.0);
            (kinds.slot(&v.left, &v.right), s.max(RARE_PAIR))
        })
        .collect();
    let mut by_kind = [0.0f64; 5];
    for (slot, w) in &raw {
        if let Some(slot) = slot {
            by_kind[*slot] += w;
        }
    }
    for (vote, (slot, w)) in votes.iter().zip(raw) {
        let Some(slot) = slot else { continue };
        out.targets
            .push((vote.left.clone(), vote.right.clone(), vote.kept));
        out.weights
            .push(w / by_kind[slot] * out.priors[slot] * UNDO_SHARE_OF_PRIOR);
    }
    out
}
