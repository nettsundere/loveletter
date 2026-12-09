//! CLI blackbox tests: `glyph copy --from` copies the whole glyph. A glyph
//! built from parts and marks (É, Ё, Й) comes with its own strokes, exact
//! shapes, anchors and every part that it places. A part that this font has
//! is placed from this font, and a part that it lacks is copied too. The
//! command fits everything to this font's lines, and one undo step reverts
//! it all.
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

fn undo_latest(font: &Path) {
    let history = ok(font, &["history"]);
    let id = history["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["applied"] == true)
        .unwrap()["id"]
        .to_string();
    ok(font, &["undo", "--id", &id]);
}

fn names(v: &Value) -> Vec<&str> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|n| n.as_str().unwrap())
        .collect()
}

fn close(a: &Value, b: f64) -> bool {
    (a.as_f64().unwrap() - b).abs() < 1e-6
}

/// The other font, at twice the units per em, with an É that has something
/// of every kind: a stroke of its own, a shape, anchors, a part (E) and a
/// mark (acutecomb).
fn source() -> (tempfile::TempDir, PathBuf, Value) {
    let dir = tempfile::tempdir().unwrap();
    let big = new_font(dir.path(), "Big", "latin-basic", "2000");
    ok(
        &big,
        &[
            "glyph",
            "add-shape",
            "Eacute",
            "--shape",
            r#"{"kind":"circle","cx":540,"cy":1800,"r":60}"#,
        ],
    );
    ok(
        &big,
        &[
            "glyph",
            "set-anchors",
            "Eacute",
            "--anchors",
            r#"[{"name":"top","x":540,"y":1900},{"name":"bottom","x":540,"y":0}]"#,
        ],
    );
    ok(
        &big,
        &[
            "glyph",
            "add-stroke",
            "Eacute",
            "--id",
            "spur",
            "--role",
            "arm",
            "--skeleton",
            "M 100 0 L 100 200",
        ],
    );
    let eacute = glyph(&big, "Eacute");
    (dir, big, eacute)
}

#[test]
fn a_copy_carries_its_parts_marks_anchors_shapes_and_strokes() {
    let (_src, big, theirs) = source();
    let from = big.to_str().unwrap();
    assert_eq!(
        theirs["components"].as_array().unwrap().len(),
        2,
        "{theirs}"
    );

    // Into a font that has neither the E nor the acute: both are copied too.
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "Empty", "none", "1000");
    let copied = ok(&ds, &["glyph", "copy", "Eacute", "--from", from]);
    assert_eq!(copied["glyph"], "Eacute", "{copied}");
    assert_eq!(copied["replaced"], false);
    assert!(close(&copied["scale"], 0.5), "{copied}");
    assert_eq!(names(&copied["brought_along"]), ["E", "acutecomb"]);
    assert!(
        copied["placed_from_this_font"]
            .as_array()
            .unwrap()
            .is_empty()
    );

    let ours = glyph(&ds, "Eacute");
    assert_eq!(ours["status"], "derived");
    assert!(ours["pen"].is_null(), "drawn with this font's pen: {ours}");
    assert_eq!(ours["unicodes"], json!(["É"]));
    assert!(
        close(&ours["advance"], theirs["advance"].as_f64().unwrap() * 0.5),
        "half the source's width: {ours}"
    );
    // Parts and marks: the same names, placed half as far.
    let parts = ours["components"].as_array().unwrap();
    let bases: Vec<&str> = parts.iter().map(|c| c["base"].as_str().unwrap()).collect();
    assert_eq!(bases, ["E", "acutecomb"], "{ours}");
    let (theirs_acute, ours_acute) = (&theirs["components"][1], &parts[1]);
    assert!(
        close(
            &ours_acute["transform"][4],
            theirs_acute["transform"][4].as_f64().unwrap() / 2.0
        ),
        "{ours_acute} vs {theirs_acute}"
    );
    // Shapes and anchors on this font's lines, at half the size.
    assert_eq!(ours["shapes"][0]["kind"], "circle", "{ours}");
    assert!(close(&ours["shapes"][0]["r"], 30.0), "{ours}");
    assert!(close(&ours["shapes"][0]["cx"], 270.0), "{ours}");
    let anchors: Vec<&str> = ours["anchors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["name"].as_str().unwrap())
        .collect();
    assert_eq!(anchors, ["top", "bottom"]);
    assert!(close(&ours["anchors"][0]["x"], 270.0), "{ours}");
    // Its own stroke, halved.
    assert_eq!(ours["strokes"][0]["id"], "spur");
    assert_eq!(ours["strokes"][0]["skeleton"], "M50,0 L50,100", "{ours}");
    // The whole drawing: its stroke, its shape and both parts.
    assert!(ours["outline"].as_array().unwrap().len() >= 4, "{ours}");

    // The copied parts are whole too: the acute is still a mark, with its
    // anchor, and the E has its strokes and code point.
    let acute = glyph(&ds, "acutecomb");
    assert_eq!(acute["anchors"][0]["name"], "_top", "{acute}");
    assert!(!acute["strokes"].as_array().unwrap().is_empty());
    let e = glyph(&ds, "E");
    assert_eq!(e["unicodes"], json!(["E"]));
    assert!(!e["strokes"].as_array().unwrap().is_empty());
    assert!(!e["outline"].as_array().unwrap().is_empty());

    // One undo step takes all three away.
    undo_latest(&ds);
    for name in ["Eacute", "E", "acutecomb"] {
        let gone = fails(&ds, &["glyph", "show", name]);
        assert_eq!(gone["code"], "not_found", "{name}: {gone}");
    }
}

#[test]
fn a_copy_places_this_fonts_own_parts_where_it_has_them() {
    let (_src, big, _theirs) = source();
    let from = big.to_str().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "Demo", "latin-basic", "1000");
    let e_before = glyph(&ds, "E");

    let copied = ok(
        &ds,
        &[
            "glyph",
            "copy",
            "Eacute",
            "--from",
            from,
            "--as",
            "Eacute.alt",
        ],
    );
    assert!(copied["brought_along"].as_array().unwrap().is_empty());
    assert_eq!(names(&copied["placed_from_this_font"]), ["E", "acutecomb"]);
    let alt = glyph(&ds, "Eacute.alt");
    let bases: Vec<&str> = alt["components"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["base"].as_str().unwrap())
        .collect();
    assert_eq!(bases, ["E", "acutecomb"]);
    assert_eq!(alt["shapes"].as_array().unwrap().len(), 1);
    // The code point stays with this font's É; this font's E is untouched.
    assert!(alt["unicodes"].as_array().unwrap().is_empty(), "{alt}");
    assert_eq!(glyph(&ds, "E"), e_before);
}

#[test]
fn a_copy_that_would_be_built_from_itself_is_refused_with_a_next_step() {
    let (_src, big, _theirs) = source();
    let from = big.to_str().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "Empty", "none", "1000");
    // É places an E. Copied as E into a font with no E, it would place itself.
    let refused = fails(
        &ds,
        &["glyph", "copy", "Eacute", "--from", from, "--as", "E"],
    );
    assert_eq!(refused["code"], "validation", "{refused}");
    assert!(
        refused["message"]
            .as_str()
            .unwrap()
            .contains("built from itself"),
        "{refused}"
    );
    assert!(
        refused["hint"].as_str().unwrap().contains("--as"),
        "{refused}"
    );
    fails(&ds, &["glyph", "show", "E"]);
}

#[test]
fn copying_a_glyph_the_source_lacks_names_the_source_and_how_to_list_it() {
    let dir = tempfile::tempdir().unwrap();
    let source = new_font(&dir.path().join("source"), "Source", "latin-basic", "1000");
    let target = new_font(&dir.path().join("target"), "Target", "none", "1000");
    let from = source.to_str().unwrap();
    let err = fails(&target, &["glyph", "copy", "nosuch", "--from", from]);
    assert_eq!(err["code"], "not_found", "{err}");
    let message = err["message"].as_str().unwrap();
    assert!(message.contains("has no glyph `nosuch`"), "{err}");
    assert!(
        message.contains(from),
        "the source is named by its path: {err}"
    );
    assert_eq!(err["details"]["glyph"], "nosuch", "{err}");
    assert!(
        err["hint"].as_str().unwrap().contains("font glyphs"),
        "the hint names the command that lists the source's names: {err}"
    );
}

#[test]
fn copying_a_glyph_that_draws_nothing_is_refused_with_the_way_to_draw_it() {
    let dir = tempfile::tempdir().unwrap();
    let source = new_font(&dir.path().join("source"), "Source", "none", "1000");
    ok(&source, &["glyph", "new", "blank", "--advance", "500"]);
    let target = new_font(&dir.path().join("target"), "Target", "none", "1000");
    let err = fails(
        &target,
        &["glyph", "copy", "blank", "--from", source.to_str().unwrap()],
    );
    assert_eq!(err["code"], "validation", "{err}");
    assert!(
        err["message"]
            .as_str()
            .unwrap()
            .contains("has no strokes to borrow"),
        "{err}"
    );
    assert_eq!(err["details"]["glyph"], "blank", "{err}");
    assert!(
        err["hint"]
            .as_str()
            .unwrap()
            .contains("glyph extract-strokes"),
        "{err}"
    );
    assert!(
        run(&target, &["glyph", "show", "blank"]).1["ok"] == false,
        "nothing was copied"
    );
}

#[test]
fn copying_under_a_name_a_font_cannot_hold_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let source = new_font(&dir.path().join("source"), "Source", "latin-basic", "1000");
    let target = new_font(&dir.path().join("target"), "Target", "none", "1000");
    let err = fails(
        &target,
        &[
            "glyph",
            "copy",
            "a",
            "--from",
            source.to_str().unwrap(),
            "--as",
            "not a name",
        ],
    );
    assert_eq!(err["code"], "validation", "{err}");
    assert!(
        run(&target, &["glyph", "show", "a"]).1["ok"] == false,
        "nothing was copied under either name"
    );
}

/// CLI e2e: a batch of copies reads the font that it copies from once, not
/// once a copy, and leaves the font as the same copies leave it one by one.
/// Each command's reply in the batch is the reply that it gives on its own.
/// The timing lines say how often the source was read, which no reply shows.
#[test]
fn a_batch_of_copies_reads_the_source_once() {
    let dir = tempfile::tempdir().unwrap();
    let source = new_font(&dir.path().join("source"), "Source", "latin-basic", "1000");
    let from = source.to_str().unwrap();
    let glyphs = ["Eacute", "b", "d", "o"];

    let one_by_one = new_font(&dir.path().join("one"), "Target", "none", "1000");
    let alone: Vec<Value> = glyphs
        .iter()
        .map(|name| ok(&one_by_one, &["glyph", "copy", name, "--from", from]))
        .collect();

    let batched = new_font(&dir.path().join("batch"), "Target", "none", "1000");
    let commands: Vec<Vec<&str>> = glyphs
        .iter()
        .map(|name| vec!["glyph", "copy", name, "--from", from])
        .collect();
    let out = loveletter()
        .env("LOVELETTER_TIMING", "1")
        .arg("--font")
        .arg(&batched)
        .args([
            "batch",
            "--commands",
            &serde_json::to_string(&commands).unwrap(),
        ])
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
    assert!(out.status.success() && v["ok"] == true, "{v}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    let reads = stderr
        .lines()
        .filter(|l| l.starts_with("timing: copy: read the font to copy from"))
        .count();
    assert_eq!(
        reads, 1,
        "the source is read once for four copies:\n{stderr}"
    );

    let rows = v["result"]["commands"].as_array().unwrap();
    assert_eq!(rows.len(), glyphs.len());
    for (row, own) in rows.iter().zip(&alone) {
        for key in ["glyph", "from", "scale", "replaced", "brought_along"] {
            assert_eq!(row["reply"][key], own[key], "{key}: {row} vs {own}");
        }
    }
    let all = |font: &Path| ok(font, &["glyph", "show", "--all"])["glyphs"].clone();
    assert_eq!(
        all(&batched),
        all(&one_by_one),
        "the batch copied otherwise than the copies one by one"
    );
}
