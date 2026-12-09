//! CLI blackbox tests: the joined Latin hand covers Vietnamese. A fresh
//! `latin-cursive` font has every Vietnamese letter (each vowel with its
//! five tones, ă â ê ô ơ ư đ, both cases) and ¡ ¿ as one glyph each. Inside
//! a word the letters take their joined forms, and a tone stacks on a
//! circumflex. The horn of `ơ` starts from the o's own exit stroke, not past
//! the join into the next letter. `font join check` finds no broken join.
//! These tests sit below the UI layer because the accessibility tree shows
//! neither which glyph HarfBuzz picks nor where a part is placed.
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
    crate::fixtures::font_into(
        dir,
        &["--family", "Hand", "--template", "latin-cursive"],
        &[],
    )
}

/// The names of the glyphs in which HarfBuzz sets `text`.
fn shaped(ds: &Path, text: &str) -> Vec<String> {
    ok(ds, &["shape", text])["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["glyph"].as_str().unwrap().to_owned())
        .collect()
}

/// The parts that a drawn letter places, each with its position.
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
fn the_joined_hand_writes_every_vietnamese_letter_and_joins_it() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());

    // Each vowel bare and with its five tones, both cases, đ Đ, and the
    // Spanish opening marks: one drawn glyph each, none missing.
    let vietnamese = "đĐaAàÀáÁảẢãÃạẠăĂằẰắẮẳẲẵẴặẶâÂầẦấẤẩẨẫẪậẬeEèÈéÉẻẺẽẼẹẸêÊềỀếẾểỂễỄệỆiIìÌíÍỉỈĩĨịỊoOòÒóÓỏỎõÕọỌôÔồỒốỐổỔỗỖộỘơƠờỜớỚởỞỡỠợỢuUùÙúÚủỦũŨụỤưƯừỪứỨửỬữỮựỰyYỳỲýÝỷỶỹỸỵỴ";
    assert_eq!(vietnamese.chars().count(), 146);
    for letters in [vietnamese, "¡¿"] {
        // Apart, so each letter is set as itself rather than a joined form.
        let apart: String = letters
            .chars()
            .flat_map(|c| [c, ' '])
            .collect::<String>()
            .trim_end()
            .to_owned();
        let glyphs: Vec<String> = shaped(&ds, &apart)
            .into_iter()
            .filter(|g| g != "space")
            .collect();
        assert_eq!(glyphs.len(), letters.chars().count(), "{glyphs:?}");
        assert!(!glyphs.iter().any(|g| g == ".notdef"), "{glyphs:?}");
    }
    let laid = ok(&ds, &["layout", "¡Hola! ¿Qué? Tiếng Việt"]);
    assert_eq!(laid["missing"], Value::Array(vec![]), "{laid}");

    // Inside a word the toned and horned letters take their joined forms.
    let word = shaped(&ds, "người");
    assert_eq!(word.len(), 5, "{word:?}");
    for (glyph, letter) in word[2..4].iter().zip(["uhorn", "ohorngrave"]) {
        assert!(
            glyph.starts_with(&format!("{letter}.join_in")),
            "{letter} joined both ways: {word:?}"
        );
    }
    let viet = shaped(&ds, "Việt");
    assert!(viet[2].starts_with("ecircumflexdotbelow.join_"), "{viet:?}");

    // ế: the acute stacks over the circumflex, both over the e.
    let stacked = parts(&ds, "ecircumflexacute");
    assert_eq!(stacked[1].0, "circumflexcomb");
    assert_eq!(stacked[2].0, "acutecomb");
    assert!(stacked[2].2 > stacked[1].2, "{stacked:?}");

    // The horn of ơ starts from the o's own exit stroke along its top. Its
    // root is inside the o's advance, not past it, where the join runs into
    // the next letter.
    let o = ok(&ds, &["glyph", "show", "o"])["glyph"]["advance"]
        .as_f64()
        .unwrap();
    let info = ok(&ds, &["font", "info"]);
    let angle = info["metrics"]["italic_angle"].as_f64().unwrap();
    let x_height = info["metrics"]["x_height"].as_f64().unwrap();
    let horn = parts(&ds, "ohorn");
    assert_eq!(horn[1].0, "horncomb");
    // The horn is drawn slanted around the middle of the x-height, so its
    // root (its anchor, at its origin) is this far left of where the part
    // is placed.
    let root = horn[1].1 - (-angle).to_radians().tan() * x_height / 2.0;
    assert!(
        root > o * 0.5 && root < o,
        "ơ's horn grows from the o's top, at {root} of {o}: {horn:?}"
    );

    // No join is broken.
    let check = ok(&ds, &["font", "join", "check", "--no-legibility"]);
    let broken: Vec<String> = check["pairs"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["broken"] == true)
        .map(|p| format!("{} {}", p["left"], p["right"]))
        .collect();
    assert!(broken.is_empty(), "{broken:?}");
}
