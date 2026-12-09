//! `glyph override add|list|clear`: the outline overrides of a glyph, moves
//! of single points of its drawn outline that loveletter keeps on top of the
//! drawing (see `loveletter_font::outline_overrides`).

use loveletter_font::outline_overrides::{
    At, OverrideState, add_op, clear_op, dropped_since, outline_points, states,
};
use loveletter_font::{
    Error, ErrorCode, Font, Glyph, Op, OutlineOverride, OverrideHandle, Result, Session,
};
use loveletter_format::UfoStore;
use serde_json::{Value, json};

use crate::commands::{execute, to_value};
use crate::{HandleChoice, OverrideCommand};

pub(crate) fn override_command(
    session: &mut Session<UfoStore>,
    command: OverrideCommand,
    dry_run: bool,
) -> Result<Value> {
    match command {
        OverrideCommand::Add {
            name,
            at,
            by,
            handle,
            id,
        } => {
            let at = at.as_deref().map(At::parse).transpose()?;
            let by = by.as_deref().map(parse_move).transpose()?;
            let handle = handle.map(|h| match h {
                HandleChoice::In => OverrideHandle::In,
                HandleChoice::Out => OverrideHandle::Out,
            });
            let (op, added) = add_op(session.font(), &name, at.as_ref(), by, handle, id)?;
            let shown = planned(session, &name, &op)?;
            let mut reply = execute(session, op, dry_run)?;
            reply["added"] = to_value(&added)?;
            reply["overrides"] = to_value(&shown)?;
            Ok(reply)
        }
        OverrideCommand::List { name, points } => {
            let glyph = session.font().glyph(&name)?;
            // One drawing gives both the overrides and the points.
            let (shown, listed) = if points {
                let read = outline_points(session.font(), glyph)?;
                (read.overrides, Some(read.points))
            } else {
                (states(session.font(), glyph)?, None)
            };
            let stale = shown.iter().filter(|s| s.stale.is_some()).count();
            let mut reply = json!({
                "glyph": name,
                "overrides": to_value(&shown)?,
                "stale": stale,
            });
            if let Some(listed) = listed {
                reply["points"] = to_value(&listed)?;
            }
            if stale > 0 {
                reply["next_step"] = Value::String(format!(
                    "Run `glyph review {name}`: it names each stale override with the command that \
                     anchors it again or clears it."
                ));
            }
            Ok(reply)
        }
        OverrideCommand::Absorb { name, tolerance } => {
            crate::skeleton_fit::absorb(session, &name, tolerance, dry_run)
        }
        OverrideCommand::Clear { name, id } => {
            let op = clear_op(session.font(), &name, id.as_deref())?;
            let shown = planned(session, &name, &op)?;
            let mut reply = execute(session, op, dry_run)?;
            reply["overrides"] = to_value(&shown)?;
            Ok(reply)
        }
    }
}

/// The overrides of `name` as they will stand once `op` is applied, read off
/// the drawing as it stands. A dry run gives the same list as a real one.
fn planned(session: &Session<UfoStore>, name: &str, op: &Op) -> Result<Vec<OverrideState>> {
    let overrides = match op {
        Op::Batch { ops, .. } => ops.iter().find_map(|o| match o {
            Op::SetOverrides { overrides, .. } => Some(overrides.clone()),
            _ => None,
        }),
        Op::SetOverrides { overrides, .. } => Some(overrides.clone()),
        _ => None,
    }
    .ok_or_else(|| Error::new(ErrorCode::Internal, "the change sets no overrides"))?;
    let glyph = session.font().glyph(name)?;
    let planned = Glyph {
        overrides,
        ..glyph.clone()
    };
    states(session.font(), &planned)
}

/// `dx,dy` in units.
fn parse_move(text: &str) -> Result<[f64; 2]> {
    let bad = || {
        Error::new(
            ErrorCode::Validation,
            format!("`{text}` is not a move: give dx,dy in units"),
        )
        .with_hint("For example --by 8,0 moves the point 8 units to the right, --by 0,-5 down.")
    };
    let (dx, dy) = text.split_once(',').ok_or_else(bad)?;
    let dx: f64 = dx.trim().parse().map_err(|_| bad())?;
    let dy: f64 = dy.trim().parse().map_err(|_| bad())?;
    if !(dx.is_finite() && dy.is_finite()) {
        return Err(bad());
    }
    Ok([dx, dy])
}

/// Add to the reply `v` of a change the outline overrides that it dropped,
/// because it reshaped or deleted their strokes (`dropped_overrides`), with
/// a next step. `held` is every override before the change. A dry run
/// changes nothing, so it names none.
pub(crate) fn with_dropped(
    v: &mut Value,
    held: &[(String, Vec<OutlineOverride>)],
    font: &Font,
    dry_run: bool,
) -> Result<()> {
    if dry_run || held.is_empty() {
        return Ok(());
    }
    let dropped = dropped_since(held, font);
    if dropped.is_empty() {
        return Ok(());
    }
    if let Value::Object(m) = v {
        m.insert("dropped_overrides".into(), to_value(&dropped)?);
        if !m.contains_key("next_step") {
            m.insert(
                "next_step".into(),
                Value::String(
                    "The change reshaped the strokes that these overrides were anchored to, so \
                     they were dropped; undo brings both back, or add the overrides again on \
                     the new drawing with `glyph override add`."
                        .into(),
                ),
            );
        }
    }
    Ok(())
}
