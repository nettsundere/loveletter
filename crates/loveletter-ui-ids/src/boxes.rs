//! The boxes around the letters of a picture, as the "Import Letters from a
//! Picture" window keeps them, and the commands that the window runs on
//! them. A boxes file is what `font scan --annotate` and `font import-glyphs
//! --annotate` write and what `font import-glyphs --annotations` reads. The
//! window only adds the manual work between two commands: naming a box,
//! moving it, joining two boxes that are one letter, removing a speck.
//!
//! The Windows app keeps its boxes here. The macOS and GTK apps keep copies
//! of their own, from before this module, until they move onto it.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use loveletter_ui_text::{tr, trf};

/// One box on the picture: where a letter is, and which letter it is.
#[derive(Debug, Clone, PartialEq)]
pub struct LetterBox {
    pub letter: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    /// The row's baseline when it is not the box's own bottom. It is kept
    /// unchanged, so that the baselines of a proposal survive a correction.
    pub baseline: Option<f64>,
}

impl LetterBox {
    /// The box as the boxes file holds it.
    pub fn to_json(&self) -> serde_json::Value {
        let mut value = serde_json::json!({
            "ch": self.letter,
            "x": self.x,
            "y": self.y,
            "w": self.w,
            "h": self.h,
        });
        if let Some(baseline) = self.baseline {
            value["baseline"] = serde_json::json!(baseline);
        }
        value
    }

    /// A box from the boxes file, when the entry is one.
    pub fn from_json(value: &serde_json::Value) -> Option<Self> {
        Some(Self {
            letter: value["ch"].as_str()?.to_owned(),
            x: value["x"].as_f64()?,
            y: value["y"].as_f64()?,
            w: value["w"].as_f64()?,
            h: value["h"].as_f64()?,
            baseline: value["baseline"].as_f64(),
        })
    }

    /// Whether the point, in the picture's pixels, lies inside the box.
    pub fn contains(&self, (x, y): (f64, f64)) -> bool {
        x >= self.x && x <= self.x + self.w && y >= self.y && y <= self.y + self.h
    }

    /// The box moved by `dx, dy` pixels, kept inside the picture's top and
    /// left edges. Its row's baseline, when it has its own, moves with it.
    pub fn moved(&self, dx: f64, dy: f64) -> LetterBox {
        let x = (self.x + dx).max(0.0);
        let y = (self.y + dy).max(0.0);
        LetterBox {
            x,
            y,
            baseline: self.baseline.map(|b| b + (y - self.y)),
            ..self.clone()
        }
    }

    /// The box with its bottom right corner at `corner`, never smaller than
    /// a pixel.
    pub fn reshaped(&self, corner: (f64, f64)) -> LetterBox {
        LetterBox {
            w: (corner.0 - self.x).max(1.0),
            h: (corner.1 - self.y).max(1.0),
            ..self.clone()
        }
    }

    /// The box at the place `x, y, w, h`, with its row's baseline moved as
    /// far as its top moved.
    pub fn placed(&self, x: f64, y: f64, w: f64, h: f64) -> LetterBox {
        LetterBox {
            x,
            y,
            w,
            h,
            baseline: self.baseline.map(|b| b + (y - self.y)),
            ..self.clone()
        }
    }

    /// Where the box is, in the form that the place field shows.
    pub fn place(&self) -> String {
        crate::box_place(self.x, self.y, self.w, self.h)
    }

    /// The box's value for a screen reader and a test: its letter and place.
    pub fn value(&self) -> String {
        crate::box_value(&self.letter, self.x, self.y, self.w, self.h)
    }

    /// The smallest box around both boxes: what two halves of one letter
    /// become. It takes this box's letter, or the other's when this one has
    /// none.
    pub fn union(&self, other: &LetterBox) -> LetterBox {
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        LetterBox {
            letter: if self.letter.is_empty() {
                other.letter.clone()
            } else {
                self.letter.clone()
            },
            x,
            y,
            w: (self.x + self.w).max(other.x + other.w) - x,
            h: (self.y + self.h).max(other.y + other.h) - y,
            baseline: self.baseline.or(other.baseline),
        }
    }
}

/// The box under a point: the smallest one, so that a speck inside a
/// letter's box can still be picked.
pub fn box_at(boxes: &[LetterBox], point: (f64, f64)) -> Option<usize> {
    boxes
        .iter()
        .enumerate()
        .filter(|(_, b)| b.contains(point))
        .min_by(|(_, a), (_, b)| (a.w * a.h).total_cmp(&(b.w * b.h)))
        .map(|(i, _)| i)
}

/// The box whose bottom right corner lies within `reach` picture pixels of
/// a point: the box to reshape.
pub fn corner_at(boxes: &[LetterBox], point: (f64, f64), reach: f64) -> Option<usize> {
    boxes.iter().position(|b| {
        (point.0 - (b.x + b.w)).abs() <= reach && (point.1 - (b.y + b.h)).abs() <= reach
    })
}

/// The boxes file beside a picture: `sheet.png` keeps its boxes in
/// `sheet.boxes.json`.
pub fn boxes_file_of(picture: &Path) -> PathBuf {
    picture.with_extension("boxes.json")
}

/// A boxes file as the command line writes it: the picture that it names,
/// and its boxes.
pub fn read_boxes_file(file: &Path) -> Result<(PathBuf, Vec<LetterBox>), String> {
    let text =
        std::fs::read_to_string(file).map_err(|e| trf!("cannot read {}: {}", file.display(), e))?;
    let sheet: serde_json::Value = serde_json::from_str(&text)
        .map_err(|e| trf!("{} is not a boxes file: {}", file.display(), e))?;
    let image = sheet["image"]
        .as_str()
        .ok_or(tr!("the boxes file names no picture"))?;
    let picture = PathBuf::from(image);
    let picture = if picture.is_absolute() {
        picture
    } else {
        file.parent().unwrap_or(Path::new(".")).join(picture)
    };
    let boxes = sheet["boxes"]
        .as_array()
        .map(|list| list.iter().filter_map(LetterBox::from_json).collect())
        .unwrap_or_default();
    Ok((picture, boxes))
}

/// Write the boxes file that the command line reads.
pub fn write_boxes_file(file: &Path, picture: &Path, boxes: &[LetterBox]) -> Result<(), String> {
    let sheet = serde_json::json!({
        "image": picture.display().to_string(),
        "boxes": boxes.iter().map(LetterBox::to_json).collect::<Vec<_>>(),
    });
    let text = serde_json::to_string_pretty(&sheet).map_err(|e| e.to_string())?;
    std::fs::write(file, text).map_err(|e| trf!("cannot write {}: {}", file.display(), e))
}

/// The `result` of a command that the window ran, or its error in plain
/// words with the next step. `None` when Cancel stopped the command before
/// it changed anything.
pub fn command_result(
    run: loveletter_font::Result<loveletter_format::CommandRun>,
) -> Result<Option<serde_json::Value>, String> {
    let reply = match run {
        Ok(loveletter_format::CommandRun::Replied(reply)) => reply,
        Ok(loveletter_format::CommandRun::Stopped) => return Ok(None),
        Err(e) => return Err(loveletter_ui_text::message(&e.to_string())),
    };
    if reply["ok"] != true {
        let message = reply["error"]["message"]
            .as_str()
            .unwrap_or(tr!("the command failed"));
        let hint = reply["error"]["hint"].as_str().unwrap_or("");
        let message = loveletter_ui_text::message(message);
        return Err(if hint.is_empty() {
            message
        } else {
            trf!("{}. {}", message, loveletter_ui_text::message(hint))
        });
    }
    Ok(Some(reply["result"].clone()))
}

/// What runs one command of the window: the command's words in, its
/// `result` out, or `None` once Cancel stopped it.
pub type Run<'a> = &'a dyn Fn(&[String]) -> Result<Option<serde_json::Value>, String>;

/// The file that Show Ink writes the ink of `picture` to: one per picture
/// and per running app, in the temporary folder, so two windows never share
/// one.
pub fn ink_file(picture: &Path) -> PathBuf {
    let stem = picture
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    std::env::temp_dir().join(format!("loveletter-ink-{}-{stem}.png", std::process::id()))
}

/// Show Ink: write the ink of `picture` to `out` with `boxes ink`, and say
/// so. The reply's size goes into the line, so the person sees that the ink
/// covers the whole picture.
pub fn write_ink(run: Run, picture: &Path, out: &Path) -> Result<String, String> {
    let args = [
        "boxes".to_string(),
        "ink".to_string(),
        picture.display().to_string(),
        "--out".to_string(),
        out.display().to_string(),
    ];
    match run(&args)? {
        Some(reply) => Ok(crate::ink_shown_line(
            reply["width"].as_u64().unwrap_or(0),
            reply["height"].as_u64().unwrap_or(0),
        )),
        None => Ok(crate::reading_cancelled_line()),
    }
}

/// Propose boxes for `picture` into `file`: the text recogniser's boxes,
/// or the boxes of the ink's own shapes.
///
/// Two commands look at the sheet:
/// - `font scan --annotate` writes every shape in the ink. It names the
///   shapes by `letters` in reading order when the counts agree, and leaves
///   them blank otherwise.
/// - `font import-glyphs --annotate` writes what the recogniser could read.
///
/// Old type defeats the recogniser (22 boxes of 68 on a 1707 sheet). So
/// this function takes the ink's boxes whenever the person named the sheet
/// and the counts agree, and whenever the recogniser found fewer shapes than
/// the ink has. The reply says which proposal was taken and why.
///
/// Both commands write to files of their own. This function writes `file`
/// last, once they are done, so a reading that Cancel stopped halfway leaves
/// the boxes file as it was, and the reply says so.
pub fn propose_boxes(
    run: Run,
    picture: &Path,
    letters: &str,
    file: &Path,
    cancelled: &AtomicBool,
) -> Result<String, String> {
    let stem = picture
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ink_file =
        std::env::temp_dir().join(format!("loveletter-ink-{}-{stem}.json", std::process::id()));
    let read_file = std::env::temp_dir().join(format!(
        "loveletter-read-{}-{stem}.json",
        std::process::id()
    ));
    // With no letters typed, the scan writes the ink's shapes without names.
    let words = |command: &str, out: &Path| {
        let mut args = vec![
            "font".to_string(),
            command.to_string(),
            "--file".to_string(),
            picture.display().to_string(),
            "--annotate".to_string(),
            out.display().to_string(),
        ];
        if !letters.is_empty() {
            args.push("--letters".to_string());
            args.push(letters.to_string());
        }
        args
    };
    let ink = run(&words("scan", &ink_file)).map(|reply| {
        reply.map(|reply| {
            (
                reply["boxes"].as_u64().unwrap_or(0) as usize,
                reply["named"] == true,
            )
        })
    });
    // When the reading is cancelled during the scan, the recogniser is not
    // run.
    let reader = match &ink {
        Ok(None) => Ok(None),
        _ => run(&words("import-glyphs", &read_file))
            .map(|reply| reply.map(|reply| reply["boxes"].as_u64().unwrap_or(0) as usize)),
    };
    // Take the chosen proposal into the boxes file, unless Cancel came
    // while the commands were finishing.
    let take = |from: &Path, line: String| {
        if cancelled.load(Ordering::Relaxed) {
            return Ok(crate::reading_cancelled_line());
        }
        read_boxes_file(from)
            .and_then(|(_, boxes)| write_boxes_file(file, picture, &boxes))
            .map(|()| line)
    };
    let outcome = match (&ink, &reader) {
        (Ok(None), _) | (_, Ok(None)) => Ok(crate::reading_cancelled_line()),
        (Ok(Some((shapes, named))), reader_seen) => {
            let read = reader_seen.as_ref().ok().and_then(|r| *r).unwrap_or(0);
            if *named || read < *shapes {
                take(&ink_file, crate::ink_boxes_line(*shapes, read, *named))
            } else {
                take(&read_file, crate::proposed_line(read))
            }
        }
        (Err(_), Ok(Some(read))) => take(&read_file, crate::proposed_line(*read)),
        (Err(ink_why), Err(reader_why)) => Err(format!("{reader_why} ({ink_why})")),
    };
    let _ = std::fs::remove_file(&ink_file);
    let _ = std::fs::remove_file(&read_file);
    outcome
}
