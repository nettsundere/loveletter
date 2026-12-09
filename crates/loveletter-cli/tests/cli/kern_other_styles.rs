//! CLI blackbox test: `kern auto` kerns the style that it runs in, and its
//! reply names the family's other styles under `other_styles`: whether each
//! one's kerning follows its shapes, and the command that kerns one that
//! does not. A person who changed letters in a family and ran it once
//! believed that the whole family was kerned (2026-11-14).
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use serde_json::{Value, json};

fn ok(font: &Path, args: &[&str]) -> Value {
    let out = assert_cmd::Command::cargo_bin("loveletter")
        .unwrap()
        .arg("--font")
        .arg(font)
        .args(args)
        .assert()
        .success();
    let v: Value = serde_json::from_slice(&out.get_output().stdout).unwrap();
    assert_eq!(v["ok"], true, "{v}");
    v["result"].clone()
}

#[test]
fn kern_auto_names_the_styles_that_it_did_not_kern() {
    let (_dir, ds) = crate::fixtures::font(
        &["--family", "Demo", "--template", "latin-basic"],
        &[
            &["glyph", "derive", "--all"],
            &["font", "add-style", "Bold"],
        ],
    );
    let regular = ok(&ds, &["kern", "auto"]);
    assert_eq!(
        regular["other_styles"],
        json!([{
            "style": "Bold",
            "state": "stopped",
            "next": "loveletter kern auto --in-style Bold",
        }]),
        "{regular}"
    );
    // Once Bold is kerned, it follows its shapes and needs no command.
    let bold = ok(&ds, &["--in-style", "Bold", "kern", "auto"]);
    assert_eq!(bold["other_styles"][0]["style"], "Regular", "{bold}");
    assert_eq!(bold["other_styles"][0]["state"], "follows", "{bold}");
    let again = ok(&ds, &["kern", "auto"]);
    assert_eq!(
        again["other_styles"],
        json!([{ "style": "Bold", "state": "follows" }]),
        "{again}"
    );
}
