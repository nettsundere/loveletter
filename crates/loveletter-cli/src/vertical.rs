//! `font vertical on|off`: add vertical setting to the font, or remove it.
//! The font crate derives the forms and reports what it did
//! ([`loveletter_font::vertical`]). This module applies the change as one
//! undo step. It replies with the forms and the metrics that the built font
//! will carry.

use loveletter_font::vertical::{form_kind, vertical_off_op, vertical_on_op};
use loveletter_font::{AlternateFeature, Font, Result, Session};
use loveletter_format::UfoStore;
use serde_json::{Value, json};

use crate::commands::{execute, to_value};

pub(crate) fn vertical(session: &mut Session<UfoStore>, on: bool, dry_run: bool) -> Result<Value> {
    let (op, change) = if on {
        vertical_on_op(session.font())?
    } else {
        vertical_off_op(session.font())
    };
    // Already in that state: nothing to apply, and no undo step.
    let reply = match op {
        Some(op) => execute(session, op, dry_run)?,
        None => Value::Null,
    };
    let mut v = to_value(&change)?;
    if let Value::Object(m) = &mut v {
        m.insert("forms".into(), forms(session.font()));
        m.insert("reply".into(), reply);
        let hint = if on {
            "Build the font to carry vhea, vmtx and `vert` (`font build`); `render text --vertical` and `shape --vertical` set a column with the forms."
        } else {
            "`font vertical on` derives the forms and the metrics again."
        };
        m.insert("hint".into(), json!(hint));
    }
    Ok(v)
}

/// Every vertical form that the font holds now: the form, the glyph that it
/// stands for, and how it differs from that glyph.
fn forms(font: &Font) -> Value {
    let rows: Vec<Value> = font
        .ordered_glyphs()
        .filter_map(|g| {
            let alternate = g.alternate.as_ref()?;
            if alternate.feature != AlternateFeature::Vert {
                return None;
            }
            let kind = font.glyphs.get(&alternate.of).and_then(form_kind);
            Some(json!({
                "glyph": g.name,
                "of": alternate.of,
                "kind": kind,
                "derived": loveletter_font::vertical::is_derived_form(g),
            }))
        })
        .collect();
    json!(rows)
}

/// `font proportional on|off`: derive every proportional advance, or take
/// them away, as one undo step, and reply with each glyph's.
pub(crate) fn proportional(
    session: &mut Session<UfoStore>,
    on: bool,
    dry_run: bool,
) -> Result<Value> {
    let (op, change) = if on {
        loveletter_font::proportional::proportional_on_op(session.font())?
    } else {
        loveletter_font::proportional::proportional_off_op(session.font())
    };
    let reply = match op {
        Some(op) => execute(session, op, dry_run)?,
        None => Value::Null,
    };
    let mut v = to_value(&change)?;
    if let Value::Object(m) = &mut v {
        m.insert("reply".into(), reply);
        let hint = if !on {
            "`font proportional on` derives them again."
        } else if session.font().vertical {
            "Build the font to carry `palt` and `vpal` (`font build`); `shape <text> --features palt` sets a line with them, `shape <text> --vertical --features vpal` a column."
        } else {
            "Build the font to carry `palt` (`font build`); `shape <text> --features palt` sets a line with it. `font vertical on` adds `vpal` for a column."
        };
        m.insert("hint".into(), json!(hint));
    }
    Ok(v)
}

/// `kern auto --vertical`: kern every pair that a column sets, as one undo
/// step, and reply with what the run measured and kerned.
pub(crate) fn kern_vertical(session: &mut Session<UfoStore>, dry_run: bool) -> Result<Value> {
    let (op, report) = loveletter_font::vertical_kerning::auto_kern_op(session.font())?;
    let reply = match op {
        Some(op) => execute(session, op, dry_run)?,
        None => Value::Null,
    };
    let mut v = to_value(&report)?;
    if let Value::Object(m) = &mut v {
        m.insert("reply".into(), reply);
        m.insert(
            "hint".into(),
            json!("Build the font to carry `vkrn` (`font build`): `shape <text> --vertical --features vkrn` sets a column with it, `--features vpal,vkrn` the proportional column it was measured in; `layout --vertical` and `render text --vertical` set it as a text engine with kerning on does."),
        );
    }
    Ok(v)
}

/// `layout <text> --vertical`: the column that a text sets, top to bottom.
/// Each glyph comes with three values:
/// - the top of its cell, in font units down from the column's top (so 0,
///   and then negative);
/// - its vertical advance;
/// - the vertical kern between it and the glyph above.
pub(crate) fn column_reply(
    font: &Font,
    text: &str,
    features: &[AlternateFeature],
    language: Option<&str>,
) -> Result<Value> {
    let on = loveletter_font::vertical_kerning::with_vert(features);
    let layout = loveletter_font::layout_text_in(font, text, &on, language);
    let (cells, length) = loveletter_font::vertical_kerning::column_cells(font, &layout);
    let em = loveletter_font::vertical_metrics(font).advance;
    let glyphs: Vec<Value> = layout
        .glyphs
        .iter()
        .zip(&cells)
        .map(|(p, (top, kern))| {
            let advance = if p.advance > 0.0 { em } else { 0.0 };
            json!({
                "char": p.ch,
                "glyph": p.glyph,
                "y": top,
                "vertical_advance": advance,
                "vertical_kern": kern,
            })
        })
        .collect();
    Ok(json!({
        "text": layout.text,
        "vertical": true,
        "length": length,
        "missing": layout.missing,
        "layout_sha": loveletter_render::column_sha(font, &layout),
        "vertical_pairs": loveletter_font::vertical_kerning::column_pairs(font, &layout),
        "glyphs": glyphs,
    }))
}

/// `kern set <upper> <lower> <value> --vertical`: kern a column pair by
/// hand, as one undo step; `kern auto --vertical` keeps it.
pub(crate) fn kern_set(
    session: &mut Session<UfoStore>,
    upper: &str,
    lower: &str,
    value: f64,
    dry_run: bool,
) -> Result<Value> {
    let (op, (upper, lower)) =
        loveletter_font::vertical_kerning::hand_set_op(session.font(), upper, lower, value)?;
    let reply = execute(session, op, dry_run)?;
    Ok(json!({
        "upper": upper,
        "lower": lower,
        "value": value,
        "by_hand": true,
        "reply": reply,
    }))
}

/// `kern delete <upper> <lower> --vertical`, as one undo step. A pair set by
/// hand goes back to the measured value. A measured pair is held at 0 by
/// hand.
pub(crate) fn kern_delete(
    session: &mut Session<UfoStore>,
    upper: &str,
    lower: &str,
    dry_run: bool,
) -> Result<Value> {
    use loveletter_font::vertical_kerning::{VerticalClear, clear_op, kern_down};
    let Some((op, cleared, (upper, lower))) = clear_op(session.font(), upper, lower)? else {
        return Ok(json!({
            "reply": "unchanged",
            "note": "the column does not kern this pair: nothing to clear. `kern list --vertical` lists the pairs it kerns.",
        }));
    };
    let reply = execute(session, op, dry_run)?;
    let font = session.font();
    let mut v = json!({
        "upper": upper,
        "lower": lower,
        "cleared": cleared,
        "value": kern_down(font, &upper, &lower),
        "by_hand": font.vertically_kerned_by_hand(&upper, &lower),
        "reply": reply,
    });
    if cleared == VerticalClear::HeldAtZero {
        v["note"] = json!(
            "the measure kerned this pair; it now stays at 0 by hand, which `kern auto --vertical` keeps. Run `kern delete --vertical` again to hand it back to the measure."
        );
    }
    Ok(v)
}

/// `kern get <upper> <lower> --vertical`: the column pair's kern and
/// whether it was set by hand.
pub(crate) fn kern_get(font: &Font, upper: &str, lower: &str) -> Result<Value> {
    use loveletter_font::vertical_kerning::{column_side, kern_down};
    let (upper, lower) = (column_side(font, upper)?, column_side(font, lower)?);
    let value = font
        .vertical_kerning
        .get(&upper)
        .and_then(|row| row.get(&lower))
        .copied();
    Ok(json!({
        "upper": upper,
        "lower": lower,
        "value": value,
        "effective": kern_down(font, &upper, &lower),
        "by_hand": font.vertically_kerned_by_hand(&upper, &lower),
    }))
}

/// `kern list --vertical`: every column pair, the glyph above first. Each
/// pair shows whether it was set by hand, and the reply shows whether the
/// table is up to date with the drawings.
pub(crate) fn kern_list(font: &Font) -> Value {
    let pairs: Vec<Value> = font
        .vertical_kerning
        .iter()
        .flat_map(|(upper, row)| {
            row.iter().map(move |(lower, value)| {
                json!({
                    "upper": upper,
                    "lower": lower,
                    "value": value,
                    "by_hand": font.vertically_kerned_by_hand(upper, lower),
                })
            })
        })
        .collect();
    json!({
        "vertical": font.vertical,
        "follows": loveletter_font::vertical_kerning::follows(font),
        "by_hand": loveletter_font::vertical_kerning::hand_pairs(font),
        "pairs": pairs,
    })
}
