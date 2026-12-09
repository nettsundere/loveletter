//! CLI blackbox tests: a style that did not change is compiled once. `font
//! build` keeps the compiled font in the font's `.loveletter/built/` with a
//! stamp of the style's files, and the next command that compiles the style
//! reads it. A change to the font, or `LOVELETTER_NO_BUILD_CACHE`, compiles
//! again.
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

fn ok_with(font: &Path, args: &[&str], env: &[(&str, &str)]) -> Value {
    let out = loveletter()
        .arg("--font")
        .arg(font)
        .args(args)
        .envs(env.iter().copied())
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
    assert!(v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

fn ok(font: &Path, args: &[&str]) -> Value {
    ok_with(font, args, &[])
}

#[test]
fn an_unchanged_style_is_compiled_once_and_a_change_compiles_it_again() {
    let dir = tempfile::tempdir().unwrap();
    let font = crate::fixtures::font_into(dir.path(), &["--family", "Demo"], &[]);
    ok(&font, &["glyph", "derive", "--all"]);
    let out = |name: &str| dir.path().join(name).display().to_string();

    // The first build compiles. Deriving wrote the style's files a moment
    // ago, so nothing was kept for them yet.
    let first = ok(&font, &["font", "build", "--out", &out("a.ttf")]);
    assert_eq!(first["reused_build"], false, "{first}");
    let kept = dir.path().join(".loveletter").join("built");
    assert!(
        kept.join("Demo-Regular.ufo.ttf").is_file(),
        "no compile kept in {}",
        kept.display()
    );

    // The second build reads the kept compile, and writes the same file.
    let second = ok(&font, &["font", "build", "--out", &out("b.ttf")]);
    assert_eq!(second["reused_build"], true, "{second}");
    assert_eq!(
        std::fs::read(out("a.ttf")).unwrap(),
        std::fs::read(out("b.ttf")).unwrap(),
        "a build from the kept compile differs from the one that compiled"
    );
    // With the keeping turned off, the build compiles. Its font is as long
    // as the first one; the bytes can differ, because a compiled font
    // carries the second in which it was compiled.
    let afresh = ok_with(
        &font,
        &["font", "build", "--out", &out("c.ttf")],
        &[("LOVELETTER_NO_BUILD_CACHE", "1")],
    );
    assert_eq!(afresh["reused_build"], false, "{afresh}");
    assert_eq!(afresh["bytes"], first["bytes"], "{afresh}");

    // A change to a glyph moves the style's files: the next build compiles,
    // and its font holds the change.
    ok(&font, &["glyph", "set-advance", "A", "--advance", "900"]);
    let changed = ok(&font, &["font", "build", "--out", &out("d.ttf")]);
    assert_eq!(changed["reused_build"], false, "{changed}");
    assert_ne!(
        std::fs::read(out("a.ttf")).unwrap(),
        std::fs::read(out("d.ttf")).unwrap(),
        "the build after a change is the kept one"
    );
    // Undo puts the glyph back, and the build compiles once more: the
    // files were written again, whatever they hold.
    let latest = ok(&font, &["history"])["entries"][0]["id"]
        .as_u64()
        .unwrap();
    ok(&font, &["undo", "--id", &latest.to_string()]);
    let undone = ok(&font, &["font", "build", "--out", &out("e.ttf")]);
    assert_eq!(undone["reused_build"], false, "{undone}");
}
