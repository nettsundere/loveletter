//! CLI blackbox tests: the European and Vietnamese letters.
//! - `greek-basic` adds the Greek alphabet on Latin's frame and pen. The
//!   capitals that look Latin are placed whole from the Latin letters, so
//!   redrawing `A` redraws `Α`.
//! - latin-basic carries Vietnamese. Its tone marks stack on a circumflex, a
//!   breve or a horned letter the same way in the drawn letter (`ế`), in
//!   `layout`, and in the built font (`mark` and `mkmk`, through HarfBuzz
//!   `shape` and Core Text).
//! - cyrillic-basic carries the Serbian, Macedonian and Ukrainian letters,
//!   and the Serbian `б` that text tagged `sr` or `mk` takes.
//! - `font legibility` reads Greek words in Greek and Vietnamese ones in
//!   Vietnamese.
//!
//! The tests sit below the UI layer because the accessibility tree does not
//! show the built font's positioning or how a text engine reads it.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::collections::BTreeSet;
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

fn new_font(dir: &Path, template: &str) -> PathBuf {
    crate::fixtures::font_into(dir, &["--family", "Demo", "--template", template], &[])
}

fn build(ds: &Path) -> PathBuf {
    let ttf = ds.with_file_name("Demo.ttf");
    ok(ds, &["font", "build", "--out", ttf.to_str().unwrap()]);
    ttf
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

/// Each glyph that `layout` places for `text`: its name, its origin and its ink.
fn laid(ds: &Path, text: &str) -> Vec<(String, f64, f64, Vec<f64>)> {
    ok(ds, &["layout", text])["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| {
            let bbox = g["bbox"]
                .as_array()
                .map(|b| b.iter().map(|v| v.as_f64().unwrap()).collect())
                .unwrap_or_default();
            (
                g["glyph"].as_str().unwrap().to_owned(),
                g["x"].as_f64().unwrap(),
                g["y"].as_f64().unwrap(),
                bbox,
            )
        })
        .collect()
}

/// Each glyph that HarfBuzz places for `text`: its name and where it is drawn.
fn shaped(ds: &Path, text: &str, language: Option<&str>) -> Vec<(String, f64, f64)> {
    let mut args = vec!["shape", text];
    if let Some(language) = language {
        args.extend(["--language", language]);
    }
    let mut pen = 0.0;
    ok(ds, &args)["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| {
            let at = (
                g["glyph"].as_str().unwrap().to_owned(),
                pen + g["x_offset"].as_f64().unwrap(),
                g["y_offset"].as_f64().unwrap(),
            );
            pen += g["x_advance"].as_f64().unwrap();
            at
        })
        .collect()
}

/// The glyphs that Core Text places for `text` in the built font, with where
/// it draws each, tagged with `language` when given.
#[cfg(target_os = "macos")]
fn core_text(ttf: &Path, text: &str, language: Option<&str>) -> Vec<(String, f64, f64)> {
    // Core Text names a glyph as the built file names it; the CLI speaks
    // of the source's names.
    let source_names = crate::fixtures::built_to_source(ttf);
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
    v.as_array()
        .unwrap()
        .iter()
        .map(|g| {
            (
                crate::fixtures::source_name(&source_names, g["glyph"].as_str().unwrap()),
                g["x"].as_f64().unwrap(),
                g["y"].as_f64().unwrap(),
            )
        })
        .collect()
}

/// The features that the built font's GPOS lists for the Latin script.
fn latin_positioning(ttf: &Path) -> BTreeSet<String> {
    let bytes = std::fs::read(ttf).unwrap();
    let font = FontRef::new(&bytes).unwrap();
    let gpos = font.gpos().unwrap();
    let scripts = gpos.script_list().unwrap();
    let features = gpos.feature_list().unwrap();
    let records = features.feature_records();
    let mut tags = BTreeSet::new();
    for record in scripts.script_records() {
        if record.script_tag() != "latn" {
            continue;
        }
        let script = record.script(scripts.offset_data()).unwrap();
        let Some(default) = script.default_lang_sys() else {
            continue;
        };
        for i in default.unwrap().feature_indices() {
            tags.insert(records[usize::from(i.get())].feature_tag().to_string());
        }
    }
    tags
}

/// The parts that a drawn letter places, each with where it goes.
fn parts(ds: &Path, glyph: &str) -> Vec<(String, f64, f64)> {
    ok(ds, &["glyph", "show", glyph])["glyph"]["components"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            let t = c["transform"].as_array().unwrap();
            (
                c["base"].as_str().unwrap().to_owned(),
                t[4].as_f64().unwrap(),
                t[5].as_f64().unwrap(),
            )
        })
        .collect()
}

#[test]
fn greek_capitals_follow_their_latin_parts_and_carry_their_accents() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "latin-basic");

    let listed = ok(&ds, &["template", "list"]);
    let greek = listed["templates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == "greek-basic")
        .unwrap_or_else(|| panic!("greek-basic is listed: {listed}"))
        .clone();
    assert_eq!(greek["script"], "greek", "{greek}");

    // The template leaves alone the accents that the font already has, and
    // adds every letter.
    let added = ok(&ds, &["font", "add-template", "greek-basic"]);
    let added: Vec<&str> = added["added"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n.as_str().unwrap())
        .collect();
    for name in [
        "Alpha",
        "Omega",
        "alpha",
        "omega",
        "sigmafinal",
        "alphatonos",
        "Omegatonos",
        "iotadieresistonos",
        "anoteleia",
        "questiongreek",
    ] {
        assert!(added.contains(&name), "{name} in {added:?}");
    }
    assert!(!added.contains(&"acutecomb"), "{added:?}");
    let letters: String = "ΑΒΓΔΕΖΗΘΙΚΛΜΝΞΟΠΡΣΤΥΦΧΨΩαβγδεζηθικλμνξοπρσςτυφχψω".into();
    let set = ok(&ds, &["layout", &letters]);
    assert_eq!(set["missing"], Value::Array(vec![]), "{set}");

    // Α is A placed whole: the same ink, and a redrawn A redraws it.
    let ink = |text: &str| laid(&ds, text)[0].3.clone();
    assert_eq!(parts(&ds, "Alpha")[0].0, "A");
    assert_eq!(ink("Α"), ink("A"));
    let before = ink("A");
    ok(
        &ds,
        &[
            "glyph",
            "set-skeleton",
            "A",
            "--strokes",
            r#"[{"id":"legs","role":"arm","skeleton":"M 40 0 L 300 680 L 560 0"},{"id":"bar","role":"crossbar","skeleton":"M 150 230 L 450 230"}]"#,
        ],
    );
    assert_ne!(ink("A"), before, "A was redrawn");
    assert_eq!(ink("Α"), ink("A"), "Α follows A");
    // ο is o, Ο is O.
    assert_eq!(ink("ο"), ink("o"));
    assert_eq!(ink("Ο"), ink("O"));

    // The tonos is the acute, placed over the letter. The capital's tonos
    // stands before it. The dialytika's tonos stacks over its dots.
    let alpha = ink("α");
    let alpha_tonos = ink("ά");
    assert!(alpha_tonos[3] > alpha[3] + 100.0, "{alpha_tonos:?}");
    let capital = parts(&ds, "Alphatonos");
    assert_eq!(capital[0].0, "tonos");
    assert!(
        capital[1].1 > 0.0,
        "Α moves right of the tonos: {capital:?}"
    );
    let stacked = parts(&ds, "iotadieresistonos");
    assert_eq!(stacked[1].0, "dieresiscomb");
    assert_eq!(stacked[2].0, "acutecomb");
    assert!(stacked[2].2 > stacked[1].2, "{stacked:?}");
}

#[test]
fn vietnamese_tones_stack_alike_in_the_letter_the_layout_and_the_built_font() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "latin-basic");
    let words = "Tiếng Việt người đường Ơ Ư Đ ặ ẫ ỡ ự ỷ";
    let set = ok(&ds, &["layout", words]);
    assert_eq!(set["missing"], Value::Array(vec![]), "{set}");

    // ế typed as e, circumflex and acute: the acute stacks on the
    // circumflex, with white between their ink. The drawn ế places its
    // parts exactly there.
    let typed = laid(&ds, "e\u{302}\u{301}");
    let names: Vec<&str> = typed.iter().map(|g| g.0.as_str()).collect();
    assert_eq!(names, ["e", "circumflexcomb", "acutecomb"]);
    let (circumflex, acute) = (&typed[1], &typed[2]);
    assert!(circumflex.3[1] > typed[0].3[3], "over the e: {typed:?}");
    assert!(
        acute.3[1] > circumflex.3[3],
        "over the circumflex: {typed:?}"
    );
    let drawn = parts(&ds, "ecircumflexacute");
    for (part, at) in drawn[1..].iter().zip(&typed[1..]) {
        assert_eq!(part.0, at.0);
        assert!(
            (part.1 - at.1).abs() < 0.01 && (part.2 - at.2).abs() < 0.01,
            "{drawn:?} against {typed:?}"
        );
    }
    // ệ: a dot under the e and the circumflex over it, neither touching it.
    let dotted = laid(&ds, "e\u{323}\u{302}");
    assert_eq!(dotted[1].0, "dotbelowcomb");
    assert!(dotted[1].3[3] < dotted[0].3[1], "under the e: {dotted:?}");
    assert!(dotted[2].3[1] > dotted[0].3[3], "over the e: {dotted:?}");
    let e = ink("e", &ds);
    let e_dot = ink("ệ", &ds);
    assert!(e_dot[1] < e[1] && e_dot[3] > e[3], "{e_dot:?}");

    // The horn grows out of the o's shoulder and widens the letter.
    let o = ok(&ds, &["glyph", "show", "o"])["glyph"]["advance"]
        .as_f64()
        .unwrap();
    let o_horn = ok(&ds, &["glyph", "show", "ohorn"])["glyph"]["advance"]
        .as_f64()
        .unwrap();
    assert!(o_horn > o, "ơ is wider than o: {o_horn} against {o}");
    assert!(ink("ơ", &ds)[2] > ink("o", &ds)[2]);

    // The built font: every engine treats ế as one letter. Accents typed
    // after a letter that has no drawn form land where `layout` puts them,
    // the second on the first (`mark` and `mkmk`).
    let ttf = build(&ds);
    // The build finds the places from the ink. The letters and the accents
    // keep only the anchors that they were given.
    assert_eq!(
        ok(&ds, &["glyph", "show", "q"])["glyph"]["anchors"],
        serde_json::json!([])
    );
    // The circumflex was given one: its own place on a letter. Where the
    // next accent stands on it is read off its ink.
    let circumflex = ok(&ds, &["glyph", "show", "circumflexcomb"])["glyph"]["anchors"].clone();
    let names: Vec<&str> = circumflex
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["_top"], "{circumflex}");
    let positioning = latin_positioning(&ttf);
    assert!(
        positioning.contains("mark") && positioning.contains("mkmk"),
        "{positioning:?}"
    );
    assert_eq!(names_of(&shaped(&ds, "ế", None)), ["ecircumflexacute"]);
    let text = "q\u{302}\u{301}";
    let by_layout = laid(&ds, text);
    let by_shape = shaped(&ds, text, None);
    assert_eq!(names_of(&by_shape), ["q", "circumflexcomb", "acutecomb"]);
    for (s, l) in by_shape.iter().zip(&by_layout) {
        assert!(
            (s.1 - l.1).abs() <= 1.0 && (s.2 - l.2).abs() <= 1.0,
            "shape {by_shape:?} against layout {by_layout:?}"
        );
    }
    assert!(by_shape[2].2 > by_shape[1].2 + 100.0, "{by_shape:?}");
    #[cfg(target_os = "macos")]
    {
        assert_eq!(names_of(&core_text(&ttf, "ế", None)), ["ecircumflexacute"]);
        let by_core_text = core_text(&ttf, text, None);
        for (c, s) in by_core_text.iter().zip(&by_shape) {
            assert_eq!(c.0, s.0);
            assert!(
                (c.1 - s.1).abs() <= 1.0 && (c.2 - s.2).abs() <= 1.0,
                "Core Text {by_core_text:?} against shape {by_shape:?}"
            );
        }
    }
}

/// Two accents on one letter are told apart at text sizes: the white
/// between their ink is at least a twentieth of the em, in each template
/// that stacks them. A text recogniser lost the upper accent of `ẳ` at 24
/// pixels with 27 and with 37 units of white and saw it with 52. The stack
/// stays low all the same: the tallest of them ends within 1,220 units.
#[test]
fn stacked_accents_keep_white_between_them_and_stay_low() {
    for template in ["latin-basic", "latin-cursive"] {
        let dir = tempfile::tempdir().unwrap();
        let ds = new_font(dir.path(), template);
        // The ink of an accent, from its lowest to its highest point, as
        // the accent is drawn about its own origin.
        let ink_of = |accent: &str| -> (f64, f64) {
            let bbox = &ok(&ds, &["glyph", "measure", accent])["bbox"];
            (bbox[1].as_f64().unwrap(), bbox[3].as_f64().unwrap())
        };
        // The letters as the template draws them: the joined template sets
        // an accent that is typed after a letter beside it, not on it, so
        // only the drawn letters stack there.
        for letter in [
            "abrevehookabove",  // ẳ
            "abreveacute",      // ắ
            "ecircumflexacute", // ế
            "ecircumflexgrave", // ề
            "ocircumflextilde", // ỗ
            "Abrevehookabove",  // Ẳ
            "Ecircumflexacute", // Ế
        ] {
            let drawn = parts(&ds, letter);
            assert_eq!(drawn.len(), 3, "{template} {letter}: {drawn:?}");
            let (lower, upper) = (&drawn[1], &drawn[2]);
            let (lower_ink, upper_ink) = (ink_of(&lower.0), ink_of(&upper.0));
            let white = (upper.2 + upper_ink.0) - (lower.2 + lower_ink.1);
            assert!(
                white >= 50.0,
                "{template} {letter}: {white} units of white between {} and {}",
                lower.0,
                upper.0
            );
            let top = upper.2 + upper_ink.1;
            assert!(
                top <= 1220.0,
                "{template} {letter}: the stack ends at {top}"
            );
        }
    }
}

/// In a joined font, text sets a letter as one of its joined forms, and a
/// form has no code point. An accent typed after the letter stands on the
/// form all the same, where the drawn letter has it. It used to stand
/// beside the letter: only a glyph with a letter's code point had a place
/// for an accent.
#[test]
fn an_accent_typed_after_a_joined_letter_stands_on_it() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "latin-cursive");
    for (typed, drawn) in [
        ("a\u{306}\u{309}", "abrevehookabove"),
        ("e\u{302}\u{301}", "ecircumflexacute"),
    ] {
        let set = laid(&ds, typed);
        assert_eq!(set.len(), 3, "{typed}: {set:?}");
        let (letter, lower, upper) = (&set[0], &set[1], &set[2]);
        assert!(letter.0.contains(".join_"), "a joined form: {set:?}");
        // Over the letter and over each other, not after the letter.
        assert!(lower.3[1] > letter.3[3], "over the letter: {set:?}");
        assert!(upper.3[1] > lower.3[3], "over the lower accent: {set:?}");
        assert!(
            lower.3[0] < letter.3[2] && upper.3[0] < letter.3[2],
            "within the letter's width: {set:?}"
        );
        // As high as the template draws them in the letter itself.
        let parts = parts(&ds, drawn);
        for (part, at) in parts[1..].iter().zip(&set[1..]) {
            assert_eq!(part.0, at.0);
            assert!((part.2 - at.2).abs() < 0.01, "{parts:?} against {set:?}");
        }
    }
}

/// The ink box of the first glyph that `layout` sets for `text`.
fn ink(text: &str, ds: &Path) -> Vec<f64> {
    laid(ds, text)[0].3.clone()
}

fn names_of(placed: &[(String, f64, f64)]) -> Vec<&str> {
    placed.iter().map(|g| g.0.as_str()).collect()
}

#[test]
fn serbian_and_macedonian_take_their_be_and_the_national_letters_are_there() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "cyrillic-basic");
    let letters = "ЂЋЏЈЉЊЃЌЄЇҐђћџјљњѓќєїґѕ";
    let set = ok(&ds, &["layout", letters]);
    assert_eq!(set["missing"], Value::Array(vec![]), "{set}");
    assert_eq!(
        names(&set["glyphs"])[..4],
        ["Dje-cy", "Tshe-cy", "Dzhe-cy", "Je-cy"]
    );

    // б: the Russian form by default, the Serbian under sr, Macedonian
    // under mk (the same drawing, placed whole).
    let locales = ok(&ds, &["font", "locales"]);
    let covered: Vec<&str> = locales["locales"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["locale"].as_str().unwrap())
        .collect();
    assert!(
        covered.contains(&"sr") && covered.contains(&"mk"),
        "{locales}"
    );
    let be = |language: Option<&str>| names_of(&shaped(&ds, "б", language))[0].to_owned();
    assert_eq!(be(None), "be-cy");
    assert_eq!(be(Some("sr")), "be-cy.loclSRB");
    assert_eq!(be(Some("mk")), "be-cy.loclMKD");
    assert_eq!(be(Some("ru")), "be-cy");
    let laid_sr = ok(&ds, &["layout", "б", "--language", "sr"]);
    assert_eq!(names(&laid_sr["glyphs"]), ["be-cy.loclSRB"], "{laid_sr}");
    assert_eq!(parts(&ds, "be-cy.loclMKD")[0].0, "be-cy.loclSRB");
    #[cfg(target_os = "macos")]
    {
        let ttf = build(&ds);
        assert_eq!(names_of(&core_text(&ttf, "б", None)), ["be-cy"]);
        assert_eq!(
            names_of(&core_text(&ttf, "б", Some("sr"))),
            ["be-cy.loclSRB"]
        );
    }
}

/// A stand-in for `loveletter-ocr` that reads every picture as `x`. The test
/// checks only the language that each picture is sent in.
#[cfg(unix)]
fn stand_in_reader(dir: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let script = dir.join("stand-in-reader.sh");
    std::fs::write(
        &script,
        r#"#!/bin/sh
for picture in "$@"; do
  case "$picture" in
    --*) continue ;;
  esac
  [ -r "$picture" ] || continue
  printf '{"width":100,"height":20,"lines":[{"text":"x","box":[0,0,100,20]}]}
'
done
"#,
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    script
}

#[cfg(unix)]
#[test]
fn greek_and_vietnamese_words_are_read_in_their_own_languages() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "latin-basic");
    ok(&ds, &["font", "add-template", "greek-basic"]);
    ok(&ds, &["glyph", "derive", "--all"]);
    let reader = stand_in_reader(dir.path());
    let out = loveletter()
        .env("LOVELETTER_OCR", &reader)
        .arg("--font")
        .arg(&ds)
        .args(["font", "legibility", "--words", "Tiếng Việt", "θάλασσα"])
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).expect("one JSON document");
    assert_eq!(v["ok"], true, "{v}");
    let languages = v["result"]["languages"].as_array().unwrap();
    for language in ["el-GR", "vi-VN", "en-US"] {
        assert!(languages.contains(&language.into()), "{language}: {v}");
    }
}

/// Every letter of a script, set in a fresh font of its template. HarfBuzz
/// gives each character as one glyph of its own: none is missing, and none is
/// built from a base and a loose accent. So the template covers the script,
/// not a sample of it.
fn one_glyph_each(ds: &Path, letters: &str, language: Option<&str>) -> Vec<String> {
    let mut args = vec!["shape", letters];
    if let Some(language) = language {
        args.extend(["--language", language]);
    }
    let glyphs = names(&ok(ds, &args)["glyphs"]);
    assert_eq!(
        glyphs.len(),
        letters.chars().count(),
        "{letters}: one glyph per letter: {glyphs:?}"
    );
    assert!(
        !glyphs.iter().any(|g| g == ".notdef"),
        "{letters}: {glyphs:?}"
    );
    glyphs
}

/// latin-basic sets every Vietnamese letter as one drawn glyph: each vowel
/// with each of the five tones, ă â ê ô ơ ư and đ, both cases (146 letters).
/// greek-basic does the same for every letter of modern Greek with its tonos
/// and dialytika (69).
#[test]
fn fresh_fonts_set_every_vietnamese_and_greek_letter_as_one_glyph() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(&dir.path().join("latin"), "latin-basic");
    // Each vowel bare and with its five tones, both cases, and đ Đ.
    let vietnamese = "đĐaAàÀáÁảẢãÃạẠăĂằẰắẮẳẲẵẴặẶâÂầẦấẤẩẨẫẪậẬeEèÈéÉẻẺẽẼẹẸêÊềỀếẾểỂễỄệỆiIìÌíÍỉỈĩĨịỊoOòÒóÓỏỎõÕọỌôÔồỒốỐổỔỗỖộỘơƠờỜớỚởỞỡỠợỢuUùÙúÚủỦũŨụỤưƯừỪứỨửỬữỮựỰyYỳỲýÝỷỶỹỸỵỴ";
    assert_eq!(vietnamese.chars().count(), 146);
    one_glyph_each(&ds, vietnamese, None);

    let ds = new_font(&dir.path().join("greek"), "greek-basic");
    let greek: String = (0x0386..=0x03CEu32)
        .filter_map(char::from_u32)
        .filter(|c| c.is_alphabetic())
        .collect();
    assert_eq!(greek.chars().count(), 69, "{greek}");
    one_glyph_each(&ds, &greek, None);
    one_glyph_each(&ds, "\u{387}\u{37E}", None);
}

/// The joined Cyrillic hand covers Serbian and Macedonian. ђ ћ џ ј љ њ ѓ ќ ѐ
/// ѝ and their capitals are letters of its own, joined in a word. Text tagged
/// `sr` takes the Serbian italic б (a δ), г (ı̄), д (g), п (ū) and т (m̄).
/// Text tagged `mk` takes the Macedonian ones (the same drawings, placed
/// whole). Both stay joined to their neighbours. Untagged text keeps the
/// Russian forms.
#[test]
fn the_joined_hand_writes_serbian_and_macedonian_with_their_italic_forms() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "cyrillic-cursive");
    one_glyph_each(&ds, "ђћџјљњѓќѐѝЂЋЏЈЉЊЃЌЀЍ", None);
    let word = names(&ok(&ds, &["shape", "љубав"])["glyphs"]);
    assert!(word[0].starts_with("lje-cy.join"), "{word:?}");

    let forms = |language: Option<&str>| one_glyph_each(&ds, "бгдпт", language);
    let russian = forms(None);
    for (glyph, of) in russian
        .iter()
        .zip(["be-cy", "ge-cy", "de-cy", "pe-cy", "te-cy"])
    {
        assert!(
            glyph.starts_with(of) && !glyph.contains("locl"),
            "{russian:?}"
        );
    }
    for (language, tag) in [("sr", "SRB"), ("mk", "MKD")] {
        let local = forms(Some(language));
        for (glyph, of) in local
            .iter()
            .zip(["be-cy", "ge-cy", "de-cy", "pe-cy", "te-cy"])
        {
            assert!(
                glyph.starts_with(&format!("{of}.locl{tag}")),
                "{language}: {local:?}"
            );
        }
        // Inside a word the local forms still join both ways.
        let word = names(&ok(&ds, &["shape", "тата", "--language", language])["glyphs"]);
        assert!(
            word[2].starts_with(&format!("te-cy.locl{tag}.join_in")),
            "{language}: {word:?}"
        );
    }

    // ū and m̄ are и and т with a macron over them, and the Serbian б is
    // drawn its own way: its ink is not the Russian one's.
    let parts = parts(&ds, "pe-cy.loclSRB");
    assert_eq!(parts[0].0, "i-cy");
    assert_eq!(parts[1].0, "macroncomb");
    let laid = laid_with(&ds, "б", "sr");
    assert!(laid[0].starts_with("be-cy.loclSRB"), "{laid:?}");
    let outline = |glyph: &str| ok(&ds, &["glyph", "show", glyph])["glyph"]["outline"].clone();
    assert_ne!(outline("be-cy.loclSRB"), outline("be-cy"));
}

/// The glyphs that `layout` sets `text` in, tagged with `language`.
fn laid_with(ds: &Path, text: &str, language: &str) -> Vec<String> {
    names(&ok(ds, &["layout", text, "--language", language])["glyphs"])
}

/// cyrillic-basic carries the Macedonian and Bulgarian ѐ ѝ, an е and an и
/// with a grave placed over them.
#[test]
fn cyrillic_basic_carries_the_grave_letters() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "cyrillic-basic");
    let glyphs = one_glyph_each(&ds, "ѐѝЀЍ", None);
    assert_eq!(
        glyphs,
        ["iegrave-cy", "igrave-cy", "Iegrave-cy", "Igrave-cy"]
    );
    assert_eq!(parts(&ds, "igrave-cy")[1].0, "gravecomb");
}

/// `--skip-scripts` leaves a script's words and characters out of a
/// reading. `--all-characters` reads every character rather than a sample.
/// The command refuses a script name that it does not know, and lists the
/// names that it knows.
#[cfg(unix)]
#[test]
fn a_reading_can_leave_a_script_out_and_read_every_character() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "latin-basic");
    ok(&ds, &["font", "add-template", "greek-basic"]);
    ok(&ds, &["glyph", "derive", "--all"]);
    let reader = stand_in_reader(dir.path());
    let read = |args: &[&str]| -> Value {
        let out = loveletter()
            .env("LOVELETTER_OCR", &reader)
            .arg("--font")
            .arg(&ds)
            .args(["font", "legibility"])
            .args(args)
            .output()
            .unwrap();
        serde_json::from_slice(&out.stdout).expect("one JSON document")
    };
    let v = read(&["--skip-scripts", "greek", "--all-characters"]);
    assert_eq!(v["ok"], true, "{v}");
    let languages = v["result"]["languages"].as_array().unwrap();
    assert!(!languages.contains(&"el-GR".into()), "{v}");
    assert_eq!(v["result"]["characters"]["left_out"], 0, "{v}");
    let words = v["result"].to_string();
    assert!(!words.contains("θάλασσα"), "{words}");

    let v = read(&["--skip-scripts", "klingon"]);
    assert_eq!(v["error"]["code"], "usage", "{v}");
    assert!(
        v["error"]["hint"].as_str().unwrap().contains("cyrillic"),
        "{v}"
    );
}
