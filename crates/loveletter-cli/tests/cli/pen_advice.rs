//! CLI blackbox tests: `font pen advice` works out the pen from the font's
//! own loops and joins. A broad nib turned along the joins of a cursive hand
//! draws them as hairlines. The advice reports this in numbers, and ranks
//! pens that it tried on a copy. The first of them, applied with the command
//! that the advice gives, leaves the font with the number of problems that
//! the advice predicted, and fewer than before.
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
    assert!(v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

/// The latin-cursive hand, with every letter accepted, drawn with a broad
/// nib whose thick axis lies along the low joins (50°).
fn broad_nib_cursive(dir: &Path) -> PathBuf {
    crate::fixtures::font_into(
        dir,
        &["--family", "Lords", "--template", "latin-cursive"],
        &[
            &["glyph", "derive", "--all"],
            &[
                "font",
                "set-style",
                "--pen",
                r#"{"shape":"ellipse","width":110,"contrast":0.85,"angle_deg":50}"#,
            ],
        ],
    )
}

fn count(advice: &Value, code: &str) -> u64 {
    advice["found"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["code"] == code)
        .map_or(0, |p| p["count"].as_u64().unwrap())
}

#[test]
fn a_broad_nib_along_the_joins_is_told_and_the_advice_measures_what_it_promises() {
    let dir = tempfile::tempdir().unwrap();
    let ds = broad_nib_cursive(dir.path());
    let entries = ok(&ds, &["history"])["entries"].as_array().unwrap().len();

    let advice = ok(&ds, &["font", "pen", "advice"]);
    // Asking for advice changes nothing.
    assert_eq!(
        ok(&ds, &["history"])["entries"].as_array().unwrap().len(),
        entries
    );
    let problems = advice["problems"].as_u64().unwrap();
    let hairline_joins = count(&advice, "hairline_joins");
    assert!(hairline_joins >= 10, "edge-on joins are found: {advice}");
    let said = advice["found"].to_string();
    assert!(said.contains("edge-on"), "{said}");
    assert!(advice["reading"]["joins"].as_u64().unwrap() > hairline_joins);

    let candidates = advice["candidates"].as_array().unwrap();
    assert!(!candidates.is_empty(), "{advice}");
    let best = &candidates[0];
    // The pens are ranked with the fewest problems first, and every one is
    // better than the current pen.
    for pair in candidates.windows(2) {
        assert!(pair[0]["problems"].as_u64() <= pair[1]["problems"].as_u64());
    }
    assert!(
        candidates
            .iter()
            .all(|c| c["problems"].as_u64().unwrap() < problems)
    );
    let command = best["command"].as_str().unwrap();
    assert!(command.starts_with("font set-style --pen '"), "{command}");

    // After the pen is applied with the given command, the font measures
    // the same as the copy did.
    ok(
        &ds,
        &["font", "set-style", "--pen", &best["pen"].to_string()],
    );
    let after = ok(&ds, &["font", "pen", "advice"]);
    assert_eq!(after["problems"], best["problems"], "{after}");
    assert!(after["problems"].as_u64().unwrap() < problems);
    let loops_and_joins = |a: &Value| count(a, "closed_loops") + count(a, "hairline_joins");
    assert!(
        loops_and_joins(&after) < loops_and_joins(&advice),
        "closed loops and hairline joins together go down: {} -> {}",
        loops_and_joins(&advice),
        loops_and_joins(&after)
    );
    assert_eq!(ok(&ds, &["font", "info"])["style"]["pen"], best["pen"]);

    // The advice keeps its readings beside the font's history. After one
    // edit, the next advice draws only the glyphs that the edit moved, and
    // advises what an advice that draws everything advises.
    ok(&ds, &["glyph", "set-sidebearings", "b", "--left", "30"]);
    let copy = dir.path().join("copy");
    copy_dir(dir.path(), &copy).unwrap();
    std::fs::remove_file(copy.join(".loveletter").join("pen-readings.json"))
        .expect("the advice kept its readings beside the history");
    let (kept, kept_drawn) = timed_advice(&ds);
    let (whole, whole_drawn) = timed_advice(&copy.join("Lords.designspace"));
    assert_eq!(
        kept, whole,
        "the kept readings are the readings drawn again"
    );
    assert!(
        kept_drawn * 10 < whole_drawn,
        "{kept_drawn} outlines drawn after one edit, {whole_drawn} for the whole font"
    );
}

/// Copy every file under `from` (but `copy` itself) to the same path under `to`.
fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        if entry.path() == to {
            continue;
        }
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

/// The advice, and how many outlines it drew (from its timing lines).
fn timed_advice(font: &Path) -> (Value, u64) {
    // CLI layer: how many outlines a command draws shows only in its timing
    // lines on stderr, which the apps do not show.
    let out = loveletter()
        .env("LOVELETTER_TIMING", "1")
        .arg("--font")
        .arg(font)
        .args(["font", "pen", "advice"])
        .output()
        .unwrap();
    let advice: Value = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
    assert_eq!(advice["ok"], true, "{advice}");
    let drawn = String::from_utf8_lossy(&out.stderr)
        .lines()
        .find(|l| l.contains("outlines drawn"))
        .and_then(|l| l.rsplit(" over ").next())
        .and_then(|l| l.split(' ').next())
        .and_then(|n| n.parse().ok())
        .unwrap_or(0);
    (advice["result"].clone(), drawn)
}

#[test]
fn pen_advice_needs_letters_and_says_so() {
    let dir = tempfile::tempdir().unwrap();
    loveletter()
        .args(["font", "new"])
        .arg(dir.path())
        .args(["--family", "Empty", "--template", "none"])
        .assert()
        .success();
    let v = run(
        &dir.path().join("Empty.designspace"),
        &["font", "pen", "advice"],
    );
    assert_eq!(v["ok"], false, "{v}");
    assert!(
        v["error"]["hint"]
            .as_str()
            .unwrap()
            .contains("glyph derive"),
        "{v}"
    );
}
