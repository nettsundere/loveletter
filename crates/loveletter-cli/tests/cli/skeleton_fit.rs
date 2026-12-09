//! CLI blackbox tests: the way back from an outline shaped by hand to a
//! glyph that its skeleton draws (`glyph override absorb`, `glyph
//! fit-skeleton`). They prove what a person or an agent sees: overrides
//! that the skeleton can draw go into the skeleton and the drawing stays
//! where it was; overrides that it cannot draw stay, and the command says
//! so; a baked outline comes back as strokes; an outline that no skeleton
//! reaches stays baked; each command is one undo step, and the family's
//! other styles take the new skeleton.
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

fn run(font: &Path, args: &[&str]) -> Value {
    let out = loveletter()
        .arg("--font")
        .arg(font)
        .args(args)
        .output()
        .unwrap();
    serde_json::from_slice(&out.stdout).expect("stdout is one JSON document")
}

fn ok(font: &Path, args: &[&str]) -> Value {
    let v = run(font, args);
    assert_eq!(v["ok"], true, "{args:?}: {v}");
    v["result"].clone()
}

fn err(font: &Path, args: &[&str]) -> Value {
    let v = run(font, args);
    assert_eq!(v["ok"], false, "{args:?}: {v}");
    v["error"].clone()
}

/// A Latin font with every letter accepted, so it follows the style's pen.
fn latin() -> (tempfile::TempDir, PathBuf) {
    crate::fixtures::font(
        &["--family", "Demo", "--template", "latin-basic"],
        &[&["glyph", "derive", "--all"]],
    )
}

fn glyph(font: &Path, name: &str) -> Value {
    ok(font, &["glyph", "show", name])["glyph"].clone()
}

fn outline(font: &Path, name: &str) -> Value {
    glyph(font, name)["outline"].clone()
}

fn stroke(font: &Path, name: &str, id: &str) -> String {
    glyph(font, name)["strokes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == id)
        .unwrap()["skeleton"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn overrides(font: &Path, name: &str) -> Vec<Value> {
    ok(font, &["glyph", "override", "list", name])["overrides"]
        .as_array()
        .unwrap()
        .clone()
}

fn latest_change(font: &Path) -> String {
    ok(font, &["history"])["entries"][0]["id"]
        .as_u64()
        .unwrap()
        .to_string()
}

/// The box of an outline as `glyph show` lists it: x0, y0, x1, y1, read
/// off the numbers of its paths (handles included, which lie inside here).
fn bounds(outline: &Value) -> [f64; 4] {
    let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    for c in outline.as_array().unwrap() {
        let d = c["path"].as_str().unwrap();
        let nums: Vec<f64> = d
            .split(|ch: char| ch.is_ascii_alphabetic() || ch == ',' || ch == ' ')
            .filter_map(|w| w.parse().ok())
            .collect();
        for xy in nums.chunks(2) {
            if let [x, y] = xy {
                b = [b[0].min(*x), b[1].min(*y), b[2].max(*x), b[3].max(*y)];
            }
        }
    }
    b
}

fn near(a: [f64; 4], b: [f64; 4], within: f64) -> bool {
    a.iter().zip(&b).all(|(p, q)| (p - q).abs() <= within)
}

/// The round end of f's hook made `by` units longer: its tip and both of
/// its sides moved along the stroke, which a longer skeleton draws.
fn lengthen_the_hook(ds: &Path, by: f64) {
    let by = format!("{by},0");
    for at in ["stem@1:left", "stem@end", "stem@1:right"] {
        ok(
            ds,
            &["glyph", "override", "add", "f", "--at", at, "--by", &by],
        );
    }
}

#[test]
fn absorb_takes_a_longer_hook_into_the_skeleton() {
    let (_dir, ds) = latin();
    let stem = stroke(&ds, "f", "stem");
    lengthen_the_hook(&ds, 10.0);
    let shaped = bounds(&outline(&ds, "f"));
    let r = ok(&ds, &["glyph", "override", "absorb", "f"]);
    let a = &r["absorbed"];
    assert_eq!(a["absorbed"], json!([1, 2, 3]), "{r}");
    assert_eq!(a["left"], json!([]), "{r}");
    assert!(a["distance"].as_f64().unwrap() <= 1.0, "{r}");
    assert!(
        a["distance_without_overrides"].as_f64().unwrap() <= 1.0,
        "the strokes alone draw the shape: {r}"
    );
    assert!(a["distance_before"].as_f64().unwrap() >= 9.0, "{r}");
    assert_eq!(a["strokes_moved"][0]["stroke"], "stem", "{r}");
    assert!(overrides(&ds, "f").is_empty());
    assert_ne!(stroke(&ds, "f", "stem"), stem, "the skeleton moved");
    assert!(
        near(bounds(&outline(&ds, "f")), shaped, 1.0),
        "f keeps the shape that the overrides gave it"
    );

    // One undo step brings the skeleton and the three overrides back.
    let id = latest_change(&ds);
    ok(&ds, &["undo", "--id", &id]);
    assert_eq!(stroke(&ds, "f", "stem"), stem);
    assert_eq!(overrides(&ds, "f").len(), 3);
    ok(&ds, &["redo", "--id", &id]);
    assert!(overrides(&ds, "f").is_empty());
}

#[test]
fn a_dry_run_changes_nothing() {
    let (_dir, ds) = latin();
    lengthen_the_hook(&ds, 10.0);
    let stem = stroke(&ds, "f", "stem");
    let r = ok(&ds, &["--dry-run", "glyph", "override", "absorb", "f"]);
    assert_eq!(r["absorbed"]["absorbed"], json!([1, 2, 3]), "{r}");
    assert_eq!(r["dry_run"], true, "{r}");
    assert_eq!(stroke(&ds, "f", "stem"), stem);
    assert_eq!(overrides(&ds, "f").len(), 3);
}

#[test]
fn absorb_keeps_what_the_skeleton_cannot_draw() {
    let (_dir, ds) = latin();
    // One corner of the foot pulled out sideways: no stroke of the pen draws
    // a foot slanted that way.
    ok(
        &ds,
        &[
            "glyph",
            "override",
            "add",
            "n",
            "--at",
            "stem@1:left",
            "--by",
            "10,0",
        ],
    );
    let stem = stroke(&ds, "n", "stem");
    let e = err(&ds, &["glyph", "override", "absorb", "n"]);
    assert_eq!(e["code"], "validation", "{e}");
    assert!(
        e["message"].as_str().unwrap().contains("cannot take in"),
        "{e}"
    );
    let hint = e["hint"].as_str().unwrap();
    assert!(hint.contains("glyph override clear n"), "{e}");
    assert!(hint.contains("--tolerance"), "{e}");
    assert_eq!(stroke(&ds, "n", "stem"), stem, "nothing changed");
    assert_eq!(overrides(&ds, "n").len(), 1);
}

#[test]
fn absorb_says_what_it_needs() {
    let (_dir, ds) = latin();
    let e = err(&ds, &["glyph", "override", "absorb", "n"]);
    assert!(
        e["message"].as_str().unwrap().contains("no overrides"),
        "{e}"
    );
    assert!(
        e["hint"].as_str().unwrap().contains("glyph override add n"),
        "{e}"
    );
    let e = err(
        &ds,
        &["glyph", "override", "absorb", "n", "--tolerance", "0"],
    );
    assert!(e["message"].as_str().unwrap().contains("tolerance"), "{e}");
    ok(&ds, &["glyph", "bake", "n"]);
    let e = err(&ds, &["glyph", "override", "absorb", "n"]);
    assert!(
        e["hint"].as_str().unwrap().contains("glyph fit-skeleton n"),
        "{e}"
    );
}

/// The numbers of a skeleton, in order.
fn numbers(skeleton: &str) -> Vec<f64> {
    skeleton
        .split(|ch: char| ch.is_ascii_alphabetic() || ch == ',' || ch == ' ')
        .filter_map(|w| w.parse().ok())
        .collect()
}

#[test]
fn the_family_takes_the_skeleton_and_each_style_keeps_its_look() {
    let (_dir, ds) = latin();
    ok(&ds, &["font", "add-style", "Bold"]);
    let bold_stem = |ds: &Path| -> String {
        ok(ds, &["--in-style", "Bold", "glyph", "show", "f"])["glyph"]["strokes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["id"] == "stem")
            .unwrap()["skeleton"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let (regular_was, bold_was) = (stroke(&ds, "f", "stem"), bold_stem(&ds));
    lengthen_the_hook(&ds, 10.0);
    let bold_moves: Vec<f64> = ok(
        &ds,
        &["--in-style", "Bold", "glyph", "override", "list", "f"],
    )["overrides"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["by"][0].as_f64().unwrap())
        .collect();
    assert!(
        bold_moves.iter().all(|by| *by > 10.0),
        "Bold moves its points further, in its heavier pen: {bold_moves:?}"
    );
    let bold_shaped =
        bounds(&ok(&ds, &["--in-style", "Bold", "glyph", "show", "f"])["glyph"]["outline"]);
    let r = ok(&ds, &["glyph", "override", "absorb", "f"]);
    assert_eq!(r["styles"][0]["style"], "Bold", "{r}");
    assert_eq!(r["styles"][0]["carried"], true, "{r}");
    // Bold's skeleton moved as Regular's did: the family keeps one skeleton,
    // wherever each style spaces it.
    let moved = |was: &str, now: &str| -> Vec<f64> {
        numbers(now)
            .iter()
            .zip(numbers(was))
            .map(|(a, b)| a - b)
            .collect()
    };
    let regular_move = moved(&regular_was, &stroke(&ds, "f", "stem"));
    let bold_move = moved(&bold_was, &bold_stem(&ds));
    assert!(
        regular_move
            .iter()
            .zip(&bold_move)
            .all(|(a, b)| (a - b).abs() < 0.01),
        "{regular_move:?} {bold_move:?}"
    );
    // Bold keeps the rest of its own moves, and its look.
    let left = ok(
        &ds,
        &["--in-style", "Bold", "glyph", "override", "list", "f"],
    )["overrides"]
        .as_array()
        .unwrap()
        .clone();
    assert!(!left.is_empty(), "{r}");
    for o in &left {
        let by = o["by"][0].as_f64().unwrap();
        assert!(by > 0.0 && by < 10.0, "a smaller move: {o}");
    }
    let bold = ok(&ds, &["--in-style", "Bold", "glyph", "show", "f"])["glyph"].clone();
    assert!(
        near(bounds(&bold["outline"]), bold_shaped, 1.0),
        "Bold keeps its own look: {}",
        bold["overrides"]
    );
}

#[test]
fn fit_skeleton_draws_a_baked_outline_from_strokes_again() {
    let (_dir, ds) = latin();
    // An outline shaped by hand: f with a longer hook, baked.
    lengthen_the_hook(&ds, 10.0);
    let shaped = outline(&ds, "f");
    ok(&ds, &["glyph", "override", "clear", "f"]);
    let stem = stroke(&ds, "f", "stem");
    ok(&ds, &["glyph", "bake", "f"]);
    ok(
        &ds,
        &[
            "glyph",
            "set-outline",
            "f",
            "--outline",
            &shaped.to_string(),
        ],
    );
    let r = ok(&ds, &["glyph", "fit-skeleton", "f"]);
    let fitted = &r["fitted"];
    assert_eq!(fitted["started_from"], "skeleton", "{r}");
    assert!(fitted["distance_before"].as_f64().unwrap() >= 9.0, "{r}");
    assert!(fitted["distance"].as_f64().unwrap() <= 1.0, "{r}");
    let after = glyph(&ds, "f");
    assert_eq!(after["baked"], false, "f is drawn from strokes again");
    assert_ne!(stroke(&ds, "f", "stem"), stem, "its stem was fitted");
    assert_eq!(
        after["overrides"].as_array().unwrap().len() as u64,
        fitted["overrides"].as_u64().unwrap(),
        "{r}"
    );
    assert!(near(bounds(&after["outline"]), bounds(&shaped), 1.0));

    let id = latest_change(&ds);
    ok(&ds, &["undo", "--id", &id]);
    let undone = glyph(&ds, "f");
    assert_eq!(undone["baked"], true, "one undo bakes f again");
    assert_eq!(undone["outline"], shaped);
}

#[test]
fn fit_skeleton_refuses_an_outline_that_no_skeleton_reaches() {
    let (_dir, ds) = latin();
    ok(&ds, &["glyph", "bake", "o"]);
    // A solid block of ink four times as wide as the pen.
    let block = json!([{ "path": "M100,0 L420,0 L420,320 L100,320 Z" }]);
    ok(
        &ds,
        &["glyph", "set-outline", "o", "--outline", &block.to_string()],
    );
    let e = err(&ds, &["glyph", "fit-skeleton", "o"]);
    assert_eq!(e["code"], "validation", "{e}");
    assert!(
        e["message"].as_str().unwrap().contains("no skeleton"),
        "{e}"
    );
    assert!(e["hint"].as_str().unwrap().contains("--tolerance"), "{e}");
    assert_eq!(glyph(&ds, "o")["baked"], true, "o stays baked");
}

#[test]
fn fit_skeleton_says_what_it_needs() {
    let (_dir, ds) = latin();
    let e = err(&ds, &["glyph", "fit-skeleton", "f"]);
    assert!(e["message"].as_str().unwrap().contains("not baked"), "{e}");
    lengthen_the_hook(&ds, 10.0);
    let e = err(&ds, &["glyph", "fit-skeleton", "f"]);
    assert!(
        e["hint"]
            .as_str()
            .unwrap()
            .contains("glyph override absorb f"),
        "{e}"
    );
}
