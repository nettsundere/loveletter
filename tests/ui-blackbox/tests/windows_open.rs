//! Blackbox UI test: File › Open… in the Windows app. The item shows the
//! file picker of Windows. Cancel leaves the open font as it is. A chosen
//! designspace takes the place of the open font, and so does a UFO, which
//! the person chooses by one of its files. After each, the window shows
//! what the CLI reports for the font that was chosen.
//!
//! The picker starts in the folder that holds the open font. The scenario
//! keeps two fonts in one folder, so it names each file without its folder,
//! and a picker that started elsewhere would not find the file.
//!
//! The picker is a window of Windows' own, in the app's process, so the
//! scenario drives it as a person does with the keyboard: it types the
//! name into the File name box and presses Return, and Escape cancels.
//! Windows gives the picker's Open and Cancel buttons the identifiers `1`
//! and `2`, and it gives the same identifiers to the second and the third
//! file of the list. So a press by identifier reaches a file as soon as the
//! folder holds three, and the scenario presses no button. `open_font` is
//! the same scenario for the dialogs of the other two apps.
#![cfg(all(feature = "ui", target_os = "windows"))]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::Value;

/// The File name box of the Windows file picker. Windows gives the box
/// this identifier, the same in every language.
const PICKER_FILE_NAME: &str = "1148";

/// Choose the file `name` of the folder that the picker shows, as a person
/// does who types it and presses Return.
fn choose(name: &str) -> Vec<Step> {
    vec![
        Step::Press(ids::MENU_OPEN),
        Step::Focus(PICKER_FILE_NAME),
        Step::Set(PICKER_FILE_NAME, name.to_owned()),
        Step::Key("return"),
        Step::ExpectGone(PICKER_FILE_NAME),
    ]
}

/// This scenario reads the recent list, so it gets a config dir of its own.
fn config_dir() -> &'static Path {
    static DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    DIR.get_or_init(|| tempfile::tempdir().unwrap()).path()
}

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok_with_config(config_dir(), font, args)
        .unwrap_or_else(|e| panic!("{e:#}"))
}

/// The status line that the window shows for `font`, from `font info`.
fn status_line(font: &Path) -> String {
    let counts = cli_ok(Some(font), &["font", "info"])["counts"].clone();
    let n = |key: &str| counts[key].as_u64().unwrap() as usize;
    ids::status_line(n("total"), n("placeholder"), n("derived"), n("designed"))
}

/// The preview's value for `font`, from `layout`.
fn preview_value(font: &Path) -> String {
    let reply = cli_ok(Some(font), &["layout", ids::PREVIEW_DEFAULT_TEXT]);
    ids::preview_value(reply["layout_sha"].as_str().unwrap())
}

fn new_font(dir: &Path, family: &str) -> std::path::PathBuf {
    cli_ok(
        None,
        &["font", "new", dir.to_str().unwrap(), "--family", family],
    );
    dir.join(format!("{family}.designspace"))
}

#[test]
fn open_shows_the_picker_and_the_chosen_font_replaces_the_open_one() {
    // One folder of fonts, as a person keeps them. The picker starts in the
    // folder of the open font, so it shows both fonts at once.
    let fonts = tempfile::Builder::new().prefix("fonts-").tempdir().unwrap();

    // The font that the window opens with: one style, so its style switcher
    // is grey.
    let first = new_font(fonts.path(), "Demo");

    // The font to open: two styles, one glyph derived, and a target that
    // tolerates no remark. So its status line, its style switcher and its
    // score all differ from the first font's.
    let other = new_font(fonts.path(), "Other");
    cli_ok(Some(&other), &["font", "add-style", "Bold"]);
    cli_ok(Some(&other), &["glyph", "derive", "A", "--only"]);
    cli_ok(Some(&other), &["font", "set-target", "--review", "none"]);
    let bold_ufo = fonts
        .path()
        .join("styles")
        .join("Bold")
        .join("Other-Bold.ufo");
    // The UFO to open: the Regular style of that font, which lies beside
    // the designspace.
    let regular_ufo = fonts.path().join("Other-Regular.ufo");
    assert!(regular_ufo.is_dir(), "{} is missing", regular_ufo.display());

    let first_status = status_line(&first);
    let other_status = status_line(&other);
    let bold_status = status_line(&bold_ufo);
    let regular_status = status_line(&regular_ufo);
    assert_ne!(first_status, other_status);
    assert_ne!(other_status, bold_status);
    assert_ne!(bold_status, regular_status);
    let first_score = cli_ok(Some(&first), &["font", "score"])["line"]
        .as_str()
        .unwrap()
        .to_owned();
    let other_score = cli_ok(Some(&other), &["font", "score"])["line"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_ne!(first_score, other_score);

    let steps = [
        vec![
            Step::ExpectValue(ids::STATUS_LABEL, first_status.clone()),
            Step::ExpectEnabled(ids::STYLE_POPUP, false),
            Step::AwaitValue(ids::SCORE_LABEL, first_score),
            // An agent changes the font, so that the window has a last
            // change to show.
            Step::Cli(&["glyph", "derive", "B"]),
            Step::ExpectValueContains(ids::LAST_CHANGE_LABEL, "derive glyph B".into()),
            // Undo and Redo in the app leave a line that is true as well, in
            // the words of `history`: the change taken back reads `undo …`
            // under the actor who made it, and the change made again reads
            // as it did.
            Step::Press(ids::MENU_UNDO),
            Step::ExpectValue(
                ids::LAST_CHANGE_LABEL,
                ids::last_change_line("cli", "undo derive glyph B"),
            ),
            Step::ExpectLastChangeFromHistory,
            Step::Press(ids::MENU_REDO),
            Step::ExpectValue(
                ids::LAST_CHANGE_LABEL,
                ids::last_change_line("cli", "derive glyph B"),
            ),
            Step::ExpectLastChangeFromHistory,
            // Cancel in the picker changes nothing.
            Step::ExpectEnabled(ids::MENU_OPEN, true),
            Step::Press(ids::MENU_OPEN),
            Step::ExpectPresent(PICKER_FILE_NAME),
            Step::Key("escape"),
            Step::ExpectGone(PICKER_FILE_NAME),
            Step::ExpectValueContains(ids::LAST_CHANGE_LABEL, "derive glyph B".into()),
            Step::ExpectEnabled(ids::STYLE_POPUP, false),
        ],
        // A designspace chosen in the picker takes the place of the open
        // font: the glyphs, the preview, the styles, the last change and
        // the score are the new font's.
        choose("Other.designspace"),
        vec![
            Step::ExpectValue(ids::STATUS_LABEL, other_status),
            Step::ExpectValue(ids::PREVIEW_VIEW, preview_value(&other)),
            Step::ExpectValue(ids::LAST_CHANGE_LABEL, String::new()),
            Step::AwaitValue(ids::SCORE_LABEL, other_score),
            Step::ExpectEnabled(ids::STYLE_POPUP, true),
            Step::ExpectValue(ids::STYLE_POPUP, "Regular".into()),
            // The window stays on Bold, so that the UFO opened next, the
            // Regular style, changes what the window shows.
            Step::Set(ids::STYLE_POPUP, "Bold".into()),
            Step::ExpectValue(ids::STYLE_POPUP, "Bold".into()),
            Step::ExpectValue(ids::STATUS_LABEL, bold_status),
        ],
        // A UFO is a folder, so the person chooses one of its files, and
        // the app opens the UFO that holds it.
        choose(r"Other-Regular.ufo\metainfo.plist"),
        vec![
            Step::ExpectValue(ids::STATUS_LABEL, regular_status),
            Step::ExpectValue(ids::PREVIEW_VIEW, preview_value(&regular_ufo)),
        ],
    ]
    .concat();
    let scenario = Scenario {
        name: "windows_open",
        font: Some(first),
        steps,
        env: vec![(
            loveletter_font::recent::CONFIG_DIR_ENV,
            config_dir().display().to_string(),
        )],
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // Each font that the app opened is on the recent list that the CLI
    // reads, the last one first.
    let listed = cli_ok(None, &["recent", "list"]);
    let names: Vec<String> = listed["fonts"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|f| {
            Path::new(f.as_str()?)
                .file_name()?
                .to_str()
                .map(str::to_owned)
        })
        .collect();
    assert_eq!(
        names.iter().map(String::as_str).take(2).collect::<Vec<_>>(),
        ["Other-Regular.ufo", "Other.designspace"],
        "the recent list after two fonts were opened: {listed}"
    );
}
