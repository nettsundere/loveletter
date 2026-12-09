//! Blackbox UI test: Font > Compose Han… does what `font compose --han`
//! does. The test checks these steps:
//! Cancel before Compose leaves the font as it was.
//! Every missing character of a block is composed, parts first. A part that
//! the font lacks is drawn from one that looks like it (戶 from 户).
//! A frequency list of the person's own is saved with the font (`font coverage
//! --save-frequency`), and the most frequent characters on it that the font
//! lacks are composed.
//! A count that cannot be read greys Compose, and the sheet says why.
//! The work runs off the main thread under the sheet. Glyph for glyph, the
//! font that the app leaves is the one that the CLI makes on a twin by the
//! same steps.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::{Value, json};

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

fn han_font(dir: &Path) -> PathBuf {
    loveletter_ui_blackbox::made_font(dir, "Han", "cjk-basic", &[])
        .unwrap_or_else(|e| panic!("{e:#}"))
}

fn args(list: &[&str]) -> &'static [&'static str] {
    let owned: Vec<&'static str> = list
        .iter()
        .map(|s| &*Box::leak(s.to_string().into_boxed_str()))
        .collect();
    Box::leak(owned.into_boxed_slice())
}

/// Open the sheet: on Linux the menu item sits in the primary menu.
fn open() -> [Step; 2] {
    [
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(ids::MENU_COMPOSE_HAN),
    ]
}

const BLOCK: &str = "U+6797..U+67A6";

/// What the CLI's twin and the app's font must agree on, glyph by glyph:
/// each one's structure and parts.
fn drawing(font: &Path, glyph: &str) -> Value {
    let g = cli_ok(Some(font), &["glyph", "show", glyph])["glyph"].clone();
    json!({ "structure": g["structure"], "components": g["components"] })
}

#[test]
fn the_sheet_composes_han_as_the_cli_would() {
    let dir = tempfile::tempdir().unwrap();
    let ds = han_font(&dir.path().join("app"));
    let list = dir.path().join("freq.txt");
    // The template draws 林 but lacks 森 (⿱木林), so 森 is the first to compose.
    std::fs::write(&list, "林\n森\n").unwrap();
    let list_path = list.to_str().unwrap().to_owned();

    // The twin: the same steps through the CLI.
    let twin = han_font(&dir.path().join("twin"));
    let block = cli_ok(
        Some(&twin),
        &["font", "compose", "--han", "--missing", "--block", BLOCK],
    );
    let composed = block["composed"].as_u64().unwrap();
    assert!(composed > 0, "{block}");
    // 户, the same character, stands in for 戶. Since the template draws 爫,
    // that position form stands in for 爪 too. Each stand-in serves one
    // character.
    let stand_ins: Vec<&str> = block["stand_ins"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|s| s["char"].as_str())
        .collect();
    assert!(stand_ins.contains(&"戶"), "{block}");
    cli_ok(
        Some(&twin),
        &["font", "coverage", "--save-frequency", &list_path],
    );
    cli_ok(Some(&twin), &["font", "compose", "--han", "1"]);
    let sen = drawing(&twin, "uni68EE");
    let lu = drawing(&twin, "uni67A6");

    let scenario = Scenario {
        name: "compose_han_sheet",
        font: Some(ds.clone()),
        steps: [
            // The sheet shows the list that the font is measured against.
            // Nothing is saved, so Use Built-in is grey. Cancel closes the
            // sheet and writes nothing.
            open().to_vec(),
            vec![
                Step::ExpectValue(
                    ids::COMPOSE_HAN_FREQUENCY,
                    ids::compose_han_frequency_line(None),
                ),
                Step::ExpectEnabled(ids::COMPOSE_HAN_FREQUENCY_CLEAR, false),
                Step::Press(ids::COMPOSE_HAN_CANCEL),
                Step::ExpectGone(ids::COMPOSE_HAN_SHEET),
            ],
            // Every missing character of the block, as `--missing --block`.
            open().to_vec(),
            vec![
                Step::Set(ids::COMPOSE_HAN_WHAT, ids::compose_han_what_missing()),
                Step::Set(ids::COMPOSE_HAN_BLOCK, BLOCK.into()),
                Step::ExpectEnabled(ids::COMPOSE_HAN_APPLY, true),
                Step::Press(ids::COMPOSE_HAN_APPLY),
                Step::AwaitWork(ids::COMPOSE_HAN_PROGRESS),
                Step::ExpectValueContains(
                    ids::LAST_CHANGE_LABEL,
                    format!("Composed {composed} Han characters"),
                ),
                Step::ExpectCli(
                    args(&["glyph", "show", "uni67A6"]),
                    "/glyph/structure",
                    lu["structure"].clone(),
                ),
            ],
            // A list of one's own, saved with the font, then the most frequent
            // characters on it that the font lacks. A count of 0 greys Compose.
            open().to_vec(),
            vec![
                Step::Set(ids::COMPOSE_HAN_FREQUENCY_FILE, list_path.clone()),
                Step::Press(ids::COMPOSE_HAN_FREQUENCY_SAVE),
                Step::ExpectValueContains(ids::COMPOSE_HAN_FREQUENCY, "freq.txt".into()),
                Step::ExpectEnabled(ids::COMPOSE_HAN_FREQUENCY_CLEAR, true),
                Step::ExpectCli(
                    args(&["font", "coverage"]),
                    "/frequency/list",
                    json!("freq.txt"),
                ),
                Step::Set(ids::COMPOSE_HAN_WHAT, ids::compose_han_what_frequent()),
                Step::Set(ids::COMPOSE_HAN_COUNT, "0".into()),
                Step::ExpectEnabled(ids::COMPOSE_HAN_APPLY, false),
                Step::ExpectValue(
                    ids::COMPOSE_HAN_PROGRESS,
                    ids::compose_han_invalid_count_line(),
                ),
                Step::Set(ids::COMPOSE_HAN_COUNT, "1".into()),
                Step::ExpectEnabled(ids::COMPOSE_HAN_APPLY, true),
                Step::Press(ids::COMPOSE_HAN_APPLY),
                Step::AwaitWork(ids::COMPOSE_HAN_PROGRESS),
                Step::ExpectValueContains(
                    ids::LAST_CHANGE_LABEL,
                    "Composed 1 Han characters".into(),
                ),
                Step::ExpectCli(
                    args(&["glyph", "show", "uni68EE"]),
                    "/glyph/structure",
                    sen["structure"].clone(),
                ),
            ],
        ]
        .concat(),
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // The app's font matches the twin's: the characters, the part drawn from
    // a look-alike, the saved list, and three changes (Cancel wrote none).
    for glyph in ["uni67A6", "uni6236", "uni68EE"] {
        assert_eq!(drawing(&ds, glyph), drawing(&twin, glyph), "{glyph}");
    }
    assert_eq!(drawing(&ds, "uni68EE"), sen);
    let listed =
        |font: &Path| cli_ok(Some(font), &["font", "coverage"])["frequency"]["list"].clone();
    assert_eq!(listed(&ds), listed(&twin));
    let changes = |font: &Path| {
        cli_ok(Some(font), &["history"])["entries"]
            .as_array()
            .unwrap()
            .len()
    };
    assert_eq!(changes(&ds), changes(&twin));
}
