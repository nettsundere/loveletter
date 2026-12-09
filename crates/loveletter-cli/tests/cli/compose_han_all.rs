//! CLI blackbox tests: `font compose --han` with no value composes every
//! Han character that the shipped structures decompose. It builds them from
//! the parts that the font already draws. The order is parts before users:
//! each part comes before the characters that use it. So a run over a full
//! block needs no hand-made ids file. A character already in the font stays
//! as it is and is never re-composed. The CLI is the public surface for
//! agents, so these tests run the bare form end to end against the binary,
//! alongside `--han N` (compose_han.rs covers the form with a count).
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::collections::BTreeSet;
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

/// A stroke that draws a glyph. A radical with such a stroke counts as present.
const RADICAL_STROKES: &str = r#"[{"id":"heng","role":"heng","skeleton":"M 100 400 L 900 400"}]"#;

/// A minimal Han font: the latin-basic template (a pen and an em), then only
/// the named radicals, each drawn as one glyph. The font has no other Han, so
/// `--han` with no value composes exactly what these radicals can build.
fn radicals_font(dir: &Path, radicals: &[char]) -> PathBuf {
    loveletter()
        .args(["font", "new"])
        .arg(dir)
        .args(["--family", "Han", "--template", "latin-basic"])
        .assert()
        .success();
    let ds = dir.join("Han.designspace");
    for c in radicals {
        let name = format!("uni{:04X}", u32::from(*c));
        let unicode = format!("U+{:04X}", u32::from(*c));
        ok(
            &ds,
            &[
                "glyph",
                "new",
                &name,
                "--unicode",
                &unicode,
                "--advance",
                "1000",
            ],
        );
        ok(
            &ds,
            &["glyph", "set-skeleton", &name, "--strokes", RADICAL_STROKES],
        );
    }
    ds
}

/// From just 口 and 木, the shipped structures build exactly these twelve
/// characters: a part such as 品 or 林 first, then the characters that use
/// it (喿 噪 森 槑 …).
fn the_twelve() -> BTreeSet<String> {
    [
        "吅", "呆", "品", "啉", "喿", "噪", "杏", "林", "森", "榀", "槑", "橾",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

fn composed_set(rows: &[Value]) -> BTreeSet<String> {
    rows.iter()
        .filter(|row| row["status"] == "composed")
        .map(|row| row["char"].as_str().unwrap().to_owned())
        .collect()
}

fn row<'a>(rows: &'a [Value], ch: &str) -> &'a Value {
    rows.iter().find(|row| row["char"] == ch).unwrap()
}

/// `--han` with no value composes every missing character that the structures
/// can build, in the order of parts before users. A second run composes nothing.
#[test]
fn bare_han_composes_every_missing_character() {
    let dir = tempfile::tempdir().unwrap();
    let ds = radicals_font(dir.path(), &['口', '木']);

    // No value: the whole shipped table, not a hand-made ids file.
    let r = ok(&ds, &["font", "compose", "--han"]);
    assert!(r["source"].as_str().unwrap().contains("MIT License"), "{r}");
    assert!(
        r["asked"].as_u64().unwrap() > 10_000,
        "the whole shipped table, not a count: {r}"
    );

    let rows = r["characters"].as_array().unwrap();
    assert_eq!(composed_set(rows), the_twelve(), "{r}");
    assert_eq!(r["composed"], 12, "{r}");
    assert_eq!(r["added"], 12, "{r}");

    // Parts before users: 林 (⿰木木) is laid out before 森 (⿱木林), 品
    // before 喿 (⿱品木), wherever the table lists them.
    let pos = |ch: &str| rows.iter().position(|row| row["char"] == ch).unwrap();
    assert!(pos("林") < pos("森"), "林 before 森: {r}");
    assert!(pos("品") < pos("喿"), "品 before 喿: {r}");

    // For a character that the radicals cannot build (明 needs 日月), the reply
    // names its first missing part, and the run adds nothing for it.
    assert_eq!(row(rows, "明")["status"], "missing_parts", "{r}");
    assert_eq!(row(rows, "明")["missing"][0]["char"], "日", "{r}");
    assert!(
        !run(&ds, &["glyph", "show", "uni660E"]).0,
        "明 was not added"
    );

    // A second bare run changes nothing: the characters already present are
    // not re-composed.
    let again = ok(&ds, &["font", "compose", "--han"]);
    assert_eq!(again["composed"], 0, "{again}");
    assert_eq!(again["unchanged"], 12, "{again}");
    assert_eq!(again["added"], 0, "{again}");
    let again_rows = again["characters"].as_array().unwrap();
    assert_eq!(row(again_rows, "林")["status"], "unchanged", "{again}");
}

/// A character already in the font (composed beforehand) stays as it is. The
/// bare run composes the rest and reports that character as unchanged.
#[test]
fn a_character_already_present_is_not_recomposed() {
    let dir = tempfile::tempdir().unwrap();
    let ds = radicals_font(dir.path(), &['口', '木']);

    // 林 is already present, composed from the same structure.
    let lin = ok(&ds, &["glyph", "compose", "uni6797", "--ids", "⿰木木"]);
    assert_eq!(lin["status"], "composed", "{lin}");

    let r = ok(&ds, &["font", "compose", "--han"]);
    let rows = r["characters"].as_array().unwrap();
    assert_eq!(row(rows, "林")["status"], "unchanged", "{r}");
    assert_eq!(r["composed"], 11, "{r}");
    assert_eq!(r["unchanged"], 1, "{r}");
    assert_eq!(r["added"], 11, "{r}");

    let mut expected = the_twelve();
    expected.remove("林");
    assert_eq!(composed_set(rows), expected, "{r}");
}
