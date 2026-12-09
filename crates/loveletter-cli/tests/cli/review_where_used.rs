//! CLI blackbox tests: the review of a part also draws it as the glyphs
//! that place it draw it. A glyph with a lighter pen can open a crack that
//! the part's own pen closes; a glyph that places the part smaller can
//! close its white. The review names the glyph and the pen, chosen among
//! the frequent characters, and counts the glyphs whose own review shows
//! the fault on the part. `glyph review` also takes several names in one
//! call; one name keeps its reply.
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
    assert!(v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

/// A bar at 300 and a stem down to `end`, which stops short of the bar.
fn stem_over_bar(end: f64) -> String {
    json!([
        { "id": "bar", "role": "crossbar", "skeleton": "M 100 300 L 600 300" },
        { "id": "stem", "role": "stem", "skeleton": format!("M 350 700 L 350 {end}") }
    ])
    .to_string()
}

/// A font at a pen of 60 with two parts drawn at 1.25 of it (75 units),
/// each a stem that stops over a bar:
/// - `close` stops 30 units over the bar's middle, so its own pen runs the
///   two together;
/// - `open` stops 70 units over it, with 32.5 units of white between them.
///
/// `light` places `close` as it is, at 0.75 of the pen, and `heavy` places
/// `close` as it is. `small` places `open` at 0.8 of its size, at 1.25 of
/// the pen.
fn parts() -> (tempfile::TempDir, PathBuf) {
    let (dir, ds) = crate::fixtures::font(&["--family", "Used", "--template", "none"], &[]);
    ok(
        &ds,
        &[
            "font",
            "set-style",
            "--pen",
            r#"{"shape":"ellipse","width":60,"contrast":0.0}"#,
            "--rules",
            r#"{"terminal_default":{"kind":"butt"},"stem_scale":1.0,"hairline_ratio":1.0,"overshoot":10.0,"join_thinning":0.0}"#,
        ],
    );
    for (name, end) in [("close", 330.0), ("open", 370.0)] {
        ok(&ds, &["glyph", "new", name, "--advance", "700"]);
        ok(
            &ds,
            &[
                "glyph",
                "set-skeleton",
                name,
                "--strokes",
                &stem_over_bar(end),
            ],
        );
        ok(&ds, &["glyph", "set-pen-scale", name, "--scale", "1.25"]);
    }
    for (user, code, part, scale, pen) in [
        ("light", "U+0041", "close", "1", "0.75"),
        ("heavy", "U+0042", "close", "1", "1.25"),
        ("small", "U+0043", "open", "0.8", "1.25"),
    ] {
        ok(
            &ds,
            &["glyph", "new", user, "--unicode", code, "--advance", "700"],
        );
        ok(&ds, &["glyph", "set-pen-scale", user, "--scale", pen]);
        ok(
            &ds,
            &[
                "glyph", "add-part", user, part, "--at", "0,0", "--scale", scale,
            ],
        );
    }
    (dir, ds)
}

fn codes(findings: &Value) -> Vec<&str> {
    findings
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["code"].as_str().unwrap())
        .collect()
}

fn coded<'a>(findings: &'a Value, code: &str) -> Vec<&'a Value> {
    findings
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["code"] == code)
        .collect()
}

#[test]
fn a_part_shows_the_crack_that_a_lighter_pen_opens_where_it_is_used() {
    let (_dir, ds) = parts();
    // At its own pen the stem of `close` runs into the bar: no crack.
    let review = ok(&ds, &["glyph", "review", "close"]);
    assert_eq!(review["glyph"], "close", "{review}");
    assert!(!review["legibility"].is_null(), "{review}");
    assert!(
        !codes(&review["findings"]).contains(&"self_crowding"),
        "{review}"
    );
    // `light` draws it at 0.75 of the pen, where 7.5 units of white stand
    // between the stem and the bar. The review names `light`, its pen, and
    // the way back to it.
    let [crack] = coded(&review["findings"], "self_crowding_where_used")[..] else {
        panic!("one crack where it is used: {review}");
    };
    let message = crack["message"].as_str().unwrap();
    assert!(message.contains("`light` (A)"), "{message}");
    assert!(
        message.contains("at pen scale 0.75 and its full size, with a pen of 45 units"),
        "{message}"
    );
    assert!(
        message.contains("the lightest pen among the 2 glyphs"),
        "{message}"
    );
    assert!(
        crack["fix"]
            .as_str()
            .unwrap()
            .contains("glyph review light"),
        "{crack}"
    );
    // Of the two, `light` shows the crack in its own review too.
    assert!(
        message.contains(
            "1 of the 2 glyphs that place it shows this fault on the part in its own review: `light` (A)"
        ),
        "{message}"
    );
    // `light` shows the same crack in its own review.
    let light = ok(&ds, &["glyph", "review", "light"]);
    assert!(
        codes(&light["findings"]).contains(&"self_crowding"),
        "{light}"
    );
    // The whole font's review carries the part's finding too.
    let font = ok(&ds, &["font", "review"]);
    let row = font["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|g| g["glyph"] == "close")
        .unwrap_or_else(|| panic!("close is reviewed: {font}"));
    let [same] = coded(&row["findings"], "self_crowding_where_used")[..] else {
        panic!("one crack where it is used: {row}");
    };
    // It reads the users' own reviews, which the whole font's review has
    // made, and says what the review of the part alone says.
    assert_eq!(same, crack, "{row}");
}

#[test]
fn a_part_placed_smaller_shows_the_white_that_closes_there() {
    let (_dir, ds) = parts();
    // `open` keeps 32.5 units of white at its own pen of 75. `small` places
    // it at 0.8 of its size with the same pen: on the part's drawing, that
    // is a pen of 93.75, and the white closes to a crack.
    let review = ok(&ds, &["glyph", "review", "open"]);
    assert!(
        !codes(&review["findings"]).contains(&"self_crowding"),
        "{review}"
    );
    let [crack] = coded(&review["findings"], "self_crowding_where_used")[..] else {
        panic!("one crack where it is used: {review}");
    };
    let message = crack["message"].as_str().unwrap();
    assert!(message.contains("`small` (C)"), "{message}");
    assert!(message.contains("0.8 × 0.8 of its size"), "{message}");
    assert!(
        message.contains("at pen scale 1.25 and 0.8 × 0.8 of its size, with a pen of 75 units"),
        "{message}"
    );
    assert!(
        message.contains("that pen is 93.8 units, against its own 75"),
        "{message}"
    );
    assert!(message.contains("No other glyph places it"), "{message}");
    assert!(
        message.contains("`small` (C) shows this fault on the part in its own review too"),
        "{message}"
    );
    // `small` shows the same crack in its own review.
    let small = ok(&ds, &["glyph", "review", "small"]);
    assert!(
        codes(&small["findings"]).contains(&"self_crowding"),
        "{small}"
    );
}

#[test]
fn several_glyphs_are_reviewed_in_one_call() {
    let (_dir, ds) = parts();
    let one = ok(&ds, &["glyph", "review", "close"]);
    let both = ok(&ds, &["glyph", "review", "close", "open"]);
    let rows = both["glyphs"].as_array().unwrap();
    assert_eq!(rows.len(), 2, "{both}");
    assert_eq!(rows[0]["glyph"], "close");
    assert_eq!(rows[1]["glyph"], "open");
    // Reviewed together, a glyph has the findings that it has alone.
    assert_eq!(rows[0]["findings"], one["findings"], "{both}");
    assert!(!rows[1]["legibility"].is_null(), "{both}");
    // A name that is not a glyph stops the call, with the next step.
    let out = loveletter()
        .arg("--font")
        .arg(&ds)
        .args(["glyph", "review", "close", "nothing"])
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["error"]["code"], "not_found", "{v}");
    assert!(!v["error"]["hint"].is_null(), "{v}");
}

/// Place `part` in a new glyph `user` with code point `code`, at `pen`
/// times the style's pen, each part at its own `x`.
fn user(ds: &Path, user: &str, code: &str, pen: &str, parts: &[(&str, &str)]) {
    ok(
        ds,
        &["glyph", "new", user, "--unicode", code, "--advance", "1600"],
    );
    ok(ds, &["glyph", "set-pen-scale", user, "--scale", pen]);
    for (part, x) in parts {
        let at = format!("{x},0");
        ok(ds, &["glyph", "add-part", user, part, "--at", &at]);
    }
}

#[test]
fn a_part_is_judged_where_frequent_characters_draw_it_and_counts_who_shows_it() {
    let (_dir, ds) = parts();
    // `cracked` stops 10 units over its bar at its own pen of 75: a crack
    // of its own, which a lighter pen opens wider.
    ok(&ds, &["glyph", "new", "cracked", "--advance", "700"]);
    ok(
        &ds,
        &[
            "glyph",
            "set-skeleton",
            "cracked",
            "--strokes",
            &stem_over_bar(347.5),
        ],
    );
    ok(
        &ds,
        &["glyph", "set-pen-scale", "cracked", "--scale", "1.25"],
    );
    // Besides `light` (A, 0.75) and `heavy` (B, 1.25), three Han characters
    // place `close`:
    // - 㐀, which no frequency list counts, at the lightest pen of all;
    // - 的, the most frequent character, a little heavier;
    // - 一, heavy, with `cracked` beside `close`: its own crack lies on
    //   `cracked`, not on `close`.
    user(&ds, "rare", "U+3400", "0.7", &[("close", "0")]);
    user(&ds, "de", "U+7684", "0.8", &[("close", "0")]);
    user(
        &ds,
        "yi",
        "U+4E00",
        "1.25",
        &[("close", "0"), ("cracked", "800")],
    );
    for (name, crowds) in [("rare", true), ("de", true), ("yi", true), ("heavy", false)] {
        assert_eq!(
            codes(&ok(&ds, &["glyph", "review", name])["findings"]).contains(&"self_crowding"),
            crowds,
            "{name}"
        );
    }
    let review = ok(&ds, &["glyph", "review", "close"]);
    let [crack] = coded(&review["findings"], "self_crowding_where_used")[..] else {
        panic!("one crack where it is used: {review}");
    };
    let message = crack["message"].as_str().unwrap();
    // The lightest pen among the frequent characters, not among them all.
    assert!(message.contains("where `de` (的) draws it"), "{message}");
    assert!(
        message.contains(
            "Of the 5 glyphs that place it, 2 are among the 2500 most frequent characters. That is the lightest pen among those 2"
        ),
        "{message}"
    );
    // `light`, `rare` and `de` show the crack on `close`; `yi` shows its
    // own on `cracked`, and `heavy` none. 的 is the most read of the three.
    assert!(
        message.contains(
            "3 of the 5 glyphs that place it show this fault on the part in their own review. The most read of them is `de` (的)"
        ),
        "{message}"
    );
    assert!(
        crack["fix"].as_str().unwrap().contains("glyph review de"),
        "{crack}"
    );
    // The whole font's review says the same, from the reviews it has made.
    let font = ok(&ds, &["font", "review"]);
    let row = font["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|g| g["glyph"] == "close")
        .unwrap_or_else(|| panic!("close is reviewed: {font}"));
    assert_eq!(
        coded(&row["findings"], "self_crowding_where_used"),
        [crack],
        "{row}"
    );
}
