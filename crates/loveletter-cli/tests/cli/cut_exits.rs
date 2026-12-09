//! CLI blackbox test: a joined pair looks broken because the exit of the
//! first letter is cut flat. On an upstroke a pointed pen thins the exit to
//! a hairline. A `butt` end there loses the thin tip, so the ink stops short
//! of the exit and the next letter meets a gap. `font join check` reports
//! that cause and the fix (a round exit terminal), not just "broken". With
//! the round end, the pair joins. This test sits below the UI layer because
//! it reads the fix from the reply of the check; the apps show the same text.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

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

/// `C` drawn by hand as the capital of a word, leaving into the next letter.
/// Its exit stroke stops a little short of the exit plug and ends in `end`.
fn c_leaving(end: &str) -> String {
    format!(
        r#"[{{"id":"body","role":"bowl","skeleton":"M312,585 C327,632.6 290.4,691.2 240.5,691.2 C98.8,691.2 91,501.7 91,360 C91,219.9 80.9,25 221,25 C290,25 340,0 390,14","end":{{"kind":"{end}"}}}}]"#
    )
}

/// `C` joined into `a`, as `font join check` scores it.
fn c_into_a(font: &Path) -> Value {
    let check = ok(font, &["font", "join", "check", "--no-legibility"]);
    check["pairs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["left"] == "C" && p["right"] == "a")
        .cloned()
        .unwrap_or_else(|| panic!("C·a is scored: {check}"))
}

#[test]
fn a_pair_broken_by_a_cut_exit_names_the_round_end() {
    let dir = tempfile::tempdir().unwrap();
    loveletter()
        .args(["font", "new"])
        .arg(dir.path())
        .args(["--family", "Demo", "--template", "latin-cursive"])
        .assert()
        .success();
    let ds = dir.path().join("Demo.designspace");
    ok(
        &ds,
        &[
            "font",
            "set-style",
            "--pen",
            r#"{"shape":"pointed","width":80.0,"hairline":0.2,"shade":0.5}"#,
        ],
    );
    ok(&ds, &["font", "join", "on", "--no-legibility"]);

    ok(
        &ds,
        &[
            "glyph",
            "set-skeleton",
            "C.join_out",
            "--strokes",
            &c_leaving("butt"),
        ],
    );
    let pair = c_into_a(&ds);
    assert_eq!(pair["broken"], true, "{pair}");
    let fix = pair["fix"].as_str().unwrap();
    assert!(fix.contains("`butt`"), "{fix}");
    assert!(fix.contains("round end"), "{fix}");
    assert!(fix.contains("font join connect C a"), "{fix}");
    assert!(fix.contains("stroke `body`"), "{fix}");
    assert_eq!(pair["at_fault"], "C", "the leaving letter's to fix: {pair}");

    // With a round end, as the fix advises, the same exit keeps its ink and
    // the pair joins.
    ok(
        &ds,
        &[
            "glyph",
            "set-skeleton",
            "C.join_out",
            "--strokes",
            &c_leaving("round"),
        ],
    );
    let pair = c_into_a(&ds);
    assert_eq!(pair["broken"], false, "{pair}");
}
