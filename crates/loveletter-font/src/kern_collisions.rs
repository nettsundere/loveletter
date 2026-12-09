//! Hand pairs whose ink collides. A pair set by hand keeps its kern whatever
//! the shapes do, which is the point of setting it by hand. But a style
//! copied from another (`font add-style --from`) keeps the hand pairs of the
//! style that it was copied from. A heavier or wider drawing can then push
//! together the ink of a kern that fitted the old shapes. The designer's
//! value stays until a person hands it back. The tool finds every hand pair
//! that is kerned tighter than its ink allows in this style, and reports it
//! in `kern check` and in the review. One change ([`hand_back_ops`]) hands
//! them all back to the measure.

use schemars::JsonSchema;
use serde::Serialize;

use crate::Result;
use crate::model::Font;
use crate::ops::Op;
use crate::spacing::{clear_pair_op, touching_kerns};

/// How far past what the ink allows a hand kern may go before it counts as a
/// collision, in font units: what the measure's own rounding can leave.
const COLLISION_SLACK: f64 = 1.0;

/// A hand pair kerned tighter than its ink allows in this style.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct HandCollision {
    /// The sides of the entry as the table names them: glyphs or kerning classes.
    pub left: String,
    pub right: String,
    /// The kern set by hand.
    pub value: f64,
    /// The two glyphs whose ink collides worst under it: the sides themselves,
    /// or the members of their classes.
    pub glyphs: [String; 2],
    /// The tightest kern that those two glyphs take before their ink overlaps
    /// or almost touches, to a tenth.
    pub allows: f64,
    /// The command that hands the pair back to the measure, alone.
    pub fix: String,
}

/// Every hand pair that is kerned tighter than its ink allows in this style,
/// worst first. A side that is a kerning class is read member by member, so
/// that an accent over one capital of a class is not missed.
pub fn hand_collisions(font: &Font) -> Result<Vec<HandCollision>> {
    let members = |side: &str| -> Vec<String> {
        font.groups
            .get(side)
            .cloned()
            .unwrap_or_else(|| vec![side.to_owned()])
            .into_iter()
            .filter(|name| {
                font.glyphs
                    .get(name)
                    .is_some_and(|glyph| !glyph.outline.is_empty())
            })
            .collect()
    };
    // Every hand entry, with the glyph pairs that it covers.
    let mut entries = Vec::new();
    let mut pairs = Vec::new();
    for (left, row) in &font.kerning {
        for (right, value) in row {
            if !font.kerned_by_hand(left, right) {
                continue;
            }
            let start = pairs.len();
            for l in members(left) {
                for r in members(right) {
                    pairs.push((l.clone(), r));
                }
            }
            entries.push((left, right, *value, start..pairs.len()));
        }
    }
    if pairs.is_empty() {
        return Ok(Vec::new());
    }
    let tightness = font.auto_kerning.as_ref().and_then(|run| run.tightness);
    let allows = touching_kerns(font, &pairs, tightness)?;
    let tenth = |x: f64| (x * 10.0).round() / 10.0 + 0.0;
    let mut out = Vec::new();
    for (left, right, value, range) in entries {
        let worst = range
            .filter_map(|i| allows[i].map(|allowed| (i, allowed)))
            .filter(|(_, allowed)| value < allowed - COLLISION_SLACK)
            .max_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((i, allowed)) = worst {
            out.push(HandCollision {
                left: left.clone(),
                right: right.clone(),
                value,
                glyphs: [pairs[i].0.clone(), pairs[i].1.clone()],
                allows: tenth(allowed),
                fix: format!("kern delete {left} {right}"),
            });
        }
    }
    out.sort_by(|a, b| {
        (b.allows - b.value)
            .total_cmp(&(a.allows - a.value))
            .then_with(|| (&a.left, &a.right).cmp(&(&b.left, &b.right)))
    });
    Ok(out)
}

/// Hand every one of `collisions` back to the measure: the hand values are
/// removed in one change and one undo step. In a font whose kerning follows
/// its shapes, the same change kerns the pairs by the measure. In a font
/// whose kerning does not follow, they are left unkerned until the next
/// `kern auto`. Returns `None` when there is nothing to hand back.
pub fn hand_back_ops(font: &Font, collisions: &[HandCollision]) -> Option<Op> {
    let ops: Vec<Op> = collisions
        .iter()
        .map(|c| clear_pair_op(font, &c.left, &c.right).0)
        .collect();
    let label = match collisions {
        [] => return None,
        [one] => format!("hand back {} {} to the measure", one.left, one.right),
        many => format!("hand back {} colliding hand pairs", many.len()),
    };
    Some(Op::Batch {
        label: Some(label),
        ops,
    })
}

/// The sentence that the review reports for one collision, about its first glyph.
pub fn collision_said(c: &HandCollision) -> String {
    let said = |x: f64| format!("{}", (x * 10.0).round() / 10.0 + 0.0);
    let (left, right) = (&c.glyphs[0], &c.glyphs[1]);
    let collide = if *left == c.left && *right == c.right {
        "their ink overlaps or all but touches".to_owned()
    } else {
        format!("the ink of `{left}`·`{right}` overlaps or all but touches")
    };
    format!(
        "`{}`·`{}` is kerned {} by hand, tighter than this style's ink allows ({}): {collide}",
        c.left,
        c.right,
        said(c.value),
        said(c.allows),
    )
}
