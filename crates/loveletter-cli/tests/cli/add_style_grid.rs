//! CLI blackbox tests: a style added at its weight is written on the
//! drawing grid, as a full save of the drawn font would write it. So after a
//! later redraw of one of its glyphs and the undo of that redraw, the file
//! is byte for byte what the add wrote. Below the UI layer because the
//! accessibility tree does not show the bytes of a glyph's file.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use assert_cmd::Command;
use serde_json::Value;

fn loveletter() -> Command {
    static DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    let config = DIR.get_or_init(|| tempfile::tempdir().expect("temp config dir"));
    let mut cmd = Command::cargo_bin("loveletter").expect("binary built by cargo test");
    cmd.env("LOVELETTER_CONFIG_DIR", config.path());
    cmd
}

fn ok(font: &Path, args: &[&str]) -> Value {
    let out = loveletter()
        .arg("--font")
        .arg(font)
        .args(args)
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
    assert_eq!(v["ok"], true, "{args:?}: {v}");
    v["result"].clone()
}

fn latest(ds: &Path, style: &str) -> String {
    ok(ds, &["--in-style", style, "history", "--limit", "1"])["entries"][0]["id"].to_string()
}

/// A Latin font with every placeholder accepted and a Bold style added at
/// its weight. Returns the family's designspace and the Bold UFO.
fn bold_family() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let (dir, ds) = crate::fixtures::font(
        &["--family", "Demo", "--template", "latin-basic"],
        &[
            &["glyph", "derive", "--all"],
            &["font", "add-style", "Bold"],
        ],
    );
    let ufo = dir.path().join("styles/Bold/Demo-Bold.ufo");
    (dir, ds, ufo)
}

/// Whether any number in `text` has more than six decimals. Every saved
/// number sits on the outline grid. A computed float that is off the grid is
/// written with the noise (`102.06258500000001`). A number on the grid never
/// needs more than six decimals.
fn off_grid(text: &str) -> bool {
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'.' {
            let start = i + 1;
            let mut end = start;
            while end < bytes.len() && bytes[end].is_ascii_digit() {
                end += 1;
            }
            if end - start > 6 {
                return true;
            }
            i = end;
        } else {
            i += 1;
        }
    }
    false
}

/// Every glyph file of `ufo`, by its path inside the UFO, with its text.
fn glyph_files(ufo: &Path) -> Vec<(PathBuf, String)> {
    let dir = ufo.join("glyphs");
    let mut out = Vec::new();
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_file() {
            let rel = path.strip_prefix(ufo).unwrap().to_path_buf();
            out.push((rel, std::fs::read_to_string(&path).unwrap()));
        }
    }
    out
}

#[test]
fn a_fresh_added_style_writes_no_off_grid_glyph_files() {
    let (_dir, _ds, ufo) = bold_family();
    let off: Vec<PathBuf> = glyph_files(&ufo)
        .into_iter()
        .filter(|(_, text)| off_grid(text))
        .map(|(path, _)| path)
        .collect();
    assert!(
        off.is_empty(),
        "a fresh Bold writes float noise off the grid in: {off:?}"
    );
}

#[test]
fn undo_of_a_later_redraw_writes_an_added_style_back_to_its_whole_save() {
    let (_dir, ds, ufo) = bold_family();
    // lslash is spaced again at the new weight. Its advance and drawing move
    // by a fractional step, and this path used to leave float noise.
    let glyph = ufo.join("glyphs/lslash.glif");
    let added = std::fs::read(&glyph).unwrap();
    assert!(
        !off_grid(&String::from_utf8_lossy(&added)),
        "added is on grid"
    );

    ok(
        &ds,
        &[
            "--in-style",
            "Bold",
            "glyph",
            "set-skeleton",
            "lslash",
            "--strokes",
            r#"[{"id":"bar","role":"crossbar","skeleton":"M 30 320 L 250 480"}]"#,
        ],
    );
    let redrawn = std::fs::read(&glyph).unwrap();
    assert_ne!(redrawn, added, "the redraw moves the file");

    let id = latest(&ds, "Bold");
    ok(&ds, &["--in-style", "Bold", "undo", "--id", &id]);
    assert_eq!(
        std::fs::read(&glyph).unwrap(),
        added,
        "undo writes the added style back to the byte its whole save wrote"
    );

    ok(&ds, &["--in-style", "Bold", "redo", "--id", &id]);
    assert_eq!(
        std::fs::read(&glyph).unwrap(),
        redrawn,
        "redo draws the glyph again as the change did"
    );
}
