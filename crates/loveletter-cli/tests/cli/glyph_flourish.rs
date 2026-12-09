//! CLI e2e: `glyph flourish` gives a glyph a flourish from a short
//! description and takes it off again.
//!
//! - A capital takes a canopy: a stroke of its own with the role `flourish`,
//!   which starts at the letter's left, runs past its right and ends rising.
//! - A letter with a turn under the baseline takes an under-sweep, and one
//!   with a free crossbar a longer bar. A letter that fits none is skipped
//!   with a reason, and so is q, which would read as g.
//! - A second run changes nothing, `--remove` draws the glyph as it was, and
//!   a run over many glyphs is one undo step.
//! - In a joined font the letter joins as it did, although the canopy is its
//!   last stroke.
//! - `font space` gives a flourish no room, and `check` lets a canopy rise
//!   above the ascender.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use assert_cmd::Command;
use serde_json::{Value, json};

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

/// A script font, its letters drawn from the template.
fn script() -> (tempfile::TempDir, PathBuf) {
    crate::fixtures::font(
        &[
            "--family",
            "Script",
            "--template",
            "latin-cursive",
            "--proportions",
            "script",
        ],
        &[&["glyph", "derive", "--all"]],
    )
}

fn strokes(font: &Path, glyph: &str) -> Vec<Value> {
    ok(font, &["glyph", "show", glyph])["glyph"]["strokes"]
        .as_array()
        .unwrap()
        .clone()
}

fn stroke(font: &Path, glyph: &str, id: &str) -> Value {
    strokes(font, glyph)
        .into_iter()
        .find(|s| s["id"] == id)
        .unwrap_or_else(|| panic!("`{glyph}` has no stroke `{id}`"))
}

/// The numbers of a skeleton, two to a point, in the order written.
fn points(skeleton: &Value) -> Vec<(f64, f64)> {
    let numbers: Vec<f64> = skeleton
        .as_str()
        .unwrap()
        .split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
        .filter(|n| !n.is_empty())
        .map(|n| n.parse().unwrap())
        .collect();
    numbers.chunks(2).map(|p| (p[0], p[1])).collect()
}

fn span_x(strokes: &[Value]) -> (f64, f64) {
    let xs: Vec<f64> = strokes
        .iter()
        .flat_map(|s| points(&s["skeleton"]))
        .map(|p| p.0)
        .collect();
    (
        xs.iter().copied().fold(f64::INFINITY, f64::min),
        xs.iter().copied().fold(f64::NEG_INFINITY, f64::max),
    )
}

fn history_length(font: &Path) -> usize {
    ok(font, &["history"])["entries"].as_array().unwrap().len()
}

#[test]
fn a_capital_takes_a_canopy_that_ends_rising() {
    let (_dir, font) = script();
    let plain = strokes(&font, "B");
    let (left, right) = span_x(&plain);

    let done = ok(&font, &["glyph", "flourish", "B"]);
    assert_eq!(
        done["flourished"],
        json!([{"glyph": "B", "kind": "canopy", "stroke": "canopy"}]),
        "{done}"
    );
    let with_canopy = strokes(&font, "B");
    assert_eq!(&with_canopy[..plain.len()], &plain[..], "B's own strokes");
    // The canopy is the last stroke, and its role keeps it out of the joins.
    let canopy = with_canopy.last().unwrap();
    assert_eq!(canopy["id"], "canopy");
    assert_eq!(canopy["role"], "flourish");
    assert_eq!(canopy["flourish"]["kind"], "canopy");
    let path = points(&canopy["skeleton"]);
    let (start, end) = (path[0], path[path.len() - 1]);
    assert!(start.0 < left, "it starts at the left of B: {start:?}");
    assert!(end.0 > right + 300.0, "it sweeps past B: {end:?}");
    // An upstroke is a hairline under a pointed pen, so the end rises.
    let before_end = path[path.len() - 2];
    assert!(
        end.1 > before_end.1 && end.0 > before_end.0,
        "the canopy ends rising to the right: {before_end:?} to {end:?}"
    );

    // Half the reach sweeps half as far past the letter.
    let half = ok(&font, &["glyph", "flourish", "B", "--reach", "0.5"]);
    assert_eq!(half["flourished"][0]["glyph"], "B", "{half}");
    let shorter = points(&stroke(&font, "B", "canopy")["skeleton"]);
    let reach = shorter[shorter.len() - 1].0 - right;
    assert!(
        ((end.0 - right) / reach - 2.0).abs() < 0.01,
        "{reach} against {}",
        end.0 - right
    );
}

#[test]
fn a_second_run_changes_nothing_and_remove_draws_the_glyph_as_it_was() {
    let (_dir, font) = script();
    let plain: Vec<Vec<Value>> = ["B", "g", "t"].iter().map(|g| strokes(&font, g)).collect();

    let first = ok(&font, &["glyph", "flourish", "B", "g", "t"]);
    assert_eq!(first["flourished"].as_array().unwrap().len(), 3, "{first}");
    let length = history_length(&font);
    let flourished: Vec<Vec<Value>> = ["B", "g", "t"].iter().map(|g| strokes(&font, g)).collect();

    let second = ok(&font, &["glyph", "flourish", "B", "g", "t"]);
    assert_eq!(second["flourished"], json!([]), "{second}");
    assert_eq!(second["unchanged"], json!(["B", "g", "t"]), "{second}");
    assert_eq!(history_length(&font), length, "nothing was recorded");
    for (i, glyph) in ["B", "g", "t"].iter().enumerate() {
        assert_eq!(strokes(&font, glyph), flourished[i], "{glyph}");
    }

    let removed = ok(&font, &["glyph", "flourish", "B", "g", "t", "--remove"]);
    assert_eq!(
        removed["removed"],
        json!([
            {"glyph": "B", "kind": "canopy", "stroke": "canopy"},
            {"glyph": "g", "kind": "undersweep", "stroke": "body"},
            {"glyph": "t", "kind": "bar", "stroke": "bar"},
        ]),
        "{removed}"
    );
    for (i, glyph) in ["B", "g", "t"].iter().enumerate() {
        assert_eq!(strokes(&font, glyph), plain[i], "{glyph} is as it was");
    }
    let again = ok(&font, &["glyph", "flourish", "B", "g", "t", "--remove"]);
    assert_eq!(again["removed"], json!([]), "{again}");
    assert_eq!(again["unchanged"], json!(["B", "g", "t"]), "{again}");
}

#[test]
fn an_under_sweep_widens_the_turn_and_keeps_the_stem_and_the_exit() {
    let (_dir, font) = script();
    let plain = points(&stroke(&font, "g", "body")["skeleton"]);
    let done = ok(&font, &["glyph", "flourish", "g", "--kind", "undersweep"]);
    assert_eq!(
        done["flourished"],
        json!([{"glyph": "g", "kind": "undersweep", "stroke": "body"}]),
        "{done}"
    );
    let swept = points(&stroke(&font, "g", "body")["skeleton"]);
    assert_eq!(swept.len(), plain.len(), "the same segments");
    // Everything up to the end of the stem stays: the last three segments
    // (nine points) are the turn, the way back and the rise to the exit.
    let kept = plain.len() - 9;
    assert_eq!(&swept[..kept], &plain[..kept]);
    assert_eq!(swept.last(), plain.last(), "the exit stays");
    let leftmost = |path: &[(f64, f64)]| path.iter().map(|p| p.0).fold(f64::INFINITY, f64::min);
    let stem = plain[kept - 1].0;
    let (was, is) = (
        stem - leftmost(&plain[kept..]),
        stem - leftmost(&swept[kept..]),
    );
    assert!(
        is > 2.0 * was && is < 4.0 * was,
        "the loop reached {was} left of the stem, and reaches {is} now"
    );
    let lowest = swept.iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
    let descender = ok(&font, &["font", "info"])["metrics"]["descender"]
        .as_f64()
        .unwrap();
    assert!(lowest >= descender, "the loop stays above the descender");
}

#[test]
fn a_letter_that_takes_no_flourish_is_skipped_with_the_reason() {
    let (_dir, font) = script();
    let length = history_length(&font);
    let done = ok(&font, &["glyph", "flourish", "q", "a", "eacute"]);
    assert_eq!(done["flourished"], json!([]), "{done}");
    let skipped = done["skipped"].as_array().unwrap();
    let codes: Vec<(&str, &str)> = skipped
        .iter()
        .map(|s| (s["glyph"].as_str().unwrap(), s["code"].as_str().unwrap()))
        .collect();
    assert_eq!(
        codes,
        [
            ("q", "reads_as_another"),
            ("a", "no_kind_fits"),
            ("eacute", "follows_its_letter"),
        ]
    );
    // q is written as g is, down to the turn: swept to the left it is a g.
    assert!(
        skipped[0]["reason"].as_str().unwrap().contains("`g`"),
        "{done}"
    );
    assert!(
        skipped[2]["reason"].as_str().unwrap().contains("`e`"),
        "{done}"
    );
    for s in skipped {
        assert!(!s["hint"].as_str().unwrap().is_empty(), "{s}");
    }
    assert_eq!(history_length(&font), length, "nothing changed");

    // A kind that does not fit says why that kind does not fit.
    let no_turn = ok(&font, &["glyph", "flourish", "a", "--kind", "undersweep"]);
    assert_eq!(
        no_turn["skipped"][0]["code"], "no_turn_under_the_baseline",
        "{no_turn}"
    );
    let no_bar = ok(&font, &["glyph", "flourish", "H", "--kind", "bar"]);
    assert_eq!(no_bar["skipped"][0]["code"], "no_free_bar", "{no_bar}");
}

#[test]
fn a_longer_bar_reaches_past_both_ends_of_the_old_one() {
    let (_dir, font) = script();
    let plain = points(&stroke(&font, "t", "bar")["skeleton"]);
    let done = ok(&font, &["glyph", "flourish", "t"]);
    assert_eq!(
        done["flourished"],
        json!([{"glyph": "t", "kind": "bar", "stroke": "bar"}]),
        "{done}"
    );
    let longer = points(&stroke(&font, "t", "bar")["skeleton"]);
    let (was_from, was_to) = (plain[0].0, plain[plain.len() - 1].0);
    let (from, to) = (longer[0].0, longer[longer.len() - 1].0);
    let was = was_to - was_from;
    assert!(from < was_from - 0.3 * was && to > was_to + 0.3 * was);
    // Three times the length hurt reading: the usual reach stays under two.
    assert!((to - from) < 2.0 * was, "{} against {was}", to - from);
    assert!(
        longer[longer.len() - 1].1 > longer[0].1,
        "the bar rises to the right"
    );
}

#[test]
fn every_capital_is_one_undo_step() {
    let (_dir, font) = script();
    let plain = strokes(&font, "K");
    let length = history_length(&font);
    let done = ok(&font, &["glyph", "flourish", "--all-capitals"]);
    let flourished = done["flourished"].as_array().unwrap();
    assert!(flourished.len() >= 26, "{}", flourished.len());
    assert!(flourished.iter().all(|f| f["kind"] == "canopy"), "{done}");
    // A capital built on a letter follows it, so it is not in the run.
    assert!(
        !flourished.iter().any(|f| f["glyph"] == "Aacute") && done["skipped"] == json!([]),
        "{done}"
    );
    assert_eq!(history_length(&font), length + 1);
    assert_ne!(strokes(&font, "K"), plain);
    let top = &ok(&font, &["history", "--limit", "1"])["entries"][0];
    assert_eq!(
        top["summary"],
        format!("flourish {} glyphs", flourished.len()),
        "{top}"
    );
    ok(&font, &["undo", "--id", &top["id"].to_string()]);
    assert_eq!(strokes(&font, "K"), plain);
    assert_ne!(strokes(&font, "B").last().unwrap()["id"], "canopy");
}

#[test]
fn a_flourish_never_carries_the_join() {
    let (_dir, font) = crate::fixtures::font(
        &[
            "--family",
            "Joined",
            "--template",
            "latin-cursive",
            "--proportions",
            "script",
        ],
        &[
            &["glyph", "derive", "--all"],
            &["font", "join", "on", "--no-legibility"],
        ],
    );
    // The form of n that leaves for the next letter, as the joins drew it.
    let form = "n.join_out";
    let before = strokes(&font, form);
    let letter = strokes(&font, "n");
    let leaves_by = letter.last().unwrap()["id"].clone();

    ok(&font, &["glyph", "flourish", "n", "--kind", "canopy"]);
    let flourished = strokes(&font, "n");
    assert_eq!(flourished.last().unwrap()["id"], "canopy");
    // The canopy is the last stroke now. The form still leaves by the
    // stroke that it left by, drawn as it was, and carries the canopy as the
    // letter draws it.
    let after = strokes(&font, form);
    let own: Vec<&Value> = after.iter().filter(|s| s["role"] != "flourish").collect();
    assert_eq!(own, before.iter().collect::<Vec<_>>(), "{form}");
    assert!(before.iter().any(|s| s["id"] == leaves_by));
    let carried: Vec<&Value> = after.iter().filter(|s| s["role"] == "flourish").collect();
    assert_eq!(carried.len(), 1, "{after:?}");
    assert_eq!(
        carried[0]["skeleton"],
        flourished.last().unwrap()["skeleton"]
    );
}

#[test]
fn spacing_gives_a_flourish_no_room() {
    let (_dir, font) = script();
    ok(&font, &["font", "space"]);
    let advance = |glyph: &str| {
        ok(&font, &["glyph", "show", glyph])["glyph"]["advance"]
            .as_f64()
            .unwrap()
    };
    let plain = (advance("B"), advance("t"));
    ok(&font, &["glyph", "flourish", "B", "t"]);
    // The canopy curls at the left of B inside the capital's height, and
    // the longer bar of t runs inside the x-height. Spaced as ink, they
    // pushed B 140 units to the right and made t 100 units wider.
    ok(&font, &["font", "space"]);
    let spaced = (advance("B"), advance("t"));
    assert!(
        (spaced.0 - plain.0).abs() <= 1.0 && (spaced.1 - plain.1).abs() <= 1.0,
        "B and t were {plain:?} wide, and are {spaced:?} with their flourishes"
    );
}

#[test]
fn check_lets_a_canopy_rise_above_the_ascender_and_hang_past_the_advance() {
    let (_dir, font) = script();
    ok(&font, &["glyph", "flourish", "B"]);
    let top = ok(&font, &["glyph", "measure", "B"])["bbox"][3]
        .as_f64()
        .unwrap();
    let ascender = ok(&font, &["font", "info"])["metrics"]["ascender"]
        .as_f64()
        .unwrap();
    assert!(top > ascender + 20.0, "{top} against {ascender}");
    let measured = ok(&font, &["glyph", "measure", "B"]);
    assert!(
        measured["bbox"][2].as_f64().unwrap() > measured["advance"].as_f64().unwrap() + 300.0,
        "the canopy hangs past the advance: {measured}"
    );
    let problems = ok(&font, &["check"])["problems"].clone();
    assert!(
        !problems
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["glyph"] == "B"),
        "{problems}"
    );
}

#[test]
fn a_reach_out_of_range_and_no_glyph_are_refused_with_a_next_step() {
    let (_dir, font) = script();
    let e = fails(&font, &["glyph", "flourish", "B", "--reach", "3"]);
    assert_eq!(e["code"], "validation", "{e}");
    assert!(e["hint"].as_str().unwrap().contains("0.25 and 2"), "{e}");
    let e = fails(&font, &["glyph", "flourish"]);
    assert_eq!(e["code"], "usage", "{e}");
    assert!(
        e["hint"].as_str().unwrap().contains("--all-capitals"),
        "{e}"
    );
    let e = fails(&font, &["glyph", "flourish", "no-such-glyph"]);
    assert_eq!(e["code"], "not_found", "{e}");
}
