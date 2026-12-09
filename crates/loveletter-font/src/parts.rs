//! Parts: a glyph built from another glyph. A part is a component, so a
//! change to the glyph it comes from reaches every glyph that uses it in the
//! same change. The one idea takes three forms:
//!
//! - a look-alike linked whole: the Cyrillic `о` is the Latin `o`, placed
//!   once, under its own code point, advance and kerning (`glyph link`);
//! - a designer's own part: a stem, a bowl, a whole letter placed inside
//!   another beside its own strokes (`glyph add-part`);
//! - detached again: the part's strokes copied into the glyph, to be drawn
//!   its own way from then on (`glyph detach`).
//!
//! Marks (accents and other glyphs placed on an anchor) are parts too, but
//! they have their own commands (`glyph place-mark`) and stay where they are
//! when a glyph is detached.
//!
//! How a part is drawn. A part is both shared and adapted: one edit of a
//! radical reaches every character, and each character squeezes the radical
//! into its own slot at the font's stroke weight. The two demands live at
//! different levels. The skeleton is shared, and the placement transforms
//! the skeleton. The pen of the glyph that the part is placed in then draws
//! it, so the outline is derived and never scaled ([`PartDrawn::Skeleton`]:
//! what `glyph detach` would draw, while the part stays linked). A placement
//! that only moves a part, drawn with the same pen, draws exactly the part's
//! outline moved. So that outline is placed as it is and stays a plain UFO
//! component. The same holds for marks (seated whole by their anchors),
//! baked outlines (no skeleton) and exact shapes, which keep their form only
//! upright ([`PartDrawn::Outline`]). No setting chooses between the two
//! ways: the placement and the pens determine the choice.

use std::collections::BTreeSet;

use kurbo::Affine;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::expand::{ExpandOptions, expand_in};
use crate::model::{Component, Font, Glyph, GlyphStatus, Shape, Stroke, SvgPath, mark_of_glyph};
use crate::ops::Op;
use crate::{Error, ErrorCode, Result};

/// Whether the glyph named `base` is a mark: a glyph of exact shapes placed
/// by `glyph place-mark`, or one that attaches through a `_` anchor.
pub fn is_mark(font: &Font, base: &str) -> bool {
    mark_of_glyph(base).is_some() || font.glyphs.get(base).is_some_and(Glyph::is_mark)
}

/// Whether a component is placed where the template or the designer put it
/// on the upright glyph: every part that is not a mark seated on an anchor.
/// The dots of an Arabic letter are such a part: `twoDots` carries no `_`
/// anchor, and the template puts it at a place on the letter. Mark seating
/// places a mark with a `_` anchor on the leaning drawing of its base (see
/// [`crate::mark_seating`]), so that placement is stored leaning already.
pub fn placed_as_drawn(font: &Font, component: &Component) -> bool {
    !font.glyphs.get(&component.base).is_some_and(Glyph::is_mark)
}

/// Where a component's outline lands when `glyph` is drawn. A part placed on
/// the upright glyph (see [`placed_as_drawn`]) has its placement taken
/// through the font's slant, so that it leans with the glyph as a part drawn
/// from its skeleton does. A seated mark is placed as it is. A glyph that
/// stands upright in an italic (a Han character) places every component as
/// it is.
pub fn placed_affine(font: &Font, glyph: &Glyph, component: &Component) -> kurbo::Affine {
    let affine = component.affine();
    if !placed_as_drawn(font, component) {
        return affine;
    }
    let slant = font.metrics.slant_of(glyph);
    slant * affine * slant.inverse()
}

/// How a part placed in a glyph is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PartDrawn {
    /// Its skeleton is placed (moved, squeezed, turned as the placement
    /// says) and drawn with the pen of the glyph it is placed in, so its
    /// strokes keep the font's weight. A saved `.glif` holds the drawn
    /// outline; the reference stays in loveletter's own data, so an edit of
    /// the part still reaches the glyph.
    Skeleton,
    /// Its outline is placed as it is: a mark, a baked outline, a part of
    /// exact shapes, or a part only moved and drawn with the same pen (which
    /// the pen would draw the same). A saved `.glif` keeps it as a plain
    /// component.
    Outline,
}

/// One part of a glyph and how it is drawn, as `glyph show` reports it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PartDrawing {
    /// Its place among the glyph's components, from 0.
    pub component: usize,
    /// The glyph placed.
    pub base: String,
    pub drawn: PartDrawn,
    /// Why it is drawn so, in a sentence.
    pub why: String,
}

/// Whether a placement only moves what it places: no squeeze, stretch,
/// turn or mirror.
fn moved_only(transform: [f64; 6]) -> bool {
    let [a, b, c, d, _, _] = transform;
    (a - 1.0).abs() < 1e-9 && b.abs() < 1e-9 && c.abs() < 1e-9 && (d - 1.0).abs() < 1e-9
}

/// What a part's skeleton holds, following its own parts down as `glyph
/// detach` copies them under `place`: whether it has strokes to draw, and
/// whether its exact shapes can go along (only upright and unraised).
fn skeleton_drawable(font: &Font, part: &Glyph, place: Affine, depth: usize) -> Option<bool> {
    if depth > 32 {
        return None;
    }
    // As `copy_in` takes them: exact shapes only upright, unscaled and on
    // the line.
    let [a, b, c, d, _, dy] = place.as_coeffs();
    let upright = a == 1.0 && b == 0.0 && c == 0.0 && d == 1.0 && dy == 0.0;
    if !part.shapes.is_empty() && !upright {
        return None;
    }
    let mut strokes = !part.strokes.is_empty();
    for c in &part.components {
        let Some(base) = font.glyphs.get(&c.base) else {
            continue;
        };
        if base.baked || is_mark(font, &c.base) {
            continue;
        }
        strokes |= skeleton_drawable(font, base, place * c.affine(), depth + 1)?;
    }
    Some(strokes)
}

/// How `component`, placed in `glyph`, is drawn, and why in a sentence.
/// The rule needs no setting: a part is drawn from its skeleton with the
/// glyph's pen whenever placing its outline would draw anything else.
pub fn part_drawn(font: &Font, glyph: &Glyph, component: &Component) -> (PartDrawn, String) {
    let outline = |why: String| (PartDrawn::Outline, why);
    let Some(base) = font.glyphs.get(&component.base) else {
        return outline(format!(
            "`{}` is not in the font, so nothing of it is drawn",
            component.base
        ));
    };
    if is_mark(font, &component.base) {
        return outline("a mark: placed whole where its anchor puts it".into());
    }
    if base.baked {
        return outline(
            "a baked outline: it has no skeleton to draw, so its outline is placed".into(),
        );
    }
    match skeleton_drawable(font, base, component.affine(), 0) {
        None => {
            return outline(
                "it draws exact shapes, which keep their form only upright and unraised: \
                 its outline is placed"
                    .into(),
            );
        }
        Some(false) => {
            return outline(
                "it draws no strokes, only shapes or marks: its outline is placed".into(),
            );
        }
        Some(true) => {}
    }
    if !moved_only(component.transform) {
        return (
            PartDrawn::Skeleton,
            "squeezed, stretched, turned or mirrored: its skeleton is placed so and drawn with \
             this glyph's pen, so its strokes keep the font's weight"
                .into(),
        );
    }
    // A glyph that sets no pen of its own (a look-alike linked whole) draws
    // its part the way the part is drawn on its own.
    let style = font.style_of(glyph);
    let own_pen = glyph.pen.is_some() || glyph.pen_scale.is_some();
    if own_pen && glyph.pen_under(&style.pen) != base.pen_under(&style.pen) {
        return (
            PartDrawn::Skeleton,
            "only moved, but this glyph draws with a pen of its own: the part's skeleton is drawn \
             with it"
                .into(),
        );
    }
    outline(
        "only moved, and drawn with the same pen: its outline is what the pen draws, placed as it is"
            .into(),
    )
}

/// Every part of `glyph` (marks too) and how each is drawn, in component
/// order.
pub fn part_drawings(font: &Font, glyph: &Glyph) -> Vec<PartDrawing> {
    glyph
        .components
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let (drawn, why) = part_drawn(font, glyph, c);
            PartDrawing {
                component: i,
                base: c.base.clone(),
                drawn,
                why,
            }
        })
        .collect()
}

/// Whether any part of `glyph` is drawn from its skeleton.
pub fn draws_any_skeleton(font: &Font, glyph: &Glyph) -> bool {
    !glyph.baked
        && glyph
            .components
            .iter()
            .any(|c| part_drawn(font, glyph, c).0 == PartDrawn::Skeleton)
}

/// The components of `glyph` whose outline is placed as it is, in order:
/// what a `.glif` keeps as component references. None for a baked glyph. A
/// baked glyph's outline is its whole drawing, including what it placed,
/// and every surface draws that outline. A reference beside it would draw
/// that ink twice in the built font. (The list of components stays in the
/// glyph's lib, for unbaking.)
pub fn placed_whole<'a>(font: &Font, glyph: &'a Glyph) -> Vec<&'a Component> {
    if glyph.baked {
        return Vec::new();
    }
    glyph
        .components
        .iter()
        .filter(|c| part_drawn(font, glyph, c).0 == PartDrawn::Outline)
        .collect()
}

/// `glyph` as its pen draws it, returned as two values. The first is a glyph
/// with its own strokes and shapes, and every part drawn from its skeleton
/// copied in where it is placed (as `glyph detach` would). Among its
/// components, it keeps only the pieces that those parts place whole (their
/// marks and baked parts). The second is the components placed by their
/// outline, in order. Expansion draws the first with the glyph's pen and
/// places the second, so the drawn outline is the first's, then the second's.
pub fn drawn_and_placed<'a>(font: &Font, glyph: &'a Glyph) -> (Option<Glyph>, Vec<&'a Component>) {
    let mut drawn: Option<Glyph> = None;
    let mut taken: BTreeSet<String> = BTreeSet::new();
    let mut placed = Vec::new();
    for c in &glyph.components {
        let base = font.glyphs.get(&c.base);
        let copied = match base {
            Some(base) if part_drawn(font, glyph, c).0 == PartDrawn::Skeleton => {
                let into = drawn.get_or_insert_with(|| {
                    taken = glyph.strokes.iter().map(|s| s.id.clone()).collect();
                    Glyph {
                        components: Vec::new(),
                        outline: Vec::new(),
                        ..glyph.clone()
                    }
                });
                let mut part = into.clone();
                let mut ids = taken.clone();
                match copy_in(font, base, c.affine(), &mut ids, &mut part, 0) {
                    Ok(()) => {
                        *into = part;
                        taken = ids;
                        true
                    }
                    Err(_) => false,
                }
            }
            _ => false,
        };
        if !copied {
            placed.push(c);
        }
    }
    (drawn, placed)
}

/// The glyph that `glyph` is linked to whole, if it is linked: a single
/// part, not a mark, placed upright and unscaled (moved sideways at most),
/// with nothing drawn of its own.
pub fn linked_to<'a>(font: &Font, glyph: &'a Glyph) -> Option<&'a str> {
    if glyph.baked || !glyph.strokes.is_empty() || !glyph.shapes.is_empty() {
        return None;
    }
    let [only] = glyph.components.as_slice() else {
        return None;
    };
    let [a, b, c, d, _, dy] = only.transform;
    let upright = a == 1.0 && b == 0.0 && c == 0.0 && d == 1.0 && dy == 0.0;
    (upright && !is_mark(font, &only.base)).then_some(only.base.as_str())
}

/// The parts of a glyph that are not marks, in component order.
pub fn parts_of(font: &Font, glyph: &Glyph) -> Vec<String> {
    glyph
        .components
        .iter()
        .filter(|c| !is_mark(font, &c.base))
        .map(|c| c.base.clone())
        .collect()
}

/// `glyphs` in their order, except that every glyph comes after those of
/// its parts (at any depth) that are among them. A change that moves many
/// glyphs at once (spacing them all, drawing a style at another weight)
/// applies in this order. A part moved after the glyph built from it was
/// placed would carry that glyph's ink along a second time.
pub fn parts_first<'a>(font: &Font, glyphs: Vec<&'a Glyph>) -> Vec<&'a Glyph> {
    let chosen: std::collections::BTreeMap<&str, &'a Glyph> =
        glyphs.iter().map(|g| (g.name.as_str(), *g)).collect();
    let mut placed = std::collections::BTreeSet::new();
    let mut out = Vec::with_capacity(glyphs.len());
    for g in glyphs {
        // Depth first, parts before the glyph; `placed` is marked on entry,
        // so even a cycle (which `refuse_cycle` keeps out) ends.
        let mut stack = vec![(g, false)];
        while let Some((g, parts_done)) = stack.pop() {
            if parts_done {
                out.push(g);
                continue;
            }
            if !placed.insert(g.name.as_str()) {
                continue;
            }
            stack.push((g, true));
            for c in g.components.iter().rev() {
                if let Some(part) = chosen.get(c.base.as_str())
                    && !is_mark(font, &c.base)
                    && !placed.contains(c.base.as_str())
                {
                    stack.push((part, false));
                }
            }
        }
    }
    out
}

/// Whether `glyph` is drawn from `from`, at any depth: placing `from` in
/// `glyph` would then draw a glyph inside itself.
fn uses(font: &Font, glyph: &str, from: &str) -> bool {
    let mut stack = vec![glyph.to_owned()];
    let mut seen = std::collections::BTreeSet::new();
    while let Some(name) = stack.pop() {
        if name == from {
            return true;
        }
        if !seen.insert(name.clone()) {
            continue;
        }
        if let Some(g) = font.glyphs.get(&name) {
            stack.extend(g.components.iter().map(|c| c.base.clone()));
        }
    }
    false
}

fn refuse_cycle(font: &Font, glyph: &str, part: &str) -> Result<()> {
    if glyph == part {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("glyph `{glyph}` cannot be built from itself"),
        )
        .with_detail("glyph", glyph)
        .with_hint("Name another glyph as the part."));
    }
    if uses(font, part, glyph) {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("`{part}` is already built from `{glyph}`, so it cannot be a part of it"),
        )
        .with_detail("glyph", glyph)
        .with_detail("part", part)
        .with_hint(format!(
            "Run `loveletter glyph detach {part}` first, or build `{glyph}` from another glyph."
        )));
    }
    Ok(())
}

fn refuse_baked(glyph: &Glyph) -> Result<()> {
    if glyph.baked {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("glyph `{}` is baked; its outline is the truth", glyph.name),
        )
        .with_detail("glyph", glyph.name.as_str())
        .with_hint(format!(
            "Run `loveletter glyph unbake {}` first, so its strokes and parts draw it.",
            glyph.name
        )));
    }
    Ok(())
}

/// A look-alike linked to the glyph it is drawn like.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Link {
    /// The glyph that now draws nothing of its own.
    pub glyph: String,
    /// The glyph it is drawn from.
    pub source: String,
    /// How far the source is moved sideways inside it, in font units.
    pub offset: f64,
    /// Its advance before linking and after: a look-alike placed where its
    /// source stands is as wide as the source from then on.
    pub advance_before: f64,
    pub advance: f64,
}

/// Link `glyph` to `source`: its strokes and shapes are replaced by `source`
/// placed whole, `offset` units sideways. Its code point, anchors, kerning
/// and name stay its own. Returns the glyph as it will be.
pub fn linked_glyph(font: &Font, glyph: &str, source: &str, offset: f64) -> Result<(Glyph, Link)> {
    let current = font.glyph(glyph)?;
    font.glyph(source)?;
    refuse_cycle(font, glyph, source)?;
    if is_mark(font, source) {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("`{source}` is a mark; a glyph is linked to a letter"),
        )
        .with_detail("glyph", glyph)
        .with_hint(format!(
            "Place it instead: loveletter glyph place-mark {glyph} <mark> --at x,y"
        )));
    }
    let mut next = current.clone();
    next.strokes.clear();
    next.shapes.clear();
    next.baked = false;
    next.components = vec![Component {
        base: source.to_owned(),
        transform: [1.0, 0.0, 0.0, 1.0, offset, 0.0],
    }];
    // A placeholder linked to a letter is accepted: it shows that letter now
    // and follows it from here on.
    if next.status == GlyphStatus::Placeholder {
        next.status = GlyphStatus::Derived;
        next.pen = None;
    }
    if offset == 0.0 && font.monospace.is_none() {
        next.advance = font.glyph(source)?.advance;
    }
    next.outline = expand_in(font, &next, &ExpandOptions::default())?;
    let link = Link {
        glyph: glyph.to_owned(),
        source: source.to_owned(),
        offset,
        advance_before: current.advance,
        advance: next.advance,
    };
    Ok((next, link))
}

/// `glyph link <glyph> --to <source>`: one undo step. When the two are drawn
/// alike (skeletons equal but for a sideways move), the source is placed
/// where the glyph's drawing stood. Otherwise it is placed where the source
/// stands, and the glyph's own drawing is replaced (undo brings it back).
pub fn link_op(font: &Font, glyph: &str, source: &str) -> Result<(Op, Link)> {
    let offset = crate::look_alikes::drawn_alike(font, font.glyph(glyph)?, font.glyph(source)?)
        .unwrap_or(0.0);
    let (next, link) = linked_glyph(font, glyph, source, offset)?;
    Ok((
        Op::Batch {
            label: Some(format!("link {glyph} to {source}")),
            ops: vec![Op::RestoreGlyph { glyph: next }],
        },
        link,
    ))
}

/// `glyph add-part <glyph> <part>`: place `part` in `glyph`, its origin at
/// `(x, y)`, scaled and turned about it, beside the glyph's own strokes. One
/// undo step; a change to `part` reaches `glyph` from then on.
pub fn add_part_op(
    font: &Font,
    glyph: &str,
    part: &str,
    (x, y): (f64, f64),
    scale: f64,
    rotate_deg: f64,
) -> Result<Op> {
    if !(scale.is_finite() && scale > 0.0) || ![rotate_deg, x, y].iter().all(|v| v.is_finite()) {
        return Err(Error::new(
            ErrorCode::Validation,
            "--scale must be greater than 0, and --at and --rotate numbers",
        )
        .with_hint("E.g. --at 0,0 --scale 1 --rotate 0."));
    }
    let g = font.glyph(glyph)?;
    font.glyph(part)?;
    refuse_baked(g)?;
    refuse_cycle(font, glyph, part)?;
    let mut components = g.components.clone();
    components.push(Component::placed(part, x, y, scale, rotate_deg));
    Ok(Op::SetComponents {
        glyph: glyph.to_owned(),
        components,
    })
}

fn no_such_part(font: &Font, glyph: &Glyph, part: &str) -> Error {
    let parts = parts_of(font, glyph);
    Error::new(
        ErrorCode::Validation,
        format!("glyph `{}` has no part `{part}`", glyph.name),
    )
    .with_detail("glyph", glyph.name.as_str())
    .with_detail("part", part)
    .with_hint(if parts.is_empty() {
        format!(
            "`{}` is built from no other glyph; `loveletter glyph add-part {} <glyph>` adds one.",
            glyph.name, glyph.name
        )
    } else {
        format!("Its parts are: {}.", parts.join(", "))
    })
}

/// `glyph remove-part <glyph> <part>`: take every placement of `part` out of
/// `glyph`. One undo step.
pub fn remove_part_op(font: &Font, glyph: &str, part: &str) -> Result<Op> {
    let g = font.glyph(glyph)?;
    if !g.components.iter().any(|c| c.base == part) || is_mark(font, part) {
        return Err(no_such_part(font, g, part));
    }
    Ok(Op::SetComponents {
        glyph: glyph.to_owned(),
        components: g
            .components
            .iter()
            .filter(|c| c.base != part)
            .cloned()
            .collect(),
    })
}

/// A stroke id that is not yet in `taken`: the part's own id, or that id
/// with a number after it.
fn free_id(id: &str, taken: &mut std::collections::BTreeSet<String>) -> String {
    let mut candidate = id.to_owned();
    let mut n = 2;
    while taken.contains(&candidate) {
        candidate = format!("{id}-{n}");
        n += 1;
    }
    taken.insert(candidate.clone());
    candidate
}

/// The strokes, shapes and marks a part brings when it is copied in under
/// `place`, following its own parts down.
fn copy_in(
    font: &Font,
    part: &Glyph,
    place: Affine,
    taken: &mut std::collections::BTreeSet<String>,
    into: &mut Glyph,
    depth: usize,
) -> Result<()> {
    if depth > 32 {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("the parts form a cycle at `{}`", part.name),
        ));
    }
    for stroke in &part.strokes {
        into.strokes.push(Stroke {
            id: free_id(&stroke.id, taken),
            skeleton: SvgPath::from_bezpath(&(place * stroke.skeleton.to_bezpath()?)),
            ..stroke.clone()
        });
    }
    if !part.shapes.is_empty() {
        let [a, b, c, d, dx, dy] = place.as_coeffs();
        if a != 1.0 || b != 0.0 || c != 0.0 || d != 1.0 || dy != 0.0 {
            return Err(Error::new(
                ErrorCode::Validation,
                format!(
                    "`{}` draws exact shapes, which cannot be copied scaled, turned or raised",
                    part.name
                ),
            )
            .with_hint("Leave it as a part, or place it upright on the baseline first."));
        }
        for shape in &part.shapes {
            let mut shape = shape.clone();
            shape.shift_x(dx);
            into.shapes.push(shape);
        }
    }
    for c in &part.components {
        let placed = place * c.affine();
        // A mark stays placed. So does a baked part, whose strokes no longer
        // draw it.
        if is_mark(font, &c.base) || font.glyphs.get(&c.base).is_some_and(|b| b.baked) {
            into.components.push(Component {
                base: c.base.clone(),
                transform: placed.as_coeffs(),
            });
        } else {
            copy_in(font, font.glyph(&c.base)?, placed, taken, into, depth + 1)?;
        }
    }
    Ok(())
}

/// `glyph detach <glyph> [--part <part>]`: copy a part's strokes into the
/// glyph, so it is drawn its own way from then on and no longer follows the
/// part. Every part unless one is named; marks stay placed. A glyph whose
/// part is a baked outline keeps that outline, baked. One undo step.
pub fn detach_op(font: &Font, glyph: &str, part: Option<&str>) -> Result<Op> {
    let g = font.glyph(glyph)?;
    refuse_baked(g)?;
    let chosen: Vec<&Component> = g
        .components
        .iter()
        .filter(|c| !is_mark(font, &c.base) && part.is_none_or(|p| c.base == p))
        .collect();
    if chosen.is_empty() {
        return Err(match part {
            Some(p) => no_such_part(font, g, p),
            None => Error::new(
                ErrorCode::Validation,
                format!("glyph `{glyph}` is built from no other glyph; nothing to detach"),
            )
            .with_detail("glyph", glyph)
            .with_hint("Its strokes are already its own; edit them directly."),
        });
    }
    let mut next = g.clone();
    let label = format!("detach {glyph}");
    // A part that is a baked outline has no strokes to hand over: the glyph
    // keeps the drawing it shows now, baked, which `glyph extract-strokes`
    // can turn back into strokes.
    if chosen
        .iter()
        .any(|c| font.glyphs.get(&c.base).is_some_and(|b| b.baked))
    {
        next.components.clear();
        next.baked = true;
        next.status = GlyphStatus::Designed;
        return Ok(Op::Batch {
            label: Some(label),
            ops: vec![Op::RestoreGlyph { glyph: next }],
        });
    }
    next.components = g
        .components
        .iter()
        .filter(|c| !chosen.iter().any(|k| std::ptr::eq(*k, *c)))
        .cloned()
        .collect();
    let mut taken: std::collections::BTreeSet<String> =
        g.strokes.iter().map(|s| s.id.clone()).collect();
    for c in &chosen {
        copy_in(
            font,
            font.glyph(&c.base)?,
            c.affine(),
            &mut taken,
            &mut next,
            0,
        )?;
    }
    if next.status == GlyphStatus::Placeholder {
        next.status = GlyphStatus::Derived;
        next.pen = None;
    }
    next.outline = expand_in(font, &next, &ExpandOptions::default())?;
    Ok(Op::Batch {
        label: Some(label),
        ops: vec![Op::RestoreGlyph { glyph: next }],
    })
}

/// Everything that a glyph puts on the page, whole:
/// - the strokes it draws: its own, then those of every part where the part
///   is placed, as `glyph detach` would copy them in;
/// - its exact shapes;
/// - the pieces that stay placed by reference (marks, and parts whose
///   outline is baked).
///
/// A look-alike linked whole returns its source's drawing, so a ligature
/// composed from `а` has strokes to start from.
///
/// The composers (the f's ligatures, a ligature side by side, the coding
/// ligatures) take each letter through this and nothing narrower. So none
/// of them can carry the i's stem and forget its dot: every piece goes
/// along unless the composer names it and gives a reason.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Drawing {
    pub strokes: Vec<Stroke>,
    pub shapes: Vec<Shape>,
    /// Marks, and parts whose outline is baked: placed by reference, as the
    /// glyph places them.
    pub placed: Vec<Component>,
}

impl Drawing {
    /// What `glyph` draws, its parts followed down.
    pub fn of(font: &Font, glyph: &Glyph) -> Drawing {
        let mut drawn = glyph.clone();
        drawn.components.clear();
        let mut taken: std::collections::BTreeSet<String> =
            glyph.strokes.iter().map(|s| s.id.clone()).collect();
        for c in &glyph.components {
            let Some(base) = font.glyphs.get(&c.base) else {
                continue;
            };
            if base.baked || is_mark(font, &c.base) {
                drawn.components.push(c.clone());
                continue;
            }
            let mut part = drawn.clone();
            match copy_in(font, base, c.affine(), &mut taken, &mut part, 0) {
                Ok(()) => drawn = part,
                // A part that cannot be copied in (exact shapes scaled or
                // turned) still draws: it stays placed whole.
                Err(_) => drawn.components.push(c.clone()),
            }
        }
        Drawing {
            strokes: drawn.strokes,
            shapes: drawn.shapes,
            placed: drawn.components,
        }
    }

    /// Nothing drawn at all.
    pub fn is_empty(&self) -> bool {
        self.strokes.is_empty() && self.shapes.is_empty() && self.placed.is_empty()
    }

    /// Every piece moved `dx` along the line, each stroke's id led by
    /// `prefix` (`f-stem`), so letters set side by side keep their ids apart.
    pub fn moved(mut self, dx: f64, prefix: &str) -> Result<Drawing> {
        let shift = Affine::translate((dx, 0.0));
        for s in &mut self.strokes {
            s.skeleton = SvgPath::from_bezpath(&(shift * s.skeleton.to_bezpath()?));
            s.id = format!("{prefix}-{}", s.id);
        }
        for shape in &mut self.shapes {
            shape.shift_x(dx);
        }
        for c in &mut self.placed {
            c.transform = (shift * c.affine()).as_coeffs();
        }
        Ok(self)
    }

    /// Put every piece into `glyph`, after what it already draws.
    pub fn add_to(self, glyph: &mut Glyph) {
        glyph.strokes.extend(self.strokes);
        glyph.shapes.extend(self.shapes);
        glyph.components.extend(self.placed);
    }

    /// The strokes alone, for a drawer that redraws strokes and cannot carry
    /// the rest (`drawer` names it). A glyph that also draws exact shapes or
    /// places marks is refused rather than drawn without them.
    pub fn strokes_alone(self, glyph: &str, drawer: &str) -> Result<Vec<Stroke>> {
        if self.shapes.is_empty() && self.placed.is_empty() {
            return Ok(self.strokes);
        }
        Err(Error::new(
            ErrorCode::Validation,
            format!(
                "glyph `{glyph}` draws exact shapes or places marks, which {drawer} cannot carry, \
                 so it would lose them"
            ),
        )
        .with_detail("glyph", glyph)
        .with_hint(format!(
            "Draw what `{glyph}` draws as shapes or marks with strokes instead \
             (`glyph add-stroke`), then try again."
        )))
    }

    /// The outline of every piece that is not a stroke, where it stands:
    /// what a stroke led past this drawing must keep clear of.
    pub fn other_ink(&self, font: &Font) -> Result<Vec<kurbo::BezPath>> {
        let mut out = Vec::new();
        for shape in &self.shapes {
            out.extend(crate::shapes::shape_contours(shape)?);
        }
        for c in &self.placed {
            let Some(base) = font.glyphs.get(&c.base) else {
                continue;
            };
            let place = c.affine();
            for contour in &base.outline {
                out.push(place * contour.path.to_bezpath()?);
            }
            for s in &base.strokes {
                out.push(place * s.skeleton.to_bezpath()?);
            }
        }
        Ok(out)
    }
}
