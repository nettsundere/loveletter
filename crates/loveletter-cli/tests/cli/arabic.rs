//! CLI blackbox test: Arabic as it is written.
//!
//! The `arabic-basic` template seeds every letter in each position that its
//! joining type allows. The build ships the forms (`init`, `medi`, `fina`)
//! and the required lam-alef (`rlig`). It also ships the marks and joins
//! (`mark`, `mkmk`, `curs`) under `arab`. Three layouts set the same word the
//! same way: the font's own layout, harfbuzz (`shape`) and, on macOS, Core
//! Text. The word runs right to left and joins at the baseline. The vowels
//! sit on their anchors, and the numbers run left to right. A line that
//! reads both ways (an Arabic word in a Latin sentence) stands run by run,
//! in the order that the bidirectional algorithm gives the runs.
//!
//! This test sits below the UI layer because the accessibility tree does not
//! show the built file's tables. It also does not show how a text engine reads
//! those tables, or the pixels of the baseline join.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use assert_cmd::Command;
use read_fonts::tables::layout::{FeatureList, ScriptList};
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

/// A new font from the Arabic template, every placeholder accepted.
fn arabic_font(dir: &Path) -> PathBuf {
    crate::fixtures::font_into(
        dir,
        &["--family", "Demo", "--template", "arabic-basic"],
        &[&["glyph", "derive", "--all"]],
    )
}

/// Each glyph where a text engine put it: name, x and y in font units.
fn shaped(font: &Path, text: &str) -> Vec<(String, f64, f64)> {
    let r = ok(font, &["shape", text]);
    let mut pen = 0.0;
    let mut out = Vec::new();
    for g in r["glyphs"].as_array().unwrap() {
        out.push((
            g["glyph"].as_str().unwrap().to_owned(),
            pen + g["x_offset"].as_f64().unwrap(),
            g["y_offset"].as_f64().unwrap(),
        ));
        pen += g["x_advance"].as_f64().unwrap();
    }
    out
}

/// Each glyph where the font's own layout (the apps' preview) put it.
fn laid_out(font: &Path, text: &str) -> Vec<(String, f64, f64)> {
    ok(font, &["layout", text])["glyphs"]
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

/// The glyphs Core Text places for `text` in the built font.
#[cfg(target_os = "macos")]
fn core_text(ttf: &Path, text: &str) -> Vec<(String, f64, f64)> {
    // Core Text names a glyph as the built file names it; the CLI speaks
    // of the source's names.
    let source_names = crate::fixtures::built_to_source(ttf);
    let helper = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/core_text_shape.swift");
    let out = std::process::Command::new("xcrun")
        .args(["swift"])
        .arg(&helper)
        .arg(ttf)
        .arg(text)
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

/// The feature tags that `arab` lists in one table.
fn arab_features(scripts: &ScriptList, features: &FeatureList) -> BTreeSet<String> {
    let records = features.feature_records();
    let mut out = BTreeSet::new();
    for record in scripts.script_records() {
        if record.script_tag() != read_fonts::types::Tag::new(b"arab") {
            continue;
        }
        let script = record.script(scripts.offset_data()).unwrap();
        let system = script.default_lang_sys().unwrap().unwrap();
        for i in system.feature_indices() {
            out.insert(records[usize::from(i.get())].feature_tag().to_string());
        }
    }
    out
}

#[test]
fn the_template_seeds_every_letter_in_every_position_it_takes() {
    let dir = tempfile::tempdir().unwrap();
    let ds = arabic_font(dir.path());

    // Every letter of the alphabet, teh marbuta, alef maksura, hamza and its
    // seats, the harakat, the digits and the punctuation: nothing missing.
    let alphabet =
        "ابتثجحخدذرزسشصضطظعغفقكلمنهوي\u{629}\u{649}\u{621}\u{623}\u{625}\u{622}\u{624}\u{626}";
    let marks = "\u{64E}\u{650}\u{64F}\u{652}\u{651}\u{64B}\u{64C}\u{64D}";
    let rest = "٠١٢٣٤٥٦٧٨٩،؛؟";
    for text in [alphabet, marks, rest] {
        let laid = ok(&ds, &["layout", text]);
        assert_eq!(laid["missing"], serde_json::json!([]), "{text}: {laid}");
    }

    // A dual-joining letter has its three joining forms, a right-joining one
    // only the final, a letter that does not join none.
    let shaping = |name: &str| ok(&ds, &["glyph", "show", name])["glyph"]["shaping"].clone();
    for (form, left, right) in [
        ("init", true, false),
        ("medi", true, true),
        ("fina", false, true),
    ] {
        for letter in [
            "beh", "jeem", "seen", "sad", "tah", "ain", "feh", "qaf", "kaf", "lam", "meem", "noon",
            "heh", "yeh",
        ] {
            assert_eq!(
                shaping(&format!("{letter}.{form}")),
                serde_json::json!({ "join_left": left, "join_right": right }),
                "{letter}.{form}"
            );
        }
    }
    for right_joining in ["dal", "reh", "waw", "alef"] {
        assert!(shaping(&format!("{right_joining}.fina")).is_object());
        let missing = loveletter()
            .arg("--font")
            .arg(&ds)
            .args(["glyph", "show", &format!("{right_joining}.init")])
            .output()
            .unwrap();
        assert!(
            !missing.status.success(),
            "{right_joining} joins only to the right"
        );
    }

    // Letters that share a body are built from it, and their dots are placed
    // parts. One edit of the toothed body changes beh, teh, theh and noon's teeth.
    let parts = |name: &str| -> Vec<String> {
        ok(&ds, &["glyph", "show", name])["glyph"]["components"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["base"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(parts("beh"), ["dotlessBeh", "oneDot"]);
    assert_eq!(parts("teh.medi"), ["dotlessBeh.medi", "twoDots"]);
    assert_eq!(parts("theh.init"), ["dotlessBeh.init", "threeDots"]);
    assert_eq!(parts("sheen"), ["seen", "threeDots"]);
    assert_eq!(parts("khah.fina"), ["hah.fina", "oneDot"]);
    let teh_before = ok(&ds, &["glyph", "show", "teh.init"])["glyph"]["outline"].clone();
    ok(
        &ds,
        &[
            "glyph",
            "set-skeleton",
            "dotlessBeh.init",
            "--strokes",
            r#"[{"id":"tooth","role":"stem","skeleton":"M 140 340 L 140 90 Q 140 40 90 40 L -12 40"}]"#,
        ],
    );
    let teh_after = ok(&ds, &["glyph", "show", "teh.init"])["glyph"]["outline"].clone();
    assert_ne!(teh_before, teh_after, "the edit reaches teh");

    // The harakat are marks: each attaches through its own anchor.
    for (mark, anchor) in [
        ("fatha", "_top"),
        ("kasra", "_bottom"),
        ("shadda", "_top"),
        ("sukun", "_top"),
    ] {
        let anchors = ok(&ds, &["glyph", "show", mark])["glyph"]["anchors"].clone();
        assert!(
            anchors
                .as_array()
                .unwrap()
                .iter()
                .any(|a| a["name"] == anchor),
            "{mark}: {anchors}"
        );
    }
}

#[test]
fn a_word_takes_its_forms_its_ligature_and_its_marks_in_every_engine() {
    let dir = tempfile::tempdir().unwrap();
    let ds = arabic_font(dir.path());
    let ttf = dir.path().join("Demo.ttf");
    ok(&ds, &["font", "build", "--out", ttf.to_str().unwrap()]);

    // The build ships the joining forms, the required ligature, the marks
    // and the joins under the Arabic script.
    let bytes = std::fs::read(&ttf).unwrap();
    let font = FontRef::new(&bytes).unwrap();
    let gsub = font.gsub().unwrap();
    let gsub = arab_features(&gsub.script_list().unwrap(), &gsub.feature_list().unwrap());
    for tag in ["init", "medi", "fina", "rlig"] {
        assert!(gsub.contains(tag), "GSUB arab: {gsub:?}");
    }
    let gpos = font.gpos().unwrap();
    let gpos = arab_features(&gpos.script_list().unwrap(), &gpos.feature_list().unwrap());
    for tag in ["mark", "mkmk", "curs"] {
        assert!(gpos.contains(tag), "GPOS arab: {gpos:?}");
    }
    let fea = std::fs::read_to_string(dir.path().join("Demo-Regular.ufo/features.fea")).unwrap();
    assert!(
        fea.contains("feature rlig {\n    lookupflag IgnoreMarks;\n"),
        "{fea}"
    );
    assert!(fea.contains("sub lam.init alef.fina by lam_alef;"), "{fea}");
    assert!(
        !fea.contains("feature liga"),
        "lam-alef is required, not optional: {fea}"
    );

    // كتاب: kaf starts, teh joins both ways, alef ends the joined part and
    // beh stands alone after it, drawn right to left.
    let book = shaped(&ds, "كتاب");
    assert_eq!(
        names(&book),
        ["beh", "alef.fina", "teh.medi", "kaf.init"],
        "{book:?}"
    );
    // لا is one glyph, and after a joining letter it takes its final form. A
    // vowel on the lam does not break the ligature and lands on its anchor.
    assert_eq!(names(&shaped(&ds, "لا")), ["lam_alef"]);
    assert_eq!(names(&shaped(&ds, "بلا")), ["lam_alef.fina", "beh.init"]);
    let voweled = shaped(&ds, "لَا");
    assert_eq!(names(&voweled), ["fatha", "lam_alef"], "{voweled:?}");
    let anchor = |glyph: &str, name: &str| -> (f64, f64) {
        let shown = ok(&ds, &["glyph", "show", glyph]);
        let a = shown["glyph"]["anchors"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["name"] == name)
            .unwrap_or_else(|| panic!("{glyph} has no {name}: {shown}"))
            .clone();
        (a["x"].as_f64().unwrap(), a["y"].as_f64().unwrap())
    };
    let (top_x, top_y) = anchor("lam_alef", "top");
    let (own_x, own_y) = anchor("fatha", "_top");
    assert_eq!((voweled[0].1, voweled[0].2), (top_x - own_x, top_y - own_y));
    // Shadda first, whatever order it was typed in: the fatha stacks on it.
    let doubled = shaped(&ds, "بَّ");
    let (shadda_top_x, shadda_top_y) = anchor("shadda", "top");
    let shadda = doubled.iter().find(|g| g.0 == "shadda").unwrap();
    let fatha = doubled.iter().find(|g| g.0 == "fatha").unwrap();
    assert_eq!(
        (fatha.1, fatha.2),
        (
            shadda.1 + shadda_top_x - own_x,
            shadda.2 + shadda_top_y - own_y
        ),
        "{doubled:?}"
    );

    // The layout that the apps draw matches glyph for glyph and place for
    // place. A number in the line reads left to right in both.
    for text in [
        "كتاب",
        "بلا",
        "لَا",
        "بَّ",
        "بِسْمِ اللَّهِ الرَّحْمَنِ الرَّحِيمِ",
        "مدرسة ١٢٣",
        "صف خلق خود كمثل الشمس إذ بزغت يحظى الضجيع بها نجلاء معطار",
    ] {
        assert_eq!(laid_out(&ds, text), shaped(&ds, text), "{text}");
    }
    let number = laid_out(&ds, "بب ١٢٣");
    assert_eq!(
        names(&number)[..3],
        ["one-ar", "two-ar", "three-ar"],
        "{number:?}"
    );
    // Right to left: the first letter typed is the rightmost.
    let pair = ok(&ds, &["layout", "بن"]);
    assert_eq!(pair["glyphs"][0]["char"], "ن", "{pair}");
    assert_eq!(pair["glyphs"][1]["glyph"], "beh.init", "{pair}");

    // A built font that is read back as a reference (`--against`) keeps its
    // joining forms and its lam-alef. Set against itself, its line is as wide
    // as our own. Isolated forms, letter by letter, would make it longer.
    let png = dir.path().join("against.png");
    let proof = ok(
        &ds,
        &[
            "render",
            "text",
            "كتاب بلا",
            "--against",
            ttf.to_str().unwrap(),
            "--out",
            png.to_str().unwrap(),
        ],
    );
    assert_eq!(
        proof["against"]["line_width"], proof["line_width"],
        "{proof}"
    );

    // A glyph that is named as a form but no longer marked as one drops out
    // of the feature code. The engine then draws the plain letter there, and
    // so does the layout.
    ok(&ds, &["glyph", "set-shaping", "teh.medi", "--none"]);
    let plain = shaped(&ds, "كتاب");
    assert_eq!(
        names(&plain),
        ["beh", "alef.fina", "teh", "kaf.init"],
        "{plain:?}"
    );
    assert_eq!(laid_out(&ds, "كتاب"), plain);
    ok(
        &ds,
        &[
            "glyph",
            "set-shaping",
            "teh.medi",
            "--shaping",
            r#"{"join_left":true,"join_right":true}"#,
        ],
    );

    // Core Text, the engine that every Mac app draws with, sets the same glyphs
    // in the same places, numbers included.
    #[cfg(target_os = "macos")]
    for text in ["كتاب", "بلا", "لَا", "بَّ", "مدرسة ١٢٣"] {
        assert_eq!(core_text(&ttf, text), shaped(&ds, text), "{text}");
    }
}

/// A line that reads both ways is set as a text engine sets it: each run in
/// its own direction, with its joining forms, and the runs side by side in the
/// order that the bidirectional algorithm gives them. The paragraph reads the
/// way of its first letter, a number after an Arabic word reads left to right
/// at the Arabic word's left, and a space between two directions goes with
/// the paragraph's. The font's own layout, harfbuzz and Core Text agree glyph
/// for glyph and place for place, and `--against` sets the same line.
#[test]
fn a_line_that_reads_both_ways_is_drawn_as_a_text_engine_draws_it() {
    let dir = tempfile::tempdir().unwrap();
    let ds = crate::fixtures::font_into(
        dir.path(),
        &["--family", "Demo", "--template", "latin-basic"],
        &[
            &["font", "add-template", "arabic-basic"],
            &["glyph", "derive", "--all"],
        ],
    );
    let ttf = dir.path().join("Demo.ttf");
    ok(&ds, &["font", "build", "--out", ttf.to_str().unwrap()]);

    // An Arabic word in a Latin line: the line reads left to right, the word
    // stands at its right, drawn right to left with its forms.
    let latin_first = shaped(&ds, "hello كتاب");
    assert_eq!(
        names(&latin_first),
        [
            "h",
            "e",
            "l",
            "l",
            "o",
            "space",
            "beh",
            "alef.fina",
            "teh.medi",
            "kaf.init"
        ],
        "{latin_first:?}"
    );
    // A Latin word in an Arabic line: the line reads right to left, so the
    // Latin word stands at the left, its letters still left to right.
    let arabic_first = shaped(&ds, "كتاب hello");
    assert_eq!(
        names(&arabic_first),
        names(&latin_first),
        "{arabic_first:?}"
    );
    // A number after the Arabic word reads left to right, at the word's left;
    // the spaces between the directions go with the paragraph.
    let number = shaped(&ds, "abc كتاب ١٢٣ def");
    assert_eq!(
        names(&number),
        [
            "a",
            "b",
            "c",
            "space",
            "one-ar",
            "two-ar",
            "three-ar",
            "space",
            "beh",
            "alef.fina",
            "teh.medi",
            "kaf.init",
            "space",
            "d",
            "e",
            "f"
        ],
        "{number:?}"
    );
    let texts = [
        "hello كتاب",
        "كتاب hello",
        "abc كتاب ١٢٣ def",
        "كتاب ١٢٣ hello",
        "كتاب 3.14 hello",
        "لَا hello",
    ];
    for text in texts {
        assert_eq!(laid_out(&ds, text), shaped(&ds, text), "{text}");
    }
    #[cfg(target_os = "macos")]
    for text in texts {
        assert_eq!(core_text(&ttf, text), shaped(&ds, text), "{text}");
    }

    // `--against` reads the built font back through the same engine, so its
    // line holds the same glyphs in the same order as the font's own.
    let png = dir.path().join("against.png");
    let proof = ok(
        &ds,
        &[
            "render",
            "text",
            "كتاب ١٢٣ hello",
            "--against",
            ttf.to_str().unwrap(),
            "--out",
            png.to_str().unwrap(),
        ],
    );
    // The reply names the built font's glyphs as the file names them; the
    // digits PostScript refuses to call `one-ar` are `uni0661` there.
    let source_names = crate::fixtures::built_to_source(&ds);
    let theirs: Vec<String> = proof["against"]["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .map(|n| crate::fixtures::source_name(&source_names, n))
        .collect();
    let ours = laid_out(&ds, "كتاب ١٢٣ hello");
    assert_eq!(theirs, names(&ours), "{proof}");
    assert_eq!(
        proof["against"]["line_width"], proof["line_width"],
        "{proof}"
    );
}

/// The picture of a joined word: the row of pixels through the kashida
/// level, as dark (true) or light.
fn kashida_row(ds: &Path, dir: &Path, text: &str) -> Vec<bool> {
    let png = dir.join(format!("{}.png", text.chars().count()));
    let r = ok(
        ds,
        &[
            "render",
            "text",
            text,
            "--size",
            "64",
            "--out",
            png.to_str().unwrap(),
        ],
    );
    let pixmap = tiny_skia::Pixmap::load_png(&png).unwrap();
    let baseline = r["lines"][0]["baseline_px"].as_f64().unwrap();
    let per_unit = r["px_per_em"].as_f64().unwrap() / 1000.0;
    // The baseline stroke's middle: 40 units up, half the template's pen.
    let row = (baseline - 40.0 * per_unit).round() as u32;
    (0..pixmap.width())
        .map(|x| pixmap.pixel(x, row).unwrap().red() < 128)
        .collect()
}

/// Where the dark stretches of a row start and end.
fn stretches(row: &[bool]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start = None;
    for (x, dark) in row.iter().chain([&false]).enumerate() {
        match (start, dark) {
            (None, true) => start = Some(x),
            (Some(s), false) => {
                out.push((s, x));
                start = None;
            }
            _ => {}
        }
    }
    out
}

#[test]
fn a_joined_word_has_no_gap_at_the_baseline() {
    let dir = tempfile::tempdir().unwrap();
    let ds = arabic_font(dir.path());
    // Four behs join through: one dark stretch along the line, from the
    // final's bowl to the initial's tooth.
    assert_eq!(stretches(&kashida_row(&ds, dir.path(), "بببب")).len(), 1);
    // A word whose letters all join, with every kind of form in it.
    assert_eq!(stretches(&kashida_row(&ds, dir.path(), "تمتلك")).len(), 1);
    // Alef does not join the letter after it, so the row breaks there. This
    // shows that the test can tell a join from a gap.
    assert_eq!(stretches(&kashida_row(&ds, dir.path(), "بابب")).len(), 2);

    // Spacing and kerning the font leave the joins closed. A form's joined
    // side is the join, not white space to adjust, and no joined form is
    // kerned.
    ok(&ds, &["font", "space"]);
    ok(&ds, &["kern", "auto"]);
    let medi = ok(&ds, &["glyph", "measure", "beh.medi"]);
    assert!(medi["left_sidebearing"].as_f64().unwrap() <= 0.0, "{medi}");
    assert!(medi["right_sidebearing"].as_f64().unwrap() <= 0.0, "{medi}");
    for word in ["بببب", "تمتلك"] {
        let laid = ok(&ds, &["layout", word]);
        assert!(
            laid["glyphs"]
                .as_array()
                .unwrap()
                .iter()
                .all(|g| g["kern"] == 0.0),
            "{laid}"
        );
        assert_eq!(
            stretches(&kashida_row(&ds, dir.path(), word)).len(),
            1,
            "{word}"
        );
    }
}
