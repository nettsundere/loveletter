//! CLI blackbox test: a glyph whose name PostScript refuses (`a-cy`) keeps
//! its name in the source and is built under its code point's name
//! (`uni0430`), so the built family passes the release gate's glyph-name
//! check and `font build --check` still finds every glyph. The test sits
//! below the UI layer because the built file's names are not in the
//! accessibility tree.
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

#[test]
fn a_hyphenated_glyph_name_is_built_under_its_code_point_and_the_gate_passes() {
    let (dir, ds) = crate::fixtures::font(
        &["--family", "Demo", "--template", "cyrillic-basic"],
        &[&["glyph", "derive", "--all"]],
    );
    // The source keeps its names.
    let shown = ok(&ds, &["glyph", "show", "a-cy"]);
    assert_eq!(shown["glyph"]["name"], "a-cy");
    // The UFO carries the map that the compiler reads.
    let lib =
        std::fs::read_to_string(dir.path().join("Demo-Regular.ufo").join("lib.plist")).unwrap();
    assert!(lib.contains("public.postscriptNames"), "{lib}");
    assert!(
        lib.contains("<key>a-cy</key>") && lib.contains("<string>uni0430</string>"),
        "{lib}"
    );

    // The build finds every glyph through the map, and the gate names no
    // glyph name.
    let out = dir.path().join("Demo.ttf");
    // `--check` refuses a build that misses a glyph, so a reply is the check.
    let built = ok(
        &ds,
        &["font", "build", "--out", out.to_str().unwrap(), "--check"],
    );
    // Every glyph of the font and the `.notdef` that the build adds. The
    // number is read from the font: written here as a figure, it failed
    // each time that the template gained a letter.
    let in_the_font = ok(&ds, &["font", "info"])["counts"]["total"]
        .as_u64()
        .unwrap();
    assert_eq!(built["glyph_count"], in_the_font + 1, "{built}");
    let gate = ok(&ds, &["font", "release-check"]);
    let names_bad: Vec<&Value> = gate["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["code"] == "glyph_name_bad")
        .collect();
    assert!(names_bad.is_empty(), "{gate}");
    // The built file names the glyph by its code point.
    let bytes = std::fs::read(&out).unwrap();
    let text = String::from_utf8_lossy(&bytes);
    assert!(
        text.contains("uni0430"),
        "the post table names a-cy as uni0430"
    );
    assert!(
        !text.contains("a-cy"),
        "no hyphenated name reaches the built font"
    );
}
