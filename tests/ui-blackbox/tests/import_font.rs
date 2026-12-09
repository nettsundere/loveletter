//! Blackbox UI test: File > Import Font… reads a shipped font file into a new
//! font, as `font import-ttf` does. The sheet refuses an import when something
//! is missing, and the app opens the font that it wrote.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::Value;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

fn new_font(dir: &Path, family: &str) -> PathBuf {
    cli_ok(
        None,
        &[
            "font",
            "new",
            dir.to_str().unwrap(),
            "--family",
            family,
            "--template",
            "latin-basic",
        ],
    );
    dir.join(format!("{family}.designspace"))
}

/// Open a menu item. On Linux the item is in the popover of the primary menu.
fn open(item: &'static str) -> [Step; 2] {
    [
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(item),
    ]
}

#[test]
fn a_font_imported_from_a_file_is_what_the_cli_imports() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "Demo");
    cli_ok(Some(&ds), &["glyph", "derive", "--all"]);
    cli_ok(Some(&ds), &["kern", "set", "T", "o", "-50"]);
    let ttf = dir.path().join("Demo.ttf");
    cli_ok(
        Some(&ds),
        &["font", "build", "--out", ttf.to_str().unwrap()],
    );

    // The CLI imports the same file, and its reply gives what the sheet must
    // report.
    let by_cli = tempfile::tempdir().unwrap();
    let expected = cli_ok(
        None,
        &[
            "font",
            "import-ttf",
            ttf.to_str().unwrap(),
            "--out",
            by_cli.path().to_str().unwrap(),
        ],
    );
    let glyphs = expected["glyphs"].as_u64().unwrap() as usize;
    let pairs = expected["pairs"].as_u64().unwrap() as usize;

    let out = tempfile::tempdir().unwrap();
    let mut steps = Vec::new();
    steps.extend(open(ids::MENU_IMPORT_FONT));
    steps.push(Step::ExpectPresent(ids::IMPORT_CHOOSE));
    steps.push(Step::Press(ids::IMPORT_CANCEL));
    steps.extend(open(ids::MENU_IMPORT_FONT));
    steps.push(Step::Press(ids::IMPORT_APPLY));
    steps.push(Step::ExpectValue(
        ids::IMPORT_ERROR,
        "Choose the font file to import.".into(),
    ));
    steps.push(Step::Set(ids::IMPORT_PATH, ttf.display().to_string()));
    steps.push(Step::Press(ids::IMPORT_APPLY));
    steps.push(Step::ExpectValue(
        ids::IMPORT_ERROR,
        "Choose where the new font goes.".into(),
    ));
    steps.push(Step::Set(ids::IMPORT_OUT, out.path().display().to_string()));
    // The import runs off the main thread. Once the new font is open, the
    // last-change line reports what was imported.
    steps.push(Step::Press(ids::IMPORT_APPLY));
    steps.push(Step::ExpectValue(
        ids::LAST_CHANGE_LABEL,
        ids::imported_line(glyphs, pairs),
    ));
    let scenario = Scenario {
        name: "import_font",
        font: Some(ds),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // The sheet wrote the same files that the CLI writes.
    let imported = out.path().join("Demo.designspace");
    assert!(imported.exists(), "the imported font is on disk");
    assert_eq!(
        cli_ok(Some(&imported), &["kern", "get", "T", "o"])["value"],
        expected_kern(&by_cli.path().join("Demo.designspace"))
    );
}

fn expected_kern(ds: &Path) -> Value {
    cli_ok(Some(ds), &["kern", "get", "T", "o"])["value"].clone()
}
