//! CLI blackbox test: a Devanagari font from `devanagari-basic` can set Hindi.
//! The template adds the whole alphabet on one shared headline. The built
//! font carries the reordering features under both of the script's tags.
//! HarfBuzz (`shape`), Core Text and the layout give the same glyphs in the
//! same places for five words:
//! - नमस्ते (a half form);
//! - क्षत्रिय (two conjuncts and the i-matra before one);
//! - प्रेम (the rakar under its consonant);
//! - कर्म (the reph over its base);
//! - हिंदी (the i-matra moved in front of its consonant and reaching over to
//!   its stem).
//!
//! The test sits below the UI layer because the accessibility tree shows
//! neither how a text engine reads the built font nor the ink of a rendered
//! word.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::collections::{BTreeMap, BTreeSet};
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

/// A font made from `devanagari-basic`, with every placeholder accepted.
fn hindi(dir: &Path) -> PathBuf {
    crate::fixtures::font_into(
        dir,
        &["--family", "Demo", "--template", "devanagari-basic"],
        &[&["glyph", "derive", "--all"]],
    )
}

fn build(ds: &Path) -> (PathBuf, Vec<u8>) {
    let ttf = ds.with_file_name("Demo.ttf");
    ok(ds, &["font", "build", "--out", ttf.to_str().unwrap()]);
    let bytes = std::fs::read(&ttf).unwrap();
    (ttf, bytes)
}

/// Each glyph where a text engine put it: its name, x and y, in font units.
type Line = Vec<(String, f64, f64)>;

fn shaped(font: &Path, text: &str) -> Line {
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

fn laid_out(font: &Path, text: &str) -> Line {
    ok(font, &["layout", text])["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| {
            (
                g["glyph"].as_str().unwrap().to_owned(),
                g["x"].as_f64().unwrap(),
                g["y"].as_f64().unwrap(),
            )
        })
        .collect()
}

/// The glyphs that Core Text places for `text` in the built font, at one
/// point per font unit.
#[cfg(target_os = "macos")]
fn core_text(ttf: &Path, text: &str) -> Line {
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
                g["glyph"].as_str().unwrap().to_owned(),
                g["x"].as_f64().unwrap(),
                g["y"].as_f64().unwrap(),
            )
        })
        .collect()
}

fn names(line: &Line) -> Vec<&str> {
    line.iter().map(|(n, _, _)| n.as_str()).collect()
}

/// Whether two lines are the same glyphs within a hundredth of a unit of
/// each other.
fn same_line(a: &Line, b: &Line) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(p, q)| p.0 == q.0 && (p.1 - q.1).abs() < 0.01 && (p.2 - q.2).abs() < 0.01)
}

/// The glyphs that each test word is drawn with, in the order that they are
/// drawn. `i_matra*` is the i-matra in whichever reach the build picked for it.
const WORDS: [(&str, &[&str]); 5] = [
    ("नमस्ते", &["na", "ma", "sa.half", "ta", "e_matra"]),
    ("क्षत्रिय", &["ka_ssa", "i_matra*", "ta_ra", "ya"]),
    ("प्रेम", &["pa", "ra.below", "e_matra", "ma"]),
    ("कर्म", &["ka", "ma", "ra.reph"]),
    ("हिंदी", &["i_matra*", "ha", "anusvara", "da", "ii_matra"]),
];

fn spelled_as(word: &str, line: &Line, want: &[&str]) {
    let got = names(line);
    assert_eq!(got.len(), want.len(), "{word}: {got:?}");
    for (g, w) in got.iter().zip(want) {
        match w.strip_suffix('*') {
            Some(prefix) => assert!(g.starts_with(prefix), "{word}: {got:?}"),
            None => assert_eq!(g, w, "{word}: {got:?}"),
        }
    }
}

/// Every feature tag that each script entry of a table lists, by script.
fn features_by_script(
    scripts: &ScriptList,
    features: &FeatureList,
) -> BTreeMap<String, BTreeSet<String>> {
    let records = features.feature_records();
    let mut out = BTreeMap::new();
    for record in scripts.script_records() {
        let script = record.script(scripts.offset_data()).unwrap();
        let Some(Ok(system)) = script.default_lang_sys() else {
            continue;
        };
        let tags = system
            .feature_indices()
            .iter()
            .map(|i| records[usize::from(i.get())].feature_tag().to_string())
            .collect();
        out.insert(record.script_tag().to_string(), tags);
    }
    out
}

/// The numbers of an outline's SVG paths, as (x, y) points.
fn points(glyph: &Value) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    for contour in glyph["outline"].as_array().unwrap() {
        let path = contour["path"].as_str().unwrap();
        let numbers: Vec<f64> = path
            .split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-' || c == 'e'))
            .filter_map(|t| t.parse().ok())
            .collect();
        out.extend(numbers.as_chunks::<2>().0.iter().map(|[x, y]| (*x, *y)));
    }
    out
}

fn top_of(glyph: &Value) -> f64 {
    points(glyph).iter().map(|p| p.1).fold(f64::MIN, f64::max)
}

#[test]
fn the_template_seeds_the_whole_alphabet_on_one_headline() {
    let dir = tempfile::tempdir().unwrap();
    let ds = hindi(dir.path());
    // Every consonant क to ह, the nukta letters, the vowels अ to औ, the
    // vowel signs, the virama, the nukta, the digits and the dandas.
    let consonants: String = (0x915..=0x939u32)
        .filter(|c| ![0x929, 0x931, 0x933, 0x934].contains(c))
        .filter_map(char::from_u32)
        .collect();
    assert_eq!(consonants.chars().count(), 33);
    let alphabet = format!(
        "{consonants}\u{929}\u{931}\u{958}\u{959}\u{95A}\u{95B}\u{95C}\u{95D}\u{95E}\u{95F}\
         अआइईउऊऋएऐओऔ\u{93E}\u{93F}\u{940}\u{941}\u{942}\u{943}\u{947}\u{948}\u{94B}\u{94C}\
         \u{902}\u{903}\u{901}\u{94D}\u{93C}०१२३४५६७८९।॥"
    );
    let laid = ok(&ds, &["layout", &alphabet]);
    assert_eq!(laid["missing"], serde_json::json!([]), "{laid}");

    // Every letter hangs from the one headline: the part `headline`, placed
    // across the letter (or across a part of it, as आ is अ and ा). So one
    // edit of the headline reaches them all.
    fn hangs_from_headline(ds: &Path, name: &str) -> bool {
        let shown = ok(ds, &["glyph", "show", name])["glyph"].clone();
        shown["components"].as_array().unwrap().iter().any(|c| {
            let part = c["base"].as_str().unwrap();
            part == "headline" || hangs_from_headline(ds, part)
        })
    }
    let letters = format!("{consonants}अआइईउऊऋएऐओऔ");
    for g in ok(&ds, &["layout", &letters])["glyphs"].as_array().unwrap() {
        let name = g["glyph"].as_str().unwrap();
        assert!(hangs_from_headline(&ds, name), "{name} draws no headline");
    }

    // The half forms that a conjunct is written with, and the common conjuncts.
    for consonant in [
        "ka", "kha", "ga", "gha", "ca", "ja", "jha", "nya", "nna", "ta", "tha", "dha", "na", "pa",
        "pha", "ba", "bha", "ma", "ya", "la", "va", "sha", "ssa", "sa",
    ] {
        let half = format!("{consonant}.half");
        let shown = ok(&ds, &["glyph", "show", &half])["glyph"].clone();
        assert_eq!(
            shown["reordering"],
            serde_json::json!({ "half_form": "half" }),
            "{half}"
        );
    }
    for (conjunct, of) in [
        ("ka_ssa", ["ka", "ssa"]),
        ("ja_nya", ["ja", "nya"]),
        ("ta_ra", ["ta", "ra"]),
        ("sha_ra", ["sha", "ra"]),
        ("da_ya", ["da", "ya"]),
        ("da_dha", ["da", "dha"]),
    ] {
        let shown = ok(&ds, &["glyph", "show", conjunct])["glyph"].clone();
        assert_eq!(
            shown["reordering"],
            serde_json::json!({ "conjunct_of": of }),
            "{conjunct}"
        );
    }
    assert_eq!(
        ok(&ds, &["glyph", "show", "ra.below"])["glyph"]["reordering"],
        serde_json::json!({ "half_form": "below" })
    );
    assert_eq!(
        ok(&ds, &["glyph", "show", "ra.reph"])["glyph"]["reordering"],
        serde_json::json!({ "reph": true })
    );
}

#[test]
fn five_words_shape_alike_in_harfbuzz_core_text_and_the_layout() {
    let dir = tempfile::tempdir().unwrap();
    let ds = hindi(dir.path());
    let (ttf_path, ttf) = build(&ds);

    // The forms ship under both Devanagari tags, and each entry has the same
    // features. One tag is the new specification (`dev2`), which engines
    // prefer, and the other is the old one (`deva`).
    let font = FontRef::new(&ttf).unwrap();
    let gsub = font.gsub().unwrap();
    let gsub = features_by_script(&gsub.script_list().unwrap(), &gsub.feature_list().unwrap());
    let gpos = font.gpos().unwrap();
    let gpos = features_by_script(&gpos.script_list().unwrap(), &gpos.feature_list().unwrap());
    for (table, entries, wanted) in [
        (
            "GSUB",
            &gsub,
            &["nukt", "akhn", "rphf", "blwf", "half", "pres"][..],
        ),
        ("GPOS", &gpos, &["abvm", "blwm"][..]),
    ] {
        let (Some(new), Some(old)) = (entries.get("dev2"), entries.get("deva")) else {
            panic!("{table}: no dev2 or deva entry in {entries:?}");
        };
        assert_eq!(new, old, "{table}: dev2 and deva apply different features");
        for tag in wanted {
            assert!(new.contains(*tag), "{table}: no {tag} in {new:?}");
        }
    }

    for (word, want) in WORDS {
        let line = shaped(&ds, word);
        spelled_as(word, &line, want);
        let laid = laid_out(&ds, word);
        assert!(
            same_line(&line, &laid),
            "{word}: HarfBuzz {line:?}, the layout {laid:?}"
        );
        #[cfg(target_os = "macos")]
        {
            let ct = core_text(&ttf_path, word);
            assert!(
                same_line(&ct, &laid),
                "{word}: Core Text {ct:?}, the layout {laid:?}"
            );
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = ttf_path;

    // A nukta letter gives the same glyph whether it is typed whole or as
    // its consonant and nukta.
    for typed in ["\u{958}", "\u{915}\u{93C}"] {
        assert_eq!(names(&shaped(&ds, typed)), ["qa"], "{typed:?}");
        assert_eq!(names(&laid_out(&ds, typed)), ["qa"], "{typed:?}");
    }
}

#[test]
fn the_i_matra_stands_before_its_consonant_and_reaches_its_stem() {
    let dir = tempfile::tempdir().unwrap();
    let ds = hindi(dir.path());
    let show = |name: &str| ok(&ds, &["glyph", "show", name])["glyph"].clone();
    // The i-matra is typed after its consonant (or its cluster) and drawn
    // before it. The hook over the headline ends on the stem of the letter
    // that it belongs to. That is where the letter takes a vowel sign above
    // (its `top` anchor).
    for (word, base) in [
        ("हिंदी", "ha"),
        ("कि", "ka"),
        ("रि", "ra"),
        ("क्षत्रिय", "ta_ra"),
        ("स्ति", "ta"),
        ("मि", "ma"),
    ] {
        let line = shaped(&ds, word);
        let matra = line
            .iter()
            .position(|(n, _, _)| n.starts_with("i_matra"))
            .unwrap_or_else(|| panic!("{word}: no i-matra in {line:?}"));
        let at = line
            .iter()
            .position(|(n, _, _)| n == base)
            .unwrap_or_else(|| panic!("{word}: no {base} in {line:?}"));
        assert!(
            matra < at,
            "{word}: the i-matra comes after {base}: {line:?}"
        );

        let sign = show(&line[matra].0);
        let pen = sign["effective_pen"]["width"].as_f64().unwrap();
        let ink_right = points(&sign).iter().map(|p| p.0).fold(f64::MIN, f64::max);
        let hook_ends = line[matra].1 + ink_right - pen / 2.0;
        let stem = show(base)["anchors"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["name"] == "top")
            .map(|a| a["x"].as_f64().unwrap())
            .unwrap_or_else(|| panic!("{base} offers no top anchor"));
        let stem = line[at].1 + stem;
        assert!(
            (hook_ends - stem).abs() <= 90.0,
            "{word}: {} ends at {hook_ends}, {base}'s stem is at {stem}",
            line[matra].0
        );
    }
}

#[test]
fn the_reph_sits_over_its_base() {
    let dir = tempfile::tempdir().unwrap();
    let ds = hindi(dir.path());
    // कर्म is ka, then ra + virama + ma. The ra and virama become the reph,
    // which is drawn last, on ma's top, above the headline.
    let line = shaped(&ds, "कर्म");
    assert_eq!(names(&line), ["ka", "ma", "ra.reph"], "{line:?}");
    let show = |name: &str| ok(&ds, &["glyph", "show", name])["glyph"].clone();
    let anchor = |glyph: &Value, name: &str| {
        glyph["anchors"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["name"] == name)
            .map(|a| (a["x"].as_f64().unwrap(), a["y"].as_f64().unwrap()))
            .unwrap_or_else(|| panic!("{} has no {name} anchor", glyph["name"]))
    };
    let (ma, reph) = (show("ma"), show("ra.reph"));
    let (top_x, top_y) = anchor(&ma, "top");
    let (own_x, own_y) = anchor(&reph, "_top");
    assert!(
        (line[2].1 - (line[1].1 + top_x - own_x)).abs() < 0.01,
        "{line:?}"
    );
    assert!((line[2].2 - (top_y - own_y)).abs() < 0.01, "{line:?}");
    let lowest = points(&reph).iter().map(|p| p.1).fold(f64::MAX, f64::min);
    assert!(
        line[2].2 + lowest >= 500.0,
        "the reph reaches down to {} into the letter",
        line[2].2 + lowest
    );
    assert!(same_line(&line, &laid_out(&ds, "कर्म")));
}

/// Whether the ink runs unbroken from its first inked pixel to its last, in
/// the row of the picture that holds the most ink.
fn headline_unbroken(png: &Path) -> (bool, u32) {
    let img = image::open(png).unwrap().to_luma8();
    let inked = |x: u32, y: u32| img.get_pixel(x, y)[0] < 160;
    let row = (0..img.height())
        .max_by_key(|&y| (0..img.width()).filter(|&x| inked(x, y)).count())
        .unwrap();
    let xs: Vec<u32> = (0..img.width()).filter(|&x| inked(x, row)).collect();
    let (first, last) = (xs[0], xs[xs.len() - 1]);
    (xs.len() as u32 == last - first + 1, last - first + 1)
}

#[test]
fn the_headline_runs_unbroken_across_a_word() {
    let dir = tempfile::tempdir().unwrap();
    let ds = hindi(dir.path());
    for word in ["नमस्ते", "कमल", "प्रेम"] {
        for size in ["32", "16"] {
            let png = dir.path().join(format!("{size}.png"));
            ok(
                &ds,
                &[
                    "render",
                    "text",
                    word,
                    "--size",
                    size,
                    "--out",
                    png.to_str().unwrap(),
                ],
            );
            let (unbroken, length) = headline_unbroken(&png);
            assert!(unbroken, "{word} at {size} px: the headline has a gap");
            // The headline spans the word, not one letter.
            let px: f64 = size.parse().unwrap();
            let advance: f64 = ok(&ds, &["layout", word])["width"].as_f64().unwrap();
            assert!(
                f64::from(length) >= advance / 1000.0 * px * 0.8,
                "{word} at {size} px: a headline of {length} px under a word {} px wide",
                advance / 1000.0 * px
            );
        }
    }
}

#[test]
fn editing_the_headline_part_reaches_every_letter() {
    let dir = tempfile::tempdir().unwrap();
    let ds = hindi(dir.path());
    let letters = ["ka", "na", "ma", "sa.half", "ka_ssa", "deva_a", "aa_matra"];
    let before: Vec<f64> = letters
        .iter()
        .map(|n| top_of(&ok(&ds, &["glyph", "show", n])["glyph"]))
        .collect();
    let digit = ok(&ds, &["glyph", "show", "deva_one"])["glyph"]["outline"].clone();
    // Raise the headline by 30 units: one edit, one part.
    let headline = ok(&ds, &["glyph", "show", "headline"])["glyph"]["strokes"].clone();
    let mut strokes = headline.as_array().unwrap().clone();
    for stroke in &mut strokes {
        let path = stroke["skeleton"].as_str().unwrap().replace("600", "630");
        stroke["skeleton"] = Value::String(path);
    }
    let strokes = Value::Array(strokes).to_string();
    ok(
        &ds,
        &["glyph", "set-skeleton", "headline", "--strokes", &strokes],
    );
    for (name, was) in letters.iter().zip(before) {
        let now = top_of(&ok(&ds, &["glyph", "show", name])["glyph"]);
        assert!(
            (now - was - 30.0).abs() < 0.5,
            "{name}: the top of its ink went from {was} to {now}"
        );
    }
    // A digit does not hang from the headline, and stays as it was.
    assert_eq!(
        ok(&ds, &["glyph", "show", "deva_one"])["glyph"]["outline"],
        digit
    );
}

/// A stand-in for `loveletter-ocr` that reads every picture as नमस्ते when
/// asked for Hindi and as `minimum` otherwise. With it, the test sees which
/// language each picture is read in and which words are set, without a
/// recogniser.
#[cfg(unix)]
fn stand_in_reader(dir: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let script = dir.join("stand-in-reader.sh");
    std::fs::write(
        &script,
        r#"#!/bin/sh
languages=""
pictures=""
while [ $# -gt 0 ]; do
  case "$1" in
    --languages) languages="$2"; shift 2 ;;
    --timeout) shift 2 ;;
    *) pictures="$pictures
$1"; shift ;;
  esac
done
case "$languages" in
  hi*) word="नमस्ते" ;;
  *) word="minimum" ;;
esac
IFS='
'
for picture in $pictures; do
  [ -r "$picture" ] || { echo "the file could not be read" >&2; exit 1; }
  printf '{"width":100,"height":20,"lines":[{"text":"%s","box":[0,0,100,20]}]}
' "$word"
done
"#,
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    script
}

/// `font legibility` reads a Devanagari font in Hindi (`hi-IN`, which the
/// reader on Linux turns into Tesseract's `hin`). It sets and reads the
/// built-in Hindi words. The letters that differ by one stroke (घ ध, म भ)
/// stand side by side.
#[cfg(unix)]
#[test]
fn a_devanagari_font_is_read_as_hindi() {
    let dir = tempfile::tempdir().unwrap();
    let ds = hindi(dir.path());
    let reader = stand_in_reader(dir.path());
    let out = loveletter()
        .env("LOVELETTER_OCR", &reader)
        .arg("--font")
        .arg(&ds)
        .args(["font", "legibility", "--size", "16"])
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
    assert_eq!(v["ok"], true, "{v}");
    let l = &v["result"];
    assert_eq!(l["languages"], serde_json::json!(["hi-IN"]), "{l}");
    let misread: Vec<&str> = l["misread"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["word"].as_str().unwrap())
        .collect();
    // The stand-in reads every picture as नमस्ते, so only that word reads as
    // written.
    assert!(!misread.contains(&"नमस्ते"), "{l}");
    for word in ["हिंदी", "क्षत्रिय", "प्रेम", "कर्म"] {
        assert!(misread.contains(&word), "{word} was not read: {l}");
    }
    assert!(l["words_tested"].as_u64().unwrap() >= 15, "{l}");
    // A misread word names the glyph that drew each letter, including the
    // i-matra drawn before its consonant.
    let hindi = l["misread"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["word"] == "हिंदी")
        .unwrap();
    let glyphs = &hindi["faults"][0]["glyphs"];
    assert_eq!(glyphs[0], "ha", "{hindi}");
    assert!(
        glyphs[1].as_str().unwrap().starts_with("i_matra"),
        "{hindi}"
    );
    let sets: Vec<&str> = l["confusables"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["characters"].as_str().unwrap())
        .collect();
    assert!(sets.contains(&"घध") && sets.contains(&"मभ"), "{sets:?}");
}

/// The runs of ink along the headline of `text`, set alone at 100 px. The
/// headline is the row 600 units over the baseline, where every letter's
/// headline runs.
fn headline_runs(ds: &Path, dir: &Path, text: &str) -> Vec<(u32, u32)> {
    let png = dir.join("headline.png");
    let r = ok(
        ds,
        &[
            "render",
            "text",
            text,
            "--size",
            "100",
            "--out",
            png.to_str().unwrap(),
        ],
    );
    let baseline = r["lines"][0]["baseline_px"].as_f64().unwrap();
    let img = image::open(&png).unwrap().to_luma8();
    let row = (baseline - 60.0).round() as u32;
    let mut runs: Vec<(u32, u32)> = Vec::new();
    for x in 0..img.width() {
        if img.get_pixel(x, row)[0] >= 160 {
            continue;
        }
        match runs.last_mut() {
            Some(run) if run.1 + 1 == x => run.1 = x,
            _ => runs.push((x, x)),
        }
    }
    runs
}

/// The letters that a reader took for their neighbours are now drawn apart:
/// - थ ध भ break their headline over the left part (घ म य run it whole);
/// - न's arm turns down, where च hangs its bowl from a bar of its own;
/// - र curls its neck into the leg instead of standing on a left stem.
///
/// HarfBuzz and the layout give the same glyphs in the same places for each
/// word that these letters spell.
#[test]
fn the_letters_told_apart_by_one_stroke_are_drawn_apart_and_spell_their_words() {
    let dir = tempfile::tempdir().unwrap();
    let ds = hindi(dir.path());

    for broken in ["थ", "ध", "भ"] {
        let runs = headline_runs(&ds, dir.path(), broken);
        assert_eq!(
            runs.len(),
            2,
            "{broken}: the headline breaks once: {runs:?}"
        );
        assert!(
            runs[1].0 - runs[0].1 >= 5,
            "{broken}: a gap a reader sees at 100 px: {runs:?}"
        );
    }
    for whole in ["घ", "म", "य"] {
        let runs = headline_runs(&ds, dir.path(), whole);
        assert_eq!(runs.len(), 1, "{whole}: the headline runs whole: {runs:?}");
    }

    // न: below the headline, the left part has ink only under its arm;
    // च: a bar of its own at the left, over its bowl.
    let left_ink = |glyph: &str, x_max: f64, y: (f64, f64)| -> bool {
        let g = ok(&ds, &["glyph", "show", glyph])["glyph"].clone();
        points(&g)
            .iter()
            .any(|&(px, py)| px < x_max && py > y.0 && py < y.1)
    };
    assert!(left_ink("na", 140.0, (150.0, 280.0)), "न's arm turns down");
    assert!(
        !left_ink("na", 300.0, (400.0, 540.0)),
        "न's arm never turns up"
    );
    assert!(left_ink("ca", 100.0, (370.0, 470.0)), "च hangs from a bar");
    // र: the neck hangs at the right of the letter, the leg starts at its left.
    let ra = ok(&ds, &["glyph", "show", "ra"])["glyph"].clone();
    let neck = ra["strokes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == "neck")
        .unwrap()["skeleton"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(neck.starts_with("M 265 600"), "{neck}");

    for (word, want) in [
        ("खाना", &["kha", "aa_matra", "na", "aa_matra"][..]),
        ("थाली", &["tha", "aa_matra", "la", "ii_matra"]),
        ("धर्म", &["dha", "ma", "ra.reph"]),
        ("भाई", &["bha", "aa_matra", "deva_ii"]),
        ("हाथ", &["ha", "aa_matra", "tha"]),
        ("ऋषि", &["deva_vocalic_r", "i_matra*", "ssa"]),
        ("एक", &["deva_e", "ka"]),
        ("इसमें", &["deva_i", "sa", "ma", "e_matra", "anusvara"]),
        ("नाच", &["na", "aa_matra", "ca"]),
        ("रात", &["ra", "aa_matra", "ta"]),
        ("डॉक्टर", &["dda", "candra_o_matra", "ka.half", "tta", "ra"]),
        ("ऑफ़िस", &["deva_candra_o", "i_matra*", "fa", "sa"]),
        (
            "१४५७",
            &["deva_one", "deva_four", "deva_five", "deva_seven"],
        ),
    ] {
        let line = shaped(&ds, word);
        spelled_as(word, &line, want);
        assert!(same_line(&line, &laid_out(&ds, word)), "{word}");
    }
}

/// The reference that the redrawn letters are compared against: a built
/// Devanagari font. It is the `devanagari-basic` template as it was before
/// the weak letters (ख न थ र and the one-stroke pairs घ ध, म भ) were redrawn
/// in 610fbd3. These are the drawings that the redraw replaced, built once
/// with `font build` and kept as a fixture. So the bar for the redrawn
/// letters is the reference's own reading through the same Tesseract path.
/// It is not an absolute "every letter reads right", which Tesseract's Hindi
/// model cannot meet for these letters: it takes ध for घ in धन/धर्म,
/// whoever drew them.
#[cfg(target_os = "linux")]
#[test]
fn on_linux_the_redrawn_letters_read_alone_and_in_words() {
    let dir = tempfile::tempdir().unwrap();
    let ds = hindi(dir.path());
    let reference =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/devanagari_reference.ttf");
    if !reference.is_file() {
        eprintln!(
            "skipped: no reference Devanagari font at {}",
            reference.display()
        );
        return;
    }
    let words = [
        "खाना",
        "थाली",
        "भारत",
        "ऋषि",
        "एक",
        "इसमें",
        "नाच",
        "चना",
        "नमक",
        "हाथ",
        "भाई",
        "रात",
    ];
    let mut args = vec!["font", "legibility", "--languages", "hi-IN", "--words"];
    args.extend(words);
    args.extend(["--against", reference.to_str().unwrap()]);
    let out = loveletter()
        .arg("--font")
        .arg(&ds)
        .args(&args)
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
    if v["ok"] != true {
        let said = v["error"].to_string();
        assert!(said.contains("esseract"), "{v}");
        eprintln!("skipped: no Tesseract Hindi here: {said}");
        return;
    }
    let l = &v["result"];
    let against = &l["against"];
    // Both fonts were read on the same words. The reference draws no ink for
    // a few combining marks, so it is tried on at most as many letters.
    assert_eq!(against["words_tested"], l["words_tested"], "{l}");
    assert!(
        against["characters"]["characters_tested"].as_u64().unwrap()
            <= l["characters"]["characters_tested"].as_u64().unwrap(),
        "{l}"
    );
    // The redrawn letters score at or above the reference in three ways: each
    // letter read alone (the honest test), the letters in the words, and the
    // words.
    for (what, ours, theirs) in [
        (
            "letters alone",
            &l["characters"]["score"],
            &against["characters"]["score"],
        ),
        (
            "letters in words",
            &l["letter_score"],
            &against["letter_score"],
        ),
        ("words", &l["score"], &against["score"]),
    ] {
        assert!(
            ours.as_f64().unwrap() >= theirs.as_f64().unwrap(),
            "{what}: {ours} against the reference's {theirs}: {l}"
        );
    }
}
