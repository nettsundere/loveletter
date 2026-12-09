//! CLI blackbox tests: the two mark rules that the tool learned from the
//! removed script.
//! - A mark's below-form is its above-form moved down: one drawing, never a
//!   separate mirrored glyph.
//! - A mark on top follows the height of its base's own ink, instead of one
//!   fixed `top` anchor.
//!
//! These tests sit below the UI layer, because the transform of the placed
//! mark component in a drawn accented letter is not visible through the
//! accessibility tree.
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

fn new_font(dir: &Path) -> PathBuf {
    loveletter()
        .args(["font", "new"])
        .arg(dir)
        .args(["--family", "Demo"])
        .assert()
        .success();
    dir.join("Demo.designspace")
}

/// The y at which loveletter places the mark component of `glyph`
/// (component `index`), from the translation of its transform in
/// `glyph show`.
fn mark_y(ds: &Path, glyph: &str, index: usize) -> f64 {
    ok(ds, &["glyph", "show", glyph])["glyph"]["components"]
        .as_array()
        .unwrap()
        .get(index)
        .unwrap()["transform"]
        .as_array()
        .unwrap()[5]
        .as_f64()
        .unwrap()
}

#[test]
fn a_mark_of_the_top_follows_each_bases_ink_height() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    // Two bases with the same fixed `top`, but one an x-height letter and one
    // an ascender.
    for (name, top) in [("mt_short", 400.0), ("mt_tall", 700.0)] {
        ok(&ds, &["glyph", "new", name, "--advance", "500"]);
        ok(
            &ds,
            &[
                "glyph",
                "set-skeleton",
                name,
                "--strokes",
                &format!(r#"[{{"id":"stem","role":"stem","skeleton":"M 250 0 L 250 {top}"}}]"#),
            ],
        );
        ok(
            &ds,
            &[
                "glyph",
                "set-anchors",
                name,
                "--anchors",
                r#"[{"name":"top","x":250,"y":640}]"#,
            ],
        );
    }
    ok(&ds, &["glyph", "new", "mt_acute"]);
    ok(
        &ds,
        &[
            "glyph",
            "set-anchors",
            "mt_acute",
            "--anchors",
            r#"[{"name":"_top","x":0,"y":0}]"#,
        ],
    );
    for (name, base) in [("mt_short_acute", "mt_short"), ("mt_tall_acute", "mt_tall")] {
        ok(&ds, &["glyph", "new", name, "--advance", "500"]);
        ok(
            &ds,
            &[
                "glyph",
                "set-components",
                name,
                "--components",
                &format!(
                    r#"[{{"base":"{base}","transform":[1,0,0,1,0,0]}},{{"base":"mt_acute","transform":[1,0,0,1,0,0]}}]"#
                ),
            ],
        );
    }
    // The short letter's mark sits lower than the tall one's, although both
    // bases name the same fixed `top` 640. The ink decides the height.
    let short = mark_y(&ds, "mt_short_acute", 1);
    let tall = mark_y(&ds, "mt_tall_acute", 1);
    assert!(short < tall, "a at {short}, l at {tall}");
    assert!(short < 640.0, "a's mark at {short} stayed on the fixed top");
    assert!(tall > 640.0, "l's mark at {tall} sat below its ascender");
}

#[test]
fn a_marks_below_form_is_the_above_form_translated() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    // A base that offers only a bottom, and a mark with one drawing that
    // sits both above (`_top`) and below (`_bottom`).
    ok(&ds, &["glyph", "new", "mt_base"]);
    ok(
        &ds,
        &[
            "glyph",
            "set-anchors",
            "mt_base",
            "--anchors",
            r#"[{"name":"bottom","x":250,"y":-200}]"#,
        ],
    );
    ok(&ds, &["glyph", "new", "mt_tehta"]);
    ok(
        &ds,
        &[
            "glyph",
            "set-anchors",
            "mt_tehta",
            "--anchors",
            r#"[{"name":"_top","x":0,"y":0},{"name":"_bottom","x":0,"y":0}]"#,
        ],
    );
    ok(&ds, &["glyph", "new", "mt_below", "--advance", "500"]);
    ok(
        &ds,
        &[
            "glyph",
            "set-components",
            "mt_below",
            "--components",
            r#"[{"base":"mt_base","transform":[1,0,0,1,0,0]},{"base":"mt_tehta","transform":[1,0,0,1,0,0]}]"#,
        ],
    );
    // The one mark is placed by its `_bottom` anchor, as a pure translation
    // of the one drawing, with no mirror and no second glyph.
    let below = ok(&ds, &["glyph", "show", "mt_below"]);
    let transform = below["glyph"]["components"]
        .as_array()
        .unwrap()
        .get(1)
        .unwrap()["transform"]
        .as_array()
        .unwrap();
    assert_eq!(
        transform[0..4]
            .iter()
            .map(|v| v.as_f64().unwrap())
            .collect::<Vec<_>>(),
        vec![1.0, 0.0, 0.0, 1.0],
        "{transform:?}"
    );
    assert_eq!(transform[5].as_f64().unwrap(), -200.0, "{transform:?}");

    // The below-form is one drawing. The font keeps only the same tehta
    // glyph, whose anchors name the two placements.
    let shown = ok(&ds, &["glyph", "show", "mt_tehta"])["glyph"].clone();
    let names: Vec<String> = shown["anchors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["name"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(names, ["_top", "_bottom"], "{shown}");
    assert_eq!(
        shown["components"],
        json!([]),
        "the below-form is not a second component {shown}"
    );
}
