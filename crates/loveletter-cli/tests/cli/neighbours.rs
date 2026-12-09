//! CLI blackbox test: `glyph context` places a glyph between context letters,
//! the way the editor shows it while the glyph is drawn. In a joined font,
//! `glyph plugs` shows where a letter plugs into its neighbours, and
//! `glyph plug` uses those places. The editors' scenarios read the same
//! numbers off the canvas. This layer covers the picture file and the JSON
//! that every agent reads.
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

fn run(font: &Path, args: &[&str]) -> (Option<i32>, Value) {
    let out = loveletter()
        .arg("--font")
        .arg(font)
        .args(args)
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
    (out.status.code(), v)
}

fn ok(font: &Path, args: &[&str]) -> Value {
    let (code, v) = run(font, args);
    assert!(code == Some(0) && v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

fn fails(font: &Path, args: &[&str], code: i32) -> Value {
    let (got, v) = run(font, args);
    assert_eq!(got, Some(code), "{args:?}: {v}");
    assert_eq!(v["ok"], false, "{v}");
    v["error"].clone()
}

/// A font made from a template, with every glyph derived, so that letters
/// have strokes to join and ink to see.
fn drawn_font(dir: &Path, template: &str) -> PathBuf {
    crate::fixtures::font_into(
        dir,
        &["--family", "Demo", "--template", template],
        &[&["glyph", "derive", "--all"]],
    )
}

fn advance(font: &Path, glyph: &str) -> f64 {
    ok(font, &["glyph", "show", glyph])["glyph"]["advance"]
        .as_f64()
        .unwrap()
}

fn placed_names(reply: &Value) -> Vec<String> {
    reply["placed"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["glyph"].as_str().unwrap_or_default().to_owned())
        .collect()
}

#[test]
fn context_sets_the_glyph_between_its_default_and_typed_neighbours() {
    let dir = tempfile::tempdir().unwrap();
    let ds = drawn_font(dir.path(), "latin-basic");
    let n = advance(&ds, "n");

    // No context given: lowercase sits between n's, capitals between H's.
    let around = ok(&ds, &["glyph", "context", "a"]);
    assert_eq!(around["context"], "n_n");
    assert_eq!(placed_names(&around), ["n", "a", "n"]);
    assert_eq!(around["placed"][1]["edited"], true);
    assert_eq!(around["placed"][1]["x"], 0.0);
    assert_eq!(around["before"].as_f64().unwrap(), n);
    assert_eq!(around["after"].as_f64().unwrap(), n);
    assert_eq!(around["joined"], false);
    assert_eq!(ok(&ds, &["glyph", "context", "B"])["context"], "H_H");

    // A typed context: `_` is the glyph, and the rest is laid out around it.
    // The placement is the same one that `layout` reports for the whole line.
    let typed = ok(&ds, &["glyph", "context", "n", "--with", "o_e"]);
    assert_eq!(placed_names(&typed), ["o", "n", "e"]);
    let line = ok(&ds, &["layout", "one"]);
    let o_right = line["glyphs"][1]["x"].as_f64().unwrap();
    assert_eq!(typed["before"].as_f64().unwrap(), o_right);
    assert_eq!(
        typed["after"].as_f64().unwrap(),
        line["width"].as_f64().unwrap() - o_right - n
    );

    // The picture an agent looks at: the line, the glyph drawn on top.
    let png = dir.path().join("context.png");
    let drawn = ok(
        &ds,
        &[
            "glyph",
            "context",
            "n",
            "--with",
            "o_e",
            "--out",
            png.to_str().unwrap(),
        ],
    );
    assert!(drawn["image"].is_object(), "{drawn}");
    assert!(std::fs::metadata(&png).unwrap().len() > 0);

    // For a context with no place for the glyph, the error says how to write
    // one.
    let e = fails(&ds, &["glyph", "context", "n", "--with", "oe"], 3);
    assert!(e["message"].as_str().unwrap().contains("no `_`"), "{e}");
    assert!(e["hint"].as_str().unwrap().contains("n_n"), "{e}");
}

#[test]
fn cyrillic_letters_sit_between_o_cy() {
    let dir = tempfile::tempdir().unwrap();
    let ds = drawn_font(dir.path(), "cyrillic-basic");
    let lower = ok(&ds, &["glyph", "context", "el-cy"]);
    assert_eq!(lower["context"], "\u{043E}_\u{043E}");
    assert_eq!(placed_names(&lower), ["o-cy", "el-cy", "o-cy"]);
    assert_eq!(
        ok(&ds, &["glyph", "context", "O-cy"])["context"],
        "\u{041E}_\u{041E}"
    );
}

#[test]
fn in_a_joined_font_the_context_takes_the_joined_forms_layout_picks() {
    let dir = tempfile::tempdir().unwrap();
    let ds = drawn_font(dir.path(), "latin-basic");
    ok(&ds, &["font", "join", "on", "--force", "--no-legibility"]);
    let around = ok(&ds, &["glyph", "context", "n"]);
    assert_eq!(around["joined"], true, "{around}");
    // The forms are the ones that the layout of the whole line picks.
    let line = ok(&ds, &["layout", "nnn"]);
    let laid: Vec<String> = line["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["glyph"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(placed_names(&around), laid);
    assert!(laid.iter().all(|n| n.starts_with("n.join")), "{laid:?}");
}

#[test]
fn plugs_show_the_join_interface_and_plug_puts_an_end_on_one() {
    let dir = tempfile::tempdir().unwrap();
    let ds = drawn_font(dir.path(), "latin-basic");
    // A font whose letters do not join has no plugs.
    let apart = ok(&ds, &["glyph", "plugs", "n"]);
    assert_eq!(apart["joined"], false);
    assert_eq!(apart["plugs"].as_array().unwrap().len(), 0);

    ok(&ds, &["font", "join", "on", "--force", "--no-legibility"]);
    let n = advance(&ds, "n");
    let plugs = ok(&ds, &["glyph", "plugs", "n"]);
    let list = plugs["plugs"].as_array().unwrap();
    assert_eq!(list.len(), 4, "{plugs}");
    for p in list {
        let x = p["x"].as_f64().unwrap();
        match p["side"].as_str().unwrap() {
            "entry" => assert_eq!(x, 0.0),
            _ => assert_eq!(x, n),
        }
    }
    let low = list
        .iter()
        .find(|p| p["side"] == "exit" && p["high"] == false)
        .unwrap();
    let high = list
        .iter()
        .find(|p| p["side"] == "exit" && p["high"] == true)
        .unwrap();
    assert!(low["y"].as_f64().unwrap() < high["y"].as_f64().unwrap());

    // The end where the pen stops, put on the low exit plug.
    let ends = plugs["ends"].as_array().unwrap();
    let exit = ends.iter().find(|e| e["side"] == "exit").unwrap();
    let handle = exit["handle"].as_str().unwrap().to_owned();
    let before = exit["plugged"].clone();
    let plugged = ok(
        &ds,
        &["glyph", "plug", "n", "--handle", &handle, "--height", "low"],
    );
    assert_eq!(plugged["plug"]["side"], "exit");
    assert_eq!(plugged["plug"]["high"], false);
    let after = ok(&ds, &["glyph", "plugs", "n"]);
    let exit = after["ends"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["side"] == "exit")
        .unwrap()
        .clone();
    assert_eq!(exit["plugged"], "exit-low", "{after}");
    assert_eq!(exit["x"].as_f64().unwrap(), n);
    assert_eq!(exit["y"], low["y"]);

    // One undo step takes it back.
    let history = ok(&ds, &["history"]);
    let id = history["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["applied"] == true)
        .unwrap()["id"]
        .to_string();
    ok(&ds, &["undo", "--id", &id]);
    let undone = ok(&ds, &["glyph", "plugs", "n"]);
    let exit = undone["ends"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["side"] == "exit")
        .unwrap()
        .clone();
    assert_eq!(exit["plugged"], before);

    // A point in the middle of the letter is no end: the error names the ends.
    let middle = ok(&ds, &["glyph", "show", "n"])["glyph"]["strokes"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let e = fails(
        &ds,
        &[
            "glyph",
            "plug",
            "n",
            "--handle",
            &format!("handle-{middle}-99"),
        ],
        3,
    );
    assert!(e["hint"].as_str().unwrap().contains(&handle), "{e}");
    let e = fails(
        &ds,
        &[
            "glyph", "plug", "n", "--handle", &handle, "--height", "middle",
        ],
        3,
    );
    assert!(e["hint"].as_str().unwrap().contains("low"), "{e}");
}
