//! Composing Han characters from their structure: `glyph compose <name>
//! --ids <sequence>` for one, `font compose --ids-file <path>` for a set,
//! and the follow step (`follow`), which lays a composed character out again
//! when a part, its pen or its em changes.
//!
//! A composed character is live. Its parts are components, each placed by
//! the transform that the layout gave it and drawn from its own skeleton
//! with the character's pen ([`crate::parts::part_drawn`]). The character
//! remembers its sequence (`Glyph::structure`). Composing it again from the
//! same sequence changes nothing. A hand edit (strokes, components, shapes,
//! outline) makes the drawing the person's. The structure is then forgotten,
//! and the character is left alone from then on, unless it is composed again
//! on purpose (`--redraw`).
//!
//! The structures come from those that the tool ships ([`crate::han_ids`]:
//! Henry Chan's, under the MIT License) or from a file of one line per
//! character (`U+6D77<TAB>海<TAB>⿰氵每`) wherever the person keeps one.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use kurbo::Rect;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::han_structure::{
    LAYOUT_ENGINE, MissingPart, PlacedPart, Stopped, Structure, code_point, em_width,
    glyph_for_char, lay_out, skeleton_bounds, skeleton_paths,
};
use crate::model::{Component, Font, Glyph, GlyphStatus, glyph_name_for, validate_glyph_name};
use crate::ops::{Op, Reply};
use crate::{Error, ErrorCode, Result};

/// What composing one character came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ComposeStatus {
    /// Laid out and placed (or it will be, when the op applies).
    Composed,
    /// Already composed from this structure, and its parts have not moved.
    Unchanged,
    /// The font lacks a part; `missing` names each and how to add it.
    MissingParts,
    /// Drawn by hand (strokes or parts the person placed, no structure):
    /// left alone, unless composed again on purpose (`--redraw`).
    DrawnByHand,
    /// The line's structure is the character itself: there is nothing to
    /// compose, it is drawn as one piece.
    Atomic,
    /// The built-in table has no structure for the character (隉 is not in
    /// Henry Chan's file, and 乱 has a part that Unicode cannot encode). It
    /// is drawn, or composed from a structure of the person's own.
    NoStructure,
    /// A part of the structure is drawn with the character itself (耂 cut
    /// from the font's 老): composing it would put it inside itself, so it
    /// keeps its drawing.
    PartOfItself,
}

/// One character composed, or not, and why: what `glyph compose` replies
/// and each row of `font compose`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Composed {
    pub glyph: String,
    #[serde(rename = "char", default, skip_serializing_if = "Option::is_none")]
    pub ch: Option<char>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code_point: Option<String>,
    /// The sequence that the character is composed from. It is the
    /// character itself when it is drawn whole (`atomic`), and empty when the
    /// built-in table has no structure for it (`no_structure`).
    pub structure: String,
    pub status: ComposeStatus,
    /// The glyph was not in the font and is added (with the code point) in
    /// the same change.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub added: bool,
    /// Fully enclosed (⿴): drawn six per cent smaller, as a box reads
    /// larger than an open character of the same face.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub boxy: bool,
    /// Every part placed: its slot, the glyph taken for it, and why.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<PlacedPart>,
    /// The parts the font lacks, each with the command that adds it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub missing: Vec<MissingPart>,
    /// What the layout has to say: a base squeezed for want of a form.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
    /// The next step, when the character was not composed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

/// What composing would do: the op to apply (none when nothing changes)
/// and the report of it.
#[derive(Debug, Clone, PartialEq)]
pub struct Composition {
    pub composed: Composed,
    pub op: Option<Op>,
}

/// Whether the glyph's drawing is the person's own: strokes, parts or
/// shapes placed by hand (or a template drawing accepted, as designed or
/// derived: the template's 实 reads better than one composed from 宀 and
/// 头), with no structure to compose from.
pub fn drawn_by_hand(glyph: &Glyph) -> bool {
    glyph.structure.is_none()
        && matches!(glyph.status, GlyphStatus::Designed | GlyphStatus::Derived)
        && (!glyph.strokes.is_empty() || !glyph.components.is_empty() || !glyph.shapes.is_empty())
}

/// The glyph that a character of the structure file lands in: the one that
/// carries its code point, else one named for it.
fn glyph_name_for_char(font: &Font, ch: char) -> String {
    glyph_for_char(font, ch)
        .map(|g| g.name.clone())
        .unwrap_or_else(|| glyph_name_for(ch))
}

/// The character that a glyph name stands for, where the name gives it
/// (`uni6D77`), else the glyph's own first code point.
fn char_of(font: &Font, name: &str) -> Option<char> {
    if let Some(g) = font.glyphs.get(name)
        && let Some(c) = g.unicodes.first()
    {
        return Some(*c);
    }
    name.strip_prefix("uni")
        .filter(|hex| hex.len() == 4 || hex.len() == 5)
        .and_then(|hex| u32::from_str_radix(hex, 16).ok())
        .and_then(char::from_u32)
}

/// The part of `structure` that is drawn with `name` itself, if there is one.
fn part_of_itself(font: &Font, name: &str, structure: &Structure) -> Option<char> {
    structure.parts().into_iter().find(|leaf| {
        glyph_for_char(font, *leaf).is_some_and(|part| contains(font, &part.name, name, 0))
    })
}

/// Whether placing `part` in `host` would put `host` inside itself.
fn contains(font: &Font, part: &str, host: &str, depth: usize) -> bool {
    if part == host {
        return true;
    }
    if depth > 32 {
        return false;
    }
    font.glyphs.get(part).is_some_and(|g| {
        g.components
            .iter()
            .any(|c| contains(font, &c.base, host, depth + 1))
    })
}

/// Compose `name` from `structure`: what the op will do, worked out on the
/// font as it is. A glyph not in the font is added, with the code point
/// that its name gives. A glyph drawn by hand is left alone unless `redraw`
/// is set.
pub fn compose_glyph(
    font: &Font,
    name: &str,
    structure: &str,
    redraw: bool,
) -> Result<Composition> {
    validate_glyph_name(name)?;
    // A Hangul syllable's structure is its jamo (한 for 한).
    if let Some(jamo) = crate::hangul::parse_structure(structure) {
        return crate::hangul::compose_glyph(font, name, &jamo, redraw);
    }
    let parsed = Structure::parse(structure)?;
    let ch = char_of(font, name);
    let existing = font.glyphs.get(name);
    let mut composed = Composed {
        glyph: name.to_owned(),
        ch,
        code_point: ch.map(code_point),
        structure: parsed.text.clone(),
        status: ComposeStatus::Composed,
        added: false,
        boxy: false,
        parts: Vec::new(),
        missing: Vec::new(),
        notes: Vec::new(),
        hint: None,
    };
    if let Some(g) = existing {
        if g.baked {
            return Err(Error::new(
                ErrorCode::Validation,
                format!("glyph `{name}` is baked; its outline is the truth"),
            )
            .with_hint(format!("Run `glyph unbake {name}` first, then compose it.")));
        }
        if drawn_by_hand(g) && !redraw {
            composed.status = ComposeStatus::DrawnByHand;
            composed.hint = Some(format!(
                "`{name}` is drawn by hand and was left alone; pass --redraw to compose it from \
                 {} instead (undo brings the drawing back).",
                parsed.text
            ));
            return Ok(Composition { composed, op: None });
        }
    }
    if let Some(leaf) = part_of_itself(font, name, &parsed) {
        return Err(Error::new(
            ErrorCode::Validation,
            format!(
                "`{name}` cannot be composed from {}: {leaf} ({}) is drawn with `{name}` \
                 itself",
                parsed.text,
                code_point(leaf)
            ),
        )
        .with_hint("Write the structure from parts the character is not one of."));
    }
    // A glyph not yet in the font is laid out on the em that it will get.
    let host = match existing {
        Some(g) => g.clone(),
        None => Glyph::new(name, ch.into_iter().collect(), em_width(font, None)),
    };
    let pen = font.pen_of(&host).width;
    let layout = match lay_out(font, Some(&host), pen, &parsed) {
        Ok(layout) => layout,
        Err(Stopped::Missing(missing)) => {
            composed.status = ComposeStatus::MissingParts;
            composed.hint = Some(format!(
                "`{name}` was not composed: the font lacks {}; add each (`missing` says how), \
                 then compose again.",
                missing
                    .iter()
                    .map(|m| format!("{} ({})", m.ch, m.code_point))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
            composed.missing = missing;
            return Ok(Composition { composed, op: None });
        }
        Err(Stopped::Error(e)) => return Err(e),
    };
    let components = layout.components();
    composed.boxy = layout.boxy;
    composed.notes = layout.notes();
    composed.parts = layout.parts;
    if let Some(g) = existing
        && g.structure.as_deref() == Some(parsed.text.as_str())
        && g.components == components
        && g.strokes.is_empty()
    {
        composed.status = ComposeStatus::Unchanged;
        // The parts stay where they are. A character that an older rule laid
        // out still takes the op, which records this rule's version on it.
        let op = (g.layout_engine != LAYOUT_ENGINE).then(|| Op::SetStructure {
            glyph: name.to_owned(),
            structure: Some(parsed.text.clone()),
        });
        return Ok(Composition { composed, op });
    }
    composed.added = existing.is_none();
    let set = Op::SetStructure {
        glyph: name.to_owned(),
        structure: Some(parsed.text.clone()),
    };
    let op = if existing.is_some() {
        set
    } else {
        Op::Batch {
            label: Some(format!("compose {name} from {}", parsed.text)),
            ops: vec![
                Op::AddGlyph {
                    name: name.to_owned(),
                    unicodes: ch.into_iter().collect(),
                    advance: host.advance,
                },
                set,
            ],
        }
    };
    Ok(Composition {
        composed,
        op: Some(op),
    })
}

/// The error that a composition stopped by missing parts stands for, for a
/// surface that cannot list the parts (the sheet).
pub fn missing_parts_error(composed: &Composed) -> Error {
    let mut e = Error::new(
        ErrorCode::Validation,
        format!(
            "the font lacks {}",
            composed
                .missing
                .iter()
                .map(|m| format!("{} ({})", m.ch, m.code_point))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    )
    .with_detail("structure", composed.structure.as_str());
    if let Some(hint) = &composed.hint {
        e = e.with_hint(hint.clone());
    }
    e
}

/// What a layout did to a character.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Laid {
    /// The character stood as the rule lays it out, and took only the rule's
    /// version. Nothing was drawn.
    VersionOnly,
    /// The parts were placed, and the character was drawn from them.
    Drawn,
}

/// What `Op::SetStructure` does once the op is validated: [`compose_into`],
/// except for a character that already stands as this rule lays it out. Such
/// a character takes only the rule's version. Drawn again, it would come out
/// the same, and so would every character built on it. A follow never takes
/// this path: a character whose part was drawn anew is drawn again from it,
/// even where its parts stay where they were.
pub(crate) fn set_structure(font: &mut Font, name: &str, structure: &str) -> Result<Laid> {
    lay_out_into(font, name, structure, true)
}

/// Lay `structure` out for `name` and place the parts, then draw the glyph.
/// The parts replace the glyph's own strokes and shapes, and a placeholder
/// counts as designed from here on.
pub(crate) fn compose_into(font: &mut Font, name: &str, structure: &str) -> Result<()> {
    lay_out_into(font, name, structure, false).map(|_| ())
}

/// [`compose_into`], or, with `keeps_standing`, [`set_structure`].
fn lay_out_into(
    font: &mut Font,
    name: &str,
    structure: &str,
    keeps_standing: bool,
) -> Result<Laid> {
    // A Hangul syllable's structure is its jamo, laid out by rule.
    if crate::hangul::parse_structure(structure).is_some() {
        return crate::hangul::compose_into(font, name, structure).map(|()| Laid::Drawn);
    }
    let parsed = Structure::parse(structure)?;
    let host = font.glyph(name)?.clone();
    if host.baked {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("glyph `{name}` is baked; its outline is the truth"),
        )
        .with_hint(format!("Run `glyph unbake {name}` first, then compose it.")));
    }
    if let Some(leaf) = part_of_itself(font, name, &parsed) {
        return Err(Error::new(
            ErrorCode::Validation,
            format!(
                "`{name}` cannot be composed from {}: {leaf} ({}) is drawn with `{name}` \
                 itself",
                parsed.text,
                code_point(leaf)
            ),
        )
        .with_hint("Write the structure from parts the character is not one of."));
    }
    let pen = font.pen_of(&host).width;
    let layout = match lay_out(font, Some(&host), pen, &parsed) {
        Ok(layout) => layout,
        Err(Stopped::Missing(missing)) => {
            return Err(Error::new(
                ErrorCode::Validation,
                format!(
                    "`{name}` cannot be composed from {}: the font lacks {}",
                    parsed.text,
                    missing
                        .iter()
                        .map(|m| format!("{} ({})", m.ch, m.code_point))
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            )
            .with_detail(
                "missing",
                serde_json::to_value(&missing).unwrap_or_default(),
            )
            .with_hint(missing.first().map(|m| m.hint.clone()).unwrap_or_default()));
        }
        Err(Stopped::Error(e)) => return Err(e),
    };
    let components = layout.components();
    if keeps_standing && stands_as_laid_out(&host, &parsed.text, &components) {
        font.glyph_mut(name)?.layout_engine = LAYOUT_ENGINE;
        return Ok(Laid::VersionOnly);
    }
    let g = font.glyph_mut(name)?;
    g.strokes.clear();
    g.shapes.clear();
    g.components = components;
    g.structure = Some(parsed.text);
    g.layout_engine = LAYOUT_ENGINE;
    if g.status == GlyphStatus::Placeholder {
        g.status = GlyphStatus::Designed;
    }
    crate::ops::reexpand(font, name).map(|()| Laid::Drawn)
}

/// Whether `glyph` already stands as a layout of `structure` into
/// `components` leaves it, but for the layout version: the same structure,
/// the same parts in the same places, no strokes or shapes of its own, and
/// no longer a placeholder. Its drawing is then the one that a layout would
/// draw.
fn stands_as_laid_out(glyph: &Glyph, structure: &str, components: &[Component]) -> bool {
    glyph.structure.as_deref() == Some(structure)
        && glyph.components == components
        && glyph.strokes.is_empty()
        && glyph.shapes.is_empty()
        && glyph.status != GlyphStatus::Placeholder
}

/// Whether `laid`, a layout that [`predicted`] made, leaves `glyph` standing
/// as it stands, but for the layout version. Such a layout draws nothing.
pub(crate) fn laid_as_it_stands(glyph: &Glyph, laid: &Glyph) -> bool {
    laid.structure
        .as_deref()
        .is_some_and(|s| stands_as_laid_out(glyph, s, &laid.components))
}

/// The glyph that `compose_into` would leave for `host` composed from
/// `structure`, without drawing it. A run of compositions draws these in
/// advance, side by side, so that each composition in turn finds its
/// outline remembered (see `crate::ops::reexpand_all`). `None` where the
/// structure is a Hangul syllable's, or cannot be laid out in the font as
/// it stands. The composition itself then reports why.
pub(crate) fn predicted(font: &Font, host: Glyph, structure: &str) -> Option<Glyph> {
    if crate::hangul::parse_structure(structure).is_some() || host.baked {
        return None;
    }
    let parsed = Structure::parse(structure).ok()?;
    let pen = font.pen_of(&host).width;
    let layout = lay_out(font, Some(&host), pen, &parsed).ok()?;
    let mut g = host;
    g.strokes.clear();
    g.shapes.clear();
    g.components = layout.components();
    g.structure = Some(parsed.text);
    g.layout_engine = LAYOUT_ENGINE;
    if g.status == GlyphStatus::Placeholder {
        g.status = GlyphStatus::Designed;
    }
    Some(g)
}

/// One line of a structure file: the character and its sequence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StructureLine {
    pub ch: char,
    /// The sequence. It is the character itself for a character drawn
    /// whole. It is empty when the built-in table has no structure for the
    /// character (a file never gives an empty one).
    pub structure: String,
    /// The line's number in the file, from 1.
    pub line: usize,
}

fn bad_line(path: &str, line: usize, message: String, hint: &str) -> Error {
    Error::new(
        ErrorCode::Validation,
        format!("{path}, line {line}: {message}"),
    )
    .with_detail("file", path)
    .with_detail("line", line)
    .with_hint(hint)
}

const LINE_FORM: &str = "Each line is the code point, the character and its structure, tab \
                         separated: `U+6D77<TAB>海<TAB>⿰氵每`. Blank lines and lines starting \
                         with # or ; are skipped.";

/// Read a structure file: one character per line as `U+6D77<TAB>海<TAB>⿰氵每`
/// (the character column may be left out, and a sequence may carry a
/// source tag in brackets, which is dropped). Blank lines and comments
/// (`#`, `;`) are skipped.
pub fn parse_structure_file(path: &str, text: &str) -> Result<Vec<StructureLine>> {
    let mut lines = Vec::new();
    for (i, raw) in text.lines().enumerate() {
        let number = i + 1;
        let line = raw.trim_end();
        let trimmed = line.trim_start_matches('\u{feff}').trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with(';') {
            continue;
        }
        let fields: Vec<&str> = if trimmed.contains('\t') {
            trimmed.split('\t').map(str::trim).collect()
        } else {
            trimmed.split_whitespace().collect()
        };
        let first = fields[0];
        let ch = match first
            .strip_prefix("U+")
            .or_else(|| first.strip_prefix("u+"))
        {
            Some(hex) => u32::from_str_radix(hex, 16)
                .ok()
                .and_then(char::from_u32)
                .ok_or_else(|| {
                    bad_line(
                        path,
                        number,
                        format!("`{first}` is not a code point"),
                        LINE_FORM,
                    )
                })?,
            None => {
                let mut chars = first.chars();
                match (chars.next(), chars.next()) {
                    (Some(c), None) => c,
                    _ => {
                        return Err(bad_line(
                            path,
                            number,
                            format!("`{first}` is neither a code point nor a character"),
                            LINE_FORM,
                        ));
                    }
                }
            }
        };
        // The structure is the first field after the code point that is
        // not the character itself; a tag like `[GTJ]` after it is dropped.
        let structure = fields[1..]
            .iter()
            .map(|f| f.split('[').next().unwrap_or_default().trim())
            .find(|f| !f.is_empty() && *f != ch.to_string())
            .map(str::to_owned);
        let Some(structure) = structure else {
            // `U+4E00<TAB>一` and `U+4E00<TAB>一<TAB>一`: the character is
            // its own structure.
            lines.push(StructureLine {
                ch,
                structure: ch.to_string(),
                line: number,
            });
            continue;
        };
        lines.push(StructureLine {
            ch,
            structure,
            line: number,
        });
    }
    if lines.is_empty() {
        return Err(
            Error::new(ErrorCode::Validation, format!("{path} names no character"))
                .with_detail("file", path)
                .with_hint(LINE_FORM),
        );
    }
    Ok(lines)
}

/// Read the structure file at `path`. For a missing file, the error names
/// what the tool ships instead (`font compose --han`).
pub fn read_structure_file(path: &Path) -> Result<Vec<StructureLine>> {
    let shown = path.display().to_string();
    let text = std::fs::read_to_string(path).map_err(|e| {
        Error::new(
            ErrorCode::NotFound,
            format!("cannot read the structure file {shown}: {e}"),
        )
        .with_detail("file", shown.as_str())
        .with_hint(
            "`font compose --han <characters or a number>` composes from the structures \
             loveletter ships (Henry Chan's, MIT). For your own, write one line per character, \
             `U+6D77<TAB>海<TAB>⿰氵每`, and pass its path with --ids-file.",
        )
    })?;
    parse_structure_file(&shown, &text)
}

/// What `font compose` would do: one batch for every character it composes
/// (one undo step) and a row for each line of the file.
#[derive(Debug, Clone, PartialEq)]
pub struct FontComposition {
    pub op: Option<Op>,
    pub characters: Vec<Composed>,
}

impl FontComposition {
    /// How many rows have `status`.
    pub fn count(&self, status: ComposeStatus) -> usize {
        self.characters
            .iter()
            .filter(|c| c.status == status)
            .count()
    }
}

/// Compose every character of `lines` on `font`. The ones already in the
/// font are composed again, and the others are added. A line whose
/// structure is the character itself is atomic and left alone, and so is a
/// line with no structure, which says so. A malformed
/// structure stops the run with the line's number. Characters are composed
/// in the given order, each on the font as the earlier ones leave it. So a
/// part composed earlier in the file serves the characters after it.
pub fn compose_font(
    font: &Font,
    path: &str,
    lines: &[StructureLine],
    redraw: bool,
) -> Result<FontComposition> {
    let mut working = font.clone();
    let mut ops = Vec::new();
    let mut characters = Vec::with_capacity(lines.len());
    let mut seen = BTreeSet::new();
    // The plan runs on the working copy. One index of who is drawn on whom
    // serves the whole run. The follows are deferred and never run, because
    // the copy is thrown away, and nothing is drawn (see `ops::planning`).
    // Each line still sees the characters before it composed, which is what
    // the copy is for.
    let mut following = crate::dependents::Following::default();
    following.deferred_han = Some(Default::default());
    following.deferred_users = Some(Default::default());
    for line in lines {
        if !seen.insert(line.ch) {
            return Err(Error::new(
                ErrorCode::Validation,
                format!(
                    "{path}, line {}: {} ({}) is listed twice",
                    line.line,
                    line.ch,
                    code_point(line.ch)
                ),
            )
            .with_detail("file", path)
            .with_detail("line", line.line)
            .with_hint("Keep one line per character."));
        }
        let name = glyph_name_for_char(&working, line.ch);
        if line.structure.is_empty() {
            characters.push(Composed {
                glyph: name.clone(),
                ch: Some(line.ch),
                code_point: Some(code_point(line.ch)),
                structure: String::new(),
                status: ComposeStatus::NoStructure,
                added: false,
                boxy: false,
                parts: Vec::new(),
                missing: Vec::new(),
                notes: Vec::new(),
                hint: Some(format!(
                    "The built-in table has no structure for {} ({}). Compose it from a \
                     structure of your own (`glyph compose {name} --ids <sequence>`), or draw it.",
                    line.ch,
                    code_point(line.ch)
                )),
            });
            continue;
        }
        let mut atomic = line.structure.chars().count() == 1;
        if !atomic && let Err(e) = Structure::parse(&line.structure) {
            // A sequence of one part is the character drawn as one piece.
            let Ok(parts) = Structure::parse(&format!("⿰{}{}", line.structure, line.structure))
            else {
                return Err(Error::new(
                    ErrorCode::Validation,
                    format!("{path}, line {}: {}", line.line, e.message),
                )
                .with_detail("file", path)
                .with_detail("line", line.line)
                .with_detail("structure", line.structure.as_str())
                .with_hint(e.hint.clone().unwrap_or_else(|| LINE_FORM.to_owned())));
            };
            atomic = parts.parts().len() == 2;
        }
        if atomic {
            characters.push(Composed {
                glyph: name.clone(),
                ch: Some(line.ch),
                code_point: Some(code_point(line.ch)),
                structure: line.structure.clone(),
                status: ComposeStatus::Atomic,
                added: false,
                boxy: false,
                parts: Vec::new(),
                missing: Vec::new(),
                notes: Vec::new(),
                hint: Some(format!(
                    "{} is its own structure: draw it as one piece (`glyph set-skeleton {name}`).",
                    line.ch
                )),
            });
            continue;
        }
        // A part drawn with the character itself would hold the character
        // inside itself. Only such a line is left as it is, not the whole run.
        if let Ok(parsed) = Structure::parse(&line.structure)
            && let Some(leaf) = part_of_itself(&working, &name, &parsed)
        {
            characters.push(Composed {
                glyph: name.clone(),
                ch: Some(line.ch),
                code_point: Some(code_point(line.ch)),
                structure: parsed.text.clone(),
                status: ComposeStatus::PartOfItself,
                added: false,
                boxy: false,
                parts: Vec::new(),
                missing: Vec::new(),
                notes: Vec::new(),
                hint: Some(format!(
                    "{leaf} ({}) is drawn with `{name}` itself, so {} keeps its drawing; draw \
                     {leaf} on its own to compose {} from it.",
                    code_point(leaf),
                    line.ch,
                    line.ch
                )),
            });
            continue;
        }
        let composition = compose_glyph(&working, &name, &line.structure, redraw).map_err(|e| {
            Error::new(
                ErrorCode::Validation,
                format!("{path}, line {}: {}", line.line, e.message),
            )
            .with_detail("file", path)
            .with_detail("line", line.line)
            .with_hint(e.hint.unwrap_or_else(|| LINE_FORM.to_owned()))
        })?;
        if let Some(op) = composition.op {
            // Later lines see this character composed.
            crate::ops::planning(|| crate::ops::apply_in(&mut working, &op, &mut following))?;
            ops.push(op);
        }
        characters.push(composition.composed);
    }
    let op = (!ops.is_empty()).then(|| Op::Batch {
        label: Some(format!("compose {} characters from structure", ops.len())),
        ops,
    });
    Ok(FontComposition { op, characters })
}

/// Whether an older layout rule than this tool's laid out `glyph`, a
/// composed Han character (see [`LAYOUT_ENGINE`]). A character composed
/// before versions were kept counts as laid out by an older rule. A Hangul
/// syllable has a layout of its own and never counts, nor does a baked glyph,
/// whose outline is the truth.
pub fn laid_out_by_older_rule(glyph: &Glyph) -> bool {
    glyph.layout_engine != LAYOUT_ENGINE
        && !glyph.baked
        && glyph
            .structure
            .as_deref()
            .is_some_and(|s| crate::hangul::parse_structure(s).is_none())
}

/// How many characters `glyph compose` names in `sample`.
const SAMPLE: usize = 20;

/// A character composed again: its name, character and structure.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct ComposedAgainRow {
    pub glyph: String,
    #[serde(rename = "char", skip_serializing_if = "Option::is_none")]
    pub ch: Option<char>,
    pub structure: String,
}

/// A chosen character that was not laid out again, with why and the next step.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct LeftAsItWas {
    pub glyph: String,
    #[serde(rename = "char", skip_serializing_if = "Option::is_none")]
    pub ch: Option<char>,
    pub structure: String,
    /// Why it was left: what the font lacks, or what stopped the layout.
    pub reason: String,
    /// What to do about it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

/// What `glyph compose` without `--ids` does: every chosen character laid
/// out again from the structure that it keeps, as one undo step.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct ComposedAgain {
    /// How many composed characters the choice took: the ones named, or every
    /// composed character, kept to the stale ones (`--stale`) and to those
    /// whose structure uses an operator given (`--operator`).
    pub chosen: usize,
    /// Laid out again, with parts that move.
    pub composed: usize,
    /// Already laid out as this rule lays them out.
    pub unchanged: usize,
    /// Of the unchanged ones, those that an older rule laid out. The change
    /// records this rule's version on them, and their parts stay put.
    pub version_updated: usize,
    /// The layout rule's version that the characters are laid out by now.
    pub layout_engine: u32,
    /// The first characters composed, at most twenty.
    pub sample: Vec<ComposedAgainRow>,
    /// Every chosen character that was left as it was, with why.
    pub left: Vec<LeftAsItWas>,
    /// The batch that lays them out, one undo step; `None` when nothing
    /// changes.
    #[serde(skip)]
    #[schemars(skip)]
    pub op: Option<Op>,
}

/// Read `--operator`: operator symbols (`⿱⿳`) or their names
/// (`above_to_below,above_to_middle_and_below`), in any mix.
pub fn parse_operators(text: &str) -> Result<Vec<char>> {
    let mut out = Vec::new();
    for piece in text.split([',', ' ']).filter(|p| !p.is_empty()) {
        if let Ok(op) = serde_json::from_value::<crate::han_structure::Operator>(
            serde_json::Value::String(piece.to_owned()),
        ) {
            out.push(op.symbol());
            continue;
        }
        for c in piece.chars() {
            if crate::han_structure::Operator::from_char(c).is_none() {
                return Err(Error::new(
                    ErrorCode::Usage,
                    format!("`{c}` in `{text}` is not a structure operator"),
                )
                .with_detail("operator", text)
                .with_hint(
                    "Give operators as symbols (`--operator ⿱⿳`) or as names \
                     (`--operator above_to_below,above_to_middle_and_below`); `schema` lists \
                     the names under `operator`.",
                ));
            }
            out.push(c);
        }
    }
    Ok(out)
}

/// Lay out again, from the structure that each keeps, the composed characters
/// that the choice takes: those in `names`, or every composed character when
/// `names` is empty. `stale` keeps only those laid out by an older rule
/// ([`laid_out_by_older_rule`]). `operators` keeps only those whose structure
/// uses one of the operators at any depth. A glyph drawn by hand keeps no
/// structure, so it is never chosen. A named glyph that keeps none is
/// refused. The layouts are worked out side by side on the font as it is.
/// The op composes the characters whose parts move, and records this rule's
/// version on the stale ones whose parts stay. A character placed in another
/// one is composed before it within the change, and the later one is laid out
/// again from it there.
pub fn compose_again(
    font: &Font,
    names: &[String],
    stale: bool,
    operators: &[char],
) -> Result<ComposedAgain> {
    compose_again_until(font, names, stale, operators, &|| false, &|_, _| {})?
        .ok_or_else(|| Error::new(ErrorCode::Internal, "the layout stopped without a result"))
}

/// [`compose_again`] for an app's background task. The characters are laid
/// out a batch at a time, side by side within each batch. After each batch,
/// `told` receives how many are laid out of how many, and `called_off` may
/// stop the work: then the result is `None`, and nothing was changed.
pub fn compose_again_until(
    font: &Font,
    names: &[String],
    stale: bool,
    operators: &[char],
    called_off: &dyn Fn() -> bool,
    told: &dyn Fn(usize, usize),
) -> Result<Option<ComposedAgain>> {
    use rayon::prelude::*;
    let mut candidates: Vec<(&Glyph, &str)> = Vec::new();
    if names.is_empty() {
        for g in font.glyphs.values() {
            if let Some(s) = g.structure.as_deref()
                && !g.baked
            {
                candidates.push((g, s));
            }
        }
    } else {
        for name in names {
            let g = font.glyph(name)?;
            let Some(s) = g.structure.as_deref() else {
                return Err(Error::new(
                    ErrorCode::Validation,
                    format!("`{name}` keeps no structure to compose it from again"),
                )
                .with_detail("glyph", name.as_str())
                .with_hint(format!(
                    "It is drawn by hand or was never composed. Give it a structure with \
                     `glyph compose {name} --ids <sequence>` (add --redraw to replace a drawing); \
                     `glyph show {name}` shows how it is drawn now."
                )));
            };
            candidates.push((g, s));
        }
    }
    candidates.retain(|(g, s)| {
        (!stale || laid_out_by_older_rule(g))
            && (operators.is_empty() || s.chars().any(|c| operators.contains(&c)))
    });
    // A batch is large enough to keep every core busy, and small enough
    // that the progress moves about fifty times in a large run.
    let total = candidates.len();
    let batch = (total / 50).max(256);
    told(0, total);
    let worked = crate::timing::timed("compose again: lay out", || {
        let mut worked: Vec<Result<Composition>> = Vec::with_capacity(total);
        for part in candidates.chunks(batch) {
            if called_off() {
                return None;
            }
            worked.par_extend(
                part.par_iter()
                    .map(|(g, s)| compose_glyph(font, &g.name, s, false)),
            );
            told(worked.len(), total);
        }
        Some(worked)
    });
    let Some(worked) = worked else {
        return Ok(None);
    };
    let mut out = ComposedAgain {
        chosen: candidates.len(),
        composed: 0,
        unchanged: 0,
        version_updated: 0,
        layout_engine: LAYOUT_ENGINE,
        sample: Vec::new(),
        left: Vec::new(),
        op: None,
    };
    let mut ops = Vec::new();
    for ((g, structure), result) in candidates.iter().zip(worked) {
        let ch = g.unicodes.first().copied();
        let composition = match result {
            Ok(c) => c,
            Err(e) => {
                out.left.push(LeftAsItWas {
                    glyph: g.name.clone(),
                    ch,
                    structure: (*structure).to_owned(),
                    reason: e.message,
                    hint: e.hint,
                });
                continue;
            }
        };
        match composition.composed.status {
            ComposeStatus::Composed => {
                out.composed += 1;
                if out.sample.len() < SAMPLE {
                    out.sample.push(ComposedAgainRow {
                        glyph: g.name.clone(),
                        ch,
                        structure: (*structure).to_owned(),
                    });
                }
            }
            ComposeStatus::Unchanged => {
                out.unchanged += 1;
                if composition.op.is_some() {
                    out.version_updated += 1;
                }
            }
            _ => {
                let row = composition.composed;
                out.left.push(LeftAsItWas {
                    glyph: g.name.clone(),
                    ch,
                    structure: row.structure,
                    reason: match row.status {
                        ComposeStatus::MissingParts => format!(
                            "the font lacks {}",
                            row.missing
                                .iter()
                                .map(|m| format!("{} ({})", m.ch, m.code_point))
                                .collect::<Vec<_>>()
                                .join(", ")
                        ),
                        status => serde_json::to_value(status)
                            .ok()
                            .and_then(|v| v.as_str().map(|s| s.replace('_', " ")))
                            .unwrap_or_default(),
                    },
                    hint: row.hint,
                });
            }
        }
        ops.extend(composition.op);
    }
    // A character placed in another chosen one comes first, so the later one
    // is laid out from its new drawing once, not twice.
    let placed_in_others: BTreeSet<&str> = candidates
        .iter()
        .flat_map(|(g, _)| g.components.iter().map(|c| c.base.as_str()))
        .collect();
    ops.sort_by_key(|op| match op {
        Op::SetStructure { glyph, .. } => !placed_in_others.contains(glyph.as_str()),
        _ => true,
    });
    out.op = (!ops.is_empty()).then(|| Op::Batch {
        label: Some(format!(
            "compose {} characters again from their structures",
            ops.len()
        )),
        ops,
    });
    Ok(Some(out))
}

/// The composed character that an op edits by hand, as it is before the edit,
/// so [`follow`] can forget its structure and undo can bring it back.
pub(crate) fn hand_edited(font: &Font, op: &Op) -> Option<Glyph> {
    let name = edited_by_hand(op)?;
    font.glyphs
        .get(name)
        .filter(|g| g.structure.is_some())
        .cloned()
}

/// The glyph that an op draws by hand (its strokes, parts, shapes or
/// outline), if it draws one. A pen, a pen scale, an advance or a
/// sidebearing is not a drawing. A composed character follows those
/// changes by being composed again.
fn edited_by_hand(op: &Op) -> Option<&String> {
    match op {
        Op::SetStrokes { glyph, .. }
        | Op::TransformGlyph { glyph, .. }
        | Op::SetSegmentCurve { glyph, .. }
        | Op::SetComponents { glyph, .. }
        | Op::SetShapes { glyph, .. }
        | Op::SetLigature { glyph, .. }
        | Op::Bake { glyph }
        | Op::Unbake { glyph }
        | Op::ExtractStrokes { glyph }
        | Op::SetOutline { glyph, .. } => Some(glyph),
        _ => None,
    }
}

/// Whether every composed character must be laid out again after `op`:
/// the pen, the em or the cell changed under all of them.
fn moves_every_face(op: &Op) -> bool {
    matches!(
        op,
        Op::SetStyle { .. }
            | Op::SetScriptStyle { .. }
            | Op::SetMetrics { .. }
            | Op::SetMonospace { .. }
    )
}

/// The glyph whose em or pen an op changes, so that its own composition
/// moves.
fn moves_own_face(op: &Op) -> Option<&String> {
    match op {
        Op::SetGlyphPen { glyph, .. }
        | Op::SetPenScale { glyph, .. }
        | Op::SetAdvance { glyph, .. }
        | Op::SetSidebearings { glyph, .. } => Some(glyph),
        _ => None,
    }
}

/// After `op`, a composed character whose part, pen or em changed is laid
/// out again from its structure, as part of the same change. The changes
/// join the reply, and the inverse puts each one back. A hand edit to a
/// composed character forgets its structure. `ops::apply` calls this after
/// every op.
pub(crate) fn follow(
    font: &mut Font,
    op: &Op,
    before: Option<Glyph>,
    reply: Reply,
    inverse: Op,
    following: &mut crate::dependents::Following,
) -> Result<(Reply, Op)> {
    // The ops of a batch were each followed as they applied.
    if matches!(op, Op::Batch { .. }) {
        return Ok((reply, inverse));
    }
    let mut inverse = inverse;
    if let Some(before) = before
        && let Some(g) = font.glyphs.get_mut(&before.name)
    {
        g.structure = None;
        g.layout_engine = 0;
        inverse = Op::RestoreGlyph { glyph: before };
    }
    let changed: Vec<String> = match &reply {
        Reply::Changed { glyphs } => glyphs.clone(),
        Reply::Glyph { glyph } => vec![glyph.name.clone()],
    };
    // A new or changed position form is a new candidate for every slot that
    // its base stands in.
    let form_of: Option<String> = match op {
        Op::SetPositionForm { glyph, form } => Some(
            form.as_ref()
                .map(|f| f.of.clone())
                .or_else(|| font.glyphs.get(glyph).map(|g| g.name.clone()))
                .unwrap_or_default(),
        ),
        _ => None,
    };
    let everything = moves_every_face(op);
    let own = moves_own_face(op).cloned();
    // The op's own glyph was just laid out, or drawn by hand.
    let just_laid_out = match op {
        Op::SetStructure { glyph, .. } => Some(glyph.clone()),
        _ => None,
    };
    // The changed glyphs as they were, by their skeleton bounds: a glyph
    // that places one of them squeezed keeps that box (see `refit_placed`).
    let mut before_bounds: BTreeMap<String, Rect> = BTreeMap::new();
    let mut note = |g: &Glyph| {
        if let Ok(paths) = skeleton_paths(font, g)
            && let Some(bounds) = skeleton_bounds(&paths)
        {
            before_bounds.insert(g.name.clone(), bounds);
        }
    };
    match &inverse {
        Op::RestoreGlyph { glyph } => note(glyph),
        Op::Batch { ops, .. } => {
            for step in ops {
                if let Op::RestoreGlyph { glyph } = step {
                    note(glyph);
                }
            }
        }
        _ => {}
    }
    // In a run of ops applied one after another, the characters are laid
    // out once at the run's end, from the parts as they all stand then.
    if let Some(deferred) = &mut following.deferred_han {
        // An undo puts this glyph back as recorded, and leaves it so.
        if following.puts_back
            && let Op::RestoreGlyph { glyph } = op
        {
            deferred.put_back.insert(glyph.name.clone());
        }
        deferred.moved.extend(changed);
        deferred.own.extend(own);
        deferred.everything |= everything;
        deferred.forms_of.extend(form_of);
        // The bounds before the run's first change to the glyph.
        for (name, bounds) in before_bounds {
            deferred.before_bounds.entry(name).or_insert(bounds);
        }
        return Ok((reply, inverse));
    }
    let own: BTreeSet<String> = own.into_iter().collect();
    let restores = lay_out_moved(
        font,
        changed.into_iter().collect(),
        own.clone(),
        everything,
        &form_of.into_iter().collect(),
        &just_laid_out.into_iter().collect(),
        &before_bounds,
        following,
    );
    let restores = put_back_by_the_op(restores, &own);
    if restores.is_empty() {
        return Ok((reply, inverse));
    }
    let reply = match reply {
        Reply::Changed { mut glyphs } => {
            for r in &restores {
                if let Op::RestoreGlyph { glyph } = r
                    && !glyphs.contains(&glyph.name)
                {
                    glyphs.push(glyph.name.clone());
                }
            }
            Reply::Changed { glyphs }
        }
        glyph => glyph,
    };
    let mut ops = vec![inverse];
    ops.extend(restores);
    Ok((reply, Op::Batch { label: None, ops }))
}

/// The glyphs that a composed Han character is drawn from through its
/// structure alone: those that its structure names, at any depth, and that
/// it places neither whole nor as a form. Layout engine 2 draws a squeezed
/// part made of parts as those parts: 啊 (⿰口阿) places the 阝 and the 可
/// of 阿, not 阿, so 阿 is among these for 啊. A change to such a glyph
/// moves the character, as a change to a part that it places does. Empty
/// for a glyph without a Han structure.
pub(crate) fn drawn_apart_parts(font: &Font, glyph: &Glyph) -> Vec<String> {
    let Some(text) = glyph.structure.as_deref() else {
        return Vec::new();
    };
    if crate::hangul::parse_structure(text).is_some() {
        return Vec::new();
    }
    let Ok(structure) = Structure::parse(text) else {
        return Vec::new();
    };
    let mut out: Vec<String> = Vec::new();
    for leaf in structure.parts() {
        let Some(part) = glyph_for_char(font, leaf) else {
            continue;
        };
        if part.name == glyph.name
            || out.contains(&part.name)
            || glyph
                .components
                .iter()
                .any(|c| is_or_is_form_of(font, &c.base, part))
        {
            continue;
        }
        out.push(part.name.clone());
    }
    out
}

/// Whether the glyph named `placed` is `part` or a form of it: one named
/// for a slot (`uni53E3.left`), one that states itself a form of it (`glyph
/// position-form`), or the form that Unicode encodes (氵 for 水).
fn is_or_is_form_of(font: &Font, placed: &str, part: &Glyph) -> bool {
    if placed == part.name
        || placed
            .strip_prefix(part.name.as_str())
            .is_some_and(|rest| rest.starts_with('.'))
    {
        return true;
    }
    let Some(g) = font.glyphs.get(placed) else {
        return false;
    };
    g.position_form.as_ref().is_some_and(|f| f.of == part.name)
        || g.unicodes.iter().any(|c| {
            crate::han_structure::built_in_form(*c)
                .is_some_and(|(of, _)| part.unicodes.contains(&of))
        })
}

/// The characters of `stale` that wait for a later round: each places, or
/// is drawn apart from (see [`drawn_apart_parts`]), another character that
/// this round lays out. Laid out beside that part, it would read the part
/// as it stood before the round, and the next round would not lay it out
/// again. Where every character waits on another (a cycle), none waits.
fn waiting_for_parts(font: &Font, stale: &[String]) -> BTreeSet<String> {
    let laid_now: BTreeSet<&str> = stale.iter().map(String::as_str).collect();
    let waiting: BTreeSet<String> = stale
        .iter()
        .filter(|name| {
            let Some(g) = font.glyphs.get(name.as_str()) else {
                return false;
            };
            let other = |part: &str| part != g.name && laid_now.contains(part);
            g.components.iter().any(|c| other(&c.base))
                || drawn_apart_parts(font, g).iter().any(|p| other(p))
        })
        .cloned()
        .collect();
    if waiting.len() == stale.len() {
        BTreeSet::new()
    } else {
        waiting
    }
}

/// A glyph without a structure of its own places a part by a transform
/// that was worked out from the part's drawing at the time (a template's
/// composition, a part placed by hand with `glyph set-components`). When
/// the part is drawn again, the transform is set so that the part's new
/// skeleton bounds land where the old bounds landed (`before_bounds` holds
/// the old bounds, by part): the part keeps its box, and the glyph stays
/// where it was. A part placed whole (a look-alike, 攴 from 攵) follows
/// the part's drawing as it is. Returns the glyph as it was when a
/// transform moved, for the inverse.
fn refit_placed(
    font: &mut Font,
    user: &str,
    before_bounds: &BTreeMap<String, Rect>,
) -> Result<Option<Glyph>> {
    let Some(prev) = font.glyphs.get(user).cloned() else {
        return Ok(None);
    };
    let mut components = prev.components.clone();
    let mut moved = false;
    for c in &mut components {
        let Some(old) = before_bounds.get(&c.base) else {
            continue;
        };
        let [sx, skew_y, skew_x, sy, tx, ty] = c.transform;
        if (sx - 1.0).abs() < 1e-6 && (sy - 1.0).abs() < 1e-6 {
            continue;
        }
        let Some(base) = font.glyphs.get(&c.base) else {
            continue;
        };
        let Some(new) = skeleton_bounds(&skeleton_paths(font, base)?) else {
            continue;
        };
        let too_small = |r: &Rect| r.width() < 1.0 || r.height() < 1.0;
        if too_small(old) || too_small(&new) {
            continue;
        }
        let same = |a: f64, b: f64| (a - b).abs() < 1e-6;
        if same(old.x0, new.x0)
            && same(old.x1, new.x1)
            && same(old.y0, new.y0)
            && same(old.y1, new.y1)
        {
            continue;
        }
        let sx2 = sx * old.width() / new.width();
        let sy2 = sy * old.height() / new.height();
        let tx2 = old.x0 * sx + tx - new.x0 * sx2;
        let ty2 = old.y0 * sy + ty - new.y0 * sy2;
        c.transform = [sx2, skew_y, skew_x, sy2, tx2, ty2];
        moved = true;
    }
    if !moved {
        return Ok(None);
    }
    let mut refit = prev.clone();
    refit.components = components;
    font.insert_glyph(refit);
    crate::ops::reexpand(font, user)?;
    Ok(Some(prev))
}

/// Lay out the composed characters that move with `moved` (the glyphs that
/// a change moved) and `own` (the glyphs whose em or pen it changed).
/// Repeat round by round until nothing moves, and return each character as
/// it was, for the inverse. `everything` reads every character (a new style
/// or metrics). `forms_of` holds the bases that new position forms were
/// made for. Every character whose structure uses one of them is read.
/// `left_alone` holds the glyphs that the change set itself, which are not
/// laid out or drawn again: the op's own composition, and the glyphs that an
/// undo put back as recorded. Each round's characters are drawn side by side
/// first (see `predicted` and `crate::ops::reexpand_all`), then laid out in
/// order from that memory.
#[allow(clippy::too_many_arguments)]
fn lay_out_moved(
    font: &mut Font,
    moved: BTreeSet<String>,
    own: BTreeSet<String>,
    everything: bool,
    forms_of: &BTreeSet<String>,
    left_alone: &BTreeSet<String>,
    before_bounds: &BTreeMap<String, Rect>,
    following: &mut crate::dependents::Following,
) -> Vec<Op> {
    use rayon::prelude::*;
    let mut moved = moved;
    let mut restores: Vec<Op> = Vec::new();
    let mut relaid: BTreeSet<String> = BTreeSet::new();
    // A part built from a changed glyph, without a structure of its own (a
    // final ㄴ that is the initial ㄴ placed whole, a cluster ㄳ), moved too.
    // Each round reads only the glyphs that refer to what the last round
    // moved, so a glyph built on an earlier glyph moved with it.
    let mut newest: Vec<String> = moved.iter().cloned().collect();
    for _ in 0..4 {
        let carried: Vec<String> = following
            .users_of(font, newest.iter().map(String::as_str))
            .into_iter()
            .filter(|n| {
                font.glyphs.get(n).is_some_and(|g| {
                    g.structure.is_none()
                        && !moved.contains(&g.name)
                        && !left_alone.contains(&g.name)
                        && g.components.iter().any(|c| moved.contains(&c.base))
                })
            })
            .collect();
        if carried.is_empty() {
            break;
        }
        moved.extend(carried.iter().cloned());
        // A part placed squeezed keeps the box that it filled (see
        // `refit_placed`), so the glyph that places it stays where it was.
        // An undo fits no box. A glyph that the change fitted comes back from
        // the change's record. A glyph that the change did not fit keeps its
        // transform, as the change left it: a layout run lays a part out
        // again without fitting the glyphs that place it, so fitting them on
        // undo moved them away from their files.
        if !following.puts_back {
            for name in &carried {
                if let Ok(Some(prev)) = refit_placed(font, name, before_bounds) {
                    restores.push(Op::RestoreGlyph { glyph: prev });
                }
            }
        }
        newest = carried;
    }
    // A part composed again moves the characters composed from it. So repeat
    // until nothing moves: a font of nested parts settles in a few rounds,
    // and the bound keeps a cycle from running on.
    const ROUNDS: usize = 8;
    for round in 0..ROUNDS {
        // Each round lays out every stale character whose parts are not
        // laid out in the same round. A part laid out in one round moves
        // its users in the next.
        // Only a change to every face, or a new position form, reads every
        // glyph. Otherwise the round reads the glyphs built on what moved,
        // the characters whose structures name what moved, and the op's
        // own glyph.
        let named = following.named_in_structures(font, moved.iter().map(String::as_str));
        let candidates: Vec<&Glyph> = if everything || !forms_of.is_empty() {
            font.glyphs.values().collect()
        } else {
            let mut names = following.users_of(font, moved.iter().map(String::as_str));
            names.extend(named.iter().cloned());
            names.extend(own.iter().cloned());
            names.iter().filter_map(|n| font.glyphs.get(n)).collect()
        };
        let stale: Vec<String> = candidates
            .into_iter()
            .filter(|g| g.structure.is_some() && !g.baked)
            .filter(|g| {
                everything
                    || own.contains(&g.name)
                    || g.components.iter().any(|c| moved.contains(&c.base))
                    || (named.contains(&g.name)
                        && drawn_apart_parts(font, g).iter().any(|p| moved.contains(p)))
                    || (!forms_of.is_empty()
                        && g.structure.as_deref().is_some_and(|s| {
                            Structure::parse(s).is_ok_and(|s| {
                                s.parts().iter().any(|leaf| {
                                    glyph_for_char(font, *leaf)
                                        .is_some_and(|p| forms_of.contains(&p.name))
                                })
                            })
                        }))
            })
            .filter(|g| !relaid.contains(&g.name))
            .filter(|g| !left_alone.contains(&g.name))
            .map(|g| g.name.clone())
            .collect();
        if stale.is_empty() {
            break;
        }
        // The last round lays out whatever is left.
        let waiting = if round + 1 < ROUNDS {
            waiting_for_parts(font, &stale)
        } else {
            BTreeSet::new()
        };
        let stale: Vec<String> = stale.into_iter().filter(|n| !waiting.contains(n)).collect();
        // The parts are read once for the round, on every thread that lays
        // characters out, instead of once per part of each character.
        let parts = crate::han_structure::read_parts(font);
        // A character whose parts stand where they were, but with one of
        // them drawn anew (夋 in 駿, after its 夂 was redrawn), is drawn
        // again, because its outline is drawn from its parts' drawings. Once
        // drawn again, it has moved for the characters built on it in turn.
        // The parts drawn anew are those that moved before the round.
        let part_drawn_anew: BTreeSet<String> = stale
            .iter()
            .filter(|name| {
                font.glyphs.get(name.as_str()).is_some_and(|g| {
                    g.components
                        .iter()
                        .any(|c| moved.contains(&c.base) && !own.contains(&c.base))
                })
            })
            .cloned()
            .collect();
        relaid.extend(stale.iter().cloned());
        let mut any = false;
        let mut laid_out: Vec<String> = Vec::new();
        // The round goes a run of characters at a time. Each run is laid out
        // and drawn side by side, from the font as it stands at the run's
        // start, and then taken into the font in order. A run is small enough
        // that the drawings are still remembered when its turn comes: a round
        // of 20,000 characters drawn at once outgrew the memory of drawings,
        // and each was drawn again on one core. The characters of a round do
        // not place one another (see `waiting_for_parts`), so a run changes
        // nothing that the next run reads. A character whose part is also laid
        // out in this round (in a cycle, or in the last round) is drawn again
        // in its own turn, where it always was.
        for run in stale.chunks(crate::ops::DRAWN_AHEAD) {
            let ahead: &Font = font;
            // Only a character whose parts now land elsewhere is laid out
            // again below (one whose parts stand where they were is left as
            // it is), and those are drawn in advance here.
            let moved_now: Vec<String> = run
                .par_iter()
                .filter(|name| {
                    let Some(prev) = ahead.glyphs.get(name.as_str()) else {
                        return false;
                    };
                    let Some(structure) = prev.structure.as_deref() else {
                        return false;
                    };
                    let laid = crate::han_structure::with_parts_read(&parts, ahead, || {
                        predicted(ahead, prev.clone(), structure)
                    });
                    match laid {
                        Some(glyph) if glyph.components == prev.components => false,
                        Some(glyph) => {
                            let _ = crate::expand::expand_in(ahead, &glyph, &Default::default());
                            true
                        }
                        // Cannot be laid out now: its own turn reports why.
                        None => true,
                    }
                })
                .cloned()
                .collect();
            let redrawn: Vec<&String> = run
                .iter()
                .filter(|name| !moved_now.contains(name) && part_drawn_anew.contains(*name))
                .collect();
            redrawn.par_iter().for_each(|name| {
                let _ = crate::expand::expand_named(ahead, name, &Default::default());
            });
            for name in redrawn {
                let Some(prev) = font.glyphs.get(name).cloned() else {
                    continue;
                };
                if crate::ops::reexpand(font, name).is_ok() && font.glyphs.get(name) != Some(&prev)
                {
                    any = true;
                    moved.insert(name.clone());
                    restores.push(Op::RestoreGlyph { glyph: prev });
                }
            }
            for name in moved_now {
                let Some(prev) = font.glyphs.get(&name).cloned() else {
                    continue;
                };
                let Some(structure) = prev.structure.clone() else {
                    continue;
                };
                // A character whose part can no longer be placed keeps its
                // drawing; `check` reports what it lacks. The parts read for
                // the round stand: a layout changes no statement of a form.
                let at: *const Font = font;
                let composed = crate::han_structure::with_parts_read_in(&parts, at, || {
                    compose_into(font, &name, &structure)
                });
                if composed.is_err() {
                    font.insert_glyph(prev);
                    continue;
                }
                if font.glyphs.get(&name) != Some(&prev) {
                    any = true;
                    moved.insert(name.clone());
                    laid_out.push(name);
                    restores.push(Op::RestoreGlyph { glyph: prev });
                }
            }
        }
        // A character laid out anew may place other parts (a form chosen
        // for a slot): the index reads it again before the next round.
        following.refresh(font, laid_out.iter().map(String::as_str));
        // The characters that waited for their parts take the next round,
        // even where none of those parts moved.
        if !any && waiting.is_empty() {
            break;
        }
    }
    restores
}

/// Lay out, once and together, the composed characters that a run of ops
/// moved while `following` deferred them (see `follow`). Returns the glyphs
/// as they were, for the run's inverse. The deferral ends here.
pub(crate) fn follow_deferred(
    font: &mut Font,
    following: &mut crate::dependents::Following,
) -> Vec<Op> {
    let Some(deferred) = following.deferred_han.take() else {
        return Vec::new();
    };
    let crate::dependents::DeferredHan {
        moved,
        own,
        everything,
        forms_of,
        before_bounds,
        put_back,
    } = deferred;
    let restores = lay_out_moved(
        font,
        moved,
        own.clone(),
        everything,
        &forms_of,
        &put_back,
        &before_bounds,
        following,
    );
    put_back_by_the_op(restores, &own)
}

/// The restores of the characters that were laid out again, less those
/// whose own em or pen the change set. Such a character was laid out after
/// the op had already changed it, so its restore would bring back the new
/// em, not the old one. The op's own inverse puts the em or pen back, and
/// the character is then laid out again from it.
fn put_back_by_the_op(restores: Vec<Op>, own: &BTreeSet<String>) -> Vec<Op> {
    restores
        .into_iter()
        .filter(|r| !matches!(r, Op::RestoreGlyph { glyph } if own.contains(&glyph.name)))
        .collect()
}

/// The components a layout would give `glyph` now, for a check that a
/// composed character stands where its structure puts it.
pub fn components_now(font: &Font, glyph: &Glyph) -> Result<Option<Vec<Component>>> {
    let Some(structure) = glyph.structure.as_deref() else {
        return Ok(None);
    };
    if let Some(jamo) = crate::hangul::parse_structure(structure) {
        return Ok(crate::hangul::components_now(font, glyph, &jamo));
    }
    let parsed = Structure::parse(structure)?;
    let pen = font.pen_of(glyph).width;
    match lay_out(font, Some(glyph), pen, &parsed) {
        Ok(layout) => Ok(Some(layout.components())),
        Err(Stopped::Missing(_)) => Ok(None),
        Err(Stopped::Error(e)) => Err(e),
    }
}

// Why not the CLI or the UI: moves up to the CLI: `font compose --ids-file` reads the same
// line forms, and compose_han.rs already gives it comments and bad files; tags and a missing
// character column are not there yet. The test of a composition drawn in advance stays.
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    /// A font of two stroked parts, 日 and 月, each a box of strokes.
    fn two_parts() -> Font {
        use crate::model::{Metrics, Stroke, StrokeRole, SvgPath};
        let mut font = Font::new("Han", "Regular", Metrics::default());
        for (name, ch) in [("uni65E5", '日'), ("uni6708", '月')] {
            let mut g = Glyph::new(name, vec![ch], 1000.0);
            for (id, d) in [
                ("left", "M 200 750 L 200 50"),
                ("right", "M 800 750 L 800 50"),
                ("top", "M 200 750 L 800 750"),
                ("mid", "M 200 400 L 800 400"),
                ("foot", "M 200 50 L 800 50"),
            ] {
                g.strokes.push(Stroke {
                    flourish: None,
                    id: id.into(),
                    role: StrokeRole::Stem,
                    skeleton: SvgPath::new(d),
                    start: None,
                    end: None,
                    width: Default::default(),
                });
            }
            font.insert_glyph(g);
        }
        font
    }

    #[test]
    fn predicted_is_the_glyph_composing_leaves() {
        // Why here: whether a composition drawn in advance is the one that
        // the step then draws determines whether a rebuild's chunk runs on
        // every core or one core after another. The CLI can only time it,
        // and on a shared machine a timing proves nothing.
        let mut font = two_parts();
        let host = Glyph::new("uni660E", vec!['明'], 1000.0);
        let ahead = predicted(&font, host.clone(), "⿰日月").unwrap();
        let drawn_ahead = crate::expand::expand_in(&font, &ahead, &Default::default()).unwrap();
        font.insert_glyph(host);
        compose_into(&mut font, "uni660E", "⿰日月").unwrap();
        let composed = font.glyph("uni660E").unwrap();
        assert_eq!(composed.components, ahead.components);
        assert_eq!(composed.structure, ahead.structure);
        assert_eq!(composed.status, ahead.status);
        assert_eq!(composed.outline, drawn_ahead);
        // A Hangul syllable is laid out by rule, not drawn in advance.
        assert!(predicted(&font, Glyph::new("x", vec![], 1000.0), "ㄱㅏ").is_none());
    }

    #[test]
    fn reads_the_line_forms() {
        let text =
            "# a comment\nU+6D77\t海\t⿰氵每\nU+660E\t⿰日月[GTJ]\n\n明 ⿰日月\nU+4E00\t一\t一\n";
        let lines = parse_structure_file("ids.txt", text).unwrap();
        assert_eq!(lines.len(), 4);
        assert_eq!((lines[0].ch, lines[0].structure.as_str()), ('海', "⿰氵每"));
        assert_eq!((lines[1].ch, lines[1].structure.as_str()), ('明', "⿰日月"));
        assert_eq!((lines[2].ch, lines[2].structure.as_str()), ('明', "⿰日月"));
        assert_eq!((lines[3].ch, lines[3].structure.as_str()), ('一', "一"));
        assert_eq!(lines[3].line, 6);
    }

    #[test]
    fn refuses_a_line_that_is_not_a_character() {
        let e = parse_structure_file("ids.txt", "U+ZZZZ\t⿰氵每\n").unwrap_err();
        assert!(e.message.contains("line 1"), "{e:?}");
        assert!(parse_structure_file("ids.txt", "# nothing\n").is_err());
    }
}
