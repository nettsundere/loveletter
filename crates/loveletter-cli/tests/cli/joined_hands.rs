//! CLI blackbox test: the joined-hand templates, `latin-cursive` and
//! `cyrillic-cursive`. A font seeded from either one joins from the start.
//! It leans, and its built TrueType contains `calt` and `curs`. The join
//! style that loveletter reads off its letters is the interface that the
//! letters were drawn to. Every lowercase letter enters at the low plug and
//! leaves at a plug on its right edge, so neighbours meet with no connector.
//! This test sits below the UI layer because the built tables and the end
//! points of the skeletons are not visible through the accessibility tree.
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

fn new_font(dir: &Path, template: &str) -> PathBuf {
    crate::fixtures::font_into(dir, &["--family", "Demo", "--template", template], &[])
}

/// The points that a skeleton passes through, in order: every end point of
/// its segments, with the control point before and after each one.
fn points(skeleton: &str) -> Vec<(f64, f64)> {
    let numbers: Vec<f64> = skeleton
        .split(|c: char| c.is_whitespace() || c == ',' || c.is_ascii_alphabetic())
        .filter(|t| !t.is_empty())
        .map(|t| t.parse().unwrap())
        .collect();
    numbers.chunks(2).map(|p| (p[0], p[1])).collect()
}

/// The direction of the line from `a` to `b`, in degrees.
fn angle(a: (f64, f64), b: (f64, f64)) -> f64 {
    (b.1 - a.1).atan2(b.0 - a.0).to_degrees()
}

fn feature_tags(font: &FontRef, gsub: bool) -> Vec<String> {
    let records: Vec<String> = if gsub {
        let list = font.gsub().unwrap().feature_list().unwrap();
        list.feature_records()
            .iter()
            .map(|r| r.feature_tag().to_string())
            .collect()
    } else {
        let list = font.gpos().unwrap().feature_list().unwrap();
        list.feature_records()
            .iter()
            .map(|r| r.feature_tag().to_string())
            .collect()
    };
    records
}

#[test]
fn a_joined_hand_template_seeds_a_font_that_joins_from_the_start() {
    for (template, script) in [("latin-cursive", "latin"), ("cyrillic-cursive", "cyrillic")] {
        let dir = tempfile::tempdir().unwrap();
        let ds = new_font(dir.path(), template);
        let info = ok(Some(&ds), &["font", "info"]);
        assert_eq!(info["template"], template);
        assert_eq!(info["joined"], true, "{template}: {info}");
        assert_eq!(info["metrics"]["italic_angle"], -12.0, "{template} leans");

        // The template is listed with its script, after the print hands.
        let listed = ok(None, &["template", "list"]);
        assert!(
            listed["templates"]
                .as_array()
                .unwrap()
                .iter()
                .any(|t| t["name"] == template && t["script"] == script),
            "{listed}"
        );

        // The built font selects the joined forms (`calt`) and places each
        // one on the exit of the one before it (`curs`).
        let ttf = dir.path().join("Demo.ttf");
        ok(
            Some(&ds),
            &["font", "build", "--out", ttf.to_str().unwrap()],
        );
        let bytes = std::fs::read(&ttf).unwrap();
        let font = FontRef::new(&bytes).unwrap();
        assert!(
            feature_tags(&font, true).iter().any(|t| t == "calt"),
            "{template}"
        );
        assert!(
            feature_tags(&font, false).iter().any(|t| t == "curs"),
            "{template}"
        );
        let word = if script == "latin" { "nun" } else { "нин" };
        let shaped = ok(Some(&ds), &["shape", word]);
        let forms: Vec<&str> = shaped["glyphs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|g| g["glyph"].as_str().unwrap())
            .collect();
        // Its letters are drawn to join. Each letter joins as itself where
        // the entry comes in at the height that the letter starts at. The
        // first letter has nothing before it, so it starts without its
        // lead-in. The last letter has nothing after it, so it keeps no
        // exit. A letter set alone starts its run in the same way.
        let last = word.chars().count() - 1;
        let plain: Vec<String> = word
            .chars()
            .enumerate()
            .map(|(i, c)| {
                let alone = ok(Some(&ds), &["layout", &c.to_string()])["glyphs"][0]["glyph"]
                    .as_str()
                    .unwrap()
                    .to_owned();
                // On its own a letter has no connector on either side.
                assert!(alone.ends_with(".join_alone"), "{template}: {alone}");
                let base = alone.trim_end_matches(".join_alone").to_owned();
                if i == 0 {
                    format!("{base}.join_out")
                } else if i == last {
                    format!("{base}.join_in_low")
                } else {
                    base
                }
            })
            .collect();
        assert!(plain[0].ends_with(".join_out"), "{template}: {plain:?}");
        assert_eq!(forms, plain, "{template}: {shaped}");
        for g in shaped["glyphs"].as_array().unwrap() {
            assert_eq!(g["y_offset"], 0, "{template}: {shaped}");
        }

        // The join style read off the letters is the interface that they
        // were drawn to. The low plug sits half a pen width over the
        // baseline, rising at about 50°. The high plug sits half a pen width
        // under the x-height, level.
        let style = ok(Some(&ds), &["font", "join", "style"])["style"].clone();
        let num = |k: &str| style[k].as_f64().unwrap();
        assert_eq!(num("low"), 30.0, "{style}");
        assert_eq!(num("high"), 470.0, "{style}");
        assert!((45.0..=55.0).contains(&num("low_angle_deg")), "{style}");
        assert!(num("high_angle_deg").abs() < 5.0, "{style}");
        // Every pair joins cleanly enough. The usual pair is close to
        // seamless, and none is far off. The worst are the letters entered
        // high, after o, v and w, for which the joiner draws an entry of its
        // own. This checks geometry alone: other tests cover how the
        // recogniser reads words, and that would cost seconds per template.
        let check = ok(
            Some(&ds),
            &["font", "join", "check", "--top", "5", "--no-legibility"],
        );
        let median = check["median"].as_f64().unwrap();
        let worst = check["worst"].as_f64().unwrap();
        // The closed-ring letters (o, b, v, w and б, в, ю, о) leave at the
        // low plug. Their exit descends from the ring to the baseline. So
        // the next letter enters low, and the word looks like one continuous
        // stroke. The descending exit meets the rising entry of the next
        // letter with a natural turn at the baseline. So the usual pair
        // scores a little above the letters whose exit already rises into
        // the plug. None may be far off. The middle-height letters (t, the
        // descenders, л/м/я) join at the middle. Their pairs with the
        // letters after them score a little higher still.
        assert!(median < 3.5, "{template}: {check}");
        assert!(worst < 12.0, "{template}: {check}");
    }
}

#[test]
fn every_joined_hand_lowercase_letter_starts_and_ends_at_the_plugs() {
    let (low, high) = (30.0, 470.0);
    for template in ["latin-cursive", "cyrillic-cursive"] {
        let shown = ok(None, &["template", "show", template]);
        let mut checked = 0;
        for g in shown["glyphs"].as_array().unwrap() {
            let lowercase = g["unicodes"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|u| u.as_str()?.chars().next())
                .any(|c| c.is_alphabetic() && c.is_lowercase());
            let strokes = g["strokes"].as_array().unwrap();
            if !lowercase
                || strokes.is_empty()
                || !g["components"].as_array().is_none_or(|c| c.is_empty())
            {
                continue;
            }
            let name = g["name"].as_str().unwrap();
            let advance = g["advance"].as_f64().unwrap();
            // The entry: from the left edge's low plug, rising at the angle.
            let first = points(strokes[0]["skeleton"].as_str().unwrap());
            assert_eq!(
                first[0],
                (0.0, low),
                "{template} {name} enters at the low plug"
            );
            let rise = angle(first[0], first[1]);
            assert!(
                (45.0..=55.0).contains(&rise),
                "{template} {name} enters at {rise}°"
            );
            // The exit: the last stroke that is not a dot ends on the right
            // edge, at the low plug rising or the high plug level.
            let last = strokes
                .iter()
                .rev()
                .map(|s| points(s["skeleton"].as_str().unwrap()))
                .find(|p| {
                    let (a, b) = (p[0], p[p.len() - 1]);
                    (a.0 - b.0).abs().max((a.1 - b.1).abs()) > 2.0
                })
                .unwrap();
            let (end, before) = (last[last.len() - 1], last[last.len() - 2]);
            assert_eq!(end.0, advance, "{template} {name} leaves at its edge");
            let way = angle(before, end);
            if end.1 == low {
                assert!(
                    (45.0..=55.0).contains(&way),
                    "{template} {name} leaves at {way}°"
                );
            } else {
                assert_eq!(end.1, high, "{template} {name} leaves at a plug");
                assert!(way.abs() < 5.0, "{template} {name} leaves high at {way}°");
            }
            checked += 1;
        }
        assert!(checked >= 30, "{template}: {checked} letters checked");
    }
}

/// The rightmost x of the ink in a glyph's outline, read from the paths
/// that `glyph show` prints (x and y alternate, starting with x). The exit
/// loop of a closed-ring letter runs past the advance to the plug. A
/// trimmed end form stops before it.
fn rightmost_x(glyph: &Value) -> f64 {
    let mut right = f64::NEG_INFINITY;
    for contour in glyph["outline"].as_array().unwrap() {
        let path = contour["path"].as_str().unwrap();
        let numbers: Vec<f64> = path
            .split(|c: char| c.is_whitespace() || c == ',' || c.is_ascii_alphabetic())
            .filter(|t| !t.is_empty())
            .map(|t| t.parse().unwrap())
            .collect();
        for x in numbers.chunks(2).map(|pair| pair[0]) {
            right = right.max(x);
        }
    }
    right
}

/// The last letter of a joined run ends where it is drawn to end, not with
/// the exit loop that leads into the next letter. The closed-ring letters
/// (о, б, в, ю) take a form with no exit. A letter with no loop to trim
/// (н, а) stays as itself, because it already ends cleanly.
#[test]
fn a_joined_run_ends_without_the_last_letters_exit() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "cyrillic-cursive");
    let shown = |name: &str| ok(Some(&ds), &["glyph", "show", name])["glyph"].clone();
    let anchors = |name: &str| -> Vec<String> {
        shown(name)["anchors"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a["name"].as_str().unwrap().to_owned())
            .collect()
    };

    // The word's last letter is the end form: entered, but no exit.
    let shaped = ok(Some(&ds), &["shape", "обратно"]);
    let names: Vec<&str> = shaped["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["glyph"].as_str().unwrap())
        .collect();
    assert_eq!(names.last().copied(), Some("o-cy.join_in_low"), "{shaped}");
    assert!(anchors("o-cy.join_in_low").contains(&"entry".to_owned()));
    assert!(!anchors("o-cy.join_in_low").contains(&"exit".to_owned()));

    // The bare letter keeps its exit loop past the advance. The end form
    // stops before it, where the ring closes.
    let advance = shown("o-cy")["advance"].as_f64().unwrap();
    assert!(
        rightmost_x(&shown("o-cy")) > advance,
        "the bare o leaves a loop past its edge"
    );
    assert!(
        rightmost_x(&shown("o-cy.join_in_low")) < advance,
        "the end form's loop is trimmed"
    );

    // A letter with no loop to trim still ends its run without an exit. It
    // takes its end form, with an entry and no exit, at whichever height
    // the entry comes in.
    for word in ["он", "мама"] {
        let shaped = ok(Some(&ds), &["shape", word]);
        let last = shaped["glyphs"].as_array().unwrap().last().unwrap()["glyph"]
            .as_str()
            .unwrap();
        assert!(
            last.ends_with(".join_in_low")
                || last.ends_with(".join_in_mid")
                || last.ends_with(".join_in_high"),
            "{word}: {last} keeps its exit"
        );
        assert!(
            !anchors(last).contains(&"exit".to_owned()),
            "{word}: {last} keeps an exit anchor"
        );
    }
}
