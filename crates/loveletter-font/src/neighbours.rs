//! The letters a glyph is seen between while it is drawn. A letter is never
//! read alone, so the editor sets it in a line of context letters, `n_n` by
//! default, where `_` stands for the glyph itself. The line is laid out by
//! [`crate::layout_text`], which gives the same placement that `render text`
//! and `shape` report. So in a joined font, the context takes the joined
//! forms that the `calt` code picks, and the joins on both sides of the glyph
//! show.
//!
//! A drag that the editor has not committed yet is shown the way the commit
//! will show it. The dragged glyph goes into a copy of the font through the
//! same op that the commit makes. So its joined forms (and every letter built
//! on it) are drawn again exactly as they will be. Nothing is added to keep
//! the forms in step: the font's own follow-up after every op does that.

use std::borrow::Cow;

use serde::Serialize;

use crate::cursive::JoinForm;
use crate::layout::layout_text;
use crate::model::{Font, Glyph};
use crate::ops::{Op, apply};
use crate::{Error, ErrorCode, Result};

/// What stands for the edited glyph in a context: `n_n`.
pub const GLYPH_SLOT: char = '_';

/// Whether a character is written in the Cyrillic script.
fn cyrillic(c: char) -> bool {
    matches!(
        u32::from(c),
        0x0400..=0x052F | 0x1C80..=0x1C8F | 0x2DE0..=0x2DFF | 0xA640..=0xA69F
    )
}

/// The context in which a glyph is seen when the person has chosen none: two
/// round-sided letters of its script and case around it, `n_n` for Latin
/// lowercase, `о_о` for Cyrillic, `H_H` or `О_О` for capitals. A font that
/// lacks the script's letter borrows the other script's.
pub fn default_context(font: &Font, glyph: &Glyph) -> String {
    let own = glyph.unicodes.first().copied();
    let capital = own.is_some_and(char::is_uppercase);
    let candidates = match (own.is_some_and(cyrillic), capital) {
        (true, false) => ['\u{043E}', 'n'],
        (true, true) => ['\u{041E}', 'H'],
        (false, true) => ['H', '\u{041E}'],
        (false, false) => ['n', '\u{043E}'],
    };
    let has = |c: char| font.glyphs.values().any(|g| g.unicodes.contains(&c));
    let letter = candidates
        .into_iter()
        .find(|c| has(*c))
        .unwrap_or(candidates[0]);
    format!("{letter}{GLYPH_SLOT}{letter}")
}

/// One glyph of the context line.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Neighbour {
    /// The character it stands for.
    #[serde(rename = "char")]
    pub ch: char,
    /// The glyph drawn: a joined form where the line joins. `None` where
    /// the font has no glyph for the character.
    pub glyph: Option<String>,
    /// Its origin, from the edited glyph's origin (negative before it).
    pub x: f64,
    /// Height of its origin above the baseline: zero except for a mark.
    pub y: f64,
    pub advance: f64,
    /// True for the edited glyph's own place (the first `_`).
    pub edited: bool,
}

/// The edited glyph set in its context.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Neighbours {
    /// The glyph that the line is set around.
    pub glyph: String,
    /// The context as given, `_` standing for the glyph.
    pub context: String,
    /// The line as laid out: the context with the glyph's character in
    /// each `_`.
    pub text: String,
    pub placed: Vec<Neighbour>,
    /// How far the letters before the glyph reach, from the start of the
    /// line to the glyph's origin.
    pub before: f64,
    /// How far the letters after it reach, from the glyph's advance to the
    /// end of the line.
    pub after: f64,
    /// Whether the glyph is drawn here in a joined form, its joins to the
    /// letters on either side showing.
    pub joined: bool,
    /// Characters of the context for which the font has no glyph.
    pub missing: Vec<char>,
    /// The drawing of each placed glyph, as the line shows it, in the order
    /// of `placed`. Not part of the reply: the outlines are what is drawn.
    #[serde(skip)]
    pub drawn: Vec<Option<Glyph>>,
}

/// Set `edited` (the glyph as stored, or as a drag shows it) in `context`.
/// Refused when the context has no `_` for the glyph to go in.
pub fn neighbours(font: &Font, edited: &Glyph, context: &str) -> Result<Neighbours> {
    if !context.contains(GLYPH_SLOT) {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("the context `{context}` has no `_` where the glyph goes"),
        )
        .with_detail("context", context)
        .with_hint("Write the letters around the glyph with `_` standing for it, as in `n_n`."));
    }
    let live = live_font(font, edited);
    let live = live.as_ref();
    let own = edited.unicodes.first().copied();
    let line = own
        .and_then(|ch| typeset_whole(live, &edited.name, ch, context))
        .unwrap_or_else(|| typeset_parts(live, edited, context));
    let Line {
        text,
        mut placed,
        width,
        mut missing,
    } = line;
    let at = placed.iter().position(|p| p.edited);
    let (origin, advance) = at.map_or((0.0, edited.advance), |i| (placed[i].x, placed[i].advance));
    for p in &mut placed {
        p.x -= origin;
    }
    if let Some(ch) = own {
        missing.retain(|c| *c != ch);
    }
    let joined = at
        .and_then(|i| placed[i].glyph.as_deref())
        .and_then(JoinForm::of_name)
        .is_some_and(|(letter, _)| letter == edited.name);
    let drawn = placed
        .iter()
        .map(|p| p.glyph.as_deref().and_then(|n| live.glyphs.get(n)).cloned())
        .collect();
    Ok(Neighbours {
        glyph: edited.name.clone(),
        context: context.to_owned(),
        text,
        placed,
        before: origin,
        after: (width - origin - advance).max(0.0),
        joined,
        missing,
        drawn,
    })
}

/// The font with `edited` placed in it as the commit will place it, through
/// the op that the editors commit. So the outline, the joined forms and the
/// letters built on it follow. The font itself when nothing changed.
fn live_font<'a>(font: &'a Font, edited: &Glyph) -> Cow<'a, Font> {
    let stored = font.glyphs.get(&edited.name);
    if stored == Some(edited) {
        return Cow::Borrowed(font);
    }
    let mut copy = font.clone();
    let op = match stored {
        Some(s) if !edited.baked && s.strokes != edited.strokes => Some(Op::SetStrokes {
            glyph: edited.name.clone(),
            strokes: edited.strokes.clone(),
        }),
        Some(s) if edited.baked && s.outline != edited.outline => Some(Op::SetOutline {
            glyph: edited.name.clone(),
            outline: edited.outline.clone(),
        }),
        _ => None,
    };
    let applied = op.is_some_and(|op| apply(&mut copy, &op).is_ok());
    if !applied {
        copy.insert_glyph(edited.clone());
    }
    Cow::Owned(copy)
}

struct Line {
    text: String,
    placed: Vec<Neighbour>,
    width: f64,
    missing: Vec<char>,
}

/// The whole context laid out as one line, the glyph's character in every
/// `_`, so the letters on either side join to it as the font joins them.
/// `None` when a ligature swallowed the glyph's place.
fn typeset_whole(font: &Font, name: &str, ch: char, context: &str) -> Option<Line> {
    let chars: Vec<char> = context.chars().collect();
    let slot = chars.iter().position(|c| *c == GLYPH_SLOT)?;
    // The glyph's place is the n-th glyph drawn as it (or as one of its
    // joined forms). n counts how many times its character comes earlier.
    let earlier = chars[..slot].iter().filter(|c| **c == ch).count();
    let text: String = chars
        .iter()
        .map(|c| if *c == GLYPH_SLOT { ch } else { *c })
        .collect();
    let layout = layout_text(font, &text);
    let is_it = |g: &Option<String>| {
        g.as_deref().is_some_and(|n| {
            n == name || JoinForm::of_name(n).is_some_and(|(letter, _)| letter == name)
        })
    };
    let at = layout
        .glyphs
        .iter()
        .enumerate()
        .filter(|(_, g)| is_it(&g.glyph))
        .nth(earlier)
        .map(|(i, _)| i)?;
    let placed = layout
        .glyphs
        .iter()
        .enumerate()
        .map(|(i, g)| Neighbour {
            ch: g.ch,
            glyph: g.glyph.clone(),
            x: g.x,
            y: g.y,
            advance: g.advance,
            edited: i == at,
        })
        .collect();
    Some(Line {
        text,
        placed,
        width: layout.width,
        missing: layout.missing,
    })
}

/// The context laid out a piece at a time with the glyph between the
/// pieces: for a glyph that no character maps to (an alternate, a ligature).
fn typeset_parts(font: &Font, edited: &Glyph, context: &str) -> Line {
    let mut placed = Vec::new();
    let mut missing: Vec<char> = Vec::new();
    let mut x = 0.0;
    let parts: Vec<&str> = context.split(GLYPH_SLOT).collect();
    for (k, part) in parts.iter().enumerate() {
        let layout = layout_text(font, part);
        for g in &layout.glyphs {
            placed.push(Neighbour {
                ch: g.ch,
                glyph: g.glyph.clone(),
                x: x + g.x,
                y: g.y,
                advance: g.advance,
                edited: false,
            });
        }
        for c in layout.missing {
            if !missing.contains(&c) {
                missing.push(c);
            }
        }
        x += layout.width;
        if k + 1 < parts.len() {
            placed.push(Neighbour {
                ch: edited.unicodes.first().copied().unwrap_or(GLYPH_SLOT),
                glyph: Some(edited.name.clone()),
                x,
                y: 0.0,
                advance: edited.advance,
                edited: k == 0,
            });
            x += edited.advance;
        }
    }
    Line {
        text: context.to_owned(),
        placed,
        width: x,
        missing,
    }
}

/// The context in which `glyph` is set for `font`: the one that the person
/// typed for the font (kept in the settings by family name), or else the
/// glyph's default. The editor shows this context, and `glyph context` uses
/// it without `--with`.
pub fn context_for(font: &Font, glyph: &Glyph) -> String {
    crate::Settings::load()
        .neighbours
        .get(&font.info.family)
        .and_then(|c| c.context.clone())
        .filter(|c| c.contains(GLYPH_SLOT))
        .unwrap_or_else(|| default_context(font, glyph))
}

/// Whether the editor shows the neighbours for `font`: as the person left
/// it, else on in a joined font (where the joins are the point) and off
/// otherwise.
pub fn shown_for(font: &Font) -> bool {
    crate::Settings::load()
        .neighbours
        .get(&font.info.family)
        .and_then(|c| c.shown)
        .unwrap_or_else(|| crate::cursive::is_joined(font))
}

/// Remember the context typed for `font` (an empty one forgets it, so each
/// glyph takes its default again) and whether the neighbours are shown.
/// Settings are a convenience: a failure to write them is returned for the
/// caller to report, never a reason to stop.
pub fn remember(font: &Font, context: Option<&str>, shown: Option<bool>) -> Result<()> {
    crate::Settings::update(|s| {
        let entry = s.neighbours.entry(font.info.family.clone()).or_default();
        if let Some(context) = context {
            let context = context.trim();
            entry.context = (!context.is_empty()).then(|| context.to_owned());
        }
        if let Some(shown) = shown {
            entry.shown = Some(shown);
        }
    })
    .map(|_| ())
}

/// The context that the person typed for `font`, if any: what the editor's
/// field shows (empty when each glyph takes its default).
pub fn remembered_context(font: &Font) -> Option<String> {
    crate::Settings::load()
        .neighbours
        .get(&font.info.family)
        .and_then(|c| c.context.clone())
}
