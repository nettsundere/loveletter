//! CLI blackbox tests: `font rebuild` replays a font's recorded changes
//! onto a new base.
//! - Decisions replay as recorded.
//! - Whole-font runs (`font join on`) run again on the new base instead of
//!   being copied.
//! - A change that no longer applies is skipped, with its reason.
//! - A dry run changes nothing.
//! - The rebuild is one undo step in the font that changes.
#![allow(clippy::expect_used, clippy::unwrap_used)]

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

fn new_font(dir: &Path, family: &str) -> PathBuf {
    crate::fixtures::font_into(dir, &["--family", family, "--template", "latin-basic"], &[])
}

const TICK: &str = "M 100 0 L 140 60";
const EDITED: [&str; 10] = ["a", "b", "c", "d", "e", "h", "n", "o", "s", "u"];

/// A font with twenty recorded changes: strokes added to letters, a pen,
/// hand kerns, every placeholder accepted, the letters joined, a rename,
/// a note and a sidebearing.
fn recorded_font(dir: &Path) -> PathBuf {
    let ds = new_font(dir, "Lords");
    let tick = |g: &str| {
        ok(
            &ds,
            &[
                "glyph",
                "add-stroke",
                g,
                "--id",
                "tick",
                "--role",
                "hairline",
                "--skeleton",
                TICK,
            ],
        );
    };
    for g in ["a", "b", "c", "d", "e", "h", "n", "o"] {
        tick(g);
    }
    ok(
        &ds,
        &[
            "font",
            "set-style",
            "--pen",
            r#"{"shape":"ellipse","width":90,"contrast":0.2,"angle_deg":20}"#,
        ],
    );
    ok(&ds, &["kern", "set", "o", "v", "-20"]);
    ok(&ds, &["kern", "set", "a", "v", "-15"]);
    ok(&ds, &["glyph", "derive", "--all"]);
    tick("q");
    ok(&ds, &["font", "join", "on", "--force"]);
    tick("s");
    ok(
        &ds,
        &[
            "font", "set-info", "--family", "Lords", "--style", "Regular",
        ],
    );
    ok(&ds, &["glyph", "set-sidebearings", "o", "--left", "40"]);
    ok(
        &ds,
        &["note", "add", "--glyph", "a", "--text", "check the loop"],
    );
    ok(&ds, &["kern", "set", "n", "o", "-5"]);
    tick("u");
    let history = ok(&ds, &["history"]);
    assert_eq!(
        history["entries"].as_array().unwrap().len(),
        20,
        "{history}"
    );
    ds
}

fn drawing(font: &Path, glyph: &str) -> Value {
    let g = ok(font, &["glyph", "show", glyph])["glyph"].clone();
    serde_json::json!({
        "strokes": g["strokes"],
        "outline": g["outline"],
        "advance": g["advance"],
    })
}

fn history_len(font: &Path) -> usize {
    ok(font, &["history"])["entries"].as_array().unwrap().len()
}

fn by_id(list: &Value, id: u64) -> Option<Value> {
    list.as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"] == id)
        .cloned()
}

#[test]
fn a_recipe_rebuilt_onto_a_fresh_font_draws_the_edited_glyphs_the_same_and_joins_again() {
    let dir = tempfile::tempdir().unwrap();
    let lords = recorded_font(&dir.path().join("lords"));
    let fresh = new_font(&dir.path().join("fresh"), "Fresh");
    // The new base lacks `q`: the change to it no longer applies.
    ok(&fresh, &["glyph", "delete", "q"]);
    let before = history_len(&fresh);
    let fresh_arg = fresh.to_str().unwrap();

    // A dry run lists everything and changes nothing.
    let dry = ok(
        &lords,
        &["font", "rebuild", "--onto", fresh_arg, "--dry-run"],
    );
    assert_eq!(dry["dry_run"], true, "{dry}");
    assert_eq!(history_len(&fresh), before);
    assert!(
        run(&fresh, &["glyph", "show", "a.join_out"])["ok"] == false,
        "a dry run joins nothing"
    );

    let done = ok(&lords, &["font", "rebuild", "--onto", fresh_arg]);
    let counts = &done["counts"];
    let total = counts["applied"].as_u64().unwrap()
        + counts["changed"].as_u64().unwrap()
        + counts["skipped"].as_u64().unwrap();
    assert_eq!(total, 20, "every entry is accounted for: {done}");
    assert_eq!(done["counts"], dry["counts"], "the dry run told the truth");

    // The edited glyphs are drawn as the recipe drew them.
    for g in EDITED {
        assert_eq!(drawing(&fresh, g), drawing(&lords, g), "{g}");
    }
    // `font join on` ran again on the new base. Its forms are there, drawn
    // from the new base's letters, and the entry records that it ran again.
    let join_id = ok(&lords, &["history"])["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["summary"] == "join letters")
        .unwrap()["id"]
        .as_u64()
        .unwrap();
    let join = by_id(&done["changed"], join_id).expect("join on is changed, not applied");
    assert!(
        join["how"].as_str().unwrap().contains("joined again"),
        "{join}"
    );
    assert!(by_id(&done["applied"], join_id).is_none());
    assert_eq!(drawing(&fresh, "a.join_out"), drawing(&lords, "a.join_out"));

    // A change that no longer applies is skipped, with the reason.
    let skipped = done["skipped"].to_string();
    assert!(
        skipped.contains("the new base has no glyph `q`"),
        "{skipped}"
    );
    assert!(skipped.contains("the font keeps its own name"), "{skipped}");
    assert_eq!(
        ok(&fresh, &["font", "info"])["info"]["family"],
        "Fresh",
        "another font keeps its name"
    );
    // The hand kerns and the note were replayed too.
    assert_eq!(ok(&fresh, &["kern", "get", "o", "v"])["value"], -20.0);
    assert_eq!(
        ok(&fresh, &["note", "list"])["notes"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    // One undo step in the font that received it.
    assert_eq!(history_len(&fresh), before + 1);
    let id = done["history_id"].as_u64().unwrap();
    let entry = &ok(&fresh, &["history", "--limit", "1"])["entries"][0];
    assert!(
        entry["summary"]
            .as_str()
            .unwrap()
            .starts_with("rebuild onto"),
        "{entry}"
    );
    ok(&fresh, &["undo", "--id", &id.to_string()]);
    assert!(run(&fresh, &["glyph", "show", "a.join_out"])["ok"] == false);
    assert_ne!(drawing(&fresh, "a"), drawing(&lords, "a"));
}

#[test]
fn a_font_rebuilt_onto_the_template_version_it_was_made_on_comes_out_the_same() {
    let dir = tempfile::tempdir().unwrap();
    let lords = recorded_font(dir.path());
    let drawn: Vec<Value> = EDITED.iter().map(|g| drawing(&lords, g)).collect();
    let before = history_len(&lords);

    // While it runs, a rebuild reports its progress on stderr, one line per
    // change. The reply stays the one document on stdout. A person or an
    // agent waiting on a long replay can see it progress.
    let out = loveletter()
        .arg("--font")
        .arg(&lords)
        .args(["font", "rebuild", "--onto", "latin-basic", "--dry-run"])
        .output()
        .unwrap();
    let dry: Value = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
    assert_eq!(dry["ok"], true, "{dry}");
    let dry = dry["result"].clone();
    let progress = String::from_utf8_lossy(&out.stderr);
    let replayed = before + 1;
    assert!(
        progress.contains(&format!("rebuild: 1 of {replayed} \u{2014} "))
            && progress.contains(&format!(
                "rebuild: {replayed} of {replayed} \u{2014} the change worked out"
            )),
        "{progress}"
    );
    assert_eq!(history_len(&lords), before, "a dry run changes nothing");
    assert_eq!(dry["base"], "template");

    let done = ok(&lords, &["font", "rebuild", "--onto", "latin-basic"]);
    assert_eq!(done["counts"], dry["counts"]);
    for (g, was) in EDITED.iter().zip(&drawn) {
        assert_eq!(&drawing(&lords, g), was, "{g}");
    }
    assert!(
        done["changed"].to_string().contains("joined again"),
        "{done}"
    );
    // Replayed on the same template version, the recipe makes the same font
    // again: none of the letters is drawn anew. (The form of a joined
    // capital depends on how the recogniser reads it, so that form may
    // change with the reading.)
    let anew = done["glyphs"].to_string();
    for g in EDITED {
        assert!(
            !anew.contains(&format!("\"{g}\"")),
            "{g} drawn anew: {anew}"
        );
    }

    // A second rebuild skips the first rebuild's entry and replays its
    // changes from their own entries.
    let again = ok(
        &lords,
        &["font", "rebuild", "--onto", "latin-basic", "--dry-run"],
    );
    if done["history_id"].is_u64() {
        let first = done["history_id"].as_u64().unwrap();
        let skipped = by_id(&again["skipped"], first).expect("the earlier rebuild is skipped");
        assert!(skipped["how"].as_str().unwrap().contains("earlier rebuild"));
    }
    for (g, was) in EDITED.iter().zip(&drawn) {
        assert_eq!(&drawing(&lords, g), was, "{g}");
    }
}

#[test]
fn rebuild_from_a_later_change_replays_only_what_follows() {
    let dir = tempfile::tempdir().unwrap();
    let lords = recorded_font(&dir.path().join("lords"));
    let fresh = new_font(&dir.path().join("fresh"), "Fresh");
    let entries = ok(&lords, &["history"])["entries"].clone();
    // Newest first: the last five changes.
    let from = entries[4]["id"].as_u64().unwrap();
    let done = ok(
        &lords,
        &[
            "font",
            "rebuild",
            "--onto",
            fresh.to_str().unwrap(),
            "--from",
            &from.to_string(),
        ],
    );
    let total = ["applied", "changed", "skipped"]
        .iter()
        .map(|k| done[*k].as_array().unwrap().len())
        .sum::<usize>();
    assert_eq!(total, 5, "{done}");
    // `u`'s skeleton was replayed. The pen that was set before `--from` was
    // not, so the fresh font draws `u` with its own pen.
    assert_eq!(
        drawing(&fresh, "u")["strokes"],
        drawing(&lords, "u")["strokes"]
    );
    assert_ne!(
        drawing(&fresh, "u")["outline"],
        drawing(&lords, "u")["outline"]
    );
    // `a` was edited before: the fresh font keeps the template's `a`.
    assert_ne!(
        drawing(&fresh, "a")["strokes"],
        drawing(&lords, "a")["strokes"]
    );
}

#[test]
fn rebuild_says_plainly_what_is_wrong() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "Empty");
    let v = run(&ds, &["font", "rebuild", "--onto", "latin-basic"]);
    assert_eq!(v["ok"], false);
    assert!(
        v["error"]["hint"].as_str().unwrap().contains("history"),
        "{v}"
    );

    ok(&ds, &["kern", "set", "o", "v", "-20"]);
    let v = run(&ds, &["font", "rebuild", "--onto", "no-such-thing"]);
    assert_eq!(v["error"]["code"], "not_found", "{v}");
    assert!(
        v["error"]["hint"]
            .as_str()
            .unwrap()
            .contains("template list")
    );

    let v = run(&ds, &["font", "rebuild", "--onto", ds.to_str().unwrap()]);
    assert_eq!(v["ok"], false, "{v}");
    assert!(
        v["error"]["hint"]
            .as_str()
            .unwrap()
            .contains("--onto latin-basic")
    );

    let v = run(
        &ds,
        &["font", "rebuild", "--onto", "latin-basic", "--from", "99"],
    );
    assert_eq!(v["ok"], false, "{v}");
    assert!(v["error"]["hint"].as_str().unwrap().contains("history"));
}

/// A font rebuilt onto a template that its history added replays that
/// addition as nothing to add, and goes on: the base already has every
/// glyph of that template.
#[test]
fn a_template_added_in_the_history_adds_nothing_onto_itself() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "Mixed");
    ok(&ds, &["font", "add-template", "greek-basic"]);
    // The base: another font with the Greek in it already.
    let base_dir = tempfile::tempdir().unwrap();
    let base = new_font(base_dir.path(), "Base");
    ok(&base, &["font", "add-template", "greek-basic"]);
    let onto = base.to_str().unwrap();
    let dry = ok(&ds, &["font", "rebuild", "--onto", onto, "--dry-run"]);
    assert!(
        dry.to_string()
            .contains("nothing to add: every glyph of greek-basic is in the new base"),
        "{dry}"
    );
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

/// A dry run with its timing lines: the reply, with the font's folder
/// written as `FONT` so that two copies of a font compare, and the numbers
/// of the entries that it replayed.
fn timed_dry_run(font: &Path) -> (String, Vec<String>) {
    let out = loveletter()
        .env("LOVELETTER_TIMING", "1")
        .arg("--font")
        .arg(font)
        .args(["font", "rebuild", "--onto", "latin-basic", "--dry-run"])
        .output()
        .unwrap();
    let reply: Value = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
    assert_eq!(reply["ok"], true, "{reply}");
    let folder = font.parent().unwrap().to_str().unwrap().to_owned();
    let replayed = String::from_utf8_lossy(&out.stderr)
        .lines()
        .filter_map(|l| l.strip_prefix("timing: rebuild: replay #"))
        .map(|l| l.split(' ').next().unwrap_or_default().to_owned())
        .collect();
    // The folder is taken out as the reply's JSON text spells it, which
    // writes each `\` of a Windows path as `\\`.
    let spelled = serde_json::to_string(&folder).unwrap();
    let spelled = spelled.trim_matches('"');
    (reply.to_string().replace(spelled, "FONT"), replayed)
}

/// A rebuild keeps its replay beside the font's history. The next rebuild,
/// after one more edit, replays only that edit onto it, and says what a
/// replay of the whole history says.
#[test]
fn a_dry_run_after_one_more_edit_replays_only_that_edit() {
    // CLI layer: which entries a rebuild replays shows only in its timing
    // lines on stderr, which the apps do not show.
    let dir = tempfile::tempdir().unwrap();
    let lords = recorded_font(&dir.path().join("lords"));
    let (_, first) = timed_dry_run(&lords);
    assert_eq!(first.len(), 20, "the first dry run replays every entry");
    ok(&lords, &["glyph", "set-sidebearings", "u", "--left", "30"]);
    // A copy of the font as it now stands, without the kept replay: its dry
    // run replays the whole history.
    let copy = dir.path().join("copy");
    copy_dir(lords.parent().unwrap(), &copy);
    std::fs::remove_file(copy.join(".loveletter").join("rebuild-replay.json"))
        .expect("the dry run kept its replay beside the history");
    let copy = copy.join(lords.file_name().unwrap());
    let (kept, replayed) = timed_dry_run(&lords);
    let (whole, all) = timed_dry_run(&copy);
    let last = ok(&lords, &["history", "--limit", "1"])["entries"][0]["id"].to_string();
    assert_eq!(replayed, vec![last], "only the new edit is replayed");
    assert_eq!(all.len(), 21);
    assert_eq!(kept, whole, "the replay kept is the replay made again");
}

#[test]
fn a_rebuild_onto_a_base_that_spells_the_names_differently_maps_them_by_code_point() {
    let dir = tempfile::tempdir().unwrap();
    let plain = crate::fixtures::font_into(
        &dir.path().join("plain"),
        &["--family", "Plain", "--template", "none"],
        &[],
    );
    // The recipe draws a glyph named by its code point.
    ok(
        &plain,
        &[
            "glyph",
            "new",
            "uni0061",
            "--unicode",
            "U+0061",
            "--advance",
            "600",
        ],
    );
    ok(
        &plain,
        &[
            "glyph",
            "add-stroke",
            "uni0061",
            "--id",
            "tick",
            "--role",
            "hairline",
            "--skeleton",
            TICK,
        ],
    );
    // The base spells the same letter `a`.
    let fresh = new_font(&dir.path().join("fresh"), "Fresh");
    let done = ok(
        &plain,
        &["font", "rebuild", "--onto", fresh.to_str().unwrap()],
    );
    let a = ok(&fresh, &["glyph", "show", "a"])["glyph"].clone();
    assert!(
        a["strokes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["id"] == "tick"),
        "the stroke lands on the base's `a`: {a} ({done})"
    );
    assert!(
        run(&fresh, &["glyph", "show", "uni0061"])["ok"] == false,
        "the base keeps its own name for the letter"
    );
}

#[test]
fn a_rebuild_kerns_the_new_base_again_when_the_recipe_kerned_by_measure() {
    let dir = tempfile::tempdir().unwrap();
    let kerned = new_font(&dir.path().join("kerned"), "Kerned");
    ok(&kerned, &["glyph", "derive", "--all"]);
    ok(&kerned, &["kern", "auto"]);
    let fresh = new_font(&dir.path().join("fresh"), "Fresh");
    ok(&fresh, &["glyph", "derive", "--all"]);
    assert!(
        ok(&fresh, &["kern", "list"])["pairs"]
            .as_array()
            .unwrap()
            .is_empty(),
        "the base starts unkerned"
    );
    let done = ok(
        &kerned,
        &["font", "rebuild", "--onto", fresh.to_str().unwrap()],
    );
    let kerned_again = done["changed"]
        .as_array()
        .unwrap()
        .iter()
        .any(|c| c["how"].as_str().unwrap_or("").contains("kerned again"));
    assert!(kerned_again, "{done}");
    let pairs = ok(&fresh, &["kern", "list"])["pairs"]
        .as_array()
        .unwrap()
        .len();
    assert!(pairs > 0, "the new base is kerned by the measure: {done}");
}

#[test]
fn a_dry_run_names_no_glyph_built_from_parts_that_a_later_step_redrew() {
    // œ is o and e. The recipe redraws e's neighbours and sets a new pen,
    // and the replay draws œ before its e is final. The rebuild then draws
    // œ again, so the dry run must not name it (2026-11-21: it named œ,
    // while the rebuild left the font as it stood).
    let dir = tempfile::tempdir().unwrap();
    let font = new_font(dir.path(), "Rebuilt");
    ok(
        &font,
        &[
            "glyph",
            "move-handle",
            "n",
            "--handle",
            "handle-arch-1",
            "--dy",
            "20",
        ],
    );
    ok(&font, &["glyph", "derive", "o"]);
    ok(
        &font,
        &[
            "font",
            "set-style",
            "--pen",
            r#"{"shape":"ellipse","width":90,"contrast":0.2,"angle_deg":30}"#,
        ],
    );
    ok(&font, &["kern", "set", "A", "V", "-60"]);
    ok(
        &font,
        &[
            "glyph",
            "set-sidebearings",
            "o",
            "--left",
            "40",
            "--right",
            "40",
        ],
    );
    let plan = ok(
        &font,
        &["font", "rebuild", "--onto", "latin-basic", "--dry-run"],
    );
    assert_eq!(plan["glyphs"], serde_json::json!([]), "{plan}");
}
