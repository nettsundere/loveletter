//! What a generated terminal symbol is, in the words that describe it
//! rather than its outline: a box-drawing character's four arms, a block's
//! eighths of the cell, a braille character's dots. The glyph keeps this
//! description. Loveletter draws the glyph again from it whenever the cell,
//! the line or the pen changes, so the symbols always fit the font that they
//! are in. A hand edit to the drawing drops the description, and the glyph
//! then belongs to the designer.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// One arm of a box-drawing character, from the centre to the cell edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BoxLine {
    None,
    Light,
    Heavy,
    Double,
}

/// The Powerline symbols, by what they show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PowerlineSymbol {
    Branch,
    LineNumber,
    Lock,
    ColumnNumber,
    /// A solid triangle pointing right, filling the line.
    RightTriangle,
    /// An outline arrowhead pointing right.
    RightChevron,
    LeftTriangle,
    LeftChevron,
}

/// How a terminal symbol is generated.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", tag = "kind", deny_unknown_fields)]
pub enum TerminalSymbol {
    /// A box-drawing character from its four arms.
    Box {
        up: BoxLine,
        right: BoxLine,
        down: BoxLine,
        left: BoxLine,
    },
    /// A dashed line of `count` dashes across the cell.
    Dashes {
        count: u8,
        heavy: bool,
        vertical: bool,
    },
    /// A rounded corner joining the arm going up (or down) to the one going
    /// right (or left).
    Arc { up: bool, right: bool },
    /// Diagonals corner to corner: rising (`╱`), falling (`╲`) or both.
    Diagonal { rising: bool, falling: bool },
    /// Blocks of the cell, each `[x0, y0, x1, y1]` in eighths of the cell
    /// from its bottom left: `[0, 0, 8, 4]` is the lower half.
    Blocks { eighths: Vec<[u8; 4]> },
    /// A shade: diagonal hatching covering a quarter (1), half (2) or
    /// three quarters (3) of the cell.
    Shade { density: u8 },
    /// Braille dots, bit `i` for dot `i + 1` on the 2×4 grid.
    Braille { dots: u8 },
    /// A Powerline symbol.
    Powerline { symbol: PowerlineSymbol },
}
