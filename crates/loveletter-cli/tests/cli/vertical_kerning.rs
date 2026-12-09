//! CLI blackbox tests: vertical kerning.
//!
//! `kern auto --vertical` kerns the pairs that a column of kana sets, top to
//! bottom. It uses the kerning measure turned a quarter turn, in the cells
//! that proportional setting gives the glyphs. The build writes the table as
//! `vkrn`, and HarfBuzz applies it when asked. `layout --vertical` and
//! `render text --vertical` set a column with it.
//!
//! Two marks of punctuation are never paired, and a line's kerning is not
//! touched. `font vertical off` removes the table together with the forms.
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

fn run(font: &Path, args: &[&str]) -> Value {
    let out = loveletter()
        .arg("--font")
        .arg(font)
        .args(args)
        .output()
        .unwrap();
    serde_json::from_slice(&out.stdout).expect("stdout is one JSON document")
}

fn ok(font: &Path, args: &[&str]) -> Value {
    let v = run(font, args);
    assert!(v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

/// A kana font, as `font new` seeds it.
fn kana(dir: &Path) -> PathBuf {
    crate::fixtures::font_into(dir, &["--family", "Demo", "--template", "kana-basic"], &[])
}

fn gpos_features(bytes: &[u8]) -> Vec<String> {
    let font = FontRef::new(bytes).unwrap();
    let gpos = font.gpos().expect("the build carries GPOS");
    let list = gpos.feature_list().unwrap();
    list.feature_records()
        .iter()
        .map(|r| r.feature_tag().to_string())
        .collect()
}

/// The formats of the pair positionings that make up `vkrn`: 1 for glyph
/// pairs, 2 for class pairs.
fn vkrn_formats(bytes: &[u8]) -> Vec<u16> {
    use read_fonts::tables::gpos::{PairPos, PositionLookup, PositionSubtables};
    let font = FontRef::new(bytes).unwrap();
    let gpos = font.gpos().unwrap();
    let list = gpos.feature_list().unwrap();
    let lookups = gpos.lookup_list().unwrap();
    let mut formats = Vec::new();
    for record in list.feature_records() {
        if record.feature_tag() != "vkrn" {
            continue;
        }
        let feature = record.feature(list.offset_data()).unwrap();
        for index in feature.lookup_list_indices() {
            let lookup: PositionLookup = lookups.lookups().get(index.get() as usize).unwrap();
            let Ok(PositionSubtables::Pair(subtables)) = lookup.subtables() else {
                continue;
            };
            for sub in subtables.iter() {
                formats.push(match sub.unwrap() {
                    PairPos::Format1(_) => 1,
                    PairPos::Format2(_) => 2,
                    PairPos::Format3(_) => 3,
                    PairPos::Format4(_) => 4,
                });
            }
        }
    }
    formats
}

/// A column laid out: `(glyph, top of its cell, kern above it)` and how far
/// it runs.
fn column(font: &Path, text: &str) -> (Vec<(String, f64, f64)>, f64) {
    let v = ok(font, &["layout", text, "--vertical"]);
    let glyphs = v["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| {
            (
                g["glyph"].as_str().unwrap().to_owned(),
                g["y"].as_f64().unwrap(),
                g["vertical_kern"].as_f64().unwrap(),
            )
        })
        .collect();
    (glyphs, v["length"].as_f64().unwrap())
}

/// The column that HarfBuzz sets with the built font: each glyph's
/// `y_advance`, and how far the column runs.
fn shaped(font: &Path, text: &str, features: &str) -> (Vec<(String, i64)>, i64) {
    let mut args = vec!["shape", text, "--vertical"];
    if !features.is_empty() {
        args.extend(["--features", features]);
    }
    let v = ok(font, &args);
    let glyphs = v["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| {
            (
                g["glyph"].as_str().unwrap().to_owned(),
                g["y_advance"].as_i64().unwrap(),
            )
        })
        .collect();
    (glyphs, v["length"].as_i64().unwrap())
}

/// The character that a glyph name of the kana template stands for.
fn char_of(name: &str) -> char {
    let hex = name.trim_start_matches("uni").split('.').next().unwrap();
    char::from_u32(u32::from_str_radix(hex, 16).unwrap()).unwrap()
}

#[test]
fn kern_auto_vertical_kerns_the_pairs_a_column_sets_and_builds_vkrn() {
    let dir = tempfile::tempdir().unwrap();
    let font = kana(dir.path());

    // A font that is not set vertically has no column to kern. The command
    // refuses and names the next step.
    let refused = run(&font, &["kern", "auto", "--vertical"]);
    assert_eq!(refused["ok"], false, "{refused}");
    assert_eq!(refused["error"]["code"], "validation", "{refused}");
    assert!(
        refused["error"]["hint"]
            .as_str()
            .unwrap()
            .contains("font vertical on"),
        "{refused}"
    );
    // The flags for a line do not mix with `--vertical`.
    let mixed = run(&font, &["kern", "auto", "--vertical", "--pairs", "あい"]);
    assert_eq!(mixed["error"]["code"], "usage", "{mixed}");

    ok(&font, &["font", "vertical", "on"]);
    let line_pairs = ok(&font, &["kern", "list"]);
    let kerned = ok(&font, &["kern", "auto", "--vertical"]);
    assert_eq!(kerned["changed"], true, "{kerned}");
    assert!(kerned["kerned"].as_u64().unwrap() > 100, "{kerned}");
    assert!(
        kerned["kerned"].as_u64() < kerned["measured"].as_u64(),
        "{kerned}"
    );
    // Every kern closes the pair up, by no more than the measure allows.
    let strongest = kerned["strongest"].as_array().unwrap();
    assert!(!strongest.is_empty(), "{kerned}");
    for pair in strongest {
        let kern = pair[2].as_f64().unwrap();
        assert!((-300.0..0.0).contains(&kern), "{kerned}");
    }
    // A line's kerning is not touched.
    assert_eq!(ok(&font, &["kern", "list"]), line_pairs);
    // A second run changes nothing.
    let again = ok(&font, &["kern", "auto", "--vertical"]);
    assert_eq!(again["changed"], false, "{again}");

    // Set the strongest pair in a column. The glyph below moves up by the
    // kern. Two marks of punctuation are never paired.
    let upper = strongest[0][0].as_str().unwrap();
    let lower = strongest[0][1].as_str().unwrap();
    let kern = strongest[0][2].as_f64().unwrap();
    let text: String = [char_of(upper), char_of(lower), '。', '」']
        .iter()
        .collect();
    let (cells, length) = column(&font, &text);
    assert_eq!(cells[0].0, upper, "{cells:?}");
    assert_eq!(cells[1].0, lower, "{cells:?}");
    assert_eq!(cells[1].2, kern, "{cells:?}");
    assert_eq!(cells[1].1, -1000.0 - kern, "{cells:?}");
    assert_eq!(cells[3].2, 0.0, "two marks: {cells:?}");
    assert_eq!(cells[3].0, "uni300D.vert", "{cells:?}");
    let kerns: f64 = cells.iter().map(|c| c.2).sum();
    assert_eq!(length, 4000.0 + kerns, "{cells:?}");

    // The build writes `vkrn`. HarfBuzz applies it only when asked, and then
    // sets the column as the layout does.
    let ttf = dir.path().join("demo.ttf");
    ok(&font, &["font", "build", "--out", ttf.to_str().unwrap()]);
    let bytes = std::fs::read(&ttf).unwrap();
    let features = gpos_features(&bytes);
    assert!(features.iter().any(|f| f == "vkrn"), "{features:?}");
    // Pairs that share values are written as classes, the same way that
    // `kern` writes the pairs of a line.
    let formats = vkrn_formats(&bytes);
    assert!(formats.contains(&2), "{formats:?}");
    let (plain, plain_length) = shaped(&font, &text, "");
    assert_eq!(plain_length, 4000, "{plain:?}");
    let (with, with_length) = shaped(&font, &text, "vkrn");
    assert_eq!(with[0].1, -1000 - kern as i64, "{with:?}");
    assert_eq!(with_length as f64, length, "{with:?}");

    // `render text --vertical` sets the same column.
    let png = dir.path().join("column.png");
    let rendered = ok(
        &font,
        &[
            "render",
            "text",
            &text,
            "--vertical",
            "--out",
            png.to_str().unwrap(),
            "--size",
            "48",
        ],
    );
    assert_eq!(rendered["lines"][0]["length"], length, "{rendered}");

    // Each way takes one undo step. `font vertical off` removes the table
    // together with the forms that it names.
    let history = ok(&font, &["history"]);
    let latest = history["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["applied"] == true)
        .unwrap();
    assert_eq!(latest["summary"], "kern vertically by measure", "{history}");
    ok(&font, &["undo", "--id", &latest["id"].to_string()]);
    assert_eq!(column(&font, &text).1, 4000.0);
    let id = ok(&font, &["history"])["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["applied"] == false)
        .unwrap()["id"]
        .to_string();
    ok(&font, &["redo", "--id", &id]);
    assert_eq!(column(&font, &text).1, length);
    ok(&font, &["font", "vertical", "off"]);
    let (cells, length) = column(&font, &text);
    assert!(cells.iter().all(|c| c.2 == 0.0), "{cells:?}");
    assert_eq!(length, 4000.0);
}

/// Every column pair that the font holds: `(upper, lower) -> (value, by hand)`.
fn vertical_pairs(font: &Path) -> std::collections::BTreeMap<(String, String), (f64, bool)> {
    ok(font, &["kern", "list", "--vertical"])["pairs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            (
                (
                    p["upper"].as_str().unwrap().to_owned(),
                    p["lower"].as_str().unwrap().to_owned(),
                ),
                (p["value"].as_f64().unwrap(), p["by_hand"] == true),
            )
        })
        .collect()
}

/// The newest applied change's history id and summary.
fn latest(font: &Path) -> (String, String) {
    let history = ok(font, &["history"]);
    let entry = history["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["applied"] == true)
        .unwrap()
        .clone();
    (
        entry["id"].to_string(),
        entry["summary"].as_str().unwrap().to_owned(),
    )
}

#[test]
fn vertical_kerns_follow_the_drawings_and_keep_the_pairs_set_by_hand() {
    let dir = tempfile::tempdir().unwrap();
    let font = kana(dir.path());

    // A column pair set by hand needs a column.
    let refused = run(&font, &["kern", "set", "ア", "イ", "-70", "--vertical"]);
    assert_eq!(refused["error"]["code"], "validation", "{refused}");
    ok(&font, &["font", "vertical", "on"]);
    ok(&font, &["kern", "auto", "--vertical"]);
    let measured = vertical_pairs(&font);
    let listed = ok(&font, &["kern", "list", "--vertical"]);
    assert_eq!(listed["follows"], true, "{listed}");

    // A pair set by hand can be named by its characters, and the command
    // uses the column's glyphs for them. The column that the pair sets gets
    // a different layout stamp from the one before.
    let column_before = ok(&font, &["layout", "アイ", "--vertical"]);
    let set = ok(&font, &["kern", "set", "ア", "イ", "-70", "--vertical"]);
    assert_eq!(set["upper"], "uni30A2", "{set}");
    assert_eq!(set["lower"], "uni30A4", "{set}");
    let got = ok(&font, &["kern", "get", "uni30A2", "uni30A4", "--vertical"]);
    assert_eq!(got["value"], -70.0, "{got}");
    assert_eq!(got["by_hand"], true, "{got}");
    let column = ok(&font, &["layout", "アイ", "--vertical"]);
    assert_eq!(column["glyphs"][1]["vertical_kern"], -70.0, "{column}");
    assert_eq!(column["vertical_pairs"], 1, "{column}");
    assert_ne!(
        column["layout_sha"], column_before["layout_sha"],
        "{column}"
    );
    // The line's layout of the same text is not the column's.
    let line = ok(&font, &["layout", "アイ"]);
    assert_ne!(line["layout_sha"], column["layout_sha"], "{line}");

    // `kern auto --vertical` keeps the hand pair and reports that it did.
    let again = ok(&font, &["kern", "auto", "--vertical"]);
    assert_eq!(again["kept"], 1, "{again}");
    assert_eq!(again["changed"], false, "{again}");
    let hand = ("uni30A2".to_owned(), "uni30A4".to_owned());
    assert_eq!(vertical_pairs(&font)[&hand], (-70.0, true));

    // Redrawing フ measures its pairs again in the same change. It also
    // measures the pairs of the glyphs that are drawn on it (ブ, プ). No other
    // pair moves, and the hand pair stays.
    let before = vertical_pairs(&font);
    let stroke = ok(&font, &["glyph", "show", "uni30D5"])["glyph"]["strokes"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    ok(
        &font,
        &["glyph", "delete-stroke", "uni30D5", "--stroke", &stroke],
    );
    let after = vertical_pairs(&font);
    let moved: Vec<_> = before
        .keys()
        .chain(after.keys())
        .filter(|k| before.get(*k) != after.get(*k))
        .collect();
    assert!(!moved.is_empty(), "the redrawn glyph's pairs moved");
    let redrawn = ["uni30D5", "uni30D6", "uni30D7"];
    for (upper, lower) in &moved {
        assert!(
            redrawn.contains(&upper.as_str()) || redrawn.contains(&lower.as_str()),
            "{upper} over {lower} moved"
        );
    }
    assert_eq!(after[&hand], (-70.0, true));
    // This is one change, and undo takes it back exactly.
    let (id, summary) = latest(&font);
    assert!(summary.starts_with("edit strokes of uni30D5"), "{summary}");
    ok(&font, &["undo", "--id", &id]);
    assert_eq!(vertical_pairs(&font), before);

    // Once cleared, the hand pair takes the measured value again.
    let cleared = ok(&font, &["kern", "delete", "ア", "イ", "--vertical"]);
    assert_eq!(cleared["cleared"], "handed_back", "{cleared}");
    assert_eq!(cleared["by_hand"], false, "{cleared}");
    assert_eq!(vertical_pairs(&font), measured);

    // A measured pair that is cleared stays at 0 by hand, and `kern auto`
    // keeps it there. Cleared a second time, it takes the measured value again.
    let (pair, _) = measured.iter().next().unwrap();
    let held = ok(&font, &["kern", "delete", &pair.0, &pair.1, "--vertical"]);
    assert_eq!(held["cleared"], "held_at_zero", "{held}");
    assert_eq!(vertical_pairs(&font)[pair], (0.0, true));
    assert_eq!(ok(&font, &["kern", "auto", "--vertical"])["kept"], 1);
    assert_eq!(vertical_pairs(&font)[pair], (0.0, true));
    ok(&font, &["kern", "delete", &pair.0, &pair.1, "--vertical"]);
    assert_eq!(vertical_pairs(&font), measured);

    // A pair the column does not kern has nothing to clear.
    let nothing = ok(&font, &["kern", "delete", "ア", "ア", "--vertical"]);
    assert_eq!(nothing["reply"], "unchanged", "{nothing}");
}
