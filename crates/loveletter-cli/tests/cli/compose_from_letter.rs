//! CLI blackbox tests: `glyph compose-from-letter` builds a new glyph from
//! another letter's own strokes with mechanical tweaks — mirror, open/close
//! a bowl, add a bar, lengthen a tail — instead of tracing a drawing. The
//! tests check the tweaks on letters whose skeletons are written down here,
//! so the skeleton strings in the reply show what each tweak does.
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

fn run(font: &Path, args: &[&str]) -> (bool, Value) {
    let out = loveletter()
        .arg("--font")
        .arg(font)
        .args(args)
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
    (out.status.success(), v)
}

fn ok(font: &Path, args: &[&str]) -> Value {
    let (success, v) = run(font, args);
    assert!(success && v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

fn fails(font: &Path, args: &[&str]) -> Value {
    let (success, v) = run(font, args);
    assert!(!success && v["ok"] == false, "{args:?}: {v}");
    v["error"].clone()
}

fn new_font(dir: &Path, family: &str, template: &str, upm: &str) -> PathBuf {
    crate::fixtures::font_into(
        dir,
        &["--family", family, "--template", template, "--upm", upm],
        &[],
    )
}

fn glyph(font: &Path, name: &str) -> Value {
    ok(font, &["glyph", "show", name])["glyph"].clone()
}

fn strokes_json(skeleton: &str, role: &str) -> String {
    json!([{ "id": "s0", "role": role, "skeleton": skeleton }]).to_string()
}

/// A font with one glyph `name` drawn from `skeleton` with `role`, advance
/// 500, so every tweak's effect is visible in the skeleton string.
fn source(name: &str, skeleton: &str, role: &str) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "Demo", "none", "1000");
    ok(&ds, &["glyph", "new", name]);
    ok(
        &ds,
        &[
            "glyph",
            "set-skeleton",
            name,
            "--strokes",
            &strokes_json(skeleton, role),
        ],
    );
    (dir, ds)
}

#[test]
fn a_mirror_reflects_the_strokes_about_the_advance() {
    let (_dir, ds) = source("b", "M 100 0 L 200 0", "stem");
    let composed = ok(
        &ds,
        &[
            "glyph",
            "compose-from-letter",
            "d",
            "--from",
            "b",
            "--mirror",
        ],
    );
    assert_eq!(composed["glyph"], "d", "{composed}");
    assert_eq!(composed["from"], "b", "{composed}");
    assert_eq!(composed["status"], "composed", "{composed}");
    assert_eq!(composed["added"], true, "{composed}");
    assert_eq!(composed["replaced"], false, "{composed}");
    assert_eq!(composed["tweaks"]["mirror"], true, "{composed}");

    let d = glyph(&ds, "d");
    assert_eq!(d["status"], "designed", "{d}");
    assert_eq!(d["advance"], 500.0, "{d}");
    assert_eq!(d["strokes"][0]["skeleton"], "M400,0 L300,0", "{d}");
    assert!(!d["outline"].as_array().unwrap().is_empty(), "{d}");
}

#[test]
fn a_bar_is_added_across_the_ink_at_the_height_asked() {
    let (_dir, ds) = source("l", "M 100 0 L 200 0", "stem");
    let composed = ok(
        &ds,
        &[
            "glyph",
            "compose-from-letter",
            "l.bar",
            "--from",
            "l",
            "--add-bar",
            "--bar-at",
            "450",
        ],
    );
    assert_eq!(composed["status"], "composed", "{composed}");

    let t = glyph(&ds, "l.bar");
    let strokes = t["strokes"].as_array().unwrap();
    assert_eq!(strokes.len(), 2, "{t}");
    // The reused stroke is kept as it was set; only the added bar is drawn
    // fresh.
    assert_eq!(strokes[0]["skeleton"], "M 100 0 L 200 0", "{t}");
    assert_eq!(strokes[1]["role"], "crossbar", "{t}");
    assert_eq!(strokes[1]["skeleton"], "M100,450 L200,450", "{t}");
}

#[test]
fn a_bowl_closes_and_opens_back() {
    let (_dir, ds) = source("c", "M 100 100 L 200 100", "bowl");
    ok(
        &ds,
        &[
            "glyph",
            "compose-from-letter",
            "o.closed",
            "--from",
            "c",
            "--close-bowl",
        ],
    );
    assert_eq!(
        glyph(&ds, "o.closed")["strokes"][0]["skeleton"],
        "M100,100 L200,100 L100,100 Z"
    );

    // Opening the closed bowl again removes the straight closing line.
    let reopened = ok(
        &ds,
        &[
            "glyph",
            "compose-from-letter",
            "c.open",
            "--from",
            "o.closed",
            "--open-bowl",
        ],
    );
    assert_eq!(reopened["status"], "composed", "{reopened}");
    assert_eq!(
        glyph(&ds, "c.open")["strokes"][0]["skeleton"],
        "M100,100 L200,100"
    );
}

#[test]
fn a_tail_is_lengthened_straight_down() {
    let (_dir, ds) = source("p", "M 100 0 L 100 -200", "stem");
    ok(
        &ds,
        &[
            "glyph",
            "compose-from-letter",
            "p.long",
            "--from",
            "p",
            "--lengthen-tail",
            "150",
        ],
    );
    assert_eq!(
        glyph(&ds, "p.long")["strokes"][0]["skeleton"],
        "M100,0 L100,-200 L100,-350"
    );
}

#[test]
fn a_glyph_drawn_by_hand_is_left_alone_until_redraw() {
    let (_dir, ds) = source("b", "M 100 0 L 200 0", "stem");
    ok(
        &ds,
        &[
            "glyph",
            "compose-from-letter",
            "d",
            "--from",
            "b",
            "--mirror",
        ],
    );

    // `d` is now drawn by hand (its strokes came from composing). Without
    // --redraw, the command refuses the same build and names the next step.
    let left = ok(
        &ds,
        &[
            "glyph",
            "compose-from-letter",
            "d",
            "--from",
            "b",
            "--mirror",
        ],
    );
    assert_eq!(left["status"], "drawn_by_hand", "{left}");
    assert!(
        left["hint"].as_str().unwrap().contains("--redraw"),
        "{left}"
    );
    assert_eq!(glyph(&ds, "d")["strokes"][0]["skeleton"], "M400,0 L300,0");

    // With --redraw, the command composes it again and replaces the drawing.
    let redrawn = ok(
        &ds,
        &[
            "glyph",
            "compose-from-letter",
            "d",
            "--from",
            "b",
            "--mirror",
            "--redraw",
        ],
    );
    assert_eq!(redrawn["status"], "composed", "{redrawn}");
    assert_eq!(redrawn["replaced"], true, "{redrawn}");
    assert_eq!(redrawn["added"], false, "{redrawn}");
}

#[test]
fn a_missing_source_and_conflicting_tweaks_are_refused_with_a_next_step() {
    let (_dir, ds) = source("b", "M 100 0 L 200 0", "stem");

    let missing = fails(
        &ds,
        &["glyph", "compose-from-letter", "d", "--from", "nope"],
    );
    assert_eq!(missing["code"], "not_found", "{missing}");
    assert!(
        missing["message"]
            .as_str()
            .unwrap()
            .contains("no glyph `nope`"),
        "{missing}"
    );
    assert!(
        missing["hint"].as_str().unwrap().contains("glyph list"),
        "{missing}"
    );

    let conflict = fails(
        &ds,
        &[
            "glyph",
            "compose-from-letter",
            "d",
            "--from",
            "b",
            "--open-bowl",
            "--close-bowl",
        ],
    );
    // The command refuses the two flags together before anything runs, and
    // names both.
    assert_eq!(conflict["code"], "usage", "{conflict}");
    assert!(
        conflict["message"]
            .as_str()
            .unwrap()
            .contains("--open-bowl")
            && conflict["message"]
                .as_str()
                .unwrap()
                .contains("--close-bowl"),
        "{conflict}"
    );
}
