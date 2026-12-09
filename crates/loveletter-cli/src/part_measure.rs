//! The parts in `glyph measure`: the ink box of each part that a glyph
//! places, and with `--against`, the same character in another face, its
//! outline split into the same parts (see `loveletter_font::part_ink`).
//! An agent that compares a layout with a reference face reads both boxes
//! in one reply, in em, instead of combining transforms in a script.

use std::path::Path;

use kurbo::BezPath;
use loveletter_font::han_evenness::{measure_han_glyph, measure_path};
use loveletter_font::part_ink::{ReferenceDrawing, part_inks, part_inks_each, reference_ink};
use loveletter_font::{Error, ErrorCode, Font, Glyph, Result};
use serde_json::{Value, json};

use crate::commands::to_value;

/// A face to measure against, read for the characters asked for.
pub(crate) struct Against {
    /// The source as `--against` named it, `font:` included.
    source: String,
    /// The face's family and style: `Hiragino Sans GB W3`.
    label: String,
    path: String,
    /// Which face of a font file, the first being 0; none for a loveletter font.
    face: Option<u32>,
    font: Font,
}

/// The hint for a source that `--against` cannot read.
const SOURCES: &str = "Name the face as `render rows` does: `font:<path>` for a built font file or another loveletter font (`font:<path>#<style>` for its style), or `font:<name>` for an installed font, as in `--against 'font:Hiragino Sans GB'`.";

/// Read the face that `spec` names, for the characters of `glyphs`.
pub(crate) fn open_against(spec: &str, glyphs: &[&Glyph], own_style: &str) -> Result<Against> {
    let spec = spec.trim();
    let value = match spec.split_once(':') {
        Some(("font", value)) => value.trim(),
        Some((kind @ ("style" | "before"), _)) => {
            return Err(Error::new(
                ErrorCode::Usage,
                format!("`--against` measures another face, and `{kind}:` names this font"),
            )
            .with_detail("against", spec)
            .with_hint(SOURCES));
        }
        _ => spec,
    };
    if value.is_empty() {
        return Err(Error::new(ErrorCode::Usage, "`--against` names no face").with_hint(SOURCES));
    }
    // A path may hold `#` itself, so a style is split off only when the
    // whole value names nothing on disk.
    let (name, style) = match value.rsplit_once('#') {
        Some((name, style)) if !Path::new(value).exists() && !style.trim().is_empty() => {
            (name.trim(), Some(style.trim()))
        }
        _ => (value, None),
    };
    // The refusal names the sources in the form that `--against` takes.
    let (found, _) = crate::compare::references(&[name.to_owned()]).map_err(|e| {
        if e.code == ErrorCode::NotFound {
            e.with_hint(SOURCES)
        } else {
            e
        }
    })?;
    let Some(reference) = found.into_iter().next() else {
        return Err(Error::new(
            ErrorCode::NotFound,
            format!("no font file and no installed font is named `{name}`"),
        )
        .with_hint(SOURCES));
    };
    if style.is_some() && !reference.loveletter {
        return Err(Error::new(
            ErrorCode::Usage,
            format!("`#{}` picks a style of a loveletter font, and `{name}` is a built font", style.unwrap_or_default()),
        )
        .with_hint("Name an installed font with its style instead, as in `font:Hiragino Sans GB W6`, or leave `#<style>` out."));
    }
    let chars: Vec<char> = glyphs
        .iter()
        .filter_map(|g| g.unicodes.first().copied())
        .collect();
    if chars.is_empty() {
        return Err(Error::new(
            ErrorCode::Usage,
            "the glyphs named have no character, so there is nothing to look up in another face",
        )
        .with_hint("Measure a glyph that has a code point (`glyph show <name>` lists its unicodes) against the face."));
    }
    let Some(loaded) = crate::compare::load(&reference, &chars, style, own_style)? else {
        let shown: String = chars.iter().collect();
        return Err(Error::new(
            ErrorCode::NotFound,
            format!("`{name}` draws none of {shown}"),
        )
        .with_hint(
            "Name a face that draws these characters, such as `font:Hiragino Sans GB` for Han.",
        ));
    };
    // A built face is named as the person named it (an installed face's
    // own name may be in another language); a loveletter font by its
    // family and style.
    let label = if reference.loveletter {
        format!(
            "{} {}",
            loaded.font.info.family, loaded.font.info.style_name
        )
    } else {
        reference.name.clone()
    };
    Ok(Against {
        source: format!("font:{value}"),
        label,
        path: reference.path.display().to_string(),
        face: (!reference.loveletter).then_some(reference.face),
        font: loaded.font,
    })
}

/// Add `parts` (and with a face, `against`) to the measures `v` of `glyph`.
pub(crate) fn add_parts(
    font: &Font,
    glyph: &Glyph,
    against: Option<&Against>,
    v: &mut Value,
) -> Result<()> {
    let drawing = match against {
        Some(a) => Some(reference_of(a, glyph)?),
        None => None,
    };
    let reference = drawing.as_ref().and_then(|(d, _)| d.as_ref());
    if !glyph.components.is_empty() {
        v["parts"] = to_value(&part_inks(font, glyph, reference)?)?;
    }
    if let (Some(a), Some((drawing, about))) = (against, drawing) {
        if let Some(their) = drawing.as_ref() {
            v["han"] = han_numbers(font, glyph, their)?;
        }
        v["against"] = summary(a, drawing.as_ref(), about, glyph);
    }
    Ok(())
}

/// Add `parts` to each row of `rows`, the measures of `glyphs` in the same
/// order, measured in parallel.
pub(crate) fn add_parts_each(font: &Font, glyphs: &[&Glyph], rows: &mut [Value]) -> Result<()> {
    for (row, parts) in rows.iter_mut().zip(part_inks_each(font, glyphs)?) {
        if !parts.is_empty() {
            row["parts"] = to_value(&parts)?;
        }
    }
    Ok(())
}

/// What the reference face says about `glyph`'s character: its drawing,
/// and the name of its glyph (or why there is none).
type Looked<'a> = (
    Option<ReferenceDrawing<'a>>,
    std::result::Result<String, String>,
);

fn reference_of<'a>(against: &'a Against, glyph: &Glyph) -> Result<Looked<'a>> {
    let Some(ch) = glyph.unicodes.first().copied() else {
        return Ok((
            None,
            Err(format!(
                "`{}` has no character to look up in {}",
                glyph.name, against.label
            )),
        ));
    };
    let Some(theirs) = against
        .font
        .glyphs
        .values()
        .find(|g| g.alternate.is_none() && g.unicodes.contains(&ch))
    else {
        return Ok((None, Err(format!("{} does not draw {ch}", against.label))));
    };
    let contours = theirs
        .outline
        .iter()
        .map(|c| c.path.to_bezpath())
        .collect::<Result<Vec<BezPath>>>()?;
    Ok((
        Some(ReferenceDrawing {
            face: &against.label,
            upm: f64::from(against.font.metrics.upm.max(1)),
            contours,
        }),
        Ok(theirs.name.clone()),
    ))
}

/// The colour numbers of the two drawings, read the same way: ours as the
/// review reads it, and the reference's with the pen that our glyph is drawn
/// with, scaled to the reference's em. Both sets are fractions of the em.
fn han_numbers(font: &Font, glyph: &Glyph, theirs: &ReferenceDrawing<'_>) -> Result<Value> {
    let pen = font.drawn_pen_of(glyph)?.width;
    let em = f64::from(font.metrics.upm.max(1));
    let mut v = json!({ "pen": pen });
    if let Some(ours) = measure_han_glyph(font, glyph)? {
        v["ours"] = to_value(&ours)?;
    }
    let mut path = BezPath::new();
    for contour in &theirs.contours {
        path.extend(contour.elements().iter().copied());
    }
    if let Some(p) = measure_path(&path, theirs.upm, pen * theirs.upm / em) {
        v["against"] = json!({
            "face_width": p.face_width,
            "face_height": p.face_height,
            "face": p.face_width * p.face_height,
            "ink": p.ink,
            "inner_space": p.inner_space,
            "boxy": p.boxy,
            "white": p.white,
        });
    }
    Ok(v)
}

/// The reply's `against`: which face, which of its glyphs, and its whole
/// ink, or why there is nothing to measure.
fn summary(
    a: &Against,
    drawing: Option<&ReferenceDrawing<'_>>,
    about: std::result::Result<String, String>,
    glyph: &Glyph,
) -> Value {
    let mut v = json!({
        "source": a.source,
        "font": a.label,
        "path": a.path,
    });
    if let Some(face) = a.face {
        v["face"] = json!(face);
    }
    match (drawing, about) {
        (_, Err(why)) => v["why"] = json!(why),
        (None, Ok(name)) => v["glyph"] = json!(name),
        (Some(drawing), Ok(name)) => {
            v["glyph"] = json!(name);
            v["units_per_em"] = json!(drawing.upm);
            v["contours"] = json!(drawing.contours.len());
            if let Some((em, units)) = reference_ink(drawing) {
                v["ink"] = json!(em);
                v["ink_units"] = json!(units);
            }
            if glyph.components.is_empty() {
                v["note"] = json!(format!(
                    "`{}` places no parts, so only the whole ink is measured",
                    glyph.name
                ));
            }
        }
    }
    v
}
