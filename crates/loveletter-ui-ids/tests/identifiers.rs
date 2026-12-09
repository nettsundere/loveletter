//! Crate integration test: every identifier of this crate is set by the
//! apps, and set by all three unless the list below says why one system
//! has it alone. A shared identifier that no app sets misleads whoever
//! writes a scenario, and one that an app forgets is a control that the
//! person on that system cannot reach.
#![allow(clippy::expect_used, clippy::unwrap_used)]

// Why not the CLI or the UI: the binary knows nothing of the apps' code, and
// a blackbox run finds a missing control on one system only after hours in
// its VM; this reads the sources of the three apps at once.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .unwrap()
        .to_path_buf()
}

fn rust_files(folder: &Path, files: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, files);
        } else if path.extension().is_some_and(|e| e == "rs") {
            files.push(path);
        }
    }
}

fn source_of(crate_folder: &str) -> String {
    let mut files = Vec::new();
    rust_files(&workspace().join(crate_folder).join("src"), &mut files);
    files
        .iter()
        .map(|f| std::fs::read_to_string(f).unwrap())
        .collect::<Vec<_>>()
        .join("\n")
}

/// The words of `text`, as identifiers are spelled.
fn words(text: &str) -> BTreeSet<&str> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .filter(|w| !w.is_empty())
        .collect()
}

/// The identifiers of this crate: its `pub const NAME: &str`.
fn identifiers() -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    for line in source_of("crates/loveletter-ui-ids").lines() {
        if let Some(rest) = line.strip_prefix("pub const ")
            && let Some((name, kind)) = rest.split_once(':')
            && kind.trim_start().starts_with("&str")
        {
            found.insert(name.to_owned());
        }
    }
    found
}

/// The identifiers that one or two systems have alone, which systems, and
/// why. This list changes only with the platforms' own conventions.
const SOME_SYSTEMS_ONLY: &[(&str, &str, &str)] = &[
    (
        "ABOUT_AUTHOR",
        "macos windows",
        "libadwaita's About dialog shows the author in its own row",
    ),
    (
        "ABOUT_CLOSE",
        "macos windows",
        "libadwaita's About dialog closes by its header bar",
    ),
    (
        "ABOUT_DETAILS",
        "gtk",
        "libadwaita keeps the website on the About dialog's Details page",
    ),
    (
        "ABOUT_LOGO",
        "macos",
        "the other About dialogs draw the icon themselves",
    ),
    (
        "ABOUT_NAME",
        "macos windows",
        "libadwaita's About dialog names the app in its own row",
    ),
    (
        "ABOUT_VERSION",
        "macos windows",
        "libadwaita's About dialog shows the version in its own row",
    ),
    (
        "BOXES_ROWS",
        "windows",
        "the Windows picture window lists its boxes beside the picture",
    ),
    (
        "COMMAND_SHEET_BACK",
        "windows",
        "Settings and More Commands are pages there, with a Back button",
    ),
    (
        "EDITOR_OUTLINE_POINTS",
        "macos",
        "the point editor waits on GTK and Windows (item 158)",
    ),
    (
        "EDITOR_SHOW_OUTLINE_POINTS",
        "macos",
        "the point editor waits on GTK and Windows (item 158)",
    ),
    (
        "HISTORY_SINCE_CALENDAR",
        "gtk windows",
        "a date is a text field with a calendar beside it there; the Mac's date field needs none",
    ),
    (
        "HISTORY_SINCE_DAYS",
        "gtk windows",
        "the calendar that opens beside a date's text field there; the Mac's date field needs none",
    ),
    (
        "HISTORY_SINCE_ON",
        "macos",
        "a date field of the Mac always holds a date, so a check box turns the date on",
    ),
    (
        "HISTORY_UNTIL_CALENDAR",
        "gtk windows",
        "a date is a text field with a calendar beside it there; the Mac's date field needs none",
    ),
    (
        "HISTORY_UNTIL_DAYS",
        "gtk windows",
        "the calendar that opens beside a date's text field there; the Mac's date field needs none",
    ),
    (
        "HISTORY_UNTIL_ON",
        "macos",
        "a date field of the Mac always holds a date, so a check box turns the date on",
    ),
    (
        "JOIN_CHECK_MENU_BAD",
        "windows",
        "a Windows list is one stop of Tab, and a row's buttons are reached through its context menu",
    ),
    (
        "JOIN_CHECK_MENU_CONNECT",
        "windows",
        "a Windows list is one stop of Tab, and a row's buttons are reached through its context menu",
    ),
    (
        "JOIN_CHECK_MENU_GOOD",
        "windows",
        "a Windows list is one stop of Tab, and a row's buttons are reached through its context menu",
    ),
    (
        "JOIN_CHECK_MENU_OPEN",
        "windows",
        "a Windows list is one stop of Tab, and a row's buttons are reached through its context menu",
    ),
    (
        "MENU_COPY",
        "macos",
        "the standard Edit menu of macOS; GNOME and Windows use the field's own",
    ),
    ("MENU_CUT", "macos", "the standard Edit menu of macOS"),
    ("MENU_DELETE", "macos", "the standard Edit menu of macOS"),
    (
        "MENU_EDIT",
        "macos windows",
        "GNOME has no menu bar: the header bar's primary menu",
    ),
    ("MENU_FILE", "macos windows", "GNOME has no menu bar"),
    (
        "MENU_FONT",
        "windows",
        "the Font menu of macOS is found by its items",
    ),
    ("MENU_GLYPH", "macos windows", "GNOME has no menu bar"),
    (
        "MENU_GLYPH_CLEAR_CORRECTIONS",
        "macos",
        "the point editor waits on GTK and Windows (item 158)",
    ),
    (
        "MENU_HELP",
        "windows",
        "the Help menu of macOS is the system's own",
    ),
    (
        "MENU_KERN",
        "macos",
        "the Kern menu of Windows is found by its items",
    ),
    ("MENU_PASTE", "macos", "the standard Edit menu of macOS"),
    (
        "MENU_PASTE_MATCH_STYLE",
        "macos",
        "the standard Edit menu of macOS",
    ),
    (
        "MENU_PRIMARY",
        "gtk",
        "GNOME's primary menu in the header bar",
    ),
    (
        "MENU_SELECT_ALL",
        "macos",
        "the standard Edit menu of macOS",
    ),
    ("MENU_SHORTCUTS", "gtk", "GNOME's Keyboard Shortcuts window"),
    (
        "MENU_VIEW",
        "macos",
        "the View menu of Windows is found by its items",
    ),
    ("MENU_WINDOW", "macos", "the standard Window menu of macOS"),
    (
        "MENU_WINDOW_FRONT",
        "macos",
        "the standard Window menu of macOS",
    ),
    (
        "MENU_WINDOW_MINIMIZE",
        "macos",
        "the standard Window menu of macOS",
    ),
    (
        "MENU_WINDOW_ZOOM",
        "macos",
        "the standard Window menu of macOS",
    ),
    (
        "PRINT_SAMPLE_COLUMNS",
        "gtk",
        "GTK's print dialog has no custom page of settings",
    ),
    (
        "PRINT_SAMPLE_LINES",
        "gtk",
        "GTK's print dialog has no custom page of settings",
    ),
    (
        "PRINT_SAMPLE_SETTING",
        "macos windows",
        "the print dialog's own page of settings",
    ),
    (
        "SETTINGS_BACK",
        "windows",
        "Settings is a page there, with a Back button",
    ),
    (
        "SHORTCUTS_WINDOW",
        "gtk",
        "GNOME's Keyboard Shortcuts window",
    ),
];

#[test]
fn every_identifier_is_set_by_the_apps_or_says_why_not() {
    let apps: BTreeMap<&str, String> = [
        ("macos", "crates/loveletter-ui-macos"),
        ("gtk", "crates/loveletter-ui-gtk"),
        ("windows", "crates/loveletter-ui-windows"),
    ]
    .into_iter()
    .map(|(system, folder)| (system, source_of(folder)))
    .collect();
    let named: BTreeMap<&str, BTreeSet<&str>> = apps
        .iter()
        .map(|(system, text)| (*system, words(text)))
        .collect();
    // An identifier that this crate's own tables or helpers name reaches
    // the apps through them (the zones of Overshoot, the languages of
    // Release for the Web).
    let crate_source = source_of("crates/loveletter-ui-ids");
    let crate_words: BTreeMap<&str, usize> = crate_source
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .filter(|w| !w.is_empty())
        .fold(BTreeMap::new(), |mut count, w| {
            *count.entry(w).or_insert(0) += 1;
            count
        });
    let listed: BTreeMap<&str, &str> = SOME_SYSTEMS_ONLY
        .iter()
        .map(|(name, systems, _)| (*name, *systems))
        .collect();
    let mut unset = Vec::new();
    let mut partial = Vec::new();
    let mut stale = Vec::new();
    for name in identifiers() {
        let systems: Vec<&str> = named
            .iter()
            .filter(|(_, words)| words.contains(name.as_str()))
            .map(|(system, _)| *system)
            .collect();
        if systems.is_empty() {
            if crate_words.get(name.as_str()).copied().unwrap_or(0) < 2 {
                unset.push(name);
            }
            continue;
        }
        let have = systems.join(" ");
        let same = |said: &str| {
            let said: BTreeSet<&str> = said.split_whitespace().collect();
            said == systems.iter().copied().collect()
        };
        match listed.get(name.as_str()) {
            Some(said) if same(said) => {}
            Some(said) => stale.push(format!("{name}: listed as {said}, set by {have}")),
            None if systems.len() < 3 => partial.push(format!("{name}: set by {have} only")),
            None => {}
        }
    }
    assert!(
        unset.is_empty(),
        "no app sets these identifiers, and nothing in this crate reaches them; set them in \
         the apps or delete them: {unset:?}"
    );
    assert!(
        partial.is_empty(),
        "these identifiers are set by some apps only. Set them in the others, or list them in \
         SOME_SYSTEMS_ONLY with why the platform differs: {partial:?}"
    );
    assert!(
        stale.is_empty(),
        "SOME_SYSTEMS_ONLY says other systems than the apps set; correct the list: {stale:?}"
    );
}
