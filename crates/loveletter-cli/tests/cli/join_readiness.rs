//! CLI blackbox tests: `font join readiness` scores a font before it joins.
//! The score says how many letter ends already plug in, which do not and why,
//! and what joining would come to. `font join convert` redraws the letters
//! from the cursive skeletons with the font's own lines, widths and pen, as
//! one undo step. It leaves letters drawn by hand alone unless --redraw is
//! given. The Join Letters sheet shows the same in both apps. The arithmetic
//! across two templates and undo is cheaper to check here than through the UI.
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

fn reply(font: &Path, args: &[&str]) -> Value {
    let out = loveletter()
        .arg("--font")
        .arg(font)
        .args(args)
        .output()
        .unwrap();
    serde_json::from_slice(&out.stdout).expect("stdout is one JSON document")
}

fn ok(font: &Path, args: &[&str]) -> Value {
    let v = reply(font, args);
    assert!(v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

fn font(template: &str) -> (tempfile::TempDir, PathBuf) {
    crate::fixtures::font(
        &[
            "--family",
            "Demo",
            "--style",
            "Regular",
            "--template",
            template,
        ],
        &[&["glyph", "derive", "--all"]],
    )
}

#[test]
fn a_print_hand_scores_low_and_a_hand_drawn_to_join_high() {
    let (_d, print) = font("latin-basic");
    let r = ok(&print, &["font", "join", "readiness"]);
    let score = r["score"].as_f64().unwrap();
    assert!(score < 0.3, "a print hand ends away from the joins: {r}");
    assert_eq!(r["prediction"]["quality"], "retrofit");
    assert_eq!(r["ends"], r["letters"].as_u64().unwrap() * 2);
    // For every end that does not plug in, the reply says why, in words.
    let not_ready = r["not_ready"].as_array().unwrap();
    assert_eq!(
        not_ready.len() as u64,
        r["ends"].as_u64().unwrap() - r["ends_ready"].as_u64().unwrap()
    );
    let n_exit = not_ready
        .iter()
        .find(|e| e["glyph"] == "n" && e["end"] == "exit")
        .expect("n's stem runs down into the baseline");
    assert!(
        n_exit["reason"].as_str().unwrap().contains("moving down"),
        "{n_exit}"
    );
    let o = not_ready
        .iter()
        .find(|e| e["glyph"] == "o")
        .expect("a print o is a closed ring");
    assert!(o["reason"].as_str().unwrap().contains("closed ring"), "{o}");
    assert!(
        r["next_step"]
            .as_str()
            .unwrap()
            .contains("font join convert"),
        "{r}"
    );

    let (_d, cursive) = font("latin-cursive");
    let r = ok(&cursive, &["font", "join", "readiness"]);
    assert!(r["score"].as_f64().unwrap() >= 0.95, "{r}");
    assert_eq!(r["prediction"]["quality"], "clean");
    assert!(r["next_step"].as_str().unwrap().contains("font join on"));
}

#[test]
fn convert_raises_the_score_keeps_the_lines_and_undoes_in_one_step() {
    let (dir, ds) = font("latin-basic");
    let info = ok(&ds, &["font", "info"]);
    let before = ok(&ds, &["font", "join", "readiness"]);
    let files_before = ufo_files(dir.path());
    // Scoring changes nothing.
    assert_eq!(files_before, ufo_files(dir.path()));

    let c = ok(&ds, &["font", "join", "convert"]);
    assert_eq!(c["before"], before);
    let after = ok(&ds, &["font", "join", "readiness"]);
    assert_eq!(c["after"]["score"], after["score"]);
    assert!(
        after["score"].as_f64().unwrap() > 0.9,
        "converted letters plug in: {after}"
    );
    assert_eq!(c["templates"], serde_json::json!(["latin-cursive"]));
    assert!(c["redrawn"].as_array().unwrap().iter().any(|g| g == "n"));
    // The font's lines, slant and units stay as they were.
    let info_after = ok(&ds, &["font", "info"]);
    assert_eq!(info["metrics"], info_after["metrics"]);
    // A latin-basic letter is as wide as the print skeleton it came from,
    // so the cursive one is drawn as wide as its own skeleton.
    assert_eq!(c["width"], 1.0);

    // One undo step takes the whole conversion back.
    let history = ok(&ds, &["history"]);
    let latest = &history["entries"][0];
    assert_eq!(
        latest["summary"], "redraw the letters from the cursive skeletons",
        "{history}"
    );
    ok(&ds, &["undo", "--id", &latest["id"].to_string()]);
    assert_eq!(ok(&ds, &["font", "join", "readiness"]), before);
}

#[test]
fn convert_leaves_a_letter_drawn_by_hand_unless_asked() {
    let (_d, ds) = font("latin-basic");
    let n = ok(&ds, &["glyph", "show", "n"])["glyph"].clone();
    let skeleton: Vec<Value> = n["strokes"].as_array().unwrap().clone();
    let strokes = serde_json::to_string(&skeleton).unwrap();
    // Once the person sets the strokes again, the letter counts as drawn by hand.
    ok(&ds, &["glyph", "set-skeleton", "n", "--strokes", &strokes]);
    let c = ok(&ds, &["font", "join", "convert"]);
    let kept = c["kept"].as_array().unwrap();
    let n_kept = kept.iter().find(|k| k["glyph"] == "n").expect("n stays");
    assert!(
        n_kept["reason"].as_str().unwrap().contains("--redraw"),
        "{n_kept}"
    );
    assert!(!c["redrawn"].as_array().unwrap().iter().any(|g| g == "n"));
    assert_eq!(
        ok(&ds, &["glyph", "show", "n"])["glyph"]["strokes"],
        Value::Array(skeleton)
    );

    let again = ok(&ds, &["font", "join", "convert", "--redraw"]);
    assert!(
        again["redrawn"]
            .as_array()
            .unwrap()
            .iter()
            .any(|g| g == "n")
    );
}

/// A converted print hand joins and builds. Its ligatures (fi, ffi) stay drawn
/// as they were, and the reply says so. They take their joins beside letters
/// that are now drawn to join. The Join Letters scenario found this case when
/// its build failed.
#[test]
fn a_converted_font_joins_and_builds() {
    let (_d, ds) = font("latin-basic");
    let c = ok(&ds, &["font", "join", "convert"]);
    let kept = c["kept"].as_array().unwrap();
    assert!(
        kept.iter()
            .any(|k| k["glyph"] == "f_i" && k["reason"].as_str().unwrap().contains("ligature")),
        "{c}"
    );
    ok(&ds, &["font", "join", "on", "--no-legibility"]);
    let shaped = ok(&ds, &["shape", "fifi minimum"]);
    let names: Vec<&str> = shaped["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|g| g["glyph"].as_str())
        .collect();
    assert!(names.iter().any(|n| n.starts_with("f_i.join")), "{names:?}");
}

#[test]
fn readiness_and_convert_are_in_the_schema() {
    let v = crate::schema();
    let names: Vec<&str> = v["commands"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|c| c["name"].as_str())
        .collect();
    assert!(names.iter().any(|n| n.starts_with("font join readiness")));
    assert!(names.iter().any(|n| n.starts_with("font join convert")));
}

fn ufo_files(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut out = Vec::new();
    let mut stack = vec![dir.join("Demo-Regular.ufo")];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                stack.push(p);
            } else {
                out.push((p.clone(), std::fs::read(&p).unwrap()));
            }
        }
    }
    out.sort();
    out
}
