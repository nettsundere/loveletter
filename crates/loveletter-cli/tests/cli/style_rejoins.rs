//! CLI blackbox tests: a change to the pen of a joined font decides again
//! which letters join, as a fresh `font join on` decides it by ink. The
//! change used to draw again only the forms that the font already had. So a
//! capital that no longer met the next letter kept a leaving form, and a
//! capital that met it now got none: the font depended on the order of its
//! changes, and `font join on --redraw` then moved it.
//!
//! Every test joins by ink alone (`--no-legibility`), so none needs a text
//! recogniser. The fonts are compared through `glyph show --all`.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use assert_cmd::Command;
use serde_json::Value;

const HEAVY: &str = r#"{"shape":"ellipse","width":66,"contrast":0.1}"#;
const LIGHT: &str = r#"{"shape":"ellipse","width":64,"contrast":0.15}"#;

fn loveletter() -> Command {
    static DIR: OnceLock<tempfile::TempDir> = OnceLock::new();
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

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// A joined hand from `templates` (the first makes the font, the others are
/// added to it), drawn and joined by ink. Each kind is made once and every
/// test works on a copy of its own.
fn joined_hand(made: &'static OnceLock<tempfile::TempDir>, templates: &[&str]) -> Hand {
    let source = made.get_or_init(|| {
        let dir = tempfile::tempdir().unwrap();
        let out = loveletter()
            .args(["font", "new"])
            .arg(dir.path())
            .args(["--family", "Hand", "--template", templates[0]])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let font = dir.path().join("Hand.designspace");
        for template in &templates[1..] {
            ok(&font, &["font", "add-template", template]);
        }
        ok(&font, &["glyph", "derive", "--all"]);
        ok(&font, &["font", "join", "on", "--no-legibility"]);
        dir
    });
    Hand::copy_of(source.path())
}

fn latin() -> Hand {
    static MADE: OnceLock<tempfile::TempDir> = OnceLock::new();
    joined_hand(&MADE, &["latin-cursive"])
}

fn cyrillic() -> Hand {
    static MADE: OnceLock<tempfile::TempDir> = OnceLock::new();
    joined_hand(&MADE, &["cyrillic-cursive"])
}

fn latin_and_cyrillic() -> Hand {
    static MADE: OnceLock<tempfile::TempDir> = OnceLock::new();
    joined_hand(&MADE, &["latin-cursive", "cyrillic-cursive"])
}

struct Hand {
    dir: tempfile::TempDir,
}

impl Hand {
    fn copy_of(source: &Path) -> Self {
        let dir = tempfile::tempdir().unwrap();
        copy_dir(source, dir.path());
        Hand { dir }
    }

    fn copy(&self) -> Self {
        Self::copy_of(self.dir.path())
    }

    fn font(&self) -> PathBuf {
        self.dir.path().join("Hand.designspace")
    }

    fn run(&self, args: &[&str]) -> Value {
        ok(&self.font(), args)
    }

    fn set_pen(&self, pen: &str) -> Value {
        self.run(&["font", "set-style", "--pen", pen])
    }

    /// What every glyph of the font is: its drawing, its place in a line
    /// and what it is built on, by name.
    fn glyphs(&self) -> Vec<Value> {
        self.shown("outline,strokes,components,anchors,advance")
    }

    /// Every glyph in full, with the records that it keeps.
    fn glyphs_in_full(&self) -> Vec<Value> {
        let shown = self.run(&["glyph", "show", "--all"]);
        shown["glyphs"].as_array().expect("glyphs").clone()
    }

    fn shown(&self, fields: &str) -> Vec<Value> {
        let shown = self.run(&["glyph", "show", "--all", "--fields", fields]);
        shown["glyphs"].as_array().expect("glyphs").clone()
    }

    fn latest_change(&self) -> String {
        let history = self.run(&["history"]);
        history["entries"][0]["id"].to_string()
    }
}

/// The names of the glyphs that two fonts hold differently, or that only
/// one of them holds.
fn differing(a: &[Value], b: &[Value]) -> Vec<String> {
    let by_name = |glyphs: &[Value]| -> std::collections::BTreeMap<String, Value> {
        glyphs
            .iter()
            .map(|g| {
                let name = g["glyph"]["name"]
                    .as_str()
                    .or_else(|| g["name"].as_str())
                    .expect("a glyph's name")
                    .to_owned();
                (name, g.clone())
            })
            .collect()
    };
    let (a, b) = (by_name(a), by_name(b));
    let mut names: Vec<String> = a
        .iter()
        .filter(|(name, glyph)| b.get(*name) != Some(glyph))
        .map(|(name, _)| name.clone())
        .collect();
    names.extend(b.keys().filter(|name| !a.contains_key(*name)).cloned());
    names
}

/// After the change, a fresh `font join on --redraw` finds nothing to add,
/// to remove or to draw otherwise.
fn assert_joined_as_a_fresh_run_joins(hand: &Hand) {
    let fresh = hand.copy();
    let run = fresh.run(&["font", "join", "on", "--redraw", "--no-legibility"]);
    assert_eq!(
        differing(&hand.glyphs(), &fresh.glyphs()),
        Vec::<String>::new(),
        "a fresh run of `font join on --redraw` changed these glyphs: {}",
        run["counts"]
    );
}

#[test]
fn a_latin_hand_joins_as_a_fresh_run_would_after_two_pen_changes() {
    let hand = latin();
    hand.set_pen(HEAVY);
    hand.set_pen(LIGHT);
    assert_joined_as_a_fresh_run_joins(&hand);
}

#[test]
fn a_cyrillic_hand_joins_as_a_fresh_run_would_after_a_pen_change() {
    let hand = cyrillic();
    hand.set_pen(HEAVY);
    assert_joined_as_a_fresh_run_joins(&hand);
}

#[test]
fn a_hand_of_two_scripts_joins_as_a_fresh_run_would_after_a_pen_change() {
    let hand = latin_and_cyrillic();
    hand.set_pen(HEAVY);
    assert_joined_as_a_fresh_run_joins(&hand);
}

#[test]
fn the_joins_do_not_depend_on_the_pens_that_the_font_had_before() {
    for hand in [latin(), cyrillic()] {
        let direct = hand.copy();
        hand.set_pen(HEAVY);
        hand.set_pen(LIGHT);
        direct.set_pen(LIGHT);
        // Each glyph with the records of its joins. The place of a form in
        // the font's order is left out: a form that went and came back
        // stands at the end.
        let recorded = "outline,strokes,components,anchors,advance,joins,joins_drawn_from";
        assert_eq!(
            differing(&hand.shown(recorded), &direct.shown(recorded)),
            Vec::<String>::new(),
            "the font after two pen changes is not the font after the second alone"
        );
    }
}

#[test]
fn one_undo_gives_back_every_form_as_it_was() {
    let hand = latin();
    let before = hand.copy();
    // The change must move the set of forms, or the test proves nothing
    // about the forms that come and go.
    let forms = |hand: &Hand| -> Vec<String> {
        hand.shown("advance")
            .iter()
            .filter_map(|g| g["glyph"]["name"].as_str().or_else(|| g["name"].as_str()))
            .filter(|name| name.contains(".join_"))
            .map(str::to_owned)
            .collect()
    };
    hand.set_pen(HEAVY);
    assert_ne!(
        forms(&hand),
        forms(&before),
        "the pen change left the set of forms as it was: choose a pen that moves it"
    );
    let change = hand.latest_change();
    hand.run(&["undo", "--id", &change]);
    assert_eq!(
        differing(&hand.glyphs_in_full(), &before.glyphs_in_full()),
        Vec::<String>::new(),
        "undo did not give these glyphs back as they were"
    );
    assert_eq!(
        hand.run(&["font", "join", "style"]),
        before.run(&["font", "join", "style"]),
        "undo did not give the join style back"
    );
    // Redo makes the change again, as the command made it.
    hand.run(&["redo", "--id", &change]);
    let direct = before.copy();
    direct.set_pen(HEAVY);
    assert_eq!(
        differing(&hand.glyphs_in_full(), &direct.glyphs_in_full()),
        Vec::<String>::new(),
        "redo did not make the change again"
    );
}

#[test]
fn the_same_pen_set_again_changes_no_glyph() {
    let hand = latin();
    hand.set_pen(HEAVY);
    let once = hand.copy();
    hand.set_pen(HEAVY);
    assert_eq!(
        differing(&hand.glyphs_in_full(), &once.glyphs_in_full()),
        Vec::<String>::new(),
        "setting the same pen again changed these glyphs"
    );
}

#[test]
fn a_joined_hand_rebuilds_to_itself_after_two_pen_changes() {
    let hand = latin();
    hand.set_pen(HEAVY);
    hand.set_pen(LIGHT);
    let rebuilt = hand.run(&["font", "rebuild", "--onto", "latin-cursive", "--dry-run"]);
    assert_eq!(
        rebuilt["glyphs"],
        serde_json::json!([]),
        "the rebuild would change glyphs of a font that nobody touched"
    );
    assert_eq!(rebuilt["skipped"], serde_json::json!([]), "{rebuilt}");
}

/// A stand-in for `loveletter-ocr`. It reads each picture as the word at the
/// end of its name (`<n>-<joined|apart>-<word>.png`), but a joined Глеб as
/// Плеб. It writes every call to `calls.log` beside it.
#[cfg(unix)]
fn reader_that_misreads_gleb(dir: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let script = dir.join("stand-in-reader.sh");
    std::fs::write(
        &script,
        r#"#!/bin/sh
echo called >> "$(dirname "$0")/calls.log"
for picture in "$@"; do
  case "$picture" in *.png) ;; *) continue ;; esac
  base=$(basename "$picture" .png)
  rest=${base#*-}; how=${rest%%-*}; word=${rest#*-}
  if [ "$how" = joined ] && [ "$word" = "Глеб" ]; then word="Плеб"; fi
  printf '{"width":100,"height":20,"lines":[{"text":"%s","box":[0,0,100,20]}]}\n' "$word"
done
"#,
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    script
}

/// The ink cannot tell how a word reads. So a capital that a reading set
/// apart stays apart through a pen change, although its ink meets the next
/// letter under the new pen too. The next `font join on` reads it again.
/// The misreading comes from a stand-in reader.
#[cfg(unix)]
#[test]
fn a_capital_that_a_reading_set_apart_stays_apart_until_it_is_read_again() {
    let hand = cyrillic();
    // By ink alone, Г leads into the next letter under either pen.
    let by_ink = hand.copy();
    by_ink.set_pen(HEAVY);
    let has = |hand: &Hand, name: &str| {
        hand.shown("advance")
            .iter()
            .any(|g| g["glyph"]["name"] == name)
    };
    assert!(has(&hand, "Ge-cy.join_out") && has(&by_ink, "Ge-cy.join_out"));

    let reader = reader_that_misreads_gleb(hand.dir.path());
    let config = hand.dir.path().join("config");
    let join_on_read = || {
        let out = loveletter()
            .env("LOVELETTER_OCR", &reader)
            .env("LOVELETTER_CONFIG_DIR", &config)
            .arg("--font")
            .arg(hand.font())
            .args(["font", "join", "on"])
            .output()
            .unwrap();
        let v: Value = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
        assert!(v["ok"] == true, "{v}");
        v["result"].clone()
    };
    let read = join_on_read();
    assert_eq!(read["capitals"]["by"], "legibility", "{}", read["capitals"]);
    assert!(!has(&hand, "Ge-cy.join_out"), "the reading set Г apart");

    hand.set_pen(HEAVY);
    assert!(
        !has(&hand, "Ge-cy.join_out"),
        "the pen change joined a capital that a reading had set apart"
    );
    // Every other glyph is as the ink alone decides it.
    let other = differing(&hand.glyphs(), &by_ink.glyphs());
    assert_eq!(other, vec!["Ge-cy.join_out".to_owned()]);

    // The next run reads the capitals under the new pen, Г among them.
    let again = join_on_read();
    assert!(
        again["capitals"]["read_now"].as_u64().unwrap() > 0,
        "{}",
        again["capitals"]
    );
    let apart = again["skipped"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["glyph"] == "Ge-cy")
        .unwrap_or_else(|| panic!("Г stands apart: {}", again["skipped"]));
    assert!(
        apart["reason"]
            .as_str()
            .unwrap()
            .starts_with("joined, Глеб read as Плеб"),
        "{apart}"
    );
}

/// A pen change that shares its undo step with another change (`batch`)
/// comes back whole too. The undo puts the other change back first, and the
/// forms that follow it are then drawn under the pen that is about to go.
/// The step keeps every form as it was, so none of those drawings stays.
#[test]
fn one_undo_gives_back_a_batch_that_changes_the_pen_and_a_letter() {
    let hand = latin();
    let before = hand.copy();
    let mut style = hand.run(&["font", "info"])["style"].clone();
    style["pen"] = serde_json::from_str(HEAVY).unwrap();
    let ops = serde_json::json!([
        { "op": "set_style", "style": style },
        { "op": "set_advance", "glyph": "A", "advance": 500 },
    ]);
    hand.run(&["batch", "--ops", &ops.to_string()]);
    let change = hand.latest_change();
    hand.run(&["undo", "--id", &change]);
    assert_eq!(
        differing(&hand.glyphs_in_full(), &before.glyphs_in_full()),
        Vec::<String>::new(),
        "undo did not give these glyphs back as they were"
    );
}
