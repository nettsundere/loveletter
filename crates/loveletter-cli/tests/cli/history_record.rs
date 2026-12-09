//! CLI blackbox tests: `history --id <n>` shows what one change recorded.
//! An agent that checks what undo or redo will write reads the change's
//! op, its inverse and its redo record from the reply, and no longer from
//! `history.jsonl` and the packed files.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use assert_cmd::Command;
use serde_json::{Value, json};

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

#[test]
fn one_change_shows_its_op_its_inverse_and_after_undo_its_redo_record() {
    let dir = tempfile::tempdir().unwrap();
    let font = crate::fixtures::font_into(dir.path(), &["--family", "Demo"], &[]);
    ok(&font, &["glyph", "set-advance", "A", "--advance", "700"]);

    let shown = ok(&font, &["history", "--id", "1"]);
    let entry = &shown["entry"];
    assert_eq!(shown["cursor"], 1);
    assert_eq!(entry["id"], 1);
    assert_eq!(entry["applied"], true);
    assert_eq!(entry["actor"], "cli");
    assert_eq!(entry["summary"], "set advance of A to 700");
    for record in ["op", "inverse"] {
        assert_eq!(entry[record]["kind"], "set_advance", "{entry}");
        assert_eq!(entry[record]["ops"], 1, "{entry}");
        assert_eq!(entry[record]["glyphs"], json!(["A"]), "{entry}");
        assert_eq!(entry[record]["whole_font"], false, "{entry}");
        assert!(entry[record]["bytes"].as_u64().unwrap() > 0, "{entry}");
    }
    // A change that is applied has no redo record, and the short reply
    // leaves the record itself out.
    assert!(entry.get("redo").is_none(), "{entry}");
    assert!(entry.get("record").is_none(), "{entry}");

    // Undo keeps what the change's files held, for redo to put back.
    ok(&font, &["undo", "--id", "1"]);
    let undone = ok(&font, &["history", "--id", "1"]);
    assert_eq!(undone["cursor"], 0);
    assert_eq!(undone["entry"]["applied"], false);
    assert_eq!(
        undone["entry"]["redo"]["op"]["glyphs"],
        json!(["A"]),
        "{undone}"
    );

    // The whole record is what the history holds: the op with its values.
    let full = ok(&font, &["history", "--id", "1", "--full"]);
    let record = &full["entry"]["record"];
    assert_eq!(record["op"]["op"], "set_advance", "{full}");
    assert_eq!(record["op"]["advance"], 700.0, "{full}");
    assert_eq!(
        full["entry"]["op"]["bytes"].as_u64().unwrap(),
        serde_json::to_string(&record["op"]).unwrap().len() as u64,
        "the size is the size of the op as JSON: {full}"
    );
}

#[test]
fn a_batch_names_its_ops_and_its_glyphs_once_each() {
    let dir = tempfile::tempdir().unwrap();
    let font = crate::fixtures::font_into(dir.path(), &["--family", "Demo"], &[]);
    let ops = json!([
        { "op": "set_advance", "glyph": "A", "advance": 610.0 },
        { "op": "set_advance", "glyph": "B", "advance": 620.0 },
        { "op": "set_advance", "glyph": "A", "advance": 630.0 },
    ]);
    ok(
        &font,
        &[
            "batch",
            "--ops",
            &ops.to_string(),
            "--label",
            "three widths",
        ],
    );
    let entry = ok(&font, &["history", "--id", "1"])["entry"].clone();
    assert_eq!(entry["op"]["kind"], "batch", "{entry}");
    assert_eq!(entry["op"]["label"], "three widths", "{entry}");
    assert_eq!(entry["op"]["ops"], 3, "{entry}");
    assert_eq!(entry["op"]["glyphs"], json!(["A", "B"]), "{entry}");
}

#[test]
fn a_change_that_the_history_does_not_hold_is_refused_with_a_next_step() {
    let dir = tempfile::tempdir().unwrap();
    let font = crate::fixtures::font_into(dir.path(), &["--family", "Demo"], &[]);
    let v = run(&font, &["history", "--id", "7"]);
    assert_eq!(v["ok"], false, "{v}");
    assert_eq!(v["error"]["code"], "validation", "{v}");
    assert_eq!(
        v["error"]["message"], "the font's history holds no change 7",
        "{v}"
    );
    assert!(
        v["error"]["hint"].as_str().unwrap().contains("`history`"),
        "{v}"
    );
    // The whole record belongs to one change, so --full alone is refused.
    let v = run(&font, &["history", "--full"]);
    assert_eq!(v["error"]["code"], "usage", "{v}");
}
