//! CLI blackbox test: a font that a newer build wrote carries a field that
//! this build does not know, inside the font's `com.loveletter.font` lib.
//! The CLI reports this as a version skew, not as a raw serde error:
//! - exit 8 and code `newer_format`;
//! - the name of the unknown field;
//! - "update" as the next step.
//!
//! So an agent upgrades instead of suspecting a corrupt font. Below the UI
//! layer because the exit code and the exact hint belong to the CLI. The UI
//! scenario covers the open sheet.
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

fn new_font(dir: &Path) -> PathBuf {
    loveletter()
        .args(["font", "new"])
        .arg(dir)
        .args([
            "--family",
            "Demo",
            "--style",
            "Regular",
            "--template",
            "none",
        ])
        .assert()
        .success();
    dir.join("Demo.designspace")
}

/// A field that this build does not know, put into the font's pen inside the
/// `com.loveletter.font` lib exactly as a newer build would have written it.
/// `Pen` refuses unknown members, so the error about a newer field comes from here.
fn add_unknown_field(dir: &Path, field: &str) {
    let lib_path = dir.join("Demo-Regular.ufo").join("lib.plist");
    let mut lib = plist::Value::from_file(&lib_path).expect("read lib.plist");
    let pen = lib
        .as_dictionary_mut()
        .expect("lib is a dict")
        .get_mut("com.loveletter.font")
        .expect("font lib present")
        .as_dictionary_mut()
        .expect("font lib is a dict")
        .get_mut("style")
        .expect("style present")
        .as_dictionary_mut()
        .expect("style is a dict")
        .get_mut("pen")
        .expect("pen present")
        .as_dictionary_mut()
        .expect("pen is a dict");
    pen.insert(field.to_owned(), plist::Value::Boolean(true));
    lib.to_file_xml(&lib_path).expect("write lib.plist");
}

/// The CLI refuses to open the font with a version-skew error, not a raw serde
/// error. The code reports that the font is newer, the message names the
/// unknown field, and the hint tells the agent to update.
#[test]
fn an_unknown_field_is_named_as_version_skew() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    add_unknown_field(dir.path(), "future_field");

    let out = loveletter()
        .arg("--font")
        .arg(&ds)
        .args(["glyph", "list"])
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(8),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let v: Value = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
    assert_eq!(v["ok"], false, "{v}");
    assert_eq!(v["error"]["code"], "newer_format", "{v}");
    let message = v["error"]["message"].as_str().unwrap();
    assert!(message.contains("`future_field`"), "{message}");
    assert!(message.contains("newer"), "{message}");
    let hint = v["error"]["hint"].as_str().unwrap();
    assert!(hint.contains("update"), "{hint}");
}

/// A font whose format number is newer than this build can read: the same
/// code and exit, with the format numbers in the message.
#[test]
fn a_font_with_a_newer_format_number_is_named_as_version_skew() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    let lib_path = dir.path().join("Demo-Regular.ufo").join("lib.plist");
    let mut lib = plist::Value::from_file(&lib_path).expect("read lib.plist");
    lib.as_dictionary_mut().expect("lib is a dict").insert(
        "com.loveletter.format".to_owned(),
        plist::Value::Integer((loveletter_format::FORMAT_VERSION as i64 + 1).into()),
    );
    lib.to_file_xml(&lib_path).expect("write lib.plist");

    let out = loveletter()
        .arg("--font")
        .arg(&ds)
        .args(["glyph", "list"])
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(8),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let v: Value = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
    assert_eq!(v["ok"], false, "{v}");
    assert_eq!(v["error"]["code"], "newer_format", "{v}");
    let message = v["error"]["message"].as_str().unwrap();
    assert!(
        message.contains("saved by a newer Loveletter (format"),
        "{message}"
    );
    assert!(
        v["error"]["hint"].as_str().unwrap().contains("Update"),
        "{v}"
    );
}

/// A font with drawn letters, so that a glyph has strokes with roles.
fn new_drawn_font(dir: &Path) -> PathBuf {
    crate::fixtures::font_into(dir, &["--family", "Demo", "--template", "latin-basic"], &[])
}

/// The error a command ends with: exit 8 and the JSON error.
fn refused(ds: &Path, args: &[&str]) -> Value {
    let out = loveletter()
        .arg("--font")
        .arg(ds)
        .args(args)
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(8),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let v: Value = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
    assert_eq!(v["ok"], false, "{v}");
    v["error"].clone()
}

/// A stroke with a role that this build does not know (a newer build added
/// one, as the `join` role was added) is the same version skew as an unknown
/// field. The error names the variant and the glyph, and the next step is to
/// update. It is not a serde dump about expected variants.
#[test]
fn an_unknown_stroke_role_is_named_as_version_skew() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_drawn_font(dir.path());
    let glif = dir.path().join("Demo-Regular.ufo/glyphs/n.glif");
    let text = std::fs::read_to_string(&glif).unwrap();
    let role = text
        .find("<key>role</key>")
        .expect("n has a stroke with a role");
    let open = role + text[role..].find("<string>").unwrap() + "<string>".len();
    let close = open + text[open..].find("</string>").unwrap();
    let edited = format!("{}from_the_future{}", &text[..open], &text[close..]);
    std::fs::write(&glif, edited).unwrap();

    let err = refused(&ds, &["glyph", "list"]);
    assert_eq!(err["code"], "newer_format", "{err}");
    let message = err["message"].as_str().unwrap();
    assert!(message.contains("glyph `n`"), "{message}");
    assert!(message.contains("`from_the_future`"), "{message}");
    assert!(message.contains("newer Loveletter"), "{message}");
    assert!(!message.contains("expected one of"), "{message}");
    assert_eq!(
        err["hint"],
        "The font may have been saved by a newer Loveletter: update the app, then open it again.",
        "{err}"
    );
}

/// The same holds in the history. An op that this build does not know comes
/// from a newer build. The CLI reports it as a version skew with the line,
/// not as a corrupt file. A history listing reads only the head of each
/// entry, so `undo`, which must read the op, is the command that finds the skew.
#[test]
fn an_unknown_op_in_the_history_is_named_as_version_skew() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    loveletter()
        .arg("--font")
        .arg(&ds)
        .args(["font", "set-brief", "A hand for letters home"])
        .assert()
        .success();
    let history = dir.path().join(".loveletter/history.jsonl");
    let text = std::fs::read_to_string(&history).expect("the change was recorded");
    let edited = text.replacen(
        "\"op\":\"set_brief\"",
        "\"op\":\"set_brief_from_the_future\"",
        1,
    );
    assert_ne!(
        edited, text,
        "the history line shape changed; update this test"
    );
    std::fs::write(&history, edited).unwrap();

    let err = refused(&ds, &["undo", "--id", "1"]);
    assert_eq!(err["code"], "newer_format", "{err}");
    let message = err["message"].as_str().unwrap();
    assert!(message.contains("`set_brief_from_the_future`"), "{message}");
    assert!(message.contains("history line 1"), "{message}");
    assert!(message.contains("newer Loveletter"), "{message}");
    assert_eq!(
        err["hint"],
        "The font may have been saved by a newer Loveletter: update the app, then open it again.",
        "{err}"
    );
}

/// `font info` names the format that the font is written at, and the format
/// that this build reads. A bare font stays at the oldest format that can
/// read it. A font that uses a feature of a newer build is written at the
/// format that can read it (a joined font, which records its join engine, at 16).
#[test]
fn font_info_names_the_format_written_and_read() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    let out = loveletter()
        .arg("--font")
        .arg(&ds)
        .args(["font", "info"])
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    let reads = u32::try_from(v["result"]["format"]["reads"].as_u64().unwrap()).unwrap();
    assert_eq!(reads, loveletter_format::FORMAT_VERSION, "{v}");
    assert_eq!(
        v["result"]["format"]["written"],
        crate::format_number::newest(),
        "{v}"
    );

    let joined_dir = tempfile::tempdir().unwrap();
    loveletter()
        .args(["font", "new"])
        .arg(joined_dir.path())
        .args(["--family", "Hand", "--template", "latin-cursive"])
        .assert()
        .success();
    let out = loveletter()
        .arg("--font")
        .arg(joined_dir.path().join("Hand.designspace"))
        .args(["font", "info"])
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["result"]["joins"]["state"], "current", "{v}");
    assert_eq!(
        v["result"]["format"]["written"],
        crate::format_number::newest(),
        "{v}"
    );
}

/// The format that `font info` reports a font was written at.
fn written_format(ds: &Path) -> Value {
    let out = loveletter()
        .arg("--font")
        .arg(ds)
        .args(["font", "info"])
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    v["result"]["format"]["written"].clone()
}

/// A column kerned by measure needs format 19. A column pair kerned by hand
/// needs 20: a format 19 build would open the font, and on save it would drop
/// the pair set by hand (and its mark in the history).
#[test]
fn a_column_pair_kerned_by_hand_needs_format_20() {
    let dir = tempfile::tempdir().unwrap();
    loveletter()
        .args(["font", "new"])
        .arg(dir.path())
        .args(["--family", "Demo", "--template", "kana-basic"])
        .assert()
        .success();
    let ds = dir.path().join("Demo.designspace");
    for args in [
        &["font", "vertical", "on"][..],
        &["kern", "auto", "--vertical"],
    ] {
        loveletter()
            .arg("--font")
            .arg(&ds)
            .args(args)
            .assert()
            .success();
    }
    assert_eq!(written_format(&ds), crate::format_number::newest());

    loveletter()
        .arg("--font")
        .arg(&ds)
        .args(["kern", "set", "ア", "イ", "-70", "--vertical"])
        .assert()
        .success();
    assert_eq!(written_format(&ds), crate::format_number::newest());
}
