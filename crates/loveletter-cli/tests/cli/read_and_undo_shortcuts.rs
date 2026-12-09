//! CLI blackbox tests: the shortcuts that an agent's long loops asked for.
//! `font legibility --characters` and `--set` read only the characters named,
//! so a change to one part is read on its own characters in seconds, not the
//! whole font. `undo --latest` takes back the actor's own latest change and
//! refuses one by another actor. These sit below the UI layer because they
//! count the characters read by a stand-in reader and compare actors, which
//! no window shows.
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

fn reply(font: &Path, args: &[&str], ocr: Option<&Path>) -> Value {
    let mut cmd = loveletter();
    if let Some(ocr) = ocr {
        cmd.env("LOVELETTER_OCR", ocr);
    }
    let out = cmd.arg("--font").arg(font).args(args).output().unwrap();
    serde_json::from_slice(&out.stdout).expect("stdout is one JSON document")
}

fn ok(font: &Path, args: &[&str], ocr: Option<&Path>) -> Value {
    let v = reply(font, args, ocr);
    assert!(v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

/// A reader that answers every picture with one word, as `loveletter-ocr`
/// answers: enough to count what was read, without a recogniser.
#[cfg(unix)]
fn stand_in_reader(dir: &Path) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let script = dir.join("stand-in-reader.sh");
    std::fs::write(
        &script,
        r#"#!/bin/sh
pictures=""
while [ $# -gt 0 ]; do
  case "$1" in
    --languages|--timeout) shift 2 ;;
    *) pictures="$pictures
$1"; shift ;;
  esac
done
IFS='
'
for picture in $pictures; do
  printf '{"width":100,"height":20,"lines":[{"text":"minimum","box":[0,0,100,20]}]}
'
done
"#,
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    script
}

#[cfg(unix)]
#[test]
fn legibility_reads_only_the_characters_named() {
    let dir = tempfile::tempdir().unwrap();
    let (_font_dir, ds) = crate::fixtures::font(
        &["--family", "Read", "--template", "latin-basic"],
        &[
            &["font", "add-template", "cyrillic-basic"],
            &["glyph", "derive", "--all"],
        ],
    );
    let reader = stand_in_reader(dir.path());
    let read = ok(
        &ds,
        &["font", "legibility", "--characters", "abq"],
        Some(&reader),
    );
    assert_eq!(read["characters"]["characters_tested"], 3, "{read}");
    assert_eq!(read["characters"]["left_out"], 0, "{read}");
    // A set reads every character of it that the font draws, and no other.
    let set = ok(
        &ds,
        &["font", "legibility", "--set", "cyrillic"],
        Some(&reader),
    );
    let tested = set["characters"]["characters_tested"].as_u64().unwrap();
    assert!((30..=200).contains(&tested), "{set}");
    let misread: Vec<char> = set["characters"]["misread"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["character"].as_str().unwrap().chars().next().unwrap())
        .collect();
    assert!(misread.iter().all(|c| !c.is_ascii_alphabetic()), "{set}");

    // Rounds read each character once per round, on lines in another order.
    let rounds = ok(
        &ds,
        &["font", "legibility", "--characters", "abq", "--rounds", "3"],
        Some(&reader),
    );
    assert_eq!(rounds["characters"]["characters_tested"], 3, "{rounds}");
    assert_eq!(rounds["characters"]["readings"], 9, "{rounds}");
}

#[test]
fn undo_latest_takes_back_only_the_actors_own_change() {
    let (_dir, ds) = crate::fixtures::font(&["--family", "Undo"], &[]);
    let set = |actor: &str, width: &str| {
        ok(
            &ds,
            &[
                "--actor",
                actor,
                "glyph",
                "set-advance",
                "a",
                "--advance",
                width,
            ],
            None,
        )
    };
    set("one", "510");
    let undone = ok(&ds, &["--actor", "one", "undo", "--latest"], None);
    assert_eq!(undone["undone"].as_array().unwrap().len(), 1, "{undone}");

    set("one", "520");
    let refused = reply(&ds, &["--actor", "two", "undo", "--latest"], None);
    assert_eq!(refused["ok"], false, "{refused}");
    assert_eq!(refused["error"]["code"], "conflict", "{refused}");
    let message = refused["error"]["message"].as_str().unwrap();
    assert!(
        message.contains("by one") && message.contains("not by two"),
        "{message}"
    );
    // Nothing was taken back: the advance stays as `one` set it.
    let shown = ok(&ds, &["glyph", "show", "a"], None);
    assert_eq!(shown["glyph"]["advance"], 520.0, "{shown}");
}

/// Deleting a left form with --recompose lays the characters that used it
/// out again from their structures, in every style of the family: the part
/// takes its place back, squeezed, and no glyph is left built on the form.
#[test]
fn deleting_a_form_with_recompose_gives_its_place_back_in_every_style() {
    let (_dir, ds) = crate::fixtures::font(
        &["--family", "Forms", "--template", "cjk-basic"],
        &[
            &["glyph", "derive", "--all"],
            &["font", "add-style", "Bold"],
        ],
    );
    // 計 takes the left form of 言 that cjk-basic brings from Sea of Love.
    ok(
        &ds,
        &["glyph", "compose", "uni8A08", "--ids", "⿰言十"],
        None,
    );
    let parts = |style: &str| -> String {
        ok(
            &ds,
            &["--in-style", style, "glyph", "show", "uni8A08"],
            None,
        )["glyph"]["components"]
            .to_string()
    };
    assert!(
        parts("Regular").contains("uni8A00.left"),
        "{}",
        parts("Regular")
    );

    let r = ok(
        &ds,
        &["glyph", "delete", "uni8A00.left", "--recompose"],
        None,
    );
    assert!(
        r["recomposed"]
            .as_array()
            .unwrap()
            .iter()
            .any(|g| g == "uni8A08"),
        "{r}"
    );
    for style in ["Regular", "Bold"] {
        let now = parts(style);
        assert!(
            !now.contains("uni8A00.left") && now.contains("uni8A00"),
            "{style}: {now}"
        );
        let shown = ok(
            &ds,
            &["--in-style", style, "glyph", "show", "uni8A08"],
            None,
        );
        assert_eq!(shown["glyph"]["structure"], "⿰言十", "{style}: {shown}");
    }
}
