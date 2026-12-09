//! Blackbox UI test: File › Open… in the Linux and the macOS app. The item
//! shows the file dialog of the system, and Cancel leaves the open font as
//! it is. A chosen designspace takes the place of the open font, and so
//! does a UFO. After each, the window shows what the CLI reports for the
//! font that was chosen. `windows_open` is the same scenario for the
//! Windows app.
//!
//! The dialog starts in the folder that holds the open font. The scenario
//! keeps two fonts in one folder, so it chooses each file by its name
//! alone, and a dialog that started elsewhere would not find the file.
//!
//! The GTK dialog is in the app's process, so the scenario drives it as a
//! person does with the keyboard: Ctrl+L asks the dialog for its path
//! field, the scenario puts the name there and Return confirms. The path
//! field carries no identifier, so the scenario sets the text of the field
//! that has the keyboard (`Step::SetFocused`). The GTK dialog opens files,
//! and a UFO is a folder, so the person chooses one of the UFO's files.
//!
//! The content of the AppKit panel belongs to a service of macOS, and no
//! key reaches it while the app is not in front, which the app under test
//! never is. So the scenario selects the file's row in the panel's list by
//! the name that a person reads (`Step::Select`) and presses Open. A row
//! takes the selection only in the panel's list view, so the scenario first
//! chooses List from the panel's view menu, as a person does who prefers
//! it. The panel keeps that view for the app. The AppKit panel also chooses
//! folders, so there the person chooses the UFO itself.
#![cfg(all(feature = "ui", not(target_os = "windows")))]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::Value;

/// The file dialog as the accessibility tree names it: GTK gives its
/// dialog this identifier, and AppKit gives its Open panel this one.
const DIALOG: &str = if cfg!(target_os = "macos") {
    "open-panel"
} else {
    "GtkFileChooserDialog"
};

/// A font of one style offers no other style, so both apps show no style
/// switcher for it. (The Windows app shows its switcher grey.)
fn no_style_to_switch_to() -> Step {
    Step::ExpectGone(ids::STYLE_POPUP)
}

/// Show the dialog of File › Open…. The GTK app keeps the item in its
/// primary menu. The AppKit panel shows its files as a list from here on:
/// AppKit gives the view menu of its panel and the menu's List item these
/// identifiers.
fn show_dialog() -> Vec<Step> {
    vec![
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(ids::MENU_OPEN),
        Step::ExpectPresent(DIALOG),
        Step::OnlyOn(Platform::MacOs, Box::new(Step::Press("View Options"))),
        Step::OnlyOn(Platform::MacOs, Box::new(Step::Press("cmdViewAsList:"))),
    ]
}

/// Close the dialog without a choice.
fn cancel() -> Vec<Step> {
    let close = if cfg!(target_os = "macos") {
        // AppKit gives the Cancel button of its panel this identifier.
        Step::Press("CancelButton")
    } else {
        Step::Key("escape")
    };
    vec![close, Step::ExpectGone(DIALOG)]
}

/// Choose the file `name` of the folder that the dialog shows.
fn choose(name: &str) -> Vec<Step> {
    if cfg!(target_os = "macos") {
        return vec![
            Step::Select(DIALOG, name.to_owned()),
            // AppKit gives the Open button of its panel this identifier.
            Step::Press("OKButton"),
            Step::ExpectGone(DIALOG),
        ];
    }
    vec![
        Step::Key("ctrl+l"),
        // GTK gives the box around its path field this identifier.
        Step::ExpectPresent("location_entry_box"),
        Step::SetFocused(name.to_owned()),
        Step::Key("return"),
        Step::ExpectGone(DIALOG),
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
fn open_shows_the_dialog_and_the_chosen_font_replaces_the_open_one() {
    // One folder of fonts, as a person keeps them. The dialog starts in the
    // folder of the open font, so it shows both fonts at once. The name of
    // the folder starts with no dot: a folder that does is a hidden one.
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

    // What the person chooses for the UFO: the UFO itself in the AppKit
    // panel, and one of its files in the GTK dialog, which opens no folder.
    let ufo_choice = if cfg!(target_os = "macos") {
        "Other-Regular.ufo"
    } else {
        "Other-Regular.ufo/metainfo.plist"
    };

    let steps = [
        vec![
            Step::ExpectValue(ids::STATUS_LABEL, first_status.clone()),
            no_style_to_switch_to(),
            Step::AwaitValue(ids::SCORE_LABEL, first_score),
            // An agent changes the font, so that the window has a last
            // change to show.
            Step::Cli(&["glyph", "derive", "B"]),
            Step::ExpectValueContains(ids::LAST_CHANGE_LABEL, "derive glyph B".into()),
        ],
        // The dialog shows the open font in its list at once. Cancel changes
        // nothing, even with a file selected.
        show_dialog(),
        vec![Step::Select(DIALOG, "Demo.designspace".into())],
        cancel(),
        vec![
            Step::ExpectValueContains(ids::LAST_CHANGE_LABEL, "derive glyph B".into()),
            no_style_to_switch_to(),
        ],
        // A designspace chosen in the dialog takes the place of the open
        // font: the glyphs, the preview, the styles, the last change and
        // the score are the new font's.
        show_dialog(),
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
        // A UFO takes the place of the open font as well.
        show_dialog(),
        choose(ufo_choice),
        vec![
            Step::ExpectValue(ids::STATUS_LABEL, regular_status),
            Step::ExpectValue(ids::PREVIEW_VIEW, preview_value(&regular_ufo)),
        ],
    ]
    .concat();

    let scenario = Scenario {
        name: "open_font",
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
