//! What a history entry does not need to keep of a change. It can leave out
//! the ops on a glyph that a later op of the same change overwrites whole, and
//! the ops on glyphs that the change left exactly as they were. Some agents
//! send the whole font again on every pass (for example, a Han font recomposed
//! from its radicals, with every character's components cleared, strokes set
//! and pen scaled). Without this, every pass would record every glyph three
//! times over, outline included, whether the glyph moved or not. With these
//! ops left out, an entry holds what the change moved, once.

use std::collections::BTreeSet;

use crate::model::{Font, Glyph};
use crate::ops::Op;

/// The one glyph that an op changes. The op changes nothing else, apart from
/// what follows from that glyph by itself (the outlines of the glyphs that
/// place it, and the ligatures composed from it). That is worked out again
/// whenever the glyph is set. `None` for an op that adds or deletes a glyph,
/// reaches past one glyph, or touches no glyph.
fn glyph_of(op: &Op) -> Option<&str> {
    match op {
        Op::RestoreGlyph { glyph } => Some(&glyph.name),
        Op::SetStrokes { glyph, .. }
        | Op::TransformGlyph { glyph, .. }
        | Op::SetSegmentCurve { glyph, .. }
        | Op::SetGlyphPen { glyph, .. }
        | Op::SetPenScale { glyph, .. }
        | Op::SetGlyphApex { glyph, .. }
        | Op::SetGlyphJoins { glyph, .. }
        | Op::SetAdvance { glyph, .. }
        | Op::SetSidebearings { glyph, .. }
        | Op::SetUnicodes { glyph, .. }
        | Op::SetAnchors { glyph, .. }
        | Op::SetLigature { glyph, .. }
        | Op::SetComponents { glyph, .. }
        | Op::SetLayoutEngine { glyph, .. }
        | Op::SetShapes { glyph, .. }
        | Op::SetShaping { glyph, .. }
        | Op::SetReordering { glyph, .. }
        | Op::Bake { glyph }
        | Op::Unbake { glyph }
        | Op::ExtractStrokes { glyph }
        | Op::DeriveGlyph { glyph }
        | Op::SetOutline { glyph, .. }
        | Op::SetLayers { glyph, .. }
        | Op::SetBackground { glyph, .. }
        | Op::SetForeground { glyph, .. } => Some(glyph),
        _ => None,
    }
}

/// An inverse without the ops that a later op of the same run overwrites.
/// When the change is undone, a glyph is set again and again (each op's
/// inverse restores the glyph as it stood before that op), and only the last
/// restore counts. Only a run of ops on that one glyph is shortened, so
/// nothing else ever sees the states that are left out. Whatever follows from
/// the glyph is worked out again from the restore that stays.
pub(crate) fn without_superseded(inverse: Op) -> Op {
    match inverse {
        Op::Batch { label, ops } => {
            let mut kept: Vec<Op> = Vec::with_capacity(ops.len());
            // Walk back from the end. `overwritten` is the glyph that a
            // restore (or delete) further on sets whole, for as long as the
            // run of ops on it lasts.
            let mut overwritten: Option<String> = None;
            for op in ops.into_iter().rev() {
                let op = without_superseded(op);
                let target = glyph_of(&op).map(str::to_owned);
                if target.is_some() && target == overwritten {
                    continue;
                }
                overwritten = match &op {
                    Op::RestoreGlyph { glyph } => Some(glyph.name.clone()),
                    Op::DeleteGlyph { name } => Some(name.clone()),
                    _ => None,
                };
                kept.push(op);
            }
            kept.reverse();
            Op::Batch { label, ops: kept }
        }
        other => other,
    }
}

/// A change and its inverse without their ops on glyphs that the change left
/// as they were. Before every op on such a glyph, the glyph stood as it did
/// before the change, and it stands that way afterwards. `before` and `after`
/// are the font on either side of the change. This applies only to a change
/// of glyph ops, kerning and notes. A change that restyles or remeasures the
/// whole font keeps everything.
pub(crate) fn without_unchanged_glyphs(
    op: Op,
    inverse: Op,
    before: &Font,
    after: &Font,
) -> (Op, Op) {
    let mut pairs = Vec::new();
    let mut blocked = BTreeSet::new();
    if !pair_up(&op, &inverse, &mut pairs, &mut blocked) {
        return (op, inverse);
    }
    let mut candidates: BTreeSet<&str> = BTreeSet::new();
    for (forward, back) in &pairs {
        let (Some(name), Some(back_name)) = (glyph_of(forward), glyph_of(back)) else {
            continue;
        };
        let was = before.glyphs.get(name);
        if name == back_name && was.is_some_and(|was| stood_as(back, was)) {
            candidates.insert(name);
        } else {
            blocked.insert(name.to_owned());
            blocked.insert(back_name.to_owned());
        }
    }
    let unchanged: BTreeSet<String> = candidates
        .into_iter()
        .filter(|name| !blocked.contains(*name))
        .filter(
            |name| match (before.glyphs.get(*name), after.glyphs.get(*name)) {
                (Some(b), Some(a)) => same_glyph(b, a),
                _ => false,
            },
        )
        .map(str::to_owned)
        .collect();
    if unchanged.is_empty() {
        return (op, inverse);
    }
    (
        without_ops_on(op, &unchanged),
        without_ops_on(inverse, &unchanged),
    )
}

/// Pair each op of a change with its inverse (a batch's inverse holds one
/// inverse per op, last first). When a pair is not one glyph op on each
/// side, every glyph that it may touch is blocked. Returns false when the
/// change holds an op that may touch every glyph, or when the two do not
/// pair up.
fn pair_up<'a>(
    forward: &'a Op,
    back: &'a Op,
    pairs: &mut Vec<(&'a Op, &'a Op)>,
    blocked: &mut BTreeSet<String>,
) -> bool {
    match (forward, back) {
        (Op::Batch { ops, .. }, Op::Batch { ops: backs, .. }) => {
            ops.len() == backs.len()
                && ops
                    .iter()
                    .zip(backs.iter().rev())
                    .all(|(f, b)| pair_up(f, b, pairs, blocked))
        }
        (Op::Batch { .. }, _) => false,
        // A glyph op whose undoing reaches other glyphs (the forms that it
        // made for them): neither the op nor those glyphs are left out.
        (_, Op::Batch { .. }) if glyph_of(forward).is_some() => {
            block_all(forward, blocked);
            block_all(back, blocked);
            true
        }
        (_, Op::Batch { .. }) => false,
        _ if glyph_of(forward).is_some() => {
            pairs.push((forward, back));
            true
        }
        // Ops that may change a glyph without being an op on one glyph.
        (Op::AddGlyph { .. } | Op::DeleteGlyph { .. }, _) => {
            block_all(forward, blocked);
            block_all(back, blocked);
            true
        }
        (Op::SetAlternate { .. }, _) => false,
        // Ops that leave every glyph's drawing alone.
        (
            Op::SetKern { .. }
            | Op::SetGroup { .. }
            | Op::SetNote { .. }
            | Op::SetVoice { .. }
            | Op::SetAutoKerning { .. }
            | Op::SetSpacing { .. }
            | Op::SetBrief { .. }
            | Op::SetSamplePhrases { .. }
            | Op::SetWeightPolicy { .. }
            | Op::SetInfo { .. }
            | Op::SetClassification { .. }
            | Op::SetTarget { .. }
            | Op::SetFrequencyList { .. }
            | Op::SetFeatureName { .. }
            | Op::SetJoinMark { .. }
            | Op::SetJoinWeights { .. }
            // The record of which alternates a run drew, and of which engine
            // drew the forms, belongs to the font, not to a glyph. So a run
            // that restored a glyph as it stood leaves nothing in the history.
            | Op::SetJoinAlternates { .. }
            | Op::SetJoinEngine { .. }
            | Op::SetDrawEngine { .. }
            | Op::SetReferenceMark { .. }
            | Op::SetKernMark { .. }
            | Op::AddStyle { .. }
            | Op::RemoveStyle { .. }
            | Op::RestoreStyle { .. },
            _,
        ) => true,
        _ => false,
    }
}

/// Every glyph that an op may set, add or delete, including through its batches.
fn block_all(op: &Op, blocked: &mut BTreeSet<String>) {
    match op {
        Op::Batch { ops, .. } => ops.iter().for_each(|o| block_all(o, blocked)),
        Op::AddGlyph { name, .. } | Op::DeleteGlyph { name } => {
            blocked.insert(name.clone());
        }
        other => {
            if let Some(name) = glyph_of(other) {
                blocked.insert(name.to_owned());
            }
        }
    }
}

/// Whether an inverse records the glyph as `was`, the way it stood before the op.
fn stood_as(back: &Op, was: &Glyph) -> bool {
    match back {
        Op::RestoreGlyph { glyph } => same_glyph(glyph, was),
        Op::SetAdvance { advance, .. } => *advance == was.advance,
        Op::SetUnicodes { unicodes, .. } => *unicodes == was.unicodes,
        Op::SetLayoutEngine { layout_engine, .. } => *layout_engine == was.layout_engine,
        _ => false,
    }
}

/// Whether two glyphs are the same, with their outlines compared as a file
/// keeps them. (An outline drawn again and one read back from the file write
/// their numbers differently.) A run that places glyphs asks this before it
/// places one (`font join on` places only the forms that differ from the
/// font's), so a change holds only what it moves.
pub(crate) fn same_glyph(a: &Glyph, b: &Glyph) -> bool {
    let bare = |g: &Glyph| Glyph {
        outline: Vec::new(),
        ..g.clone()
    };
    bare(a) == bare(b) && crate::ops::same_drawing(&a.outline, &b.outline)
}

fn without_ops_on(op: Op, glyphs: &BTreeSet<String>) -> Op {
    match op {
        Op::Batch { label, ops } => Op::Batch {
            label,
            ops: ops
                .into_iter()
                .filter(|o| !glyph_of(o).is_some_and(|name| glyphs.contains(name)))
                .map(|o| without_ops_on(o, glyphs))
                .collect(),
        },
        other => other,
    }
}
