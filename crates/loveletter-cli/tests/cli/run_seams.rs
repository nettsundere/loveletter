//! CLI blackbox test: the pieces of a run of `=` or `-` lie edge to edge.
//! Each piece ends square a couple of units past its cell where it joins the
//! next. A renderer paints each glyph by itself, so a stretch that two pieces
//! share is painted twice and stands out heavier: with pieces that reached a
//! pen width past the cell, `====` looked like a row of beads. And `==` is
//! two unbroken bars, one ligature, not two equals signs.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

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

fn code_font(dir: &Path) -> std::path::PathBuf {
    let out = loveletter()
        .args(["font", "new"])
        .arg(dir)
        .args(["--family", "Code", "--monospace", "600"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let font = dir.join("Code.designspace");
    ok(&font, &["glyph", "derive", "--all"]);
    ok(&font, &["font", "add-code-ligatures"]);
    font
}

#[test]
fn the_pieces_of_a_run_share_a_sliver_and_no_more() {
    let dir = tempfile::tempdir().unwrap();
    let font = code_font(dir.path());
    let ink = |glyph: &str| -> (f64, f64) {
        let bbox = ok(&font, &["glyph", "measure", glyph])["bbox"].clone();
        (bbox[0].as_f64().unwrap(), bbox[2].as_f64().unwrap())
    };
    // A piece may reach this far past its cell where it joins another.
    let most = 4.0;
    for run in ["equal", "hyphen"] {
        let (left, right) = ink(&format!("{run}.run_middle"));
        assert!(left >= -most && left < 0.0, "{run} middle starts at {left}");
        assert!(
            right > 600.0 && right <= 600.0 + most,
            "{run} middle ends at {right}"
        );
        let (_, right) = ink(&format!("{run}.run_start"));
        assert!(
            right > 600.0 && right <= 600.0 + most,
            "{run} start ends at {right}"
        );
        let (left, _) = ink(&format!("{run}.run_end"));
        assert!(left >= -most && left < 0.0, "{run} end starts at {left}");
    }
    for cap in ["less.equal_run", "less.hyphen_run"] {
        let (_, right) = ink(cap);
        assert!(
            right > 600.0 && right <= 600.0 + most,
            "{cap} ends at {right}"
        );
    }
    for cap in ["greater.equal_run", "greater.hyphen_run"] {
        let (left, _) = ink(cap);
        assert!(left >= -most && left < 0.0, "{cap} starts at {left}");
    }
}

#[test]
fn two_equals_are_two_unbroken_bars() {
    let dir = tempfile::tempdir().unwrap();
    let font = code_font(dir.path());
    let shown = ok(&font, &["glyph", "show", "equal_equal.code"]);
    let strokes = shown["glyph"]["strokes"].as_array().unwrap();
    assert_eq!(strokes.len(), 2, "{strokes:?}");
    // Each bar spans both cells.
    let bbox = ok(&font, &["glyph", "measure", "equal_equal.code"])["bbox"].clone();
    assert!(
        bbox[0].as_f64().unwrap() < 150.0 && bbox[2].as_f64().unwrap() > 1050.0,
        "{bbox}"
    );
    assert_eq!(shown["glyph"]["outline"].as_array().unwrap().len(), 2);
}
