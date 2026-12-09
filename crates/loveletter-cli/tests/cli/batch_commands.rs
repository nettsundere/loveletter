//! CLI blackbox tests: `batch --commands` runs commands as one change.
//! - The commands leave the family's files as the same commands leave them
//!   when each runs on its own, in every style, and one undo takes the whole
//!   batch back in every style.
//! - A command sees what the commands before it did.
//! - Kerning, group and note edits run in a batch beside the glyph edits.
//! - A command that cannot run in a batch, or one that fails, stops the batch
//!   before anything is saved, and the error names the command and says why.
//! - A dry run reports what each style would save and saves nothing.
//! - A change of many steps (`batch --ops`) reaches the other styles one
//!   after another, and one undo takes it back in every style.
#![allow(clippy::expect_used, clippy::unwrap_used)]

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

fn fails(font: &Path, args: &[&str]) -> Value {
    let (success, v) = run(font, args);
    assert!(!success && v["ok"] == false, "{args:?}: {v}");
    v["error"].clone()
}

/// A Latin family of three styles, each in a folder of its own, so that a
/// change reaches two other styles at once.
fn family() -> (tempfile::TempDir, PathBuf) {
    crate::fixtures::font(
        &["--family", "Demo", "--template", "latin-basic"],
        &[
            &["font", "add-style", "Bold"],
            &["font", "add-style", "Italic"],
        ],
    )
}

const STYLES: [&str; 3] = ["Regular", "Bold", "Italic"];

/// A new bowl for `o`, a little wider than the template's.
const BOWL: &str = r#"[{"id":"bowl","role":"bowl","skeleton":"M 70 250 C 70 366 177 460 293 460 C 409 460 516 366 516 250 C 516 134 409 40 293 40 C 177 40 70 134 70 250 Z"}]"#;

/// Commands of each kind: a shared edit, a new glyph that the next command
/// edits, an edit of one style's own look, one in another style, and one
/// kept in its style with `--only`.
fn commands() -> Vec<Vec<&'static str>> {
    vec![
        vec!["glyph", "set-skeleton", "o", "--strokes", BOWL],
        vec!["glyph", "new", "o.alt", "--advance", "600"],
        vec!["glyph", "set-advance", "o.alt", "--advance", "610"],
        vec![
            "--in-style",
            "bold",
            "glyph",
            "set-advance",
            "o",
            "--advance",
            "640",
        ],
        vec!["glyph", "set-pen-scale", "o", "--scale", "0.9", "--only"],
    ]
}

/// Every glyph of every style, as `glyph show --all` prints it.
fn every_glyph(ds: &Path) -> Vec<Value> {
    STYLES
        .iter()
        .map(|style| ok(ds, &["--in-style", style, "glyph", "show", "--all"]))
        .collect()
}

fn history_top(ds: &Path, style: &str) -> Value {
    ok(ds, &["--in-style", style, "history", "--limit", "1"])["entries"][0].clone()
}

/// CLI e2e: the batch saves what the commands save one by one. That is its
/// promise to a fixer who replays a file of commands on a copy of the font.
#[test]
fn a_batch_of_commands_saves_what_the_commands_save_one_by_one() {
    let (_one_dir, one_by_one) = family();
    let (_batch_dir, batched) = family();
    let before = every_glyph(&batched);
    for command in commands() {
        ok(&one_by_one, &command);
    }
    let list = serde_json::to_string(&commands()).unwrap();
    let reply = ok(
        &batched,
        &["batch", "--commands", &list, "--label", "rounder o"],
    );
    assert_eq!(
        every_glyph(&batched),
        every_glyph(&one_by_one),
        "the batch left the family otherwise than the commands one by one"
    );

    // Each command's own reply, in order, with the style that it ran in.
    let rows = reply["commands"].as_array().unwrap();
    assert_eq!(rows.len(), 5);
    assert_eq!(rows[0]["command"], "glyph set-skeleton o");
    assert_eq!(rows[0]["reply"]["glyph"]["name"], "o");
    let carried: Vec<&str> = rows[0]["reply"]["styles"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| s["carried"] == true)
        .map(|s| s["style"].as_str().unwrap())
        .collect();
    assert_eq!(carried, ["Bold", "Italic"], "{}", rows[0]);
    assert_eq!(rows[3]["command"], "glyph set-advance o");
    assert_eq!(rows[3]["style"], "Bold");
    assert_eq!(rows[3]["reply"]["glyph"]["advance"], 640.0);

    // One entry in each style; the other styles' parts are carried from
    // Regular's, so undoing that one takes the batch back everywhere.
    let styles = reply["styles"].as_array().unwrap();
    let names: Vec<&str> = styles
        .iter()
        .map(|s| s["style"].as_str().unwrap())
        .collect();
    assert_eq!(names, STYLES);
    assert_eq!(styles[1]["carried_from"], "Regular");
    assert_eq!(styles[2]["carried_from"], "Regular");
    for style in STYLES {
        assert_eq!(history_top(&batched, style)["summary"], "rounder o");
    }
    let id = styles[0]["id"].to_string();
    assert!(
        reply["next_step"]
            .as_str()
            .unwrap()
            .contains(&format!("undo --id {id}")),
        "{}",
        reply["next_step"]
    );
    ok(&batched, &["undo", "--id", &id]);
    assert_eq!(
        every_glyph(&batched),
        before,
        "one undo left part of the batch"
    );
}

/// CLI e2e: one command a line, as typed in a shell, with quotes, a comment
/// and a leading `loveletter`; a dry run saves nothing.
#[test]
fn a_dry_run_of_commands_a_line_reports_each_style_and_saves_nothing() {
    let (dir, ds) = family();
    let file = dir.path().join("fix.txt");
    std::fs::write(
        &file,
        format!(
            "# make o rounder\nloveletter glyph set-skeleton o --strokes '{BOWL}'\n\n\
             glyph new \"o.alt\" --advance 600   # its alternate\n\
             glyph set-advance o.alt --advance 610\n"
        ),
    )
    .unwrap();
    let before = every_glyph(&ds);
    let top = history_top(&ds, "Regular");
    let reply = ok(
        &ds,
        &[
            "--dry-run",
            "batch",
            "--commands",
            &format!("@{}", file.display()),
        ],
    );
    assert_eq!(reply["dry_run"], true);
    let commands: Vec<&str> = reply["commands"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["command"].as_str().unwrap())
        .collect();
    assert_eq!(
        commands,
        [
            "glyph set-skeleton o",
            "glyph new o.alt",
            "glyph set-advance o.alt"
        ]
    );
    let styles: Vec<&str> = reply["styles"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["style"].as_str().unwrap())
        .collect();
    assert_eq!(styles, STYLES, "{reply}");
    assert!(reply["styles"][0]["glyphs"].as_u64().unwrap() >= 2);
    assert_eq!(every_glyph(&ds), before, "a dry run changed the font");
    assert_eq!(history_top(&ds, "Regular"), top);
}

/// CLI e2e: a command that cannot run in a batch is refused by its line,
/// with the reason, before anything runs, as are flags that only the batch
/// takes.
#[test]
fn a_batch_names_the_commands_it_cannot_run_and_changes_nothing() {
    let (_dir, ds) = family();
    let top = history_top(&ds, "Regular");
    let refused = fails(
        &ds,
        &[
            "batch",
            "--commands",
            "glyph set-advance o --advance 700\nglyph show o\nrender glyph o --out o.png\n\
             kern get o v\nkern marks\nfont set-metrics --x-height 520\nundo --id 1\n",
        ],
    );
    assert_eq!(refused["code"], "usage");
    assert_eq!(
        refused["details"]["refused"],
        json!([
            "line 2 (`glyph show`)",
            "line 3 (`render glyph`)",
            "line 4 (`kern get`)",
            "line 5 (`kern marks`)",
            "line 6 (`font set-metrics`)",
            "line 7 (`undo`)"
        ]),
        "{refused}"
    );
    let why: Vec<&str> = refused["details"]["reasons"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["why"].as_str().unwrap())
        .collect();
    assert!(why[0].contains("only reads"), "{refused}");
    assert!(why[3].contains("without --teach"), "{refused}");
    assert!(why[4].contains("as a whole"), "{refused}");
    assert!(why[5].contains("history"), "{refused}");
    let message = refused["message"].as_str().unwrap();
    assert!(
        message.starts_with(
            "6 commands cannot run in a batch. Line 2 (`glyph show`) only reads the font"
        ) && message.contains("Line 7 (`undo`) steps the history"),
        "{message}"
    );
    assert!(
        refused["hint"]
            .as_str()
            .unwrap()
            .contains("before or after")
    );

    let font_flag = fails(
        &ds,
        &[
            "batch",
            "--commands",
            r#"[["--font","other.designspace","glyph","set-advance","o","--advance","700"]]"#,
        ],
    );
    assert!(
        font_flag["message"].as_str().unwrap().contains("--font"),
        "{font_flag}"
    );
    let style = fails(
        &ds,
        &[
            "batch",
            "--commands",
            r#"[["--in-style","Black","glyph","set-advance","o","--advance","700"]]"#,
        ],
    );
    assert!(
        style["hint"]
            .as_str()
            .unwrap()
            .contains("Regular, Bold, Italic")
    );
    assert_eq!(
        history_top(&ds, "Regular"),
        top,
        "a refused batch changed the font"
    );
}

/// CLI e2e: a command that fails stops the batch, the error names it, and the
/// commands before it are not saved either. `--keep-existing` keeps a glyph
/// that `glyph new` would add again, so a file can be run twice.
#[test]
fn a_failing_command_stops_the_batch_and_saves_nothing() {
    let (_dir, ds) = family();
    let before = every_glyph(&ds);
    let failed = fails(
        &ds,
        &[
            "batch",
            "--commands",
            r#"[["glyph","set-advance","o","--advance","700"],["glyph","set-advance","nope","--advance","10"]]"#,
        ],
    );
    assert_eq!(failed["code"], "not_found");
    assert_eq!(failed["details"]["command"], "glyph set-advance nope");
    let message = failed["message"].as_str().unwrap();
    assert!(message.starts_with("command 2 "), "{message}");
    assert!(message.contains("Nothing was saved"), "{message}");
    assert_eq!(
        every_glyph(&ds),
        before,
        "a failed batch saved its first command"
    );

    let again = r#"[["glyph","new","o.alt","--advance","600"],["glyph","set-advance","o.alt","--advance","620"]]"#;
    ok(&ds, &["batch", "--commands", again]);
    fails(&ds, &["batch", "--commands", again]);
    let kept = ok(&ds, &["batch", "--commands", again, "--keep-existing"]);
    assert_eq!(kept["kept"], json!(["o.alt"]));
    assert_eq!(kept["commands"][0]["reply"]["reply"], "unchanged");
}

/// CLI e2e: a kerning pair, a group, a note and a scaled glyph run in one
/// batch beside a glyph edit, each as it runs on its own, and one undo takes
/// them all back.
#[test]
fn kerning_groups_and_notes_run_in_a_batch_and_undo_together() {
    let (_dir, ds) = family();
    let before = every_glyph(&ds);
    let kern_before = ok(&ds, &["kern", "get", "T", "o"]);
    let voice_before = ok(&ds, &["kern", "voice", "show"]);
    let commands = json!([
        ["glyph", "transform", "o", "--scale-x", "0.95"],
        ["kern", "set", "T", "o", "-60"],
        ["group", "set", "round", "o", "c", "e"],
        ["note", "add", "--glyph", "o", "--text", "a little narrower"],
        ["kern", "voice", "set", "--lowercase", "1.1"],
    ])
    .to_string();
    let reply = ok(
        &ds,
        &["batch", "--commands", &commands, "--label", "narrower o"],
    );
    let rows = reply["commands"].as_array().unwrap();
    let names: Vec<&str> = rows
        .iter()
        .map(|r| r["command"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "glyph transform o",
            "kern set T o",
            "group set round o c e",
            "note add",
            "kern voice set"
        ],
        "{reply}"
    );
    assert!(rows[0]["reply"]["transformed"].is_object(), "{reply}");
    assert_eq!(
        rows[3]["reply"]["note"]["text"], "a little narrower",
        "{reply}"
    );

    assert_eq!(ok(&ds, &["kern", "get", "T", "o"])["value"], -60.0);
    let groups = ok(&ds, &["group", "list"]);
    assert_eq!(
        groups["groups"]["round"],
        json!(["o", "c", "e"]),
        "{groups}"
    );
    let notes = ok(&ds, &["note", "list"])["notes"].clone();
    assert_eq!(notes.as_array().unwrap().len(), 1, "{notes}");
    assert_ne!(ok(&ds, &["kern", "voice", "show"]), voice_before);
    for style in STYLES {
        assert_eq!(history_top(&ds, style)["summary"], "narrower o", "{style}");
    }

    let id = reply["styles"][0]["id"].to_string();
    ok(&ds, &["undo", "--id", &id]);
    assert_eq!(every_glyph(&ds), before, "one undo left part of the batch");
    assert_eq!(ok(&ds, &["kern", "get", "T", "o"]), kern_before);
    assert!(ok(&ds, &["group", "list"])["groups"].get("round").is_none());
    assert_eq!(ok(&ds, &["note", "list"])["notes"], json!([]));
    assert_eq!(ok(&ds, &["kern", "voice", "show"]), voice_before);
}

/// CLI e2e: a change of many steps reaches the family's other styles one
/// after another, and a change of a few steps reaches them side by side.
/// Either way, one undo takes the change back in every style. The order shows
/// only in the timing lines, because each style ends the same either way.
#[test]
fn a_large_change_reaches_the_styles_one_after_another() {
    let (_dir, ds) = family();
    let before = every_glyph(&ds);
    let anchors = |x: usize| {
        json!({
            "op": "set_anchors",
            "glyph": "o",
            "anchors": [{ "name": "top", "x": x, "y": 700 }],
        })
    };
    let one_after_another = |ops: &[Value]| -> bool {
        let out = loveletter()
            .env("LOVELETTER_TIMING", "1")
            .arg("--font")
            .arg(&ds)
            .args(["batch", "--ops", &serde_json::to_string(ops).unwrap()])
            .output()
            .unwrap();
        let v: Value = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
        assert!(out.status.success() && v["ok"] == true, "{v}");
        let carried: Vec<&str> = v["result"]["styles"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|s| s["carried"] == true)
            .map(|s| s["style"].as_str().unwrap())
            .collect();
        assert_eq!(carried, ["Bold", "Italic"], "{v}");
        String::from_utf8_lossy(&out.stderr)
            .lines()
            .any(|l| l.starts_with("timing: carry: one style after another"))
    };

    let small: Vec<Value> = (0..2).map(|i| anchors(280 + i)).collect();
    assert!(!one_after_another(&small), "two steps go side by side");
    let large: Vec<Value> = (0..300).map(|i| anchors(250 + i % 50)).collect();
    assert!(one_after_another(&large), "300 steps go one after another");
    let o = ok(&ds, &["glyph", "show", "o"])["glyph"].clone();
    assert_eq!(o["anchors"][0]["x"], 299.0, "the last step stands: {o}");

    // Each change is one undo step of the family, the newest first.
    for _ in 0..2 {
        let history = ok(&ds, &["history"]);
        let id = history["entries"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["applied"] == true)
            .unwrap()["id"]
            .to_string();
        ok(&ds, &["undo", "--id", &id]);
    }
    assert_eq!(every_glyph(&ds), before, "the undo left part of a change");
}
