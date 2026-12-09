//! CLI blackbox tests for two style rules: overshoot set zone by zone, and
//! ink traps. These tests sit below the UI layer, because the overshoot is a
//! number that `glyph measure` reports, and a notch is a handful of outline
//! points. The apps' controls set the same rules, and the UI scenarios check
//! that the controls exist.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use assert_cmd::Command;
use serde_json::{Value, json};

fn config_dir() -> &'static Path {
    static DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    DIR.get_or_init(|| tempfile::tempdir().expect("temp config dir"))
        .path()
}

fn loveletter() -> Command {
    let mut cmd = Command::cargo_bin("loveletter").expect("binary built by cargo test");
    cmd.env("LOVELETTER_CONFIG_DIR", config_dir());
    cmd
}

fn ok(font: &Path, args: &[&str]) -> Value {
    let out = loveletter()
        .arg("--font")
        .arg(font)
        .args(args)
        .assert()
        .success();
    let v: Value = serde_json::from_slice(&out.get_output().stdout).expect("one JSON document");
    assert_eq!(v["ok"], true, "{v}");
    v["result"].clone()
}

fn fails(font: &Path, args: &[&str]) -> Value {
    let out = loveletter()
        .arg("--font")
        .arg(font)
        .args(args)
        .assert()
        .failure();
    let v: Value = serde_json::from_slice(&out.get_output().stdout).expect("one JSON document");
    assert_eq!(v["ok"], false, "{v}");
    v["error"].clone()
}

fn drawn_font() -> (tempfile::TempDir, PathBuf) {
    crate::fixtures::font(
        &[
            "--family",
            "Demo",
            "--style",
            "Regular",
            "--template",
            "latin-basic",
        ],
        &[&["glyph", "derive", "--all"]],
    )
}

fn rules(ds: &Path) -> Value {
    ok(ds, &["font", "info"])["style"]["rules"].clone()
}

fn set_rules(ds: &Path, rules: &Value) -> Value {
    ok(ds, &["font", "set-style", "--rules", &rules.to_string()])
}

fn overshoots(ds: &Path, glyph: &str) -> (f64, f64) {
    let m = ok(ds, &["glyph", "measure", glyph]);
    (
        m["overshoot_top"].as_f64().unwrap(),
        m["overshoot_bottom"].as_f64().unwrap(),
    )
}

#[test]
fn overshoot_differs_zone_by_zone() {
    let (_dir, ds) = drawn_font();
    // A font starts with one number for every line, as fonts made before
    // zones still have it. So the o overshoots its top and bottom equally.
    assert!(rules(&ds).get("overshoot_zones").is_none());
    let (top, bottom) = overshoots(&ds, "o");
    assert!((top - bottom).abs() < 0.5, "o: top {top}, bottom {bottom}");

    // With zones turned on, every zone left unset takes the one number at
    // its usual ratio. So the baseline and the cap height overshoot more
    // than the x-height.
    let mut r = rules(&ds);
    r["overshoot_zones"] = json!({});
    set_rules(&ds, &r);
    let (top, bottom) = overshoots(&ds, "o");
    assert!(bottom > top, "o: top {top}, bottom {bottom}");
    let (cap_top, _) = overshoots(&ds, "O");
    assert!(cap_top > top, "O's top {cap_top} vs o's {top}");

    // Set the values that Helvetica uses: 31 over the x-height, 39 under the
    // baseline.
    let mut r = rules(&ds);
    r["overshoot_zones"] = json!({ "x_height": 31.0, "baseline": 39.0 });
    set_rules(&ds, &r);
    let (top, bottom) = overshoots(&ds, "o");
    assert!((top - 31.0).abs() < 1.0, "o top {top}");
    assert!((bottom - 39.0).abs() < 1.0, "o bottom {bottom}");

    // One undo step gives the one number back.
    let history = ok(&ds, &["history"]);
    let latest = history["entries"][0]["id"].to_string();
    ok(&ds, &["undo", "--id", &latest]);
    let (top, bottom) = overshoots(&ds, "o");
    assert!(bottom > top && top < 31.0, "o: top {top}, bottom {bottom}");

    // A negative zone is refused in plain words.
    let mut r = rules(&ds);
    r["overshoot_zones"] = json!({ "cap_height": -4.0 });
    let err = fails(&ds, &["font", "set-style", "--rules", &r.to_string()]);
    assert!(
        err["message"].as_str().unwrap().contains("cap_height"),
        "{err}"
    );
}

fn outline(ds: &Path, glyph: &str) -> String {
    ok(ds, &["glyph", "show", glyph])["glyph"]["outline"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["path"].as_str().unwrap().to_owned())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Every point in the text of a path, in order.
fn points(path: &str) -> Vec<(f64, f64)> {
    let numbers: Vec<f64> = path
        .split(|c: char| c.is_ascii_alphabetic() || c == ',' || c.is_whitespace())
        .filter(|s| !s.is_empty())
        .map(|s| s.parse().unwrap())
        .collect();
    numbers.chunks(2).map(|p| (p[0], p[1])).collect()
}

#[test]
fn ink_traps_notch_the_crotches_and_keep_the_outline_valid() {
    let (dir, ds) = drawn_font();
    // Off by default.
    assert!(rules(&ds).get("ink_traps").is_none());
    let before = outline(&ds, "v");

    let mut r = rules(&ds);
    r["ink_traps"] = json!(true);
    set_rules(&ds, &r);
    let after = outline(&ds, "v");
    assert_ne!(before, after);
    // The crotch of the v is the middle point of its skeleton. The tip of
    // the notch reaches down into the ink below the inside corner.
    let skeleton = ok(&ds, &["glyph", "show", "v"])["glyph"]["strokes"][0]["skeleton"]
        .as_str()
        .unwrap()
        .to_owned();
    let crotch = points(&skeleton)[1].0;
    let inside_corner = points(&before)
        .into_iter()
        .filter(|(x, y)| (x - crotch).abs() < 3.0 && *y > 60.0)
        .map(|(_, y)| y)
        .fold(f64::NEG_INFINITY, f64::max);
    let notch_tip = points(&after)
        .into_iter()
        .filter(|(x, y)| (x - crotch).abs() < 3.0 && *y > 60.0)
        .map(|(_, y)| y)
        .fold(f64::INFINITY, f64::min);
    assert!(
        notch_tip < inside_corner - 5.0,
        "notch tip {notch_tip} below the inside corner {inside_corner}"
    );
    // The shoulder of the n and the crotch of the k are notched too. A right
    // angle (as in the T) and a round letter keep their outline.
    for g in ["n", "k", "w"] {
        let mut r = rules(&ds);
        r["ink_traps"] = json!(false);
        set_rules(&ds, &r);
        let plain = outline(&ds, g);
        r["ink_traps"] = json!(true);
        set_rules(&ds, &r);
        assert_ne!(plain, outline(&ds, g), "{g} has a crotch to notch");
    }
    let mut r = rules(&ds);
    r["ink_traps"] = json!(false);
    set_rules(&ds, &r);
    let (t, o) = (outline(&ds, "T"), outline(&ds, "o"));
    r["ink_traps"] = json!(true);
    set_rules(&ds, &r);
    assert_eq!(t, outline(&ds, "T"));
    assert_eq!(o, outline(&ds, "o"));
    // Every outline is still sound.
    assert_eq!(ok(&ds, &["check"])["problems"], json!([]));
    // And the font still builds.
    let out = dir.path().join("Demo.ttf");
    ok(
        &ds,
        &["font", "build", "--out", out.to_str().unwrap(), "--check"],
    );
}
