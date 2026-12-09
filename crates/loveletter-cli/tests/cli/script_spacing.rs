//! CLI blackbox tests: per-script spacing features. Han text is set on the
//! em grid, so its full-width punctuation leaves a half-cell of white on
//! each side. The build derives three features from the glyphs themselves:
//! - `halt` halves the advance of each such glyph on a line;
//! - `chws` halves the space set beside one;
//! - `vhal` halves the advance of a column glyph down a column.
//!
//! A Latin font has no full-width punctuation, so its build carries none of
//! them.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use assert_cmd::Command;
use read_fonts::{FontRef, TableProvider};
use serde_json::Value;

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

/// A font seeded from `template`, as `font new` makes it.
fn new_font(dir: &Path, template: &str) -> PathBuf {
    crate::fixtures::font_into(
        dir,
        &[
            "--family",
            "Demo",
            "--style",
            "Regular",
            "--template",
            template,
        ],
        &[],
    )
}

fn build(font: &Path, dir: &Path) -> Vec<u8> {
    let ttf = dir.join("demo.ttf");
    ok(font, &["font", "build", "--out", ttf.to_str().unwrap()]);
    std::fs::read(ttf).unwrap()
}

/// The GPOS feature tags the built font carries, sorted.
fn gpos_features(bytes: &[u8]) -> Vec<String> {
    let font = FontRef::new(bytes).unwrap();
    let gpos = font.gpos().expect("the build carries GPOS");
    let list = gpos.feature_list().unwrap();
    let mut tags: Vec<String> = list
        .feature_records()
        .iter()
        .map(|r| r.feature_tag().to_string())
        .collect();
    tags.sort();
    tags
}

/// The advances of a shaped line, as `(glyph, x_advance)`.
fn line(font: &Path, text: &str, features: &[&str]) -> Vec<(String, i64)> {
    let mut args = vec!["shape", text];
    let features = features.join(",");
    if !features.is_empty() {
        args.extend(["--features", &features]);
    }
    let v = ok(font, &args);
    v["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| {
            (
                g["glyph"].as_str().unwrap().to_owned(),
                g["x_advance"].as_i64().unwrap(),
            )
        })
        .collect()
}

#[test]
fn halt_and_chws_fire_for_han_punctuation_and_latin_carries_neither() {
    let dir = tempfile::tempdir().unwrap();
    let han = new_font(dir.path(), "cjk-basic");
    let upm = ok(&han, &["font", "info"])["metrics"]["upm"]
        .as_f64()
        .unwrap();

    // The Han build carries all three features, derived from the glyphs.
    let bytes = build(&han, dir.path());
    let features = gpos_features(&bytes);
    assert!(features.iter().any(|f| f == "halt"), "{features:?}");
    assert!(features.iter().any(|f| f == "chws"), "{features:?}");
    assert!(features.iter().any(|f| f == "vhal"), "{features:?}");

    // Off by default: the punctuation keeps its full advance.
    let plain = line(&han, "。　。", &[]);
    assert_eq!(
        plain,
        vec![
            ("uni3002".to_owned(), upm as i64),
            ("uni3000".to_owned(), upm as i64),
            ("uni3002".to_owned(), upm as i64),
        ],
        "{plain:?}"
    );

    // `halt` halves each full-width punctuation glyph; `chws` halves the
    // ideographic space between two of them, once, not twice.
    let compressed = line(&han, "。　。", &["halt", "chws"]);
    let half = (upm / 2.0) as i64;
    assert_eq!(
        compressed,
        vec![
            ("uni3002".to_owned(), half),
            ("uni3000".to_owned(), half),
            ("uni3002".to_owned(), half),
        ],
        "{compressed:?}"
    );
    // `halt` alone leaves the space at the em; only `chws` halves the space.
    let halted = line(&han, "。　。", &["halt"]);
    assert_eq!(halted[1].1, upm as i64, "{halted:?}");

    // A Latin font has no full-width punctuation, so its build carries none
    // of the three, and its proportional marks are not touched.
    let latin_dir = dir.path().join("latin");
    let latin = new_font(&latin_dir, "latin-basic");
    let latin_features = gpos_features(&build(&latin, dir.path()));
    for f in ["halt", "chws", "vhal"] {
        assert!(
            !latin_features.iter().any(|x| x == f),
            "{f}: {latin_features:?}"
        );
    }
}

#[test]
fn vhal_halves_the_column_glyph_down_a_column() {
    let dir = tempfile::tempdir().unwrap();
    let han = new_font(dir.path(), "cjk-basic");
    let upm = ok(&han, &["font", "info"])["metrics"]["upm"]
        .as_f64()
        .unwrap();
    ok(&han, &["font", "vertical", "on"]);
    build(&han, dir.path());

    let shape = |text: &str, features: &[&str]| -> Vec<(String, i64)> {
        let mut args = vec!["shape", text, "--vertical"];
        let features = features.join(",");
        if !features.is_empty() {
            args.extend(["--features", &features]);
        }
        let v = ok(&han, &args);
        v["glyphs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|g| {
                (
                    g["glyph"].as_str().unwrap().to_owned(),
                    g["y_advance"].as_i64().unwrap(),
                )
            })
            .collect()
    };

    // Without `vhal`, each column glyph advances a full em down the page.
    let full = shape("。！", &[]);
    assert_eq!(
        full,
        vec![
            ("uni3002.vert".to_owned(), -(upm as i64)),
            ("uniFF01".to_owned(), -(upm as i64)),
        ],
        "{full:?}"
    );
    // `vhal` halves the vertical advance of each of them. One is the `.vert`
    // form of the full stop, which is the glyph that the column uses. The
    // other is the exclamation mark, which the column uses as it is.
    let half = (upm / 2.0) as i64;
    let halved = shape("。！", &["vhal"]);
    assert_eq!(
        halved,
        vec![
            ("uni3002.vert".to_owned(), -half),
            ("uniFF01".to_owned(), -half),
        ],
        "{halved:?}"
    );
}
