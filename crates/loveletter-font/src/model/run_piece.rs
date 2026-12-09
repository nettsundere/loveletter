//! Pieces of a run of any length: `---->`, `======`, `<-->`. A coding font
//! cannot draw one ligature per length. Instead it draws once each piece
//! that a run is made of: the start, the middle, the end, and the arrowheads
//! that cap the run. Each piece is one cell wide, and its line reaches past
//! the edge of the cell, so any number of pieces join without a seam. The
//! glyph records which piece it is, the same way a ligature records what it
//! replaces. The feature code, the layout and the apps all read that one
//! fact.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The position of a piece in a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RunPlace {
    /// The first glyph of the run: its line runs on into the next cell.
    Start,
    /// A glyph inside the run: its line spans the whole cell.
    Middle,
    /// The last glyph of the run: its line comes in from the previous cell.
    End,
    /// A cap just before the run (`<` of `<--`): its line runs on into the run.
    Before,
    /// A cap just after the run (`>` of `-->`): its line comes in from the run.
    After,
}

/// What a run piece replaces: the glyph `of` (the `-` itself, or the
/// `>` that caps a run), in a run of the glyph `run`, at `place`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RunPiece {
    /// The glyph that this piece replaces.
    pub of: String,
    /// The glyph that the run repeats (`hyphen` for `---->`).
    pub run: String,
    /// The position of the piece in the run.
    pub place: RunPlace,
}
