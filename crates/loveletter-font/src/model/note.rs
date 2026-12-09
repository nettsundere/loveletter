use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{Error, ErrorCode, Result};

/// A note a person or an agent pins to the font: "too connected", "lower",
/// "bigger fire". A note guides the next change. The change that answers the
/// note resolves it by its history id. Notes are saved with the font's source
/// but never reach the compiled font.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Note {
    pub id: u64,
    /// Who wrote it, as the history names actors: `gui-macos`, `cli`, `designer`.
    pub author: String,
    /// Unix seconds.
    pub created: u64,
    pub text: String,
    pub target: NoteTarget,
    #[serde(default)]
    pub status: NoteStatus,
    /// The history entry that addressed it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved_by: Option<u64>,
    /// What the resolver said about it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolution: Option<String>,
}

/// What a note is about.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum NoteTarget {
    /// A whole glyph.
    Glyph { glyph: String },
    /// A rectangle on a glyph, in font units, y up.
    Region {
        glyph: String,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    },
    /// One point of a glyph's drawing, by its handle id.
    Handle { glyph: String, handle: String },
    /// A run of text as the preview sets it, with the glyphs that the preview
    /// laid out.
    TextRun { text: String, glyphs: Vec<String> },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum NoteStatus {
    #[default]
    Open,
    Resolved,
}

impl NoteTarget {
    /// The glyph the note is pinned to, if it is pinned to one.
    pub fn glyph(&self) -> Option<&str> {
        match self {
            NoteTarget::Glyph { glyph }
            | NoteTarget::Region { glyph, .. }
            | NoteTarget::Handle { glyph, .. } => Some(glyph),
            NoteTarget::TextRun { .. } => None,
        }
    }

    /// Whether the note concerns `glyph`, pinned to it or laid out in its run.
    pub fn concerns(&self, glyph: &str) -> bool {
        match self {
            NoteTarget::TextRun { glyphs, .. } => glyphs.iter().any(|g| g == glyph),
            other => other.glyph() == Some(glyph),
        }
    }
}

impl Note {
    pub fn validate(&self) -> Result<()> {
        if self.text.trim().is_empty() {
            return Err(Error::new(ErrorCode::Validation, "a note needs some text")
                .with_hint("Say what should change, e.g. --text \"too connected\"."));
        }
        if self.author.trim().is_empty() {
            return Err(Error::new(ErrorCode::Validation, "a note needs an author"));
        }
        match &self.target {
            NoteTarget::Region {
                x,
                y,
                width,
                height,
                ..
            } => {
                let finite = [x, y, width, height].iter().all(|v| v.is_finite());
                if !finite || *width <= 0.0 || *height <= 0.0 {
                    return Err(Error::new(
                        ErrorCode::Validation,
                        "a note's region needs a width and a height greater than 0",
                    )
                    .with_hint("Pass --region x,y,width,height in font units."));
                }
            }
            NoteTarget::TextRun { text, .. } if text.trim().is_empty() => {
                return Err(Error::new(
                    ErrorCode::Validation,
                    "a note on text needs the text it is about",
                ));
            }
            _ => {}
        }
        if self.status == NoteStatus::Open && self.resolved_by.is_some() {
            return Err(Error::new(
                ErrorCode::Validation,
                "an open note cannot name the change that resolved it",
            ));
        }
        Ok(())
    }
}
