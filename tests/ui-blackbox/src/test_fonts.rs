//! The fonts that the scenarios start from: made by the CLI before the app
//! starts, and kept for the next scenario that asks for the same font.
//!
//! A scenario names a font by its recipe: a family, a template, and the
//! commands that the CLI runs on the new font ([`made_font`]). Making a
//! font can take the CLI minutes (one of 21,000 glyphs took 170 s in a
//! measured Windows run), and many scenarios start from the same recipe.
//! So each font is made once, kept in `ui-fixtures/` beside the CLI, and
//! copied for each caller.
//!
//! A kept font is used for as long as the CLI would make the same font from
//! the recipe. The CLI's `version` reply says what its fonts depend on:
//! - the numbers of the drawing engine, the join engine, the Han layout
//!   rule and the kerning measure;
//! - the number of the font format;
//! - each built-in template's digest;
//! - a stamp of the code that makes fonts (`sources`): the font crate with
//!   `Cargo.lock`, the format crate, and the CLI's commands apart from
//!   `main.rs`, which holds their arguments and help;
//! - the versions of the tool and of its font crate.
//!
//! The fonts are kept under a stamp of the whole reply, and each font under
//! a stamp of its recipe. The stamp of the code moves with any change to
//! that code, even one that a person forgot to mark by raising a number.
//! So a stale font cannot slip through a drawing change, and a CLI built
//! again from the same code (the measured build of the same tree, or a
//! change to another crate or to a help text) finds the fonts that were
//! made before.
//!
//! The folder holds, for each stamp of the reply:
//! - `version.json`: the reply that the fonts were made under, for a person
//!   who wonders what made them;
//! - `<recipe stamp>/`: the font of one recipe;
//! - `<recipe stamp>.used`: the recipe as text, written again at each use,
//!   so that its modification time is the font's last use.
//!
//! Fonts that nobody uses go by age. The test process that asks first
//! removes each font that this CLI has not used for two weeks, and each
//! font made under another reply that has not been used for a day. A tree
//! with another reply, such as a branch that raised an engine's number, can
//! share the folder with `main` in the VMs and the container without making
//! its fonts again at each switch.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime};

use anyhow::{Context, Result};

use crate::{cli_binary, cli_ok, say_time};

/// The folder beside the CLI that keeps the fonts.
const FOLDER: &str = "ui-fixtures";

/// The name that the time lines of [`made_font`] carry in place of a
/// scenario's name.
const TEST_FONT: &str = "test font";

/// How long a font made under the CLI's own reply stays unused before it
/// goes. A recipe that no scenario uses any more goes after this time.
const KEPT_FOR_THIS_CLI: Duration = Duration::from_secs(14 * 24 * 3600);

/// How long a font made under another reply stays unused before it goes.
const KEPT_FOR_ANOTHER_CLI: Duration = Duration::from_secs(24 * 3600);

/// How long a folder in which a font is being made may stand before it
/// counts as left behind by a run that stopped.
const LEFT_HALF_MADE: Duration = Duration::from_secs(24 * 3600);

/// The start of the name of a folder in which a font is being made.
const MAKING: &str = ".making-";

/// The end of the name of the file that records a font's last use.
const USED: &str = ".used";

/// A font as the CLI makes it: `font new <dir> --family <family> --template
/// <template>`, then each command of `then` on it, in `dir`. Returns its
/// designspace.
///
/// Each caller gets the files that the CLI wrote, in a copy of its own to
/// change, exactly as if it had run the commands itself. The font itself is
/// made only when no font of the same recipe is kept under the CLI's
/// current reply (see the module's documentation).
pub fn made_font(dir: &Path, family: &str, template: &str, then: &[&[&str]]) -> Result<PathBuf> {
    let asked = Instant::now();
    let made = made_once(family, template, then)?;
    let copying = Instant::now();
    copy_tree(&made, dir)
        .with_context(|| format!("copy {} to {}", made.display(), dir.display()))?;
    say_time(
        TEST_FONT,
        &format!("copy of {family} ({template})"),
        copying,
    );
    say_time(TEST_FONT, &format!("{family} ({template}) in all"), asked);
    Ok(dir.join(format!("{family}.designspace")))
}

/// Where [`made_font`] keeps the font of one recipe. The function makes the
/// font first if no font of this recipe is kept under the CLI's reply.
fn made_once(family: &str, template: &str, then: &[&[&str]]) -> Result<PathBuf> {
    let looked = Instant::now();
    let root = cli_binary()?.with_file_name(FOLDER);
    let reply = version_reply()?;
    let kept = root.join(stamp(reply));
    swept_once(&root, &kept);
    let recipe = recipe(family, template, then);
    let name = stamp(&recipe);
    let made = kept.join(&name);
    let used = kept.join(format!("{name}{USED}"));
    if made.is_dir() {
        // A mark that cannot be written only lets the font go sooner.
        let _ = std::fs::write(&used, &recipe);
        say_time(TEST_FONT, &format!("{family} ({template}) kept"), looked);
        return Ok(made);
    }
    std::fs::create_dir_all(&kept).with_context(|| format!("create {}", kept.display()))?;
    let version = kept.join("version.json");
    if !version.is_file() {
        // The file is for a person; the fonts do not need it.
        let _ = std::fs::write(&version, reply);
    }
    // The font is made in a separate folder and moved in whole. So a run
    // that stops halfway, or another test process that makes the same font,
    // never leaves a half-made font behind.
    let work = tempfile::Builder::new()
        .prefix(MAKING)
        .tempdir_in(&kept)
        .with_context(|| format!("make a folder in {}", kept.display()))?;
    let dir = work.path().to_str().context("a fixture path is UTF-8")?;
    let step = Instant::now();
    cli_ok(
        None,
        &[
            "font",
            "new",
            dir,
            "--family",
            family,
            "--template",
            template,
        ],
    )?;
    say_time(TEST_FONT, &format!("{family}: font new {template}"), step);
    let ds = work.path().join(format!("{family}.designspace"));
    for args in then {
        let step = Instant::now();
        cli_ok(Some(&ds), args)?;
        say_time(TEST_FONT, &format!("{family}: {}", args.join(" ")), step);
    }
    // The mark comes before the font, so a font in place always has one.
    let _ = std::fs::write(&used, &recipe);
    let work = work.keep();
    match std::fs::rename(&work, &made) {
        Ok(()) => Ok(made),
        // Another process made it first, and its font is the same.
        Err(_) if made.is_dir() => {
            let _ = std::fs::remove_dir_all(&work);
            Ok(made)
        }
        Err(e) => Err(e).with_context(|| format!("move {} to {}", work.display(), made.display())),
    }
}

/// The CLI's `version` reply as text, asked once per test process.
fn version_reply() -> Result<&'static str> {
    static REPLY: OnceLock<String> = OnceLock::new();
    if let Some(reply) = REPLY.get() {
        return Ok(reply);
    }
    let asked = Instant::now();
    let reply = cli_ok(None, &["version"])?.to_string();
    say_time(TEST_FONT, "the CLI's version reply", asked);
    Ok(REPLY.get_or_init(|| reply))
}

/// A recipe as text: the family, the template, and each command with its
/// words kept apart, so that `["a b"]` and `["a", "b"]` differ.
fn recipe(family: &str, template: &str, then: &[&[&str]]) -> String {
    serde_json::json!({ "family": family, "template": template, "then": then }).to_string()
}

/// A stamp of `text`: 64-bit FNV-1a, as 16 hex digits. It is the same in
/// every build and on every platform, so a font that one build of the tests
/// kept is found by the next.
fn stamp(text: &str) -> String {
    let hash = text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{hash:016x}")
}

/// Remove the fonts that nobody has used for long enough, once per test
/// process (see the module's documentation).
fn swept_once(root: &Path, kept: &Path) {
    static SWEPT: OnceLock<()> = OnceLock::new();
    SWEPT.get_or_init(|| {
        let began = Instant::now();
        sweep(root, kept, SystemTime::now());
        say_time(TEST_FONT, "the sweep of unused fonts", began);
    });
}

/// Remove from `root` each font that nobody has used for long enough at
/// `now`, and each folder of another reply that holds no font afterwards.
/// `kept` is the folder of the CLI's current reply. That folder stays even
/// when it is empty, since another test process may be about to make a
/// font in it.
fn sweep(root: &Path, kept: &Path, now: SystemTime) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let this_cli = path == kept;
        let keep_for = if this_cli {
            KEPT_FOR_THIS_CLI
        } else {
            KEPT_FOR_ANOTHER_CLI
        };
        let fonts_left = swept_reply(&path, keep_for, now);
        if !this_cli && !fonts_left {
            let _ = std::fs::remove_dir_all(&path);
        }
    }
}

/// Remove from the folder of one reply each font unused for longer than
/// `keep_for`, and each half-made font older than [`LEFT_HALF_MADE`].
/// Returns whether any font, made or being made, is left.
fn swept_reply(folder: &Path, keep_for: Duration, now: SystemTime) -> bool {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return false;
    };
    let mut fonts_left = false;
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if path.is_dir() {
            let used = folder.join(format!("{name}{USED}"));
            let (since, limit) = if name.starts_with(MAKING) {
                (unused_for(&path, now), LEFT_HALF_MADE)
            } else if used.is_file() {
                (unused_for(&used, now), keep_for)
            } else {
                // A font without its mark: one that an older version of
                // this module kept, which wrote no marks. It goes by the
                // time that it was made.
                (unused_for(&path, now), keep_for)
            };
            if since > limit {
                let _ = std::fs::remove_dir_all(&path);
                let _ = std::fs::remove_file(&used);
            } else {
                fonts_left = true;
            }
        } else if let Some(font) = name.strip_suffix(USED)
            && !folder.join(font).is_dir()
            && unused_for(&path, now) > LEFT_HALF_MADE
        {
            // The mark of a font that was never moved in.
            let _ = std::fs::remove_file(&path);
        }
    }
    fonts_left
}

/// How long ago `path` was last written, at `now`. A path whose time cannot
/// be read counts as written just now, so that it stays.
fn unused_for(path: &Path, now: SystemTime) -> Duration {
    std::fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|written| now.duration_since(written).ok())
        .unwrap_or_default()
}

fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

// Why not the CLI or the UI: the stamps and the sweep decide which font a
// scenario starts from before the app runs, so no scenario can see them. A
// font that a changed CLI made needs two builds of the CLI, and a font that
// nobody used for two weeks needs two weeks; one test run has neither. The
// stamps are plain functions of the reply and the recipe, and the sweep
// takes the time as a value, so these tests need no CLI and wait for nothing.
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::path::Path;
    use std::time::{Duration, SystemTime};

    use serde_json::{Value, json};

    use super::{
        KEPT_FOR_ANOTHER_CLI, KEPT_FOR_THIS_CLI, LEFT_HALF_MADE, MAKING, USED, recipe, stamp, sweep,
    };

    /// A reply of the shape that `loveletter version` gives.
    fn reply() -> Value {
        json!({
            "name": "Loveletter",
            "author": "someone",
            "repository": "https://example.org/loveletter",
            "description": "a font tool",
            "version": "0.1.0",
            "font": "0.1.0",
            "kern_measure": 8,
            "join_engine": 2,
            "draw_engine": 21,
            "layout_engine": 3,
            "format": 31,
            "templates": { "latin-basic": "0011223344556677", "cjk-basic": "8899aabbccddeeff" },
            "sources": { "cli": "0123456789abcdef", "font": "fedcba9876543210", "format": "0f1e2d3c4b5a6978" },
        })
    }

    #[test]
    fn the_same_reply_gives_the_same_stamp() {
        assert_eq!(stamp(&reply().to_string()), stamp(&reply().to_string()));
        // The text of a reply that the CLI printed and the tests read again.
        let read: Value = serde_json::from_str(&reply().to_string()).unwrap();
        assert_eq!(stamp(&read.to_string()), stamp(&reply().to_string()));
    }

    #[test]
    fn each_number_and_stamp_of_the_reply_moves_the_stamp() {
        let before = stamp(&reply().to_string());
        let moves: [(&str, Value); 7] = [
            ("draw_engine", json!(22)),
            ("join_engine", json!(3)),
            ("layout_engine", json!(4)),
            ("kern_measure", json!(9)),
            ("format", json!(32)),
            ("version", json!("0.2.0")),
            ("font", json!("0.2.0")),
        ];
        for (field, value) in moves {
            let mut moved = reply();
            moved[field] = value;
            assert_ne!(stamp(&moved.to_string()), before, "{field}");
        }
        let mut drawn_again = reply();
        drawn_again["templates"]["cjk-basic"] = json!("8899aabbccddee00");
        assert_ne!(stamp(&drawn_again.to_string()), before, "a template");
        for part in ["cli", "font", "format"] {
            let mut changed = reply();
            changed["sources"][part] = json!("ffffffffffffffff");
            assert_ne!(stamp(&changed.to_string()), before, "the {part} code");
        }
        let mut added = reply();
        added["templates"]["thai-basic"] = json!("0123456789abcdef");
        assert_ne!(stamp(&added.to_string()), before, "a new template");
    }

    #[test]
    fn the_stamp_is_the_same_on_every_platform() {
        // FNV-1a of "a": the published test vector, so the stamp does not
        // depend on the standard library's hasher, which may change.
        assert_eq!(stamp("a"), "af63dc4c8601ec8c");
    }

    #[test]
    fn a_recipe_moves_with_each_word() {
        let base = recipe("Demo", "latin-basic", &[&["glyph", "derive", "--all"]]);
        assert_eq!(
            base,
            recipe("Demo", "latin-basic", &[&["glyph", "derive", "--all"]])
        );
        let others = [
            recipe("Other", "latin-basic", &[&["glyph", "derive", "--all"]]),
            recipe("Demo", "latin-cursive", &[&["glyph", "derive", "--all"]]),
            recipe("Demo", "latin-basic", &[&["glyph", "derive"]]),
            recipe("Demo", "latin-basic", &[&["glyph", "derive --all"]]),
            recipe("Demo", "latin-basic", &[&["glyph", "derive"], &["--all"]]),
            recipe("Demo", "latin-basic", &[]),
        ];
        for other in others {
            assert_ne!(stamp(&other), stamp(&base), "{other}");
        }
    }

    /// Put a font, its mark and their times in `folder`.
    fn font(folder: &Path, name: &str, made_ago: Duration, used_ago: Option<Duration>) {
        let now = SystemTime::now();
        let font = folder.join(name);
        std::fs::create_dir_all(font.join("Demo.ufo")).unwrap();
        std::fs::write(font.join("Demo.designspace"), "<designspace/>").unwrap();
        set_time(&font, now - made_ago);
        if let Some(ago) = used_ago {
            let used = folder.join(format!("{name}{USED}"));
            std::fs::write(&used, "{}").unwrap();
            set_time(&used, now - ago);
        }
    }

    fn set_time(path: &Path, when: SystemTime) {
        let mut open = std::fs::OpenOptions::new();
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            // FILE_WRITE_ATTRIBUTES, and FILE_FLAG_BACKUP_SEMANTICS, without
            // which Windows opens no folder.
            open.access_mode(0x100).custom_flags(0x0200_0000);
        }
        #[cfg(not(windows))]
        {
            // A folder opens only for reading, and its owner may set its time.
            open.read(true);
        }
        open.open(path)
            .and_then(|file| file.set_modified(when))
            .unwrap_or_else(|e| panic!("set the time of {}: {e}", path.display()));
    }

    const HOUR: Duration = Duration::from_secs(3600);

    #[test]
    fn the_sweep_removes_only_fonts_unused_for_long_enough() {
        let root = tempfile::tempdir().unwrap();
        let current = root.path().join("current");
        let other = root.path().join("other");
        let gone = root.path().join("gone");
        std::fs::create_dir_all(&current).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        std::fs::create_dir_all(&gone).unwrap();
        let week = 7 * 24 * HOUR;
        // This CLI's fonts: one used a week ago stays, one unused for
        // longer than two weeks goes.
        font(&current, "recent", 3 * week, Some(week));
        font(&current, "stale", 3 * week, Some(KEPT_FOR_THIS_CLI + HOUR));
        // A font being made now stays; one left half made long ago goes.
        std::fs::create_dir_all(current.join(format!("{MAKING}now"))).unwrap();
        let left = current.join(format!("{MAKING}left"));
        std::fs::create_dir_all(&left).unwrap();
        set_time(&left, SystemTime::now() - LEFT_HALF_MADE - HOUR);
        // Another reply's fonts: used an hour ago stays, used two days ago goes.
        font(&other, "fresh", week, Some(HOUR));
        font(&other, "old", week, Some(KEPT_FOR_ANOTHER_CLI + HOUR));
        // A folder of another reply whose only font goes is removed whole.
        font(&gone, "old", week, Some(KEPT_FOR_ANOTHER_CLI + HOUR));
        std::fs::write(gone.join("version.json"), "{}").unwrap();

        sweep(root.path(), &current, SystemTime::now());

        assert!(current.join("recent").is_dir());
        assert!(current.join(format!("recent{USED}")).is_file());
        assert!(!current.join("stale").exists());
        assert!(!current.join(format!("stale{USED}")).exists());
        assert!(current.join(format!("{MAKING}now")).is_dir());
        assert!(!left.exists());
        assert!(other.join("fresh").is_dir());
        assert!(!other.join("old").exists());
        assert!(!gone.exists());
    }

    #[test]
    fn the_sweep_keeps_the_current_folder_even_when_it_is_empty() {
        let root = tempfile::tempdir().unwrap();
        let current = root.path().join("current");
        font(
            &current,
            "stale",
            KEPT_FOR_THIS_CLI * 2,
            Some(KEPT_FOR_THIS_CLI + HOUR),
        );
        sweep(root.path(), &current, SystemTime::now());
        assert!(current.is_dir());
        assert!(!current.join("stale").exists());
    }

    #[test]
    fn a_font_kept_without_a_mark_goes_by_the_time_that_it_was_made() {
        // The folders that the tests kept before the marks: one per build
        // of the CLI, a font in each with no mark.
        let root = tempfile::tempdir().unwrap();
        let current = root.path().join("current");
        std::fs::create_dir_all(&current).unwrap();
        let by_build = root.path().join("0123456789abcdef");
        font(
            &by_build,
            "made-long-ago",
            KEPT_FOR_ANOTHER_CLI + HOUR,
            None,
        );
        let today = root.path().join("fedcba9876543210");
        font(&today, "made-today", HOUR, None);
        sweep(root.path(), &current, SystemTime::now());
        assert!(!by_build.exists());
        assert!(today.join("made-today").is_dir());
    }
}
