//! CLI blackbox tests: undo and redo write the font's files back to the
//! byte.
//!
//! - Undoing a hand edit to a joined form also removes its mark.
//! - A form drawn with a slowing pen is saved with the outline that its own
//!   strokes give when they are drawn again.
//! - An outline that an older Loveletter drew slightly off what this one
//!   draws comes back to the digit.
//! - A negative zero is written as zero.
//! - Undo and redo of several changes at once give back each end.
//!
//! These tests sit below the UI layer because the bytes of a font's files
//! are not in the accessibility tree.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::collections::BTreeMap;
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

fn ok(font: &Path, args: &[&str]) -> Value {
    let out = loveletter()
        .arg("--font")
        .arg(font)
        .args(args)
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
    assert!(v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

/// A font from `template` with every placeholder accepted.
fn derived_font(dir: &Path, template: &str) -> PathBuf {
    crate::fixtures::font_into(
        dir,
        &["--family", "Demo", "--template", template],
        &[&["glyph", "derive", "--all"]],
    )
}

/// Every file of the package, by its path in it, with its bytes.
fn bytes(ufo: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                let rel = path.strip_prefix(root).unwrap().to_path_buf();
                out.insert(rel, std::fs::read(&path).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(ufo, ufo, &mut out);
    out
}

/// The files of two snapshots that are not the same bytes.
fn differing(a: &BTreeMap<PathBuf, Vec<u8>>, b: &BTreeMap<PathBuf, Vec<u8>>) -> Vec<PathBuf> {
    a.keys()
        .chain(b.keys())
        .filter(|p| a.get(*p) != b.get(*p))
        .cloned()
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect()
}

fn latest(ds: &Path) -> String {
    ok(ds, &["history", "--limit", "1"])["entries"][0]["id"].to_string()
}

fn glyph(ds: &Path, name: &str) -> Value {
    ok(ds, &["glyph", "show", name])["glyph"].clone()
}

/// A fix by hand to a joined form: new strokes, marked as the person's.
const HAND_STROKES: &str = r#"[{"id":"tail","role":"stem","skeleton":"M 60 0 L 300 420"}]"#;

/// A hand edit marks the joined form as the person's. Undo removes the edit
/// and the mark together, so the font's files are what they were. Redo
/// restores both.
#[test]
fn undo_of_a_hand_edit_to_a_joined_form_takes_its_mark_back() {
    let dir = tempfile::tempdir().unwrap();
    let ds = derived_font(dir.path(), "latin-basic");
    let ufo = dir.path().join("Demo-Regular.ufo");
    ok(&ds, &["font", "join", "on", "--force", "--no-legibility"]);
    let before = bytes(&ufo);

    ok(
        &ds,
        &[
            "glyph",
            "set-skeleton",
            "s.join_out",
            "--strokes",
            HAND_STROKES,
        ],
    );
    let edited = glyph(&ds, "s.join_out");
    assert!(
        edited["join_form_by_hand"]["letter_drawing"].is_string(),
        "{edited}"
    );
    let after = bytes(&ufo);

    let id = latest(&ds);
    ok(&ds, &["undo", "--id", &id]);
    let undone = glyph(&ds, "s.join_out");
    assert_eq!(undone["join_form_by_hand"], Value::Null, "{undone}");
    assert_eq!(differing(&before, &bytes(&ufo)), Vec::<PathBuf>::new());

    ok(&ds, &["redo", "--id", &id]);
    assert_eq!(glyph(&ds, "s.join_out"), edited);
    assert_eq!(differing(&after, &bytes(&ufo)), Vec::<PathBuf>::new());
}

/// A pen that slows continues through a letter's plugs, which its `entry`
/// and `exit` anchors mark. Every glyph that `font join on` draws with such a
/// pen is saved with the outline that its strokes and anchors produce. So a
/// glyph put back without its outline is drawn again to exactly the outline
/// that it had.
#[test]
fn a_font_joined_with_a_slowing_pen_draws_again_as_saved() {
    let dir = tempfile::tempdir().unwrap();
    let ds = derived_font(dir.path(), "latin-cursive");
    let pen = json!({ "shape": "round", "width": 80.0, "contrast": 0.0, "speed": 0.6 });
    ok(&ds, &["font", "set-style", "--pen", &pen.to_string()]);
    ok(&ds, &["font", "join", "on", "--no-legibility"]);

    let shown = ok(&ds, &["glyph", "show", "--all"]);
    let outlines: BTreeMap<String, Value> = shown["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            let g = &e["glyph"];
            (g["name"].as_str().unwrap().to_owned(), g["outline"].clone())
        })
        .collect();
    assert!(outlines.keys().any(|n| n.contains(".join_")), "joined");
    // Every glyph put back as shown, its outline left for its strokes to draw.
    let mut stripped = shown.clone();
    for e in stripped["glyphs"].as_array_mut().unwrap() {
        e["glyph"].as_object_mut().unwrap().remove("outline");
    }
    let file = dir.path().join("stripped.json");
    std::fs::write(&file, stripped.to_string()).unwrap();
    let from_file = format!("@{}", file.display());
    ok(&ds, &["glyph", "restore", "--glyph", &from_file]);
    let redrawn = ok(&ds, &["glyph", "show", "--all"]);
    let differ: Vec<&str> = redrawn["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| &e["glyph"])
        .filter(|g| outlines.get(g["name"].as_str().unwrap()) != Some(&g["outline"]))
        .map(|g| g["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        differ,
        Vec::<&str>::new(),
        "drawn again otherwise than saved"
    );
}

/// An outline that an older Loveletter drew is slightly off what this one
/// draws (here by three ten-millionths of a unit). A change that keeps the
/// whole glyph in its record keeps that outline too. So undo writes the file
/// back to the digit, and redo writes the changed one.
#[test]
fn undo_and_redo_write_back_an_outline_an_older_loveletter_drew() {
    let dir = tempfile::tempdir().unwrap();
    let ds = derived_font(dir.path(), "latin-basic");
    let glif = dir.path().join("Demo-Regular.ufo/glyphs/o.glif");
    let text = std::fs::read_to_string(&glif).unwrap();
    let at = text.find("<point x=\"").unwrap() + "<point x=\"".len();
    let end = at + text[at..].find('"').unwrap();
    let x: f64 = text[at..end].parse().unwrap();
    let older = format!("{}{}{}", &text[..at], x + 3e-7, &text[end..]);
    std::fs::write(&glif, &older).unwrap();

    let mut o = ok(&ds, &["glyph", "show", "o"]);
    let advance = o["glyph"]["advance"].as_f64().unwrap();
    o["glyph"]["advance"] = json!(advance + 10.0);
    ok(&ds, &["glyph", "restore", "--glyph", &o.to_string()]);
    let changed = std::fs::read_to_string(&glif).unwrap();
    assert_ne!(changed, older);

    let id = latest(&ds);
    ok(&ds, &["undo", "--id", &id]);
    assert_eq!(std::fs::read_to_string(&glif).unwrap(), older);
    ok(&ds, &["redo", "--id", &id]);
    assert_eq!(std::fs::read_to_string(&glif).unwrap(), changed);
}

/// An anchor at a negative zero (a mirrored part's foot, `-1 * 0`) is kept
/// and written as zero. The file contains `0`, never `-0`, so the same place
/// reached in two ways gives the same file.
#[test]
fn a_negative_zero_anchor_is_written_as_zero() {
    let dir = tempfile::tempdir().unwrap();
    let ds = derived_font(dir.path(), "latin-basic");
    let glif = dir.path().join("Demo-Regular.ufo/glyphs/o.glif");
    let anchors = r#"[{"name":"bottom","x":-0.0,"y":-0.0}]"#;
    ok(&ds, &["glyph", "set-anchors", "o", "--anchors", anchors]);
    let text = std::fs::read_to_string(&glif).unwrap();
    assert!(
        text.contains(r#"<anchor name="bottom" x="0" y="0"/>"#),
        "{text}"
    );
    assert!(!text.contains("\"-0\""), "{text}");
    assert_eq!(
        glyph(&ds, "o")["anchors"],
        json!([{ "name": "bottom", "x": 0.0, "y": 0.0 }])
    );
}

/// A variant as an older Loveletter drew it: its first outline point and
/// the first point of its first stroke half a unit along, in its `.glif`.
fn drawn_by_an_older_build(glif: &Path) -> String {
    let text = std::fs::read_to_string(glif).unwrap();
    let nudge = |text: &str, from: &str, to: char| -> String {
        let at = text.find(from).unwrap() + from.len();
        let end = at + text[at..].find(to).unwrap();
        let v: f64 = text[at..end].parse().unwrap();
        format!("{}{}{}", &text[..at], v + 0.5, &text[end..])
    };
    let older = nudge(&nudge(&text, "<point x=\"", '"'), "<string>M", ',');
    std::fs::write(glif, &older).unwrap();
    older
}

/// The variants that a change draws again come back on undo as they were, to
/// the byte. This holds even where this build would draw them differently
/// from the letters put back (as after an upgrade). Each of these changes
/// records the variants that it replaced or removed: `font join off` (the
/// forms' variants go with the forms), `font variants on` with another
/// amount, and an edit to a letter. Redo draws them again as the change did.
#[test]
fn undo_gives_back_the_variants_that_were_there() {
    let dir = tempfile::tempdir().unwrap();
    let ds = derived_font(dir.path(), "latin-cursive");
    let ufo = dir.path().join("Demo-Regular.ufo");
    ok(&ds, &["font", "join", "on", "--no-legibility"]);
    ok(&ds, &["font", "variants", "on"]);
    let glyphs = ufo.join("glyphs");
    for change in [
        vec!["font", "join", "off"],
        vec!["font", "variants", "on", "--amount", "0.5"],
        vec!["glyph", "set-pen-scale", "a", "--scale", "1.1"],
    ] {
        let letter = drawn_by_an_older_build(&glyphs.join("a.v2.glif"));
        let form = drawn_by_an_older_build(&glyphs.join("a.join_out.v3.glif"));
        let before = bytes(&ufo);
        ok(&ds, &change);
        let after = bytes(&ufo);
        let now = |name: &str| std::fs::read_to_string(glyphs.join(name)).ok();
        assert!(
            now("a.v2.glif").as_ref() != Some(&letter)
                || now("a.join_out.v3.glif").as_ref() != Some(&form),
            "{change:?} draws a variant again or takes it out"
        );
        let id = latest(&ds);
        ok(&ds, &["undo", "--id", &id]);
        assert_eq!(
            std::fs::read_to_string(glyphs.join("a.join_out.v3.glif")).unwrap(),
            form,
            "undo of {change:?} gives the form's variant back"
        );
        assert_eq!(
            differing(&before, &bytes(&ufo)),
            Vec::<PathBuf>::new(),
            "undo of {change:?}"
        );
        ok(&ds, &["redo", "--id", &id]);
        assert_eq!(
            differing(&after, &bytes(&ufo)),
            Vec::<PathBuf>::new(),
            "redo of {change:?}"
        );
        ok(&ds, &["undo", "--id", &id]);
    }
}

/// The entry stroke's start of `r`, as `glyph show` reports it.
fn entry_start(ds: &Path) -> Value {
    glyph(ds, "r")["strokes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == "entry")
        .expect("r has an entry stroke")["start"]
        .clone()
}

/// A letter drawn to join keeps the ends that a person draws. Here the font
/// is joined and has a pointed pen, whose upstroke ink falls short of a
/// flat-cut start. Setting `r`'s entry to start flat leaves it flat. Setting
/// its strokes again unchanged leaves it as it is. The join follows the edit
/// by placing the letter's anchors and drawing its forms, not by rounding the
/// person's ends. Only `font join on` may round them, as a change of its own.
/// Undo writes every file back to the byte, including the joined forms that
/// the edit drew again, and redo writes the edited ones. This was found on a
/// copy of a joined script font. There, an edit that changed nothing made the
/// start round, and undo did not restore it.
#[test]
fn an_edit_to_a_letter_drawn_to_join_keeps_its_ends_and_undoes_exactly() {
    let dir = tempfile::tempdir().unwrap();
    let ds = derived_font(dir.path(), "latin-cursive");
    let ufo = dir.path().join("Demo-Regular.ufo");
    let pen = json!({ "shape": "pointed", "width": 85.0, "contrast": 0.0, "hairline": 0.3, "shade": 0.5 });
    ok(&ds, &["font", "set-style", "--pen", &pen.to_string()]);
    ok(&ds, &["font", "join", "on", "--no-legibility"]);
    let mut strokes = glyph(&ds, "r")["strokes"].clone();
    for s in strokes.as_array_mut().unwrap() {
        if s["id"] == "entry" {
            s["start"] = json!({ "kind": "butt" });
        }
    }
    let flat = strokes.to_string();
    ok(&ds, &["glyph", "set-skeleton", "r", "--strokes", &flat]);
    assert_eq!(entry_start(&ds), json!({ "kind": "butt" }));
    let before = bytes(&ufo);

    let same = glyph(&ds, "r")["strokes"].to_string();
    ok(&ds, &["glyph", "set-skeleton", "r", "--strokes", &same]);
    assert_eq!(entry_start(&ds), json!({ "kind": "butt" }));
    let after = bytes(&ufo);

    let id = latest(&ds);
    ok(&ds, &["undo", "--id", &id]);
    assert_eq!(entry_start(&ds), json!({ "kind": "butt" }));
    assert_eq!(differing(&before, &bytes(&ufo)), Vec::<PathBuf>::new());
    ok(&ds, &["redo", "--id", &id]);
    assert_eq!(differing(&after, &bytes(&ufo)), Vec::<PathBuf>::new());
}

/// Raise every outline point of a `.glif` by `dy` units: a mark as an older
/// build drew it.
fn raised(glif: &Path, dy: f64) {
    let text = std::fs::read_to_string(glif).unwrap();
    let mut out = String::new();
    let mut rest = text.as_str();
    while let Some(at) = rest.find("<point x=\"") {
        let (head, tail) = rest.split_at(at);
        out.push_str(head);
        let y_at = tail.find(" y=\"").unwrap() + " y=\"".len();
        let y_end = y_at + tail[y_at..].find('"').unwrap();
        let y: f64 = tail[y_at..y_end].parse().unwrap();
        out.push_str(&tail[..y_at]);
        out.push_str(&(y + dy).to_string());
        rest = &tail[y_end..];
    }
    out.push_str(rest);
    std::fs::write(glif, out).unwrap();
}

/// A join run draws a base letter again (here `a`, whose exit an older
/// engine left a unit off), and the accented letters on it follow. `å` is
/// drawn anew from the strokes of its parts. Suppose an older build drew a
/// part (the ring a few units higher) and wrote the accented letter's places
/// from that drawing. Then undo puts the accented letter back as it was: its
/// file, including the places, is the one that the run found. Redo writes
/// the run's files again.
#[test]
fn undo_of_a_join_run_gives_back_the_accented_letters_it_drew_again() {
    let dir = tempfile::tempdir().unwrap();
    let ds = derived_font(dir.path(), "latin-cursive");
    let ufo = dir.path().join("Demo-Regular.ufo");
    let glyphs = ufo.join("glyphs");
    raised(&glyphs.join("ringcomb.glif"), 3.0);
    // `å` written again from the font as it is read back, with its places
    // read off the raised ring, as the older build wrote them.
    let probe = r#"[{"name":"probe","x":0,"y":0}]"#;
    ok(&ds, &["glyph", "set-anchors", "aring", "--anchors", probe]);
    ok(&ds, &["glyph", "set-anchors", "aring", "--anchors", "[]"]);
    let a = std::fs::read_to_string(glyphs.join("a.glif")).unwrap();
    let at = a.find("<anchor name=\"exit\" x=\"").unwrap() + "<anchor name=\"exit\" x=\"".len();
    let end = at + a[at..].find('"').unwrap();
    let x: f64 = a[at..end].parse().unwrap();
    std::fs::write(
        glyphs.join("a.glif"),
        format!("{}{}{}", &a[..at], x - 1.0, &a[end..]),
    )
    .unwrap();
    let before = bytes(&ufo);
    let aring = std::fs::read_to_string(glyphs.join("aring.glif")).unwrap();

    ok(&ds, &["font", "join", "on", "--redraw", "--no-legibility"]);
    let after = bytes(&ufo);
    assert_ne!(
        std::fs::read_to_string(glyphs.join("aring.glif")).unwrap(),
        aring,
        "the run draws å again"
    );

    let id = latest(&ds);
    ok(&ds, &["undo", "--id", &id]);
    assert_eq!(differing(&before, &bytes(&ufo)), Vec::<PathBuf>::new());
    ok(&ds, &["redo", "--id", &id]);
    assert_eq!(differing(&after, &bytes(&ufo)), Vec::<PathBuf>::new());
}

/// A family-wide join is one change of the whole family. Undoing it in the
/// first style removes it from every style that it reached, each from its
/// own record. Bold's forms come back as Bold had them, not joined again.
/// The reply names the styles that the join reached. Redo joins every style
/// again as the run did. `--only` limits the undo to the one style.
#[test]
fn undo_of_a_family_wide_join_puts_every_style_back_from_its_own_record() {
    let dir = tempfile::tempdir().unwrap();
    let ds = derived_font(dir.path(), "latin-basic");
    ok(&ds, &["font", "add-style", "Bold"]);
    let regular = dir.path().join("Demo-Regular.ufo");
    let bold = dir.path().join("styles/Bold/Demo-Bold.ufo");
    assert!(bold.is_dir(), "Bold has a folder of its own");
    // Joined once and set apart again, so the files are in the format that a
    // joined font is written in (the format version never goes back).
    ok(&ds, &["font", "join", "on", "--force", "--no-legibility"]);
    ok(&ds, &["font", "join", "off"]);
    let (regular_before, bold_before) = (bytes(&regular), bytes(&bold));

    let joined = ok(&ds, &["font", "join", "on", "--force", "--no-legibility"]);
    assert_eq!(joined["reply"]["styles"][0]["style"], "Bold", "{joined}");
    assert_eq!(joined["reply"]["styles"][0]["carried"], true, "{joined}");
    let (regular_after, bold_after) = (bytes(&regular), bytes(&bold));
    assert_ne!(bold_after, bold_before, "Bold joined too");
    let bold_entry =
        ok(&ds, &["--in-style", "Bold", "history", "--limit", "1"])["entries"][0]["id"].to_string();

    let id = latest(&ds);
    let undone = ok(&ds, &["undo", "--id", &id]);
    assert_eq!(undone["styles"][0]["style"], "Bold", "{undone}");
    assert_eq!(undone["styles"][0]["carried"], true, "{undone}");
    assert_eq!(
        differing(&regular_before, &bytes(&regular)),
        Vec::<PathBuf>::new()
    );
    assert_eq!(
        differing(&bold_before, &bytes(&bold)),
        Vec::<PathBuf>::new()
    );
    let bold_history = ok(&ds, &["--in-style", "Bold", "history", "--limit", "1"]);
    assert_eq!(bold_history["entries"][0]["id"].to_string(), bold_entry);
    assert_eq!(
        bold_history["entries"][0]["applied"], false,
        "{bold_history}"
    );

    let redone = ok(&ds, &["redo", "--id", &id]);
    assert_eq!(redone["styles"][0]["carried"], true, "{redone}");
    assert_eq!(
        differing(&regular_after, &bytes(&regular)),
        Vec::<PathBuf>::new()
    );
    assert_eq!(differing(&bold_after, &bytes(&bold)), Vec::<PathBuf>::new());

    // When it is limited to the one style, the undo leaves Bold joined.
    let only = ok(&ds, &["--only", "undo", "--id", &id]);
    assert!(only.get("styles").is_none(), "{only}");
    assert_eq!(differing(&bold_after, &bytes(&bold)), Vec::<PathBuf>::new());
}

/// Every change that reaches the family is one change of the family, not
/// only a join. A skeleton edit and an anchor edit made in the first style
/// reach Bold. Undoing each one there also reverts Bold's part, from Bold's
/// own record. So the files of both styles are what they were, and the reply
/// names Bold. Redo makes the change again in both.
#[test]
fn undo_of_any_carried_edit_steps_every_style() {
    let dir = tempfile::tempdir().unwrap();
    let ds = derived_font(dir.path(), "latin-basic");
    ok(&ds, &["font", "add-style", "Bold"]);
    let regular = dir.path().join("Demo-Regular.ufo");
    let bold = dir.path().join("styles/Bold/Demo-Bold.ufo");
    let anchors = r#"[{"name":"top","x":250,"y":720}]"#;
    for change in [
        // On `x`, because no letter is built on it. `font add-style` writes
        // some of Bold's outlines off the grid that its drawings land on
        // (`oslash`, `lslash`). Undo writes a letter built on the edited one
        // as it draws that letter again.
        vec!["glyph", "set-skeleton", "x", "--strokes", HAND_STROKES],
        vec!["glyph", "set-anchors", "x", "--anchors", anchors],
    ] {
        let (regular_before, bold_before) = (bytes(&regular), bytes(&bold));
        let made = ok(&ds, &change);
        assert_eq!(made["styles"][0]["style"], "Bold", "{change:?}: {made}");
        assert_eq!(made["styles"][0]["carried"], true, "{change:?}: {made}");
        let (regular_after, bold_after) = (bytes(&regular), bytes(&bold));
        assert_ne!(bold_after, bold_before, "{change:?} reaches Bold");

        let id = latest(&ds);
        let undone = ok(&ds, &["undo", "--id", &id]);
        assert_eq!(undone["styles"][0]["style"], "Bold", "{change:?}: {undone}");
        assert_eq!(undone["styles"][0]["carried"], true, "{change:?}: {undone}");
        assert_eq!(
            differing(&regular_before, &bytes(&regular)),
            Vec::<PathBuf>::new(),
            "undo of {change:?} in Regular"
        );
        assert_eq!(
            differing(&bold_before, &bytes(&bold)),
            Vec::<PathBuf>::new(),
            "undo of {change:?} in Bold"
        );

        let redone = ok(&ds, &["redo", "--id", &id]);
        assert_eq!(redone["styles"][0]["carried"], true, "{change:?}: {redone}");
        assert_eq!(
            differing(&regular_after, &bytes(&regular)),
            Vec::<PathBuf>::new(),
            "redo of {change:?} in Regular"
        );
        assert_eq!(
            differing(&bold_after, &bytes(&bold)),
            Vec::<PathBuf>::new(),
            "redo of {change:?} in Bold"
        );
    }
}

/// The places where a letter takes accents are read off its ink when its
/// file is written (`loveletter.ink.*` anchors). So a file written from an
/// older drawing (a base that an older build drew, written again since)
/// holds places that this build reads a unit differently. A change that
/// writes the file again keeps those places in its record. Undo writes them
/// back as the file had them, and redo writes the ones that the change
/// wrote. This was found while undoing a join on a copy of a joined script
/// font, where four accented letters came back a unit off at the top.
#[test]
fn undo_writes_back_the_places_read_off_an_older_drawing() {
    let dir = tempfile::tempdir().unwrap();
    let ds = derived_font(dir.path(), "latin-basic");
    let ufo = dir.path().join("Demo-Regular.ufo");
    let glif = ufo.join("glyphs/aacute.glif");
    let text = std::fs::read_to_string(&glif).unwrap();
    let place = |name: &str, axis: &str| -> (usize, usize) {
        let el = text
            .find(&format!("identifier=\"loveletter.ink.{name}\""))
            .unwrap();
        let start = text[..el].rfind("<anchor ").unwrap();
        let key = format!(" {axis}=\"");
        let at = start + text[start..].find(&key).unwrap() + key.len();
        (at, at + text[at..].find('"').unwrap())
    };
    let (top_at, top_end) = place("top", "y");
    let top: f64 = text[top_at..top_end].parse().unwrap();
    let older = format!("{}{}{}", &text[..top_at], top + 1.0, &text[top_end..]);
    std::fs::write(&glif, &older).unwrap();
    let before = bytes(&ufo);

    ok(&ds, &["glyph", "set-pen-scale", "a", "--scale", "1.1"]);
    assert_ne!(
        std::fs::read_to_string(&glif).unwrap(),
        older,
        "the change writes á again"
    );
    let after = bytes(&ufo);

    let id = latest(&ds);
    ok(&ds, &["undo", "--id", &id]);
    assert_eq!(differing(&before, &bytes(&ufo)), Vec::<PathBuf>::new());
    ok(&ds, &["redo", "--id", &id]);
    assert_eq!(differing(&after, &bytes(&ufo)), Vec::<PathBuf>::new());
}

/// One undo of two changes and one redo of both write every file back to
/// the byte, at each end. Undo records the files of the newer change as they
/// are on disk, and those of the older one as the newer one's undo leaves
/// them. Redo writes those records back, and the history drops them again,
/// so it is as long after the redo as before the undo.
#[test]
fn undo_and_redo_of_two_changes_at_once_give_back_both_ends() {
    let dir = tempfile::tempdir().unwrap();
    let ds = derived_font(dir.path(), "latin-basic");
    let ufo = dir.path().join("Demo-Regular.ufo");
    let history = dir.path().join(".loveletter/history.jsonl");
    let before = bytes(&ufo);
    ok(&ds, &["glyph", "set-pen-scale", "a", "--scale", "1.1"]);
    let first = latest(&ds);
    ok(&ds, &["glyph", "set-pen-scale", "a", "--scale", "1.2"]);
    let second = latest(&ds);
    let after = bytes(&ufo);
    let length = std::fs::metadata(&history).unwrap().len();

    ok(&ds, &["undo", "--id", &second, "--id", &first]);
    assert_eq!(differing(&before, &bytes(&ufo)), Vec::<PathBuf>::new());
    ok(&ds, &["redo", "--id", &first, "--id", &second]);
    assert_eq!(differing(&after, &bytes(&ufo)), Vec::<PathBuf>::new());
    assert_eq!(std::fs::metadata(&history).unwrap().len(), length);
}

/// A letter's joined forms follow its pen scale whichever change sets it:
/// `glyph set-pen-scale` draws them again, as putting the letter back does,
/// so restoring the letter just scaled changes nothing (item 161).
#[test]
fn the_joined_forms_follow_the_letters_pen_scale() {
    let dir = tempfile::tempdir().unwrap();
    let ds = derived_font(dir.path(), "latin-cursive");
    ok(&ds, &["font", "join", "on", "--no-legibility"]);
    let forms = |ds: &Path| -> Vec<Value> {
        ["a.join_out", "a.join_alone"]
            .iter()
            .map(|name| ok(ds, &["glyph", "show", name])["glyph"]["outline"].clone())
            .collect()
    };
    let before = forms(&ds);
    ok(&ds, &["glyph", "set-pen-scale", "a", "--scale", "0.8"]);
    let scaled = forms(&ds);
    assert_ne!(before, scaled, "the forms follow the letter's pen scale");
    let a = ok(&ds, &["glyph", "show", "a"]).to_string();
    ok(&ds, &["glyph", "restore", "--glyph", &a]);
    assert_eq!(
        forms(&ds),
        scaled,
        "putting the letter back draws the same forms"
    );
}
