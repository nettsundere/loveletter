//! `render rows`: the same text set in labelled rows, one per source, in one
//! picture. A source is a style of the font, the open style as it stood some
//! changes ago, another loveletter font, or a built or installed font. The
//! rows are drawn by the code that draws `render text --against`, every row
//! at the same size, so that a change can be judged beside what it replaced
//! and beside the fonts that it should look like.
//!
//! The apps' Compare Text window runs this command and shows its picture.

use std::borrow::Cow;
use std::path::{Path, PathBuf};

use loveletter_font::session::Session;
use loveletter_font::{AlternateFeature, Error, ErrorCode, Font, FontStore, Layout, Result};
use loveletter_format::UfoStore;
use loveletter_render::{
    ProofRow, Scene, SceneOptions, break_lines, ink_frame, layouts_sha, natural_line_height,
    placement, rows_scene,
};
use schemars::JsonSchema;
use serde::Serialize;

use crate::render_text::write_scaled_png;

/// What `render rows` was asked for.
pub(crate) struct RowsAsk<'a> {
    pub text: &'a str,
    /// The sources as `--row` names them, top to bottom.
    pub rows: &'a [String],
    pub out: &'a Path,
    /// Pixels per em, the same for every row.
    pub size: f64,
    /// Where the lines wrap, in pixels.
    pub width: Option<f64>,
    /// Baseline to baseline within a row, in ems.
    pub line_height: Option<f64>,
    pub features: &'a [AlternateFeature],
    pub language: Option<&'a str>,
}

/// What `render rows` replies.
#[derive(Debug, Serialize, JsonSchema)]
pub struct TextRows {
    /// The picture: one captioned row per source, top to bottom.
    pub path: String,
    pub width: u32,
    pub height: u32,
    pub sha256: String,
    pub text: String,
    /// Pixels per em, the same for every row.
    pub size: f64,
    /// The rows, top to bottom, in the order named.
    pub rows: Vec<TextRow>,
    /// The font that the captions are set in.
    pub captions_in: String,
    /// How the picture darkens text: `core_text` on macOS, `linear`
    /// elsewhere, as `render text --size` darkens it.
    pub smoothing: String,
    pub next_step: String,
}

/// One row of `render rows`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct TextRow {
    /// The source as `--row` takes it: `style:Bold`, `before:3`,
    /// `font:<path or name>`, `font:<path>#Bold`, and `=` with the caption
    /// when one was given (`font:<path>=before`).
    pub source: String,
    /// The caption over the row: the one given after `=`, else the style,
    /// how many changes ago, or another font's name. A font on disk is also
    /// named by the last part of its place: the folder of a loveletter font
    /// (`Demo Regular (before)`), the file of a built one. Rows of the same
    /// font take as many parts as it takes to tell them apart.
    pub label: String,
    pub kind: RowKind,
    /// The style that a loveletter font was read in.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    /// For the font as it stood some changes ago: how many changes were
    /// taken back. It is fewer than asked when the history is shorter.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub changes_back: Option<usize>,
    /// Where the row was read from: a style's UFO, another font's
    /// designspace or UFO, or a built font's file.
    pub path: String,
    /// Which face of a built font's file, the first being 0.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub face: Option<u32>,
    /// The digest of what the row drew: its glyphs, where they stand and
    /// their outlines. `render text` gives the same digest for the same
    /// line in the same font.
    pub layout_sha: String,
    /// The row's lines, top to bottom.
    pub lines: Vec<RowLine>,
    /// The characters of the text that the source does not draw.
    pub missing: String,
}

/// What kind of source a row was set in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RowKind {
    /// A style of the open font, as it is now.
    Style,
    /// The open style as it stood some changes ago.
    Before,
    /// Another loveletter font: a designspace, a UFO or a folder.
    Loveletter,
    /// A built font file or an installed font.
    Built,
}

/// One line of a row.
#[derive(Debug, Serialize, JsonSchema)]
pub struct RowLine {
    pub text: String,
    /// The line's width in the row font's own units.
    pub width: f64,
    /// Where the baseline falls in the picture, in pixels from the top.
    pub baseline_px: f64,
}

/// A row as `--row` names it: its source, and the caption that the person
/// gave after `=`, if any.
#[derive(Debug, Clone, PartialEq)]
struct Row {
    source: Source,
    caption: Option<String>,
}

impl Row {
    /// A row's source, then `=` and a caption when the person gave one, as
    /// in `font:copy/Demo.designspace=before`. A path may hold `=` itself,
    /// so a caption is split off only when the whole text names nothing on
    /// disk.
    fn parse(text: &str) -> Result<Self> {
        let text = text.trim();
        let on_disk = text
            .split_once(':')
            .is_some_and(|(_, value)| Path::new(value.trim()).exists());
        match text.rsplit_once('=') {
            Some((body, caption)) if !on_disk => {
                let caption = caption.trim();
                if caption.is_empty() {
                    return Err(Error::new(
                        ErrorCode::Validation,
                        format!("`{text}` gives no caption after `=`"),
                    )
                    .with_detail("row", text)
                    .with_hint("Write the caption after `=`, as in `--row font:copy/Demo.designspace=before`, or leave `=` out for the caption that loveletter writes."));
                }
                Ok(Row {
                    source: Source::parse(body)?,
                    caption: Some(caption.to_owned()),
                })
            }
            _ => Ok(Row {
                source: Source::parse(text)?,
                caption: None,
            }),
        }
    }
}

/// A row's source, as `--row` names it.
#[derive(Debug, Clone, PartialEq)]
enum Source {
    /// A style of the open font; `None` is the open style.
    Style(Option<String>),
    /// The open style this many changes ago.
    Before(usize),
    /// Another font: a loveletter font (in a style), a built font file, or
    /// an installed font by name.
    Font { name: String, style: Option<String> },
}

impl Source {
    fn parse(text: &str) -> Result<Self> {
        let text = text.trim();
        let (kind, value) = match text.split_once(':') {
            Some((kind, value)) => (kind.trim(), Some(value.trim())),
            None => (text, None),
        };
        match (kind, value) {
            ("style", None) => Ok(Source::Style(None)),
            ("style", Some(name)) if !name.is_empty() => Ok(Source::Style(Some(name.to_owned()))),
            ("before", Some(n)) => match n.parse::<usize>() {
                Ok(n) if n > 0 => Ok(Source::Before(n)),
                _ => Err(Error::new(
                    ErrorCode::Validation,
                    format!("`{text}` does not count changes: give a whole number of 1 or more"),
                )
                .with_detail("row", text)
                .with_hint("Pass, for example, `--row before:1` for the font as it stood before the latest change.")),
            },
            ("font", Some(value)) if !value.is_empty() => {
                // A path may hold `#` itself, so a style is split off only
                // when the whole value names nothing on disk.
                let (name, style) = match value.rsplit_once('#') {
                    Some((name, style)) if !Path::new(value).exists() && !style.is_empty() => {
                        (name.trim(), Some(style.trim().to_owned()))
                    }
                    _ => (value, None),
                };
                Ok(Source::Font {
                    name: name.to_owned(),
                    style,
                })
            }
            _ => Err(Error::new(
                ErrorCode::Validation,
                format!("`{text}` is not a source that a row can be set in"),
            )
            .with_detail("row", text)
            .with_hint(
                "Name each row with `--row`: `style:<name>` (a style of the font; `style` alone is the open style), `before:<changes>` (the open style as it stood that many changes ago), or `font:<path or name>` (a loveletter font, `font:<path>#<style>` for its style; a built font file; or an installed font, `font:Hiragino Sans GB`).",
            )),
        }
    }

    /// The source as `--row` takes it.
    fn spec(&self) -> String {
        match self {
            Source::Style(None) => "style".to_owned(),
            Source::Style(Some(name)) => format!("style:{name}"),
            Source::Before(n) => format!("before:{n}"),
            Source::Font { name, style: None } => format!("font:{name}"),
            Source::Font {
                name,
                style: Some(style),
            } => format!("font:{name}#{style}"),
        }
    }
}

/// A row's font, found and read, before its text is set.
struct Found<'a> {
    source: String,
    label: String,
    /// For another font on disk: the folder that holds a loveletter font,
    /// or a built font's file. The caption names its last part, or as many
    /// parts as it takes to tell rows of the same font apart.
    place: Option<PathBuf>,
    kind: RowKind,
    style: Option<String>,
    changes_back: Option<usize>,
    path: String,
    face: Option<u32>,
    drawn: Drawn<'a>,
}

/// What draws a row: a loveletter font that sets the text itself, or the
/// lines that a built font's own tables set.
enum Drawn<'a> {
    Loveletter(Cow<'a, Font>),
    Built(loveletter_compile::BuiltLines),
}

pub(crate) fn rows(session: &Session<UfoStore>, ask: &RowsAsk<'_>) -> Result<TextRows> {
    if ask.text.trim().is_empty() {
        return Err(Error::new(ErrorCode::Validation, "there is no text to set")
            .with_hint("Give the text to set in every row, for example `render rows \"Hamburgefonstiv\" --row style:Regular --row before:1`."));
    }
    let positive = |flag: &str, value: Option<f64>, example: &str| match value {
        Some(v) if !(v.is_finite() && v > 0.0) => Err(Error::new(
            ErrorCode::Validation,
            format!("{flag} must be a number above 0"),
        )
        .with_detail("flag", flag)
        .with_hint(format!("Pass, for example, `{flag} {example}`."))),
        _ => Ok(()),
    };
    positive("--size", Some(ask.size), "48")?;
    positive("--width", ask.width, "640")?;
    positive("--line-height", ask.line_height, "1.5")?;

    let font = session.font();
    let store = session.store();
    let styles = loveletter_format::family_style_names(store, font)?;
    let asked: Vec<Row> = if ask.rows.is_empty() {
        styles
            .iter()
            .map(|s| Row {
                source: Source::Style(Some(s.clone())),
                caption: None,
            })
            .collect()
    } else {
        ask.rows
            .iter()
            .map(|r| Row::parse(r))
            .collect::<Result<_>>()?
    };
    let sources: Vec<&Source> = asked.iter().map(|r| &r.source).collect();
    // Every row's text is wrapped at the same width in ems.
    let wrap_em = ask.width.map(|px| px / ask.size);

    // The sources that are read from disk are read side by side, and
    // meanwhile the open style and its history are read here.
    let at_hand = |source: &Source| match source {
        Source::Style(None) | Source::Before(_) => true,
        Source::Style(Some(name)) => name.eq_ignore_ascii_case(&font.info.style_name),
        Source::Font { .. } => false,
    };
    let found: Vec<Result<Found<'_>>> = std::thread::scope(|scope| {
        let reading: Vec<_> = sources
            .iter()
            .map(|&source| {
                (!at_hand(source))
                    .then(|| scope.spawn(|| read_row(source, store, font, ask, wrap_em)))
            })
            .collect();
        sources
            .iter()
            .zip(reading)
            .map(|(&source, read)| match (source, read) {
                (_, Some(handle)) => handle.join().unwrap_or_else(|_| {
                    Err(Error::new(
                        ErrorCode::Internal,
                        "reading a row's font stopped without a result",
                    ))
                }),
                (Source::Before(n), None) => before_row(source, *n, session, styles.len()),
                (_, None) => open_style_row(source, session),
            })
            .collect()
    });
    let mut found: Vec<Found<'_>> = found.into_iter().collect::<Result<_>>()?;
    caption_rows(&mut found, &asked);

    // Set the text in every row.
    let line_height = |f: &Font| {
        ask.line_height.map_or_else(
            || natural_line_height(f),
            |em| em * f64::from(f.metrics.upm.max(1)),
        )
    };
    let set: Vec<(&Font, Vec<Layout>, Vec<char>)> = found
        .iter()
        .map(|row| match &row.drawn {
            Drawn::Loveletter(f) => {
                let wrap = wrap_em.map(|em| em * f64::from(f.metrics.upm.max(1)));
                let lines = break_lines(f, ask.text, wrap, ask.features, ask.language);
                let mut missing = Vec::new();
                for c in lines.iter().flat_map(|l| l.missing.iter()) {
                    if !missing.contains(c) {
                        missing.push(*c);
                    }
                }
                (f.as_ref(), lines, missing)
            }
            Drawn::Built(built) => (&built.font, built.layouts.clone(), built.missing.clone()),
        })
        .collect();
    let labels: Vec<&str> = found.iter().map(|r| r.label.as_str()).collect();
    let (captions, captions_in) = caption_font(font, &labels)?;
    let proof_rows: Vec<ProofRow<'_>> = found
        .iter()
        .zip(&set)
        .map(|(row, (f, lines, _))| ProofRow {
            font: f,
            label: row.label.clone(),
            lines: lines.clone(),
            line_height: line_height(f),
        })
        .collect();
    let stacked = rows_scene(&proof_rows, &captions, &SceneOptions::SHAPE)?;

    // The picture, as `render text --size` draws a line: the em is `size`
    // pixels, and the margin a quarter of it.
    let em = stacked.scene.em;
    let scale = ask.size / em;
    let margin = (ask.size / 4.0).round().max(1.0) as u32;
    let framed = Scene {
        frame: ink_frame(&stacked.scene),
        ..stacked.scene.clone()
    };
    let picture = write_scaled_png(&framed, ask.out, scale, margin, false)?;
    let placed = placement(framed.frame, scale as f32, margin, (0.0, 0.0));
    let origin_y = f64::from(placed.origin.1);

    let rows: Vec<TextRow> = found
        .iter()
        .zip(&set)
        .zip(&stacked.baselines)
        .map(|((row, (f, lines, missing)), baselines)| TextRow {
            source: row.source.clone(),
            label: row.label.clone(),
            kind: row.kind,
            style: row.style.clone(),
            changes_back: row.changes_back,
            path: row.path.clone(),
            face: row.face,
            layout_sha: layouts_sha(f, lines),
            lines: lines
                .iter()
                .zip(baselines)
                .map(|(l, b)| RowLine {
                    text: l.text.clone(),
                    width: round2(l.width),
                    baseline_px: round2(origin_y - b * scale),
                })
                .collect(),
            missing: missing.iter().collect(),
        })
        .collect();
    let next_step = next_step(&rows, ask.out);
    Ok(TextRows {
        path: picture["path"].as_str().unwrap_or_default().to_owned(),
        width: number(&picture["width"]),
        height: number(&picture["height"]),
        sha256: picture["sha256"].as_str().unwrap_or_default().to_owned(),
        text: ask.text.to_owned(),
        size: ask.size,
        rows,
        captions_in,
        smoothing: loveletter_render::Smoothing::PLATFORM.name().to_owned(),
        next_step,
    })
}

fn number(v: &serde_json::Value) -> u32 {
    v.as_u64().and_then(|n| u32::try_from(n).ok()).unwrap_or(0)
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// The open style as it is now.
fn open_style_row<'a>(source: &Source, session: &'a Session<UfoStore>) -> Result<Found<'a>> {
    let font = session.font();
    Ok(Found {
        source: match source {
            Source::Style(None) => "style".to_owned(),
            _ => format!("style:{}", font.info.style_name),
        },
        label: font.info.style_name.clone(),
        place: None,
        kind: RowKind::Style,
        style: Some(font.info.style_name.clone()),
        changes_back: None,
        path: session.store().ufo_path().display().to_string(),
        face: None,
        drawn: Drawn::Loveletter(Cow::Borrowed(font)),
    })
}

/// The open style as it stood `steps` changes ago. In a family of several
/// styles, the caption names the style too.
fn before_row<'a>(
    source: &Source,
    steps: usize,
    session: &'a Session<UfoStore>,
    styles: usize,
) -> Result<Found<'a>> {
    let (before, taken) = session.font_before(steps)?;
    if taken == 0 {
        return Err(Error::new(
            ErrorCode::Validation,
            "the font's history holds no change to go back to",
        )
        .with_detail("row", source.spec())
        .with_hint(
            "Make a change first, or leave the `before` row out; `history` lists the changes.",
        ));
    }
    let ago = if taken == 1 {
        "1 change ago".to_owned()
    } else {
        format!("{taken} changes ago")
    };
    let style = before.info.style_name.clone();
    Ok(Found {
        source: source.spec(),
        label: if styles > 1 {
            format!("{style}, {ago}")
        } else {
            ago
        },
        place: None,
        kind: RowKind::Before,
        style: Some(style),
        changes_back: Some(taken),
        path: session.store().ufo_path().display().to_string(),
        face: None,
        drawn: Drawn::Loveletter(Cow::Owned(before)),
    })
}

/// A row read from disk: another style of the family, another loveletter
/// font, or a built font, which sets the text by its own tables.
fn read_row<'a>(
    source: &Source,
    store: &UfoStore,
    font: &Font,
    ask: &RowsAsk<'_>,
    wrap_em: Option<f64>,
) -> Result<Found<'a>> {
    match source {
        Source::Style(name) => {
            let name = name.as_deref().unwrap_or(&font.info.style_name);
            let Some(designspace) = store.designspace_path() else {
                return Err(Error::new(
                    ErrorCode::NotFound,
                    format!("the family has no style called `{name}`"),
                )
                .with_detail("style", name)
                .with_hint(format!(
                    "Its only style is {}. Add one with `font add-style`, or name the open style with `--row style`.",
                    font.info.style_name
                )));
            };
            let style = UfoStore::open_style(designspace, Some(name))?;
            let path = style.ufo_path().display().to_string();
            let read = style.load()?;
            Ok(Found {
                source: format!("style:{}", read.info.style_name),
                label: read.info.style_name.clone(),
                place: None,
                kind: RowKind::Style,
                style: Some(read.info.style_name.clone()),
                changes_back: None,
                path,
                face: None,
                drawn: Drawn::Loveletter(Cow::Owned(read)),
            })
        }
        Source::Font { name, style } => {
            let (found, _) = crate::compare::references(std::slice::from_ref(name))?;
            let Some(reference) = found.into_iter().next() else {
                return Err(Error::new(
                    ErrorCode::NotFound,
                    format!("no font file and no installed font is named `{name}`"),
                ));
            };
            if reference.loveletter {
                let read = crate::compare::open_loveletter(
                    &reference.path,
                    style.as_deref(),
                    &font.info.style_name,
                    "`font:<path>#<style>`",
                )?;
                return Ok(Found {
                    source: source.spec(),
                    label: format!("{} {}", read.info.family, read.info.style_name),
                    place: Some(font_folder(&reference.path)),
                    kind: RowKind::Loveletter,
                    style: Some(read.info.style_name.clone()),
                    changes_back: None,
                    path: reference.path.display().to_string(),
                    face: None,
                    drawn: Drawn::Loveletter(Cow::Owned(read)),
                });
            }
            if let Some(style) = style {
                return Err(Error::new(
                    ErrorCode::Validation,
                    format!("`#{style}` picks a style of a loveletter font, and `{name}` is a built font"),
                )
                .with_detail("row", source.spec())
                .with_hint(format!(
                    "Name an installed font with its style instead, as in `font:{name} {style}`, or leave `#{style}` out."
                )));
            }
            let bytes = std::fs::read(&reference.path).map_err(|e| {
                Error::new(
                    ErrorCode::NotFound,
                    format!("cannot read {}: {e}", reference.path.display()),
                )
                .with_hint("Name a font file that can be read, or an installed font by its name.")
            })?;
            let built = loveletter_compile::set_in_built(
                &bytes,
                reference.face,
                ask.text,
                wrap_em,
                ask.features,
                ask.language,
            )?;
            // A file is named by its file too: a built copy of this very
            // font has the font's own name. An installed font is named by
            // its name alone.
            let place = PathBuf::from(name)
                .is_file()
                .then(|| std::fs::canonicalize(&reference.path).unwrap_or(reference.path.clone()));
            Ok(Found {
                source: source.spec(),
                label: format!("{} {}", built.font.info.family, built.font.info.style_name),
                place,
                kind: RowKind::Built,
                style: None,
                changes_back: None,
                path: reference.path.display().to_string(),
                face: Some(reference.face),
                drawn: Drawn::Built(built),
            })
        }
        Source::Before(_) => Err(Error::new(
            ErrorCode::Internal,
            "the font some changes ago is not read from disk",
        )),
    }
}

/// The folder that holds the loveletter font at `path`: the folder itself,
/// or the one that holds its designspace or UFO.
fn font_folder(path: &Path) -> PathBuf {
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    let file = ext.eq_ignore_ascii_case("designspace") || ext.eq_ignore_ascii_case("ufo");
    match path.parent() {
        Some(parent) if file || !path.is_dir() => parent.to_path_buf(),
        _ => path,
    }
}

/// Give every row its caption. A caption that the person gave after `=`
/// stands as given. A row of another font on disk names its font, then the
/// last part of its place in brackets: the folder of a loveletter font, the
/// file of a built one. When rows of the same font would read alike, the
/// brackets take more parts of the place, until the captions differ.
fn caption_rows(found: &mut [Found<'_>], asked: &[Row]) {
    // The rows of each font, by the name that the caption starts with.
    let mut by_name: Vec<(String, Vec<usize>)> = Vec::new();
    for (i, row) in found.iter().enumerate() {
        if row.place.is_none() || asked[i].caption.is_some() {
            continue;
        }
        match by_name.iter_mut().find(|(name, _)| *name == row.label) {
            Some((_, rows)) => rows.push(i),
            None => by_name.push((row.label.clone(), vec![i])),
        }
    }
    for (name, rows) in by_name {
        let places: Vec<Vec<String>> = rows
            .iter()
            .map(|&i| {
                found[i]
                    .place
                    .iter()
                    .flat_map(|p| p.components())
                    .filter_map(|c| match c {
                        std::path::Component::Normal(part) => {
                            Some(part.to_string_lossy().into_owned())
                        }
                        _ => None,
                    })
                    .collect()
            })
            .collect();
        let tail = |parts: &[String], n: usize| parts[parts.len().saturating_sub(n)..].join("/");
        let longest = places.iter().map(Vec::len).max().unwrap_or(1).max(1);
        // The same place twice reads alike however far back it goes: one
        // part is enough then.
        let parts = (1..=longest)
            .find(|&n| {
                let tails: Vec<String> = places.iter().map(|p| tail(p, n)).collect();
                tails
                    .iter()
                    .enumerate()
                    .all(|(i, t)| !tails[..i].contains(t))
            })
            .unwrap_or(1);
        for (&i, place) in rows.iter().zip(&places) {
            found[i].label = format!("{name} ({})", tail(place, parts));
        }
    }
    for (row, asked) in found.iter_mut().zip(asked) {
        if let Some(caption) = &asked.caption {
            row.label.clone_from(caption);
            row.source = format!("{}={caption}", row.source);
        }
    }
}

/// The font that the captions are set in: the open font when it draws every
/// character of every caption, else the first of the platform's own faces
/// that does, else the open font with the characters it lacks left out.
fn caption_font<'a>(font: &'a Font, labels: &[&str]) -> Result<(Cow<'a, Font>, String)> {
    let mut wanted: Vec<char> = labels
        .iter()
        .flat_map(|l| l.chars())
        .filter(|c| !c.is_whitespace())
        .collect();
    wanted.sort_unstable();
    wanted.dedup();
    let own = || format!("{} {}", font.info.family, font.info.style_name);
    let draws_all = |f: &Font| {
        wanted
            .iter()
            .all(|c| f.glyphs.values().any(|g| g.unicodes.contains(c)))
    };
    if draws_all(font) {
        return Ok((Cow::Borrowed(font), own()));
    }
    let (defaults, _) = crate::compare::references(&[])?;
    for reference in &defaults {
        if let Ok(Some(loaded)) = crate::compare::load(reference, &wanted, None, "")
            && loaded.chars.len() == wanted.len()
        {
            return Ok((Cow::Owned(loaded.font), reference.name.clone()));
        }
    }
    Ok((Cow::Borrowed(font), own()))
}

/// What to do with the picture, in plain words.
fn next_step(rows: &[TextRow], out: &Path) -> String {
    let lacking: Vec<String> = rows
        .iter()
        .filter(|r| !r.missing.is_empty())
        .map(|r| format!("{} lacks {}", r.label, r.missing))
        .collect();
    let picture = out.display();
    if lacking.is_empty() {
        format!(
            "Open {picture} to compare the rows. Equal `layout_sha` values are equal drawings, so a row whose digest differs from another's drew something else."
        )
    } else {
        format!(
            "Open {picture} to compare the rows. {}: those rows show a placeholder in their place.",
            lacking.join("; ")
        )
    }
}

// Why not the CLI or the UI: `render rows` draws a row only once it finds the style, the step of
// the history or the installed font that the row names, and installed fonts differ by machine.
// This test checks how each spelling reads, without them.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sources_read_as_written() {
        let parse = |s: &str| Source::parse(s).map_err(|e| e.message);
        assert_eq!(parse("style"), Ok(Source::Style(None)));
        assert_eq!(parse("style:Bold"), Ok(Source::Style(Some("Bold".into()))));
        assert_eq!(parse(" before:3 "), Ok(Source::Before(3)));
        assert_eq!(
            parse("font:Hiragino Sans GB"),
            Ok(Source::Font {
                name: "Hiragino Sans GB".into(),
                style: None
            })
        );
        assert_eq!(
            parse("font:copy/Demo.designspace#Bold"),
            Ok(Source::Font {
                name: "copy/Demo.designspace".into(),
                style: Some("Bold".into())
            })
        );
        assert!(parse("before:0").is_err());
        assert!(parse("before:x").is_err());
        assert!(parse("face:Arial").is_err());
        assert!(parse("font:").is_err());
        let row = |s: &str| Row::parse(s).map_err(|e| e.message);
        assert_eq!(
            row("font:copy/Demo.designspace#Bold=after, bold"),
            Ok(Row {
                source: Source::Font {
                    name: "copy/Demo.designspace".into(),
                    style: Some("Bold".into())
                },
                caption: Some("after, bold".into())
            })
        );
        assert_eq!(
            row("before:2 = last"),
            Ok(Row {
                source: Source::Before(2),
                caption: Some("last".into())
            })
        );
        assert_eq!(
            row("style"),
            Ok(Row {
                source: Source::Style(None),
                caption: None
            })
        );
        // The open style takes a caption as a named style does.
        assert_eq!(
            row("style=engine 3"),
            Ok(Row {
                source: Source::Style(None),
                caption: Some("engine 3".into())
            })
        );
        assert!(row("style:Bold=").is_err());
        for spec in [
            "style",
            "style:Bold",
            "before:2",
            "font:a.ttf",
            "font:b.ufo#Bold",
        ] {
            assert_eq!(
                Source::parse(spec).ok().map(|s| s.spec()),
                Some(spec.to_owned())
            );
        }
    }
}
