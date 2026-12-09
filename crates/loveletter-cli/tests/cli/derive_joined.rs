//! CLI blackbox tests: `glyph derive` of several glyphs in a font whose
//! letters join and vary.
//!
//! - `glyph derive --all` accepts every placeholder, names the joined forms
//!   and the variants that it drew, and leaves no lowercase letter for
//!   `font join on` to draw again.
//! - Undo and redo of that change write the font's files back to the byte.
//! - A letter and the letter that it is built on come out the same,
//!   whichever of the two the command names first.
//!
//! These tests sit below the UI layer because the bytes of a font's files
//! are not in the accessibility tree.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::collections::BTreeMap;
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
    assert!(v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

/// The joined hand of the `latin-cursive` template with natural variation
/// on. Every glyph is still a placeholder: the letters, their joined forms
/// and the variants of both.
fn joined_hand(dir: &Path) -> PathBuf {
    crate::fixtures::font_into(
        dir,
        &["--family", "Demo", "--template", "latin-cursive"],
        &[&["font", "variants", "on"]],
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

fn names(reply: &Value, key: &str) -> Vec<String> {
    reply[key]
        .as_array()
        .unwrap_or_else(|| panic!("`{key}` is a list: {reply}"))
        .iter()
        .map(|n| n.as_str().unwrap().to_owned())
        .collect()
}

/// `glyph derive --all` draws the joined forms of the letters that it
/// accepts once, from the letters as it leaves them, and their variants
/// once. So:
///
/// - the reply names the forms and the variants with the letters;
/// - no placeholder is left;
/// - a `font join on` right after it draws no lowercase letter again. It
///   judges the capitals against the lowercase letters, as it always does
///   once those are drawn again, and the count of letters that it draws is a
///   ceiling;
/// - undo writes every file back as it was, and redo writes the accepted
///   font back.
#[test]
fn derive_all_draws_the_forms_of_a_joined_hand_once_and_undo_restores_the_files() {
    let dir = tempfile::tempdir().unwrap();
    let ds = joined_hand(dir.path());
    let ufo = dir.path().join("Demo-Regular.ufo");
    let before = bytes(&ufo);
    let placeholders: Vec<String> =
        ok(&ds, &["glyph", "list", "--status", "placeholder"])["glyphs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|g| g["name"].as_str().unwrap().to_owned())
            .collect();
    assert!(
        placeholders.len() > 3000,
        "{} placeholders",
        placeholders.len()
    );
    let derived = ok(&ds, &["glyph", "derive", "--all"]);
    let changed = names(&derived, "glyphs");
    for name in ["n", "n.join_out", "n.v2", "n.join_out.v2", "eacute.v3"] {
        assert!(
            changed.iter().any(|n| n == name),
            "the reply names {name}: {changed:?}"
        );
    }
    assert!(
        placeholders.iter().all(|p| changed.contains(p)),
        "the reply names every placeholder"
    );
    let left = ok(&ds, &["glyph", "list", "--status", "placeholder"]);
    assert_eq!(left["glyphs"].as_array().map(Vec::len), Some(0), "{left}");
    let after = bytes(&ufo);

    let id = latest(&ds);
    ok(&ds, &["undo", "--id", &id]);
    assert_eq!(differing(&before, &bytes(&ufo)), Vec::<PathBuf>::new());
    ok(&ds, &["redo", "--id", &id]);
    assert_eq!(differing(&after, &bytes(&ufo)), Vec::<PathBuf>::new());

    let joined = ok(&ds, &["font", "join", "on", "--no-legibility"]);
    let redrawn = names(&joined, "redrawn");
    let lowercase: Vec<&String> = redrawn
        .iter()
        .filter(|n| n.chars().next().is_some_and(char::is_lowercase))
        .collect();
    assert!(
        lowercase.is_empty(),
        "a lowercase letter is drawn again right after its forms were: {lowercase:?}"
    );
    assert!(
        redrawn.len() <= 153,
        "{} letters are drawn again, more than the 153 capitals",
        redrawn.len()
    );
}

/// An accented letter is built on its base letter, and its joined forms are
/// drawn with that letter's strokes and pen. `glyph derive` with both names
/// draws the forms once both are accepted. So the font is the same
/// whichever name comes first. Before, the forms of an accented letter
/// named first kept the pen of the base letter as a placeholder.
#[test]
fn a_letter_and_its_base_derive_the_same_in_either_order() {
    let base_first = tempfile::tempdir().unwrap();
    let ds = joined_hand(base_first.path());
    ok(&ds, &["glyph", "derive", "e", "eacute"]);
    let built_first = tempfile::tempdir().unwrap();
    let other = joined_hand(built_first.path());
    let reply = ok(&other, &["glyph", "derive", "eacute", "e"]);
    let changed = names(&reply, "glyphs");
    for name in ["e.join_out", "eacute.join_out", "eacute.join_out.v2"] {
        assert!(
            changed.iter().any(|n| n == name),
            "the reply names {name}: {changed:?}"
        );
    }
    assert_eq!(
        differing(
            &bytes(&base_first.path().join("Demo-Regular.ufo")),
            &bytes(&built_first.path().join("Demo-Regular.ufo"))
        ),
        Vec::<PathBuf>::new()
    );
    let form = ok(&other, &["glyph", "show", "eacute.join_out"])["glyph"].clone();
    assert_eq!(form["pen"], Value::Null, "{form}");
    assert_eq!(form["status"], "derived", "{form}");
}
