//! Blackbox UI test: Font › Names and Licence… names the family and style
//! the way `font set-info` does, refuses an empty family, and is one undo
//! step. It also sets the version, the licence and the makers' links, and
//! refuses a link that is not a web address.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::{Value, json};

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

fn new_font(dir: &Path) -> PathBuf {
    cli_ok(
        None,
        &[
            "font",
            "new",
            dir.to_str().unwrap(),
            "--family",
            "Demo",
            "--template",
            "latin-basic",
        ],
    );
    dir.join("Demo.designspace")
}

/// Open a menu item: on Linux it sits in the primary menu's popover.
fn open(item: &'static str) -> [Step; 2] {
    [
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(item),
    ]
}

#[test]
fn the_rename_sheet_names_the_family_the_cli_reports() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    let mut steps = Vec::new();
    steps.extend(open(ids::MENU_RENAME));
    steps.push(Step::ExpectValue(ids::RENAME_FAMILY, "Demo".into()));
    steps.push(Step::Press(ids::RENAME_CANCEL));
    steps.extend(open(ids::MENU_RENAME));
    steps.push(Step::Set(ids::RENAME_FAMILY, String::new()));
    steps.push(Step::Press(ids::RENAME_APPLY));
    steps.push(Step::ExpectValue(
        ids::RENAME_ERROR,
        "A font needs a family name.".into(),
    ));
    steps.push(Step::Set(ids::RENAME_FAMILY, "Civil".into()));
    steps.push(Step::Set(ids::RENAME_STYLE, "Bold".into()));
    steps.push(Step::Press(ids::RENAME_APPLY));
    steps.push(
        // Reopened, the sheet shows what it set.
        Step::Cli(&["font", "info"]),
    );
    steps.extend(open(ids::MENU_RENAME));
    steps.push(Step::ExpectValue(ids::RENAME_FAMILY, "Civil".into()));
    steps.push(Step::ExpectValue(ids::RENAME_STYLE, "Bold".into()));
    steps.push(Step::Press(ids::RENAME_CANCEL));
    let scenario = Scenario {
        name: "rename",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    let info = cli_ok(Some(&ds), &["font", "info"])["info"].clone();
    assert_eq!(info["family"], json!("Civil"));
    assert_eq!(info["style_name"], json!("Bold"));
    loveletter_ui_blackbox::cli_undo_latest(&ds).unwrap();
    let info = cli_ok(Some(&ds), &["font", "info"])["info"].clone();
    assert_eq!(info["family"], json!("Demo"));
    assert_eq!(info["style_name"], json!("Regular"));
}

/// The sheet sets what `font set-info` sets about the makers and the
/// licence: each field shows what the CLI reports, a link that no browser
/// would open is refused in the sheet, and Apply is one undo step.
#[test]
fn the_sheet_sets_the_licence_and_the_makers_links_the_cli_reports() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    // What the sheet sets: the field, what is typed, the key in `font
    // info`, and what the font then says.
    let set: [(&str, &str, &str, &str); 8] = [
        (ids::RENAME_VERSION, "1.1", "version", "1.100"),
        (
            ids::RENAME_COPYRIGHT,
            "Copyright (c) 2026, A. Designer",
            "copyright",
            "Copyright (c) 2026, A. Designer",
        ),
        (
            ids::RENAME_LICENSE,
            "SIL Open Font License 1.1",
            "license",
            "SIL Open Font License 1.1",
        ),
        (
            ids::RENAME_LICENSE_URL,
            "https://openfontlicense.org",
            "license_url",
            "https://openfontlicense.org",
        ),
        (
            ids::RENAME_DESIGNER,
            "A. Designer",
            "designer",
            "A. Designer",
        ),
        (
            ids::RENAME_DESIGNER_URL,
            "https://designer.example/about",
            "designer_url",
            "https://designer.example/about",
        ),
        (
            ids::RENAME_MANUFACTURER,
            "Example Type",
            "manufacturer",
            "Example Type",
        ),
        (
            ids::RENAME_MANUFACTURER_URL,
            "http://type.example",
            "manufacturer_url",
            "http://type.example",
        ),
    ];
    let mut steps = Vec::new();
    steps.extend(open(ids::MENU_RENAME));
    // A fresh font states none of it.
    for (field, ..) in set {
        steps.push(Step::ExpectValue(field, String::new()));
    }
    // A link without its https:// is refused, with the next step, and the
    // sheet stays up for the correction.
    steps.push(Step::Set(
        ids::RENAME_DESIGNER_URL,
        "designer.example".into(),
    ));
    steps.push(Step::Press(ids::RENAME_APPLY));
    steps.push(Step::ExpectValue(
        ids::RENAME_ERROR,
        "Could not change the names and licence: `designer.example` is not a web address. Write the whole address, starting with https:// or http://, as in https://example.com/fonts."
            .into(),
    ));
    steps.push(Step::ExpectCli(
        &["font", "info"],
        "/info/designer_url",
        Value::Null,
    ));
    for (field, typed, ..) in set {
        steps.push(Step::Set(field, typed.into()));
    }
    steps.push(Step::Press(ids::RENAME_APPLY));
    for (_, _, key, said) in set {
        let pointer: &'static str = Box::leak(format!("/info/{key}").into_boxed_str());
        steps.push(Step::ExpectCli(&["font", "info"], pointer, json!(said)));
    }
    // Reopened, the sheet shows what the font now says.
    steps.extend(open(ids::MENU_RENAME));
    for (field, _, _, said) in set {
        steps.push(Step::ExpectValue(field, said.into()));
    }
    steps.push(Step::ExpectValue(ids::RENAME_FAMILY, "Demo".into()));
    steps.push(Step::Press(ids::RENAME_CANCEL));
    let scenario = Scenario {
        name: "rename_links",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    let info = cli_ok(Some(&ds), &["font", "info"])["info"].clone();
    for (_, _, key, said) in set {
        assert_eq!(info[key], json!(said), "{key}: {info}");
    }
    assert_eq!(info["family"], json!("Demo"));
    // The sheet made one change, so one undo takes all of it back.
    loveletter_ui_blackbox::cli_undo_latest(&ds).unwrap();
    let info = cli_ok(Some(&ds), &["font", "info"])["info"].clone();
    for (_, _, key, _) in set {
        assert_eq!(info[key], Value::Null, "{key}: {info}");
    }
}

/// "Rename the style's files too" is `font set-info --files`: in a family
/// the new style name reaches the designspace and the files as well.
#[test]
fn the_rename_sheet_renames_a_styles_files_when_asked() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    let mut steps = Vec::new();
    steps.extend(open(ids::MENU_RENAME));
    steps.push(Step::Set(ids::RENAME_STYLE, "Book".into()));
    steps.push(Step::Press(ids::RENAME_FILES));
    steps.push(Step::Press(ids::RENAME_APPLY));
    steps.push(Step::ExpectCli(
        &["font", "styles"],
        "/styles/0/name",
        json!("Book"),
    ));
    let scenario = Scenario {
        name: "rename_files",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    assert!(dir.path().join("Demo-Book.ufo").exists());
    assert!(!dir.path().join("Demo-Regular.ufo").exists());
    let info = cli_ok(Some(&ds), &["font", "info"])["info"].clone();
    assert_eq!(info["family"], json!("Demo"));
    assert_eq!(info["style_name"], json!("Book"));
    // Undo does not cover the files, so the test renames the style back instead.
    cli_ok(Some(&ds), &["font", "rename-style", "Book", "Regular"]);
    assert!(dir.path().join("Demo-Regular.ufo").exists());
}
