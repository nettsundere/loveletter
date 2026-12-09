//! CLI e2e: in a monospace font, `glyph set-sidebearings` moves a glyph
//! within its cell. The command accepts sides that keep the advance equal to
//! the cell. It refuses any other sides in plain words, and the refusal names
//! the right side that goes with the requested left one. The apps'
//! sidebearing fields run the same op, so the blackbox UI layer would only
//! repeat the numbers.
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

fn run(font: &Path, args: &[&str]) -> Value {
    let out = loveletter()
        .arg("--font")
        .arg(font)
        .args(args)
        .output()
        .unwrap();
    serde_json::from_slice(&out.stdout).unwrap()
}

fn ok(font: &Path, args: &[&str]) -> Value {
    let v = run(font, args);
    assert_eq!(v["ok"], true, "{args:?}: {v}");
    v["result"].clone()
}

fn monospace_font() -> (tempfile::TempDir, PathBuf) {
    crate::fixtures::font(
        &[
            "--family",
            "Demo",
            "--template",
            "latin-basic",
            "--monospace",
            "600",
        ],
        &[&["glyph", "derive", "o"]],
    )
}

fn sides(ds: &Path) -> (f64, f64, f64) {
    let m = ok(ds, &["glyph", "measure", "o"]);
    (
        m["left_sidebearing"].as_f64().unwrap(),
        m["right_sidebearing"].as_f64().unwrap(),
        m["advance"].as_f64().unwrap(),
    )
}

#[test]
fn a_monospace_glyph_moves_within_its_cell_and_no_further() {
    let (_dir, ds) = monospace_font();
    let (left, right, advance) = sides(&ds);
    assert_eq!(advance, 600.0);

    // Recentred 30 units to the right: the advance stays equal to the cell.
    let (l, r) = (format!("{}", left + 30.0), format!("{}", right - 30.0));
    ok(
        &ds,
        &[
            "glyph",
            "set-sidebearings",
            "o",
            "--left",
            &l,
            "--right",
            &r,
        ],
    );
    let (moved_left, moved_right, moved_advance) = sides(&ds);
    assert!((moved_left - (left + 30.0)).abs() < 0.5, "{moved_left}");
    assert!((moved_right - (right - 30.0)).abs() < 0.5, "{moved_right}");
    assert_eq!(moved_advance, 600.0);

    // Two sides that would widen the cell: the command refuses them, names
    // the side that goes with the left one, and changes nothing. (One side
    // alone names the other, see `one_side_in_a_cell`.)
    let wider = format!("{}", moved_left + 10.0);
    let same = format!("{moved_right}");
    let v = run(
        &ds,
        &[
            "glyph",
            "set-sidebearings",
            "o",
            "--left",
            &wider,
            "--right",
            &same,
        ],
    );
    assert_eq!(v["ok"], false, "{v}");
    assert_eq!(
        v["error"]["message"],
        "the font is monospace: every glyph advances 600"
    );
    let hint = v["error"]["hint"].as_str().unwrap();
    let goes_with = format!("left {wider} goes with right {}", moved_right - 10.0);
    assert!(hint.contains(&goes_with), "{hint}");
    assert!(hint.contains("font set-monospace --off"), "{hint}");
    assert_eq!(sides(&ds), (moved_left, moved_right, moved_advance));
}
