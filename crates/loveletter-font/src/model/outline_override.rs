//! An outline override: a move of one point (or one handle) of a glyph's
//! drawn outline, which loveletter keeps on the glyph and applies after
//! every drawing. The skeleton stays the source of the shape. The override
//! is a correction on top of it, so the glyph still follows its pen, its
//! weight, its family and the drawing engine.
//!
//! An override is anchored to what drew the point, not to the point's
//! number in the outline: the stroke, the place along the stroke, and how
//! far across (and past its end) the point lies. Those distances and the
//! move itself are in pen widths. So a heavier style moves the point as far
//! in proportion to its heavier pen.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// One override of a glyph's drawn outline (see the module text).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OutlineOverride {
    /// The override's number within the glyph, from 1. `glyph override
    /// clear --id` names an override by it.
    pub id: u32,
    /// Where on the drawing the point lies.
    pub at: OverrideAnchor,
    /// How far the point moves, as `[dx, dy]` in pen widths of the stroke
    /// that draws it: `[0.1, 0]` moves it a tenth of the pen to the right.
    pub by: [f64; 2],
    /// Which handle of the point moves instead of the point: `in` (the
    /// handle of the curve that arrives at the point) or `out` (the handle
    /// of the curve that leaves it). Without it the point moves with both of
    /// its handles.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handle: Option<OverrideHandle>,
}

/// The place of an outline point on the stroke that draws it. Drawing the
/// glyph again finds the place on the stroke as it is drawn then, and the
/// override moves the outline point nearest to it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OverrideAnchor {
    /// The id of the stroke that draws the point. A stroke of a part that is
    /// drawn from its skeleton has the id that it takes in the glyph (`heng-2`
    /// for the second `heng`).
    pub stroke: String,
    /// How far along the stroke the point lies: 0 at its start, 1 at its
    /// end, measured along the skeleton.
    pub t: f64,
    /// How far the point lies to the left of the skeleton (seen along the
    /// stroke), in pen widths; negative to the right. A point on the edge of
    /// a plain stroke lies half a pen across.
    pub across: f64,
    /// How far the point lies past the stroke's end, in pen widths; negative
    /// before its start. 0 for a point beside the stroke.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub along: f64,
    /// A stamp of the stroke as it was when the override was made: a hash of
    /// its id and of the shape of its skeleton, wherever the skeleton stands
    /// (see `loveletter_font::outline_overrides::stroke_stamp`). A change
    /// that reshapes, scales or deletes the stroke takes the override away in
    /// the same change. A new pen, weight or style keeps it, and so does
    /// moving the whole stroke or spacing the glyph.
    pub stamp: String,
}

/// Which handle of an outline point an override moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum OverrideHandle {
    /// The handle of the curve that arrives at the point.
    In,
    /// The handle of the curve that leaves the point.
    Out,
}

impl OverrideHandle {
    /// The word that the CLI takes and shows: `in` or `out`.
    pub fn word(self) -> &'static str {
        match self {
            OverrideHandle::In => "in",
            OverrideHandle::Out => "out",
        }
    }
}

/// Which side of its stroke an anchored point lies on, read off its
/// distances. A point further past an end than it lies across counts as at
/// that end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum OverrideSide {
    Left,
    Right,
    Start,
    End,
}

impl OverrideSide {
    pub fn word(self) -> &'static str {
        match self {
            OverrideSide::Left => "left",
            OverrideSide::Right => "right",
            OverrideSide::Start => "start",
            OverrideSide::End => "end",
        }
    }
}

impl OverrideAnchor {
    /// The side of the stroke that the point lies on.
    pub fn side(&self) -> OverrideSide {
        if self.along.abs() > self.across.abs() {
            if self.along > 0.0 {
                OverrideSide::End
            } else {
                OverrideSide::Start
            }
        } else if self.across >= 0.0 {
            OverrideSide::Left
        } else {
            OverrideSide::Right
        }
    }

    /// The anchor as the CLI writes it: `stem@0.25:left`, the stroke, how
    /// far along it, and the side.
    pub fn label(&self) -> String {
        format!("{}@{}:{}", self.stroke, short(self.t), self.side().word())
    }
}

/// `v` with at most three decimals, as a label shows it.
fn short(v: f64) -> String {
    let rounded = (v * 1000.0).round() / 1000.0;
    if rounded == 0.0 {
        "0".into()
    } else {
        format!("{rounded}")
    }
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}
