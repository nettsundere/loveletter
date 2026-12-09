//! CLI e2e: `glyph transform` scales a glyph's drawing and keeps both of its
//! sidebearings. In a family, every style that draws the glyph from the same
//! skeleton scales its own drawing and keeps its own sidebearings, and one
//! undo takes the change back in every style. A style that draws the glyph
//! its own way keeps it, and the reply says so.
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

/// A Latin family of three styles, its letters drawn from the template.
fn family() -> (tempfile::TempDir, PathBuf) {
    crate::fixtures::font(
        &["--family", "Demo", "--template", "latin-basic"],
        &[
            &["glyph", "derive", "--all"],
            &["font", "add-style", "Bold"],
            &["font", "add-style", "Italic"],
        ],
    )
}

const STYLES: [&str; 3] = ["Regular", "Bold", "Italic"];

/// How a glyph sits on its advance, as `glyph measure` reads it.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Sits {
    advance: f64,
    left: f64,
    right: f64,
}

impl Sits {
    fn ink(&self) -> f64 {
        self.advance - self.left - self.right
    }
}

fn sits(ds: &Path, style: &str, name: &str) -> Sits {
    let m = ok(ds, &["--in-style", style, "glyph", "measure", name]);
    Sits {
        advance: m["advance"].as_f64().unwrap(),
        left: m["left_sidebearing"].as_f64().unwrap(),
        right: m["right_sidebearing"].as_f64().unwrap(),
    }
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.01
}

/// The case that the owner met in Sea of Love: a is wider than o, and a
/// tenth narrower is right. In every style, the ink and the advance shrink
/// by the same amount, so both sidebearings stay.
#[test]
fn a_narrower_a_keeps_its_sidebearings_in_every_style() {
    let (_dir, ds) = family();
    let before: Vec<Sits> = STYLES.iter().map(|s| sits(&ds, s, "a")).collect();

    let reply = ok(&ds, &["glyph", "transform", "a", "--scale-x", "0.9"]);
    let carried: Vec<&str> = reply["styles"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| s["carried"] == true)
        .map(|s| s["style"].as_str().unwrap())
        .collect();
    assert_eq!(carried, ["Bold", "Italic"], "{reply}");
    let moved = &reply["transformed"];
    assert_eq!(moved["advance_before"], before[0].advance, "{moved}");
    assert!(
        moved["ink_width"].as_f64().unwrap() < moved["ink_width_before"].as_f64().unwrap(),
        "{moved}"
    );

    for (style, was) in STYLES.iter().zip(&before) {
        let now = sits(&ds, style, "a");
        let narrower = was.ink() - now.ink();
        // The skeleton is a tenth narrower; the pen keeps its width.
        assert!(
            narrower > 0.05 * was.ink() && narrower < 0.1 * was.ink(),
            "{style}: {was:?} -> {now:?}"
        );
        assert!(
            near(was.advance - now.advance, narrower),
            "{style}: the advance did not shrink with the ink: {was:?} -> {now:?}"
        );
        assert!(
            near(was.left, now.left) && near(was.right, now.right),
            "{style}: the sidebearings moved: {was:?} -> {now:?}"
        );
    }
    let top = &ok(&ds, &["history", "--limit", "1"])["entries"][0];
    assert_eq!(top["summary"], "scale a across by 0.9", "{top}");

    // One undo takes it back in every style.
    let id = top["id"].to_string();
    ok(&ds, &["undo", "--id", &id]);
    for (style, was) in STYLES.iter().zip(&before) {
        assert_eq!(sits(&ds, style, "a"), *was, "{style}");
    }
}

/// A style that draws the glyph from a skeleton of its own keeps it. The
/// reply names that style and the command that scales it there.
#[test]
fn a_style_that_draws_the_glyph_its_own_way_keeps_it() {
    let (_dir, ds) = family();
    // Bold's a gets a stem of its own.
    let mut strokes =
        ok(&ds, &["--in-style", "Bold", "glyph", "show", "a"])["glyph"]["strokes"].clone();
    strokes[0]["skeleton"] = Value::String("M 420 0 L 420 480".into());
    let strokes = strokes.to_string();
    ok(
        &ds,
        &[
            "--in-style",
            "Bold",
            "glyph",
            "set-skeleton",
            "a",
            "--strokes",
            &strokes,
            "--only",
        ],
    );
    let bold = sits(&ds, "Bold", "a");

    let reply = ok(&ds, &["glyph", "transform", "a", "--scale-x", "0.9"]);
    let row = reply["styles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["style"] == "Bold")
        .unwrap()
        .clone();
    assert_eq!(row["kept"][0]["glyph"], "a", "{reply}");
    assert!(
        reply["next_step"]
            .as_str()
            .unwrap()
            .contains("--in-style Bold"),
        "{reply}"
    );
    assert_eq!(sits(&ds, "Bold", "a"), bold);
}

/// Scaled up about the middle of its ink, a glyph keeps that middle: o
/// grows above and below alike, and its advance and sidebearings stay.
#[test]
fn a_glyph_scaled_up_about_its_centre_keeps_its_middle() {
    let (_dir, ds) = family();
    let bbox = |ds: &Path| -> Vec<f64> {
        ok(ds, &["glyph", "measure", "o"])["bbox"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_f64().unwrap())
            .collect()
    };
    let was = bbox(&ds);
    let sits_was = sits(&ds, "Regular", "o");
    let dry = ok(
        &ds,
        &[
            "--dry-run",
            "glyph",
            "transform",
            "o",
            "--scale-y",
            "1.2",
            "--about",
            "centre",
        ],
    );
    assert_eq!(dry["dry_run"], true, "{dry}");
    assert_eq!(bbox(&ds), was, "a dry run changed the glyph");
    ok(
        &ds,
        &[
            "glyph",
            "transform",
            "o",
            "--scale-y",
            "1.2",
            "--about",
            "centre",
        ],
    );
    let now = bbox(&ds);
    assert!(
        now[3] - now[1] > was[3] - was[1] + 20.0,
        "{was:?} -> {now:?}"
    );
    assert!(
        ((now[1] + now[3]) - (was[1] + was[3])).abs() < 0.1,
        "the middle moved: {was:?} -> {now:?}"
    );
    assert_eq!(sits(&ds, "Regular", "o"), sits_was);
}

/// Each refusal says what to do instead, and changes nothing.
#[test]
fn a_transform_that_cannot_run_says_what_to_do() {
    let (_dir, ds) = family();
    let no_scale = fails(&ds, &["glyph", "transform", "a"]);
    assert_eq!(no_scale["code"], "usage", "{no_scale}");
    assert!(no_scale["hint"].as_str().unwrap().contains("--scale-x"));
    let zero = fails(&ds, &["glyph", "transform", "a", "--scale-x", "0"]);
    assert!(
        zero["message"]
            .as_str()
            .unwrap()
            .contains("between 0.1 and 10"),
        "{zero}"
    );
    let space = fails(&ds, &["glyph", "transform", "space", "--scale-x", "0.9"]);
    assert!(
        space["message"].as_str().unwrap().contains("no ink"),
        "{space}"
    );

    let (_han_dir, han) =
        crate::fixtures::font(&["--family", "Han", "--template", "cjk-basic"], &[]);
    ok(&han, &["glyph", "compose", "uni660E", "--ids", "⿰日月"]);
    let composed = fails(&han, &["glyph", "transform", "uni660E", "--scale-x", "0.9"]);
    assert_eq!(composed["code"], "validation", "{composed}");
    assert!(
        composed["hint"]
            .as_str()
            .unwrap()
            .contains("glyph bake uni660E"),
        "{composed}"
    );
}
