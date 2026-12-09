//! CLI blackbox tests: `font build` names an older copy of the same family
//! and style that is installed on the system. Apps and browsers would show
//! that copy in place of the new build. The reply says what to do about it
//! (`installed_older` and `next_step`). The CLI reads the installed fonts
//! from `LOVELETTER_INSTALLED_FONTS`, which names folders that replace the
//! system's, so the test never reads this machine's own fonts. These tests sit
//! below the UI layer because they check the reply's fields; the Export
//! scenario shows the same warning on the sheet.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use assert_cmd::Command;
use serde_json::Value;

const INSTALLED: &str = "LOVELETTER_INSTALLED_FONTS";

fn loveletter() -> Command {
    static DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    let config = DIR.get_or_init(|| tempfile::tempdir().expect("temp config dir"));
    let mut cmd = Command::cargo_bin("loveletter").expect("binary built by cargo test");
    cmd.env("LOVELETTER_CONFIG_DIR", config.path());
    cmd
}

/// `args` on `font`, with the installed fonts read from `installed`.
fn ok(font: &Path, installed: &Path, args: &[&str]) -> Value {
    let out = loveletter()
        .env(INSTALLED, installed)
        .arg("--font")
        .arg(font)
        .args(args)
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
    assert!(out.status.success() && v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

fn new_font(dir: &Path) -> PathBuf {
    loveletter()
        .args(["font", "new"])
        .arg(dir)
        .args(["--family", "Shadowed"])
        .assert()
        .success();
    dir.join("Shadowed.designspace")
}

#[test]
fn a_build_names_an_older_installed_copy_of_itself() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(&dir.path().join("font"));
    let fonts = dir.path().join("installed");
    std::fs::create_dir_all(&fonts).unwrap();
    let nothing = dir.path().join("none");
    std::fs::create_dir_all(&nothing).unwrap();

    // The copy that was installed weeks ago: this font at version 1.000.
    ok(&ds, &nothing, &["font", "set-info", "--version", "1.000"]);
    let old = fonts.join("Shadowed-Regular.ttf");
    let first = ok(
        &ds,
        &nothing,
        &["font", "build", "--out", old.to_str().unwrap()],
    );
    assert_eq!(first["installed_older"], serde_json::json!([]), "{first}");
    assert!(first.get("next_step").is_none(), "{first}");

    // The font has changed since. When it is built again, apps would still show
    // the old copy.
    ok(&ds, &nothing, &["font", "set-info", "--version", "1.100"]);
    let out = dir.path().join("out").join("Shadowed.ttf");
    let built = ok(
        &ds,
        &fonts,
        &["font", "build", "--out", out.to_str().unwrap()],
    );
    let copies = built["installed_older"].as_array().unwrap();
    assert_eq!(copies.len(), 1, "{built}");
    let copy = &copies[0];
    assert_eq!(copy["path"], old.display().to_string(), "{copy}");
    assert_eq!(copy["family"], "Shadowed", "{copy}");
    assert_eq!(copy["style"], "Regular", "{copy}");
    assert_eq!(copy["version"], "1.000", "{copy}");
    assert!(
        copy["built"].as_str().is_some_and(|d| d.len() == 10),
        "the day it was built: {copy}"
    );
    let step = built["next_step"].as_str().unwrap();
    assert!(step.contains(&old.display().to_string()), "{step}");
    assert!(step.contains("older Shadowed Regular"), "{step}");

    // Once this very build is installed over the old copy, nothing shadows it.
    std::fs::copy(&out, &old).unwrap();
    let again = ok(
        &ds,
        &fonts,
        &["font", "build", "--out", out.to_str().unwrap()],
    );
    assert_eq!(again["installed_older"], serde_json::json!([]), "{again}");

    // Another family that is installed beside it is not a copy of this one.
    let other_dir = dir.path().join("other");
    let other = {
        loveletter()
            .args(["font", "new"])
            .arg(&other_dir)
            .args(["--family", "Elsewhere"])
            .assert()
            .success();
        other_dir.join("Elsewhere.designspace")
    };
    ok(
        &other,
        &nothing,
        &[
            "font",
            "build",
            "--out",
            fonts.join("Elsewhere.ttf").to_str().unwrap(),
        ],
    );
    ok(&ds, &nothing, &["font", "set-info", "--version", "1.200"]);
    let later = ok(
        &ds,
        &fonts,
        &["font", "build", "--out", out.to_str().unwrap()],
    );
    let named: Vec<&str> = later["installed_older"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["family"].as_str().unwrap())
        .collect();
    assert_eq!(named, ["Shadowed"], "{later}");
}
