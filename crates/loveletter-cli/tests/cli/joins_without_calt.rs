//! CLI blackbox test: a joined font keeps its letters on the baseline when
//! a reader switches `calt` off. Every letter that joins enters at the low
//! plug and leaves at the low plug. (The closed-ring letters o, b, v, w and
//! б, в, ю, о descend from their ring to the baseline.) So the built font
//! attaches every exit to the entry at that one height, and nothing moves
//! off the baseline. With `calt` on, every word is one joined run. A letter
//! drawn to join leaves into the next letter, even when the next letter has
//! five forms and `calt` has already made it the first of a run (б before о
//! in любовь, b before é in obém). A word starts without the lead-in that
//! its first letter is drawn with. The built font still splits `curs` by
//! height (see `cursive_by_height` in loveletter-compile), so a hand-drawn
//! letter that leaves high can never lift a letter that enters low. The test
//! sits below the UI layer because a shaper computes the positions in the
//! built font with a feature switched off, and the accessibility tree does
//! not show them.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use assert_cmd::Command;
use read_fonts::tables::gpos::{PositionLookup, PositionSubtables};
use read_fonts::{FontRef, TableProvider};
use serde_json::Value;

fn loveletter() -> Command {
    static DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    let config = DIR.get_or_init(|| tempfile::tempdir().expect("temp config dir"));
    let mut cmd = Command::cargo_bin("loveletter").expect("binary built by cargo test");
    cmd.env("LOVELETTER_CONFIG_DIR", config.path());
    cmd
}

fn ok(font: Option<&Path>, args: &[&str]) -> Value {
    let mut cmd = loveletter();
    if let Some(font) = font {
        cmd.arg("--font").arg(font);
    }
    let out = cmd.args(args).output().unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
    assert!(out.status.success() && v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

/// Words that join low throughout: every letter enters and leaves at the
/// low plug, and the closed-ring letters descend from their ring. Also words
/// where a letter is followed by a letter with five forms (о, а, е, р, ё
/// built on the Latin letters, é, ó).
const WORDS: [&str; 24] = [
    "любовь",
    "бобр",
    "вобла",
    "обвал",
    "юбка",
    "слово",
    "здоровье",
    "мама",
    "новое",
    "голова",
    "оборона",
    "собака",
    "добро",
    "вовремя",
    "бобёр",
    "онон",
    "obém",
    "ovón",
    "bobbin",
    // The owner's site showed this word lifted when contextual forms were off.
    "precious",
    "hobbits",
    "Isengard",
    // Words that start with a letter drawn with a lead-in.
    "икенче",
    "on",
];

type Point = (i32, i32);

/// The `entry` and `exit` anchors of each glyph in the `curs` of the built
/// font, by glyph id, collected across every cursive lookup that the glyph
/// is in.
fn cursive_anchors(font: &FontRef) -> BTreeMap<u32, (Option<Point>, Option<Point>)> {
    let gpos = font.gpos().unwrap();
    let mut out: BTreeMap<u32, (Option<Point>, Option<Point>)> = BTreeMap::new();
    for lookup in gpos.lookup_list().unwrap().lookups().iter() {
        let lookup: PositionLookup = lookup.unwrap();
        let Ok(PositionSubtables::Cursive(subtables)) = lookup.subtables() else {
            continue;
        };
        for sub in subtables.iter() {
            let read_fonts::tables::gpos::CursivePos::Format1(sub) = sub.unwrap() else {
                panic!("a format 1 cursive subtable");
            };
            let data = sub.offset_data();
            for (gid, record) in sub.coverage().unwrap().iter().zip(sub.entry_exit_record()) {
                let point = |a: Option<Result<read_fonts::tables::gpos::AnchorTable, _>>| {
                    a.map(|a| {
                        let a = a.unwrap();
                        (i32::from(a.x_coordinate()), i32::from(a.y_coordinate()))
                    })
                };
                let anchors = out.entry(gid.to_u32()).or_default();
                if let Some(entry) = point(record.entry_anchor(data)) {
                    anchors.0 = Some(entry);
                }
                if let Some(exit) = point(record.exit_anchor(data)) {
                    anchors.1 = Some(exit);
                }
            }
        }
    }
    out
}

/// A shaped glyph: its id and where its origin is drawn.
struct Placed {
    gid: u32,
    x: i32,
    y: i32,
}

/// Shape `text` with the built font as a text engine does, with `calt` on or
/// off, and return where the origin of each glyph lands.
fn shape(ttf: &[u8], text: &str, calt: bool) -> Vec<Placed> {
    let font = harfrust::Font::new(ttf.to_vec(), 0).unwrap();
    let shaper = harfrust::ShaperFont::new(&font);
    let mut buffer = harfrust::Buffer::new();
    buffer.push_str(text);
    buffer.guess_segment_properties();
    let features = [harfrust::Feature::new(
        harfrust::Tag::new(b"calt"),
        u32::from(calt),
        ..,
    )];
    harfrust::shape(
        &shaper,
        &mut buffer,
        harfrust::ShapeOptions::new().features(&features),
    )
    .unwrap();
    let mut pen = 0;
    buffer
        .glyph_infos()
        .iter()
        .zip(buffer.glyph_positions())
        .map(|(info, pos)| {
            let placed = Placed {
                gid: info.glyph_id,
                x: pen + pos.x_offset,
                y: pos.y_offset,
            };
            pen += pos.x_advance;
            placed
        })
        .collect()
}

fn joined_font(dir: &Path) -> PathBuf {
    let ds = crate::fixtures::font_into(
        dir,
        &["--family", "Demo", "--template", "latin-cursive"],
        &[],
    );
    // Add the Cyrillic hand beside the Latin one. о, а, е, р are built on the
    // Latin letters, so they take five forms, as in the owner's fonts.
    ok(Some(&ds), &["font", "add-template", "cyrillic-cursive"]);
    ok(Some(&ds), &["font", "join", "on", "--no-legibility"]);
    ds
}

#[test]
fn joined_letters_stay_on_the_baseline_with_calt_off_and_join_as_one_run_with_it_on() {
    let dir = tempfile::tempdir().unwrap();
    let ds = joined_font(dir.path());
    let ttf = dir.path().join("Demo.ttf");
    ok(
        Some(&ds),
        &["font", "build", "--out", ttf.to_str().unwrap()],
    );
    let bytes = std::fs::read(&ttf).unwrap();
    let anchors = cursive_anchors(&FontRef::new(&bytes).unwrap());

    for word in WORDS {
        // With `calt` on: `calt` picks every form, and each pair meets exactly
        // at the exit of the letter before, as the single `curs` lookup set
        // it. The shaper puts every glyph where the layout does.
        let on = shape(&bytes, word, true);
        let laid = ok(Some(&ds), &["layout", word]);
        let laid = laid["glyphs"].as_array().unwrap();
        assert_eq!(on.len(), laid.len(), "{word}");
        for (shaped, laid) in on.iter().zip(laid) {
            assert_eq!(
                shaped.y, 0,
                "{word}: calt on, every letter sits on the baseline"
            );
            let x = laid["x"].as_f64().unwrap();
            assert!(
                (f64::from(shaped.x) - x).abs() <= 1.0,
                "{word}: shaped at {} where the layout puts it at {x}",
                shaped.x
            );
        }
        // A word starts without a lead-in: its first letter has no entry.
        assert_eq!(
            anchors.get(&on[0].gid).and_then(|a| a.0),
            None,
            "{word}: the first letter has no entry: {:?}",
            ok(Some(&ds), &["shape", word])["glyphs"]
        );
        // A capital that stands apart starts the word on its own.
        let capital_apart = word.starts_with(char::is_uppercase)
            && anchors.get(&on[0].gid).and_then(|a| a.1).is_none();
        let on_run = &on[usize::from(capital_apart)..];
        // One joined run: every letter leaves into the next letter, the next
        // letter enters at that point, and the two meet.
        for pair in on_run.windows(2) {
            let (Some(exit), Some(entry)) = (
                anchors.get(&pair[0].gid).and_then(|a| a.1),
                anchors.get(&pair[1].gid).and_then(|a| a.0),
            ) else {
                panic!(
                    "{word}: calt on, glyph {} does not join glyph {}: {:?}",
                    pair[0].gid,
                    pair[1].gid,
                    ok(Some(&ds), &["shape", word])["glyphs"]
                );
            };
            assert_eq!(
                (pair[0].x + exit.0, pair[0].y + exit.1),
                (pair[1].x + entry.0, pair[1].y + entry.1),
                "{word}: calt on, the exit and the entry meet"
            );
        }

        // With `calt` off: the plain letters. Every letter now leaves at the
        // low plug (the closed-ring letters descend to the baseline). So the
        // exit and entry of a pair sit at one height and still meet, and
        // nothing leaves the baseline.
        let off = shape(&bytes, word, false);
        for placed in &off {
            assert_eq!(placed.y, 0, "{word}: calt off lifts no letter");
        }
        for pair in off.windows(2) {
            let (Some(exit), Some(entry)) = (
                anchors.get(&pair[0].gid).and_then(|a| a.1),
                anchors.get(&pair[1].gid).and_then(|a| a.0),
            ) else {
                continue;
            };
            if exit.1 == entry.1 {
                assert_eq!(
                    pair[0].x + exit.0,
                    pair[1].x + entry.0,
                    "{word}: calt off, a pair at one height still meets"
                );
            }
        }
    }
}

#[test]
fn a_build_refreshes_the_stored_layout_rules_it_compiles() {
    // A font saved by an older loveletter holds the layout rules of that
    // version: here, rules with no joins at all.
    let dir = tempfile::tempdir().unwrap();
    let ds = joined_font(dir.path());
    let fea = dir.path().join("Demo-Regular.ufo").join("features.fea");
    let current = std::fs::read_to_string(&fea).unwrap();
    assert!(current.contains("calt"));
    let stale = "languagesystem DFLT dflt;\n";
    std::fs::write(&fea, stale).unwrap();

    let ttf = dir.path().join("Demo.ttf");
    ok(
        Some(&ds),
        &["font", "build", "--out", ttf.to_str().unwrap()],
    );
    let bytes = std::fs::read(&ttf).unwrap();
    let font = FontRef::new(&bytes).unwrap();
    let gsub = font.gsub().unwrap();
    let features = gsub.feature_list().unwrap();
    assert!(
        features
            .feature_records()
            .iter()
            .any(|r| r.feature_tag() == read_fonts::types::Tag::new(b"calt")),
        "the build joins with the rules this loveletter writes"
    );
    let gids = |calt| -> Vec<u32> {
        shape(&bytes, "любовь", calt)
            .iter()
            .map(|g| g.gid)
            .collect()
    };
    assert_ne!(gids(true), gids(false), "calt picks the joined forms");
    assert_eq!(
        std::fs::read_to_string(&fea).unwrap(),
        current,
        "the build refreshes the stale stored fea to the code it compiled"
    );
}
