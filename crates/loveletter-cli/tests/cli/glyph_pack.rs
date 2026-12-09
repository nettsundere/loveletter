//! CLI blackbox test: an open reads the glyphs whose files did not change
//! from a packed copy (`.loveletter/glyph-pack`), and reads the rest from
//! their files. The pack must change nothing: after the open that writes
//! it, after an edit and its undo, and after another program changed a
//! glyph file in place, every glyph reads the same as with the pack turned
//! off (`LOVELETTER_NO_GLYPH_PACK`).
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use serde_json::Value;

fn run(font: &Path, packed: bool, args: &[&str]) -> Value {
    let mut command = assert_cmd::Command::cargo_bin("loveletter").unwrap();
    if !packed {
        command.env("LOVELETTER_NO_GLYPH_PACK", "1");
    }
    let out = command
        .arg("--font")
        .arg(font)
        .args(args)
        .assert()
        .success();
    let v: Value = serde_json::from_slice(&out.get_output().stdout).unwrap();
    assert_eq!(v["ok"], true, "{v}");
    v["result"].clone()
}

/// Every glyph as `glyph show --all` gives it, with the pack and without.
fn same_both_ways(font: &Path, when: &str) {
    let packed = run(font, true, &["glyph", "show", "--all"]);
    let files = run(font, false, &["glyph", "show", "--all"]);
    assert!(packed == files, "the pack gave other glyphs {when}");
}

/// The glyph file of `name` in the font's UFO.
fn glif(ds: &Path, name: &str) -> PathBuf {
    let dir = ds.parent().unwrap();
    let ufo = std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|e| e == "ufo"))
        .unwrap();
    let contents = std::fs::read_to_string(ufo.join("glyphs/contents.plist")).unwrap();
    let key = format!("<key>{name}</key>");
    let after = &contents[contents.find(&key).unwrap() + key.len()..];
    let file = after
        .split("<string>")
        .nth(1)
        .and_then(|s| s.split("</string>").next())
        .unwrap();
    ufo.join("glyphs").join(file)
}

#[test]
fn the_glyph_pack_gives_the_glyphs_that_the_files_give() {
    let dir = tempfile::tempdir().unwrap();
    let ds = crate::fixtures::font_into(
        &dir.path().join("font"),
        &["--family", "Demo", "--template", "latin-basic"],
        &[&["glyph", "derive", "--all"]],
    );
    // The first open writes the pack; the next reads it.
    run(&ds, true, &["glyph", "list"]);
    assert!(dir.path().join("font/.loveletter/glyph-pack").is_file());
    same_both_ways(&ds, "after the open that wrote it");

    run(
        &ds,
        true,
        &["glyph", "set-advance", "o", "--advance", "640"],
    );
    same_both_ways(&ds, "after an edit");
    let history = run(&ds, true, &["history", "--limit", "1"]);
    let id = history["entries"][0]["id"].to_string();
    run(&ds, true, &["undo", "--id", &id]);
    same_both_ways(&ds, "after an undo");

    // Another program writes the file in place: its name and folder stay,
    // only its content and time move.
    let file = glif(&ds, "n");
    let text = std::fs::read_to_string(&file).unwrap();
    let moved = with_advance(&text, 777);
    assert_ne!(text, moved, "the file names an advance");
    std::fs::write(&file, moved).unwrap();
    same_both_ways(&ds, "after another program changed a glyph file");
    let n = run(&ds, true, &["glyph", "show", "n"]);
    assert_eq!(n["glyph"]["advance"], 777.0, "{n}");
}

/// `text` with the advance width of its `<advance width="…"/>` set to `to`.
fn with_advance(text: &str, to: u32) -> String {
    let start = text.find("<advance width=\"").unwrap() + "<advance width=\"".len();
    let end = start + text[start..].find('"').unwrap();
    format!("{}{to}{}", &text[..start], &text[end..])
}
