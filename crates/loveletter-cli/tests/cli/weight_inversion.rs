//! CLI e2e: `font review` asks about a glyph that a heavier style of the
//! family draws with a thinner pen than a lighter style. The finding sits
//! under `family`, one for each pair of styles, and its fix draws the glyph
//! heavier again. The apps show the same review, so the blackbox UI layer
//! could add only a window that listed the same finding.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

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

/// The findings under `family` about pens. The whites that a heavier style closes are
/// tested in narrow_where_crowded.rs.
fn family_review(font: &Path, style: &str) -> Vec<Value> {
    let review = ok(font, &["--in-style", style, "font", "review"]);
    review["family"]
        .as_array()
        .expect("`family` is a list")
        .iter()
        .filter(|f| f["code"] == "weight_inverted")
        .cloned()
        .collect()
}

#[test]
fn a_bold_glyph_drawn_thinner_than_its_regular_is_asked_about_and_fixed() {
    let dir = tempfile::tempdir().unwrap();
    let ds = crate::fixtures::font_into(
        dir.path(),
        &["--family", "Demo", "--template", "latin-basic"],
        &[],
    );
    assert_eq!(
        family_review(&ds, "Regular"),
        Vec::<Value>::new(),
        "a font of one style has no pair to compare"
    );
    ok(
        &ds,
        &[
            "font",
            "add-style",
            "Bold",
            "--location",
            "Weight=700",
            "--weight",
            "bold",
        ],
    );
    ok(
        &ds,
        &["font", "add-style", "Italic", "--location", "Italic=1"],
    );
    assert_eq!(
        family_review(&ds, "Regular"),
        Vec::<Value>::new(),
        "a fresh Bold draws nothing thinner than the Regular"
    );

    // An earlier batch took `o` in the Bold down to a hairline.
    ok(&ds, &["--in-style", "Bold", "glyph", "clear-pen", "o"]);
    ok(
        &ds,
        &[
            "--in-style",
            "Bold",
            "glyph",
            "set-pen-scale",
            "o",
            "--scale",
            "0.3",
        ],
    );
    let bold = ok(&ds, &["--in-style", "Bold", "glyph", "show", "o"]);
    let regular = ok(&ds, &["glyph", "show", "o"]);
    let thin = bold["glyph"]["effective_pen"]["width"].as_f64().unwrap();
    let whole = regular["glyph"]["effective_pen"]["width"].as_f64().unwrap();
    assert!(thin < whole, "{thin} against {whole}");

    let found = family_review(&ds, "Regular");
    assert_eq!(found.len(), 1, "one finding for the pair: {found:?}");
    let f = &found[0];
    assert_eq!(f["code"], "weight_inverted", "{f}");
    assert_eq!(f["severity"], "low", "{f}");
    assert_eq!(f["heavier"], "Bold", "{f}");
    assert_eq!(f["lighter"], "Regular", "{f}");
    assert_eq!(
        f["glyphs"],
        json!([{ "glyph": "o", "heavier": thin, "lighter": whole }]),
        "{f}"
    );
    let message = f["message"].as_str().unwrap();
    assert!(message.ends_with("Is that on purpose?"), "{message}");
    assert!(message.contains("o at"), "{message}");

    // The Bold's review asks the same question, and asks it about the Italic
    // too.
    let bold = family_review(&ds, "Bold");
    let lighter: Vec<&Value> = bold.iter().map(|f| &f["lighter"]).collect();
    assert_eq!(lighter, [&json!("Regular"), &json!("Italic")], "{bold:?}");
    assert_eq!(bold[0], found[0]);
    // The Italic stands beside the Regular at the same weight: no pair. Beside
    // the Bold it is the lighter style.
    let italic = family_review(&ds, "Italic");
    assert_eq!(italic.len(), 1, "{italic:?}");
    assert_eq!(italic[0]["heavier"], "Bold", "{italic:?}");
    assert_eq!(italic[0]["lighter"], "Italic", "{italic:?}");

    // The fix is a complete command, and after it there is nothing to ask.
    let fix = f["fix"].as_str().unwrap();
    assert!(fix.starts_with("glyph set-pen-scale o "), "{fix}");
    let args: Vec<&str> = fix.split_whitespace().collect();
    ok(&ds, &args);
    assert_eq!(family_review(&ds, "Regular"), Vec::<Value>::new());
}
