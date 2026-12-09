//! CLI blackbox tests: latin-basic contains the bulk-fill symbols:
//! - the currencies that the Latin-1 set lacked (₽ ₹ ₩ ₫ ₪ ₴);
//! - the math operators beyond ± × ÷ (∑ ∏ √ ∞ ∫ ≈ ≠ ≤ ≥);
//! - the common arrows (← ↑ → ↓ and the doubled block);
//! - the dingbat shapes (★ ☆ ✓ ✗ ● ○);
//! - the chess pieces and the musical notes.
//!
//! Through HarfBuzz, each one is a glyph of its own. The math operators sit
//! on the middle of the figures, as + does. These tests sit below the UI
//! layer, because the way a text engine shapes the built font, and where the
//! ink of a sign sits, are not visible through the accessibility tree.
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

fn new_font(dir: &Path) -> PathBuf {
    crate::fixtures::font_into(dir, &["--family", "Demo", "--template", "latin-basic"], &[])
}

fn names(glyphs: &Value) -> Vec<String> {
    glyphs
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["glyph"].as_str().unwrap().to_owned())
        .collect()
}

/// The ink box of the first glyph that `layout` sets for `text`.
fn ink(ds: &Path, text: &str) -> Vec<f64> {
    ok(ds, &["layout", text])["glyphs"][0]["bbox"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_f64().unwrap())
        .collect()
}

/// Every symbol that the bulk-fill job adds to latin-basic, in one string.
const SYMBOLS: &str = "₽₹₩₫₪₴∑∏√∞∫≈≠≤≥←↑→↓↔↕⇐⇑⇒⇓⇔★☆✓✗●○♔♕♖♗♘♙♚♛♜♝♞♟♩♪♫♬♭♮♯";

/// The math operators added beyond ± × ÷. The review should keep them on
/// the middle of the figures.
const MATH_OPERATORS: &[&str] = &["∑", "∏", "√", "∞", "∫", "≈", "≠", "≤", "≥"];

#[test]
fn latin_basic_carries_the_bulk_fill_symbols() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    let set = ok(&ds, &["layout", SYMBOLS]);
    assert_eq!(set["missing"], Value::Array(vec![]), "{set}");
    let shaped = names(&ok(&ds, &["shape", SYMBOLS])["glyphs"]);
    assert_eq!(shaped.len(), SYMBOLS.chars().count(), "{shaped:?}");
    assert!(!shaped.iter().any(|g| g == ".notdef"), "{shaped:?}");
    assert_eq!(names(&set["glyphs"]), shaped, "layout and shape agree");
}

/// The math operators sit on the middle of the figures, as + does.
#[test]
fn the_math_operators_sit_on_the_figures_middle() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    let plus = ink(&ds, "+");
    let middle = (plus[1] + plus[3]) / 2.0;
    for sign in MATH_OPERATORS {
        let b = ink(&ds, sign);
        let centre = (b[1] + b[3]) / 2.0;
        assert!(
            (centre - middle).abs() < 30.0,
            "{sign} centred at {centre}, + at {middle}"
        );
    }
}

/// A fresh latin-basic, with every symbol accepted: the review reports
/// nothing high or medium about the bulk-fill glyphs.
#[test]
fn the_bulk_fill_symbols_draw_without_review_findings() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    ok(&ds, &["glyph", "derive", "--all"]);
    let added: Vec<&str> = [
        "ruble",
        "rupee",
        "won",
        "dong",
        "shekel",
        "hryvnia",
        "summation",
        "product",
        "radical",
        "infinity",
        "integral",
        "approxequal",
        "notequal",
        "lessequal",
        "greaterequal",
        "arrowleft",
        "arrowup",
        "arrowright",
        "arrowdown",
        "arrowleftright",
        "arrowupdown",
        "arrowdblleft",
        "arrowdblup",
        "arrowdblright",
        "arrowdbldown",
        "arrowdblleftright",
        "blackstar",
        "whitestar",
        "checkmark",
        "ballotx",
        "blackcircle",
        "whitecircle",
        "whiteking",
        "whitequeen",
        "whiterook",
        "whitebishop",
        "whiteknight",
        "whitepawn",
        "blackking",
        "blackqueen",
        "blackrook",
        "blackbishop",
        "blackknight",
        "blackpawn",
        "quarternote",
        "eighthnote",
        "beamedeighths",
        "beamedsixteenths",
        "flat",
        "natural",
        "sharp",
    ]
    .to_vec();
    let review = ok(&ds, &["font", "review"]);
    let serious: Vec<String> = review["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|g| added.contains(&g["glyph"].as_str().unwrap()))
        .flat_map(|g| {
            g["findings"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|f| f["severity"] == "high" || f["severity"] == "medium")
                .map(|f| format!("{}: {}", g["glyph"], f["message"]))
                .collect::<Vec<_>>()
        })
        .collect();
    assert!(serious.is_empty(), "{serious:#?}");
}
