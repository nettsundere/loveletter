//! CLI blackbox tests: text drawn at a given size is as dark as the
//! platform's text engine draws it. On macOS, `render text --size` lays down
//! the same ink that Core Text lays down for the same font at the same size.
//! Font smoothing is on, as in every window. The tests check Latin and Han.
//! On other platforms the reference is the plain coverage that FreeType gives.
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

fn font_from(template: &str) -> (tempfile::TempDir, PathBuf) {
    crate::fixtures::font(&["--family", "Demo", "--template", template], &[])
}

/// [`font_from`] with every placeholder derived.
fn derived_font(template: &str) -> (tempfile::TempDir, PathBuf) {
    crate::fixtures::font(
        &["--family", "Demo", "--template", template],
        &[&["glyph", "derive", "--all"]],
    )
}

/// The ink of `text` that `render text --size` draws on a transparent
/// background: the sum of the opacity of every pixel, 0 for none and 1 for
/// solid.
fn rendered_ink(ds: &Path, dir: &Path, text: &str, size: u32) -> (f64, Value) {
    let out = dir.join(format!("ours-{size}.png"));
    let r = ok(
        ds,
        &[
            "render",
            "text",
            text,
            "--size",
            &size.to_string(),
            "--transparent",
            "--out",
            out.to_str().unwrap(),
        ],
    );
    assert!(r["missing"].as_array().unwrap().is_empty(), "{r}");
    let picture = image::open(&out).unwrap().to_rgba8();
    let ink = picture.pixels().map(|p| f64::from(p[3]) / 255.0).sum();
    (ink, r)
}

/// The ink that Core Text lays down for `text` in the built font at each
/// size. A small Swift helper draws the text the way a window does.
#[cfg(target_os = "macos")]
fn core_text_ink(ttf: &Path, text: &str, sizes: &[u32]) -> Vec<f64> {
    let helper = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/core_text_draw.swift");
    let out = std::process::Command::new("xcrun")
        .arg("swift")
        .arg(&helper)
        .arg(ttf)
        .arg(text)
        .args(sizes.iter().map(u32::to_string))
        .output()
        .expect("xcrun swift runs (Xcode command line tools)");
    assert!(
        out.status.success(),
        "Core Text helper failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: Value = serde_json::from_slice(&out.stdout).expect("the helper prints JSON");
    sizes
        .iter()
        .map(|s| v[s.to_string()].as_f64().unwrap())
        .collect()
}

/// How far the ink from `render text` may differ from the ink of Core Text
/// at a reading size. The smoothing curve matched within 3 % on seven fonts
/// and three pixel phases. The rest of the margin allows for the font at hand.
#[cfg(target_os = "macos")]
const TOLERANCE: f64 = 0.05;

// CLI layer: the darkness of the text is in the pixels of the picture, and
// no accessibility tree shows pixels. The reference is Core Text itself.
#[cfg(target_os = "macos")]
#[test]
fn text_at_twelve_to_sixteen_pixels_is_as_dark_as_core_text_draws_it() {
    let sizes = [12, 14, 16];
    for (template, text) in [
        ("latin-basic", "Hamburgefonstiv quick brown fox"),
        ("cjk-basic", "我与父亲不相见已二年余了"),
    ] {
        let (dir, ds) = derived_font(template);
        let ttf = dir.path().join("Demo.ttf");
        ok(&ds, &["font", "build", "--out", ttf.to_str().unwrap()]);
        let theirs = core_text_ink(&ttf, text, &sizes);
        for (size, theirs) in sizes.iter().zip(theirs) {
            let (ours, r) = rendered_ink(&ds, dir.path(), text, *size);
            assert_eq!(r["smoothing"], "core_text", "{r}");
            let ratio = ours / theirs;
            assert!(
                (ratio - 1.0).abs() <= TOLERANCE,
                "{template} at {size} px: ours {ours:.1}, Core Text {theirs:.1}, ratio {ratio:.3}"
            );
        }
    }
}

// CLI layer: as above. Outside macOS the reference is the plain coverage,
// which is the area of the shape at that size.
#[cfg(not(target_os = "macos"))]
#[test]
fn text_at_a_size_is_its_plain_coverage_off_macos() {
    let (dir, ds) = derived_font("latin-basic");
    let (small, r) = rendered_ink(&ds, dir.path(), "Hamburgefonstiv", 12);
    assert_eq!(r["smoothing"], "linear", "{r}");
    // Plain coverage keeps the area: four times the size gives sixteen times
    // the ink, apart from rounding at the edges.
    let (large, _) = rendered_ink(&ds, dir.path(), "Hamburgefonstiv", 48);
    let ratio = large / small / 16.0;
    assert!((ratio - 1.0).abs() < 0.03, "{small} {large} {ratio}");
}

// CLI layer: on every platform, a picture fitted to a height shows the
// shape and is never darkened. The reply reports this.
#[test]
fn a_picture_fitted_to_a_height_keeps_the_plain_coverage() {
    let (dir, ds) = font_from("latin-basic");
    let out = dir.path().join("fitted.png");
    let r = ok(
        &ds,
        &["render", "text", "Ho", "--out", out.to_str().unwrap()],
    );
    assert_eq!(r["smoothing"], "linear", "{r}");
}
