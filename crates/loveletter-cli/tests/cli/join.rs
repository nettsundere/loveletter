//! CLI blackbox test: `font join on|off` joins a font's letters, as in
//! handwriting. The test reads the built font back and checks that:
//! - `calt` picks each letter's joined form from the next letter;
//! - `curs` carries the `entry` and `exit` anchors;
//! - the shaper and `layout` agree on the forms;
//! - no joined pair is kerned.
//!
//! Below the UI layer because the built TrueType tables and the shaper's
//! positions are not visible through the accessibility tree.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use assert_cmd::Command;
use read_fonts::tables::gpos::{PositionLookup, PositionSubtables};
use read_fonts::types::GlyphId16;
use read_fonts::{FontRef, TableProvider};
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

fn new_font(dir: &Path, template: &str) -> PathBuf {
    crate::fixtures::font_into(dir, &["--family", "Demo", "--template", template], &[])
}

/// [`new_font`] with every placeholder derived.
fn derived_font(dir: &Path, template: &str) -> PathBuf {
    crate::fixtures::font_into(
        dir,
        &["--family", "Demo", "--template", template],
        &[&["glyph", "derive", "--all"]],
    )
}

fn names(glyphs: &Value) -> Vec<String> {
    glyphs
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["glyph"].as_str().unwrap().to_owned())
        .collect()
}

/// The `entry` and `exit` anchors that the built font's `curs` gives each
/// glyph, by glyph name, read across its lookups. There is one lookup per join
/// height, so a glyph entered low and leaving high is in two.
type Cursive = std::collections::BTreeMap<String, (Option<(i16, i16)>, Option<(i16, i16)>)>;

fn cursive_anchors(font: &FontRef) -> Cursive {
    let post = font.post().unwrap();
    let name = |gid: GlyphId16| post.glyph_name(gid).unwrap_or_default().to_owned();
    let gpos = font.gpos().unwrap();
    let mut out = Cursive::new();
    for lookup in gpos.lookup_list().unwrap().lookups().iter() {
        let lookup: PositionLookup = lookup.unwrap();
        let Ok(PositionSubtables::Cursive(subtables)) = lookup.subtables() else {
            continue;
        };
        for sub in subtables.iter() {
            let read_fonts::tables::gpos::CursivePos::Format1(sub) = sub.unwrap() else {
                panic!("a format 1 cursive subtable");
            };
            let data = sub.offset_data();
            let coverage = sub.coverage().unwrap();
            for (gid, record) in coverage.iter().zip(sub.entry_exit_record()) {
                let point = |a: Option<Result<read_fonts::tables::gpos::AnchorTable, _>>| {
                    a.map(|a| {
                        let a = a.unwrap();
                        (a.x_coordinate(), a.y_coordinate())
                    })
                };
                let gid = GlyphId16::new(u16::try_from(gid.to_u32()).unwrap());
                let anchors = out.entry(name(gid)).or_default();
                if let Some(entry) = point(record.entry_anchor(data)) {
                    anchors.0 = Some(entry);
                }
                if let Some(exit) = point(record.exit_anchor(data)) {
                    anchors.1 = Some(exit);
                }
            }
        }
    }
    out
}

/// How long `font join on` may take on latin-basic with every letter derived.
/// The limit holds in the debug build that these tests run, on a machine with
/// [`BUDGET_CORES`] cores or more. It takes about 3 s on a 10-core Mac (12 s
/// before its letters were measured in parallel).
const JOIN_BUDGET: std::time::Duration = std::time::Duration::from_secs(6);

/// The number of cores that [`JOIN_BUDGET`] is set for. The run works on its
/// letters in parallel, so a machine with fewer cores gets proportionally
/// longer.
const BUDGET_CORES: f64 = 8.0;

/// Report, without failing, when joining took longer than its budget. A
/// timing on a shared machine proves nothing about the code, but a run that
/// grew slow should be visible. The message bypasses the test harness's
/// capture, so it shows in a passing run, and as a warning on the CI run's
/// page.
fn warn_if_slow(took: std::time::Duration) {
    use std::io::Write;
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get()) as f64;
    let budget = JOIN_BUDGET.mul_f64((BUDGET_CORES / cores).max(1.0));
    if took <= budget {
        return;
    }
    let what = format!(
        "`font join on` on latin-basic took {:.1} s, over its budget of {:.1} s: look for work that stopped running side by side",
        took.as_secs_f64(),
        budget.as_secs_f64()
    );
    let line = if std::env::var("GITHUB_ACTIONS").is_ok_and(|v| v == "true") {
        format!("::warning title=Joining grew slow::{what}\n")
    } else {
        format!("warning: {what}\n")
    };
    let _ = std::io::stdout().write_all(line.as_bytes());
}

/// Every file under `dir`, by path, with what it holds.
fn files_under(dir: &Path) -> std::collections::BTreeMap<PathBuf, Vec<u8>> {
    let mut out = std::collections::BTreeMap::new();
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

#[test]
fn join_on_a_font_joined_as_it_would_join_it_changes_nothing() {
    // A joined-hand font starts joined. Joining it again applies nothing,
    // writes nothing, and leaves no step to undo.
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "latin-cursive");
    let ufo = dir.path().join("Demo-Regular.ufo");
    let history = ok(&ds, &["history"]);
    let files = files_under(&ufo);
    let joined = ok(&ds, &["font", "join", "on", "--no-legibility"]);
    assert_eq!(joined["joined"], true, "{joined}");
    assert_eq!(joined["reply"], Value::Null, "nothing applied: {joined}");
    assert!(
        joined["letters"].as_array().is_some_and(|l| !l.is_empty()),
        "the letters that join are still named: {joined}"
    );
    assert_eq!(ok(&ds, &["history"]), history, "no new history entry");
    assert!(files_under(&ufo) == files, "no file was written again");
    // Without a text recogniser, the capitals are measured as before: the
    // same font, with nothing applied. (`joined_capitals` tests that the
    // reading itself is idempotent.)
    let out = loveletter()
        .env("LOVELETTER_OCR", dir.path().join("no-reader"))
        .arg("--font")
        .arg(&ds)
        .args(["font", "join", "on"])
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["result"]["reply"], Value::Null, "nothing applied: {v}");
    assert_eq!(v["result"]["capitals"]["by"], "ink", "{v}");
    assert_eq!(ok(&ds, &["history"]), history, "no new history entry");
    assert!(files_under(&ufo) == files, "no file was written again");
}

/// Joining a whole font is the slowest thing that a person waits for, so this
/// test watches its time. Run it alone, as CI does in a step of its own,
/// because tests that run beside it take its cores. It warns rather than
/// fails.
#[test]
#[ignore = "timing: run alone with --ignored, as tests beside it share its cores"]
fn join_on_stays_within_its_time_budget() {
    let dir = tempfile::tempdir().unwrap();
    let ds = derived_font(dir.path(), "latin-basic");
    let started = std::time::Instant::now();
    let joined = ok(&ds, &["font", "join", "on", "--force", "--no-legibility"]);
    let took = started.elapsed();
    assert_eq!(joined["joined"], true);
    warn_if_slow(took);
}

#[test]
fn join_on_builds_calt_and_curs_and_off_takes_them_out() {
    let dir = tempfile::tempdir().unwrap();
    let ds = derived_font(dir.path(), "latin-basic");
    assert_eq!(ok(&ds, &["font", "info"])["joined"], false);

    // On: every lowercase letter gets five forms, normalised to one
    // interface. An accented letter joins through the letter that it is built
    // on.
    let joined = ok(&ds, &["font", "join", "on", "--force", "--no-legibility"]);
    assert_eq!(joined["joined"], true);
    let letters = joined["letters"].as_array().unwrap();
    for letter in ["a", "n", "eacute"] {
        assert!(letters.iter().any(|l| l == letter), "{letter}: {joined}");
    }
    // A capital that joins only leads into the next letter: one form that
    // leaves, and no form that is entered.
    if letters.iter().any(|l| l == "A") {
        ok(&ds, &["glyph", "show", "A.join_out"]);
        let entered = loveletter()
            .arg("--font")
            .arg(&ds)
            .args(["glyph", "show", "A.join_in_low"])
            .output()
            .unwrap();
        assert!(!entered.status.success(), "nothing joins into a capital");
    }
    for form in [
        "n.join_out",
        "n.join_in_low_out",
        "n.join_in_high_out",
        "n.join_in_low",
        "n.join_in_high",
    ] {
        assert!(
            joined["forms"]
                .as_array()
                .unwrap()
                .iter()
                .any(|f| f == form),
            "{form}: {joined}"
        );
    }
    assert_eq!(ok(&ds, &["font", "info"])["joined"], true);
    let anchor = |g: &Value, name: &str| {
        g["anchors"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["name"] == name)
            .cloned()
    };
    let advance = ok(&ds, &["glyph", "show", "n"])["glyph"]["advance"]
        .as_f64()
        .unwrap();
    // The interface is the font's join style. Every form leaves at the right
    // edge and is entered at the left, at one of the style's two heights.
    let style = ok(&ds, &["font", "join", "style"]);
    assert_eq!(style["set"], false, "{style}");
    // The low height was chosen from the font's own pairs, and kept.
    assert_eq!(style["chosen"], true, "{style}");
    let (low, high) = (
        style["style"]["low"].as_f64().unwrap(),
        style["style"]["high"].as_f64().unwrap(),
    );
    let n = ok(&ds, &["glyph", "show", "n.join_in_low_out"])["glyph"].clone();
    assert_eq!(anchor(&n, "entry").unwrap()["x"], 0.0);
    assert_eq!(anchor(&n, "entry").unwrap()["y"], low);
    assert_eq!(anchor(&n, "exit").unwrap()["x"], advance);
    let exit_y = anchor(&n, "exit").unwrap()["y"].as_f64().unwrap();
    assert!(exit_y == low || exit_y == high, "{n}");
    // The first letter of a run has no lead-in.
    let start = ok(&ds, &["glyph", "show", "n.join_out"])["glyph"].clone();
    assert!(anchor(&start, "entry").is_none(), "{start}");

    // The shaper and the layout pick the same forms. The first letter of a
    // run starts it. Each next letter is entered at the height that the one
    // before leaves at. The last letter ends the run.
    let shaped = ok(&ds, &["shape", "anon"]);
    let laid = ok(&ds, &["layout", "anon"]);
    let picked = names(&shaped["glyphs"]);
    assert_eq!(picked.len(), 4, "{shaped}");
    assert_eq!(picked[0], "a.join_out", "{picked:?}");
    assert!(
        picked[1].starts_with("n.join_in_") && picked[1].ends_with("_out"),
        "{picked:?}"
    );
    assert!(
        picked[3].starts_with("n.join_in_") && !picked[3].ends_with("_out"),
        "{picked:?}"
    );
    assert_eq!(picked, names(&laid["glyphs"]));
    // A separate word does not join across the space. A letter after a
    // capital that leads is entered from that capital. After a capital that
    // stands apart, the letter starts its run with no lead-in. A lone letter
    // has no connector on either side.
    let apart = names(&ok(&ds, &["shape", "n n"])["glyphs"]);
    assert_eq!(
        apart,
        ["n.join_alone", "space", "n.join_alone"],
        "{apart:?}"
    );
    let capital = names(&ok(&ds, &["shape", "Anw"])["glyphs"]);
    if capital[0] == "A.join_out" {
        assert!(capital[1].starts_with("n.join_in_"), "{capital:?}");
    } else {
        assert_eq!(capital[1], "n.join_out", "{capital:?}");
    }
    assert_eq!(capital, names(&ok(&ds, &["layout", "Anw"])["glyphs"]));
    // A combining mark between two letters does not break their join.
    let marked = "nx\u{301}x";
    let through = names(&ok(&ds, &["shape", marked])["glyphs"]);
    assert!(through[1].starts_with("x.join_in_"), "{through:?}");
    assert!(through[3].starts_with("x.join_in_"), "{through:?}");
    assert_eq!(through, names(&ok(&ds, &["layout", marked])["glyphs"]));
    // An accented letter joins like its base.
    let accented = names(&ok(&ds, &["shape", "n\u{e9}n"])["glyphs"]);
    assert!(accented[1].starts_with("eacute.join_"), "{accented:?}");
    // Each glyph stands where the shaper's attachment puts it. There is no
    // vertical jump, so the two sides of every join meet at the edge.
    for g in shaped["glyphs"].as_array().unwrap() {
        assert_eq!(g["y_offset"], 0, "{shaped}");
    }

    // The built font: `calt` in GSUB, `curs` in GPOS with the anchors.
    let ttf = dir.path().join("Demo.ttf");
    ok(&ds, &["font", "build", "--out", ttf.to_str().unwrap()]);
    let bytes = std::fs::read(&ttf).unwrap();
    let font = FontRef::new(&bytes).unwrap();
    let gsub_features: Vec<String> = font
        .gsub()
        .unwrap()
        .feature_list()
        .unwrap()
        .feature_records()
        .iter()
        .map(|r| r.feature_tag().to_string())
        .collect();
    assert!(
        gsub_features.iter().any(|t| t == "calt"),
        "{gsub_features:?}"
    );
    let gpos_features: Vec<String> = font
        .gpos()
        .unwrap()
        .feature_list()
        .unwrap()
        .feature_records()
        .iter()
        .map(|r| r.feature_tag().to_string())
        .collect();
    assert!(
        gpos_features.iter().any(|t| t == "curs"),
        "{gpos_features:?}"
    );
    let cursive = cursive_anchors(&font);
    let (entry, exit) = cursive["n.join_in_low_out"];
    assert_eq!(entry, Some((0, low.round() as i16)));
    assert_eq!(exit.map(|e| e.0), Some(advance.round() as i16));
    let (entry, exit) = cursive["n.join_in_low"];
    assert!(entry.is_some());
    assert_eq!(exit, None, "the last letter of a run leaves nowhere");
    let (entry, _) = cursive["n.join_out"];
    assert_eq!(entry, None, "the first letter of a run is not entered");
    assert!(
        !cursive.contains_key("n"),
        "the plain letter does not attach"
    );

    // A letter added after joining gets its forms in the same change that
    // gives it its strokes.
    ok(&ds, &["glyph", "new", "uni0263", "--unicode", "U+0263"]);
    let (found, _) = run(&ds, &["glyph", "show", "uni0263.join_out"]);
    assert!(!found, "a letter with no strokes waits");
    let strokes = r#"[{"id":"stem","skeleton":"M 100 500 L 100 0"}]"#;
    ok(
        &ds,
        &["glyph", "set-skeleton", "uni0263", "--strokes", strokes],
    );
    let (found, _) = run(&ds, &["glyph", "show", "uni0263.join_out"]);
    assert!(found, "the new letter joins");

    // Joined pairs are never kerned.
    ok(&ds, &["kern", "auto"]);
    let pairs = ok(&ds, &["kern", "list"]);
    assert!(!pairs.to_string().contains(".join_"), "{pairs}");

    // A joined form follows its letter: when n is spaced wider, its exit
    // moves with it.
    ok(&ds, &["glyph", "set-sidebearings", "n", "--left", "120"]);
    let wider = ok(&ds, &["glyph", "show", "n"])["glyph"]["advance"]
        .as_f64()
        .unwrap();
    assert!(wider > advance);
    let n = ok(&ds, &["glyph", "show", "n.join_in_low_out"])["glyph"].clone();
    assert_eq!(anchor(&n, "exit").unwrap()["x"], wider);

    // Off removes every form in one step, and undo brings them back.
    let off = ok(&ds, &["font", "join", "off"]);
    assert_eq!(off["joined"], false);
    assert_eq!(ok(&ds, &["font", "info"])["joined"], false);
    let (found, _) = run(&ds, &["glyph", "show", "n.join_out"]);
    assert!(!found);
    assert_eq!(names(&ok(&ds, &["shape", "an"])["glyphs"]), ["a", "n"]);
    // Off again is already done.
    assert_eq!(
        ok(&ds, &["font", "join", "off"])["forms"],
        serde_json::json!([])
    );
    let history = ok(&ds, &["history"]);
    let latest = history["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["applied"] == true)
        .unwrap()["id"]
        .to_string();
    ok(&ds, &["undo", "--id", &latest]);
    assert_eq!(ok(&ds, &["font", "info"])["joined"], true);
}

#[test]
fn join_check_ranks_a_bad_letter_worst_and_its_fix_improves_the_score() {
    let dir = tempfile::tempdir().unwrap();
    let ds = derived_font(dir.path(), "latin-basic");
    // Nothing to check before the letters join.
    let (success, v) = run(&ds, &["font", "join", "check"]);
    assert!(!success);
    assert!(
        v["error"]["hint"]
            .as_str()
            .unwrap()
            .contains("font join on"),
        "{v}"
    );

    // Tuning makes the run of pairs better than each letter's first version.
    // Both versions are drawn to the join style that the first run chose and
    // kept.
    ok(&ds, &["font", "join", "on", "--force", "--no-legibility"]);
    ok(&ds, &["font", "join", "on", "--untuned", "--no-legibility"]);
    let untuned = ok(
        &ds,
        &["font", "join", "check", "--top", "5", "--no-legibility"],
    );
    ok(&ds, &["font", "join", "on", "--no-legibility"]);
    let tuned = ok(
        &ds,
        &["font", "join", "check", "--top", "5", "--no-legibility"],
    );
    assert!(
        tuned["median"].as_f64().unwrap() < untuned["median"].as_f64().unwrap(),
        "{untuned} {tuned}"
    );
    // Every pair of letters is scored, worst first, each with a fix.
    let pairs = tuned["pairs"].as_array().unwrap();
    assert_eq!(pairs.len(), 5);
    assert!(tuned["pairs_scored"].as_u64().unwrap() > 400, "{tuned}");
    for w in pairs.windows(2) {
        assert!(w[0]["score"].as_f64() >= w[1]["score"].as_f64());
    }
    for p in pairs {
        for field in ["left", "right", "fix", "at_fault"] {
            assert!(!p[field].as_str().unwrap().is_empty(), "{p}");
        }
    }

    // A deliberately bad letter: n drawn with a pen of its own, much wider
    // than the font's, so every join into and out of it changes pen.
    let pen = r#"{"shape":"ellipse","width":200,"angle_deg":0,"contrast":0.1}"#;
    ok(&ds, &["glyph", "set-pen", "n", "--pen", pen]);
    let bad = ok(
        &ds,
        &["font", "join", "check", "--top", "1", "--no-legibility"],
    );
    let worst = &bad["pairs"][0];
    assert!(
        worst["left"] == "n" || worst["right"] == "n",
        "n should rank worst: {bad}"
    );
    assert!(worst["width_jump"].as_f64().unwrap() > 0.0, "{worst}");
    // Its fix: the pen back to the font's. The score improves.
    ok(&ds, &["glyph", "clear-pen", "n"]);
    let fixed = ok(
        &ds,
        &["font", "join", "check", "--top", "1", "--no-legibility"],
    );
    assert!(
        fixed["worst"].as_f64().unwrap() < bad["worst"].as_f64().unwrap(),
        "{bad} {fixed}"
    );

    // A form whose join is removed leaves its pairs broken. They get the
    // worst score there is, and the reply names the letter at fault.
    let start = ok(&ds, &["glyph", "show", "o.join_out"])["glyph"].clone();
    let body: Vec<Value> = start["strokes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| s["id"] != "join-out")
        .cloned()
        .collect();
    let plain = ok(&ds, &["glyph", "show", "o"])["glyph"]["strokes"].clone();
    let strokes = if body.len() == start["strokes"].as_array().unwrap().len() {
        plain
    } else {
        Value::Array(body)
    };
    ok(
        &ds,
        &[
            "glyph",
            "set-skeleton",
            "o.join_out",
            "--strokes",
            &strokes.to_string(),
        ],
    );
    let broken = ok(
        &ds,
        &["font", "join", "check", "--top", "1", "--no-legibility"],
    );
    assert_eq!(broken["pairs"][0]["broken"], true, "{broken}");
    assert_eq!(broken["pairs"][0]["left"], "o", "{broken}");
    assert_eq!(broken["worst"], 100.0);
    ok(&ds, &["font", "join", "on", "--no-legibility"]);

    // The join style can be set (one undo step) and read off the font again.
    let set = ok(&ds, &["font", "join", "style", "--low-angle", "50"]);
    assert_eq!(set["set"], true);
    assert_eq!(set["style"]["low_angle_deg"], 50.0);
    let (success, v) = run(&ds, &["font", "join", "style", "--low", "900"]);
    assert!(!success, "low above high is refused: {v}");
    let reset = ok(&ds, &["font", "join", "style", "--reset"]);
    assert_eq!(reset["set"], false);
}

#[test]
fn join_on_a_font_without_letters_says_what_to_do() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "none");
    let (success, v) = run(&ds, &["font", "join", "on", "--no-legibility"]);
    assert!(!success);
    assert_eq!(v["error"]["code"], "validation", "{v}");
    assert_eq!(v["error"]["message"], "no letter of the font can be joined");
    assert!(
        v["error"]["hint"]
            .as_str()
            .unwrap()
            .contains("glyph derive --all")
    );
}

/// CLI e2e: a letter drawn to join is spaced beside its body. The strokes that
/// enter and leave it are stretched or trimmed, so that their ends stay on the
/// plugs of the new edges. The test checks that:
/// - the letter keeps joining as drawn (its `entry` and `exit` anchors, no
///   generated forms);
/// - its joins score as they did;
/// - one undo step reverts the whole spacing;
/// - `font space` spaces it the same way, with the same result each time it
///   runs.
///
/// Below the UI layer because the anchors, the forms and the join scores are
/// not in the accessibility tree.
#[test]
fn spacing_a_letter_drawn_to_join_keeps_it_joined_as_drawn() {
    let dir = tempfile::tempdir().unwrap();
    let ds = derived_font(dir.path(), "latin-cursive");
    let anchors = |name: &str| -> Vec<String> {
        let g = ok(&ds, &["glyph", "show", name]);
        let mut a: Vec<String> = g["glyph"]["anchors"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a["name"].as_str().unwrap().to_owned())
            .collect();
        a.sort();
        a
    };
    let forms = || -> Vec<String> {
        let mut f: Vec<String> = ok(&ds, &["glyph", "list"])["glyphs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|g| g["name"].as_str().unwrap().to_owned())
            .filter(|g| g.starts_with("n.join"))
            .collect();
        f.sort();
        f
    };
    let sides = || -> (f64, f64) {
        let m = ok(&ds, &["glyph", "measure", "n"]);
        (
            m["left_sidebearing"].as_f64().unwrap(),
            m["right_sidebearing"].as_f64().unwrap(),
        )
    };
    // The join score of each pair with n, for its shape only. This is the
    // score without the two terms that measure the spacing itself (too close
    // or too far), since spacing is meant to change those. `None` for a
    // broken join.
    let scores = || -> std::collections::BTreeMap<(String, String), Option<f64>> {
        ok(&ds, &["font", "join", "check", "--no-legibility"])["pairs"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|p| p["left"] == "n" || p["right"] == "n")
            // A capital's single form is measured when the font is joined. It
            // is not tuned again when the letters after it are spaced.
            .filter(|p| {
                !p["left"]
                    .as_str()
                    .unwrap()
                    .starts_with(|c: char| c.is_uppercase())
            })
            .map(|p| {
                let key = (
                    p["left"].as_str().unwrap().to_owned(),
                    p["right"].as_str().unwrap().to_owned(),
                );
                let f = |k: &str| p["features"][k].as_f64().unwrap_or(0.0);
                let shape = p["score"].as_f64().unwrap() - f("too_close") - f("too_far");
                (key, (p["broken"] == false).then_some(shape))
            })
            .collect()
    };
    assert_eq!(anchors("n"), ["entry", "exit"]);
    let forms_before = forms();
    // n is drawn to join. Its base carries its anchors, and it keeps its own
    // forms: the word-end `join_in_low` among them, and the form that it takes
    // on its own. No letter of the template is drawn to the middle height, so
    // n has no middle entry.
    assert_eq!(
        forms_before,
        [
            "n.join_alone",
            "n.join_in_high",
            "n.join_in_high_out",
            "n.join_in_low",
            "n.join_in_low_out",
            "n.join_out",
        ],
    );
    let scores_before = scores();
    let drawn_before = ok(&ds, &["glyph", "show", "n"])["glyph"].clone();
    let (left, right) = sides();

    for d in [20.0, -20.0] {
        let (l, r) = (left + d, right - d);
        ok(
            &ds,
            &[
                "glyph",
                "set-sidebearings",
                "n",
                "--left",
                &l.to_string(),
                "--right",
                &r.to_string(),
            ],
        );
        let (got_l, got_r) = sides();
        assert!(
            (got_l - l).abs() < 0.2 && (got_r - r).abs() < 0.2,
            "{got_l} {got_r} for {l} {r}"
        );
        assert_eq!(anchors("n"), ["entry", "exit"], "spaced by {d}");
        assert_eq!(forms(), forms_before, "spaced by {d}");
        let after = scores();
        let mut drift = Vec::new();
        for (pair, was) in &scores_before {
            let now = after[pair];
            assert!(now.is_some(), "{pair:?} broke when n was spaced by {d}");
            if let (Some(was), Some(now)) = (was, now) {
                // A form generated for an entry from the other height is
                // tuned again for the new white, so such a form may move a
                // little.
                assert!(
                    now - was < 1.0,
                    "{pair:?} {was} -> {now} when n was spaced by {d}"
                );
                drift.push(now - was);
            }
        }
        let mean = drift.iter().sum::<f64>() / drift.len() as f64;
        assert!(
            mean.abs() < 0.1,
            "joins with n moved by {mean} on average when spaced by {d}"
        );
        // One undo step reverts the whole spacing.
        let history = ok(&ds, &["history"]);
        let id = history["entries"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["applied"] == true)
            .unwrap()["id"]
            .to_string();
        ok(&ds, &["undo", "--id", &id]);
        assert_eq!(ok(&ds, &["glyph", "show", "n"])["glyph"], drawn_before);
        assert_eq!(forms(), forms_before);
    }

    // `font space` also spaces it beside its body, and puts it in the same
    // place each time it runs.
    let spaced = ok(&ds, &["font", "space"]);
    let n = spaced["spaced"]
        .as_array()
        .unwrap()
        .iter()
        .find(|g| g["glyph"] == "n")
        .unwrap()
        .clone();
    let (got_l, got_r) = sides();
    assert!(
        (got_l - n["left"].as_f64().unwrap()).abs() < 0.2
            && (got_r - n["right"].as_f64().unwrap()).abs() < 0.2,
        "{n} vs {got_l} {got_r}"
    );
    assert_eq!(anchors("n"), ["entry", "exit"]);
    assert_eq!(forms(), forms_before);
    assert!(scores().values().all(Option::is_some), "a join broke");
    let advance = ok(&ds, &["glyph", "show", "n"])["glyph"]["advance"]
        .as_f64()
        .unwrap();
    ok(&ds, &["font", "space"]);
    let again = ok(&ds, &["glyph", "show", "n"])["glyph"]["advance"]
        .as_f64()
        .unwrap();
    assert!((again - advance).abs() < 0.5, "{advance} then {again}");
}

/// The numbers a skeleton is written with, however it is spaced.
fn numbers(skeleton: &str) -> Vec<f64> {
    skeleton
        .split(|c: char| c.is_whitespace() || c == ',' || c.is_ascii_alphabetic())
        .filter(|t| !t.is_empty())
        .map(|t| t.parse().unwrap())
        .collect()
}

/// The skeleton of the stroke `id` of `glyph` in `style`, as numbers.
fn stroke_in(ds: &Path, style: &str, glyph: &str, id: &str) -> Vec<f64> {
    let shown = ok(ds, &["--in-style", style, "glyph", "show", glyph]);
    let strokes = shown["glyph"]["strokes"].as_array().unwrap();
    let stroke = strokes
        .iter()
        .find(|s| s["id"] == id)
        .unwrap_or_else(|| panic!("{style} {glyph} has no stroke {id}: {shown}"));
    numbers(stroke["skeleton"].as_str().unwrap())
}

/// The ids of the strokes that `glyph` in `style` is drawn with, leaving out
/// the exit stroke that a joined form adds.
fn stroke_ids(ds: &Path, style: &str, glyph: &str) -> Vec<String> {
    let shown = ok(ds, &["--in-style", style, "glyph", "show", glyph]);
    shown["glyph"]["strokes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["id"].as_str().unwrap().to_owned())
        .filter(|id| !id.starts_with("join-"))
        .collect()
}

fn has_glyph(ds: &Path, style: &str, glyph: &str) -> bool {
    run(ds, &["--in-style", style, "glyph", "show", glyph]).0
}

#[test]
fn joining_in_one_style_joins_the_family_each_style_from_its_own_letters() {
    let dir = tempfile::tempdir().unwrap();
    let ds = derived_font(dir.path(), "latin-basic");
    ok(&ds, &["font", "add-style", "Bold"]);
    // Bold draws o its own way: a diamond, in Bold only.
    let diamond =
        r#"[{"id":"bowl","role":"bowl","skeleton":"M 100 250 L 300 460 L 520 250 L 300 40 Z"}]"#;
    ok(
        &ds,
        &[
            "--in-style",
            "Bold",
            "--only",
            "glyph",
            "set-skeleton",
            "o",
            "--strokes",
            diamond,
        ],
    );
    let regular_o = stroke_in(&ds, "Regular", "o", "bowl");
    let bold_o = stroke_in(&ds, "Bold", "o", "bowl");
    assert_ne!(regular_o, bold_o);

    // Joining is decided for the whole family. When Bold turns it on, Regular
    // joins too, and each style's forms are drawn from its own o.
    let joined = ok(
        &ds,
        &[
            "--in-style",
            "Bold",
            "font",
            "join",
            "on",
            "--force",
            "--no-legibility",
        ],
    );
    assert_eq!(joined["reply"]["styles"][0]["style"], "Regular", "{joined}");
    assert_eq!(joined["reply"]["styles"][0]["carried"], true, "{joined}");
    let own_forms = |ds: &Path| {
        assert_eq!(stroke_in(ds, "Regular", "o.join_out", "bowl"), regular_o);
        assert_eq!(stroke_in(ds, "Bold", "o.join_out", "bowl"), bold_o);
    };
    own_forms(&ds);

    // Bold's T stops leading into the next letter, because a bar alone meets
    // the next letter badly. So joining again in Bold removes Bold's T form.
    // Regular's T still leads and keeps its form. None of Bold's drawings
    // reach Regular, and an `--untuned` run reaches Regular untuned too.
    ok(
        &ds,
        &[
            "--in-style",
            "Bold",
            "--only",
            "glyph",
            "set-skeleton",
            "T",
            "--strokes",
            r#"[{"id":"bar","role":"crossbar","skeleton":"M 40 700 L 560 700"}]"#,
        ],
    );
    ok(
        &ds,
        &[
            "--in-style",
            "Bold",
            "font",
            "join",
            "on",
            "--untuned",
            "--no-legibility",
        ],
    );
    own_forms(&ds);
    let history = ok(&ds, &["history", "--limit", "1"]);
    assert_eq!(
        history["entries"][0]["summary"], "join letters, each its first way",
        "{history}"
    );
    assert!(!has_glyph(&ds, "Bold", "T.join_out"));
    assert!(has_glyph(&ds, "Regular", "T.join_out"));

    // Setting one letter to join also applies to the whole family. Each style
    // gets the form drawn from its own T: Bold's from its bar, Regular's with
    // its stem.
    let set = ok(&ds, &["--in-style", "Bold", "glyph", "join", "T", "on"]);
    assert_eq!(set["styles"][0]["carried"], true, "{set}");
    for style in ["Regular", "Bold"] {
        let t = ok(&ds, &["--in-style", style, "glyph", "show", "T"]);
        assert_eq!(t["glyph"]["joins"], true, "{style}: {t}");
    }
    for style in ["Regular", "Bold"] {
        assert_eq!(
            stroke_ids(&ds, style, "T.join_out"),
            stroke_ids(&ds, style, "T"),
            "{style}"
        );
    }
    assert_ne!(
        stroke_ids(&ds, "Regular", "T"),
        stroke_ids(&ds, "Bold", "T")
    );

    // --only applies the decision to one style: Bold stops joining, and
    // Regular still joins.
    ok(
        &ds,
        &["--in-style", "Bold", "--only", "font", "join", "off"],
    );
    assert_eq!(
        ok(&ds, &["--in-style", "Bold", "font", "info"])["joined"],
        false
    );
    assert_eq!(ok(&ds, &["font", "info"])["joined"], true);
    assert!(has_glyph(&ds, "Regular", "o.join_out"));
    // Off without --only applies to the whole family.
    ok(&ds, &["font", "join", "off"]);
    assert_eq!(ok(&ds, &["font", "info"])["joined"], false);
}

/// What a font that an older Loveletter joined looks like: it has no record
/// of the engine that drew its forms. Only a file edit can remove that record.
fn forget_join_engine(dir: &Path) {
    let lib_path = dir.join("Demo-Regular.ufo").join("lib.plist");
    let mut lib = plist::Value::from_file(&lib_path).expect("read lib.plist");
    let font_lib = lib
        .as_dictionary_mut()
        .expect("lib is a dict")
        .get_mut("com.loveletter.font")
        .expect("font lib present")
        .as_dictionary_mut()
        .expect("font lib is a dict");
    assert!(
        font_lib.remove("join_engine").is_some(),
        "a joined font records its engine"
    );
    lib.to_file_xml(&lib_path).expect("write lib.plist");
}

/// The joined forms carry their age. `font join on` records the version of the
/// join engine with them. A font whose forms an older Loveletter drew reports
/// that its joins are stale wherever it is asked about them. The next step is
/// `font join on`, until that command runs again. Nothing is drawn again when
/// the font opens.
#[test]
fn join_on_records_the_engine_and_says_when_the_forms_are_stale() {
    let dir = tempfile::tempdir().unwrap();
    let ds = derived_font(dir.path(), "latin-basic");
    let engine = ok(&ds, &["version"])["join_engine"].as_u64().unwrap();
    assert!(engine >= 1);
    // Letters that stand apart have no joins that could be stale.
    let info = ok(&ds, &["font", "info"]);
    assert_eq!(info["joins"]["state"], "apart", "{info}");
    assert_eq!(info["joins"]["stale"], false, "{info}");
    assert_eq!(info["joins"]["engine"], engine, "{info}");

    ok(&ds, &["font", "join", "on", "--force", "--no-legibility"]);
    let info = ok(&ds, &["font", "info"]);
    assert_eq!(info["joins"]["state"], "current", "{info}");
    assert_eq!(info["joins"]["stale"], false, "{info}");
    assert_eq!(info["joins"].get("next_step"), None, "{info}");
    let again = ok(&ds, &["font", "join", "on", "--no-legibility"]);
    assert_eq!(
        again["reply"],
        Value::Null,
        "joined as it would join it: {again}"
    );

    // An older Loveletter left no record. The font is read as it is, and the
    // reply reports that with the next step, in `font info`, `font join check`
    // and `font join readiness` alike.
    forget_join_engine(dir.path());
    let info = ok(&ds, &["font", "info"]);
    assert_eq!(info["joined"], true, "{info}");
    assert_eq!(info["joins"]["state"], "stale", "{info}");
    assert_eq!(info["joins"]["stale"], true, "{info}");
    assert_eq!(info["joins"]["drawn_by"], 0, "{info}");
    assert_eq!(info["joins"]["engine"], engine, "{info}");
    assert!(
        info["joins"]["message"]
            .as_str()
            .unwrap()
            .contains("older Loveletter"),
        "{info}"
    );
    assert!(
        info["joins"]["next_step"]
            .as_str()
            .unwrap()
            .contains("`font join on`"),
        "{info}"
    );
    let check = ok(
        &ds,
        &["font", "join", "check", "--no-legibility", "--top", "1"],
    );
    assert_eq!(check["joins"]["stale"], true, "{check}");
    assert_eq!(
        check["joins"]["next_step"], info["joins"]["next_step"],
        "{check}"
    );
    let readiness = ok(&ds, &["font", "join", "readiness"]);
    assert_eq!(readiness["joins"]["stale"], true, "{readiness}");
    // Reading never redrew anything: the file still has no record.
    assert_eq!(ok(&ds, &["font", "info"])["joins"]["stale"], true);

    // When one letter is drawn again, that tells nothing about the others. The
    // record belongs to the whole font, so it stays.
    ok(&ds, &["font", "join", "on", "--glyph", "n"]);
    assert_eq!(ok(&ds, &["font", "info"])["joins"]["stale"], true);

    // When the whole font is drawn again, it is current, and joining again is
    // a no-op from then on.
    let joined = ok(&ds, &["font", "join", "on", "--no-legibility"]);
    assert_ne!(joined["reply"], Value::Null, "{joined}");
    let info = ok(&ds, &["font", "info"]);
    assert_eq!(info["joins"]["state"], "current", "{info}");
    let check = ok(
        &ds,
        &["font", "join", "check", "--no-legibility", "--top", "1"],
    );
    assert_eq!(
        check.get("joins"),
        None,
        "a sound font says nothing extra: {check}"
    );
    let again = ok(&ds, &["font", "join", "on", "--no-legibility"]);
    assert_eq!(again["reply"], Value::Null, "{again}");
    // Turning joining off removes the engine record together with the forms.
    ok(&ds, &["font", "join", "off"]);
    assert_eq!(ok(&ds, &["font", "info"])["joins"]["state"], "apart");
}

/// A fix by hand to a joined form: new strokes, marked as the person's.
const HAND_STROKES: &str = r#"[{"id":"tail","role":"stem","skeleton":"M 60 0 L 300 420"}]"#;

/// Hand edits survive `font join on`. A form that a person edited after it was
/// drawn is kept as it is. The reply names it with the flag that draws it
/// again, and `--dry-run` lists it the same way. `--redraw` draws it again as
/// the engine would, and the mark of the hand edit is removed.
#[test]
fn join_on_keeps_a_form_edited_by_hand_unless_told_to_redraw() {
    let dir = tempfile::tempdir().unwrap();
    let ds = derived_font(dir.path(), "latin-basic");
    ok(&ds, &["font", "join", "on", "--force", "--no-legibility"]);
    let drawn = ok(&ds, &["glyph", "show", "s.join_out"])["glyph"].clone();
    assert_eq!(drawn["join_form_by_hand"], Value::Null, "{drawn}");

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
    let edited = ok(&ds, &["glyph", "show", "s.join_out"])["glyph"].clone();
    assert!(
        edited["join_form_by_hand"]["letter_drawing"].is_string(),
        "the form is the person's, against s as drawn now: {edited}"
    );
    let strokes = edited["strokes"].clone();
    assert_ne!(strokes, drawn["strokes"]);

    // Joined again: the form stays, and the reply says so and names the flag.
    let joined = ok(&ds, &["font", "join", "on", "--no-legibility"]);
    assert_eq!(joined["kept_by_hand"], json!(["s.join_out"]), "{joined}");
    assert_eq!(joined["redrawn_stale"], json!([]), "{joined}");
    assert!(
        joined["next_step"]
            .as_str()
            .unwrap()
            .contains("`font join on --redraw`"),
        "{joined}"
    );
    assert!(
        !joined["forms"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f == "s.join_out"),
        "a kept form was not drawn: {joined}"
    );
    let shown = ok(&ds, &["glyph", "show", "s.join_out"])["glyph"].clone();
    assert_eq!(shown["strokes"], strokes);
    assert_eq!(shown["join_form_by_hand"], edited["join_form_by_hand"]);
    let dry = ok(
        &ds,
        &[
            "--dry-run",
            "font",
            "join",
            "on",
            "--no-legibility",
            "--redraw",
        ],
    );
    assert_eq!(dry["kept_by_hand"], json!([]), "{dry}");
    assert!(
        dry["forms"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f == "s.join_out"),
        "{dry}"
    );
    assert_eq!(
        ok(&ds, &["glyph", "show", "s.join_out"])["glyph"]["strokes"],
        strokes,
        "a dry run changes nothing"
    );

    // --redraw: the form is the engine's again, no longer the person's.
    let redrawn = ok(&ds, &["font", "join", "on", "--no-legibility", "--redraw"]);
    assert_eq!(redrawn["kept_by_hand"], json!([]), "{redrawn}");
    assert_eq!(redrawn.get("next_step"), None, "{redrawn}");
    assert_ne!(redrawn["reply"], Value::Null, "{redrawn}");
    let after = ok(&ds, &["glyph", "show", "s.join_out"])["glyph"].clone();
    assert_eq!(after["join_form_by_hand"], Value::Null, "{after}");
    assert_eq!(
        after["strokes"], drawn["strokes"],
        "drawn as before the edit"
    );
}

/// A hand-edited form whose letter was drawn again since then is stale against
/// its letter. When the other forms follow the letter, they leave this form
/// alone, because the person's drawing is never drawn over without their
/// knowledge. `font join on` draws it again and says so, since the edit was
/// made against a letter that the font no longer has.
#[test]
fn a_hand_edited_form_whose_letter_was_drawn_again_is_drawn_again_and_named() {
    let dir = tempfile::tempdir().unwrap();
    let ds = derived_font(dir.path(), "latin-basic");
    ok(&ds, &["font", "join", "on", "--force", "--no-legibility"]);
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
    let edited = ok(&ds, &["glyph", "show", "s.join_out"])["glyph"].clone();
    let low_before = ok(&ds, &["glyph", "show", "s.join_in_low"])["glyph"]["strokes"].clone();

    // The letter changes: its other forms follow it, and the person's form
    // stays. The letter moves in from the left, so the form that joins it
    // there moves too.
    ok(&ds, &["glyph", "set-sidebearings", "s", "--left", "120"]);
    let kept = ok(&ds, &["glyph", "show", "s.join_out"])["glyph"].clone();
    assert_eq!(kept["strokes"], edited["strokes"], "{kept}");
    assert_eq!(kept["join_form_by_hand"], edited["join_form_by_hand"]);
    assert_ne!(
        ok(&ds, &["glyph", "show", "s.join_in_low"])["glyph"]["strokes"],
        low_before,
        "the forms nobody edited followed the letter"
    );

    let joined = ok(&ds, &["font", "join", "on", "--no-legibility"]);
    assert_eq!(joined["redrawn_stale"], json!(["s.join_out"]), "{joined}");
    assert_eq!(joined["kept_by_hand"], json!([]), "{joined}");
    assert_ne!(joined["reply"], Value::Null, "{joined}");
    let after = ok(&ds, &["glyph", "show", "s.join_out"])["glyph"].clone();
    assert_eq!(after["join_form_by_hand"], Value::Null, "{after}");
    assert_ne!(after["strokes"], edited["strokes"], "{after}");
}
