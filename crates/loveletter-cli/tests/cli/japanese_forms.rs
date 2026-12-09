//! CLI blackbox tests: the Japanese forms that cjk-basic carries. A fresh Han
//! font draws its characters the Simplified Chinese way. It also brings the
//! Japanese form of each character that Japan writes differently (冫 次 角 解
//! 今 念 令 器 房 直 骨 曜). The tests check these facts:
//! text tagged `ja` takes the form in the built font (`shape`, and Core Text
//! on macOS) and in `layout`; untagged text and Chinese or Korean text keep
//! the base; `font locales` counts the forms; each form is drawn its own way.
//! The tests sit below the UI layer because the accessibility tree does not
//! show which glyph a text engine picks for a tagged run.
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
    crate::fixtures::font_into(dir, &["--family", "Han", "--template", "cjk-basic"], &[])
}

/// The glyph names of a shaped or laid-out line.
fn names(glyphs: &Value) -> Vec<String> {
    glyphs
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["glyph"].as_str().unwrap().to_owned())
        .collect()
}

/// The characters that cjk-basic draws a Japanese form of, in the order of
/// the line below, and their base glyphs.
const CHARACTERS: &str = "冫次角解今念令器房直骨曜";
const BASES: [&str; 12] = [
    "uni51AB", "uni6B21", "uni89D2", "uni89E3", "uni4ECA", "uni5FF5", "uni4EE4", "uni5668",
    "uni623F", "uni76F4", "uni9AA8", "uni66DC",
];

fn shaped(ds: &Path, language: Option<&str>) -> Vec<String> {
    let mut args = vec!["shape", CHARACTERS];
    if let Some(language) = language {
        args.extend(["--language", language]);
    }
    names(&ok(ds, &args)["glyphs"])
}

fn laid(ds: &Path, language: Option<&str>) -> Vec<String> {
    let mut args = vec!["layout", CHARACTERS];
    if let Some(language) = language {
        args.extend(["--language", language]);
    }
    let line = ok(ds, &args);
    assert_eq!(line["missing"], serde_json::json!([]), "{line}");
    names(&line["glyphs"])
}

/// The glyphs that Core Text places for the line in the built font, tagged
/// with `language` when given.
#[cfg(target_os = "macos")]
fn core_text(ttf: &Path, language: Option<&str>) -> Vec<String> {
    let helper = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/core_text_shape.swift");
    let mut cmd = std::process::Command::new("xcrun");
    cmd.args(["swift"]).arg(&helper).arg(ttf).arg(CHARACTERS);
    if let Some(language) = language {
        cmd.arg(language);
    }
    let out = cmd
        .output()
        .expect("xcrun swift runs (Xcode command line tools)");
    assert!(
        out.status.success(),
        "Core Text helper failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: Value = serde_json::from_slice(&out.stdout).expect("the helper prints JSON");
    names(&v)
}

#[test]
fn japanese_text_takes_the_japanese_forms_and_chinese_keeps_the_bases() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    let forms: Vec<String> = BASES.iter().map(|b| format!("{b}.ja")).collect();

    // HarfBuzz and the layout pick the same glyphs, language by language.
    for language in [None, Some("zh-Hans"), Some("ko")] {
        assert_eq!(shaped(&ds, language), BASES, "{language:?}");
        assert_eq!(laid(&ds, language), BASES, "{language:?}");
    }
    for language in ["ja", "JAN"] {
        assert_eq!(shaped(&ds, Some(language)), forms, "{language}");
        assert_eq!(laid(&ds, Some(language)), forms, "{language}");
    }
    #[cfg(target_os = "macos")]
    {
        let ttf = dir.path().join("Han.ttf");
        ok(&ds, &["font", "build", "--out", ttf.to_str().unwrap()]);
        assert_eq!(core_text(&ttf, None), BASES);
        assert_eq!(core_text(&ttf, Some("ja")), forms);
    }

    // `font locales` counts them under Japanese, and `glyph show` names the
    // character that each is the form of.
    let locales = ok(&ds, &["font", "locales"]);
    let ja = locales["locales"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["locale"] == "ja")
        .unwrap_or_else(|| panic!("ja is covered: {locales}"));
    let listed: Vec<&str> = ja["forms"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["glyph"].as_str().unwrap())
        .collect();
    for form in &forms {
        assert!(listed.contains(&form.as_str()), "{form} in {ja}");
    }
    assert_eq!(ja["bases"], BASES.len(), "{ja}");
    let shown = ok(&ds, &["glyph", "show", "uni89D2"]);
    assert_eq!(shown["locale_forms"][0]["glyph"], "uni89D2.ja", "{shown}");

    // Each form is drawn its own way: its ink is not the base's.
    let outline = |glyph: &str| ok(&ds, &["glyph", "show", glyph])["glyph"]["outline"].clone();
    for (base, form) in BASES.iter().zip(&forms) {
        assert_ne!(outline(base), outline(form), "{form} is drawn as {base}");
    }
}

/// The Japanese 次 places the Japanese 冫 beside the same 欠, both as parts.
/// So a redrawn 欠 reaches both forms of 次, and the Japanese 冫 reaches the
/// Japanese 次.
#[test]
fn the_japanese_ci_is_built_from_the_japanese_ice_radical() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    let parts = |glyph: &str| -> Vec<String> {
        ok(&ds, &["glyph", "show", glyph])["glyph"]["components"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["base"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(parts("uni6B21"), ["uni51AB.left", "uni6B20"]);
    assert_eq!(parts("uni6B21.ja"), ["uni51AB.ja", "uni6B20"]);
}
