//! CLI blackbox test: a `kern set` by hand names the pairs that its voice
//! learning would move, before they move. (This is the re-kern that the
//! font's "kerning follows the shapes" setting makes.) The command can also
//! keep only the pair that was asked for. Nielsen 1 and 3: the person sees
//! what the voice moves and can keep only the hand pair.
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

fn ok(font: &Path, args: &[&str]) -> Value {
    let out = loveletter()
        .arg("--font")
        .arg(font)
        .args(args)
        .assert()
        .success();
    let v: Value =
        serde_json::from_slice(&out.get_output().stdout).expect("stdout is one JSON document");
    assert_eq!(v["ok"], true, "{v}");
    v["result"].clone()
}

fn new_font(template: &str) -> (tempfile::TempDir, PathBuf) {
    crate::fixtures::font(
        &[
            "--family",
            "Demo",
            "--style",
            "Regular",
            "--template",
            template,
        ],
        &[&["glyph", "derive", "--all"]],
    )
}

/// The pairs that `kern list` names, except one, as sortable rows. These are
/// the pairs in the table beside the hand pair.
fn pairs_except(pairs: &Value, left: &str, right: &str) -> Vec<(String, String, f64)> {
    let mut rows: Vec<(String, String, f64)> = pairs
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| !(p["left"] == left && p["right"] == right))
        .map(|p| {
            (
                p["left"].as_str().unwrap().to_owned(),
                p["right"].as_str().unwrap().to_owned(),
                p["value"].as_f64().unwrap(),
            )
        })
        .collect();
    rows.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then(a.1.cmp(&b.1))
            .then(a.2.partial_cmp(&b.2).unwrap())
    });
    rows
}

/// A `kern set` by hand names the pairs that the voice would move.
/// `--no-rekern` keeps only the hand pair and still names what would have
/// moved.
#[test]
fn a_hand_kern_set_names_the_pairs_it_would_move_and_can_keep_only_the_pair() {
    let (_dir, ds) = new_font("latin-basic");
    ok(&ds, &["kern", "auto"]);

    // First a dry run. Nothing is saved, and the reply names the pairs that
    // the voice would move.
    let table = ok(&ds, &["kern", "list"])["pairs"].clone();
    let preview = ok(&ds, &["--dry-run", "kern", "set", "T", "o", "-33"]);
    assert_eq!(preview["dry_run"], true, "{preview}");
    assert!(preview.get("rekerned").is_none(), "{preview}");
    let would = preview["rekerned_pairs"]
        .as_array()
        .expect("the pairs that would move, named");
    assert!(!would.is_empty(), "{preview}");
    for pair in would {
        assert!(pair["left"].is_string(), "{pair}");
        assert!(pair["right"].is_string(), "{pair}");
        assert!(
            pair["before"].is_null() || pair["before"].is_number(),
            "{pair}"
        );
        assert!(
            pair["after"].is_null() || pair["after"].is_number(),
            "{pair}"
        );
    }
    assert_eq!(
        ok(&ds, &["kern", "list"])["pairs"],
        table,
        "a dry run saves nothing"
    );

    // The real run names the pairs that it moved, and the count matches. The
    // hand pair itself is kept, not moved.
    let set = ok(&ds, &["kern", "set", "T", "o", "-33"]);
    let moved = set["rekerned_pairs"]
        .as_array()
        .expect("the pairs that moved, named");
    assert!(!moved.is_empty(), "{set}");
    assert_eq!(
        set["rekerned"].as_u64().unwrap() as usize,
        moved.len(),
        "{set}"
    );
    let hand = ok(&ds, &["kern", "get", "T", "o"]);
    assert_eq!(hand["value"], -33.0, "{hand}");
    assert_eq!(hand["by_hand"], true, "{hand}");
    assert!(
        !moved.iter().any(|p| p["left"] == "T" && p["right"] == "o"),
        "a hand pair is kept, not kerned again: {set}"
    );

    // `--no-rekern` keeps only the hand pair, and still names what would
    // have moved.
    let table_before = ok(&ds, &["kern", "list"])["pairs"].clone();
    let kept = ok(&ds, &["--no-rekern", "kern", "set", "T", "o", "-44"]);
    assert!(kept.get("rekerned").is_none(), "{kept}");
    assert!(kept.get("rekerned_pairs").is_none(), "{kept}");
    let would = kept["would_rekern"]
        .as_array()
        .expect("the pairs that would have moved, named");
    assert!(!would.is_empty(), "{kept}");
    assert_eq!(ok(&ds, &["kern", "get", "T", "o"])["value"], -44.0);
    let table_after = ok(&ds, &["kern", "list"])["pairs"].clone();
    assert_eq!(
        pairs_except(&table_after, "T", "o"),
        pairs_except(&table_before, "T", "o"),
        "only the hand pair moved"
    );
}
