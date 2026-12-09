//! The person's verdict on a reference font, and how loveletter uses it to
//! tune the default voice.
//!
//! `kern reference` reads the text fonts installed on the machine. It fits
//! each font's voice to that font's own kerning on the shapes of the judged
//! font. Then it takes the median per kind over the good references as the
//! default voice. The filter that picks the good references (a text face that
//! shows its script was spaced by hand, weighted by likeness) lives with the
//! reading code, in `loveletter-compile`. This module holds what only the font
//! remembers: which references the owner marked good or bad. A mark is a
//! judgement on a reference's fitness, not on its licence or its author. It is
//! kept on the font beside the join marks, and it can be undone in the same way.
//!
//! A bad mark keeps a reference from voting. A good mark lets a reference vote
//! when the filter would have left it out. Every mark records who made it, as
//! join marks do. Marks from the person's own surfaces (`cli`, `gui-macos`,
//! `gui-gtk`) teach the measure. An agent's marks are kept apart and shown,
//! and the measure never learns from them.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::model::Font;
use crate::ops::Op;
use crate::{Error, ErrorCode, Result};

/// Whether the owner found a reference a good one to kern like.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ReferenceVerdict {
    Good,
    Bad,
}

/// A reference font the owner judged by eye: good to kern like, or bad.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ReferenceMark {
    /// The font file that the reference was read from, as `kern reference`
    /// names it. Two marks on the same file are one mark. The file's content
    /// is remembered, so a mark made on a font that was later replaced is
    /// shown as stale, rather than silently applied to another font.
    pub font: String,
    pub verdict: ReferenceVerdict,
    /// What the owner said about it, in their own words; empty when they said nothing.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    /// Who made it: the session's actor (`cli`, `gui-macos`, `gui-gtk`, or
    /// the name an agent gave itself with `--actor`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub actor: String,
    /// FNV-1a hash of the reference's bytes when it was marked. Once the file
    /// changes, the mark is stale. Empty for a mark made before marks
    /// remembered the file.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub content: String,
}

/// The surfaces that a person works through, as sessions name themselves.
/// The list is `join_marks::PERSON`, which this function shares.
fn is_person(actor: &str) -> bool {
    actor.is_empty() || crate::join_marks::PERSON.contains(&actor)
}

/// The mark on `font` for the reference at `file`; `None` when there is none.
pub fn mark_of<'a>(font: &'a Font, file: &str) -> Option<&'a ReferenceMark> {
    font.reference_marks.iter().find(|m| m.font == file)
}

/// `kern reference mark` as one step: mark the reference at `file` good or
/// bad (or take the mark away with `verdict: None`), as `actor`. A mark made
/// under an agent's name never replaces the person's own.
pub fn mark_op(
    font: &Font,
    file: &str,
    verdict: Option<ReferenceVerdict>,
    note: &str,
    actor: &str,
    content: Option<&str>,
) -> Result<Op> {
    let existing = mark_of(font, file);
    if verdict.is_none() && existing.is_none() {
        return Err(Error::new(
            ErrorCode::NotFound,
            format!("`{file}` carries no mark"),
        )
        .with_hint("Run `kern reference` to see the references, and `kern reference marks` to see the marked ones."));
    }
    if let (Some(_), Some(m)) = (verdict, existing)
        && is_person(&m.actor)
        && !is_person(actor)
    {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("`{file}` is already marked {}", verdict_name(m.verdict)),
        )
        .with_hint("The person's own mark is kept; only the person can change it."));
    }
    let mark = verdict.map(|verdict| ReferenceMark {
        font: file.to_owned(),
        verdict,
        note: note.trim().to_owned(),
        actor: actor.to_owned(),
        content: content.unwrap_or("").to_owned(),
    });
    Ok(Op::SetReferenceMark {
        font: file.to_owned(),
        mark,
    })
}

/// Take every reference mark away as one step, as `actor`; `None` when there
/// is nothing to clear.
pub fn clear_op(font: &Font, actor: &str) -> Option<Op> {
    let mut ops: Vec<Op> = Vec::new();
    for m in &font.reference_marks {
        if is_person(&m.actor) && !is_person(actor) {
            continue;
        }
        ops.push(Op::SetReferenceMark {
            font: m.font.clone(),
            mark: None,
        });
    }
    if ops.is_empty() {
        None
    } else if ops.len() == 1 {
        ops.pop()
    } else {
        Some(Op::Batch {
            label: Some("clear reference marks".into()),
            ops,
        })
    }
}

fn verdict_name(verdict: ReferenceVerdict) -> &'static str {
    match verdict {
        ReferenceVerdict::Good => "good",
        ReferenceVerdict::Bad => "bad",
    }
}
