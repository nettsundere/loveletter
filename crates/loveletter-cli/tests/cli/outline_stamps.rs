//! CLI blackbox test: a glyph keeps a stamp of what its outline was drawn
//! from, and a change that does not reach a glyph's drawing leaves its
//! outline undrawn. The stamps must change nothing: two copies of one font,
//! given the same changes, one reading the stamps and one drawing every
//! outline again (`LOVELETTER_DRAW_EVERY_OUTLINE`), end with the same glyph
//! files, byte for byte. The changes reach the parts of composed
//! characters: a part's own pen scale, which a character that draws the part
//! with its own pen does not read, and a part's skeleton, which it does.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

fn run(font: &Path, every: bool, args: &[&str]) -> Value {
    let mut command = assert_cmd::Command::cargo_bin("loveletter").unwrap();
    if every {
        command.env("LOVELETTER_DRAW_EVERY_OUTLINE", "1");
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

/// Every glyph file of the font's UFO, by name.
fn glyph_files(ds: &Path) -> BTreeMap<String, Vec<u8>> {
    let dir = ds.parent().unwrap();
    let ufo: PathBuf = std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|e| e == "ufo"))
        .unwrap();
    std::fs::read_dir(ufo.join("glyphs"))
        .unwrap()
        .flatten()
        .map(|e| {
            (
                e.file_name().to_string_lossy().into_owned(),
                std::fs::read(e.path()).unwrap(),
            )
        })
        .collect()
}

#[test]
fn stamped_outlines_end_as_every_outline_drawn_again() {
    let pen = json!({ "shape": "round", "width": 80.0, "contrast": 0.0 }).to_string();
    let new = ["--family", "Han", "--template", "cjk-basic"];
    let steps: &[&[&str]] = &[&["font", "set-style", "--pen", &pen]];
    let dir = tempfile::tempdir().unwrap();
    let stamped = crate::fixtures::font_into(&dir.path().join("stamped"), &new, steps);
    let drawn = crate::fixtures::font_into(&dir.path().join("drawn"), &new, steps);
    // A part that some character draws squeezed, with its own pen.
    let list = run(&stamped, false, &["glyph", "list"]);
    let character = list["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|g| g["parts"].as_u64().unwrap_or(0) >= 2)
        .and_then(|g| g["name"].as_str())
        .unwrap()
        .to_owned();
    let shown = run(&stamped, false, &["glyph", "show", &character]);
    let part = shown["glyph"]["components"][0]["base"]
        .as_str()
        .unwrap()
        .to_owned();
    for (font, every) in [(&stamped, false), (&drawn, true)] {
        // Draw every glyph with this build, so the stamps are this build's.
        run(font, every, &["font", "redraw"]);
        run(
            font,
            every,
            &["glyph", "set-pen-scale", &part, "--scale", "0.8"],
        );
        run(
            font,
            every,
            &["glyph", "transform", &part, "--scale-x", "0.9"],
        );
        if every {
            run(font, every, &["font", "weight-policy", "one-pen"]);
        } else {
            // The stamped copy keeps outlines here: the timing says how many.
            let out = assert_cmd::Command::cargo_bin("loveletter")
                .unwrap()
                .env("LOVELETTER_TIMING", "1")
                .arg("--font")
                .arg(font)
                .args(["font", "weight-policy", "one-pen"])
                .assert()
                .success();
            let said = String::from_utf8_lossy(&out.get_output().stderr).into_owned();
            assert!(
                said.contains("outlines kept, drawn from what they would be drawn from now"),
                "no outline was kept:\n{said}"
            );
        }
    }
    let (a, b) = (glyph_files(&stamped), glyph_files(&drawn));
    assert_eq!(a.len(), b.len());
    let differ: Vec<&String> = a
        .keys()
        .filter(|name| a.get(*name) != b.get(*name))
        .collect();
    assert!(
        differ.is_empty(),
        "{} glyph files differ, such as {:?} (part {part}, character {character})",
        differ.len(),
        differ.iter().take(5).collect::<Vec<_>>()
    );
}
