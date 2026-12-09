//! CLI blackbox test: on a font that is already joined, `font join on`
//! redraws only the forms whose letter changed since the forms were drawn
//! from it. A run with nothing to draw applies nothing, writes nothing and
//! records nothing. The test sits below the UI layer because the
//! accessibility tree does not show which glyphs a run touches, what the
//! history records or what the files hold.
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

fn new_font(dir: &Path, template: &str) -> PathBuf {
    crate::fixtures::font_into(dir, &["--family", "Demo", "--template", template], &[])
}

/// A hash of what `glyph show` reports for every glyph, by name, so that a
/// change to one glyph shows up.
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

/// Every file under `dir`, by path, with its contents.
fn files_under(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        for entry in std::fs::read_dir(&d).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                todo.push(path);
            } else {
                out.insert(path.clone(), std::fs::read(&path).unwrap());
            }
        }
    }
    out
}

fn names(v: &Value) -> Vec<String> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|s| s.as_str().unwrap().to_owned())
        .collect()
}

/// A run that changed nothing: nothing applied, no new history entry, no
/// file written again, and the reply counts the letters whose forms are
/// unchanged.
fn assert_nothing_to_draw(
    ds: &Path,
    ufo: &Path,
    history: &Value,
    files: &BTreeMap<PathBuf, Vec<u8>>,
) {
    let joined = ok(ds, &["font", "join", "on", "--no-legibility"]);
    assert_eq!(joined["reply"], Value::Null, "nothing applied: {joined}");
    assert_eq!(joined["redrawn"], serde_json::json!([]), "{joined}");
    assert!(
        joined["unchanged"].as_u64().is_some_and(|n| n > 0),
        "the letters whose forms stand are counted: {joined}"
    );
    assert!(
        joined["next_step"]
            .as_str()
            .is_some_and(|s| s.contains("nothing to draw again") && s.contains("--redraw")),
        "the reply says why nothing was drawn and how to draw everything: {joined}"
    );
    assert!(
        joined["letters"].as_array().is_some_and(|l| !l.is_empty()),
        "the letters that join are still named: {joined}"
    );
    assert_eq!(&ok(ds, &["history"]), history, "no new history entry");
    assert!(&files_under(ufo) == files, "no file was written again");
}

#[test]
fn join_on_draws_again_only_the_letters_drawn_again_since_their_forms_were() {
    let dir = tempfile::tempdir().unwrap();
    // A joined-hand font starts joined, with its forms drawn by this engine.
    let ds = new_font(dir.path(), "latin-cursive");
    let ufo = dir.path().join("Demo-Regular.ufo");

    // Every form records what it was drawn from.
    let form = ok(&ds, &["glyph", "show", "o.join_alone"]);
    let from = &form["glyph"]["joins_drawn_from"];
    assert!(
        from["letter_drawing"]
            .as_str()
            .is_some_and(|s| !s.is_empty())
            && from["joins"].as_str().is_some_and(|s| !s.is_empty()),
        "a form carries its letter's drawing and the joins it was drawn for: {form}"
    );

    // 1. Nothing changed since: nothing to draw, nothing recorded.
    let history = ok(&ds, &["history"]);
    let files = files_under(&ufo);
    assert_nothing_to_draw(&ds, &ufo, &history, &files);

    // 2. A letter edited through the tool. Its own forms follow in the same
    // change, with its ends as drawn. So the run after it draws only what
    // that change did not reach: the letter itself when it is drawn to join
    // (a join run rounds its ends onto their plugs), the forms of the
    // letters built on it (ò, ó, ô…), and of the few letters whose ways
    // moved against the new o (the tuning reads it). The run leaves the
    // forms of every other letter as they are. The person needs no flag.
    let shown = ok(&ds, &["glyph", "show", "o"]);
    let mut strokes = shown["glyph"]["strokes"].clone();
    let skeleton = strokes[0]["skeleton"].as_str().unwrap().to_owned();
    // The first point moved a little: a different drawing, still a letter.
    // The path starts `M x,y` or `M x y`; either way the first number is x.
    let after_m = skeleton.strip_prefix('M').unwrap().trim_start();
    let digits = after_m
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
        .unwrap_or(after_m.len());
    let x: f64 = after_m[..digits].parse().unwrap();
    strokes[0]["skeleton"] = Value::String(format!("M {} {}", x + 3.0, &after_m[digits..]));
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
    let before = glyph_hashes(&ds);
    let joined = ok(&ds, &["font", "join", "on", "--no-legibility"]);
    let redrawn = names(&joined["redrawn"]);
    assert!(
        redrawn.iter().any(|l| l.starts_with('o') && l != "o")
            && redrawn.iter().all(|l| before.contains_key(l)),
        "the letters built on o, whose forms its edit did not reach, and the neighbours retuned against it: {joined}"
    );
    assert!(
        redrawn.len() * 4 < joined["letters"].as_array().unwrap().len(),
        "a few letters, not the font: {joined}"
    );
    assert_eq!(
        joined["unchanged"].as_u64().unwrap() as usize + redrawn.len(),
        joined["letters"].as_array().unwrap().len(),
        "every other letter's forms were left as they are: {joined}"
    );
    let after = glyph_hashes(&ds);
    let moved: Vec<&String> = after
        .iter()
        .filter(|(name, hash)| before.get(*name) != Some(*hash))
        .map(|(name, _)| name)
        .collect();
    // A letter drawn to join is its own form, so it may move with them.
    assert!(
        !moved.is_empty()
            && moved.iter().all(|n| {
                let letter = n
                    .split_once(".join_")
                    .map_or(n.as_str(), |(letter, _)| letter);
                redrawn.iter().any(|r| r == letter)
            }),
        "only the forms of the letters drawn again moved: {moved:?}"
    );
    // Nothing is left to draw after it.
    let history = ok(&ds, &["history"]);
    let files = files_under(&ufo);
    assert_nothing_to_draw(&ds, &ufo, &history, &files);

    // 3. A letter edited outside the tool: another editor rewrote its file,
    // so nothing followed the edit. The next run draws the forms of that
    // letter again. It also retunes against it the forms of the letters
    // built on it and of its neighbours. No other glyph moves.
    let glif = ufo.join("glyphs").join("o.glif");
    let text = std::fs::read_to_string(&glif).unwrap();
    let stored = ok(&ds, &["glyph", "show", "o"])["glyph"]["strokes"][0]["skeleton"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        text.contains(&stored),
        "the file holds the skeleton as shown"
    );
    let after_m = stored.strip_prefix('M').unwrap().trim_start();
    let digits = after_m
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
        .unwrap_or(after_m.len());
    let x: f64 = after_m[..digits].parse().unwrap();
    let moved_again = format!("M {} {}", x + 4.0, &after_m[digits..]);
    std::fs::write(&glif, text.replacen(&stored, &moved_again, 1)).unwrap();
    let before = glyph_hashes(&ds);
    let joined = ok(&ds, &["font", "join", "on", "--no-legibility"]);
    let redrawn = names(&joined["redrawn"]);
    assert!(
        redrawn.iter().any(|l| l == "o")
            && redrawn.iter().any(|l| l.starts_with('o') && l != "o")
            && redrawn.iter().all(|l| before.contains_key(l))
            && redrawn.len() * 4 < joined["letters"].as_array().unwrap().len(),
        "o, the letters built on it and the neighbours retuned against it, a few: {joined}"
    );
    assert_ne!(
        joined["reply"],
        Value::Null,
        "o's forms were drawn again: {joined}"
    );
    assert_eq!(
        joined["unchanged"].as_u64().unwrap() as usize + redrawn.len(),
        joined["letters"].as_array().unwrap().len(),
        "every other letter's forms were left as they are: {joined}"
    );
    let after = glyph_hashes(&ds);
    let changed: Vec<&String> = after
        .iter()
        .filter(|(name, hash)| before.get(*name) != Some(*hash))
        .map(|(name, _)| name)
        .collect();
    assert!(
        changed.iter().any(|n| n.starts_with("o.join_"))
            && changed.iter().all(|n| {
                *n == "o"
                    || n.split_once(".join_")
                        .is_some_and(|(letter, _)| redrawn.iter().any(|r| r == letter))
            }),
        "only o (its anchors) and the forms of the letters drawn again moved: {changed:?}"
    );

    // 4. Run again: nothing to draw, and nothing recorded.
    let history = ok(&ds, &["history"]);
    let files = files_under(&ufo);
    assert_nothing_to_draw(&ds, &ufo, &history, &files);
}

/// Copy every file under `from` to the same path under `to`.
fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), &target).unwrap();
        }
    }
}

/// A hash of the drawing of every glyph, by name: what `glyph show` reports,
/// minus the engine's record of what it drew the glyph from. Two fonts with
/// the same drawings compare equal, whatever each run recorded.
fn drawing_hashes(font: &Path) -> BTreeMap<String, u64> {
    let shown = ok(font, &["glyph", "show", "--all"]);
    let mut out = BTreeMap::new();
    for entry in shown["glyphs"].as_array().unwrap() {
        let mut glyph = entry["glyph"].clone();
        let name = glyph["name"].as_str().unwrap().to_owned();
        glyph.as_object_mut().unwrap().remove("joins_drawn_from");
        let mut h = std::collections::hash_map::DefaultHasher::new();
        glyph.to_string().hash(&mut h);
        out.insert(name, h.finish());
    }
    out
}

/// The first point of the first stroke moved by `dx`: a different drawing,
/// still a letter.
fn nudged(strokes: &Value, dx: f64) -> Value {
    let mut strokes = strokes.clone();
    let skeleton = strokes[0]["skeleton"].as_str().unwrap().to_owned();
    // The path starts `M x,y` or `M x y`; either way the first number is x.
    let after_m = skeleton.strip_prefix('M').unwrap().trim_start();
    let digits = after_m
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
        .unwrap_or(after_m.len());
    let x: f64 = after_m[..digits].parse().unwrap();
    strokes[0]["skeleton"] = Value::String(format!("M {} {}", x + dx, &after_m[digits..]));
    strokes
}

#[test]
fn join_on_after_one_letters_edit_leaves_the_font_as_a_whole_run_would() {
    // A joined font, with its `o` redrawn through the tool. Its own forms
    // follow in that change, tuned against the other letters as they were.
    // The run after it tunes every letter again and draws only what would
    // come out differently. So it leaves the same font that a whole run
    // (`--redraw`: every letter tuned together, every form drawn) leaves,
    // form for form, at the cost of a few letters.
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "latin-cursive");
    // Turn natural variation on, so that the test also compares the variants
    // drawn from the forms, and the reply tells them apart from the forms.
    ok(&ds, &["font", "variants", "on"]);
    let strokes = ok(&ds, &["glyph", "show", "o"])["glyph"]["strokes"].clone();
    ok(
        &ds,
        &[
            "glyph",
            "set-skeleton",
            "o",
            "--strokes",
            &nudged(&strokes, 3.0).to_string(),
        ],
    );
    let whole = tempfile::tempdir().unwrap();
    copy_dir(dir.path(), whole.path());
    let ds_whole = whole.path().join("Demo.designspace");

    let after = ok(&ds, &["font", "join", "on", "--no-legibility"]);
    let redrawn = ok(
        &ds_whole,
        &["font", "join", "on", "--no-legibility", "--redraw"],
    );
    assert_eq!(
        drawing_hashes(&ds),
        drawing_hashes(&ds_whole),
        "the run after the edit leaves the font a whole run leaves: {after}\n{redrawn}"
    );
    assert_eq!(
        ok(&ds, &["font", "join", "style"])["style"],
        ok(&ds_whole, &["font", "join", "style"])["style"]
    );
    assert!(
        after["unchanged"].as_u64().unwrap() > 0
            && names(&after["redrawn"]).len() * 4 < after["letters"].as_array().unwrap().len(),
        "a few letters drawn, not the font: {after}"
    );
    // The reply names the joined forms that the run drew separately from the
    // variants drawn from them at the end of the batch, and counts each. An
    // agent that counts the forms does not get the variants as forms.
    let forms = names(&after["forms"]);
    let variants = names(&after["variants"]);
    assert!(!forms.is_empty() && !variants.is_empty(), "{after}");
    assert!(
        forms
            .iter()
            .all(|f| f.contains(".join_") && !f.ends_with(".v2") && !f.ends_with(".v3")),
        "{forms:?}"
    );
    assert!(
        variants
            .iter()
            .all(|v| v.ends_with(".v2") || v.ends_with(".v3")),
        "{variants:?}"
    );
    assert_eq!(after["counts"]["forms"], forms.len(), "{after}");
    assert_eq!(after["counts"]["variants"], variants.len(), "{after}");
    assert_eq!(
        after["counts"]["letters"],
        after["letters"].as_array().unwrap().len(),
        "{after}"
    );
    // Both fonts are in a steady state: nothing is left to draw on either.
    for font in [&ds, &ds_whole] {
        let again = ok(font, &["font", "join", "on", "--no-legibility"]);
        assert_eq!(
            again["reply"],
            Value::Null,
            "nothing to draw again: {again}"
        );
    }
}

/// Each letter is tuned against the others, so a letter set apart changes
/// what the others' forms should be. The run after it tunes the set again
/// and records the new set on every form; the run after that has nothing to
/// draw.
#[test]
fn join_on_after_a_letter_is_set_apart_tunes_the_set_again() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "latin-cursive");
    let ufo = dir.path().join("Demo-Regular.ufo");
    let joins_of = |name: &str| {
        ok(&ds, &["glyph", "show", name])["glyph"]["joins_drawn_from"]["joins"].clone()
    };
    let before = joins_of("o.join_alone");
    assert!(before.is_string(), "{before}");

    ok(&ds, &["glyph", "join", "s", "off"]);
    let joined = ok(&ds, &["font", "join", "on", "--no-legibility"]);
    assert_ne!(
        joined["reply"],
        Value::Null,
        "the set without s is tuned again: {joined}"
    );
    assert!(
        !names(&joined["letters"]).iter().any(|l| l == "s"),
        "s stands apart: {joined}"
    );
    assert_ne!(
        joins_of("o.join_alone"),
        before,
        "every form records the joins with the letters that join now"
    );

    let history = ok(&ds, &["history"]);
    let files = files_under(&ufo);
    assert_nothing_to_draw(&ds, &ufo, &history, &files);
}

/// The forms that follow an edit keep the ends of a letter drawn to join as
/// drawn: only a join run may round them onto their plugs. Under a pointed
/// pen a flat-cut entry falls short of its plug, so after the edit that cuts
/// it flat the run draws that letter again, and the run after that has
/// nothing to draw.
#[test]
fn join_on_after_an_edit_that_cuts_an_end_flat_draws_the_letter_again() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "latin-cursive");
    let ufo = dir.path().join("Demo-Regular.ufo");
    let pen = serde_json::json!({ "shape": "pointed", "width": 85.0, "contrast": 0.0, "hairline": 0.3, "shade": 0.5 });
    ok(&ds, &["font", "set-style", "--pen", &pen.to_string()]);
    ok(&ds, &["font", "join", "on", "--no-legibility"]);
    let mut strokes = ok(&ds, &["glyph", "show", "r"])["glyph"]["strokes"].clone();
    for s in strokes.as_array_mut().unwrap() {
        if s["id"] == "entry" {
            s["start"] = serde_json::json!({ "kind": "butt" });
        }
    }
    ok(
        &ds,
        &[
            "glyph",
            "set-skeleton",
            "r",
            "--strokes",
            &strokes.to_string(),
        ],
    );
    let flat = ok(&ds, &["glyph", "show", "r"])["glyph"]["outline"].clone();

    let joined = ok(&ds, &["font", "join", "on", "--no-legibility"]);
    let redrawn = names(&joined["redrawn"]);
    assert!(
        redrawn.iter().any(|l| l == "r"),
        "r's flat entry waits for a join run to round it: {joined}"
    );
    assert_ne!(
        ok(&ds, &["glyph", "show", "r"])["glyph"]["outline"],
        flat,
        "the run rounded the entry that the edit left flat"
    );

    let history = ok(&ds, &["history"]);
    let files = files_under(&ufo);
    assert_nothing_to_draw(&ds, &ufo, &history, &files);
}
