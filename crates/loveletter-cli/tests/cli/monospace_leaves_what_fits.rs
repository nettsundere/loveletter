//! CLI e2e: the monospace fit moves only what does not stand on the cell.
//! `font set-monospace` at the width that the font already has changes
//! nothing: a letter that a person widened inside its cell and a coding
//! ligature that a person packed by hand stay as they are. A glyph that is
//! wider than the cell is still narrowed. `font add-template` in a monospace
//! font puts each glyph that it adds on the cell, in one undo step. The apps
//! run the same two changes, so the blackbox UI layer would only repeat the
//! numbers.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use assert_cmd::Command;
use serde_json::Value;

const CELL: f64 = 600.0;

fn config_dir() -> &'static Path {
    static DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    DIR.get_or_init(|| tempfile::tempdir().expect("temp config dir"))
        .path()
}

fn loveletter() -> Command {
    let mut cmd = Command::cargo_bin("loveletter").expect("binary built by cargo test");
    cmd.env("LOVELETTER_CONFIG_DIR", config_dir());
    cmd
}

fn ok(font: &Path, args: &[&str]) -> Value {
    let out = loveletter()
        .arg("--font")
        .arg(font)
        .args(args)
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["ok"], true, "{args:?}: {v}");
    v["result"].clone()
}

/// A monospace Latin font with its letters drawn, the coding ligatures and
/// a ligature of a word on the grid.
fn code_font() -> (tempfile::TempDir, PathBuf) {
    crate::fixtures::font(
        &[
            "--family",
            "Mono",
            "--template",
            "latin-basic",
            "--monospace",
            "600",
        ],
        &[
            &["glyph", "derive", "--all"],
            &["font", "add-code-ligatures"],
            &[
                "glyph",
                "new",
                "return.kw",
                "--ligature-of",
                "r,e,t,u,r,n",
                "--whole-word",
            ],
        ],
    )
}

/// The record of every glyph of the font as `glyph show --all` gives it, by
/// name. What the reply says beside the record (which glyphs use this one)
/// is left out: a new glyph that is built on a letter changes that list.
fn glyphs(ds: &Path) -> BTreeMap<String, Value> {
    ok(ds, &["glyph", "show", "--all"])["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| {
            let glyph = g["glyph"].clone();
            (glyph["name"].as_str().unwrap().to_owned(), glyph)
        })
        .collect()
}

/// The names of the glyphs that differ between two readings of a font.
fn moved(before: &BTreeMap<String, Value>, after: &BTreeMap<String, Value>) -> Vec<String> {
    let mut names: Vec<String> = before
        .iter()
        .filter(|(name, glyph)| after.get(*name) != Some(glyph))
        .map(|(name, _)| name.clone())
        .collect();
    names.extend(after.keys().filter(|n| !before.contains_key(*n)).cloned());
    names
}

/// The left and the right edge of a glyph's ink, and its advance.
fn ink(ds: &Path, glyph: &str) -> (f64, f64, f64) {
    let m = ok(ds, &["glyph", "measure", glyph]);
    (
        m["bbox"][0].as_f64().unwrap(),
        m["bbox"][2].as_f64().unwrap(),
        m["advance"].as_f64().unwrap(),
    )
}

fn latest_change(ds: &Path) -> String {
    ok(ds, &["history"])["entries"][0]["id"].to_string()
}

#[test]
fn the_width_that_the_font_has_changes_nothing() {
    let (_dir, ds) = code_font();
    let before = glyphs(&ds);
    for run in ["first", "second"] {
        let reply = ok(&ds, &["font", "set-monospace", "--advance", "600"]);
        assert_eq!(reply["glyphs"], serde_json::json!([]), "the {run} run");
        assert_eq!(
            moved(&before, &glyphs(&ds)),
            Vec::<String>::new(),
            "the {run} run"
        );
    }
}

#[test]
fn a_letter_set_by_hand_inside_its_cell_stays_as_set() {
    let (_dir, ds) = code_font();
    // A person widens `o` past the room that the fit leaves a letter (the
    // cell less a pen width), and narrows `m`. Both stay inside the cell.
    ok(&ds, &["glyph", "transform", "o", "--scale-x", "1.12"]);
    ok(&ds, &["glyph", "transform", "m", "--scale-x", "0.8"]);
    let (left, right, advance) = ink(&ds, "o");
    assert_eq!(advance, CELL);
    assert!(
        right - left > 540.0 && left >= 0.0 && right <= CELL,
        "o is wide and inside its cell: {left}..{right}"
    );
    let before = glyphs(&ds);

    ok(&ds, &["font", "set-monospace", "--advance", "600"]);
    assert_eq!(moved(&before, &glyphs(&ds)), Vec::<String>::new());
    assert_eq!(ink(&ds, "o"), (left, right, CELL));
}

#[test]
fn a_coding_ligature_packed_by_hand_keeps_its_ink() {
    let (_dir, ds) = code_font();
    ok(&ds, &["glyph", "new", "--code-ligature-of", "plus,equal"]);
    // The person packs the two signs closer. The drawing is now their own.
    ok(
        &ds,
        &["glyph", "transform", "plus_equal.code", "--scale-x", "0.9"],
    );
    let packed = ok(&ds, &["glyph", "show", "plus_equal.code"])["glyph"].clone();
    assert_eq!(packed["composed"], false, "{packed}");
    let (left, right, advance) = ink(&ds, "plus_equal.code");
    assert_eq!(advance, CELL);
    assert!(right > CELL, "its ink spans two cells: {left}..{right}");
    let word = ink(&ds, "return.kw");
    assert!(word.1 > 5.0 * CELL, "the word spans six cells: {word:?}");
    let before = glyphs(&ds);

    ok(&ds, &["font", "set-monospace", "--advance", "600"]);
    assert_eq!(moved(&before, &glyphs(&ds)), Vec::<String>::new());
    assert_eq!(ink(&ds, "plus_equal.code"), (left, right, CELL));
    assert_eq!(ink(&ds, "return.kw"), word);
}

#[test]
fn a_glyph_wider_than_the_cell_is_narrowed_and_the_rest_stay() {
    let (_dir, ds) = code_font();
    ok(&ds, &["glyph", "transform", "W", "--scale-x", "1.4"]);
    let (left, right, _) = ink(&ds, "W");
    assert!(right - left > CELL, "W is wider than its cell");
    let before = glyphs(&ds);

    let reply = ok(&ds, &["font", "set-monospace", "--advance", "600"]);
    let named: Vec<&str> = reply["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n.as_str().unwrap())
        .collect();
    assert!(named.contains(&"W"), "{named:?}");
    let (left, right, advance) = ink(&ds, "W");
    assert_eq!(advance, CELL);
    assert!(
        left >= 0.0 && right <= CELL,
        "W is inside its cell: {left}..{right}"
    );
    // Only W moved, and the glyphs that are built on it or drawn from it.
    let after = glyphs(&ds);
    let others: Vec<String> = moved(&before, &after)
        .into_iter()
        .filter(|name| {
            let glyph = &after[name];
            let places_w = glyph["components"]
                .as_array()
                .unwrap()
                .iter()
                .any(|c| c["base"] == "W");
            let spells_w = glyph["ligature_of"]
                .as_array()
                .unwrap()
                .iter()
                .any(|part| part == "W");
            name != "W" && !places_w && !spells_w
        })
        .collect();
    assert_eq!(others, Vec::<String>::new());
    assert_eq!(
        named.len(),
        moved(&before, &after).len(),
        "the reply names what moved: {named:?}"
    );

    // The fit is done: a second run finds nothing to move.
    let reply = ok(&ds, &["font", "set-monospace", "--advance", "600"]);
    assert_eq!(reply["glyphs"], serde_json::json!([]));
    assert_eq!(moved(&after, &glyphs(&ds)), Vec::<String>::new());
}

#[test]
fn a_template_added_to_a_monospace_font_stands_on_the_cell() {
    let (_dir, ds) = code_font();
    let before = glyphs(&ds);
    let added: Vec<String> = ok(&ds, &["font", "add-template", "cyrillic-basic"])["added"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n.as_str().unwrap().to_owned())
        .collect();
    assert!(added.len() > 100, "{}", added.len());
    let change = latest_change(&ds);

    let measured = ok(&ds, &["glyph", "measure", "--all"]);
    let measures: BTreeMap<&str, &Value> = measured["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| (m["glyph"].as_str().unwrap(), m))
        .collect();
    let after = glyphs(&ds);
    // Ж, Щ and Ю are wider than a cell in the template, and Җ and Ө are
    // built on a wide letter with a stroke of their own.
    for wide in [
        "Zhe-cy",
        "Shcha-cy",
        "Yu-cy",
        "Zhedescender-cy",
        "Obarred-cy",
    ] {
        assert!(added.iter().any(|n| n == wide), "{wide} is added");
    }
    for name in &added {
        let glyph = &after[name];
        // A mark has no cell: its base places it.
        if glyph["unicodes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| ('\u{300}'..='\u{36f}').contains(&c.as_str().unwrap().chars().next().unwrap()))
        {
            continue;
        }
        assert_eq!(glyph["advance"], CELL, "{name}");
        let m = measures[name.as_str()];
        let Some(left) = m["bbox"][0].as_f64() else {
            continue;
        };
        let right = m["bbox"][2].as_f64().unwrap();
        assert!(right - left <= CELL, "{name} is {left}..{right}");
        // ђ and ћ carry a bar that reaches left of the stem, as ħ does.
        // Their ink hangs 13 units past the cell in a font made with
        // `font new --monospace` too.
        let hang = if ["dje-cy", "tshe-cy"].contains(&name.as_str()) {
            14.0
        } else {
            0.0
        };
        assert!(
            left >= -hang && right <= CELL,
            "{name} is inside its cell: {left}..{right}"
        );
    }
    // A stroke of its own went with the letter that it is drawn on: the
    // descender of Җ stands at the right edge of the narrowed Ж.
    let zhe = measures["Zhe-cy"]["bbox"][2].as_f64().unwrap();
    let with_descender = measures["Zhedescender-cy"]["bbox"][2].as_f64().unwrap();
    assert!(
        (with_descender - zhe).abs() < 40.0,
        "Ж ends at {zhe}, Җ at {with_descender}"
    );
    // The glyphs that the font had are not fitted again.
    assert_eq!(
        moved(&before, &after)
            .into_iter()
            .filter(|name| !added.contains(name))
            .collect::<Vec<_>>(),
        Vec::<String>::new()
    );

    // One undo step takes all of it back.
    ok(&ds, &["undo", "--id", &change]);
    assert_eq!(moved(&before, &glyphs(&ds)), Vec::<String>::new());
}
