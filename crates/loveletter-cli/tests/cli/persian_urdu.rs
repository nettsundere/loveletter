//! CLI blackbox test: Persian and Urdu in `arabic-basic`. The letters that
//! the two languages add to Arabic (پ چ ژ گ ک ی and ٹ ڈ ڑ ں ہ ھ ے) each take
//! every joining form that their type allows. They are built from the
//! bodies that Arabic already draws, so one edit reaches them. The Persian
//! digits ۰–۹ are there. Text tagged `fa` or `ur` takes its own shapes of
//! the digits that differ (`locl`), in `shape`, in `layout` and, on macOS,
//! in Core Text. Below the UI layer because the accessibility tree does not
//! show how a text engine reads the built font's forms.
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

/// A new font from the Arabic template, every placeholder accepted.
fn arabic_font(dir: &Path) -> PathBuf {
    crate::fixtures::font_into(
        dir,
        &["--family", "Demo", "--template", "arabic-basic"],
        &[&["glyph", "derive", "--all"]],
    )
}

/// Each glyph where a text engine put it: name, x and y in font units.
fn shaped(font: &Path, text: &str, language: Option<&str>) -> Vec<(String, f64, f64)> {
    let mut args = vec!["shape", text];
    if let Some(language) = language {
        args.extend(["--language", language]);
    }
    let mut pen = 0.0;
    ok(font, &args)["glyphs"]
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

/// Each glyph where the font's own layout (the apps' preview) put it.
fn laid_out(font: &Path, text: &str, language: Option<&str>) -> Vec<(String, f64, f64)> {
    let mut args = vec!["layout", text];
    if let Some(language) = language {
        args.extend(["--language", language]);
    }
    ok(font, &args)["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| {
            (
                g["glyph"].as_str().unwrap_or("-").to_owned(),
                g["x"].as_f64().unwrap(),
                g["y"].as_f64().unwrap(),
            )
        })
        .collect()
}

fn names(line: &[(String, f64, f64)]) -> Vec<&str> {
    line.iter().map(|(n, _, _)| n.as_str()).collect()
}

/// The glyphs that Core Text places for `text` in the built font, tagged with
/// `language` when given.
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

/// The letters Persian and Urdu add, by glyph name, and whether each joins
/// the letter after it (dual-joining) or only the one before.
const LETTERS: &[(char, &str, bool)] = &[
    ('پ', "peh", true),
    ('چ', "tcheh", true),
    ('ژ', "jeh", false),
    ('ک', "keheh", true),
    ('گ', "gaf", true),
    ('ی', "yehFarsi", true),
    ('ٹ', "tteh", true),
    ('ڈ', "ddal", false),
    ('ڑ', "rreh", false),
    ('ں', "dotlessNoon", true),
    ('ہ', "hehGoal", true),
    ('ھ', "hehDoachashmee", true),
    ('ے', "yehBarree", false),
];

#[test]
fn every_persian_and_urdu_letter_takes_each_form_its_joining_allows() {
    let dir = tempfile::tempdir().unwrap();
    let ds = arabic_font(dir.path());

    // Each letter alone, first, in the middle and last of a word: one glyph
    // per letter, the form for its place in the word. A word is drawn right to
    // left, so the glyphs come back last letter first.
    for &(ch, name, dual) in LETTERS {
        assert_eq!(names(&shaped(&ds, &ch.to_string(), None)), [name], "{ch}");
        let first = shaped(&ds, &format!("{ch}ب"), None);
        let middle = shaped(&ds, &format!("ب{ch}ب"), None);
        let last = shaped(&ds, &format!("ب{ch}"), None);
        if dual {
            assert_eq!(names(&first), ["beh.fina", &format!("{name}.init")], "{ch}");
            assert_eq!(
                names(&middle),
                ["beh.fina", &format!("{name}.medi"), "beh.init"],
                "{ch}"
            );
        } else {
            // A letter that joins only the one before it leaves the next
            // letter to stand alone.
            assert_eq!(names(&first), ["beh", name], "{ch}");
            assert_eq!(
                names(&middle),
                ["beh", &format!("{name}.fina"), "beh.init"],
                "{ch}"
            );
        }
        assert_eq!(names(&last), [&format!("{name}.fina"), "beh.init"], "{ch}");
    }

    // Words of both languages: nothing missing, the same glyphs in the same
    // places in the apps' layout as in the text engine.
    for text in [
        "پدر چهار ژاله گربه کتاب یک",
        "پاکستان ٹوپی ڈاک گاڑی ہے بھائی میں",
        "پَ کِ گُ ٹِ ہَ",
        "۱۴۰۳ ۱۲۳۴۵۶۷۸۹۰",
    ] {
        let laid = ok(&ds, &["layout", text]);
        assert_eq!(laid["missing"], serde_json::json!([]), "{text}: {laid}");
        assert_eq!(laid_out(&ds, text, None), shaped(&ds, text, None), "{text}");
    }

    // Built from the bodies that Arabic draws. An edit of the toothed body
    // reaches پ and ٹ, and گ uses keheh's body. The small tah of ٹ ڈ ڑ is
    // the same mark that U+0615 types.
    let parts = |name: &str| -> Vec<String> {
        ok(&ds, &["glyph", "show", name])["glyph"]["components"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["base"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(parts("peh.init"), ["dotlessBeh.init", "threeDots"]);
    assert_eq!(parts("tcheh.fina"), ["hah.fina", "threeDots"]);
    assert_eq!(parts("jeh"), ["reh", "threeDots"]);
    assert_eq!(parts("tteh.medi"), ["dotlessBeh.medi", "smallTah"]);
    assert_eq!(parts("ddal"), ["dal", "smallTah"]);
    assert_eq!(parts("gaf.fina"), ["keheh.fina", "gafBar"]);
    assert_eq!(parts("keheh.init"), ["kaf.init"]);
    assert_eq!(parts("yehFarsi"), ["alefMaksura"]);
    assert_eq!(parts("yehFarsi.medi"), ["yeh.medi"]);
    let before = ok(&ds, &["glyph", "show", "peh.medi"])["glyph"]["outline"].clone();
    ok(
        &ds,
        &[
            "glyph",
            "set-skeleton",
            "dotlessBeh.medi",
            "--strokes",
            r#"[{"id":"kashida","role":"arm","skeleton":"M 232 40 L -12 40"},{"id":"tooth","role":"stem","skeleton":"M 140 40 L 140 320"}]"#,
        ],
    );
    let after = ok(&ds, &["glyph", "show", "peh.medi"])["glyph"]["outline"].clone();
    assert_ne!(before, after, "the edit reaches peh");
    assert_eq!(names(&shaped(&ds, "\u{679}\u{615}", None))[0], "smallTah");

    // پ's three dots hang under it, ژ's stand over it: a kasra goes under
    // the dots, a fatha over them.
    let ink = |text: &str| -> Vec<f64> {
        ok(&ds, &["layout", text])["glyphs"][0]["bbox"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_f64().unwrap())
            .collect()
    };
    assert!(ink("پ")[1] < ink("ب")[1] - 50.0, "{:?}", ink("پ"));
    assert!(ink("ژ")[3] > ink("ز")[3] + 100.0, "{:?}", ink("ژ"));
    let mark_ink = |text: &str, mark: &str| -> Vec<f64> {
        ok(&ds, &["layout", text])["glyphs"]
            .as_array()
            .unwrap()
            .iter()
            .find(|g| g["glyph"] == mark)
            .unwrap_or_else(|| panic!("{mark} in {text}"))["bbox"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_f64().unwrap())
            .collect()
    };
    let kasra = mark_ink("پِ", "kasra");
    assert!(kasra[3] < ink("پ")[1], "{kasra:?} under the dots");
    let fatha = mark_ink("ژَ", "fatha");
    assert!(fatha[1] > ink("ژ")[3], "{fatha:?} over the dots");
}

#[test]
fn persian_and_urdu_text_takes_its_own_digits() {
    let dir = tempfile::tempdir().unwrap();
    let ds = arabic_font(dir.path());
    let ttf = dir.path().join("Demo.ttf");
    ok(&ds, &["font", "build", "--out", ttf.to_str().unwrap()]);

    // The Persian digits are characters of their own.
    let persian: Vec<String> = [
        "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine",
    ]
    .iter()
    .map(|d| format!("{d}-fa"))
    .collect();
    assert_eq!(names(&shaped(&ds, "۰۱۲۳۴۵۶۷۸۹", None)), persian);

    // The locales the font has forms for.
    let locales = ok(&ds, &["font", "locales"]);
    let covered: Vec<&str> = locales["locales"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["locale"].as_str().unwrap())
        .collect();
    assert!(
        covered.contains(&"fa") && covered.contains(&"ur"),
        "{locales}"
    );

    // ٤ ٥ ٦ typed in Persian or Urdu text take the Persian shapes (Urdu's
    // own ۴, and its ۶ is the Arabic one); ۴ ۶ ۷ take Urdu's in Urdu text.
    // Untagged text keeps each character's own.
    let cases: [(&str, Option<&str>, [&str; 3]); 6] = [
        ("٤٥٦", None, ["four-ar", "five-ar", "six-ar"]),
        (
            "٤٥٦",
            Some("fa"),
            ["four-ar.loclFAR", "five-ar.loclFAR", "six-ar.loclFAR"],
        ),
        (
            "٤٥٦",
            Some("ur"),
            ["four-ar.loclURD", "five-ar.loclURD", "six-ar"],
        ),
        ("۴۶۷", None, ["four-fa", "six-fa", "seven-fa"]),
        ("۴۶۷", Some("fa"), ["four-fa", "six-fa", "seven-fa"]),
        (
            "۴۶۷",
            Some("ur"),
            ["four-fa.loclURD", "six-fa.loclURD", "seven-fa.loclURD"],
        ),
    ];
    for (text, language, want) in cases {
        let shape = shaped(&ds, text, language);
        assert_eq!(names(&shape), want, "{text} {language:?}");
        assert_eq!(
            laid_out(&ds, text, language),
            shape,
            "{text} {language:?}: layout"
        );
        #[cfg(target_os = "macos")]
        assert_eq!(
            names(&core_text(&ttf, text, language)),
            want,
            "{text} {language:?}: Core Text"
        );
    }

    // A tagged word still joins: the language's entry carries every feature
    // that the script's own entry carries, plus its digits.
    for language in ["fa", "ur"] {
        let word = "پاکستان ۱۳۸۰";
        let tagged = shaped(&ds, word, Some(language));
        assert_eq!(
            names(&tagged),
            names(&shaped(&ds, word, None)),
            "{language}"
        );
        #[cfg(target_os = "macos")]
        assert_eq!(
            names(&core_text(&ttf, word, Some(language))),
            names(&tagged),
            "{language}: Core Text"
        );
    }

    // Each form places the Persian digit whole, so an edit of ۵ reaches the
    // ٥ that Persian text uses.
    let part =
        ok(&ds, &["glyph", "show", "five-ar.loclFAR"])["glyph"]["components"][0]["base"].clone();
    assert_eq!(part, "five-fa");
}
