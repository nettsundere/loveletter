//! `font compare`: every character beside the same character in other
//! fonts, most different first.
//!
//! No one font draws every character that a font of many scripts draws. So
//! the person or agent names several fonts in the order to try them, and
//! each character takes the first of them that draws it. A font is a file
//! or the name of an installed font. Four measures say how different two
//! drawings are (shape, weight, proportion, size), and together they order
//! the list. A sheet shows the pairs side by side, in the same order.
//!
//! A font to compare with can also be a loveletter font (a designspace, a
//! UFO, or a folder that holds one), such as a copy of this font before a
//! change. loveletter reads it without taking its lock and writes nothing
//! into it.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use loveletter_font::{Error, ErrorCode, Font, FontStore, Result};
use loveletter_format::UfoStore;
use serde_json::{Value, json};

/// What `font compare` was asked for.
pub(crate) struct Ask<'a> {
    pub against: &'a [String],
    pub set: Option<&'a str>,
    pub top: usize,
    pub least_first: bool,
    pub sheet: Option<&'a Path>,
}

/// One font to compare with, found.
pub(crate) struct Reference {
    pub name: String,
    pub path: PathBuf,
    pub face: u32,
    /// A loveletter font rather than a built or installed one.
    pub loveletter: bool,
}

/// A reference font as read for the characters asked for.
pub(crate) struct Loaded {
    pub font: Font,
    /// The characters asked for that it draws, in the order asked.
    pub chars: Vec<char>,
    /// The style read, for a loveletter font.
    pub style: Option<String>,
}

/// Read `reference` for the characters of `wanted`; `None` when it draws
/// none of them. A built font is imported for those characters alone. A
/// loveletter font is read whole, in the style `style` when one is named,
/// else in the style named `own_style` when it has one, else in its first
/// style.
pub(crate) fn load(
    reference: &Reference,
    wanted: &[char],
    style: Option<&str>,
    own_style: &str,
) -> Result<Option<Loaded>> {
    let (font, style) = if reference.loveletter {
        let font = open_loveletter(&reference.path, style, own_style, "--against-style")?;
        let style = font.info.style_name.clone();
        (font, Some(style))
    } else {
        let bytes = std::fs::read(&reference.path).map_err(|e| {
            Error::new(
                ErrorCode::NotFound,
                format!("cannot read {}: {e}", reference.path.display()),
            )
            .with_hint("Name a font file that can be read, or an installed font by its name.")
        })?;
        // A font that maps none of the characters supplies none.
        match loveletter_compile::import_ttf(&bytes, reference.face, Some(wanted), None, None) {
            Ok(imported) => (imported.font, None),
            Err(e) if e.code == ErrorCode::Validation => return Ok(None),
            Err(e) => return Err(e),
        }
    };
    let drawn: HashSet<char> = font
        .glyphs
        .values()
        .filter(|g| g.alternate.is_none())
        .flat_map(|g| g.unicodes.iter().copied())
        .collect();
    let chars: Vec<char> = wanted
        .iter()
        .copied()
        .filter(|c| drawn.contains(c))
        .collect();
    Ok((!chars.is_empty()).then_some(Loaded { font, chars, style }))
}

/// Read the loveletter font at `path` whole: in the style `style` when one
/// is named, else in the style named `own_style` when it has one, else in
/// its first style. `flag` names the way to choose a style in the hint.
pub(crate) fn open_loveletter(
    path: &Path,
    style: Option<&str>,
    own_style: &str,
    flag: &str,
) -> Result<Font> {
    let store = match style {
        Some(name) => UfoStore::open_style(path, Some(name)).map_err(|e| {
            let hint = format!(
                "{} Name a style of {} with {flag}, or leave it out to read the style of the same name as the font's.",
                e.hint.clone().unwrap_or_default(),
                path.display()
            );
            e.with_hint(hint.trim_start().to_owned())
        })?,
        None => match UfoStore::open_style(path, Some(own_style)) {
            Ok(store) => store,
            Err(e) if e.code == ErrorCode::NotFound => UfoStore::open_style(path, None)?,
            Err(e) => return Err(e),
        },
    };
    store.load()
}

pub(crate) fn compare(font: &Font, ask: &Ask<'_>) -> Result<Value> {
    let chars = characters(font, ask.set)?;
    let (references, not_found) = references(ask.against)?;
    if references.is_empty() {
        return Err(Error::new(
            ErrorCode::NotFound,
            "none of the fonts to compare with is installed",
        )
        .with_hint(format!(
            "Name a font file or an installed font with --against. Tried: {}.",
            not_found.join(", ")
        )));
    }
    let mut remaining = chars.clone();
    // Each font that supplied characters, with its place in `references`.
    let mut theirs: Vec<(Font, usize)> = Vec::new();
    let mut rows: Vec<(loveletter_render::Difference, usize)> = Vec::new();
    let mut fonts = Vec::new();
    for (at, reference) in references.iter().enumerate() {
        if remaining.is_empty() {
            break;
        }
        let Some(Loaded {
            font: font_of_theirs,
            chars: covered,
            style,
        }) = load(reference, &remaining, None, &font.info.style_name)?
        else {
            fonts.push(json!({
                "name": reference.name,
                "path": reference.path.display().to_string(),
                "face": reference.face,
                "characters": 0,
            }));
            continue;
        };
        let measured = loveletter_render::differences(font, &font_of_theirs, &covered);
        let mut used = json!({
            "name": reference.name,
            "path": reference.path.display().to_string(),
            "face": reference.face,
            "characters": measured.len(),
        });
        if let Some(style) = style {
            used["style"] = json!(style);
        }
        fonts.push(used);
        let index = theirs.len();
        rows.extend(measured.into_iter().map(|d| (d, index)));
        theirs.push((font_of_theirs, at));
        remaining.retain(|c| !covered.contains(c));
    }
    rows.sort_by(|(a, _), (b, _)| {
        let order = b.difference.total_cmp(&a.difference);
        let order = if ask.least_first {
            order.reverse()
        } else {
            order
        };
        order.then(a.ch.cmp(&b.ch))
    });
    let median = {
        let mut all: Vec<f64> = rows.iter().map(|(d, _)| d.difference).collect();
        all.sort_by(f64::total_cmp);
        all.get(all.len() / 2).copied()
    };
    let listed: Vec<Value> = rows
        .iter()
        .take(ask.top)
        .map(|(d, i)| {
            let mut v = serde_json::to_value(d).unwrap_or(Value::Null);
            if let Value::Object(m) = &mut v {
                m.insert("reference".into(), json!(references[theirs[*i].1].name));
            }
            v
        })
        .collect();
    let mut reply = json!({
        "set": ask.set,
        "order": if ask.least_first { "least_different_first" } else { "most_different_first" },
        "fonts": fonts,
        "not_found": not_found,
        "compared": rows.len(),
        "no_reference": remaining.len(),
        "no_reference_sample": remaining.iter().take(40).collect::<String>(),
        "median": median,
        "rows": listed,
    });
    if let Some(out) = ask.sheet {
        let pairs: Vec<loveletter_render::SheetPair<'_>> = rows
            .iter()
            .take(ask.top)
            .filter_map(|(d, i)| {
                let ours = font.glyphs.get(&d.glyph)?;
                let other = &theirs[*i].0;
                let their_glyph = other.glyphs.values().find(|g| g.unicodes.contains(&d.ch))?;
                Some(loveletter_render::SheetPair {
                    ours: (font, ours),
                    theirs: (other, their_glyph),
                    difference: d.difference,
                })
            })
            .collect();
        let per_row = 8;
        let scene = loveletter_render::comparison_scene(&pairs, per_row);
        let height = 140 * pairs.len().div_ceil(per_row).max(1) as u32;
        reply["sheet"] = crate::commands::write_png(&scene, out, height, false)?;
    }
    reply["next_step"] = json!(match rows.first() {
        Some(_) if !ask.least_first && ask.sheet.is_none() => format!(
            "Look at the most different beside their references: run again with --sheet compare.png{}.",
            ask.set.map(|s| format!(" --set {s}")).unwrap_or_default()
        ),
        Some((d, _)) => format!("`glyph show {}` names the parts of the first.", d.glyph),
        None =>
            "No character was compared: name fonts that draw the font's characters with --against."
                .to_owned(),
    });
    Ok(reply)
}

/// The characters of a set that the font draws: the font's own, or those
/// of a template or a script. `font compare` and `font legibility` take them.
pub(crate) fn characters(font: &Font, set: Option<&str>) -> Result<Vec<char>> {
    let mut drawn: Vec<char> = font
        .ordered_glyphs()
        .filter(|g| g.alternate.is_none())
        .flat_map(|g| g.unicodes.iter().copied())
        .filter(|c| !c.is_whitespace())
        .collect();
    drawn.sort_unstable();
    drawn.dedup();
    let chars: Vec<char> = match set {
        None => drawn,
        Some(name) => {
            let names = loveletter_font::template::summaries()?;
            if names.iter().any(|t| t.name == name) {
                let template = loveletter_font::template::builtin(name)?;
                let wanted: std::collections::HashSet<char> = template
                    .glyphs
                    .iter()
                    .flat_map(|g| g.unicodes.iter().copied())
                    .collect();
                drawn.into_iter().filter(|c| wanted.contains(c)).collect()
            } else {
                drawn
                    .into_iter()
                    .filter(|c| loveletter_font::score::script_of_char(*c) == Some(name))
                    .collect()
            }
        }
    };
    if chars.is_empty() {
        return Err(Error::new(
            ErrorCode::Validation,
            match set {
                Some(s) => format!("the font draws no character of `{s}`"),
                None => "the font draws no character to compare".into(),
            },
        )
        .with_hint(
            "Name a template (`template list`) or a script (`font coverage` names them) that the font draws with --set.",
        ));
    }
    Ok(chars)
}

/// The fonts to compare with, in order, and the names that were not found.
/// A named font that is not installed, or whose outlines loveletter cannot
/// read, is an error; such a default one is skipped.
pub(crate) fn references(against: &[String]) -> Result<(Vec<Reference>, Vec<String>)> {
    let defaults = against.is_empty();
    let asked: Vec<String> = if defaults {
        loveletter_compile::installed_copies::COMPARE_FONTS
            .iter()
            .map(|s| (*s).to_owned())
            .collect()
    } else {
        against.to_vec()
    };
    // The names that are no file and no loveletter font go to the platform
    // in one question, so that its font service is asked once.
    let by_name = |name: &String| {
        let path = Path::new(name);
        !is_loveletter_font(path) && !path.is_file()
    };
    let names: Vec<String> = asked.iter().filter(|n| by_name(n)).cloned().collect();
    let mut installed = loveletter_compile::installed_copies::find_installed(&names).into_iter();
    let mut found = Vec::new();
    let mut not_found = Vec::new();
    for name in asked {
        let path = PathBuf::from(&name);
        let stem = || {
            path.file_stem()
                .map_or(name.clone(), |s| s.to_string_lossy().into_owned())
        };
        if is_loveletter_font(&path) {
            // A folder or designspace that holds no font says so here, with
            // its own hint.
            UfoStore::open(&path)?;
            found.push(Reference {
                name: stem(),
                path,
                face: 0,
                loveletter: true,
            });
            continue;
        }
        let reference = if by_name(&name) {
            match installed.next().flatten() {
                Some(face) => Reference {
                    name: name.clone(),
                    path: PathBuf::from(&face.path),
                    face: face.face,
                    loveletter: false,
                },
                None if defaults => {
                    not_found.push(name);
                    continue;
                }
                None => {
                    return Err(Error::new(
                        ErrorCode::NotFound,
                        format!("no font file and no installed font is named `{name}`"),
                    )
                    .with_hint(
                        "Give a font file's path, a loveletter font (a .designspace, a .ufo, or a folder that holds one), or an installed font's family name as Font Book or fc-list shows it (`Hiragino Sans GB`).",
                    ));
                }
            }
        } else {
            Reference {
                name: stem(),
                path,
                face: 0,
                loveletter: false,
            }
        };
        match outlines_unread(&name, &reference) {
            None => found.push(reference),
            Some(_) if defaults => not_found.push(name),
            Some(e) => return Err(e),
        }
    }
    Ok((found, not_found))
}

/// The refusal for a built font whose outlines loveletter cannot read, with
/// the table that holds them; `None` when loveletter can read them. A
/// reference that supplied no character would not say why.
fn outlines_unread(name: &str, reference: &Reference) -> Option<Error> {
    let tables =
        loveletter_compile::installed_copies::unreadable_outlines(&reference.path, reference.face)?;
    let kept = match tables.as_slice() {
        [] => "holds no outlines in a `glyf` or `CFF` table".to_owned(),
        [table] => format!("keeps its drawings in the `{table}` table"),
        tables => format!(
            "keeps its drawings in the {} tables",
            tables
                .iter()
                .map(|t| format!("`{t}`"))
                .collect::<Vec<_>>()
                .join(" and ")
        ),
    };
    Some(
        Error::new(
            ErrorCode::Format,
            format!(
                "loveletter cannot read the outlines of `{name}`: face {} of {} {kept}",
                reference.face,
                reference.path.display()
            ),
        )
        .with_detail("path", reference.path.display().to_string())
        .with_detail("face", reference.face)
        .with_hint("Name another font that draws the same characters, such as `Hiragino Sans GB`."),
    )
}

/// Whether `path` names a loveletter font: a designspace, a UFO, or a folder.
fn is_loveletter_font(path: &Path) -> bool {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    ext.eq_ignore_ascii_case("designspace") || ext.eq_ignore_ascii_case("ufo") || path.is_dir()
}
