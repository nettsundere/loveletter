//! CLI e2e: `glyph restore` takes back what `glyph show` prints, for one
//! glyph or all of them, and the font is the same afterwards. An agent saves
//! a glyph with show and puts it back with restore, with no field to strip
//! by hand. The apps have no text form of a glyph, so the blackbox UI layer
//! has nothing to add.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use assert_cmd::Command;
use serde_json::Value;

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

/// The command's whole reply, as it printed it.
fn printed(font: &Path, args: &[&str]) -> String {
    let out = loveletter()
        .arg("--font")
        .arg(font)
        .args(args)
        .assert()
        .success();
    String::from_utf8(out.get_output().stdout.clone()).unwrap()
}

fn ok(font: &Path, args: &[&str]) -> Value {
    let v: Value = serde_json::from_str(&printed(font, args)).unwrap();
    assert_eq!(v["ok"], true, "{args:?}: {v}");
    v["result"].clone()
}

fn font_from(dir: &Path, template: &str) -> PathBuf {
    // The terminal symbols are drawn for the cell of a monospace font. Here
    // they go into a font made from another template.
    if template == "terminal" {
        crate::fixtures::font_into(
            dir,
            &[
                "--family",
                "Demo",
                "--template",
                "latin-basic",
                "--monospace",
                "600",
            ],
            &[&["font", "add-template", "terminal"]],
        )
    } else {
        crate::fixtures::font_into(dir, &["--family", "Demo", "--template", template], &[])
    }
}

fn ufo_bytes(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    fn walk(p: &Path, out: &mut Vec<(PathBuf, Vec<u8>)>) {
        for e in std::fs::read_dir(p).unwrap() {
            let e = e.unwrap().path();
            if e.is_dir() {
                walk(&e, out);
            } else {
                out.push((e.clone(), std::fs::read(&e).unwrap()));
            }
        }
    }
    let mut v = Vec::new();
    walk(&dir.join("Demo-Regular.ufo"), &mut v);
    v.sort();
    v
}

fn templates() -> Vec<String> {
    let out = loveletter().args(["template", "list"]).assert().success();
    let v: Value = serde_json::from_slice(&out.get_output().stdout).unwrap();
    v["result"]["templates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn every_glyph_of_every_template_shows_and_restores_to_the_same_font() {
    let work = tempfile::tempdir().unwrap();
    for template in templates() {
        let dir = work.path().join(&template);
        let ds = font_from(&dir, &template);
        let stored = ufo_bytes(&dir);
        let shown = printed(&ds, &["glyph", "show", "--all"]);
        let file = dir.join("all.json");
        std::fs::write(&file, &shown).unwrap();
        let at = format!("@{}", file.display());
        ok(&ds, &["glyph", "restore", "--glyph", &at]);
        assert_eq!(
            printed(&ds, &["glyph", "show", "--all"]),
            shown,
            "{template}: show, restore, show"
        );
        assert!(
            ufo_bytes(&dir) == stored,
            "{template}: restoring every glyph as shown changed the font"
        );
    }
}

#[test]
fn one_glyph_restores_from_the_reply_its_result_or_the_glyph_alone() {
    let work = tempfile::tempdir().unwrap();
    let ds = font_from(work.path(), "latin-basic");
    ok(&ds, &["glyph", "derive", "o"]);
    let reply = printed(&ds, &["glyph", "show", "o"]);
    let v: Value = serde_json::from_str(&reply).unwrap();
    let stored = ufo_bytes(work.path());
    for form in [
        reply.clone(),
        v["result"].to_string(),
        v["result"]["glyph"].to_string(),
    ] {
        ok(&ds, &["glyph", "restore", "--glyph", &form]);
        assert_eq!(printed(&ds, &["glyph", "show", "o"]), reply);
        assert!(ufo_bytes(work.path()) == stored);
    }

    // `show` derives the pen, and restore only reads it, never sets it.
    // Restore refuses a glyph with a different pen in plain words, and names
    // what to change instead.
    let mut glyph = v["result"]["glyph"].clone();
    glyph["effective_pen"]["width"] = Value::from(7.0);
    let out = loveletter()
        .arg("--font")
        .arg(&ds)
        .args(["glyph", "restore", "--glyph", &glyph.to_string()])
        .assert()
        .failure();
    let err: Value = serde_json::from_slice(&out.get_output().stdout).unwrap();
    assert!(
        err["error"]["message"]
            .as_str()
            .unwrap()
            .contains("effective_pen"),
        "{err}"
    );
    assert!(
        err["error"]["hint"].as_str().unwrap().contains("`pen`"),
        "{err}"
    );
    assert!(ufo_bytes(work.path()) == stored);
}
