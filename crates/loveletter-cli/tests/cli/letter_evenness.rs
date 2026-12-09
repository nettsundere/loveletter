//! CLI e2e: `font even --letters` levels the colour of a letter set, the way
//! `font even` levels a Han set: each letter takes the pen scale that brings
//! its grey to its set's median, within 0.8 to 1.25, in one undo step. A
//! second run changes nothing, and a letter that would crack keeps the scale
//! it has.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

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

fn font() -> (tempfile::TempDir, std::path::PathBuf) {
    crate::fixtures::font(
        &["--family", "Demo", "--template", "latin-basic"],
        &[
            &["font", "add-template", "cyrillic-basic"],
            &["glyph", "derive", "--all"],
        ],
    )
}

/// A letter's stroke weight: the typical width of a stroke in its band.
fn grey(ds: &Path, glyph: &str) -> f64 {
    ok(ds, &["glyph", "measure", glyph])["letter"]["weight"]
        .as_f64()
        .expect("a letter's weight")
}

#[test]
fn font_even_letters_brings_the_letters_to_the_sets_median() {
    let (_dir, ds) = font();
    // Two lowercase letters stand out from their set: one drawn heavier than
    // the pen, one lighter. The evening reads their stroke weight, not their
    // ink share: an open letter like `n` sets less ink than `o` by its shape.
    ok(&ds, &["glyph", "set-pen-scale", "o", "--scale", "1.25"]);
    ok(&ds, &["glyph", "set-pen-scale", "n", "--scale", "0.8"]);
    let heavy = grey(&ds, "o");
    let light = grey(&ds, "n");

    let evening = ok(&ds, &["font", "even", "--letters"]);
    let evened = evening["evened"].as_array().expect("the letters moved");
    assert!(
        evened.iter().any(|l| l["glyph"] == "o") && evened.iter().any(|l| l["glyph"] == "n"),
        "{evening}"
    );
    // The reply names the scale that the change wrote, not a step on the way
    // to it.
    for letter in evened {
        let glyph = letter["glyph"].as_str().unwrap();
        let written = ok(&ds, &["glyph", "show", glyph])["glyph"]["pen_scale"]
            .as_f64()
            .unwrap_or(1.0);
        let said = letter["after"].as_f64().unwrap();
        assert!(
            (written - said).abs() < 1e-9,
            "{glyph}: {said} said, {written} written"
        );
    }
    // Every set that it levelled comes out no wider than it was.
    for set in evening["sets"].as_array().unwrap() {
        let before = set["spread_before"].as_f64().unwrap();
        let after = set["spread_after"].as_f64().unwrap();
        assert!(after <= before + 1e-9, "{set}");
    }
    // The two letters are nearer the set's median weight than they were.
    let after_heavy = grey(&ds, "o");
    let after_light = grey(&ds, "n");
    let target = evening["sets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["script"] == "latin" && s["kind"] == "lowercase letter")
        .and_then(|s| s["target"].as_f64())
        .expect("the lowercase set's median");
    assert!(
        (after_heavy - target).abs() < (heavy - target).abs(),
        "o {heavy} → {after_heavy}, target {target}"
    );
    assert!(
        (after_light - target).abs() < (light - target).abs(),
        "n {light} → {after_light}, target {target}"
    );

    // One undo takes the evening and the scales back.
    let latest = ok(&ds, &["history"])["entries"]
        .as_array()
        .unwrap()
        .first()
        .unwrap()["id"]
        .as_u64()
        .unwrap();
    ok(&ds, &["undo", "--id", &latest.to_string()]);
    assert!((grey(&ds, "o") - heavy).abs() < 1e-6);

    // Run again after the undo: the same letters come back, and a second run
    // in a row changes nothing.
    ok(&ds, &["font", "even", "--letters"]);
    let again = ok(&ds, &["font", "even", "--letters"]);
    assert_eq!(again["reply"], Value::from("unchanged"), "{again}");
}

/// The review names a letter whose strokes stand out of its set, and the
/// evening takes the finding away: this is the means by which such a letter
/// is noticed before it ships.
#[test]
fn the_review_names_a_letter_that_stands_out_and_the_evening_clears_it() {
    let (_dir, ds) = font();
    ok(&ds, &["glyph", "set-pen-scale", "n", "--scale", "0.7"]);
    let review = ok(&ds, &["glyph", "review", "n"]);
    let codes: Vec<&str> = review["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["code"].as_str().unwrap())
        .collect();
    assert!(codes.contains(&"weight_off"), "{review}");
    // The finding says what to do: the evening for the set, or a pen scale.
    let fix = review["findings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["code"] == "weight_off")
        .and_then(|f| f["fix"].as_str())
        .unwrap_or_default()
        .to_owned();
    assert!(fix.contains("font even --letters"), "{fix}");

    ok(&ds, &["font", "even", "--letters"]);
    let after = ok(&ds, &["glyph", "review", "n"]);
    let codes: Vec<&str> = after["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["code"].as_str().unwrap())
        .collect();
    assert!(!codes.contains(&"weight_off"), "{after}");
}

/// The evening never moves a letter away from its set's median. A set whose
/// letters a person drew lighter than the evening's own range (0.7, under
/// 0.8) is level already at that weight: no letter of it is brought into the
/// range for the range's sake.
#[test]
fn the_evening_moves_no_letter_away_from_its_sets_median() {
    let (_dir, ds) = font();
    for letter in 'a'..='z' {
        ok(
            &ds,
            &[
                "glyph",
                "set-pen-scale",
                &letter.to_string(),
                "--scale",
                "0.7",
            ],
        );
    }
    let evening = ok(&ds, &["font", "even", "--letters", "--script", "latin"]);
    let target = evening["sets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["script"] == "latin" && s["kind"] == "lowercase letter")
        .and_then(|s| s["target"].as_f64())
        .expect("the lowercase set's median");
    for letter in evening["evened"].as_array().unwrap() {
        let glyph = letter["glyph"].as_str().unwrap();
        if !(glyph.len() == 1 && glyph.as_bytes()[0].is_ascii_lowercase()) {
            continue;
        }
        let weight = letter["weight"].as_f64().unwrap();
        let moved = letter["after"].as_f64().unwrap() - letter["before"].as_f64().unwrap();
        // A lighter letter may only get heavier, and a heavier one lighter.
        assert!(
            moved * (target - weight) >= 0.0,
            "{glyph} weighs {weight} against {target} and its scale moved by {moved}"
        );
    }
}

/// One pen reads as one weight, whatever way the strokes run. A scan line
/// across a diagonal, or along the top of a bowl, crosses more ink than the
/// stroke is thick; the measure reads the thinnest way through the ink. Read
/// along the scan line alone, e, s, k, x and z measured a quarter heavier
/// than n, and the evening then thinned their pens.
#[test]
fn letters_drawn_with_one_pen_read_one_weight_whatever_way_their_strokes_run() {
    let (_dir, ds) = font();
    let letters = ["n", "e", "s", "k", "x", "z", "o", "w", "v", "c"];
    for letter in letters {
        ok(&ds, &["glyph", "set-pen-scale", letter, "--scale", "1"]);
    }
    let stem = grey(&ds, "n");
    for letter in letters {
        let weight = grey(&ds, letter);
        assert!(
            (0.9..=1.1).contains(&(weight / stem)),
            "{letter} reads {weight}, n reads {stem}, at one pen"
        );
    }
    // So the evening finds these letters even: it moves none of them by as
    // much as a twentieth of the pen. Read along the scan line, it moved e,
    // s, k, x and z by a fifth.
    let evening = ok(&ds, &["font", "even", "--letters", "--script", "latin"]);
    for moved in evening["evened"].as_array().into_iter().flatten() {
        let glyph = moved["glyph"].as_str().unwrap_or_default();
        let by = (moved["after"].as_f64().unwrap() - moved["before"].as_f64().unwrap()).abs();
        assert!(
            !letters.contains(&glyph) || by < 0.05,
            "the evening moved {glyph} by {by}: {evening}"
        );
    }
}

/// The codes of the findings that `glyph review` reports for `glyph`.
fn review_codes(ds: &Path, glyph: &str) -> Vec<String> {
    ok(ds, &["glyph", "review", glyph])["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["code"].as_str().unwrap().to_owned())
        .collect()
}

/// A letter may be whole by its stem and thin on the side that faces its
/// neighbour: an `a` whose bowl is drawn at 0.85 of the pen all round. The
/// stroke weight reads it whole. The review reads each side, names the thin
/// one, and says where to look. No lowercase letter of the Latin and the
/// Cyrillic template is thin on a side.
#[test]
fn the_review_names_a_letter_that_is_thin_on_one_side() {
    let (_dir, ds) = font();
    for letter in "abcdefghijklmnopqrstuvwxyz".chars() {
        let codes = review_codes(&ds, &letter.to_string());
        assert!(
            !codes.iter().any(|c| c == "side_thin"),
            "{letter}: {codes:?}"
        );
    }
    for letter in [
        "a-cy", "ya-cy", "be-cy", "ve-cy", "de-cy", "el-cy", "sha-cy",
    ] {
        let codes = review_codes(&ds, letter);
        assert!(
            !codes.iter().any(|c| c == "side_thin"),
            "{letter}: {codes:?}"
        );
    }
    let whole = ok(&ds, &["glyph", "measure", "a"])["letter"].clone();

    // The bowl at 0.85 of the pen along its whole length, as the template
    // drew it until 2026-11-14.
    let mut strokes = ok(&ds, &["glyph", "show", "a"])["glyph"]["strokes"].clone();
    for stroke in strokes.as_array_mut().unwrap() {
        if stroke["id"] == "bowl" {
            stroke["width"] = serde_json::json!({
                "kind": "keyframes",
                "keys": [[0.0, 0.85], [1.0, 0.85]],
            });
        }
    }
    ok(
        &ds,
        &[
            "glyph",
            "set-skeleton",
            "a",
            "--strokes",
            &strokes.to_string(),
        ],
    );
    let thin = ok(&ds, &["glyph", "measure", "a"])["letter"].clone();
    // The stroke weight does not see it; the side does.
    let weight = |m: &Value| m["weight"].as_f64().unwrap();
    let side = |m: &Value| m["side"].as_f64().unwrap();
    assert!((weight(&thin) - weight(&whole)).abs() < 1.0, "{thin}");
    assert!(side(&thin) < side(&whole) * 0.93, "{thin} against {whole}");
    assert_eq!(thin["side_at"], "left", "{thin}");

    let review = ok(&ds, &["glyph", "review", "a"]);
    let finding = review["findings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["code"] == "side_thin")
        .unwrap_or_else(|| panic!("no side_thin in {review}"))
        .clone();
    assert!(
        finding["message"]
            .as_str()
            .is_some_and(|m| m.contains("left side")),
        "{finding}"
    );
    assert!(
        finding["fix"]
            .as_str()
            .is_some_and(|f| f.contains("glyph set-skeleton a")),
        "{finding}"
    );
}

/// One drawing is right in every weight. A stroke's width may be a
/// pipeline: its keys say what it is in a regular style, and its steps turn
/// that into what each style draws. With the step `{"rule": "bowl"}` the
/// bowl of `a` is thinned in a heavier style by as much as text faces of
/// that weight thin a bowl. With plain keyframes it keeps its fraction of
/// the pen, and in a Bold the letter's left side is heavier than bold faces
/// keep it. A step may also be a constant, a function that the font states
/// as points, or a bound.
#[test]
fn a_width_pipeline_makes_one_drawing_right_in_every_weight() {
    let (_dir, ds) = font();
    ok(&ds, &["font", "add-style", "Bold"]);
    // The left side of a over the stem of n, in a style.
    let side = |style: &str| -> f64 {
        let measured = ok(&ds, &["glyph", "measure", "a", "n", "--in-style", style]);
        let of = |glyph: &str, key: &str| {
            measured["glyphs"]
                .as_array()
                .unwrap()
                .iter()
                .find(|g| g["glyph"] == glyph)
                .unwrap()["letter"][key]
                .as_f64()
                .unwrap()
        };
        of("a", "side") / of("n", "weight")
    };
    let outline = |style: &str| {
        ok(&ds, &["glyph", "show", "a", "--in-style", style])["glyph"]["outline"].clone()
    };
    // The template draws the bowl of a with the rule. First the same keys
    // as plain keyframes, which is how the bowl was drawn before the rule.
    let with_kind = |kind: &str| {
        let mut strokes = ok(&ds, &["glyph", "show", "a"])["glyph"]["strokes"].clone();
        for stroke in strokes.as_array_mut().unwrap() {
            if stroke["id"] == "bowl" {
                let keys = stroke["width"]["keys"].clone();
                stroke["width"] = if kind == "pipeline" {
                    serde_json::json!({"kind": kind, "keys": keys, "steps": [{"rule": "bowl"}]})
                } else {
                    serde_json::json!({"kind": kind, "keys": keys})
                };
            }
        }
        ok(
            &ds,
            &[
                "glyph",
                "set-skeleton",
                "a",
                "--strokes",
                &strokes.to_string(),
            ],
        );
    };
    with_kind("keyframes");
    let (regular_before, bold_before) = (side("Regular"), side("Bold"));
    let drawn_before = outline("Regular");
    // The same keys, as what the bowl is in a regular weight.
    with_kind("pipeline");
    // The regular style draws the letter exactly as before.
    assert_eq!(outline("Regular"), drawn_before);
    assert!((side("Regular") - regular_before).abs() < 0.005);
    // The Bold thins the bowl: its side is where bold text faces keep it
    // (0.74 to 0.82 of the stem in the six that were measured), and was
    // above that.
    let bold = side("Bold");
    assert!(bold < bold_before - 0.05, "{bold} against {bold_before}");
    assert!((0.72..=0.82).contains(&bold), "{bold}");
    // The review has nothing to say of the side in either style.
    for style in ["Regular", "Bold"] {
        let review = ok(&ds, &["glyph", "review", "a", "--in-style", style]);
        assert!(
            !review["findings"]
                .as_array()
                .unwrap()
                .iter()
                .any(|f| f["code"] == "side_thin"),
            "{style}: {review}"
        );
    }
    // The kind is kept, and a build that cannot read it is told so by the
    // font's format.
    assert_eq!(
        ok(&ds, &["glyph", "show", "a"])["glyph"]["strokes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["id"] == "bowl")
            .unwrap()["width"]["kind"],
        "pipeline"
    );

    // The steps compose, first to last: a constant, a function of the
    // weight that the font states as points, and a bound. In the Bold the
    // stem of n is drawn at 0.9 of the pen times 0.8, and never under 0.75.
    let stem = |style: &str| -> f64 {
        ok(&ds, &["glyph", "measure", "n", "--in-style", style])["vertical_stems"][0]
            .as_f64()
            .unwrap()
    };
    let (regular_stem, bold_stem) = (stem("Regular"), stem("Bold"));
    let mut strokes = ok(&ds, &["glyph", "show", "n"])["glyph"]["strokes"].clone();
    for stroke in strokes.as_array_mut().unwrap() {
        if stroke["id"] == "stem" {
            stroke["width"] = serde_json::json!({
                "kind": "pipeline",
                "steps": [
                    {"times": 0.9},
                    {"of": {"variable": "weight", "points": [[0.17, 1.0], [0.2, 0.8]]}},
                    {"at_least": 0.75},
                ],
            });
        }
    }
    ok(
        &ds,
        &[
            "glyph",
            "set-skeleton",
            "n",
            "--strokes",
            &strokes.to_string(),
        ],
    );
    let ratio = stem("Regular") / regular_stem;
    assert!((ratio - 0.9).abs() < 0.02, "Regular: {ratio}");
    let ratio = stem("Bold") / bold_stem;
    assert!((ratio - 0.75).abs() < 0.02, "Bold: {ratio}");
    // `glyph set-width` sets one stroke's width and leaves the rest of the
    // letter: the same pipeline on the stem of l, as one undo step.
    let before = ok(&ds, &["glyph", "show", "l"])["glyph"]["strokes"].clone();
    let l_stem = |style: &str| -> f64 {
        ok(&ds, &["glyph", "measure", "l", "--in-style", style])["vertical_stems"][0]
            .as_f64()
            .unwrap()
    };
    let l_before = l_stem("Bold");
    ok(
        &ds,
        &[
            "glyph",
            "set-width",
            "l",
            "--stroke",
            "stem",
            "--width",
            r#"{"kind":"pipeline","steps":[{"times":0.8},{"at_most":0.9}]}"#,
        ],
    );
    let after = ok(&ds, &["glyph", "show", "l"])["glyph"]["strokes"].clone();
    assert_eq!(after[0]["width"]["kind"], "pipeline", "{after}");
    assert_eq!(after[0]["skeleton"], before[0]["skeleton"]);
    let ratio = l_stem("Bold") / l_before;
    assert!((ratio - 0.8).abs() < 0.02, "{ratio}");
    // A stroke that the glyph does not have is named with the ones it has.
    let out = loveletter()
        .arg("--font")
        .arg(&ds)
        .args([
            "glyph",
            "set-width",
            "l",
            "--stroke",
            "bowl",
            "--width",
            r#"{"kind":"uniform"}"#,
        ])
        .output()
        .unwrap();
    let refused: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(
        refused["ok"] == false
            && refused["error"]["hint"]
                .as_str()
                .is_some_and(|h| h.contains("stem")),
        "{refused}"
    );

    // A step that makes no sense is refused in plain words.
    let mut broken = strokes.clone();
    broken[0]["width"] = serde_json::json!({"kind": "pipeline", "steps": [{"times": 0}]});
    let out = loveletter()
        .arg("--font")
        .arg(&ds)
        .args([
            "glyph",
            "set-skeleton",
            "n",
            "--strokes",
            &broken.to_string(),
        ])
        .output()
        .unwrap();
    let refused: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(refused["ok"] == false, "{refused}");
    assert!(
        refused["error"]["message"]
            .as_str()
            .is_some_and(|m| m.contains("width step")),
        "{refused}"
    );
}
