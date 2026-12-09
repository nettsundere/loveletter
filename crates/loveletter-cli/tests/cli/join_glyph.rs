//! CLI blackbox test: `font join on --glyph <name>` regenerates the joined
//! forms of one letter only, instead of running the whole font again. It
//! tunes them against the current forms of the other letters. The test sits
//! below the UI layer because the accessibility tree shows neither the form
//! outlines nor which glyphs a run touches.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};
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

/// A font fresh from `template`, with every placeholder derived.
fn derived_font(dir: &Path, template: &str) -> PathBuf {
    crate::fixtures::font_into(
        dir,
        &["--family", "Demo", "--template", template],
        &[&["glyph", "derive", "--all"]],
    )
}

/// A hash of what `glyph show` reports for every glyph, by name. A change to
/// the drawing of one glyph (or to its place in the font) then shows up.
fn glyph_hashes(font: &Path) -> BTreeMap<String, u64> {
    let shown = ok(font, &["glyph", "show", "--all"]);
    let mut out = BTreeMap::new();
    for entry in shown["glyphs"].as_array().unwrap() {
        let glyph = &entry["glyph"];
        let name = glyph["name"].as_str().unwrap().to_owned();
        let mut h = std::collections::hash_map::DefaultHasher::new();
        glyph.to_string().hash(&mut h);
        out.insert(name, h.finish());
    }
    out
}

/// The joined forms of a regular lowercase letter in a font whose letters
/// join low and high, plus the form that it takes on its own.
fn letter_forms(letter: &str) -> Vec<String> {
    [
        format!("{letter}.join_out"),
        format!("{letter}.join_in_low_out"),
        format!("{letter}.join_in_low"),
        format!("{letter}.join_in_high_out"),
        format!("{letter}.join_in_high"),
        format!("{letter}.join_alone"),
    ]
    .to_vec()
}

#[test]
fn join_on_glyph_redraws_one_letter_and_only_that_letter() {
    let dir = tempfile::tempdir().unwrap();
    let ds = derived_font(dir.path(), "latin-basic");
    ok(&ds, &["font", "join", "on", "--force", "--no-legibility"]);

    let s_forms = letter_forms("s");
    let sorted = |v: Vec<String>| {
        let mut v = v;
        v.sort();
        v
    };

    // Change a letter that s is tuned against (the advance of n roughly
    // doubles). The forms of n follow the edit. The forms of s are still tuned
    // against the old n, so they are stale unless the whole font runs again.
    ok(&ds, &["glyph", "set-advance", "n", "--advance", "900"]);
    let before = glyph_hashes(&ds);

    // The single-glyph run: the same reply shape as `font join on`, but
    // `letters` and `forms` describe only s.
    let redrawn = ok(
        &ds,
        &["font", "join", "on", "--glyph", "s", "--no-legibility"],
    );
    assert_eq!(redrawn["joined"], true, "{redrawn}");
    assert_eq!(redrawn["letters"], serde_json::json!(["s"]), "{redrawn}");
    assert_eq!(
        sorted(
            redrawn["forms"]
                .as_array()
                .unwrap()
                .iter()
                .map(|f| f.as_str().unwrap().to_owned())
                .collect()
        ),
        sorted(s_forms.clone()),
        "{redrawn}"
    );
    assert_eq!(redrawn["skipped"], serde_json::json!([]), "{redrawn}");
    assert_ne!(redrawn["reply"], Value::Null, "s was redrawn: {redrawn}");

    let after = glyph_hashes(&ds);
    // The font keeps every glyph name; only the forms of s change.
    assert_eq!(
        after.keys().collect::<Vec<_>>(),
        before.keys().collect::<Vec<_>>(),
        "no glyph came or went"
    );
    let changed: Vec<String> = after
        .iter()
        .filter(|(name, hash)| before.get(*name) != Some(*hash))
        .map(|(name, _)| name.clone())
        .collect();
    assert!(
        !changed.is_empty(),
        "s's forms were redrawn against the new n"
    );
    assert!(
        changed.iter().all(|name| s_forms.contains(name)),
        "only s's forms changed: {changed:?}"
    );
    for form in &s_forms {
        assert!(after.contains_key(form), "{form} still there");
    }

    // A second run has nothing left to do. The single-glyph run reaches a
    // steady state by itself, so s never needs a full `font join on` to stay
    // in step.
    let again = ok(
        &ds,
        &["font", "join", "on", "--glyph", "s", "--no-legibility"],
    );
    assert_eq!(again["reply"], Value::Null, "already in step: {again}");
    assert_eq!(glyph_hashes(&ds), after, "the second run wrote nothing");

    // An edit to the skeleton of s redraws its forms in the same step, because
    // the forms follow the letter. `--glyph s` then has nothing left to do:
    // s does not need a full `font join on` to stay in step.
    let s = ok(&ds, &["glyph", "show", "s"])["glyph"].clone();
    let spine = s["strokes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|st| st["id"] == "spine")
        .unwrap()
        .clone();
    let bumped = move_y(spine["skeleton"].as_str().unwrap(), 80.0);
    ok(
        &ds,
        &[
            "glyph",
            "set-skeleton",
            "s",
            "--strokes",
            &serde_json::to_string(&serde_json::json!([{
                "id": spine["id"],
                "role": spine["role"],
                "skeleton": bumped,
            }]))
            .unwrap(),
        ],
    );
    let follow = ok(
        &ds,
        &["font", "join", "on", "--glyph", "s", "--no-legibility"],
    );
    assert_eq!(
        follow["reply"],
        Value::Null,
        "s's forms already follow the new skeleton: {follow}"
    );
}

/// The same skeleton with every y coordinate moved by `dy` font units.
fn move_y(skeleton: &str, dy: f64) -> String {
    let mut out = Vec::new();
    let mut tokens = skeleton.split_whitespace();
    out.push(tokens.next().unwrap().to_owned());
    while let Some(tok) = tokens.next() {
        if tok
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_digit() || c == '-')
        {
            let x: f64 = tok.parse().unwrap();
            let y: f64 = tokens.next().unwrap().parse::<f64>().unwrap() + dy;
            out.push(x.to_string());
            out.push(y.to_string());
        } else {
            out.push(tok.to_owned());
        }
    }
    out.join(" ")
}

#[test]
fn join_on_glyph_names_a_letter_that_joins() {
    let dir = tempfile::tempdir().unwrap();
    let ds = derived_font(dir.path(), "latin-basic");
    ok(&ds, &["font", "join", "on", "--force", "--no-legibility"]);

    // A figure does not join: the CLI replies with a plain error that names
    // the next step.
    let (success, v) = run(
        &ds,
        &["font", "join", "on", "--glyph", "five", "--no-legibility"],
    );
    assert!(!success);
    assert_eq!(v["error"]["code"], "validation", "{v}");
    assert_eq!(
        v["error"]["message"], "`five` is not a letter that joins",
        "{v}"
    );
    let hint = v["error"]["hint"].as_str().unwrap();
    assert!(hint.contains("join readiness"), "{v}");
    assert!(hint.contains("glyph list"), "{v}");
    assert!(hint.contains("s"), "{v}");
}

/// Under a pen that slows (`speed`), a letter drawn to join takes its outline
/// through the plugs that its anchors mark, so the outline drawn before they
/// moved is not the one that its strokes draw now. `--glyph` places the
/// redrawn outline with the anchors, as a whole run does: nothing is left
/// stale for `font redraw` to draw again.
#[test]
fn join_on_glyph_under_a_paced_pen_leaves_no_stale_outline() {
    let dir = tempfile::tempdir().unwrap();
    let ds = derived_font(dir.path(), "latin-cursive");
    let mut pen = ok(&ds, &["font", "info"])["style"]["pen"].clone();
    pen["speed"] = serde_json::json!(0.5);
    ok(&ds, &["font", "set-style", "--pen", &pen.to_string()]);
    ok(&ds, &["font", "join", "on", "--no-legibility"]);
    let fresh = ok(&ds, &["font", "redraw", "--dry-run"]);
    assert_eq!(
        fresh["changed"],
        serde_json::json!([]),
        "every outline is as the engine draws it now: {fresh}"
    );

    // A letter drawn to join, edited: its anchors move with its strokes, and
    // under this pen its outline follows the anchors.
    let o = ok(&ds, &["glyph", "show", "o"])["glyph"].clone();
    let mut strokes = o["strokes"].clone();
    let first = strokes[0]["skeleton"].as_str().unwrap().to_owned();
    strokes[0]["skeleton"] = Value::String(move_y(&first, 6.0));
    ok(
        &ds,
        &[
            "glyph",
            "set-skeleton",
            "o",
            "--strokes",
            &strokes.to_string(),
        ],
    );
    ok(
        &ds,
        &["font", "join", "on", "--glyph", "o", "--no-legibility"],
    );
    let after = ok(&ds, &["font", "redraw", "--dry-run"]);
    assert_eq!(
        after["changed"],
        serde_json::json!([]),
        "the one-letter run left o's outline as its anchors draw it: {after}"
    );
}
