//! `font reading sheets` and `font reading score`: sheets of characters for
//! a reader who reads by eye, and the score of that reader's answers. The
//! key and the scoring live in `loveletter_font::blind_reading`; this module
//! draws the sheets and reads and writes the files.
//!
//! Both sets are drawn by the same code at the same size, so that the two
//! sets differ only in the drawing of the characters. A built reference's
//! glyphs are imported from its file. A loveletter reference (another copy of
//! the font, or the font some changes ago) is drawn as the font is.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use kurbo::{Affine, Rect};
use loveletter_font::blind_reading::{
    self, ANSWERS_FOLDER, Answers, Comparison, KEY_FILE, KEY_VERSION, KeySet, PER_ROW,
    ROWS_PER_SHEET, ReadingKey, Reads, SetFont, SetFontKind, SetRead, SetRole, SetScore,
};
use loveletter_font::{Error, ErrorCode, Font, Result, Typesetter};
use loveletter_render::{DrawCmd, Role, Scene, SceneOptions, text_scene};
use schemars::JsonSchema;
use serde::Serialize;

use crate::render_text::write_scaled_png;

/// What `font reading sheets` was asked for.
pub(crate) struct SheetsAsk<'a> {
    pub characters: Option<&'a str>,
    pub characters_file: Option<&'a Path>,
    pub set: Option<&'a str>,
    pub against: &'a [String],
    /// The style to read a loveletter reference in.
    pub against_style: Option<&'a str>,
    /// The font as it stood some changes ago, and how many changes, as the
    /// reference.
    pub before: Option<(&'a Font, usize)>,
    /// The file or folder that the font was read from.
    pub font_path: &'a Path,
    /// For a font set drawn from the font as it stood some changes ago (the
    /// font right after an earlier change): how many changes ago.
    pub font_changes_back: Option<usize>,
    /// The change that the sheets read (`--change`, `--since`), for the key.
    pub change: Option<blind_reading::KeyChange>,
    pub out: &'a Path,
    pub seed: u64,
    pub size: f64,
    /// Write only the reference's set, for a control read.
    pub reference_only: bool,
}

/// What `font reading sheets` replies.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ReadingSheets {
    /// The characters on each set's sheets.
    pub characters: usize,
    /// Characters asked for that the font does not draw, left out.
    pub not_drawn: String,
    /// Characters that no reference font draws, left out of both sets.
    pub no_reference: String,
    pub seed: u64,
    pub size: f64,
    pub per_row: usize,
    pub rows_per_sheet: usize,
    /// The key file: which character stands where. Keep it from the reader.
    pub key: String,
    /// The font's set, then the reference's; only the reference's with
    /// `--reference-only`.
    pub sets: Vec<SheetSet>,
    /// Each reference font tried, with how many characters it supplied.
    pub references: Vec<ReferenceUsed>,
    /// The font that the row numbers are set in, the same on every sheet.
    pub row_numbers_in: String,
    /// What to tell the reader, ready to pass on with the sheets.
    pub reader_brief: String,
    /// With --change or --since: the changes read, the glyphs that they
    /// wrote, and the characters chosen to read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub change: Option<ChangeRead>,
    pub next_step: String,
}

/// The characters that `font reading sheets --change` or `--since` chose: the
/// characters that the changes wrote, and a sample of the characters built
/// on what they wrote, the most common first.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ChangeRead {
    /// The changes read, oldest first (at most 50 listed).
    pub changes: Vec<ChangeNamed>,
    /// How many changes were read.
    pub changes_read: usize,
    /// How many glyphs the changes wrote.
    pub glyphs_written: usize,
    /// The glyphs that the changes wrote, by name (at most 200 listed).
    pub glyphs: Vec<String>,
    /// The characters that the changes wrote, all set on the sheets.
    pub characters_written: String,
    /// How many characters are built on the glyphs written (as a part, a
    /// component, a structure), not counting those written.
    pub users: usize,
    /// The users set on the sheets: the most common, up to --sample.
    pub users_read: String,
    /// The order that the users were taken in.
    pub order: String,
    /// The font set on the sheets as `before` (the reference) and `after`
    /// (the font): how many changes ago each stood.
    pub before_changes_back: usize,
    pub after_changes_back: usize,
}

/// One change from the history.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ChangeNamed {
    pub id: u64,
    pub summary: String,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct SheetSet {
    pub role: SetRole,
    /// The folder of the set's sheets. Its name does not say which font
    /// they show.
    pub folder: String,
    pub drawn_in: Vec<String>,
    /// Where each font in `drawn_in` was read from: its path, and for a
    /// loveletter font its style.
    pub fonts: Vec<SetFont>,
    pub rows: usize,
    pub sheets: Vec<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct ReferenceUsed {
    pub name: String,
    pub path: String,
    pub face: u32,
    /// The style read, for a loveletter font.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    /// For the font as it stood some changes ago (`--before`): how many.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub changes_back: Option<usize>,
    pub characters: usize,
}

/// What `font reading score` replies.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ReadingScore {
    /// The key of each folder scored, in the order named.
    pub keys: Vec<String>,
    pub font: Option<SetScore>,
    pub reference: Option<SetScore>,
    /// The two sets side by side, when both were answered.
    pub comparison: Option<Comparison>,
    /// Several reads of the same characters, scored together: set when the
    /// folders' saved answers hold more than one read of a set. `font`,
    /// `reference` and `comparison` are then empty, and each read's score
    /// is in `reads.font` and `reads.reference`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reads: Option<Reads>,
    /// Set when the two sets were read under different conditions: the
    /// reference's set comes from a control read with `--reference-only`,
    /// and the font's set from a longer read, or one drawn at another size.
    /// A reader gives a short read more care, so the comparison counts some
    /// of the reader's slips as faults of the font. The note says how to
    /// read both sets fairly.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conditions: Option<String>,
    pub next_step: String,
}

/// The width of a cell and the height of a row, and the room for the row
/// number, as fractions of the em.
const CELL_EM: f64 = 1.25;
const ROW_EM: f64 = 1.45;
const NUMBER_ROOM_EM: f64 = 1.4;
const NUMBER_EM: f64 = 0.45;
const DIGITS: [char; 10] = ['0', '1', '2', '3', '4', '5', '6', '7', '8', '9'];

pub(crate) fn sheets(font: &Font, ask: &SheetsAsk<'_>) -> Result<ReadingSheets> {
    if !(ask.size.is_finite() && ask.size >= 8.0) {
        return Err(Error::new(
            ErrorCode::Validation,
            "--size must be a number of pixels per em, 8 or more",
        )
        .with_hint("Pass, for example, `--size 64`: a reader by eye needs the strokes large."));
    }
    if ask.reference_only {
        refuse_first_read_folder(ask.out)?;
    }
    let asked = asked_characters(font, ask)?;
    let drawn: HashSet<char> = font
        .glyphs
        .values()
        .filter(|g| g.alternate.is_none())
        .flat_map(|g| g.unicodes.iter().copied())
        .collect();
    let (mut kept, not_drawn): (Vec<char>, Vec<char>) =
        asked.into_iter().partition(|c| drawn.contains(c));

    // Each character of the reference set takes the first named font that
    // draws it, as `font compare` takes it.
    let mut theirs: Vec<(Cow<'_, Font>, SetFont)> = Vec::new();
    let mut drawn_by: HashMap<char, usize> = HashMap::new();
    let mut used = Vec::new();
    let mut no_reference = Vec::new();
    let has_reference = !ask.against.is_empty() || ask.before.is_some();
    if let Some((before, steps)) = ask.before {
        let draws: HashSet<char> = before
            .glyphs
            .values()
            .filter(|g| g.alternate.is_none())
            .flat_map(|g| g.unicodes.iter().copied())
            .collect();
        let chars: Vec<char> = kept.iter().copied().filter(|c| draws.contains(c)).collect();
        let source = loveletter_source(before, ask.font_path, Some(steps));
        used.push(ReferenceUsed {
            name: source.name.clone(),
            path: source.path.clone(),
            face: 0,
            style: source.style.clone(),
            changes_back: Some(steps),
            characters: chars.len(),
        });
        if !chars.is_empty() {
            for c in &chars {
                drawn_by.insert(*c, 0);
            }
            theirs.push((Cow::Borrowed(before), source));
        }
        no_reference = kept
            .iter()
            .copied()
            .filter(|c| !draws.contains(c))
            .collect();
    } else if !ask.against.is_empty() {
        let (references, _) = crate::compare::references(ask.against)?;
        let mut remaining = kept.clone();
        for reference in &references {
            if remaining.is_empty() {
                break;
            }
            let found = crate::compare::load(
                reference,
                &remaining,
                ask.against_style,
                &font.info.style_name,
            )?;
            let Some(loaded) = found else {
                used.push(ReferenceUsed {
                    name: reference.name.clone(),
                    path: reference.path.display().to_string(),
                    face: reference.face,
                    style: None,
                    changes_back: None,
                    characters: 0,
                });
                continue;
            };
            let source = SetFont {
                kind: if reference.loveletter {
                    SetFontKind::Loveletter
                } else {
                    SetFontKind::Built
                },
                name: if reference.loveletter {
                    font_name(&loaded.font)
                } else {
                    reference.name.clone()
                },
                path: reference.path.display().to_string(),
                style: loaded.style.clone(),
                face: (!reference.loveletter).then_some(reference.face),
                changes_back: None,
            };
            used.push(ReferenceUsed {
                name: source.name.clone(),
                path: source.path.clone(),
                face: reference.face,
                style: loaded.style,
                changes_back: None,
                characters: loaded.chars.len(),
            });
            for c in &loaded.chars {
                drawn_by.insert(*c, theirs.len());
            }
            remaining.retain(|c| !loaded.chars.contains(c));
            theirs.push((Cow::Owned(loaded.font), source));
        }
        no_reference = remaining;
    }
    if has_reference {
        kept.retain(|c| drawn_by.contains_key(c));
    }
    if kept.is_empty() {
        return Err(Error::new(
            ErrorCode::Validation,
            if !has_reference {
                "the font draws none of the characters asked for"
            } else {
                "no character asked for is drawn by both the font and a reference"
            },
        )
        .with_hint(
            "Name characters that the font draws (`font coverage` lists them), and with --against or --before a font that draws them too.",
        ));
    }

    let numbers = row_number_font(font, &theirs, ask.against)?;
    let mut sets = Vec::new();
    if !ask.reference_only {
        sets.push((
            SetRole::Font,
            "a",
            vec![loveletter_source(
                font,
                ask.font_path,
                ask.font_changes_back,
            )],
            blind_reading::shuffled(&kept, ask.seed),
        ));
    }
    if !theirs.is_empty() {
        sets.push((
            SetRole::Reference,
            "b",
            theirs.iter().map(|(_, source)| source.clone()).collect(),
            blind_reading::shuffled(&kept, blind_reading::reference_seed(ask.seed)),
        ));
    }

    let ours_setter = Typesetter::with_features(font, &[], None);
    let their_setters: Vec<Typesetter<'_>> = theirs
        .iter()
        .map(|(f, _)| Typesetter::with_features(f, &[], None))
        .collect();
    let numbers_setter = Typesetter::with_features(&numbers.0, &[], None);
    let em = f64::from(font.metrics.upm.max(1));
    let scale = ask.size / em;
    let margin = (ask.size / 4.0).round().max(1.0) as u32;

    let mut key_sets = Vec::new();
    let mut replied = Vec::new();
    for (_, folder, _, _) in &sets {
        clear_sheets(&ask.out.join(folder))?;
    }
    for (role, folder, fonts, order) in sets {
        let drawn_in: Vec<String> = fonts.iter().map(|f| f.name.clone()).collect();
        let dir = ask.out.join(folder);
        create_dir(&dir)?;
        let rows = blind_reading::rows_of(&order, PER_ROW);
        let pages = rows.len().div_ceil(ROWS_PER_SHEET);
        let mut paths = Vec::new();
        for (page, chunk) in rows.chunks(ROWS_PER_SHEET).enumerate() {
            let first_row = page * ROWS_PER_SHEET + 1;
            let cell = |c: char| -> (&Font, &Typesetter<'_>) {
                match role {
                    SetRole::Font => (font, &ours_setter),
                    SetRole::Reference => {
                        let at = drawn_by.get(&c).copied().unwrap_or(0);
                        (theirs[at].0.as_ref(), &their_setters[at])
                    }
                }
            };
            let scene = sheet_scene(chunk, first_row, em, cell, (&numbers.0, &numbers_setter))?;
            let path = dir.join(blind_reading::sheet_name(page, pages));
            write_scaled_png(&scene, &path, scale, margin, false)?;
            paths.push(path.display().to_string());
        }
        replied.push(SheetSet {
            role,
            folder: folder.to_owned(),
            drawn_in: drawn_in.clone(),
            fonts: fonts.clone(),
            rows: rows.len(),
            sheets: paths,
        });
        key_sets.push(KeySet {
            role,
            folder: folder.to_owned(),
            drawn_in,
            rows,
            fonts,
        });
    }
    let key = ReadingKey {
        version: KEY_VERSION,
        seed: ask.seed,
        size: ask.size,
        per_row: PER_ROW,
        rows_per_sheet: ROWS_PER_SHEET,
        sets: key_sets,
        change: ask.change,
    };
    let key_path = ask.out.join(KEY_FILE);
    let text = serde_json::to_string_pretty(&key)
        .map_err(|e| Error::new(ErrorCode::Internal, format!("cannot write the key: {e}")))?;
    std::fs::write(&key_path, text).map_err(|e| cannot_write(&key_path, &e))?;

    let out = ask.out.display();
    let reference = replied.len() > 1;
    let next_step = if ask.reference_only {
        format!(
            "Read the sheets with `font reading read {out} --reader <command>`, then score this read with the first: `font reading score <first read's folder> {out}`. To read them by hand, give a reader the sheets in {out}/b with the reader's brief and nothing else (never {KEY_FILE}), save the answers to a file, and run `font reading score <first read's folder> {out} --font-answers <first read's answers> --reference-answers <file>`."
        )
    } else if reference {
        format!(
            "Read the sheets with `font reading read {out} --reader <command>`: it reads and scores them in one command. To read them by hand, give a reader the sheets in {out}/a and, in a separate session, those in {out}/b, with the reader's brief and nothing else (never {KEY_FILE}). Save each set's answers to a file, then run `font reading score {out} --font-answers <file for a> --reference-answers <file for b>`."
        )
    } else {
        format!(
            "Read the sheets with `font reading read {out} --reader <command>`: it reads and scores them in one command. To read them by hand, give a reader the sheets in {out}/a with the reader's brief and nothing else (never {KEY_FILE}), save the answers to a file, and run `font reading score {out} --font-answers <file>`. With --against, a reference set tells the font's faults from the reader's; with --before, the font before a change tells what the change did."
        )
    };
    Ok(ReadingSheets {
        characters: kept.len(),
        not_drawn: not_drawn.into_iter().collect(),
        no_reference: no_reference.into_iter().collect(),
        seed: ask.seed,
        size: ask.size,
        per_row: PER_ROW,
        rows_per_sheet: ROWS_PER_SHEET,
        key: key_path.display().to_string(),
        sets: replied,
        references: used,
        row_numbers_in: numbers.1,
        reader_brief: blind_reading::reader_brief(),
        change: None,
        next_step,
    })
}

/// The characters asked for, each once, in the order given.
fn asked_characters(font: &Font, ask: &SheetsAsk<'_>) -> Result<Vec<char>> {
    let text = match (ask.characters, ask.characters_file) {
        (Some(text), _) => Cow::Borrowed(text),
        (None, Some(path)) => Cow::Owned(std::fs::read_to_string(path).map_err(|e| {
            Error::new(
                ErrorCode::Io,
                format!("cannot read {}: {e}", path.display()),
            )
            .with_hint("Name a text file that holds the characters to read.")
        })?),
        (None, None) => return crate::compare::characters(font, ask.set),
    };
    let mut seen = HashSet::new();
    Ok(text
        .chars()
        .filter(|c| !c.is_whitespace() && seen.insert(*c))
        .collect())
}

/// The family and style of a font, as the sheets name it.
fn font_name(font: &Font) -> String {
    format!("{} {}", font.info.family, font.info.style_name)
}

/// A loveletter font that draws a set: this font, a copy of it, or this
/// font as it stood `changes_back` changes ago.
fn loveletter_source(font: &Font, path: &Path, changes_back: Option<usize>) -> SetFont {
    SetFont {
        kind: SetFontKind::Loveletter,
        name: font_name(font),
        path: path.display().to_string(),
        style: Some(font.info.style_name.clone()),
        face: None,
        changes_back,
    }
}

/// The font that numbers the rows on every sheet of both sets: a reference
/// that draws the ten digits, else one of the platform's faces, else the
/// font itself. A reader must read the numbers right, whatever the font.
fn row_number_font<'a>(
    font: &'a Font,
    theirs: &[(Cow<'a, Font>, SetFont)],
    against: &[String],
) -> Result<(Cow<'a, Font>, String)> {
    let draws_digits = |f: &Font| {
        DIGITS
            .iter()
            .all(|d| f.glyphs.values().any(|g| g.unicodes.contains(d)))
    };
    if let Some((f, source)) = theirs.iter().find(|(f, _)| draws_digits(f)) {
        return Ok((f.clone(), source.name.clone()));
    }
    let (named, _) = if against.is_empty() {
        (Vec::new(), Vec::new())
    } else {
        crate::compare::references(against)?
    };
    let (defaults, _) = crate::compare::references(&[])?;
    for reference in named.iter().chain(&defaults) {
        if let Ok(Some(loaded)) =
            crate::compare::load(reference, &DIGITS, None, &font.info.style_name)
            && loaded.chars.len() == DIGITS.len()
        {
            return Ok((Cow::Owned(loaded.font), reference.name.clone()));
        }
    }
    if draws_digits(font) {
        return Ok((
            Cow::Borrowed(font),
            format!("{} {}", font.info.family, font.info.style_name),
        ));
    }
    Err(Error::new(
        ErrorCode::NotFound,
        "no font is at hand to number the rows: the font draws no digits, and no installed face was found",
    )
    .with_hint("Name a reference that draws 0 to 9 with --against, or draw the digits in the font."))
}

/// One sheet: rows of characters, each row's number at its left in grey.
/// Every character is centred in a cell of the same width, on one baseline
/// per row, scaled to the font's em.
fn sheet_scene<'f, 't: 'f>(
    rows: &[String],
    first_row: usize,
    em: f64,
    cell: impl Fn(char) -> (&'f Font, &'f Typesetter<'t>),
    numbers: (&Font, &Typesetter<'_>),
) -> Result<Scene> {
    let mut commands = Vec::new();
    let shape = SceneOptions::SHAPE;
    for (r, row) in rows.iter().enumerate() {
        let top = -(r as f64) * ROW_EM * em;
        let baseline = top - 1.05 * em;
        for (i, c) in row.chars().enumerate() {
            let (f, setter) = cell(c);
            let s = em / f64::from(f.metrics.upm.max(1));
            let layout = setter.layout(&c.to_string());
            let scene = text_scene(f, &layout, &shape)?;
            let x = NUMBER_ROOM_EM * em
                + i as f64 * CELL_EM * em
                + (CELL_EM * em - layout.width * s) / 2.0;
            let place = Affine::translate((x, baseline)) * Affine::scale(s);
            // A placeholder glyph is drawn black too: grey would mark it.
            commands.extend(
                scene
                    .commands
                    .iter()
                    .map(|cmd| match cmd.transformed(place) {
                        DrawCmd::Fill {
                            path,
                            role: Role::Placeholder,
                        } => DrawCmd::Fill {
                            path,
                            role: Role::Outline,
                        },
                        other => other,
                    }),
            );
        }
        let (f, setter) = numbers;
        let s = NUMBER_EM * em / f64::from(f.metrics.upm.max(1));
        let label = setter.layout(&(first_row + r).to_string());
        let scene = text_scene(f, &label, &shape)?;
        let x = (NUMBER_ROOM_EM - 0.3) * em - label.width * s;
        let place = Affine::translate((x, top - 0.85 * em)) * Affine::scale(s);
        commands.extend(scene.commands.iter().filter_map(|cmd| match cmd {
            DrawCmd::Fill { path, .. } => Some(DrawCmd::Fill {
                path: place * path.clone(),
                role: Role::Placeholder,
            }),
            _ => None,
        }));
    }
    let width = (NUMBER_ROOM_EM + PER_ROW as f64 * CELL_EM) * em;
    Ok(Scene {
        commands,
        frame: Rect::new(0.0, -(rows.len() as f64) * ROW_EM * em, width, 0.0),
        labels: Vec::new(),
        em,
    })
}

fn create_dir(dir: &Path) -> Result<()> {
    std::fs::create_dir_all(dir).map_err(|e| cannot_write(dir, &e))
}

/// Remove the sheets that an earlier run left in `dir`, so that a shorter
/// set does not keep the old run's last sheets.
fn clear_sheets(dir: &Path) -> Result<()> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Ok(());
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with("sheet-") && name.ends_with(".png") {
            std::fs::remove_file(entry.path()).map_err(|e| cannot_write(&entry.path(), &e))?;
        }
    }
    Ok(())
}

fn cannot_write(path: &Path, e: &std::io::Error) -> Error {
    Error::new(
        ErrorCode::Io,
        format!("cannot write {}: {e}", path.display()),
    )
    .with_hint("Name a folder that you can write to with --out.")
}

/// Refuse to write a control read over a first read: its key holds the
/// font's set, and the control read's key would replace it.
fn refuse_first_read_folder(out: &Path) -> Result<()> {
    let Ok(text) = std::fs::read_to_string(out.join(KEY_FILE)) else {
        return Ok(());
    };
    match ReadingKey::from_json(&text) {
        Ok(key) if key.set(SetRole::Font).is_some() => Err(Error::new(
            ErrorCode::Validation,
            format!(
                "{} holds the sheets of a read of the font, and --reference-only would replace their key",
                out.display()
            ),
        )
        .with_hint("Write the control read into another folder with --out, then score both folders together.")),
        _ => Ok(()),
    }
}

fn read_key(dir: &Path) -> Result<(PathBuf, ReadingKey)> {
    let key_path = dir.join(KEY_FILE);
    let text = std::fs::read_to_string(&key_path).map_err(|e| {
        Error::new(
            ErrorCode::NotFound,
            format!("cannot read the key {}: {e}", key_path.display()),
        )
        .with_hint("Name the folder that `font reading sheets --out` wrote.")
    })?;
    Ok((key_path, ReadingKey::from_json(&text)?))
}

/// Score a reader's answers against the keys in `dirs`. With answer files
/// named, each set is scored against the one folder whose key holds it, so
/// a control read of the reference in a second folder scores beside the
/// first read of the font. With none named, each folder's saved answers are
/// scored (see [`saved_answer_files`]); several reads of the same
/// characters, each in its own folder, are then scored together.
pub(crate) fn score(
    dirs: &[PathBuf],
    font_answers: &[PathBuf],
    reference_answers: &[PathBuf],
) -> Result<ReadingScore> {
    let keys = dirs
        .iter()
        .map(|dir| read_key(dir))
        .collect::<Result<Vec<_>>>()?;
    if font_answers.is_empty() && reference_answers.is_empty() {
        return score_saved(dirs, keys);
    }
    // Each set with the key that holds it.
    let held = |role: SetRole| -> Result<Option<usize>> {
        let holding: Vec<usize> = keys
            .iter()
            .enumerate()
            .filter(|(_, (_, key))| key.set(role).is_some())
            .map(|(i, _)| i)
            .collect();
        if let [first, second, ..] = holding.as_slice() {
            return Err(Error::new(
                ErrorCode::Validation,
                format!(
                    "both {} and {} hold a {} set, and the answers can be scored against only one",
                    keys[*first].0.display(),
                    keys[*second].0.display(),
                    role_name(role),
                ),
            )
            .with_hint("Name one folder per set: the first read's, and the control read's that `font reading sheets --reference-only` wrote. To score several reads of the font together, save each read's answers in its folder (`font reading read` does) and name the folders without answer files."));
        }
        Ok(holding.first().copied())
    };
    let scored = |role: SetRole, files: &[PathBuf]| -> Result<Option<(SetScore, usize)>> {
        if files.is_empty() {
            return Ok(None);
        }
        let at = held(role)?.ok_or_else(|| {
            let (what, hint) = match role {
                SetRole::Font => (
                    "these sheets have no set of the font to score",
                    "Name the folder of the first read too, or leave --font-answers out.",
                ),
                SetRole::Reference => (
                    "these sheets have no reference set to score",
                    "Write the sheets again with --against to read a reference beside the font, or leave --reference-answers out. For a control read of the reference alone, write it with --reference-only and name both folders.",
                ),
            };
            Error::new(ErrorCode::Validation, what).with_hint(hint)
        })?;
        let Some(set) = keys[at].1.set(role) else {
            return Ok(None);
        };
        let answers = read_answers(files, set)?;
        Ok(Some((blind_reading::score_set(set, &answers), at)))
    };
    let font = scored(SetRole::Font, font_answers)?;
    let reference = scored(SetRole::Reference, reference_answers)?;
    // A set that was not answered only says where its key is: two folders
    // that both hold it refuse nothing.
    let font_at = match &font {
        Some((_, at)) => Some(*at),
        None => held(SetRole::Font).ok().flatten(),
    };
    let reference_at = match &reference {
        Some((_, at)) => Some(*at),
        None => held(SetRole::Reference).ok().flatten(),
    };
    Ok(one_read(
        dirs,
        keys,
        font.map(|(s, _)| s),
        reference.map(|(s, _)| s),
        (font_at, reference_at),
        false,
    ))
}

/// The answers in `files`, read against `set`.
fn read_answers(files: &[PathBuf], set: &KeySet) -> Result<Answers> {
    let chars: HashSet<char> = set.rows.iter().flat_map(|r| r.chars()).collect();
    let mut answers = Answers::default();
    for file in files {
        let text = std::fs::read_to_string(file).map_err(|e| {
            Error::new(
                ErrorCode::Io,
                format!("cannot read the answers {}: {e}", file.display()),
            )
            .with_hint("Name the text file that holds the reader's answers.")
        })?;
        answers.read(&text, &chars);
    }
    Ok(answers)
}

/// The answers to `set` saved in `dir`: the text files in
/// `<dir>/answers/<set folder>/`, by name. `font reading read` saves one per
/// sheet; a person may save one file of their own there.
pub(crate) fn saved_answer_files(dir: &Path, set: &KeySet) -> Vec<PathBuf> {
    let folder = dir.join(ANSWERS_FOLDER).join(&set.folder);
    let Ok(entries) = std::fs::read_dir(&folder) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "txt") && p.is_file())
        .collect();
    files.sort();
    files
}

/// Score the answers saved in each folder. One read of each set is scored
/// as a single read; several reads of a set are scored together.
fn score_saved(dirs: &[PathBuf], keys: Vec<(PathBuf, ReadingKey)>) -> Result<ReadingScore> {
    let mut font_reads: Vec<(SetRead, usize)> = Vec::new();
    let mut reference_reads: Vec<(SetRead, usize)> = Vec::new();
    for (at, (dir, (_, key))) in dirs.iter().zip(&keys).enumerate() {
        for set in &key.sets {
            let files = saved_answer_files(dir, set);
            if files.is_empty() {
                continue;
            }
            let answers = read_answers(&files, set)?;
            let read = SetRead {
                folder: dir.display().to_string(),
                score: blind_reading::score_set(set, &answers),
            };
            match set.role {
                SetRole::Font => font_reads.push((read, at)),
                SetRole::Reference => reference_reads.push((read, at)),
            }
        }
    }
    if font_reads.is_empty() && reference_reads.is_empty() {
        let named = dirs
            .iter()
            .map(|d| d.display().to_string())
            .collect::<Vec<_>>()
            .join(", ");
        return Err(Error::new(
            ErrorCode::NotFound,
            format!("no answers are saved in {named}, and no answer file was named"),
        )
        .with_hint(format!(
            "Read the sheets with `font reading read {} --reader <command>`, or name the reader's answer files with --font-answers and --reference-answers.",
            dirs[0].display()
        )));
    }
    if font_reads.len() <= 1 && reference_reads.len() <= 1 {
        let font = font_reads.pop();
        let reference = reference_reads.pop();
        let font_at = font.as_ref().map(|(_, at)| *at);
        let reference_at = reference.as_ref().map(|(_, at)| *at);
        return Ok(one_read(
            dirs,
            keys,
            font.map(|(r, _)| r.score),
            reference.map(|(r, _)| r.score),
            (font_at, reference_at),
            true,
        ));
    }
    let seed = keys.iter().map(|(_, k)| k.seed).max().unwrap_or(0);
    let size = keys
        .get(font_reads.first().map_or(0, |(_, at)| *at))
        .map_or(64.0, |(_, k)| k.size);
    let reads = blind_reading::across_reads(
        font_reads.into_iter().map(|(r, _)| r).collect(),
        reference_reads.into_iter().map(|(r, _)| r).collect(),
    );
    let flags = keys
        .iter()
        .find(|(_, k)| k.set(SetRole::Reference).is_some())
        .map_or_else(
            || "--against <reference font>".to_owned(),
            |(_, k)| reference_flags(k),
        );
    let next_step = reads_step(&reads, dirs, seed, size, &flags);
    Ok(ReadingScore {
        keys: keys
            .iter()
            .map(|(path, _)| path.display().to_string())
            .collect(),
        font: None,
        reference: None,
        comparison: None,
        conditions: None,
        reads: Some(reads),
        next_step,
    })
}

/// The next step after several reads were scored together: the surest
/// confirmed fault to open, the noise of the reader, and the characters
/// that still need a read.
fn reads_step(reads: &Reads, dirs: &[PathBuf], seed: u64, size: f64, flags: &str) -> String {
    let joined = |v: &mut dyn Iterator<Item = &str>| -> String { v.collect() };
    let agreement = &reads.font_agreement;
    let mut said = Vec::new();
    match reads.confirmed.first() {
        Some(f) => {
            let unread = |r: &Option<String>| r.as_deref().is_none_or(|r| r == "?");
            let read = match (&f.read_as[0], f.same_each_time) {
                (Some(r), true) => format!("every read took it for {r}"),
                _ if f.read_as.iter().all(unread) => "no read could make it out".to_owned(),
                _ => format!(
                    "the reads took it for {}",
                    f.read_as
                        .iter()
                        .map(|r| r.as_deref().unwrap_or("nothing"))
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            };
            said.push(format!(
                "{} {} confirmed: every read of the font misread {}, and the reference was read right. Open the surest with `glyph show {}`: {read}.",
                reads.confirmed.len(),
                if reads.confirmed.len() == 1 {
                    "fault is"
                } else {
                    "faults are"
                },
                if reads.confirmed.len() == 1 { "it" } else { "them" },
                f.char,
            ));
        }
        None => said.push(
            "No fault is confirmed: no character was misread in every read of the font and read right in the reference."
                .to_owned(),
        ),
    }
    match agreement.flip_rate {
        Some(rate) if agreement.flipped > 0 => said.push(format!(
            "The reads of the font disagree on {} of the {} {} read more than once ({:.0}%), and {:.0}% of the misreadings did not repeat: those are the reader's noise, not faults of the font.",
            agreement.flipped,
            agreement.read_again,
            plural(agreement.read_again, "character"),
            rate * 100.0,
            agreement.misreadings_that_flipped.unwrap_or(0.0) * 100.0,
        )),
        Some(_) if agreement.read_again == 1 => said.push(
            "The reads of the font agree on the one character read more than once.".to_owned(),
        ),
        Some(_) => said.push(format!(
            "The reads of the font agree on all {} characters read more than once.",
            agreement.read_again,
        )),
        None => {}
    }
    let again: String = joined(&mut reads.read_once.iter().map(|f| f.char.as_str()));
    if !again.is_empty() {
        let out = dirs.first().map_or_else(
            || PathBuf::from("again"),
            |d| match d.file_name() {
                Some(name) => {
                    d.with_file_name(format!("{}-{}", name.to_string_lossy(), dirs.len() + 1))
                }
                None => d.join("again"),
            },
        );
        let mut named: Vec<String> = dirs.iter().map(|d| d.display().to_string()).collect();
        named.push(out.display().to_string());
        said.push(format!(
            "{} {} misread in the one read that set {} and are not confirmed yet. Read them again on new sheets: `font reading sheets \"{again}\" {flags} --size {size} --seed {} --out {}`, `font reading read {}`, then score every read together: `font reading score {}`.",
            reads.read_once.len(),
            if reads.read_once.len() == 1 { "character was" } else { "characters were" },
            if reads.read_once.len() == 1 { "it" } else { "them" },
            seed + 1,
            out.display(),
            out.display(),
            named.join(" "),
        ));
    }
    let unread: String = joined(&mut reads.no_reference.iter().map(String::as_str));
    if !unread.is_empty() {
        said.push(format!(
            "No read of the reference has {unread}: read them in a reference too (`font reading sheets \"{unread}\" --against <reference font>`) to tell the font's faults from the reader's."
        ));
    }
    said.join(" ")
}

/// The flags that set the same reference again, for a read of other
/// characters: the same change, the same version of the font, or the same
/// reference fonts. A placeholder when the key names no reference.
fn reference_flags(key: &ReadingKey) -> String {
    if let Some(change) = key.change {
        return if change.since {
            format!("--since {}", change.id)
        } else {
            format!("--change {}", change.id)
        };
    }
    let fonts = key
        .set(SetRole::Reference)
        .map_or(&[][..], |s| s.fonts.as_slice());
    if let [only] = fonts
        && let Some(n) = only.changes_back
    {
        return format!("--before {n}");
    }
    if fonts.is_empty() {
        return "--against <reference font>".to_owned();
    }
    let mut flags: Vec<String> = fonts
        .iter()
        .map(|f| format!("--against \"{}\"", f.path))
        .collect();
    if let Some(style) = fonts
        .iter()
        .find(|f| f.kind == SetFontKind::Loveletter)
        .and_then(|f| f.style.as_ref())
    {
        flags.push(format!("--against-style \"{style}\""));
    }
    flags.join(" ")
}

/// The score of one read of each set: the font's, the reference's or both,
/// each from the key at its index in `keys`. `saved` says that the answers
/// came from the folders, not from answer files named.
fn one_read(
    dirs: &[PathBuf],
    keys: Vec<(PathBuf, ReadingKey)>,
    font: Option<SetScore>,
    reference: Option<SetScore>,
    (font_at, reference_at): (Option<usize>, Option<usize>),
    saved: bool,
) -> ReadingScore {
    let comparison = font
        .as_ref()
        .zip(reference.as_ref())
        .map(|(f, r)| blind_reading::compare(f, r));
    let holding = |at: Option<usize>, role: SetRole| -> Option<(&ReadingKey, &KeySet)> {
        let key = &keys.get(at?)?.1;
        Some((key, key.set(role)?))
    };
    let conditions = match (
        &comparison,
        holding(font_at, SetRole::Font),
        holding(reference_at, SetRole::Reference),
    ) {
        (Some(c), Some(ours), Some(theirs)) => conditions_differ(ours, theirs, c),
        _ => None,
    };
    let answered =
        font.as_ref().map_or(0, |s| s.answered) + reference.as_ref().map_or(0, |s| s.answered);
    let font_dir = font_at.and_then(|at| dirs.get(at)).unwrap_or(&dirs[0]);
    let font_key = font_at
        .and_then(|at| keys.get(at))
        .map_or(&keys[0].1, |(_, k)| k);
    let confirm = |c: &Comparison| -> String {
        let mut seen = HashSet::new();
        let faults: String = c
            .faults
            .iter()
            .flat_map(|m| m.char.chars())
            .filter(|ch| seen.insert(*ch))
            .collect();
        let again = match font_dir.file_name() {
            Some(name) => font_dir.with_file_name(format!("{}-2", name.to_string_lossy())),
            None => font_dir.join("again"),
        };
        let save = if saved {
            String::new()
        } else {
            format!(
                ", save this read's answers in {}/{ANSWERS_FOLDER}/a and {}/{ANSWERS_FOLDER}/b",
                font_dir.display(),
                font_dir.display()
            )
        };
        let flags = reference_at.and_then(|at| keys.get(at)).map_or_else(
            || "--against <reference font>".to_owned(),
            |(_, k)| reference_flags(k),
        );
        format!(
            " One read's faults can be the reader's noise. To confirm them, read them again on new sheets (`font reading sheets \"{faults}\" {flags} --size {} --seed {} --out {}`, then `font reading read {}`){save}, and score both folders together: `font reading score {} {}`.",
            font_key.size,
            font_key.seed + 1,
            again.display(),
            again.display(),
            font_dir.display(),
            again.display(),
        )
    };
    let next_step = if answered == 0 {
        "No line of the answers names a row of the sheets: each line must start with its row's number, then the row's characters.".to_owned()
    } else if let Some(c) = &comparison
        && let Some(versions) = &c.before_after
    {
        match c.faults.first() {
            Some(m) => format!(
                "The change made {} of the characters harder to read and {} easier. Open the first that it made harder with `glyph show {}`: the reader read it right before the change, and {} after it.{}",
                versions.worse,
                versions.better,
                m.char,
                m.read_as.as_deref().map_or_else(
                    || "skipped it".to_owned(),
                    |read| format!("as {read}")
                ),
                confirm(c),
            ),
            None if c.characters == 0 => "The two sets share no answered character: name the folders of one read and of its control read.".to_owned(),
            None => format!(
                "The change made no character harder to read, and {} easier. To confirm it, write the sheets again with another --seed for another reader.",
                versions.better
            ),
        }
    } else if let Some(c) = &comparison {
        match c.faults.first() {
            Some(m) => format!(
                "Open the first fault with `glyph show {}`: the reader read it right in the reference, and {} in the font.{}",
                m.char,
                m.read_as.as_deref().map_or_else(
                    || "skipped it in the font".to_owned(),
                    |read| format!("as {read}")
                ),
                confirm(c),
            ),
            None if c.characters == 0 => "The two sets share no answered character: name the folders of one read and of its control read.".to_owned(),
            None => "The reader misread no character in the font that it read right in the reference. To confirm it, write the sheets again with another --seed for another reader.".to_owned(),
        }
    } else if let Some(f) = &font {
        if holding(font_at, SetRole::Reference).is_some() {
            format!(
                "The reader misread {} characters in the font. Score the reference's answers too (`font reading read {}`, or --reference-answers): they tell the font's faults from the reader's.",
                f.read_wrong,
                font_dir.display()
            )
        } else if f.misread.is_empty() {
            "The reader read every answered character right.".to_owned()
        } else {
            control_read_step(font_dir, font_key, f)
        }
    } else {
        "Score the font's answers too (--font-answers): the comparison needs both sets.".to_owned()
    };
    let next_step = match &conditions {
        Some(_) => format!(
            "The two sets were read under different conditions, so read the faults again before you change the font (`conditions` says how). {next_step}"
        ),
        None => next_step,
    };
    ReadingScore {
        keys: keys
            .iter()
            .map(|(path, _)| path.display().to_string())
            .collect(),
        font,
        reference,
        comparison,
        conditions,
        reads: None,
        next_step,
    }
}

/// A note that the two sets were read under different conditions, when the
/// reference's set comes from a control read alone and the font's set from
/// a longer read, or one drawn at another size. `None` when both sets come
/// from one read, or the two reads were alike.
fn conditions_differ(
    (font_key, font_set): (&ReadingKey, &KeySet),
    (reference_key, reference_set): (&ReadingKey, &KeySet),
    comparison: &Comparison,
) -> Option<String> {
    // A control read holds the reference's set alone.
    if reference_key.set(SetRole::Font).is_some() {
        return None;
    }
    let sheets =
        |key: &ReadingKey, set: &KeySet| set.rows.len().div_ceil(key.rows_per_sheet.max(1));
    let (ours, theirs) = (
        sheets(font_key, font_set),
        sheets(reference_key, reference_set),
    );
    let longer = font_set.rows.len() > reference_set.rows.len();
    let other_size = font_key.size != reference_key.size;
    if !longer && !other_size {
        return None;
    }
    let mut how = Vec::new();
    if longer {
        let (our_rows, their_rows) = (font_set.rows.len(), reference_set.rows.len());
        how.push(format!(
            "the font's set on {ours} {} of {our_rows} {}, and the reference's on {theirs} {} of {their_rows} {}",
            plural(ours, "sheet"),
            plural(our_rows, "row"),
            plural(theirs, "sheet"),
            plural(their_rows, "row"),
        ));
    }
    if other_size {
        how.push(format!(
            "the font's set at {} pixels per em, and the reference's at {}",
            font_key.size, reference_key.size
        ));
    }
    let mut seen = HashSet::new();
    let faults: String = comparison
        .faults
        .iter()
        .flat_map(|m| m.char.chars())
        .filter(|c| seen.insert(*c))
        .collect();
    let step = if faults.is_empty() {
        String::new()
    } else {
        format!(
            " To read both fairly, set the characters of the faults in both fonts on the same sheets: `font reading sheets \"{faults}\" --against <reference font> --size {} --out <folder>`, then score that folder alone.",
            font_key.size
        )
    };
    Some(format!(
        "The two sets were read under different conditions: {}. A reader gives a short read more care, so some faults may be the reader's slips, not the font's.{step}",
        how.join("; ")
    ))
}

fn plural(n: usize, word: &str) -> String {
    if n == 1 {
        word.to_owned()
    } else {
        format!("{word}s")
    }
}

fn role_name(role: SetRole) -> &'static str {
    match role {
        SetRole::Font => "font",
        SetRole::Reference => "reference",
    }
}

/// The commands of a control read: the characters that the reader got wrong
/// in the font, set again in the font and in a reference, on sheets of the
/// same size, read, and scored on their own. Both sets then hold the same few
/// characters, so the reader gives each the same care. A reference set read
/// alone, on one short sheet beside many long sheets of the font, would get
/// more care, and the reader's slips would count as faults of the font.
fn control_read_step(dir: &Path, key: &ReadingKey, font: &SetScore) -> String {
    let mut seen = HashSet::new();
    let misread: String = font
        .misread
        .iter()
        .flat_map(|m| m.char.chars())
        .filter(|c| seen.insert(*c))
        .collect();
    let control = match dir.file_name() {
        Some(name) => dir.with_file_name(format!("{}-control", name.to_string_lossy())),
        None => dir.join("control"),
    };
    format!(
        "The reader misread {} characters in the font. To tell the font's faults from the reader's, read them again in the font and in a reference, on sheets of the same size: `font reading sheets \"{misread}\" --against <reference font> --size {} --out {}`. Give the reader both sets, each in its own session, then score that read on its own: `font reading score {} --font-answers <file for a> --reference-answers <file for b>`. A reference set read alone, beside the long read of the font, would get more of the reader's care, and the reader's slips would count as faults of the font.",
        seen.len(),
        key.size,
        control.display(),
        control.display(),
    )
}

/// What `font reading sheets --change` or `--since` picked: the font before
/// the changes (the reference), the font right after them when later
/// changes followed, the characters to set, and the reply's account of it.
pub(crate) struct ChangePick {
    pub before: Font,
    pub before_steps: usize,
    /// The font right after the change, and how many changes ago that is;
    /// `None` when the change is the latest, so the font as it stands now.
    pub after: Option<(Font, usize)>,
    pub characters: String,
    pub read: ChangeRead,
}

/// How many users of a glyph to follow up the chain of parts: a part placed
/// in a part placed in a character is two steps.
const USER_DEPTH: usize = 6;

/// The characters to read after change `id` (`since`: that change and every
/// later one): the characters of the glyphs that the changes wrote, and up
/// to `sample` characters built on those glyphs, the most common first (see
/// [`blind_reading::glyphs_written`]).
pub(crate) fn pick_change<S: loveletter_font::FontStore>(
    session: &loveletter_font::Session<S>,
    id: u64,
    since: bool,
    sample: usize,
) -> Result<ChangePick> {
    let (heads, cursor) = session.history_tail(usize::MAX)?;
    let cursor = usize::try_from(cursor)
        .unwrap_or(usize::MAX)
        .min(heads.len());
    let Some(at) = heads.iter().position(|h| h.id == id) else {
        return Err(Error::new(
            ErrorCode::NotFound,
            format!("the history has no change #{id}"),
        )
        .with_hint("Run `history` to list the changes and their ids."));
    };
    if at >= cursor {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("change #{id} is undone, so the font does not show it"),
        )
        .with_hint(format!(
            "Redo it first (`redo --id {id}`), or name a change that `history` lists as applied."
        )));
    }
    let before_steps = cursor - at;
    let after_steps = if since { 0 } else { cursor - at - 1 };
    let (before, taken) = session.font_before(before_steps)?;
    let after = if after_steps > 0 {
        Some(session.font_before(after_steps)?)
    } else {
        None
    };
    let after_font = after.as_ref().map_or(session.font(), |(f, _)| f);

    // The glyphs that the changes wrote, read off the two fonts: both are
    // in memory to draw the sheets anyway.
    let written = blind_reading::glyphs_written(&before, after_font);
    if written.is_empty() {
        return Err(Error::new(
            ErrorCode::Validation,
            if since {
                format!("the changes since #{id} wrote no glyph that the font still has")
            } else {
                format!("change #{id} wrote no glyph that the font still has")
            },
        )
        .with_hint("Name a change that drew glyphs: `history` lists them with what each did."));
    }
    // A glyph's characters, unless it is an alternate form of another.
    let character = |g: &loveletter_font::Glyph| -> Vec<char> {
        if g.alternate.is_none() {
            g.unicodes.clone()
        } else {
            Vec::new()
        }
    };
    let mut seen = HashSet::new();
    let mut written_chars: Vec<char> = written
        .iter()
        .filter_map(|n| after_font.glyphs.get(*n))
        .flat_map(character)
        .filter(|c| seen.insert(*c))
        .collect();

    // Every glyph built on a glyph written, up the chain of parts, read
    // from one pass over the font's references.
    let mut users_of: HashMap<&str, Vec<&str>> = HashMap::new();
    let references = loveletter_font::dependents::all_references(after_font);
    for d in &references {
        users_of
            .entry(d.on.as_str())
            .or_default()
            .push(d.glyph.as_str());
    }
    let mut reached: HashSet<&str> = written.iter().copied().collect();
    let mut frontier: Vec<&str> = written.clone();
    for _ in 0..USER_DEPTH {
        let mut next = Vec::new();
        for name in frontier {
            for user in users_of.get(name).into_iter().flatten() {
                if reached.insert(user) {
                    next.push(*user);
                }
            }
        }
        if next.is_empty() {
            break;
        }
        frontier = next;
    }
    let mut users: Vec<char> = reached
        .iter()
        .filter_map(|n| after_font.glyphs.get(*n))
        .flat_map(character)
        .filter(|c| seen.insert(*c))
        .collect();
    let (rank, order) = frequency_rank(after_font);
    let by_rank = |c: &char| (rank(*c), *c);
    users.sort_by_key(by_rank);
    written_chars.sort_by_key(by_rank);
    let found = users.len();
    users.truncate(sample);

    let read_heads = if since {
        &heads[at..cursor]
    } else {
        &heads[at..=at]
    };
    let characters: String = written_chars.iter().chain(&users).collect();
    let read = ChangeRead {
        changes: read_heads
            .iter()
            .take(50)
            .map(|h| ChangeNamed {
                id: h.id,
                summary: h.summary.clone(),
            })
            .collect(),
        changes_read: read_heads.len(),
        glyphs_written: written.len(),
        glyphs: written.iter().take(200).map(|n| (*n).to_owned()).collect(),
        characters_written: written_chars.into_iter().collect(),
        users: found,
        users_read: users.into_iter().collect(),
        order,
        before_changes_back: taken,
        after_changes_back: after.as_ref().map_or(0, |(_, n)| *n),
    };
    Ok(ChangePick {
        read,
        before,
        before_steps: taken,
        after,
        characters,
    })
}

/// Each character's place in the order of use, most common first, and that
/// order in words: the font's own frequency list when it has one, else the
/// 8,105 characters of the 通用规范汉字表. A traditional form takes the place
/// of its simplified form. A character that the order does not hold comes
/// after every one that it holds.
fn frequency_rank(font: &Font) -> (impl Fn(char) -> usize + use<>, String) {
    let (list, order): (Vec<char>, String) = match &font.frequency_list {
        Some(own) => (
            own.characters.chars().collect(),
            format!("the font's frequency list ({}), most common first", own.name),
        ),
        None => (
            loveletter_font::unihan::ranked().to_vec(),
            "the 8,105 characters of the 通用规范汉字表, most common first; other characters by code point after them".to_owned(),
        ),
    };
    let places: HashMap<char, usize> = list.iter().enumerate().map(|(i, c)| (*c, i)).collect();
    let rank = move |c: char| -> usize {
        places.get(&c).copied().unwrap_or_else(|| {
            loveletter_font::unihan::facts(c)
                .and_then(|f| f.simplified.iter().filter_map(|s| places.get(s)).min())
                .copied()
                .unwrap_or(usize::MAX)
        })
    };
    (rank, order)
}
