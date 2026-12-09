//! Outlines that an older build drew as lines, drawn again as curves.
//!
//! An older expander flattened every curve of a stroke into hundreds of
//! short lines. A font keeps the outline that it was saved with, because
//! `font build` ships what is stored. When this build reads such a font, it
//! draws again every glyph whose outline comes from its strokes. It does
//! this in memory, because reading never writes. The next change writes the
//! new outlines as an entry of its own, just before that change ("upgrade:
//! outlines refitted as curves", by `loveletter`). So a person can see the
//! upgrade and undo it (see [`crate::session`]). A baked glyph keeps its
//! outline, and so does a glyph whose outline already has curves in it:
//! those are a person's drawing.

use std::collections::{BTreeMap, BTreeSet};

use crate::expand::{ExpandOptions, expand_named};
use crate::model::{Contour, Font, Glyph};
use crate::ops::{Op, apply, outline_is_derived, restore_derived_outlines, same_drawing};

/// What the change is called in the history and in the apps' Undo item.
pub const REFIT_SUMMARY: &str = "outlines refitted as curves";

/// How many times the order of the change is corrected before it is used as
/// it stands: one pass per level of glyphs drawn from other glyphs.
const ORDER_PASSES: usize = 8;

/// The change that draws again, as curves, every glyph that an older
/// expander left as lines; `None` when there is none. The change holds each
/// glyph whole with its new outline, so the change and its undo use ops that
/// every build reads.
pub fn refit_as_curves(font: &Font) -> Option<Op> {
    let options = ExpandOptions::default();
    let mut redrawn: BTreeMap<String, Glyph> = BTreeMap::new();
    for glyph in font.glyphs.values() {
        if !outline_is_derived(glyph)
            || glyph.outline.is_empty()
            || has_curves(&glyph.outline).unwrap_or(true)
        {
            continue;
        }
        let Ok(outline) = expand_named(font, &glyph.name, &options) else {
            continue;
        };
        if !has_curves(&outline).unwrap_or(false) || same_drawing(&outline, &glyph.outline) {
            continue;
        }
        let mut new = glyph.clone();
        new.outline = outline;
        redrawn.insert(glyph.name.clone(), new);
    }
    if redrawn.is_empty() {
        return None;
    }
    // Undoing restores the glyphs in the reverse order, and restoring a
    // glyph draws again whatever is drawn from it (an accented letter from
    // its letter, a ligature from its letters). So a glyph drawn from
    // another comes first here and is restored last, after its parts.
    let mut order: Vec<String> = redrawn.keys().cloned().collect();
    let mut depths = BTreeMap::new();
    for name in &order {
        depth(font, name, &mut depths, &mut BTreeSet::new());
    }
    order.sort_by_key(|n| std::cmp::Reverse(depths.get(n).copied().unwrap_or(0)));
    let change = |order: &[String]| Op::Batch {
        label: Some(REFIT_SUMMARY.into()),
        ops: order
            .iter()
            .filter_map(|n| redrawn.get(n))
            .map(|g| Op::RestoreGlyph { glyph: g.clone() })
            .collect(),
    };
    // Parts that are not components (the letters of a composed ligature,
    // a letter's variants) are found by trying the undo. When the undo leaves
    // a glyph drawn anew, the glyph is moved to a place where it is restored
    // after the part that drew it.
    for _ in 0..ORDER_PASSES {
        let op = change(&order);
        let mut after = font.clone();
        let (_, inverse) = apply(&mut after, &op).ok()?;
        restore_derived_outlines(&mut after).ok()?;
        let mut undone = after;
        apply(&mut undone, &inverse).ok()?;
        restore_derived_outlines(&mut undone).ok()?;
        let astray: Vec<String> = order
            .iter()
            .filter(|n| undone.glyphs.get(*n) != font.glyphs.get(*n))
            .cloned()
            .collect();
        if astray.is_empty() {
            return Some(op);
        }
        order.retain(|n| !astray.contains(n));
        order.splice(0..0, astray);
    }
    Some(change(&order))
}

/// Whether an outline has a curve in it; `None` when a path cannot be read.
fn has_curves(outline: &[Contour]) -> Option<bool> {
    for contour in outline {
        let path = contour.path.to_bezpath().ok()?;
        if path
            .elements()
            .iter()
            .any(|el| matches!(el, kurbo::PathEl::CurveTo(..) | kurbo::PathEl::QuadTo(..)))
        {
            return Some(true);
        }
    }
    Some(false)
}

/// How many levels of components a glyph is drawn from: 0 for a glyph
/// drawn only from its own strokes.
fn depth(
    font: &Font,
    name: &str,
    depths: &mut BTreeMap<String, usize>,
    visiting: &mut BTreeSet<String>,
) -> usize {
    if let Some(d) = depths.get(name) {
        return *d;
    }
    // A cycle of components produces no drawing, so it ends the count.
    if !visiting.insert(name.to_owned()) {
        return 0;
    }
    let bases: Vec<String> = font
        .glyphs
        .get(name)
        .map(|g| g.components.iter().map(|c| c.base.clone()).collect())
        .unwrap_or_default();
    let d = bases
        .iter()
        .map(|b| depth(font, b, depths, visiting) + 1)
        .max()
        .unwrap_or(0);
    visiting.remove(name);
    depths.insert(name.to_owned(), d);
    d
}
