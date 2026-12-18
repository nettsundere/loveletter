//! CLI blackbox tests: what an agent reads and sends in bulk, and what it
//! reads before a font exists.
//!
//! - Ops come inline, from a file or from stdin.
//! - `glyph show` reads one glyph, several or all of them, each with every
//!   setting that an op can store. A name that is not a glyph is listed
//!   under `not_found`, and the others are still shown.
//! - A build never writes TrueType under another format's name.
//! - The briefing and the help name the templates for every script.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use assert_cmd::Command;
use serde_json::{Value, json};

fn loveletter() -> Command {
    static DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    let config = DIR.get_or_init(|| tempfile::tempdir().expect("temp config dir"));
    let mut cmd = Command::cargo_bin("loveletter").expect("binary built by cargo test");
    cmd.env("LOVELETTER_CONFIG_DIR", config.path())
        .env_remove("LOVELETTER_FONT");
    cmd
}

fn reply(out: &std::process::Output) -> Value {
    serde_json::from_slice(&out.stdout).expect("stdout is one JSON document")
}

fn ok(font: &Path, args: &[&str]) -> Value {
    let out = loveletter()
        .arg("--font")
        .arg(font)
        .args(args)
        .output()
        .unwrap();
    let v = reply(&out);
    assert!(out.status.success() && v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

fn fails(font: &Path, args: &[&str], code: i32) -> Value {
    let out = loveletter()
        .arg("--font")
        .arg(font)
        .args(args)
        .output()
        .unwrap();
    let v = reply(&out);
    assert_eq!(out.status.code(), Some(code), "{args:?}: {v}");
    assert_eq!(v["ok"], false, "{v}");
    v["error"].clone()
}

fn font_from(template: &str) -> (tempfile::TempDir, PathBuf) {
    crate::fixtures::font(&["--family", "Demo", "--template", template], &[])
}

/// [`font_from`] with every placeholder derived.
fn derived_font(template: &str) -> (tempfile::TempDir, PathBuf) {
    crate::fixtures::font(
        &["--family", "Demo", "--template", template],
        &[&["glyph", "derive", "--all"]],
    )
}

fn pen_scale_ops(scale: f64) -> String {
    json!([
        { "op": "set_pen_scale", "glyph": "o", "scale": scale },
        { "op": "set_pen_scale", "glyph": "n", "scale": scale },
    ])
    .to_string()
}

#[test]
fn batch_ops_come_inline_from_a_file_or_from_stdin() {
    let (dir, ds) = derived_font("latin-basic");
    let scale = |ds: &Path| ok(ds, &["glyph", "show", "o"])["glyph"]["pen_scale"].clone();

    // From a file.
    let file = dir.path().join("ops.json");
    std::fs::write(&file, pen_scale_ops(0.9)).unwrap();
    ok(&ds, &["batch", "--ops", &format!("@{}", file.display())]);
    assert_eq!(scale(&ds), 0.9);

    // From stdin, as `-` and as `@-`.
    for (arg, value) in [("-", 0.8), ("@-", 0.7)] {
        let out = loveletter()
            .arg("--font")
            .arg(&ds)
            .args(["batch", "--ops", arg])
            .write_stdin(pen_scale_ops(value))
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", reply(&out));
        assert_eq!(scale(&ds), value);
    }

    // The errors for bad JSON and for a missing file name all three ways to
    // pass the ops in.
    let e = fails(&ds, &["batch", "--ops", "[{"], 3);
    let hint = e["hint"].as_str().unwrap();
    assert!(
        hint.contains("@file") && hint.contains("- to read stdin"),
        "{e}"
    );
    let missing = dir.path().join("nope.json");
    let e = fails(
        &ds,
        &["batch", "--ops", &format!("@{}", missing.display())],
        4,
    );
    assert!(e["message"].as_str().unwrap().contains("nope.json"), "{e}");
    assert!(e["hint"].as_str().unwrap().contains("stdin"), "{e}");
}

#[test]
fn glyph_show_reads_several_glyphs_or_all_with_every_setting() {
    let (_dir, ds) = derived_font("latin-basic");
    ok(&ds, &["batch", "--ops", &pen_scale_ops(0.85)]);

    // One name: the reply as it always was.
    let one = ok(&ds, &["glyph", "show", "o"]);
    assert_eq!(one["glyph"]["name"], "o");
    assert!(one["terminals"].is_array(), "{one}");

    // Several, in the order named.
    let two = ok(&ds, &["glyph", "show", "n", "o"]);
    let rows = two["glyphs"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["glyph"]["name"], "n");
    assert_eq!(rows[1], one);

    // Every glyph, in the font's order, slimmed to the fields asked for.
    let all = ok(
        &ds,
        &["glyph", "show", "--all", "--fields", "pen_scale,advance"],
    );
    let listed = ok(&ds, &["glyph", "list"])["glyphs"]
        .as_array()
        .unwrap()
        .len();
    let rows = all["glyphs"].as_array().unwrap();
    assert_eq!(rows.len(), listed);
    for row in rows {
        let keys: BTreeSet<&str> = row["glyph"]
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(
            keys,
            BTreeSet::from(["advance", "name", "pen_scale"]),
            "{row}"
        );
        assert!(row.get("terminals").is_none(), "{row}");
        let name = row["glyph"]["name"].as_str().unwrap();
        // The template draws the superiors, fractions and ordinals with eight
        // tenths of the pen width, so that their small figures keep the colour
        // of the text.
        let small = [
            "onesuperior",
            "twosuperior",
            "threesuperior",
            "onequarter",
            "onehalf",
            "threequarters",
            "ordfeminine",
            "ordmasculine",
            "trademark",
        ];
        let expected = if ["o", "n"].contains(&name) {
            json!(0.85)
        } else if small.contains(&name) {
            json!(0.8)
        } else if name == "r" {
            // The template draws r a shade heavier, so its hooded arm sets
            // the set's grey (since 2026-10-31; 1.015 since the weight is
            // read as the thickness of the main strokes, 2026-11-13).
            json!(1.015)
        } else {
            // An unset setting is shown, not left out.
            Value::Null
        };
        assert_eq!(row["glyph"]["pen_scale"], expected, "{row}");
    }

    let e = fails(&ds, &["glyph", "show", "o", "--fields", "colour"], 3);
    assert!(e["hint"].as_str().unwrap().contains("pen_scale"), "{e}");
    let e = fails(&ds, &["glyph", "show"], 2);
    assert_eq!(e["code"], "usage");
}

/// A script that reads many glyphs in one call keeps the reply for every
/// glyph that it found when one name was deleted or mistyped.
#[test]
fn glyph_show_lists_the_names_that_it_did_not_find() {
    let (_dir, ds) = derived_font("latin-basic");
    let some = ok(
        &ds,
        &["glyph", "show", "o", "nosuch", "n", "--fields", "advance"],
    );
    let rows = some["glyphs"].as_array().unwrap();
    let names: Vec<&str> = rows
        .iter()
        .map(|r| r["glyph"]["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["o", "n"], "{some}");
    assert_eq!(some["not_found"], json!(["nosuch"]), "{some}");
    // A call that finds every name has no such list.
    let all_found = ok(&ds, &["glyph", "show", "o", "n", "--fields", "advance"]);
    assert!(all_found.get("not_found").is_none(), "{all_found}");
    // A call that finds none of its names fails and lists them all.
    let e = fails(&ds, &["glyph", "show", "nosuch", "gone"], 3);
    assert_eq!(e["code"], "not_found");
    assert_eq!(e["details"]["not_found"], json!(["nosuch", "gone"]), "{e}");
    assert!(e["hint"].as_str().unwrap().contains("glyph list"), "{e}");
    // One name that is not a glyph fails as it always did.
    let e = fails(&ds, &["glyph", "show", "nosuch"], 3);
    assert_eq!(e["code"], "not_found");
    assert_eq!(e["message"], "glyph `nosuch` does not exist", "{e}");
    assert_eq!(e["details"]["glyph"], "nosuch", "{e}");
}

#[test]
fn every_field_of_the_glyph_model_is_shown_and_restores_the_glyph() {
    let (_dir, ds) = font_from("latin-basic");
    // The glyph model as `schema` publishes it: every field that an op can
    // set.
    let schema = crate::schema();
    let fields: BTreeSet<String> = schema["op"]["$defs"]["Glyph"]["properties"]
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect();
    assert!(fields.contains("pen_scale") && fields.contains("joins"));
    let shown = ok(&ds, &["glyph", "show", "o"])["glyph"].clone();
    let keys: BTreeSet<String> = shown.as_object().unwrap().keys().cloned().collect();
    let unshown: Vec<&String> = fields.difference(&keys).collect();
    assert!(unshown.is_empty(), "glyph show leaves out {unshown:?}");

    // The values shown for unset settings are the real defaults. Restoring
    // the glyph as shown gives back the same glyph.
    let mut glyph = shown.clone();
    glyph.as_object_mut().unwrap().remove("effective_pen");
    ok(&ds, &["glyph", "restore", "--glyph", &glyph.to_string()]);
    assert_eq!(ok(&ds, &["glyph", "show", "o"])["glyph"], shown);
}

#[test]
fn a_build_never_writes_truetype_under_another_formats_name() {
    let (dir, ds) = font_from("latin-basic");
    for name in ["x.otf", "x.OTF", "x.ttc"] {
        let out = dir.path().join(name);
        let e = fails(&ds, &["font", "build", "--out", out.to_str().unwrap()], 2);
        assert_eq!(e["code"], "usage");
        assert!(e["message"].as_str().unwrap().contains("TrueType"), "{e}");
        assert!(e["hint"].as_str().unwrap().contains("x.ttf"), "{e}");
        assert!(!out.exists(), "{name} was written");
    }
}

#[test]
fn the_first_briefing_needs_no_font_and_names_the_templates() {
    let out = loveletter().arg("prompt").output().unwrap();
    let v = reply(&out);
    assert!(out.status.success(), "{v}");
    let prompt = v["result"]["prompt"].as_str().unwrap();
    let templates = loveletter().args(["template", "list"]).output().unwrap();
    let templates = reply(&templates)["result"]["templates"].clone();
    let help = loveletter()
        .args(["font", "new", "--help"])
        .output()
        .unwrap();
    let help = String::from_utf8(help.stdout).unwrap();
    let readme =
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../README.md"))
            .unwrap();
    for t in templates.as_array().unwrap() {
        let name = t["name"].as_str().unwrap();
        assert!(prompt.contains(name), "the briefing names {name}");
        assert!(readme.contains(name), "the README names {name}");
        // The terminal symbols are drawn for each font; they are not a template
        // to start a font from.
        if name != "terminal" {
            assert!(help.contains(name), "`font new --help` names {name}");
        }
    }
    assert!(prompt.contains("font new"), "{prompt}");
    assert!(v["result"]["next"].as_str().unwrap().contains("font new"));
}
