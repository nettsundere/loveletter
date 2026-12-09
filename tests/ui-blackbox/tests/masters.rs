//! Blackbox UI test: the Masters sheet sets axes and masters with the same
//! ops the CLI has, the preview draws with a chosen master, and the CLI
//! reports the same family afterwards.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> serde_json::Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

fn new_font(dir: &Path) -> std::path::PathBuf {
    cli_ok(
        None,
        &["font", "new", dir.to_str().unwrap(), "--family", "Demo"],
    );
    dir.join("Demo.designspace")
}

#[test]
fn the_masters_sheet_builds_the_family_the_cli_reports() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    let axis = ids::axis_line("Weight", "wght", 400.0, 400.0, 700.0);
    let bold = ids::master_line("Bold", &[("Weight".into(), 700.0)], 130.0);
    let axes_only = ids::masters_value(std::slice::from_ref(&axis), &[]);
    let with_bold = ids::masters_value(std::slice::from_ref(&axis), std::slice::from_ref(&bold));

    // The CLI builds a twin font the same way. The twin shows what the preview
    // must draw once the person chooses the Bold master.
    let twin = tempfile::tempdir().unwrap();
    let twin_ds = new_font(twin.path());
    cli_ok(
        Some(&twin_ds),
        &[
            "font",
            "set-axes",
            "--axes",
            r#"[{"name":"Weight","tag":"wght","minimum":400,"default":400,"maximum":700}]"#,
        ],
    );
    let mut style = cli_ok(Some(&twin_ds), &["font", "info"])["style"].clone();
    style["pen"]["width"] = serde_json::json!(130.0);
    cli_ok(
        Some(&twin_ds),
        &[
            "font",
            "set-master",
            "--name",
            "Bold",
            "--location",
            r#"{"Weight":700}"#,
            "--style",
            &style.to_string(),
        ],
    );
    let bold_sha = cli_ok(
        Some(&twin_ds),
        &["layout", ids::PREVIEW_DEFAULT_TEXT, "--master", "Bold"],
    )["layout_sha"]
        .as_str()
        .unwrap()
        .to_owned();
    let default_sha = cli_ok(Some(&twin_ds), &["layout", ids::PREVIEW_DEFAULT_TEXT])["layout_sha"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_ne!(bold_sha, default_sha);

    let scenario = Scenario {
        name: "masters",
        font: Some(ds.clone()),
        steps: vec![
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(ids::MENU_MASTERS),
            Step::ExpectPresent(ids::MASTERS_SHEET),
            Step::ExpectValue(ids::MASTERS_LIST, ids::masters_value(&[], &[])),
            Step::Set(ids::MASTERS_AXES, axis.clone()),
            Step::Press(ids::MASTERS_SET_AXES),
            Step::ExpectValue(ids::MASTERS_LIST, axes_only),
            Step::Set(ids::MASTER_NAME, "Bold".into()),
            Step::Set(ids::MASTER_LOCATION, "Weight 700".into()),
            Step::Set(ids::MASTER_PEN_WIDTH, "130".into()),
            Step::Press(ids::MASTER_SET),
            Step::ExpectValue(ids::MASTERS_LIST, with_bold.clone()),
            // The sheet refuses a location off the axis with a plain-language error.
            Step::Set(ids::MASTER_NAME, "Wide".into()),
            Step::Set(ids::MASTER_LOCATION, "Width 200".into()),
            Step::Press(ids::MASTER_SET),
            Step::ExpectValueContains(ids::MASTERS_ERROR, "Could not set the master".into()),
            Step::ExpectValue(ids::MASTERS_LIST, with_bold),
            Step::Press(ids::MASTERS_CLOSE),
            // The preview draws the line with the master a person picks.
            Step::ExpectValue(ids::PREVIEW_MASTER, ids::PREVIEW_DEFAULT_MASTER.into()),
            Step::ExpectValue(ids::PREVIEW_VIEW, ids::preview_value(&default_sha)),
            Step::Set(ids::PREVIEW_MASTER, "Bold".into()),
            Step::ExpectValue(
                ids::PREVIEW_VIEW,
                ids::preview_value(leak(bold_sha.clone())),
            ),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // The CLI sees the same family.
    let masters = cli_ok(Some(&ds), &["font", "masters"]);
    assert_eq!(masters["axes"][0]["tag"], "wght");
    assert_eq!(masters["masters"].as_array().unwrap().len(), 1);
    assert_eq!(masters["masters"][0]["name"], "Bold");
    assert_eq!(masters["masters"][0]["style"]["pen"]["width"], 130.0);
    assert_eq!(
        cli_ok(
            Some(&ds),
            &["layout", ids::PREVIEW_DEFAULT_TEXT, "--master", "Bold"]
        )["layout_sha"],
        bold_sha
    );
    assert_eq!(
        cli_ok(Some(&ds), &["history", "--limit", "1"])["entries"][0]["summary"],
        "set master Bold"
    );
}

/// Blackbox UI scenario: Remove Master in the Masters sheet takes out the
/// master named in the sheet's field, as `font remove-master` does.
#[test]
fn removing_a_master_from_the_sheet_is_font_remove_master() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    cli_ok(
        Some(&ds),
        &[
            "font",
            "set-axes",
            "--axes",
            r#"[{"name":"Weight","tag":"wght","minimum":400,"default":400,"maximum":700}]"#,
        ],
    );
    let mut style = cli_ok(Some(&ds), &["font", "info"])["style"].clone();
    style["pen"]["width"] = serde_json::json!(130.0);
    cli_ok(
        Some(&ds),
        &[
            "font",
            "set-master",
            "--name",
            "Bold",
            "--location",
            r#"{"Weight":700}"#,
            "--style",
            &style.to_string(),
        ],
    );
    let axis = ids::axis_line("Weight", "wght", 400.0, 400.0, 700.0);
    let bold = ids::master_line("Bold", &[("Weight".into(), 700.0)], 130.0);
    let axes_only = ids::masters_value(std::slice::from_ref(&axis), &[]);
    let with_bold = ids::masters_value(std::slice::from_ref(&axis), std::slice::from_ref(&bold));

    let scenario = Scenario {
        name: "master_remove",
        font: Some(ds.clone()),
        steps: vec![
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(ids::MENU_MASTERS),
            Step::ExpectPresent(ids::MASTERS_SHEET),
            Step::ExpectValue(ids::MASTERS_LIST, with_bold),
            Step::Set(ids::MASTER_NAME, "Bold".into()),
            Step::Press(ids::MASTER_REMOVE),
            Step::ExpectValue(ids::MASTERS_LIST, axes_only),
            Step::Press(ids::MASTERS_CLOSE),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    let masters = cli_ok(Some(&ds), &["font", "masters"]);
    assert_eq!(masters["masters"].as_array().unwrap().len(), 0, "{masters}");
    assert_eq!(masters["axes"][0]["tag"], "wght");
    assert_eq!(
        cli_ok(Some(&ds), &["history", "--limit", "1"])["entries"][0]["summary"],
        "remove master Bold"
    );
}
