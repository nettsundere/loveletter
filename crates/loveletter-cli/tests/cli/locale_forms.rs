//! CLI blackbox tests: regional forms of one code point.
//!
//! A Han glyph is drawn again the Japanese way, and `glyph set-locale-form`
//! makes the copy the Japanese form of it. Text tagged `ja` takes the form in
//! the built font (`shape`, and Core Text on macOS), in `layout` and in
//! `render text`. Untagged text and every other locale keep the base.
//! `font locales` counts the form, and `glyph show` reports which glyph is
//! the form of which. Undo takes it back, and the refusals say what to do
//! instead.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use assert_cmd::Command;
use read_fonts::{FontRef, TableProvider};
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

fn fails(font: &Path, args: &[&str]) -> Value {
    let (success, v) = run(font, args);
    assert!(!success && v["ok"] == false, "{args:?}: {v}");
    v["error"].clone()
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

/// 骨 as a Simplified Chinese design draws it: the inner 折 of the top box
/// turns to the right.
const BONE: &str = r#"[{"id":"shu1","role":"shu","skeleton":"M 290 810 L 290 560"},{"id":"hengzhe1","role":"zhe","skeleton":"M 290 810 L 710 810 L 710 560"},{"id":"inner","role":"zhe","skeleton":"M 500 810 L 500 690 L 710 690"},{"id":"mi","role":"zhe","skeleton":"M 180 560 L 820 560 L 820 440"},{"id":"shu2","role":"shu","skeleton":"M 180 560 L 180 440"},{"id":"pie","role":"pie","skeleton":"M 320 440 L 230 -40"},{"id":"hengzhegou","role":"gou","skeleton":"M 320 440 L 680 440 L 680 -40 L 600 20"},{"id":"heng1","role":"heng","skeleton":"M 330 300 L 670 300"},{"id":"heng2","role":"heng","skeleton":"M 330 160 L 670 160"}]"#;
/// The same character the Japanese way: the inner 折 turns to the left.
const BONE_JA: &str = r#"[{"id":"shu1","role":"shu","skeleton":"M 290 810 L 290 560"},{"id":"hengzhe1","role":"zhe","skeleton":"M 290 810 L 710 810 L 710 560"},{"id":"inner","role":"zhe","skeleton":"M 500 810 L 500 690 L 290 690"},{"id":"mi","role":"zhe","skeleton":"M 180 560 L 820 560 L 820 440"},{"id":"shu2","role":"shu","skeleton":"M 180 560 L 180 440"},{"id":"pie","role":"pie","skeleton":"M 320 440 L 230 -40"},{"id":"hengzhegou","role":"gou","skeleton":"M 320 440 L 680 440 L 680 -40 L 600 20"},{"id":"heng1","role":"heng","skeleton":"M 330 300 L 670 300"},{"id":"heng2","role":"heng","skeleton":"M 330 160 L 670 160"}]"#;

/// A font on the Han em with 骨 drawn, and a copy of it drawn the Japanese way
/// that is not yet a form of anything. It starts from kana-basic, because
/// cjk-basic brings Japanese forms of its own, and this font starts with none.
fn han_font_with_bone(dir: &Path) -> PathBuf {
    loveletter()
        .args(["font", "new"])
        .arg(dir)
        .args(["--family", "Han", "--template", "kana-basic"])
        .assert()
        .success();
    let font = dir.join("Han.designspace");
    ok(
        &font,
        &[
            "glyph",
            "new",
            "uni9AA8",
            "--unicode",
            "U+9AA8",
            "--advance",
            "1000",
        ],
    );
    ok(
        &font,
        &["glyph", "set-skeleton", "uni9AA8", "--strokes", BONE],
    );
    let copied = ok(
        &font,
        &[
            "glyph",
            "copy",
            "uni9AA8",
            "--from",
            font.to_str().unwrap(),
            "--as",
            "uni9AA8.ja",
        ],
    );
    assert_eq!(copied["glyph"], "uni9AA8.ja", "{copied}");
    ok(
        &font,
        &["glyph", "set-skeleton", "uni9AA8.ja", "--strokes", BONE_JA],
    );
    font
}

/// The glyphs that Core Text places for `text` in the built font, tagged with
/// `language` when given. Core Text is the engine that AppKit draws text
/// with, and it files Japanese under `kana` instead of the `hani` script of
/// the characters.
#[cfg(target_os = "macos")]
fn core_text(ttf: &Path, text: &str, language: Option<&str>) -> Vec<String> {
    let helper = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/core_text_shape.swift");
    let mut cmd = std::process::Command::new("xcrun");
    cmd.args(["swift"]).arg(&helper).arg(ttf).arg(text);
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
fn a_japanese_form_is_taken_by_text_tagged_ja_and_counted_per_locale() {
    let dir = tempfile::tempdir().unwrap();
    let font = han_font_with_bone(dir.path());

    // Before any form there is nothing to count, and the hint explains how to start.
    let none = ok(&font, &["font", "locales"]);
    assert_eq!(none["locales"], Value::Array(vec![]), "{none}");
    assert!(
        none["hint"].as_str().unwrap().contains("set-locale-form"),
        "{none}"
    );
    let known = none["known"].as_array().unwrap();
    let locale_of = |language: &str| {
        known
            .iter()
            .find(|l| l["language"] == language)
            .unwrap_or_else(|| panic!("{language} in {none}"))
            .clone()
    };
    assert_eq!(locale_of("JAN")["locale"], "ja");
    assert_eq!(locale_of("JAN")["script"], "hani");
    assert_eq!(locale_of("ZHT")["locale"], "zh-Hant");
    assert_eq!(locale_of("ZHH")["locale"], "zh-HK");
    assert_eq!(locale_of("KOR")["locale"], "ko");
    assert_eq!(locale_of("KPN")["locale"], "ko-KP");
    assert_eq!(locale_of("KPN")["script"], "hani");
    assert_eq!(locale_of("ZHS")["locale"], "zh-Hans");

    // The copy becomes the Japanese form of 骨, as an alternate under locl.
    let set = ok(
        &font,
        &[
            "glyph",
            "set-locale-form",
            "uni9AA8.ja",
            "--of",
            "uni9AA8",
            "--locale",
            "ja",
        ],
    );
    assert_eq!(set["locale_form"]["of"], "uni9AA8", "{set}");
    assert_eq!(set["locale_form"]["locale"], "ja");
    assert_eq!(set["locale_form"]["language"], "JAN");
    assert_eq!(set["locale_form"]["name"], "Japanese");
    assert_eq!(set["alternate"]["alternate"]["feature"], "locl");
    assert_eq!(set["alternate"]["alternate"]["language"], "JAN");

    // `glyph show`: the form states what it is the form of, the base lists its
    // forms, and --fields reaches both.
    let form = ok(&font, &["glyph", "show", "uni9AA8.ja"]);
    assert_eq!(form["locale_form_of"]["locale"], "ja", "{form}");
    assert_eq!(form["locale_form_of"]["of"], "uni9AA8");
    assert_eq!(form["glyph"]["alternate"]["of"], "uni9AA8");
    assert!(form.get("locale_forms").is_none(), "{form}");
    let base = ok(
        &font,
        &["glyph", "show", "uni9AA8", "--fields", "locale_forms"],
    );
    assert_eq!(base["locale_forms"][0]["glyph"], "uni9AA8.ja", "{base}");
    assert_eq!(base["locale_forms"][0]["locale"], "ja");
    assert!(base.get("locale_form_of").is_none(), "{base}");

    // `font locales` counts one base with a Japanese form.
    let locales = ok(&font, &["font", "locales"]);
    assert_eq!(locales["locales"].as_array().unwrap().len(), 1, "{locales}");
    let ja = &locales["locales"][0];
    assert_eq!(ja["locale"], "ja");
    assert_eq!(ja["language"], "JAN");
    assert_eq!(ja["bases"], 1);
    assert_eq!(ja["forms"][0]["glyph"], "uni9AA8.ja");
    assert_eq!(ja["forms"][0]["of"], "uni9AA8");
    assert_eq!(locales["hint"], Value::Null);

    // In the built font, text tagged ja takes the form, in either spelling of
    // the language. Untagged text and every other locale keep the base.
    let shaped = |language: Option<&str>| {
        let mut args = vec!["shape", "骨"];
        if let Some(language) = language {
            args.extend(["--language", language]);
        }
        names(&ok(&font, &args)["glyphs"])
    };
    assert_eq!(shaped(None), ["uni9AA8"]);
    assert_eq!(shaped(Some("ja")), ["uni9AA8.ja"]);
    assert_eq!(shaped(Some("JAN")), ["uni9AA8.ja"]);
    assert_eq!(shaped(Some("zh-Hant")), ["uni9AA8"]);
    assert_eq!(shaped(Some("ko")), ["uni9AA8"]);
    let tagged = ok(&font, &["shape", "骨", "--language", "ja"]);
    assert_eq!(tagged["language"], "JAN", "{tagged}");
    assert_eq!(tagged["locale"], "ja", "{tagged}");
    // The layout and the rendering agree with the shaper.
    let laid = ok(&font, &["layout", "骨", "--language", "ja"]);
    assert_eq!(names(&laid["glyphs"]), ["uni9AA8.ja"], "{laid}");
    assert_eq!(names(&ok(&font, &["layout", "骨"])["glyphs"]), ["uni9AA8"]);
    let png = dir.path().join("bone.png");
    let render = |language: Option<&str>| {
        let mut args = vec!["render", "text", "骨", "--out", png.to_str().unwrap()];
        if let Some(language) = language {
            args.extend(["--language", language]);
        }
        ok(&font, &args)["layout_sha"].as_str().unwrap().to_owned()
    };
    assert_eq!(render(Some("ja")), laid["layout_sha"].as_str().unwrap());
    assert_ne!(render(None), render(Some("ja")));

    // The forms are registered where every engine looks: under the script of
    // the characters (hani, HarfBuzz) and under the language's own script
    // (kana, Core Text), each with the Japanese entry.
    let ttf = dir.path().join("han.ttf");
    ok(&font, &["font", "build", "--out", ttf.to_str().unwrap()]);
    let bytes = std::fs::read(&ttf).unwrap();
    let built = FontRef::new(&bytes).unwrap();
    let gsub = built.gsub().unwrap();
    let scripts = gsub.script_list().unwrap();
    let mut registered: Vec<(String, Vec<String>)> = scripts
        .script_records()
        .iter()
        .map(|r| {
            let script = r.script(scripts.offset_data()).unwrap();
            let languages = script
                .lang_sys_records()
                .iter()
                .map(|l| l.lang_sys_tag().to_string().trim().to_owned())
                .collect();
            (r.script_tag().to_string(), languages)
        })
        .collect();
    registered.sort();
    assert_eq!(
        registered,
        [
            ("DFLT".to_owned(), vec![]),
            ("hani".to_owned(), vec!["JAN".to_owned()]),
            ("kana".to_owned(), vec!["JAN".to_owned()]),
        ],
        "{registered:?}"
    );
    #[cfg(target_os = "macos")]
    {
        assert_eq!(core_text(&ttf, "骨", None), ["uni9AA8"]);
        assert_eq!(core_text(&ttf, "骨", Some("ja")), ["uni9AA8.ja"]);
        assert_eq!(core_text(&ttf, "骨", Some("zh-Hant")), ["uni9AA8"]);
    }

    // Undo takes the form back, and redo brings it again.
    let history = ok(&font, &["history"]);
    let latest = history["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["applied"] == true)
        .unwrap()["id"]
        .to_string();
    ok(&font, &["undo", "--id", &latest]);
    let undone = ok(&font, &["glyph", "show", "uni9AA8.ja"]);
    assert_eq!(undone["glyph"]["alternate"], Value::Null, "{undone}");
    assert!(undone.get("locale_form_of").is_none(), "{undone}");
    assert_eq!(
        ok(&font, &["font", "locales"])["locales"],
        Value::Array(vec![])
    );
    assert_eq!(shaped(Some("ja")), ["uni9AA8"]);
    ok(&font, &["redo", "--id", &latest]);
    assert_eq!(shaped(Some("ja")), ["uni9AA8.ja"]);

    // --remove makes it an ordinary glyph again, in one step.
    let removed = ok(
        &font,
        &["glyph", "set-locale-form", "uni9AA8.ja", "--remove"],
    );
    assert_eq!(removed["locale_form"], Value::Null, "{removed}");
    assert_eq!(removed["alternate"]["alternate"], Value::Null);
    assert_eq!(shaped(Some("ja")), ["uni9AA8"]);
}

#[test]
fn a_form_is_refused_in_plain_words_when_it_cannot_be_one() {
    let dir = tempfile::tempdir().unwrap();
    let font = han_font_with_bone(dir.path());

    // An unknown locale is refused, and the reply gives the whole list, in both spellings.
    let unknown = fails(
        &font,
        &[
            "glyph",
            "set-locale-form",
            "uni9AA8.ja",
            "--of",
            "uni9AA8",
            "--locale",
            "jp",
        ],
    );
    assert_eq!(unknown["code"], "validation", "{unknown}");
    assert!(unknown["message"].as_str().unwrap().contains("`jp`"));
    let hint = unknown["hint"].as_str().unwrap();
    assert!(
        hint.contains("ja (JAN)") && hint.contains("zh-Hant (ZHT)"),
        "{unknown}"
    );
    assert!(
        unknown["details"]["languages"]
            .as_str()
            .unwrap()
            .starts_with("ja,zh-Hans,zh-Hant,zh-HK,ko,"),
        "{unknown}"
    );
    // `shape --language` and `layout --language` refuse the same way.
    for command in ["shape", "layout"] {
        let e = fails(&font, &[command, "骨", "--language", "jp"]);
        assert!(e["hint"].as_str().unwrap().contains("ja (JAN)"), "{e}");
    }

    // A glyph cannot be its own form.
    let itself = fails(
        &font,
        &[
            "glyph",
            "set-locale-form",
            "uni9AA8",
            "--of",
            "uni9AA8",
            "--locale",
            "ja",
        ],
    );
    assert!(
        itself["message"]
            .as_str()
            .unwrap()
            .contains("cannot be the Japanese form of itself"),
        "{itself}"
    );
    assert!(itself["hint"].as_str().unwrap().contains("--of <base>"));

    // A base that is itself a form cannot have forms. The hint names the glyph
    // that the text types.
    ok(
        &font,
        &[
            "glyph",
            "set-locale-form",
            "uni9AA8.ja",
            "--of",
            "uni9AA8",
            "--locale",
            "ja",
        ],
    );
    ok(
        &font,
        &[
            "glyph",
            "copy",
            "uni9AA8",
            "--from",
            font.to_str().unwrap(),
            "--as",
            "uni9AA8.ko",
        ],
    );
    let chained = fails(
        &font,
        &[
            "glyph",
            "set-locale-form",
            "uni9AA8.ko",
            "--of",
            "uni9AA8.ja",
            "--locale",
            "ko",
        ],
    );
    assert!(
        chained["message"]
            .as_str()
            .unwrap()
            .contains("itself the Japanese form of `uni9AA8`"),
        "{chained}"
    );
    assert!(
        chained["hint"]
            .as_str()
            .unwrap()
            .contains("glyph set-locale-form uni9AA8.ko --of uni9AA8 --locale ko"),
        "{chained}"
    );
    // When the forms are made the right way, both locales count.
    ok(
        &font,
        &[
            "glyph",
            "set-locale-form",
            "uni9AA8.ko",
            "--of",
            "uni9AA8",
            "--locale",
            "KOR",
        ],
    );
    let locales = ok(&font, &["font", "locales"]);
    let covered: Vec<&str> = locales["locales"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["locale"].as_str().unwrap())
        .collect();
    assert_eq!(covered, ["ja", "ko"], "{locales}");
    let forms = ok(
        &font,
        &["glyph", "show", "uni9AA8", "--fields", "locale_forms"],
    );
    assert_eq!(
        forms["locale_forms"].as_array().unwrap().len(),
        2,
        "{forms}"
    );

    // A glyph that the font lacks, and a --remove on a glyph that is not a form.
    let missing = fails(
        &font,
        &[
            "glyph",
            "set-locale-form",
            "uni9AA8.zht",
            "--of",
            "uni9AA8",
            "--locale",
            "zh-Hant",
        ],
    );
    assert_eq!(missing["code"], "not_found", "{missing}");
    let plain = fails(&font, &["glyph", "set-locale-form", "uni9AA8", "--remove"]);
    assert!(
        plain["message"]
            .as_str()
            .unwrap()
            .contains("not a regional form"),
        "{plain}"
    );
    assert!(plain["hint"].as_str().unwrap().contains("font locales"));
    // Without --of and --locale there is nothing to set.
    let bare = fails(&font, &["glyph", "set-locale-form", "uni9AA8.ja"]);
    assert_eq!(bare["code"], "usage", "{bare}");
}
