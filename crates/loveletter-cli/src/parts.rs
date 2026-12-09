//! Parts and look-alikes: the CLI half of glyphs that are built from other
//! glyphs. The ops come from the font crate (`loveletter_font::parts`,
//! `loveletter_font::look_alikes`), so the apps make exactly the same ops.

use loveletter_font::look_alikes::link_look_alikes;
use loveletter_font::parts::{add_part_op, detach_op, link_op, part_drawings, remove_part_op};
use loveletter_font::{Font, Glyph, Result, Session};
use loveletter_format::UfoStore;
use serde_json::{Value, json};

use crate::commands::execute;
use crate::marks::point_arg;

/// `font link-lookalikes`: link every look-alike that is drawn like its Latin
/// letter, in one undo step, and report which were left alone and why.
pub(crate) fn link_lookalikes(session: &mut Session<UfoStore>, dry_run: bool) -> Result<Value> {
    let found = link_look_alikes(session.font())?;
    let reply = match found.op {
        Some(op) => execute(session, op, dry_run)?,
        None => Value::Null,
    };
    Ok(json!({
        "linked": found.linked,
        "already": found.already,
        "different": found.different,
        "reply": reply,
    }))
}

/// `glyph link <name> --to <source>`.
pub(crate) fn link(
    session: &mut Session<UfoStore>,
    name: &str,
    to: &str,
    dry_run: bool,
) -> Result<Value> {
    let (op, link) = link_op(session.font(), name, to)?;
    let reply = execute(session, op, dry_run)?;
    Ok(json!({ "link": link, "reply": reply }))
}

/// `glyph detach <name> [--part <part>]`.
pub(crate) fn detach(
    session: &mut Session<UfoStore>,
    name: &str,
    part: Option<&str>,
    dry_run: bool,
) -> Result<Value> {
    let op = detach_op(session.font(), name, part)?;
    execute(session, op, dry_run)
}

/// `glyph add-part <name> <part> --at x,y --scale --rotate`.
pub(crate) fn add_part(
    session: &mut Session<UfoStore>,
    name: &str,
    part: &str,
    at: Option<&str>,
    scale: f64,
    rotate: f64,
    dry_run: bool,
) -> Result<Value> {
    let at = match at {
        Some(at) => point_arg(at)?,
        None => (0.0, 0.0),
    };
    let op = add_part_op(session.font(), name, part, at, scale, rotate)?;
    let reply = execute(session, op, dry_run)?;
    Ok(with_part_drawings(session.font(), reply))
}

/// A reply that carries the glyph after a change, with how each of its parts
/// is drawn beside it (`parts`), as `glyph show` reports it. An agent that
/// squeezes a part then sees that it is drawn from its skeleton at the weight
/// of the font.
pub(crate) fn with_part_drawings(font: &Font, mut reply: Value) -> Value {
    let glyph = reply
        .get("glyph")
        .and_then(|g| serde_json::from_value::<Glyph>(g.clone()).ok());
    if let Some(glyph) = glyph
        && !glyph.components.is_empty()
        && let Value::Object(m) = &mut reply
        && let Ok(parts) = serde_json::to_value(part_drawings(font, &glyph))
    {
        m.insert("parts".into(), parts);
    }
    reply
}

/// `glyph remove-part <name> <part>`.
pub(crate) fn remove_part(
    session: &mut Session<UfoStore>,
    name: &str,
    part: &str,
    dry_run: bool,
) -> Result<Value> {
    let op = remove_part_op(session.font(), name, part)?;
    execute(session, op, dry_run)
}
