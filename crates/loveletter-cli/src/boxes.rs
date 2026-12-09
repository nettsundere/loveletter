//! Boxes files: the letters in a picture, each with a name and a box.
//! `font import-glyphs --annotate` proposes them, and `--annotations` traces
//! them. On handwriting, the reader misreads and misplaces letters. With
//! these commands, a person or an agent corrects what the reader found
//! before the letters are traced: name a box, move it, add a box that the
//! reader missed, remove a speck, or join two halves. The picture windows of
//! both apps edit the same file in the same way.

use std::path::{Path, PathBuf};

use loveletter_font::{Error, ErrorCode, Result};
use serde_json::{Value, json};

use crate::BoxesCommand;
use crate::commands::{BoxSpec, Boxes, open_sheet, parse_box};

pub(crate) fn boxes_command(cmd: BoxesCommand, dry_run: bool) -> Result<Value> {
    match cmd {
        BoxesCommand::List { file } => {
            let sheet = read(&file)?;
            Ok(listing(&file, &sheet))
        }
        BoxesCommand::Set {
            file,
            number,
            ch,
            box_at,
            move_by,
            baseline,
        } => {
            let mut sheet = read(&file)?;
            let at = index(&sheet, number, &file)?;
            if ch.is_none() && box_at.is_none() && move_by.is_none() && baseline.is_none() {
                return Err(Error::new(ErrorCode::Usage, "nothing to change")
                    .with_hint("Give --ch, --box, --move or --baseline."));
            }
            let spec = &mut sheet.boxes[at];
            if let Some(ch) = ch {
                spec.ch = letter(&ch)?;
            }
            if let Some(b) = box_at {
                let (x, y, w, h) = parse_box(&b)?;
                (spec.x, spec.y, spec.w, spec.h) = (x, y, w, h);
            }
            if let Some(by) = move_by {
                let (dx, dy) = parse_offset(&by)?;
                spec.x = (spec.x + dx).max(0.0);
                spec.y = (spec.y + dy).max(0.0);
                if let Some(line) = spec.baseline.as_mut() {
                    *line += dy;
                }
            }
            if let Some(line) = baseline {
                spec.baseline = (line >= 0.0).then_some(line);
            }
            on_picture(&file, &sheet, &sheet.boxes[at])?;
            write(&file, &sheet, dry_run)?;
            Ok(changed(&file, &sheet, at, dry_run))
        }
        BoxesCommand::Add {
            file,
            box_at,
            ch,
            at,
        } => {
            let mut sheet = read(&file)?;
            let (x, y, w, h) = parse_box(&box_at)?;
            let spec = BoxSpec {
                ch: letter(ch.as_deref().unwrap_or(""))?,
                x,
                y,
                w,
                h,
                baseline: None,
                advance: None,
                note: None,
            };
            on_picture(&file, &sheet, &spec)?;
            let place = match at {
                Some(n) if n >= 1 && n <= sheet.boxes.len() + 1 => n - 1,
                Some(n) => {
                    return Err(Error::new(
                        ErrorCode::Validation,
                        format!("there is no place {n} among {} boxes", sheet.boxes.len()),
                    )
                    .with_hint(format!(
                        "Give --at from 1 to {}, or leave it out to add at the end.",
                        sheet.boxes.len() + 1
                    )));
                }
                None => sheet.boxes.len(),
            };
            sheet.boxes.insert(place, spec);
            write(&file, &sheet, dry_run)?;
            Ok(changed(&file, &sheet, place, dry_run))
        }
        BoxesCommand::Remove { file, numbers } => {
            let mut sheet = read(&file)?;
            if numbers.is_empty() {
                return Err(Error::new(ErrorCode::Usage, "no box to remove")
                    .with_hint("Name the boxes by number, as `boxes list` counts them."));
            }
            let mut at = numbers
                .iter()
                .map(|n| index(&sheet, *n, &file))
                .collect::<Result<Vec<usize>>>()?;
            at.sort_unstable_by(|a, b| b.cmp(a));
            at.dedup();
            let removed: Vec<Value> = at
                .iter()
                .map(|i| box_json(*i, &sheet.boxes.remove(*i)))
                .collect();
            write(&file, &sheet, dry_run)?;
            let mut reply = listing(&file, &sheet);
            reply["removed"] = Value::Array(removed);
            if dry_run {
                reply["dry_run"] = Value::Bool(true);
            }
            Ok(reply)
        }
        BoxesCommand::Merge {
            file,
            first,
            second,
        } => {
            let mut sheet = read(&file)?;
            let a = index(&sheet, first, &file)?;
            let b = index(&sheet, second, &file)?;
            if a == b {
                return Err(
                    Error::new(ErrorCode::Validation, "a box cannot join itself")
                        .with_hint("Name two different boxes."),
                );
            }
            let joined = union(&sheet.boxes[a], &sheet.boxes[b]);
            let kept = a.min(b);
            sheet.boxes[kept] = joined;
            sheet.boxes.remove(a.max(b));
            write(&file, &sheet, dry_run)?;
            Ok(changed(&file, &sheet, kept, dry_run))
        }
        BoxesCommand::Ink { picture, out } => {
            let img = open_sheet(&picture)?;
            img.save(&out).map_err(|e| {
                Error::new(
                    ErrorCode::Io,
                    format!("cannot write {}: {e}", out.display()),
                )
                .with_hint("Name a .png file in a folder that exists.")
            })?;
            Ok(json!({
                "picture": picture.display().to_string(),
                "out": out.display().to_string(),
                "width": img.width(),
                "height": img.height(),
            }))
        }
    }
}

/// A boxes file as it is written, with its picture path left as the file gives it.
fn read(file: &Path) -> Result<Boxes> {
    let text = std::fs::read_to_string(file).map_err(|e| {
        Error::new(
            ErrorCode::Io,
            format!("cannot read {}: {e}", file.display()),
        )
        .with_hint(
            "Write one with `font import-glyphs --file <picture> --annotate <boxes.json>` \
             or `font scan --file <picture> --annotate <boxes.json>`.",
        )
    })?;
    serde_json::from_str(&text).map_err(|e| {
        Error::new(
            ErrorCode::Format,
            format!("{} is not a boxes file: {e}", file.display()),
        )
        .with_hint("It holds an `image` and `boxes`, each box a `ch` and x, y, w, h.")
    })
}

fn write(file: &Path, sheet: &Boxes, dry_run: bool) -> Result<()> {
    if dry_run {
        return Ok(());
    }
    let text = serde_json::to_string_pretty(sheet)
        .map_err(|e| Error::new(ErrorCode::Internal, format!("cannot write the boxes: {e}")))?;
    std::fs::write(file, text).map_err(|e| {
        Error::new(
            ErrorCode::Io,
            format!("cannot write {}: {e}", file.display()),
        )
    })
}

/// The picture that a boxes file names: an absolute path, or a path next to the file.
fn picture_of(file: &Path, sheet: &Boxes) -> PathBuf {
    let named = PathBuf::from(&sheet.image);
    if named.is_absolute() {
        named
    } else {
        file.parent().unwrap_or(Path::new(".")).join(named)
    }
}

/// A box must overlap its picture: a box outside the picture would trace nothing.
fn on_picture(file: &Path, sheet: &Boxes, spec: &BoxSpec) -> Result<()> {
    let Ok((w, h)) = image::image_dimensions(picture_of(file, sheet)) else {
        // The picture is missing, so there is nothing to measure against. The
        // import reports that when it needs the picture.
        return Ok(());
    };
    if spec.x >= f64::from(w) || spec.y >= f64::from(h) {
        return Err(Error::new(
            ErrorCode::Validation,
            format!(
                "the box at {},{} is off the {w}x{h} picture",
                spec.x, spec.y
            ),
        )
        .with_hint("A box is x,y,w,h in the picture's pixels, from its top left corner."));
    }
    Ok(())
}

/// The box with a given number, counting from 1 as the list does.
fn index(sheet: &Boxes, number: usize, file: &Path) -> Result<usize> {
    if number >= 1 && number <= sheet.boxes.len() {
        return Ok(number - 1);
    }
    Err(Error::new(
        ErrorCode::NotFound,
        format!(
            "there is no box {number}; {} has {}",
            file.display(),
            sheet.boxes.len()
        ),
    )
    .with_hint(format!(
        "Run `loveletter boxes list {}` to see them, numbered from 1.",
        file.display()
    )))
}

/// A box's letter: one character, or none to leave it unnamed.
fn letter(typed: &str) -> Result<String> {
    let mut chars = typed.chars();
    match (chars.next(), chars.next()) {
        (None, _) => Ok(String::new()),
        (Some(ch), None) if !ch.is_whitespace() && !ch.is_control() => Ok(ch.to_string()),
        _ => Err(Error::new(
            ErrorCode::Validation,
            format!("`{typed}` is not one letter"),
        )
        .with_hint("A box holds one letter; give it alone, or \"\" to leave the box unnamed.")),
    }
}

/// `dx,dy` in pixels; either may be negative.
fn parse_offset(spec: &str) -> Result<(f64, f64)> {
    let numbers: Vec<f64> = spec
        .split(',')
        .filter_map(|part| part.trim().parse::<f64>().ok())
        .collect();
    match numbers[..] {
        [dx, dy] => Ok((dx, dy)),
        _ => Err(
            Error::new(ErrorCode::Validation, format!("`{spec}` is not a move")).with_hint(
                "A move is dx,dy in pixels, e.g. --move=-3,2 (right and down are positive).",
            ),
        ),
    }
}

/// The smallest box around both: two halves of one letter become this box.
/// The letter is the first box's, or the second's when the first has none.
fn union(a: &BoxSpec, b: &BoxSpec) -> BoxSpec {
    let x = a.x.min(b.x);
    let y = a.y.min(b.y);
    BoxSpec {
        ch: if a.ch.is_empty() {
            b.ch.clone()
        } else {
            a.ch.clone()
        },
        x,
        y,
        w: (a.x + a.w).max(b.x + b.w) - x,
        h: (a.y + a.h).max(b.y + b.h) - y,
        baseline: a.baseline.or(b.baseline),
        advance: a.advance.or(b.advance),
        note: a.note.clone().or_else(|| b.note.clone()),
    }
}

fn box_json(at: usize, spec: &BoxSpec) -> Value {
    let mut v = serde_json::to_value(spec).unwrap_or(Value::Null);
    if let Value::Object(m) = &mut v {
        m.insert("number".into(), Value::from(at + 1));
    }
    v
}

/// Every box, numbered from 1, with the boxes that are still unnamed listed
/// apart, because they stop an import.
fn listing(file: &Path, sheet: &Boxes) -> Value {
    let unnamed: Vec<usize> = sheet
        .boxes
        .iter()
        .enumerate()
        .filter(|(_, b)| b.ch.is_empty())
        .map(|(i, _)| i + 1)
        .collect();
    let mut reply = json!({
        "file": file.display().to_string(),
        "image": picture_of(file, sheet).display().to_string(),
        "count": sheet.boxes.len(),
        "boxes": sheet.boxes.iter().enumerate().map(|(i, b)| box_json(i, b)).collect::<Vec<_>>(),
        "unnamed": unnamed,
    });
    reply["next"] = Value::String(if unnamed.is_empty() {
        format!(
            "Trace them with `loveletter font import-glyphs --annotations {}`.",
            file.display()
        )
    } else {
        format!(
            "Name the unnamed boxes with `loveletter boxes set {} <number> --ch <letter>`, \
             or remove them, then `font import-glyphs --annotations`.",
            file.display()
        )
    });
    reply
}

fn changed(file: &Path, sheet: &Boxes, at: usize, dry_run: bool) -> Value {
    let mut reply = listing(file, sheet);
    reply["changed"] = box_json(at, &sheet.boxes[at]);
    if dry_run {
        reply["dry_run"] = Value::Bool(true);
    }
    reply
}
