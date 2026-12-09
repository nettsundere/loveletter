//! `font compose --han --missing [--block <range>]`: compose every character
//! of a block that the font lacks, in one undo step. The parts come before
//! the characters that are built on them. For each character left out, the
//! reply says why. The structures leave it whole (it is drawn, not
//! composed), or they have no structure for it, or a part of it is missing.
//!
//! Some parts are missing from the font and are whole in the structures.
//! Such a part is drawn from the nearest glyph in the font that looks like it
//! ([`crate::han_variants`]: 戶 from 户, ⻀ from 艹, 氺 from 水). The part is
//! added as a glyph of its own, built from that glyph. So when the part is
//! drawn later, every character composed from it changes too.
//!
//! A part with no such alternative is listed first, with the number of
//! characters that need it. `--placeholders` adds each such part as a
//! placeholder cross. Then those characters are composed too, and they
//! follow the part once it is drawn.

use std::collections::{BTreeSet, HashMap, HashSet};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::han_compose::{FontComposition, compose_font};
use crate::han_structure::{Structure, code_point, em_width, face_of, glyph_for_char};
use crate::han_variants::{AlternativeKind, alternatives};
use crate::model::{
    Component, Font, Glyph, GlyphStatus, Stroke, StrokeRole, SvgPath, glyph_name_for,
};
use crate::ops::Op;
use crate::{Error, ErrorCode, Result};

/// A range of code points to compose, both ends included.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Block {
    pub first: char,
    pub last: char,
}

impl Block {
    /// The CJK Unified Ideographs block, U+4E00–U+9FFF: the default.
    pub const UNIFIED: Block = Block {
        first: '\u{4E00}',
        last: '\u{9FFF}',
    };

    /// `U+4E00..U+9FFF`, `U+4E00-U+9FFF`, `4E00-9FFF`, or one code point
    /// (`U+6797`, or the character itself).
    pub fn parse(text: &str) -> Result<Block> {
        let bad = || {
            Error::new(
                ErrorCode::Usage,
                format!("`{text}` is not a range of code points"),
            )
            .with_detail("block", text)
            .with_hint(
                "Give the first and last code point: `--block U+4E00..U+9FFF` (the CJK Unified \
                 Ideographs, the default), `--block U+3400-U+4DBF` (Extension A), or one \
                 character (`--block U+6797`).",
            )
        };
        let point = |s: &str| -> Option<char> {
            let s = s.trim();
            let mut chars = s.chars();
            if let (Some(c), None) = (chars.next(), chars.next())
                && !c.is_ascii()
            {
                return Some(c);
            }
            let hex = s
                .strip_prefix("U+")
                .or_else(|| s.strip_prefix("u+"))
                .unwrap_or(s);
            char::from_u32(u32::from_str_radix(hex, 16).ok()?)
        };
        let text = text.trim();
        let (first, last) = match text.split_once("..").or_else(|| text.split_once('-')) {
            Some((a, b)) => (point(a), point(b)),
            None => (point(text), point(text)),
        };
        let (Some(first), Some(last)) = (first, last) else {
            return Err(bad());
        };
        if first > last {
            return Err(bad().with_detail("first", code_point(first)));
        }
        Ok(Block { first, last })
    }

    /// `U+4E00–U+9FFF`, for a reply.
    pub fn shown(&self) -> String {
        if self.first == self.last {
            code_point(self.first)
        } else {
            format!("{}–{}", code_point(self.first), code_point(self.last))
        }
    }

    fn chars(&self) -> impl Iterator<Item = char> {
        (u32::from(self.first)..=u32::from(self.last)).filter_map(char::from_u32)
    }
}

/// A part that the font lacks, drawn from a glyph that the font has and that
/// looks like it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StandIn {
    #[serde(rename = "char")]
    pub ch: char,
    pub code_point: String,
    /// The glyph added for the part.
    pub glyph: String,
    /// What the part is drawn from: the character and its glyph.
    pub from: char,
    pub from_glyph: String,
    pub kind: AlternativeKind,
    /// How many of the composed characters use the part, directly or through
    /// another part.
    pub serves: usize,
}

/// A part that the font lacks, with nothing in the font that looks like it.
/// It is drawn by hand, or added as a placeholder cross (`--placeholders`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PartToDraw {
    #[serde(rename = "char")]
    pub ch: char,
    pub code_point: String,
    pub glyph: String,
    /// How many characters need the part, directly or through another part.
    pub serves: usize,
    /// A few of them, in block order.
    pub examples: String,
    /// Whether this change adds the part as a placeholder cross.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub added: bool,
}

/// The result of composing the missing characters of a block.
#[derive(Debug, Clone, PartialEq)]
pub struct MissingComposition {
    pub block: Block,
    /// The characters of the block that the font lacks.
    pub asked: usize,
    /// The characters that the structures leave whole and that nothing in the
    /// font looks like. They are drawn, not composed.
    pub undecomposable: Vec<char>,
    /// The characters that the built-in table has no structure for, and that
    /// nothing in the font looks like. They are drawn, or composed from a
    /// structure of the person's own.
    pub no_structure: Vec<char>,
    /// Parts drawn from an alternative, added in this change.
    pub stand_ins: Vec<StandIn>,
    /// Parts with no alternative. The part that most characters need comes
    /// first.
    pub to_draw: Vec<PartToDraw>,
    /// The rows of every composed character, parts first.
    pub composition: FontComposition,
    /// One batch for everything: the parts added, then the characters.
    pub op: Option<Op>,
}

/// Whether the glyph draws something (its strokes, parts or shapes).
fn drawn(g: &Glyph) -> bool {
    !g.strokes.is_empty() || !g.components.is_empty() || !g.shapes.is_empty()
}

/// The parts of a structure, as the composer reads them.
fn leaves(structure: &str) -> Vec<char> {
    Structure::parse(structure)
        .map(|s| s.parts())
        .unwrap_or_default()
}

/// A placeholder cross on the face that a part fills: a 横 across, and a 竖
/// down.
fn placeholder_cross(font: &Font, ch: char, name: &str) -> Glyph {
    let advance = em_width(font, None);
    let mut g = Glyph::new(name, vec![ch], advance);
    let pen = font.pen_of(&g).width;
    let face = face_of(font, Some(&g), pen).rect;
    let inset_x = face.width() * 0.1;
    let inset_y = face.height() * 0.1;
    let c = face.center();
    let n = |v: f64| (v * 10.0).round() / 10.0;
    g.strokes = vec![
        Stroke {
            flourish: None,
            id: "heng".into(),
            role: StrokeRole::Heng,
            skeleton: SvgPath::new(format!(
                "M {} {} L {} {}",
                n(face.x0 + inset_x),
                n(c.y),
                n(face.x1 - inset_x),
                n(c.y)
            )),
            start: None,
            end: None,
            width: Default::default(),
        },
        Stroke {
            flourish: None,
            id: "shu".into(),
            role: StrokeRole::Shu,
            skeleton: SvgPath::new(format!(
                "M {} {} L {} {}",
                n(c.x),
                n(face.y1 - inset_y),
                n(c.x),
                n(face.y0 + inset_y)
            )),
            start: None,
            end: None,
            width: Default::default(),
        },
    ];
    g.status = GlyphStatus::Placeholder;
    g
}

/// Compose every character of `block` that the font lacks. A part may have
/// nothing in the font that looks like it. With `placeholders`, such a part is
/// added as a placeholder cross. Without it, the characters that need the part
/// are left out and listed.
pub fn compose_missing(
    font: &Font,
    block: Block,
    placeholders: bool,
    redraw: bool,
) -> Result<MissingComposition> {
    let has: HashSet<char> = font
        .glyphs
        .values()
        .flat_map(|g| g.unicodes.iter().copied())
        .collect();
    let lacking: Vec<char> = block.chars().filter(|c| !has.contains(c)).collect();
    let (decomposable, undecomposable): (Vec<char>, Vec<char>) = lacking
        .iter()
        .partition(|c| crate::han_ids::structure(**c).is_some());
    let mut lines = crate::han_ids::lines_for(font, &decomposable);
    // A structure that names its own character (𠳮 as ⿱𠳮冋, a slip in the
    // data) cannot be composed. The character counts as whole, as a part to
    // draw.
    let mut undecomposable = undecomposable;
    lines.retain(|l| {
        let names_itself = leaves(&l.structure).contains(&l.ch);
        if names_itself && block.chars().any(|c| c == l.ch) {
            undecomposable.push(l.ch);
        }
        !names_itself
    });

    // For each line, the atomic parts that it needs and that the font lacks.
    // Parts come first. A line that uses a part composed in this run needs
    // everything that the part needs.
    let composed_here: HashSet<char> = lines.iter().map(|l| l.ch).collect();
    let mut waits: HashMap<char, BTreeSet<char>> = HashMap::new();
    let mut atoms: Vec<char> = Vec::new();
    for line in &lines {
        let mut on = BTreeSet::new();
        for leaf in leaves(&line.structure) {
            if composed_here.contains(&leaf) {
                on.extend(waits.get(&leaf).into_iter().flatten().copied());
            } else if glyph_for_char(font, leaf).is_none() {
                if !atoms.contains(&leaf) {
                    atoms.push(leaf);
                }
                on.insert(leaf);
            }
        }
        waits.insert(line.ch, on);
    }
    let serves = |atom: char| {
        lines
            .iter()
            .filter(|l| waits.get(&l.ch).is_some_and(|w| w.contains(&atom)))
            .count()
    };

    let mut working = font.clone();
    let mut prelude: Vec<Op> = Vec::new();
    let mut stand_ins = Vec::new();
    let mut to_draw = Vec::new();
    // A character of the block that the structures leave whole is also drawn
    // from an alternative, when the font draws one (氺 from 水).
    let mut whole_left = Vec::new();
    let mut candidates = atoms.clone();
    for c in &undecomposable {
        if !candidates.contains(c) {
            candidates.push(*c);
        }
    }
    for atom in candidates {
        let is_part = atoms.contains(&atom);
        let name = glyph_name_for(atom);
        let alternative = alternatives(atom).into_iter().find_map(|(c, kind)| {
            glyph_for_char(font, c)
                .filter(|g| drawn(g))
                .map(|g| (c, kind, g))
        });
        if let Some((from, kind, from_glyph)) = alternative {
            let ops = vec![
                Op::AddGlyph {
                    name: name.clone(),
                    unicodes: vec![atom],
                    advance: from_glyph.advance,
                },
                Op::SetComponents {
                    glyph: name.clone(),
                    components: vec![Component {
                        base: from_glyph.name.clone(),
                        transform: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
                    }],
                },
            ];
            stand_ins.push(StandIn {
                ch: atom,
                code_point: code_point(atom),
                glyph: name,
                from,
                from_glyph: from_glyph.name.clone(),
                kind,
                serves: serves(atom),
            });
            prelude.extend(ops);
            continue;
        }
        if undecomposable.contains(&atom) {
            whole_left.push(atom);
        }
        if !is_part {
            continue;
        }
        let examples: String = lines
            .iter()
            .filter(|l| waits.get(&l.ch).is_some_and(|w| w.contains(&atom)))
            .map(|l| l.ch)
            .take(10)
            .collect();
        if placeholders {
            let advance = em_width(font, None);
            prelude.push(Op::AddGlyph {
                name: name.clone(),
                unicodes: vec![atom],
                advance,
            });
            prelude.push(Op::RestoreGlyph {
                glyph: placeholder_cross(font, atom, &name),
            });
        }
        to_draw.push(PartToDraw {
            ch: atom,
            code_point: code_point(atom),
            glyph: name,
            serves: serves(atom),
            examples,
            added: placeholders,
        });
    }
    to_draw.sort_by(|a, b| b.serves.cmp(&a.serves).then(a.ch.cmp(&b.ch)));
    for op in &prelude {
        crate::ops::apply(&mut working, op)?;
    }
    let shown = format!("the missing characters of {}", block.shown());
    whole_left.sort_unstable();
    // A character that the built-in table neither decomposes nor marks as
    // drawn whole has no structure there. The reply lists it apart.
    let (no_structure, whole_left): (Vec<char>, Vec<char>) = whole_left
        .into_iter()
        .partition(|c| crate::han_ids::structure(*c).is_none() && !crate::han_ids::whole(*c));
    let composition = compose_font(&working, &shown, &lines, redraw)?;
    let mut ops = prelude;
    match composition.op.clone() {
        Some(Op::Batch { ops: inner, .. }) => ops.extend(inner),
        Some(op) => ops.push(op),
        None => {}
    }
    let composed = composition.count(crate::han_compose::ComposeStatus::Composed);
    let op = (!ops.is_empty()).then(|| Op::Batch {
        label: Some(format!(
            "compose {composed} missing characters of {}",
            block.shown()
        )),
        ops,
    });
    Ok(MissingComposition {
        block,
        asked: lacking.len(),
        undecomposable: whole_left,
        no_structure,
        stand_ins,
        to_draw,
        composition,
        op,
    })
}

/// The request from the apps' Compose Han sheet: `font compose --han <n>` or
/// `font compose --han --missing [--block] [--placeholders]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HanRequest {
    /// The first `n` ideographs that the font lacks, in the order of the list
    /// that the font is measured against. That is its saved frequency list, or
    /// the list for its writing system.
    Frequent(usize),
    /// Every character of the block that the font lacks.
    Missing { block: Block, placeholders: bool },
}

/// The result of the sheet's composition, for its status line.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HanComposed {
    pub composed: usize,
    /// Characters left out because a part is missing.
    pub waiting: usize,
    /// Parts drawn from a glyph that looks like them.
    pub stand_ins: usize,
    /// Parts that nothing looks like. They are left to draw (or added as
    /// crosses with placeholders).
    pub to_draw: usize,
    pub placeholders: bool,
    /// Characters the structures leave whole.
    pub whole: usize,
    /// Characters the built-in table has no structure for.
    pub no_structure: usize,
}

/// The change that the sheet writes, and its result. The change is worked
/// out on `font` exactly as the CLI works it out (`None`: nothing to
/// compose).
pub fn compose_requested(font: &Font, request: &HanRequest) -> Result<(Option<Op>, HanComposed)> {
    use crate::han_compose::ComposeStatus;
    match request {
        HanRequest::Frequent(n) => {
            let chars = crate::han_frequency::first_missing_han(font, *n);
            let lines = crate::han_ids::lines_for(font, &chars);
            let composition = compose_font(font, "built-in structures", &lines, false)?;
            let mut to_draw = BTreeSet::new();
            for row in &composition.characters {
                to_draw.extend(row.missing.iter().map(|m| m.ch));
            }
            let told = HanComposed {
                composed: composition.count(ComposeStatus::Composed),
                waiting: composition.count(ComposeStatus::MissingParts),
                to_draw: to_draw.len(),
                whole: composition.count(ComposeStatus::Atomic),
                no_structure: composition.count(ComposeStatus::NoStructure),
                ..HanComposed::default()
            };
            Ok((composition.op, told))
        }
        HanRequest::Missing {
            block,
            placeholders,
        } => {
            let missing = compose_missing(font, *block, *placeholders, false)?;
            let told = HanComposed {
                composed: missing.composition.count(ComposeStatus::Composed),
                waiting: missing.composition.count(ComposeStatus::MissingParts),
                stand_ins: missing.stand_ins.len(),
                to_draw: missing.to_draw.len(),
                placeholders: *placeholders,
                whole: missing.undecomposable.len(),
                no_structure: missing.no_structure.len(),
            };
            Ok((missing.op, told))
        }
    }
}

// Why not the CLI or the UI: moves up to the CLI: `font compose --han --missing --block`
// takes each spelling, and its reply shows the block that it read. compose_han_missing.rs
// passes a range, one code point and a bad range; the other spellings are not there yet.
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_spellings_of_a_range() {
        assert_eq!(Block::parse("U+4E00..U+9FFF").unwrap(), Block::UNIFIED);
        assert_eq!(Block::parse("4e00-9fff").unwrap(), Block::UNIFIED);
        let one = Block::parse("林").unwrap();
        assert_eq!((one.first, one.last), ('林', '林'));
        assert_eq!(Block::parse("U+6797").unwrap(), one);
        assert!(Block::parse("U+9FFF..U+4E00").is_err());
        assert!(Block::parse("han").is_err());
        assert_eq!(Block::UNIFIED.shown(), "U+4E00–U+9FFF");
    }
}
