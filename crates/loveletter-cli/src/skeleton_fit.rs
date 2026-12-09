//! `glyph override absorb` and `glyph fit-skeleton`: the way back from an
//! outline shaped by hand to a glyph that its skeleton draws (see
//! `loveletter_font::skeleton_fit`).

use loveletter_font::outline_overrides::states;
use loveletter_font::skeleton_fit::{absorb_op, fit_skeleton_op};
use loveletter_font::{Glyph, Op, Result, Session};
use loveletter_format::UfoStore;
use serde_json::Value;

use crate::commands::{execute, to_value};

/// The glyph `name` as `op` leaves it: its strokes and overrides from the
/// op, the rest as it stands. A dry run reads the same overrides as a real
/// run from it.
fn planned(session: &Session<UfoStore>, name: &str, op: &Op) -> Result<Glyph> {
    let mut glyph = session.font().glyph(name)?.clone();
    if let Op::Batch { ops, .. } = op {
        for o in ops {
            match o {
                Op::SetStrokes { strokes, .. } => glyph.strokes = strokes.clone(),
                Op::SetOverrides { overrides, .. } => glyph.overrides = overrides.clone(),
                Op::Unbake { .. } => glyph.baked = false,
                _ => {}
            }
        }
    }
    Ok(glyph)
}

pub(crate) fn absorb(
    session: &mut Session<UfoStore>,
    name: &str,
    tolerance: f64,
    dry_run: bool,
) -> Result<Value> {
    let (op, absorbed) = loveletter_font::timing::timed("absorb: fit the skeleton", || {
        absorb_op(session.font(), name, tolerance)
    })?;
    let after = planned(session, name, &op)?;
    let shown = states(session.font(), &after)?;
    let mut reply = execute(session, op, dry_run)?;
    reply["absorbed"] = to_value(&absorbed)?;
    reply["overrides"] = to_value(&shown)?;
    if !absorbed.left.is_empty() && reply.get("next_step").is_none() {
        reply["next_step"] = Value::String(format!(
            "{} overrides stay: the skeleton cannot draw what they move. `glyph override clear \
             {name}` draws {name} from its strokes alone, {} units from its shape before.",
            absorbed.left.len(),
            absorbed.distance_without_overrides
        ));
    }
    Ok(reply)
}

pub(crate) fn fit(
    session: &mut Session<UfoStore>,
    name: &str,
    tolerance: f64,
    dry_run: bool,
) -> Result<Value> {
    let (op, fitted) = loveletter_font::timing::timed("fit-skeleton: fit the skeleton", || {
        fit_skeleton_op(session.font(), name, tolerance)
    })?;
    let after = planned(session, name, &op)?;
    let shown = states(session.font(), &after)?;
    let mut reply = execute(session, op, dry_run)?;
    reply["fitted"] = to_value(&fitted)?;
    reply["overrides"] = to_value(&shown)?;
    if fitted.overrides > 0 && reply.get("next_step").is_none() {
        reply["next_step"] = Value::String(format!(
            "{} overrides bring the drawing to the outline. `glyph override list {name}` shows \
             them; `glyph override clear {name}` draws {name} from its strokes alone, {} units \
             from the outline.",
            fitted.overrides, fitted.distance_without_overrides
        ));
    }
    Ok(reply)
}
