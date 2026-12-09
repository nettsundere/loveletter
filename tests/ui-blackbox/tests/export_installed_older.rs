//! Blackbox UI test: Export names an older copy of the same family and style
//! that is installed on the system, as `font build` names it under
//! `installed_older`. Apps and browsers show that copy in place of the
//! exported font. The sheet stays up with the warning on its result line,
//! so the person reads it where they are looking. The test reads the
//! installed fonts from the folder that the scenario names
//! (`LOVELETTER_INSTALLED_FONTS`), never from this machine's own.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;

const INSTALLED: &str = "LOVELETTER_INSTALLED_FONTS";

/// The CLI's `result` for `args` on `font`, with the installed fonts read
/// from `installed`.
fn cli(font: &Path, installed: &Path, args: &[&str]) -> serde_json::Value {
    let out = std::process::Command::new(loveletter_ui_blackbox::cli_binary().unwrap())
        .env(INSTALLED, installed)
        .arg("--font")
        .arg(font)
        .args(args)
        .output()
        .unwrap();
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(out.status.success() && v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

#[test]
fn export_names_an_older_installed_copy() {
    let dir = tempfile::tempdir().unwrap();
    let ds = loveletter_ui_blackbox::made_font(dir.path(), "Demo", "latin-basic", &[])
        .unwrap_or_else(|e| panic!("{e:#}"));
    let installed = dir.path().join("installed");
    let none = dir.path().join("none");
    std::fs::create_dir_all(&installed).unwrap();
    std::fs::create_dir_all(&none).unwrap();
    // The copy installed before the font moved on.
    cli(&ds, &none, &["font", "set-info", "--version", "1.000"]);
    let old = installed.join("Demo-Regular.ttf");
    cli(
        &ds,
        &none,
        &["font", "build", "--out", old.to_str().unwrap()],
    );
    cli(&ds, &none, &["font", "set-info", "--version", "1.100"]);
    // What `font build` reports now, with that copy installed.
    let cli_out = dir.path().join("cli").join("Demo.ttf");
    let built = cli(
        &ds,
        &installed,
        &["font", "build", "--out", cli_out.to_str().unwrap()],
    );
    let copies = built["installed_older"].as_array().unwrap();
    assert_eq!(copies.len(), 1, "{built}");
    let copy = &copies[0];
    let size = &built["size"];
    let said = format!(
        "{} {}",
        ids::export_size_line(
            "Demo.ttf",
            size["bytes"].as_u64().unwrap(),
            size["budget"].as_u64().unwrap(),
            None,
        ),
        ids::export_installed_older_line(
            copy["family"].as_str().unwrap(),
            copy["style"].as_str().unwrap(),
            copy["path"].as_str().unwrap(),
            copy["version"].as_str().unwrap(),
            copy["built"].as_str(),
            0,
        )
    );
    let glyphs = u16::try_from(built["glyph_count"].as_u64().unwrap()).unwrap();
    let out = dir.path().join("exported").join("Demo.ttf");

    let scenario = Scenario {
        name: "export_installed_older",
        font: Some(ds.clone()),
        steps: vec![
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(ids::MENU_EXPORT),
            Step::Set(ids::EXPORT_PATH, out.display().to_string()),
            Step::Press(ids::EXPORT_RUN),
            // Within the budget, yet the sheet stays up: its result line
            // names the installed copy and says what to do.
            Step::AwaitValue(ids::EXPORT_SIZE, said),
            Step::ExpectValue(ids::LAST_CHANGE_LABEL, ids::export_line(glyphs, "Demo.ttf")),
            Step::Press(ids::EXPORT_CANCEL),
        ],
        env: vec![(INSTALLED, installed.display().to_string())],
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));
    assert!(out.exists(), "the font was exported all the same");
}
