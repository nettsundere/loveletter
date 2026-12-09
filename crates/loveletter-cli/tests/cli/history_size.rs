//! CLI blackbox tests: the history grows with what a change moved, not with
//! what the change was sent. An agent that recomposes a whole Han font on
//! every pass sends every character again each time. Glyph after glyph, it
//! clears the components, sets the strokes and scales the pen.
//!
//! The history keeps each glyph once, without its outline. It keeps nothing
//! for the characters that came out as they were. Undo and redo still give
//! back the font exactly.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use assert_cmd::Command;
use serde_json::{Value, json};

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
    assert!(out.status.success() && v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

fn new_han_font(dir: &Path) -> PathBuf {
    crate::fixtures::font_into(dir, &["--family", "Han", "--template", "cjk-basic"], &[])
}

fn history_bytes(dir: &Path) -> u64 {
    std::fs::metadata(dir.join(".loveletter").join("history.jsonl"))
        .map(|m| m.len())
        .unwrap_or(0)
}

/// The names of the template's characters, which are its ideographs.
fn ideographs(font: &Path) -> Vec<String> {
    let list = ok(font, &["glyph", "list"]);
    list["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["name"].as_str().unwrap().to_owned())
        .filter(|n| n.len() == 7 && u32::from_str_radix(&n[3..], 16).is_ok_and(|c| c >= 0x4E00))
        .collect()
}

/// Each glyph as `glyph show` gives it.
fn shown(font: &Path, names: &[String]) -> Vec<Value> {
    names
        .iter()
        .map(|name| ok(font, &["glyph", "show", name])["glyph"].clone())
        .collect()
}

/// One pass of an agent that recomposes `names`. For each character, the
/// pass clears the components, sets the strokes and scales the pen, the way
/// a recompose of the whole font sends them. `scale_of` gives each
/// character's pen scale.
fn recompose(names: &[String], scale_of: impl Fn(usize) -> f64) -> String {
    let mut ops = Vec::new();
    for (i, name) in names.iter().enumerate() {
        let y = 200.0 + 10.0 * i as f64;
        ops.push(json!({"op": "set_components", "glyph": name, "components": []}));
        ops.push(json!({"op": "set_strokes", "glyph": name, "strokes": [
            {"id": "h1", "role": "crossbar", "skeleton": format!("M 120 {y} L 880 {y}")},
            {"id": "v1", "role": "stem", "skeleton": "M 500 820 L 500 -40"},
            {"id": "p1", "role": "stem", "skeleton": "M 480 600 C 420 420 300 260 140 120"},
        ]}));
        ops.push(json!({"op": "set_advance", "glyph": name, "advance": 1000.0}));
        ops.push(json!({"op": "set_pen_scale", "glyph": name, "scale": scale_of(i)}));
    }
    serde_json::to_string(&ops).unwrap()
}

#[test]
fn a_recompose_records_only_the_characters_it_moved() {
    let dir = tempfile::tempdir().unwrap();
    let font = new_han_font(dir.path());
    let names: Vec<String> = ideographs(&font).into_iter().take(30).collect();
    assert_eq!(names.len(), 30, "cjk-basic has ideographs");
    let fresh = shown(&font, &names);

    let first = recompose(&names, |_| 0.9);
    ok(&font, &["batch", "--ops", &first, "--label", "compose"]);
    let after_first = shown(&font, &names);
    let first_bytes = history_bytes(dir.path());
    // For going back, the history keeps each character once (its strokes,
    // without the outline), not once per op with its outline. So it weighs
    // about as much as the batch itself. (5, not 4, since 2026-10-31: a
    // character placed squeezed in another keeps its box there when it is
    // drawn again, and that glyph is recorded too, as it was.)
    assert!(
        first_bytes < 5 * first.len() as u64,
        "the first pass recorded {first_bytes} bytes for a batch of {}",
        first.len()
    );

    // The same pass again, with one character's pen scale changed.
    let second = recompose(&names, |i| if i == 7 { 1.1 } else { 0.9 });
    ok(&font, &["batch", "--ops", &second, "--label", "compose"]);
    let second_bytes = history_bytes(dir.path()) - first_bytes;
    assert!(
        second_bytes < first_bytes / 10,
        "a pass that moved one character recorded {second_bytes} bytes (the first: {first_bytes})"
    );
    let moved = ok(&font, &["glyph", "show", &names[7]])["glyph"].clone();
    assert_eq!(moved["pen_scale"], json!(1.1));

    // Undo gives back each step exactly, and redo the last.
    let history = ok(&font, &["history"]);
    let ids: Vec<String> = history["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["id"].to_string())
        .collect();
    ok(&font, &["undo", "--id", &ids[0]]);
    assert_eq!(shown(&font, &names), after_first);
    ok(&font, &["redo", "--id", &ids[0]]);
    assert_eq!(
        ok(&font, &["glyph", "show", &names[7]])["glyph"],
        moved,
        "redo sets the moved character again"
    );
    ok(&font, &["undo", "--id", &ids[0]]);
    ok(&font, &["undo", "--id", &ids[1]]);
    assert_eq!(shown(&font, &names), fresh);
}
