//! CLI blackbox test: a change to a letter's spacing names the letter's
//! relatives that it left behind (`relatives_left_behind`): the glyphs tied
//! to the letter on a side (drawn with some of its strokes, a ligature that
//! starts or ends with it, a glyph built on it) whose side did not move with
//! the letter's, each with the command that moves it the rest of the way.
//! Running that command moves the relative along, and the next change
//! names it no more. After i, l and j were loosened, dotlessi and the f
//! ligatures kept their old sides and nothing said so (2026-11-14).
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use serde_json::Value;

fn ok(font: &Path, args: &[&str]) -> Value {
    let out = assert_cmd::Command::cargo_bin("loveletter")
        .unwrap()
        .arg("--font")
        .arg(font)
        .args(args)
        .assert()
        .success();
    let v: Value = serde_json::from_slice(&out.get_output().stdout).unwrap();
    assert_eq!(v["ok"], true, "{v}");
    v["result"].clone()
}

/// The relatives that `reply` names, as `glyph side` lines.
fn left_behind(reply: &Value) -> Vec<String> {
    reply["relatives_left_behind"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            format!(
                "{} {}",
                r["glyph"].as_str().unwrap(),
                r["side"].as_str().unwrap()
            )
        })
        .collect()
}

#[test]
fn a_letter_moved_names_the_relatives_it_left_behind() {
    let (_dir, ds) = crate::fixtures::font(
        &["--family", "Demo", "--template", "latin-basic"],
        &[&["glyph", "derive", "--all"]],
    );
    let moved = ok(
        &ds,
        &[
            "glyph",
            "set-sidebearings",
            "i",
            "--left-by",
            "16",
            "--right-by",
            "16",
        ],
    );
    let behind = left_behind(&moved);
    for expected in ["dotlessi left", "dotlessi right", "f_i right"] {
        assert!(behind.iter().any(|b| b == expected), "{expected}: {moved}");
    }
    // An accented letter built on dotlessi follows it, and is not named.
    assert!(!behind.iter().any(|b| b.starts_with("iacute")), "{moved}");

    // The command that the reply gives moves dotlessi along.
    let next = moved["relatives_left_behind"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["glyph"] == "dotlessi" && r["side"] == "left")
        .unwrap()["next"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        next,
        "loveletter glyph set-sidebearings dotlessi --left-by 16"
    );
    let before = ok(&ds, &["glyph", "measure", "dotlessi"])["left_sidebearing"]
        .as_f64()
        .unwrap();
    ok(
        &ds,
        &["glyph", "set-sidebearings", "dotlessi", "--left-by", "16"],
    );
    let after = ok(&ds, &["glyph", "measure", "dotlessi"])["left_sidebearing"]
        .as_f64()
        .unwrap();
    assert!((after - before - 16.0).abs() < 0.5, "{before} -> {after}");

    // A letter with no relatives names none, and the field is there.
    let g = ok(&ds, &["glyph", "set-advance", "g", "--advance", "600"]);
    assert_eq!(g["relatives_left_behind"], serde_json::json!([]), "{g}");
}
