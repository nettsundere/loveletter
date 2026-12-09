//! CLI blackbox test: all the scripts of a kerned font reach the same
//! features. The compiler kerns each script with lookups of its own, and
//! registers a script under each of its tags. The built font must still give
//! every feature to every script entry that it lists. Otherwise a text engine
//! that shapes a run in that script loses the joins or the marks. Each font
//! is built with `font build`, its GSUB and GPOS script lists are read back,
//! and a word is set by `shape`, by `layout` and, on macOS, by Core Text.
//! This test sits below the UI layer because the tables of the built file,
//! and how a text engine reads them, are not visible through the
//! accessibility tree.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use assert_cmd::Command;
use read_fonts::tables::layout::{FeatureList, ScriptList};
use read_fonts::{FontRef, TableProvider};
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

fn build(ds: &Path) -> (PathBuf, Vec<u8>) {
    let ttf = ds.with_file_name("Demo.ttf");
    ok(ds, &["font", "build", "--out", ttf.to_str().unwrap()]);
    let bytes = std::fs::read(&ttf).unwrap();
    (ttf, bytes)
}

/// Every language system of one table: `script/language` -> the features that
/// it lists, each as its tag and the lookups that it applies.
type Entries = BTreeMap<String, BTreeSet<(String, Vec<u16>)>>;

fn entries(scripts: &ScriptList, features: &FeatureList) -> Entries {
    let records = features.feature_records();
    let listed = |indices: &[read_fonts::types::BigEndian<u16>]| {
        indices
            .iter()
            .map(|i| {
                let record = &records[usize::from(i.get())];
                let feature = record.feature(features.offset_data()).unwrap();
                (
                    record.feature_tag().to_string(),
                    feature
                        .lookup_list_indices()
                        .iter()
                        .map(|l| l.get())
                        .collect(),
                )
            })
            .collect::<BTreeSet<_>>()
    };
    let mut out = Entries::new();
    for record in scripts.script_records() {
        let script = record.script(scripts.offset_data()).unwrap();
        let tag = record.script_tag();
        if let Some(system) = script.default_lang_sys() {
            out.insert(
                format!("{tag}/dflt"),
                listed(system.unwrap().feature_indices()),
            );
        }
        for language in script.lang_sys_records() {
            let system = language.lang_sys(script.offset_data()).unwrap();
            out.insert(
                format!("{tag}/{}", language.lang_sys_tag()),
                listed(system.feature_indices()),
            );
        }
    }
    out
}

fn gsub_entries(font: &FontRef) -> Entries {
    let gsub = font.gsub().unwrap();
    entries(&gsub.script_list().unwrap(), &gsub.feature_list().unwrap())
}

fn gpos_entries(font: &FontRef) -> Entries {
    let gpos = font.gpos().unwrap();
    entries(&gpos.script_list().unwrap(), &gpos.feature_list().unwrap())
}

fn scripts_of(entries: &Entries) -> BTreeSet<String> {
    entries
        .keys()
        .map(|k| k.split('/').next().unwrap().to_owned())
        .collect()
}

/// Every entry of the table lists the very same features, with the same
/// lookups, and among them each of `wanted`. The own forms of a language
/// (`locl`, the Serbian `б` under `cyrl/SRB`) belong to its entry alone.
fn every_entry_reaches_every_feature(table: &str, entries: &Entries, wanted: &[&str]) {
    let shared = |features: &BTreeSet<(String, Vec<u16>)>| -> BTreeSet<(String, Vec<u16>)> {
        features
            .iter()
            .filter(|(t, _)| t != "locl")
            .cloned()
            .collect()
    };
    let (first_name, first) = entries.iter().next().expect("the table lists a script");
    let first = &shared(first);
    for (name, features) in entries {
        assert_eq!(
            &shared(features),
            first,
            "{table}: {name} and {first_name} apply different features"
        );
    }
    let tags: BTreeSet<&str> = first.iter().map(|(t, _)| t.as_str()).collect();
    for tag in wanted {
        assert!(tags.contains(tag), "{table}: no {tag} in {tags:?}");
    }
}

/// A glyph where a text engine put it: its name and its x, in font units.
fn shaped(font: &Path, text: &str) -> Vec<(String, f64)> {
    let r = ok(font, &["shape", text]);
    let mut pen = 0.0;
    let mut out = Vec::new();
    for g in r["glyphs"].as_array().unwrap() {
        out.push((
            g["glyph"].as_str().unwrap().to_owned(),
            pen + g["x_offset"].as_f64().unwrap(),
        ));
        pen += g["x_advance"].as_f64().unwrap();
    }
    out
}

fn laid_out(font: &Path, text: &str) -> Vec<(String, f64)> {
    ok(font, &["layout", text])["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| {
            (
                g["glyph"].as_str().unwrap().to_owned(),
                g["x"].as_f64().unwrap(),
            )
        })
        .collect()
}

/// The glyphs that Core Text places for `text` in the built font, at one
/// point per font unit. Core Text shapes each run of one script on its own
/// unless the font gives the scripts the same lookups, so this is where a
/// split word shows.
#[cfg(target_os = "macos")]
fn core_text(ttf: &Path, text: &str) -> Vec<(String, f64)> {
    // Core Text names a glyph as the built file names it; the CLI speaks
    // of the source's names.
    let source_names = crate::fixtures::built_to_source(ttf);
    let helper = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/core_text_shape.swift");
    let out = std::process::Command::new("xcrun")
        .args(["swift"])
        .arg(&helper)
        .arg(ttf)
        .arg(text)
        .output()
        .expect("xcrun swift runs (Xcode command line tools)");
    assert!(
        out.status.success(),
        "Core Text helper failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: Value = serde_json::from_slice(&out.stdout).expect("the helper prints JSON");
    v.as_array()
        .unwrap()
        .iter()
        .map(|g| {
            (
                crate::fixtures::source_name(&source_names, g["glyph"].as_str().unwrap()),
                g["x"].as_f64().unwrap(),
            )
        })
        .collect()
}

fn names(line: &[(String, f64)]) -> Vec<&str> {
    line.iter().map(|(n, _)| n.as_str()).collect()
}

/// The letters of the word join all the way through: it starts with a form
/// that exits, ends with a form that is entered, and every letter in between
/// does both.
fn joined_through(word: &str, line: &[(String, f64)]) {
    let names = names(line);
    let last = names.len() - 1;
    for (i, name) in names.iter().enumerate() {
        let enters = name.contains(".join_in_");
        let leaves = name.ends_with("_out");
        assert_eq!(enters, i > 0, "{word}: {names:?}");
        assert_eq!(leaves, i < last, "{word}: {names:?}");
    }
}

#[test]
fn a_kerned_joined_font_joins_where_latin_meets_cyrillic() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "latin-basic");
    ok(&ds, &["font", "add-template", "cyrillic-basic"]);
    ok(&ds, &["glyph", "derive", "--all"]);
    ok(&ds, &["font", "join", "on", "--force", "--no-legibility"]);
    let kerned = ok(&ds, &["kern", "auto"]);
    assert!(kerned["pairs"].as_u64().unwrap() > 0, "{kerned}");

    let (ttf_path, ttf) = build(&ds);
    let font = FontRef::new(&ttf).unwrap();
    let gsub = gsub_entries(&font);
    let gpos = gpos_entries(&font);
    // Both tables list the same scripts, Latin and Cyrillic among them, and
    // each script applies every feature: the joins (`calt`, `curs`) and the
    // kerning of both scripts alike.
    assert_eq!(scripts_of(&gsub), scripts_of(&gpos));
    for script in ["DFLT", "latn", "cyrl"] {
        assert!(scripts_of(&gpos).contains(script), "{gpos:?}");
    }
    every_entry_reaches_every_feature("GSUB", &gsub, &["calt"]);
    every_entry_reaches_every_feature("GPOS", &gpos, &["curs", "kern"]);

    // A word where Latin meets Cyrillic, and one where Cyrillic meets Latin,
    // join across the boundary in the shaper, in the layout and in Core Text
    // alike.
    for word in ["a\u{43d}a", "\u{43d}n\u{43d}"] {
        let line = shaped(&ds, word);
        joined_through(word, &line);
        assert_eq!(names(&line), names(&laid_out(&ds, word)), "{word}");
        #[cfg(target_os = "macos")]
        assert_eq!(
            names(&core_text(&ttf_path, word)),
            names(&line),
            "{word}: Core Text"
        );
    }
    #[cfg(not(target_os = "macos"))]
    let _ = ttf_path;
}

#[test]
fn a_kerned_devanagari_font_keeps_its_marks_and_its_script_tag() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "devanagari-basic");
    ok(&ds, &["glyph", "derive", "--all"]);
    // A mark that sits on ka: the anusvara of the template, attached by its
    // `_top` anchor.
    let dot = r#"[{"id":"dot","skeleton":"M 20 800 L 60 800"}]"#;
    ok(
        &ds,
        &["glyph", "set-skeleton", "anusvara", "--strokes", dot],
    );
    let anchors = r#"[{"name":"_top","x":40,"y":760}]"#;
    ok(
        &ds,
        &["glyph", "set-anchors", "anusvara", "--anchors", anchors],
    );
    let anchors = r#"[{"name":"top","x":300,"y":760}]"#;
    ok(&ds, &["glyph", "set-anchors", "ka", "--anchors", anchors]);
    ok(&ds, &["kern", "set", "ka", "ra", "--", "-30"]);

    let (ttf_path, ttf) = build(&ds);
    let font = FontRef::new(&ttf).unwrap();
    let gsub = gsub_entries(&font);
    let gpos = gpos_entries(&font);
    // The code is written for both Devanagari tags, `dev2` (which an engine
    // prefers) and `deva`. The kerning of the compiler registers Devanagari
    // under both too. Each entry reaches the marks and the forms, not only the
    // kerning, and the built font lists no script that its code does not.
    assert_eq!(scripts_of(&gsub), scripts_of(&gpos));
    assert!(scripts_of(&gpos).contains("deva"), "{gpos:?}");
    assert!(scripts_of(&gpos).contains("dev2"), "{gpos:?}");
    every_entry_reaches_every_feature("GSUB", &gsub, &["akhn", "half", "rphf"]);
    every_entry_reaches_every_feature("GPOS", &gpos, &["abvm"]);

    // The mark sits where the layout puts it, in the shaper and in Core Text.
    let word = "\u{915}\u{902}";
    let laid = laid_out(&ds, word);
    let line = shaped(&ds, word);
    assert_eq!(names(&line), ["ka", "anusvara"], "{line:?}");
    assert_eq!(
        line, laid,
        "the shaper attaches the mark as the layout does"
    );
    #[cfg(target_os = "macos")]
    assert_eq!(core_text(&ttf_path, word), laid, "Core Text");
    #[cfg(not(target_os = "macos"))]
    let _ = ttf_path;
    // The pair is also still kerned.
    let advance = ok(&ds, &["glyph", "show", "ka"])["glyph"]["advance"]
        .as_f64()
        .unwrap();
    let kerned = shaped(&ds, "\u{915}\u{930}");
    assert_eq!(kerned[1].1, advance - 30.0, "{kerned:?}");
}
