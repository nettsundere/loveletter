//! CLI blackbox tests: which glyphs are built on which. `glyph delete` refuses
//! while another glyph places the glyph as a part, or is a ligature, an
//! alternate or a composed character of it. The refusal names each such glyph.
//! `--detach` keeps them, each drawn as it stands. `--with-dependents` deletes
//! them too. Each of these is one undo step that puts every file back. A font
//! saved before the delete was refused may already refer to a missing glyph.
//! Such a font still takes changes, and `check` names the reference with the
//! command that fixes it. A large batch follows each change through the same
//! index, so its time grows with its size (a timing run that only warns).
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

fn run(font: &Path, args: &[&str]) -> Value {
    let out = loveletter()
        .arg("--font")
        .arg(font)
        .args(args)
        .output()
        .unwrap();
    serde_json::from_slice(&out.stdout).expect("stdout is one JSON document")
}

fn ok(font: &Path, args: &[&str]) -> Value {
    let v = run(font, args);
    assert!(v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

fn fails(font: &Path, args: &[&str]) -> Value {
    let v = run(font, args);
    assert!(v["ok"] == false, "{args:?} should fail: {v}");
    v["error"].clone()
}

fn new_font(dir: &Path, template: &str) -> PathBuf {
    crate::fixtures::font_into(dir, &["--family", "Demo", "--template", template], &[])
}

fn glyph(font: &Path, name: &str) -> Value {
    ok(font, &["glyph", "show", name])["glyph"].clone()
}

fn has_glyph(font: &Path, name: &str) -> bool {
    run(font, &["glyph", "show", name])["ok"] == true
}

/// Every file of the font's sources, by path, with its contents.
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

/// The change that `undo` would take back now.
fn latest_id(font: &Path) -> String {
    let history = ok(font, &["history"]);
    // Newest first; each entry reports whether it is applied.
    history["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["applied"] == true)
        .unwrap()["id"]
        .to_string()
}

fn dependents(error: &Value) -> Vec<(String, String)> {
    error["details"]["dependents"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| {
            (
                d["glyph"].as_str().unwrap().to_owned(),
                d["kind"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

/// Two outlines with the same commands and every number within a
/// millionth of a unit.
fn same_outline(a: &Value, b: &Value) -> bool {
    let tokens = |v: &Value| -> Vec<String> {
        v.as_array()
            .unwrap()
            .iter()
            .flat_map(|c| {
                let spaced: String = c["path"]
                    .as_str()
                    .unwrap()
                    .chars()
                    .flat_map(|ch| match ch {
                        ',' => vec![' '],
                        ch if ch.is_ascii_uppercase() => vec![' ', ch, ' '],
                        ch => vec![ch],
                    })
                    .collect();
                spaced
                    .split_whitespace()
                    // The closing `Z` is implied when the contour returns to
                    // its start. A path written one way has it and the other
                    // does not, so it is not part of the drawing.
                    .filter(|t| !matches!(*t, "Z" | "z"))
                    .map(str::to_owned)
                    .collect::<Vec<_>>()
            })
            .collect()
    };
    let (ta, tb) = (tokens(a), tokens(b));
    ta.len() == tb.len()
        && ta
            .iter()
            .zip(&tb)
            .all(|(x, y)| match (x.parse::<f64>(), y.parse::<f64>()) {
                (Ok(p), Ok(q)) => (p - q).abs() < 1e-5,
                _ => x == y,
            })
}

fn missing_references(font: &Path) -> Vec<Value> {
    ok(font, &["check"])["problems"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["code"] == "missing_reference")
        .cloned()
        .collect()
}

#[test]
fn a_glyph_others_are_built_on_is_refused_with_the_list_and_both_ways_on() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "kana-basic");
    let ufo = dir.path().join("Demo-Regular.ufo");
    let files = files_under(&ufo);
    // The small あ is the big one placed smaller.
    let error = fails(&ds, &["glyph", "delete", "uni3042"]);
    assert_eq!(error["code"], "validation", "{error}");
    assert_eq!(
        dependents(&error),
        vec![("uni3041".to_owned(), "part".to_owned())]
    );
    let message = error["message"].as_str().unwrap();
    assert!(message.contains("uni3041"), "{message}");
    let hint = error["hint"].as_str().unwrap();
    assert!(
        hint.contains("--detach") && hint.contains("--with-dependents"),
        "{hint}"
    );
    assert!(files_under(&ufo) == files, "nothing was written");
    assert!(
        ok(&ds, &["history"])["entries"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    // A glyph that nothing is built on is deleted as before.
    let gone = ok(&ds, &["glyph", "delete", "uni3093"]);
    assert_eq!(gone["deleted"], serde_json::json!(["uni3093"]));
}

/// A raw `delete_glyph` in `batch --ops` meets the same refusal as
/// `glyph delete`, so an agent cannot leave a glyph built on a missing one.
/// A batch that deletes both the glyph and what is built on it, in either
/// order, succeeds.
#[test]
fn a_raw_delete_in_a_batch_is_refused_the_same_way() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "kana-basic");
    let ufo = dir.path().join("Demo-Regular.ufo");
    let files = files_under(&ufo);
    let error = fails(
        &ds,
        &[
            "batch",
            "--ops",
            r#"[{"op":"delete_glyph","name":"uni3042"}]"#,
        ],
    );
    assert_eq!(error["code"], "validation", "{error}");
    assert_eq!(
        dependents(&error),
        vec![("uni3041".to_owned(), "part".to_owned())]
    );
    let message = error["message"].as_str().unwrap();
    assert!(
        message.contains("uni3042") && message.contains("uni3041"),
        "{message}"
    );
    let hint = error["hint"].as_str().unwrap();
    assert!(
        hint.contains("glyph delete uni3042 --detach")
            && hint.contains("glyph delete uni3042 --with-dependents"),
        "{hint}"
    );
    assert!(files_under(&ufo) == files, "nothing was written");
    assert!(has_glyph(&ds, "uni3042"));
    assert!(missing_references(&ds).is_empty());
    // Deleting the glyph built on it in the same batch, even after it, leaves the font whole.
    ok(
        &ds,
        &[
            "batch",
            "--ops",
            r#"[{"op":"delete_glyph","name":"uni3042"},{"op":"delete_glyph","name":"uni3041"}]"#,
        ],
    );
    assert!(!has_glyph(&ds, "uni3042") && !has_glyph(&ds, "uni3041"));
    assert!(missing_references(&ds).is_empty());
}

#[test]
fn detach_keeps_each_dependent_drawn_as_it_stands_and_undo_puts_every_file_back() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "kana-basic");
    let ufo = dir.path().join("Demo-Regular.ufo");
    let files = files_under(&ufo);
    let small = glyph(&ds, "uni3041");
    let done = ok(&ds, &["glyph", "delete", "uni3042", "--detach"]);
    assert_eq!(done["deleted"], serde_json::json!(["uni3042"]));
    assert_eq!(done["detached"], serde_json::json!(["uni3041"]));
    assert!(!has_glyph(&ds, "uni3042"));
    let kept = glyph(&ds, "uni3041");
    assert_eq!(kept["components"], serde_json::json!([]), "{kept}");
    assert!(
        !kept["strokes"].as_array().unwrap().is_empty(),
        "the part's strokes were copied in: {kept}"
    );
    assert_eq!(kept["outline"], small["outline"], "drawn as it stood");
    // The font is whole: the next change applies, and check is clean.
    ok(&ds, &["glyph", "new", "zed", "--advance", "500"]);
    assert!(missing_references(&ds).is_empty());
    // One step each: undo both, and every file is as it was.
    let id = latest_id(&ds);
    ok(&ds, &["undo", "--id", &id]);
    let id = latest_id(&ds);
    ok(&ds, &["undo", "--id", &id]);
    assert!(files_under(&ufo) == files, "undo restored every file");
}

#[test]
fn with_dependents_deletes_them_too_in_one_step_that_undo_takes_back() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "kana-basic");
    let ufo = dir.path().join("Demo-Regular.ufo");
    let files = files_under(&ufo);
    let done = ok(&ds, &["glyph", "delete", "uni3042", "--with-dependents"]);
    assert_eq!(done["deleted"], serde_json::json!(["uni3041", "uni3042"]));
    assert!(!has_glyph(&ds, "uni3041") && !has_glyph(&ds, "uni3042"));
    let history = ok(&ds, &["history"]);
    let entries = history["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 1, "one undo step: {history}");
    assert_eq!(
        entries[0]["summary"],
        "delete glyph uni3042 and 1 glyph built on it"
    );
    ok(&ds, &["undo", "--id", &latest_id(&ds)]);
    assert!(files_under(&ufo) == files, "undo restored every file");
    // The two options exclude each other.
    let out = loveletter()
        .arg("--font")
        .arg(&ds)
        .args([
            "glyph",
            "delete",
            "uni3042",
            "--detach",
            "--with-dependents",
        ])
        .output()
        .unwrap();
    assert!(!out.status.success());
}

#[test]
fn ligatures_alternates_and_composed_characters_are_dependents_too() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "latin-basic");
    ok(&ds, &["glyph", "new", "o_k", "--advance", "900"]);
    ok(&ds, &["glyph", "set-ligature", "o_k", "--of", "o,k"]);
    ok(&ds, &["glyph", "new", "k.ss01", "--advance", "500"]);
    ok(
        &ds,
        &[
            "glyph",
            "alternate",
            "k.ss01",
            "--of",
            "k",
            "--feature",
            "ss01",
        ],
    );
    let error = fails(&ds, &["glyph", "delete", "k"]);
    let found = dependents(&error);
    assert!(
        found.contains(&("o_k".to_owned(), "ligature".to_owned())),
        "{found:?}"
    );
    assert!(
        found.contains(&("k.ss01".to_owned(), "alternate".to_owned())),
        "{found:?}"
    );
    ok(&ds, &["glyph", "delete", "k", "--detach"]);
    let ligature = glyph(&ds, "o_k");
    assert!(
        ligature["ligature_of"]
            .as_array()
            .is_none_or(|of| of.is_empty()),
        "no longer a ligature of a glyph that is gone: {ligature}"
    );
    assert_eq!(glyph(&ds, "k.ss01")["alternate"], Value::Null);
    assert!(missing_references(&ds).is_empty());
    ok(&ds, &["glyph", "new", "zed", "--advance", "500"]);
}

#[test]
fn a_composed_character_keeps_its_drawing_when_its_part_is_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "cjk-basic");
    ok(&ds, &["glyph", "compose", "uni660E", "--ids", "⿰日月"]);
    let bright = glyph(&ds, "uni660E");
    let error = fails(&ds, &["glyph", "delete", "uni6708"]);
    let found = dependents(&error);
    assert!(
        found.contains(&("uni660E".to_owned(), "part".to_owned()))
            && found.contains(&("uni660E".to_owned(), "structure".to_owned())),
        "{found:?}"
    );
    ok(&ds, &["glyph", "delete", "uni6708", "--detach"]);
    let kept = glyph(&ds, "uni660E");
    assert_eq!(kept["structure"], Value::Null, "drawn by hand from now on");
    // Drawn as it stood, to a millionth of a unit. The part's skeleton is
    // placed once by its transform, and once copied in already placed.
    assert!(
        same_outline(&kept["outline"], &bright["outline"]),
        "drawn as it stood: {} against {}",
        kept["outline"],
        bright["outline"]
    );
    assert!(missing_references(&ds).is_empty());
}

#[test]
fn a_font_that_already_refers_to_a_missing_glyph_says_so_and_mends() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "kana-basic");
    // As an older version left the font: あ is gone, and ぁ still places it.
    let ufo = dir.path().join("Demo-Regular.ufo");
    let glyphs = ufo.join("glyphs");
    std::fs::remove_file(glyphs.join("uni3042.glif")).unwrap();
    let contents = std::fs::read_to_string(glyphs.join("contents.plist")).unwrap();
    let contents = contents.replace(
        "\t<key>uni3042</key>\n\t<string>uni3042.glif</string>\n",
        "",
    );
    std::fs::write(glyphs.join("contents.plist"), contents).unwrap();
    assert!(!has_glyph(&ds, "uni3042"));

    let problems = missing_references(&ds);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert_eq!(problems[0]["glyph"], "uni3041");
    let fix = problems[0]["fix"].as_str().unwrap();
    assert!(fix.contains("glyph delete uni3042 --detach"), "{fix}");
    // The font still takes changes.
    ok(&ds, &["glyph", "new", "zed", "--advance", "500"]);
    // The fix that check names repairs it, in one step.
    let error = fails(&ds, &["glyph", "delete", "uni3042"]);
    assert_eq!(
        dependents(&error),
        vec![("uni3041".to_owned(), "part".to_owned())]
    );
    let mended = ok(&ds, &["glyph", "delete", "uni3042", "--detach"]);
    assert_eq!(mended["detached"], serde_json::json!(["uni3041"]));
    assert_eq!(mended["deleted"], serde_json::json!([]));
    assert!(missing_references(&ds).is_empty());
    // A name that nothing refers to and that no glyph has is not found.
    let error = fails(&ds, &["glyph", "delete", "uni3042"]);
    assert_eq!(error["code"], "not_found");
}

/// How long composing the 2,350 common Hangul syllables may take in the
/// debug build that these tests run. Every op of the batch follows its change
/// through an index of which glyph is built on which. So the time of the batch
/// grows with its size, not with its square. (It took 33 s in release for all
/// 11,172 syllables when each op read every glyph.)
const COMPOSE_BUDGET: std::time::Duration = std::time::Duration::from_secs(30);

/// Composing a large batch is timed like joining (`join.rs`). It runs alone,
/// since tests beside it take its cores, and it warns rather than fails.
#[test]
#[ignore = "timing: run alone with --ignored, as tests beside it share its cores"]
fn composing_a_large_batch_stays_within_its_time_budget() {
    use std::io::Write;
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "hangul-basic");
    let started = std::time::Instant::now();
    let composed = ok(&ds, &["font", "compose", "--hangul"]);
    let took = started.elapsed();
    assert_eq!(composed["composed"], 2350, "{composed}");
    if took > COMPOSE_BUDGET {
        let what = format!(
            "`font compose --hangul` took {:.1} s, over its budget of {:.1} s: look for a follow that reads every glyph after every op",
            took.as_secs_f64(),
            COMPOSE_BUDGET.as_secs_f64()
        );
        let line = if std::env::var("GITHUB_ACTIONS").is_ok_and(|v| v == "true") {
            format!("::warning title=Large batches grew slow::{what}\n")
        } else {
            format!("warning: {what}\n")
        };
        let _ = std::io::stdout().write_all(line.as_bytes());
    }
}
