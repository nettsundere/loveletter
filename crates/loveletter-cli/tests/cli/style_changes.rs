//! CLI blackbox tests: `font add-style` and `font remove-style` are each
//! one change in the family's history, which is the first style's history.
//!
//! Removing a style takes its source and instance out of the designspace,
//! with every axis that came with it. It also moves the style's folder into
//! the family's history folder. Adding a style gives it a place on every
//! axis, and an axis of its own when its name gives no place. `undo` takes
//! either change back, and `redo` makes it again.
//!
//! An older build could write a designspace with a style that has no place.
//! For such a designspace, the error explains how to repair it.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use assert_cmd::Command;
use serde_json::Value;

fn config_dir() -> &'static Path {
    static DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    DIR.get_or_init(|| tempfile::tempdir().expect("temp config dir"))
        .path()
}

fn loveletter() -> Command {
    let mut cmd = Command::cargo_bin("loveletter").expect("binary built by cargo test");
    cmd.env("LOVELETTER_CONFIG_DIR", config_dir());
    cmd
}

fn reply(font: &Path, args: &[&str]) -> Value {
    let out = loveletter()
        .arg("--font")
        .arg(font)
        .args(args)
        .output()
        .unwrap();
    serde_json::from_slice(&out.stdout).expect("stdout is one JSON document")
}

fn ok(font: &Path, args: &[&str]) -> Value {
    let v = reply(font, args);
    assert_eq!(v["ok"], true, "{args:?}: {v}");
    v["result"].clone()
}

/// A family of Regular, Bold (on Weight, which Regular names too) and
/// Mono (the only style on a Monospace axis).
fn family() -> (tempfile::TempDir, PathBuf) {
    crate::fixtures::font(
        &["--family", "Demo", "--template", "latin-basic"],
        &[
            &["font", "add-style", "Bold", "--weight", "keep"],
            &[
                "font",
                "add-style",
                "Mono",
                "--location",
                "Monospace=1",
                "--weight",
                "keep",
            ],
        ],
    )
}

fn style_names(ds: &Path) -> Vec<String> {
    ok(ds, &["font", "styles"])["styles"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| s["kind"] == "source")
        .map(|s| s["name"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn removing_a_style_is_one_undo_step_that_puts_source_instance_axis_and_files_back() {
    let (dir, ds) = family();
    let before = std::fs::read_to_string(&ds).unwrap();
    assert!(before.contains("Monospace"), "{before}");
    let folder = dir.path().join("styles/Mono");
    assert!(folder.join("Demo-Mono.ufo").is_dir());

    // A dry run reports what would be removed, and changes nothing.
    let dry = ok(&ds, &["--dry-run", "font", "remove-style", "Mono"]);
    assert_eq!(dry["removed"]["files"], "styles/Mono", "{dry}");
    assert_eq!(std::fs::read_to_string(&ds).unwrap(), before);

    // Even when run from another style, it is still a change to the family.
    let removed = ok(&ds, &["--in-style", "Bold", "font", "remove-style", "mono"]);
    assert_eq!(removed["removed"], "Mono", "{removed}");
    assert_eq!(removed["axes_removed"], serde_json::json!(["Monospace"]));
    let id = removed["id"].as_u64().unwrap();
    assert_eq!(
        removed["undo"],
        format!("loveletter undo --id {id}"),
        "{removed}"
    );
    let kept = PathBuf::from(removed["files_kept_at"].as_str().unwrap());
    assert_eq!(kept, dir.path().join(".loveletter/removed-styles/Mono"));
    assert!(kept.join("Demo-Mono.ufo").is_dir());
    assert!(!folder.exists(), "the style's folder left the family");
    let after = std::fs::read_to_string(&ds).unwrap();
    assert!(
        !after.contains("Mono"),
        "source, instance and axis go: {after}"
    );
    assert_eq!(style_names(&ds), ["Regular", "Bold"]);

    // The first style's history holds the change, newest first.
    let history = ok(&ds, &["history"]);
    let top = history["entries"][0].clone();
    assert_eq!(top["summary"], "remove style Mono", "{history}");

    let undone = ok(&ds, &["undo", "--id", &id.to_string()]);
    assert_eq!(undone["undone"][0]["summary"], "remove style Mono");
    assert_eq!(std::fs::read_to_string(&ds).unwrap(), before);
    assert!(folder.join("Demo-Mono.ufo").is_dir());
    assert!(!kept.exists());
    assert_eq!(style_names(&ds), ["Regular", "Bold", "Mono"]);
    // The style opens again with its own history.
    let info = ok(&ds, &["--in-style", "Mono", "font", "info"]);
    assert_eq!(info["info"]["style_name"], "Mono", "{info}");

    ok(&ds, &["redo", "--id", &id.to_string()]);
    assert_eq!(std::fs::read_to_string(&ds).unwrap(), after);
    assert!(kept.join("Demo-Mono.ufo").is_dir());
    assert_eq!(style_names(&ds), ["Regular", "Bold"]);
}

#[test]
fn an_axis_another_style_still_names_stays_and_the_first_style_cannot_go() {
    let (_dir, ds) = family();
    let removed = ok(&ds, &["font", "remove-style", "Bold"]);
    assert_eq!(removed["axes_removed"], serde_json::json!([]), "{removed}");
    let text = std::fs::read_to_string(&ds).unwrap();
    assert!(text.contains("name=\"Weight\""), "{text}");
    assert!(!text.contains("Bold"), "{text}");

    let v = reply(&ds, &["font", "remove-style", "Regular"]);
    assert_eq!(v["ok"], false, "{v}");
    assert!(
        v["error"]["message"]
            .as_str()
            .unwrap()
            .contains("first style"),
        "{v}"
    );
}

#[test]
fn a_style_added_again_after_a_removal_is_taken_back_first() {
    let (dir, ds) = family();
    let removed = ok(&ds, &["font", "remove-style", "Mono"]);
    let removal = removed["id"].as_u64().unwrap().to_string();
    let added = ok(
        &ds,
        &[
            "font",
            "add-style",
            "Mono",
            "--location",
            "Monospace=2",
            "--weight",
            "keep",
        ],
    );
    let add = added["id"].as_u64().unwrap().to_string();
    // The add is on top, so the removal cannot be undone until the add is
    // taken back.
    let v = reply(&ds, &["undo", "--id", &removal]);
    assert_eq!(v["ok"], false, "{v}");
    assert!(
        v["error"]["message"]
            .as_str()
            .unwrap()
            .contains("add style Mono"),
        "{v}"
    );
    ok(&ds, &["undo", "--id", &add]);
    // The files of the second Mono are kept beside those of the first.
    assert!(
        dir.path()
            .join(".loveletter/removed-styles/Mono-2")
            .is_dir()
    );
    ok(&ds, &["undo", "--id", &removal]);
    let styles = ok(&ds, &["font", "styles"]);
    assert_eq!(styles["styles"][2]["name"], "Mono", "{styles}");
    assert_eq!(
        styles["styles"][2]["location"]["Monospace"], 1.0,
        "the first Mono came back: {styles}"
    );
    assert!(dir.path().join("styles/Mono/Demo-Mono.ufo").is_dir());
}

#[test]
fn adding_a_style_is_one_undo_step_and_always_gives_it_a_place() {
    let dir = tempfile::tempdir().unwrap();
    loveletter()
        .args(["font", "new"])
        .arg(dir.path())
        .args(["--family", "Demo", "--template", "latin-basic"])
        .assert()
        .success();
    let ds = dir.path().join("Demo.designspace");
    let before = std::fs::read_to_string(&ds).unwrap();

    // A name that gives no place: the style sits at the default of every
    // axis and on an axis of its own, so it is never where Regular is.
    let added = ok(&ds, &["font", "add-style", "Mono", "--weight", "keep"]);
    assert_eq!(added["axes_added"], serde_json::json!(["Mono"]), "{added}");
    assert_eq!(
        added["added"]["location"],
        serde_json::json!({"Weight": 400.0, "Mono": 1.0}),
        "{added}"
    );
    let text = std::fs::read_to_string(&ds).unwrap();
    assert!(!text.contains("<location/>"), "{text}");
    let styles = ok(&ds, &["font", "styles"]);
    assert_eq!(
        styles["styles"][1]["location"],
        serde_json::json!({"Weight": 400.0, "Mono": 1.0}),
        "{styles}"
    );
    let id = added["id"].as_u64().unwrap().to_string();
    assert_eq!(added["undo"], format!("loveletter undo --id {id}"));
    let history = ok(&ds, &["history"]);
    let top = history["entries"][0].clone();
    assert_eq!(top["summary"], "add style Mono", "{history}");

    ok(&ds, &["undo", "--id", &id]);
    let undone = std::fs::read_to_string(&ds).unwrap();
    assert!(!undone.contains("Mono"), "{undone}");
    assert_eq!(
        undone.split("</sources>").next(),
        before.split("</sources>").next(),
        "the axes and sources are as they were"
    );
    assert!(!dir.path().join("styles/Mono").exists());
    assert!(dir.path().join(".loveletter/removed-styles/Mono").is_dir());
    assert_eq!(style_names(&ds), ["Regular"]);

    ok(&ds, &["redo", "--id", &id]);
    assert_eq!(std::fs::read_to_string(&ds).unwrap(), text);
    assert!(dir.path().join("styles/Mono/Demo-Mono.ufo").is_dir());

    // A Bold widens Weight; undoing it narrows Weight back.
    let bold = ok(&ds, &["font", "add-style", "Bold", "--weight", "keep"]);
    assert!(
        std::fs::read_to_string(&ds)
            .unwrap()
            .contains("maximum=\"700\"")
    );
    ok(
        &ds,
        &["undo", "--id", &bold["id"].as_u64().unwrap().to_string()],
    );
    assert_eq!(std::fs::read_to_string(&ds).unwrap(), text);
}

#[test]
fn a_designspace_with_a_style_of_no_place_says_how_to_mend_it() {
    let (_dir, ds) = family();
    let text = std::fs::read_to_string(&ds).unwrap();
    // What an older add-style wrote for a style whose name gives no place.
    let start = text
        .find("<source familyname=\"Demo\" stylename=\"Mono\"")
        .unwrap();
    let open = start + text[start..].find("<location>").unwrap();
    let close = open + text[open..].find("</location>").unwrap() + "</location>".len();
    let broken = format!("{}<location/>{}", &text[..open], &text[close..]);
    std::fs::write(&ds, &broken).unwrap();
    let v = reply(&ds, &["font", "styles"]);
    assert_eq!(v["ok"], false, "{v}");
    let message = v["error"]["message"].as_str().unwrap();
    assert!(
        message.contains("Mono") && message.contains("no place"),
        "{v}"
    );
    let hint = v["error"]["hint"].as_str().unwrap();
    assert!(
        hint.contains(r#"<location><dimension name="Weight" xvalue="400"/></location>"#),
        "{v}"
    );
    // The edit that the hint names repairs it.
    let mended = broken.replacen(
        "<location/>",
        r#"<location><dimension name="Weight" xvalue="400"/></location>"#,
        1,
    );
    std::fs::write(&ds, mended).unwrap();
    assert_eq!(style_names(&ds), ["Regular", "Bold", "Mono"]);
}
