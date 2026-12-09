//! `glyph show`: glyphs in full, one, several or all, each with every
//! setting that an op can store on it. The fields come from the glyph model
//! itself (its JSON Schema). A setting added to the model is therefore shown
//! without anyone having to remember it. A setting left at its default is
//! shown with its default value instead of being left out.

use std::collections::HashMap;
use std::sync::OnceLock;

use loveletter_font::dependents::Dependent;

use loveletter_font::{Error, ErrorCode, Font, Glyph, Result, Session};
use loveletter_format::UfoStore;
use serde_json::{Map, Value, json};

use crate::commands::family_first_style;

pub(crate) fn glyph_show(
    session: &Session<UfoStore>,
    names: &[String],
    all: bool,
    fields: Option<&[String]>,
) -> Result<Value> {
    let font = session.font();
    // A name that the font lacks does not lose the reply for the others: it
    // goes into `not_found`. Only a call that finds none of its names fails.
    let mut not_found: Vec<&str> = Vec::new();
    let glyphs: Vec<&Glyph> = if all {
        font.ordered_glyphs().collect()
    } else {
        let mut found = Vec::new();
        for name in names {
            match font.glyphs.get(name) {
                Some(g) => found.push(g),
                None => not_found.push(name),
            }
        }
        match not_found.as_slice() {
            [one] if found.is_empty() => return Err(loveletter_font::glyph_not_found(one)),
            [_, ..] if found.is_empty() => return Err(none_found(&not_found)),
            _ => found,
        }
    };
    if let Some(fields) = fields {
        known_fields(fields)?;
    }
    // In a family, each glyph's reply reports whether this style draws it its own way.
    let family = family_first_style(session)?;
    // The glyphs built on each glyph, read once for all of them.
    let wanted = fields.is_none_or(|f| f.iter().any(|k| k == "used_by"));
    let mut users: HashMap<String, Vec<Dependent>> = HashMap::new();
    if wanted {
        for d in loveletter_font::dependents::all_references(font) {
            if d.glyph != d.on {
                users.entry(d.on.clone()).or_default().push(d);
            }
        }
    }
    let rows = glyphs
        .iter()
        .map(|g| shown(font, g, family.as_ref(), fields, &users))
        .collect::<Result<Vec<_>>>()?;
    match rows.as_slice() {
        [one] if !all && names.len() == 1 => Ok(one.clone()),
        _ if not_found.is_empty() => Ok(json!({ "glyphs": rows })),
        _ => Ok(json!({ "glyphs": rows, "not_found": not_found })),
    }
}

/// How many missing names the message of [`none_found`] lists.
const NAMED_IN_MESSAGE: usize = 6;

/// The error for a call that named several glyphs and found none of them.
/// `details.not_found` lists every name.
fn none_found(names: &[&str]) -> Error {
    let shown: Vec<String> = names
        .iter()
        .take(NAMED_IN_MESSAGE)
        .map(|n| format!("`{n}`"))
        .collect();
    let more = names.len() - shown.len();
    let list = if more > 0 {
        format!("{} and {more} more", shown.join(", "))
    } else {
        shown.join(", ")
    };
    Error::new(
        ErrorCode::NotFound,
        format!("none of the {} glyphs named exists: {list}", names.len()),
    )
    .with_detail("not_found", names.to_vec())
    .with_hint("Run `glyph list` to see the glyphs in this font.")
}

/// One glyph's reply: the glyph with every setting and the pen that it is
/// drawn with, and its stroke ends beside it. In a family, the reply also
/// reports whether this style draws the glyph its own way.
fn shown(
    font: &Font,
    g: &Glyph,
    family: Option<&Font>,
    fields: Option<&[String]>,
    users: &HashMap<String, Vec<Dependent>>,
) -> Result<Value> {
    let mut glyph = with_every_setting(g)?;
    glyph.insert("effective_pen".into(), to_value(&font.pen_of(g))?);
    let keep = |key: &str| fields.is_none_or(|f| key == "name" || f.iter().any(|k| k == key));
    glyph.retain(|key, _| keep(key));
    let mut reply = json!({ "glyph": glyph });
    // Each stroke end as it is drawn, and which setting chose it: the stroke,
    // the font's default or its serif rule. The ends go beside the glyph, not
    // in it, so that `glyph restore` still accepts the glyph object.
    if !g.strokes.is_empty() && keep("terminals") {
        let ends = loveletter_font::stroke_ends(g, font.style_of(g), &font.metrics)?;
        reply["terminals"] = to_value(&ends)?;
    }
    // The face in which the glyph's Han strokes are drawn (sans, song or kai).
    // The pen that draws the glyph sets the face, so a glyph with its own pen
    // may differ from the font.
    if g.strokes.iter().any(|s| s.role.is_han()) && keep("han_style") {
        let style = loveletter_font::stroke_role::han_style(&font.pen_of(g));
        reply["han_style"] = to_value(&style)?;
    }
    // How each part is drawn: its skeleton with this glyph's pen, or its
    // outline placed as it is (see `loveletter_font::parts::part_drawn`).
    if !g.components.is_empty() && keep("parts") {
        reply["parts"] = to_value(&loveletter_font::parts::part_drawings(font, g))?;
    }
    // The marks drawn into a baked outline, each with the anchor that moves
    // it (`glyph set-anchors`). loveletter reads them off the shapes.
    if keep("baked_marks") {
        let marks = loveletter_font::mark_seating::baked_marks(g);
        if !marks.is_empty() {
            reply["baked_marks"] = to_value(&marks)?;
        }
    }
    // Regional forms: the glyph that this glyph is a form of (for the Japanese
    // 直 that is `uni76F4`, `ja`), and the forms that a base has. The base does
    // not store its forms, so they are found by reading the font.
    if keep("locale_form_of")
        && let Some(form) = loveletter_font::locale_forms::form_of(font, &g.name)
    {
        reply["locale_form_of"] = to_value(&form)?;
    }
    if keep("locale_forms") {
        let forms = loveletter_font::locale_forms::forms_of(font, &g.name);
        if !forms.is_empty() {
            reply["locale_forms"] = to_value(&forms)?;
        }
    }
    // Where each outline override lands in the drawing as it stands, and
    // which ones are stale (`glyph override list` gives the same rows).
    if !g.overrides.is_empty() && keep("override_states") {
        reply["override_states"] = to_value(&loveletter_font::outline_overrides::states(font, g)?)?;
    }
    // The glyphs built on this one (the characters that place a part, its
    // position forms, its alternates), so that a person who redraws a part
    // knows which characters to read again.
    if keep("used_by")
        && let Some(by) = users.get(&g.name)
    {
        reply["used_by"] = to_value(by)?;
    }
    if let Some(default) = family {
        let overridden = default
            .glyphs
            .get(&g.name)
            .is_none_or(|family| !loveletter_font::family::follows_family(font, family, g));
        reply["style"] = json!(font.info.style_name);
        reply["overridden"] = json!(overridden);
    }
    Ok(reply)
}

/// The glyph as JSON with every field of the model present. The stored form
/// leaves out a field while it holds its default (no pen scale, no ligature,
/// not joining). Here that field is filled in with the default.
fn with_every_setting(g: &Glyph) -> Result<Map<String, Value>> {
    let Value::Object(mut glyph) = to_value(g)? else {
        return Err(Error::new(
            ErrorCode::Internal,
            "a glyph is not a JSON object",
        ));
    };
    for (key, unset) in unset_values() {
        glyph.entry(key.clone()).or_insert_with(|| unset.clone());
    }
    Ok(glyph)
}

/// Each field of the glyph model that the stored form leaves out at its
/// default, with that default as JSON. The fields come from the model's
/// schema. Each default is checked by reading it back into a glyph, which
/// must equal a blank glyph.
fn unset_values() -> &'static Map<String, Value> {
    static UNSET: OnceLock<Map<String, Value>> = OnceLock::new();
    UNSET.get_or_init(|| {
        let schema = serde_json::to_value(schemars::schema_for!(Glyph)).unwrap_or_default();
        let blank = Glyph::new("a", Vec::new(), 0.0);
        let Ok(Value::Object(stored)) = serde_json::to_value(&blank) else {
            return Map::new();
        };
        let mut unset = Map::new();
        let Some(properties) = schema.get("properties").and_then(Value::as_object) else {
            return unset;
        };
        for (key, property) in properties {
            if stored.contains_key(key) {
                continue;
            }
            let mut candidates = vec![json!(null), json!([]), json!(false), json!({}), json!(0)];
            candidates.extend(
                strings_in(property, &schema, 0)
                    .into_iter()
                    .map(Value::String),
            );
            let reads_back = |candidate: &Value| {
                let mut with = stored.clone();
                with.insert(key.clone(), candidate.clone());
                serde_json::from_value::<Glyph>(Value::Object(with)).is_ok_and(|g| g == blank)
            };
            if let Some(value) = candidates.into_iter().find(|c| reads_back(c)) {
                unset.insert(key.clone(), value);
            }
        }
        unset
    })
}

/// The string constants a schema allows (an enum's values), following
/// references into the schema's definitions.
fn strings_in(schema: &Value, root: &Value, depth: usize) -> Vec<String> {
    if depth > 4 {
        return Vec::new();
    }
    match schema {
        Value::Object(m) => {
            let mut out: Vec<String> = Vec::new();
            if let Some(Value::String(c)) = m.get("const") {
                out.push(c.clone());
            }
            if let Some(Value::Array(values)) = m.get("enum") {
                out.extend(values.iter().filter_map(|v| v.as_str().map(str::to_owned)));
            }
            if let Some(target) = m.get("$ref").and_then(Value::as_str) {
                let name = target.rsplit('/').next().unwrap_or_default();
                if let Some(def) = root.get("$defs").and_then(|d| d.get(name)) {
                    out.extend(strings_in(def, root, depth + 1));
                }
            }
            for key in ["oneOf", "anyOf", "allOf"] {
                if let Some(Value::Array(parts)) = m.get(key) {
                    for part in parts {
                        out.extend(strings_in(part, root, depth + 1));
                    }
                }
            }
            out
        }
        _ => Vec::new(),
    }
}

/// The glyphs that `glyph restore` puts back, read from what `glyph show`
/// printed. The input may be the whole reply, the reply's result, or the glyph
/// object, for one glyph or several (`--all`). What `glyph show` adds beside a
/// glyph (its stroke ends, its parts) is skipped. The pen that it derives
/// inside the glyph (`effective_pen`) must be the pen that draws the glyph
/// here. A different `effective_pen` is refused rather than quietly dropped,
/// because the pen is set through `pen` and `pen_scale`.
pub(crate) fn restorable(font: &Font, shown: Value) -> Result<Vec<Glyph>> {
    let mut shown = shown;
    if shown.get("ok").is_some()
        && let Some(result) = shown.get_mut("result")
    {
        shown = result.take();
    }
    let objects = match shown {
        Value::Object(mut reply) if !reply.contains_key("name") => {
            if let Some(Value::Array(glyphs)) = reply.remove("glyphs") {
                glyphs
                    .into_iter()
                    .map(|mut row| match row.get_mut("glyph") {
                        Some(glyph) => glyph.take(),
                        None => row,
                    })
                    .collect()
            } else if let Some(glyph) = reply.remove("glyph") {
                vec![glyph]
            } else {
                vec![Value::Object(reply)]
            }
        }
        other => vec![other],
    };
    objects
        .into_iter()
        .map(|object| restorable_glyph(font, object))
        .collect()
}

fn restorable_glyph(font: &Font, object: Value) -> Result<Glyph> {
    let mut object = object;
    let effective = object
        .as_object_mut()
        .and_then(|o| o.remove("effective_pen"));
    let glyph: Glyph = serde_json::from_value(object).map_err(|e| {
        Error::new(ErrorCode::Validation, format!("glyph is not valid JSON: {e}")).with_hint(
            "Pass a glyph as `glyph show` prints it, inline, as @file or as - for stdin; `loveletter schema` shows the exact shape.",
        )
    })?;
    if let Some(effective) = effective
        && effective != to_value(&font.pen_of(&glyph))?
    {
        return Err(Error::new(
            ErrorCode::Validation,
            format!(
                "`effective_pen` of `{}` is not the pen it would be drawn with here",
                glyph.name
            ),
        )
        .with_detail("glyph", glyph.name.as_str())
        .with_hint(
            "It is read off the glyph's `pen` and `pen_scale` and the font's style, never set: change `pen` or `pen_scale` instead, or leave `effective_pen` out.",
        ));
    }
    Ok(glyph)
}

/// Refuse a field that no glyph has, and name the fields that exist.
fn known_fields(fields: &[String]) -> Result<()> {
    let mut known: Vec<String> = with_every_setting(&Glyph::new("a", Vec::new(), 0.0))?
        .keys()
        .cloned()
        .collect();
    known.extend([
        "effective_pen".to_owned(),
        "terminals".to_owned(),
        "han_style".to_owned(),
        "parts".to_owned(),
        "baked_marks".to_owned(),
        "locale_form_of".to_owned(),
        "locale_forms".to_owned(),
        "used_by".to_owned(),
        "override_states".to_owned(),
    ]);
    if let Some(bad) = fields.iter().find(|f| !known.contains(f)) {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("`{bad}` is not a field of a glyph"),
        )
        .with_detail("field", bad.as_str())
        .with_detail("fields", known.join(","))
        .with_hint(format!("Name any of: {}.", known.join(", "))));
    }
    Ok(())
}

fn to_value<T: serde::Serialize>(v: &T) -> Result<Value> {
    serde_json::to_value(v).map_err(|e| Error::new(ErrorCode::Internal, e.to_string()))
}
