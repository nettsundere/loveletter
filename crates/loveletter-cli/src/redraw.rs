//! `font redraw`: draw every glyph again with this build's engine, and say
//! what that changes. The reply names each glyph that comes out different
//! with how far it moved, and `--sheet` draws those glyphs before and after,
//! so that a dry run shows what the run would do.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use loveletter_font::redraw::Redrawn;
use loveletter_font::{Error, ErrorCode, Font, Result, Session};
use loveletter_format::UfoStore;
use loveletter_render::{ChangeSheet, ChangedPicture, ReachedPictures, SHOWN_FROM};
use serde_json::{Value, json};

use crate::commands::{execute_seen, to_value};

/// How many of the glyphs that are built on a changed glyph a row of the
/// sheet draws.
const SAMPLE: usize = 6;

/// The next step of a dry run that drew no sheet.
const LOOK_AT_SHEET_HINT: &str =
    "Look at each changed glyph before and after: run again with --sheet redraw.png.";
/// The next step of a dry run that drew the sheet.
const KEEP_REDRAW_HINT: &str =
    "Look at the sheet. Run `font redraw` without --dry-run to keep the change.";
/// What to do when a page of the sheet cannot be written.
const SHEET_FOLDER_HINT: &str = "Name a file in a folder that exists and that you can write to.";

pub(crate) fn redraw(
    session: &mut Session<UfoStore>,
    sheet: Option<&Path>,
    dry_run: bool,
) -> Result<Value> {
    let mut redrawn = loveletter_font::redraw::redraw(session.font())?;
    // Drawing the glyphs again redraws this style alone. Each style is
    // drawn again by its own run, and a redrawn alternate carried to
    // another style would bring this style's drawing there.
    crate::commands::keep_in_style(true);
    let reply = match redrawn.op.take() {
        Some(op) => {
            let mut reply = execute_seen(session, op, dry_run, |after, touched| {
                redrawn.follow(after, touched);
            })?;
            // `changed` and `reached` name the glyphs that come out
            // different, and `same_again` the others that the change
            // touched. The op's own list is those three together.
            if let Value::Object(fields) = &mut reply {
                fields.remove("glyphs");
            }
            reply
        }
        None => json!("unchanged"),
    };
    let mut v = to_value(&redrawn)?;
    if let Some(out) = sheet {
        v["sheet"] = loveletter_font::timing::timed("redraw: draw the sheet", || {
            write_sheet(session.font(), &redrawn, out)
        })?;
    }
    let differ = redrawn.changed.len() + redrawn.reached.len();
    let next_step = match (differ, dry_run, sheet) {
        (0, _, _) => None,
        (_, true, None) => Some(LOOK_AT_SHEET_HINT),
        (_, true, Some(_)) => Some(KEEP_REDRAW_HINT),
        (_, false, _) => None,
    };
    if let Some(step) = next_step {
        v["next_step"] = json!(step);
    }
    v["reply"] = reply;
    Ok(v)
}

/// Draw the sheet of `redrawn` into `out`, and into files named after it
/// for the pages after the first. Replies what the sheet shows, in words
/// and by the names of the glyphs on each page.
fn write_sheet(font: &Font, redrawn: &Redrawn, out: &Path) -> Result<Value> {
    // Every glyph that comes out different, with how far it moved and the
    // caption of its pictures: the changed ones, then the reached ones.
    let mut moved: Vec<(&str, f64, String)> = redrawn
        .changed
        .iter()
        .map(|c| {
            let caption = format!(
                "{}: moved {}, box {}, in {}",
                c.glyph,
                units(c.moved),
                units(c.box_moved),
                c.moved_in.join(" ")
            );
            (c.glyph.as_str(), c.moved, caption)
        })
        .collect();
    moved.extend(redrawn.reached.iter().filter_map(|r| {
        let far = r.moved?;
        let caption = format!(
            "{}: moved {}, reached through {}",
            r.glyph,
            units(far),
            r.through.join(" ")
        );
        Some((r.glyph.as_str(), far, caption))
    }));
    let far_of: BTreeMap<&str, f64> = moved.iter().map(|(name, far, _)| (*name, *far)).collect();
    let (shown, small): (Vec<_>, Vec<_>) = moved.iter().partition(|(_, far, _)| *far >= SHOWN_FROM);
    let outlines = |name: &str| {
        let (before, after) = (redrawn.before(name)?, redrawn.after(name)?);
        Some((before.outline.as_slice(), after.outline.as_slice()))
    };
    let changed: Vec<ChangedPicture<'_>> = shown
        .iter()
        .filter_map(|(name, _, caption)| {
            let (before, after) = outlines(name)?;
            Some(ChangedPicture {
                caption: caption.clone(),
                before,
                after,
            })
        })
        .collect();
    // A row for each changed glyph that others are built on, when it or
    // one of them moved far enough to see.
    let mut reached = Vec::new();
    let mut reached_rows = Vec::new();
    for c in &redrawn.changed {
        let users = redrawn.users(&c.glyph);
        let seen = c.moved >= SHOWN_FROM
            || users
                .iter()
                .any(|u| far_of.get(u.as_str()).is_some_and(|far| *far >= SHOWN_FROM));
        if users.is_empty() || !seen {
            continue;
        }
        // The users that moved, furthest first, then the others in the
        // font's order.
        let mut sample: Vec<&String> = users.iter().collect();
        sample.sort_by(|a, b| {
            let far = |name: &String| far_of.get(name.as_str()).copied().unwrap_or(-1.0);
            far(b).total_cmp(&far(a))
        });
        sample.truncate(SAMPLE);
        let names: Vec<&str> = sample.iter().map(|s| s.as_str()).collect();
        reached.push(ReachedPictures {
            caption: format!(
                "{} reaches {} glyphs, {} of them changed: {}",
                c.glyph,
                c.reaches,
                c.reaches_changed,
                names.join(" ")
            ),
            glyphs: names.iter().filter_map(|name| outlines(name)).collect(),
        });
        reached_rows.push(json!({ "glyph": c.glyph, "shown": names }));
    }
    if changed.is_empty() && reached.is_empty() {
        let shows = if moved.is_empty() {
            "Nothing changed, so no sheet was written.".to_owned()
        } else {
            format!(
                "No glyph moved by {SHOWN_FROM} unit or more, so no sheet was written: a picture would show two outlines that look the same."
            )
        };
        return Ok(json!({ "pages": [], "shown": 0, "too_small": small.len(), "shows": shows }));
    }
    let sheet = ChangeSheet {
        title: format!(
            "{} {}: every glyph drawn again, engine {} to {}",
            font.info.family, font.info.style_name, redrawn.engine_was, redrawn.engine
        ),
        em: f64::from(font.metrics.upm.max(1)),
        changed,
        reached,
    };
    let pages = loveletter_render::change_sheet_pages(&sheet)?;
    let mut files = Vec::with_capacity(pages.len());
    for (i, page) in pages.iter().enumerate() {
        let path = page_path(out, i);
        std::fs::write(&path, &page.png).map_err(|e| {
            Error::new(
                ErrorCode::Io,
                format!("cannot write {}: {e}", path.display()),
            )
            .with_hint(SHEET_FOLDER_HINT)
        })?;
        let glyphs: Vec<&str> = shown[page.changed.clone()]
            .iter()
            .map(|(name, _, _)| *name)
            .collect();
        files.push(json!({
            "path": path.display().to_string(),
            "width": page.width,
            "height": page.height,
            "glyphs": glyphs,
            "reached_rows": &reached_rows[page.reached.clone()],
        }));
    }
    let mut shows = format!(
        "Each glyph that moved by {SHOWN_FROM} unit or more, the one that moved furthest first, in three pictures: as the font stores it, as this engine draws it, and both in one place, the stored outline filled grey and the new one as a black line. Above each stand its name, how many units its outline and its ink box moved, and in which piece."
    );
    if !reached_rows.is_empty() {
        shows.push_str(&format!(
            " Then a row for each changed glyph that others are built on: up to {SAMPLE} of them, the ones that moved first, each drawn both ways in one place."
        ));
    }
    if !small.is_empty() {
        shows.push_str(&format!(
            " {} glyphs moved by less than {SHOWN_FROM} unit and have no picture: `changed` gives their numbers.",
            small.len()
        ));
    }
    Ok(json!({
        "path": page_path(out, 0).display().to_string(),
        "pages": files,
        "shown": shown.len(),
        "too_small": small.len(),
        "shows": shows,
    }))
}

/// A number of units as a caption writes it, to a tenth: `59.8`, `25`.
fn units(value: f64) -> String {
    let tenths = (value * 10.0).round() / 10.0;
    format!("{tenths}")
}

/// The file of page `index` (from 0) of the sheet `out`: `out` itself for
/// the first page, then its name with `-2`, `-3` before the extension.
fn page_path(out: &Path, index: usize) -> PathBuf {
    if index == 0 {
        return out.to_path_buf();
    }
    let stem = out.file_stem().map_or_else(
        || "sheet".to_owned(),
        |stem| stem.to_string_lossy().into_owned(),
    );
    let name = match out.extension() {
        Some(extension) => format!("{stem}-{}.{}", index + 1, extension.to_string_lossy()),
        None => format!("{stem}-{}", index + 1),
    };
    out.with_file_name(name)
}
