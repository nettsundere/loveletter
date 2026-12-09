//! CLI blackbox test: `font release-check` reads a built family as a
//! foundry's gate would. A fresh template font states no licence and no
//! version, and the check says so with the fix; once `font release
//! --license ofl` has stated them, the family passes, its Bold with the
//! bold bits. The test sits below the UI layer because the apps have no
//! release gate; the CLI is the surface.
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

fn codes(reply: &Value) -> Vec<(String, String)> {
    reply["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| {
            (
                f["style"].as_str().unwrap().to_owned(),
                f["code"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

#[test]
fn a_fresh_family_fails_the_gate_on_its_licence_and_version_and_passes_once_released() {
    let (dir, ds) = crate::fixtures::font(
        &["--family", "Demo", "--template", "latin-basic"],
        &[&["glyph", "derive", "--all"]],
    );
    ok(&ds, &["font", "add-style", "Bold"]);
    let cursor = ok(&ds, &["history"])["cursor"].clone();

    let before = ok(&ds, &["font", "release-check"]);
    assert_eq!(before["styles"], serde_json::json!(["Regular", "Bold"]));
    let found = codes(&before);
    for style in ["Regular", "Bold"] {
        for code in [
            "no_copyright",
            "no_license",
            "no_license_url",
            "version_unset",
        ] {
            assert!(
                found.contains(&(style.to_owned(), code.to_owned())),
                "{style} {code}: {before}"
            );
        }
    }
    // Every finding carries a command, and the counts sum the codes.
    for f in before["findings"].as_array().unwrap() {
        assert!(
            f["fix"].as_str().is_some_and(|fix| fix.contains("font ")),
            "{f}"
        );
    }
    assert_eq!(before["counts"]["no_license"], 2, "{before}");
    assert!(
        before["next_step"]
            .as_str()
            .is_some_and(|s| s.contains("--license ofl")),
        "{before}"
    );
    // Nothing of the gate's touches the font.
    assert_eq!(ok(&ds, &["history"])["cursor"], cursor, "{before}");

    // The release states the licence, the copyright and the version in
    // every style, and the family passes: the Bold with its bold bits, both
    // styles at one line height, every mark a mark.
    let out = dir.path().join("release");
    ok(
        &ds,
        &[
            "font",
            "release",
            "--out",
            out.to_str().unwrap(),
            "--license",
            "ofl",
        ],
    );
    let after = ok(&ds, &["font", "release-check"]);
    assert_eq!(after["findings"], serde_json::json!([]), "{after}");
    assert!(
        after["next_step"]
            .as_str()
            .is_some_and(|s| s.contains("passes")),
        "{after}"
    );
}

/// Every `.ttf` file below `dir`.
fn built_fonts(dir: &Path) -> Vec<std::path::PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(built_fonts(&path));
        } else if path.extension().is_some_and(|e| e == "ttf") {
            found.push(path);
        }
    }
    found
}

/// A line of text is as tall on Windows as on the Mac. The Windows clip box
/// reaches the tallest glyph (a stacked Vietnamese capital), so it is
/// taller than the line. Each built style tells Windows to take the line
/// from the typographic values, which give the line that `hhea` gives the
/// Mac. A line was 31% taller on Windows before.
#[test]
fn a_built_font_gives_windows_the_line_that_the_mac_sets() {
    use read_fonts::tables::os2::SelectionFlags;
    use read_fonts::{FontRef, TableProvider};
    let (dir, ds) = crate::fixtures::font(
        &["--family", "Demo", "--template", "latin-basic"],
        &[&["glyph", "derive", "--all"]],
    );
    ok(&ds, &["font", "add-style", "Bold"]);
    let out = dir.path().join("release");
    ok(
        &ds,
        &[
            "font",
            "release",
            "--out",
            out.to_str().unwrap(),
            "--license",
            "ofl",
        ],
    );
    let fonts = built_fonts(&out);
    assert!(!fonts.is_empty(), "no font in {out:?}");
    for path in fonts {
        let bytes = std::fs::read(&path).unwrap();
        let font = FontRef::new(&bytes).unwrap();
        let os2 = font.os2().unwrap();
        let hhea = font.hhea().unwrap();
        assert!(
            os2.fs_selection()
                .contains(SelectionFlags::USE_TYPO_METRICS),
            "{path:?}"
        );
        let typo = i32::from(os2.s_typo_ascender()) - i32::from(os2.s_typo_descender())
            + i32::from(os2.s_typo_line_gap());
        let mac = i32::from(hhea.ascender().to_i16()) - i32::from(hhea.descender().to_i16())
            + i32::from(hhea.line_gap().to_i16());
        assert_eq!(typo, mac, "{path:?}");
        // The clip box still covers the ink, which goes above the line.
        let clip = i32::from(os2.us_win_ascent()) + i32::from(os2.us_win_descent());
        assert!(clip > typo, "{path:?}: clip box {clip}, line {typo}");
    }
    // The gate that reads the built family has nothing to say of its lines.
    let after = ok(&ds, &["font", "release-check"]);
    assert_eq!(after["findings"], serde_json::json!([]), "{after}");
}
