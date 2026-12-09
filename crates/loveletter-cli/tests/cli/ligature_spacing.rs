//! CLI blackbox test: the letters of a ligature are spaced as a word is, by
//! their shapes. In a monospace font the letters of a text stand a cell
//! apart, and a narrow `l` keeps a whole cell's white. A ligature is one
//! glyph, so its letters close up, the word stands in the middle of its
//! cells, and two letters never share a column of ink. A ligature also keeps
//! the pen scale that it was given when one of its letters is drawn again.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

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
    assert!(out.status.success() && v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

fn new_font(dir: &Path, monospace: bool) -> std::path::PathBuf {
    let mut cmd = loveletter();
    cmd.args(["font", "new"]).arg(dir).args(["--family", "Lig"]);
    if monospace {
        cmd.args(["--monospace", "600"]);
    }
    let out = cmd.output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let font = dir.join("Lig.designspace");
    ok(&font, &["glyph", "derive", "--all"]);
    font
}

/// The span of each letter's skeleton in a ligature drawn side by side, by
/// the place that its stroke ids name (`p1-`, `p2-` …).
fn letters(font: &Path, ligature: &str) -> Vec<(f64, f64)> {
    let shown = ok(font, &["glyph", "show", ligature]);
    let mut spans: Vec<(f64, f64)> = Vec::new();
    for stroke in shown["glyph"]["strokes"].as_array().unwrap() {
        let id = stroke["id"].as_str().unwrap();
        let place: usize = id[1..id.find('-').unwrap()].parse().unwrap();
        let xs: Vec<f64> = stroke["skeleton"]
            .as_str()
            .unwrap()
            .split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
            .filter(|t| !t.is_empty())
            .map(|t| t.parse::<f64>().unwrap())
            .step_by(2)
            .collect();
        if spans.len() < place {
            spans.resize(place, (f64::MAX, f64::MIN));
        }
        for x in xs {
            spans[place - 1] = (spans[place - 1].0.min(x), spans[place - 1].1.max(x));
        }
    }
    spans
}

#[test]
fn the_letters_of_a_ligature_close_up_in_a_monospace_font() {
    let dir = tempfile::tempdir().unwrap();
    let font = new_font(dir.path(), true);
    ok(
        &font,
        &[
            "glyph",
            "new",
            "hill.word",
            "--ligature-of",
            "h,i,l,l",
            "--whole-word",
        ],
    );
    let spans = letters(&font, "hill.word");
    assert_eq!(spans.len(), 4, "{spans:?}");
    let pen = 78.0;
    for pair in spans.windows(2) {
        let white = pair[1].0 - pair[0].1 - pen;
        // In their cells, i and l stood about 400 units of white apart.
        assert!(
            white < 200.0,
            "the white between two letters is {white}: {spans:?}"
        );
        // And no two letters share a column of ink.
        assert!(
            white >= pen * 0.5 - 1.0,
            "two letters are {white} apart: {spans:?}"
        );
    }
    // The word stands in the middle of its four cells.
    let middle = (spans[0].0 + spans[3].1) / 2.0;
    assert!(
        (middle - 1200.0).abs() < 40.0,
        "the word's middle is at {middle}"
    );
    // A word's ligature is on the grid: its glyph has the cell, and spacers
    // follow it.
    let shown = ok(&font, &["glyph", "show", "hill.word"]);
    assert_eq!(shown["glyph"]["advance"], 600.0);
    // A heavier pen leaves the letters where they stand: the stems of a
    // word are not the crowded stems of one letter.
    ok(
        &font,
        &["glyph", "set-pen-scale", "hill.word", "--scale", "1.25"],
    );
    let bbox = ok(&font, &["glyph", "measure", "hill.word"])["bbox"].clone();
    let (left, right) = (bbox[0].as_f64().unwrap(), bbox[2].as_f64().unwrap());
    assert!(
        left < spans[0].0 && right > spans[3].1,
        "the ink {left}..{right} holds the letters {spans:?}"
    );
}

#[test]
fn a_ligature_keeps_its_own_pen_scale_when_a_letter_is_drawn_again() {
    let dir = tempfile::tempdir().unwrap();
    let font = new_font(dir.path(), true);
    ok(
        &font,
        &[
            "glyph",
            "new",
            "hill.word",
            "--ligature-of",
            "h,i,l,l",
            "--whole-word",
        ],
    );
    ok(
        &font,
        &["glyph", "set-pen-scale", "hill.word", "--scale", "1.25"],
    );
    // A letter changes, and the ligature follows it.
    ok(
        &font,
        &[
            "glyph",
            "transform",
            "h",
            "--scale-x",
            "1.05",
            "--about",
            "centre",
        ],
    );
    let shown = ok(&font, &["glyph", "show", "hill.word"]);
    assert_eq!(
        shown["glyph"]["pen_scale"], 1.25,
        "the scale given to the ligature"
    );
    // Undo puts the letter back, and the ligature keeps its scale then too.
    let latest = ok(&font, &["history", "--limit", "1"])["entries"][0]["id"].to_string();
    ok(&font, &["undo", "--id", &latest]);
    let shown = ok(&font, &["glyph", "show", "hill.word"]);
    assert_eq!(shown["glyph"]["pen_scale"], 1.25, "after the undo");
}

#[test]
fn in_a_proportional_font_the_letters_keep_their_advances() {
    let dir = tempfile::tempdir().unwrap();
    let font = new_font(dir.path(), false);
    ok(
        &font,
        &["glyph", "new", "hill.word", "--ligature-of", "h,i,l,l"],
    );
    let advance = |glyph: &str| {
        ok(&font, &["glyph", "show", glyph])["glyph"]["advance"]
            .as_f64()
            .unwrap()
    };
    // Nothing is kerned yet, so the ligature is as wide as its letters.
    let letters = advance("h") + advance("i") + 2.0 * advance("l");
    assert!((advance("hill.word") - letters).abs() < 0.5);
}

#[test]
fn an_undo_of_a_new_cell_width_puts_the_word_back_as_it_stood() {
    let dir = tempfile::tempdir().unwrap();
    let font = new_font(dir.path(), true);
    ok(
        &font,
        &[
            "glyph",
            "new",
            "hill.word",
            "--ligature-of",
            "h,i,l,l",
            "--whole-word",
        ],
    );
    let before = ok(&font, &["glyph", "show", "hill.word"])["glyph"].clone();
    ok(&font, &["font", "set-monospace", "--advance", "640"]);
    let latest = ok(&font, &["history", "--limit", "1"])["entries"][0]["id"].to_string();
    ok(&font, &["undo", "--id", &latest]);
    let after = ok(&font, &["glyph", "show", "hill.word"])["glyph"].clone();
    assert_eq!(
        after["strokes"], before["strokes"],
        "the letters of the word"
    );
    assert_eq!(after["outline"], before["outline"]);
    assert_eq!(after["advance"], before["advance"]);
}

/// How many separate shapes a glyph's outline has, counting a hole as part
/// of the shape that holds it: the contours that no other contour's box
/// holds.
fn shapes(font: &Path, glyph: &str) -> usize {
    let shown = ok(font, &["glyph", "show", glyph]);
    let boxes: Vec<(f64, f64, f64, f64)> = shown["glyph"]["outline"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            let nums: Vec<f64> = c["path"]
                .as_str()
                .unwrap()
                .split(|ch: char| !(ch.is_ascii_digit() || ch == '.' || ch == '-'))
                .filter_map(|t| t.parse().ok())
                .collect();
            let xs = nums.iter().step_by(2).copied();
            let ys = nums.iter().skip(1).step_by(2).copied();
            (
                xs.clone().fold(f64::MAX, f64::min),
                ys.clone().fold(f64::MAX, f64::min),
                xs.fold(f64::MIN, f64::max),
                ys.fold(f64::MIN, f64::max),
            )
        })
        .collect();
    boxes
        .iter()
        .filter(|a| {
            !boxes
                .iter()
                .any(|b| b != *a && b.0 <= a.0 && b.1 <= a.1 && b.2 >= a.2 && b.3 >= a.3)
        })
        .count()
}

#[test]
fn the_letters_of_a_heavy_ligature_do_not_touch() {
    let dir = tempfile::tempdir().unwrap();
    let font = new_font(dir.path(), true);
    for (name, of) in [("unit.word", "u,n,i,t"), ("tilt.word", "t,i,l,t")] {
        ok(
            &font,
            &["glyph", "new", name, "--ligature-of", of, "--whole-word"],
        );
        let letters: usize = of.split(',').map(|l| shapes(&font, l)).sum();
        for scale in ["1.0", "1.25", "1.4"] {
            ok(&font, &["glyph", "set-pen-scale", name, "--scale", scale]);
            assert_eq!(
                shapes(&font, name),
                letters,
                "{name} at a pen scale of {scale}: each letter stays a shape of its own"
            );
        }
    }
}

#[test]
fn a_pair_inside_a_ligature_takes_the_kern_that_it_wants() {
    // In a table a kern under the smallest worth keeping is left out. Inside
    // a ligature the letters are placed once, so a pair that wants a little
    // gets it: two round letters stand nearer than a round one and a stem.
    let dir = tempfile::tempdir().unwrap();
    let font = new_font(dir.path(), true);
    ok(
        &font,
        &[
            "glyph",
            "new",
            "oon.word",
            "--ligature-of",
            "o,o,n",
            "--whole-word",
        ],
    );
    let spans = letters(&font, "oon.word");
    let round = spans[1].0 - spans[0].1;
    let stem = spans[2].0 - spans[1].1;
    assert!(
        round < stem,
        "o·o stand {round} apart and o·n {stem}: {spans:?}"
    );
}
