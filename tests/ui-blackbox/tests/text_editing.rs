//! Blackbox UI test: the main window's text fields edit text the way every
//! text field on the platform does.
//!
//! - In the preview line, Select All, Cut and Paste (twice, so the line
//!   doubles) work from the keyboard, and so do Undo and Redo of typing.
//! - Text copied there pastes into the glyph field.
//! - On macOS, the Edit menu's own Select All, Cut and Paste do the same.
//!
//! None of this changes the font: the CLI reports the same history before
//! and after. (The fields' context menus are the platform's own. The test
//! does not drive them, because a test's app is never in front, and AppKit
//! does not open a context menu for it through accessibility.)
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Platform, Scenario, Step, in_vm, run};
use loveletter_ui_ids as ids;
use serde_json::Value;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

fn mac(step: Step) -> Step {
    Step::OnlyOn(Platform::MacOs, Box::new(step))
}

#[test]
fn text_fields_cut_copy_paste_and_undo_typing_without_touching_the_font() {
    let dir = tempfile::tempdir().unwrap();
    cli_ok(
        None,
        &[
            "font",
            "new",
            dir.path().to_str().unwrap(),
            "--family",
            "Demo",
        ],
    );
    let ds = dir.path().join("Demo.designspace");
    // A change in the font's history, so an Undo that wrongly reached the
    // font would have something to take back.
    cli_ok(
        Some(&ds),
        &["glyph", "set-advance", "o", "--advance", "600"],
    );
    let history = cli_ok(Some(&ds), &["history"]);

    let line = ids::PREVIEW_DEFAULT_TEXT;
    let twice = format!("{line}{line}");
    let scenario = Scenario {
        name: "text_editing",
        font: Some(ds.clone()),
        steps: {
            // The Edit menu's own items act on the key window, so that block
            // runs only in the VM, whose session the app owns (item 243).
            let mut steps = vec![
                Step::ExpectValue(ids::PREVIEW_TEXT, line.into()),
                // The keyboard: select all, cut, paste back twice.
                Step::Focus(ids::PREVIEW_TEXT),
                // Keys go to the control that has the focus, so the next
                // key waits until the focus is there.
                Step::ExpectFocused(ids::PREVIEW_TEXT),
                Step::Key("primary+a"),
                Step::Key("primary+x"),
                Step::ExpectValue(ids::PREVIEW_TEXT, String::new()),
                // A cut or a copy empties the clipboard and then fills it. A
                // paste sent in between pastes nothing, so the paste waits
                // until the clipboard holds the text.
                Step::ExpectClipboard(line.into()),
                Step::Key("primary+v"),
                Step::Key("primary+v"),
                Step::ExpectValue(ids::PREVIEW_TEXT, twice.clone()),
                // Type over the selection, then undo and redo the typing.
                Step::Key("primary+a"),
                Step::Key("o"),
                Step::ExpectValue(ids::PREVIEW_TEXT, "o".into()),
                Step::Key("primary+z"),
                Step::ExpectValue(ids::PREVIEW_TEXT, twice.clone()),
                // Redo is each platform's own: Ctrl+Y on Windows (where Ctrl+
                // Shift+Z undoes once more), Shift added to Undo elsewhere.
                Step::OnlyOn(Platform::Windows, Box::new(Step::Key("primary+y"))),
                Step::OnlyOn(Platform::MacOs, Box::new(Step::Key("primary+shift+z"))),
                Step::OnlyOn(Platform::Linux, Box::new(Step::Key("primary+shift+z"))),
                Step::ExpectValue(ids::PREVIEW_TEXT, "o".into()),
                // Copy from the preview line and paste into the glyph field.
                Step::Key("primary+a"),
                Step::Key("primary+c"),
                // In the macOS VM the field stayed empty after this paste in
                // three runs of seven, with the focus in the field.
                Step::ExpectClipboard("o".into()),
                Step::Focus(ids::EDITOR_GLYPH_FIELD),
                Step::ExpectFocused(ids::EDITOR_GLYPH_FIELD),
                Step::Key("primary+v"),
                Step::ExpectValue(ids::EDITOR_GLYPH_FIELD, "o".into()),
                // On macOS, the Edit menu's own items do the same; they sit in
                // the menu bar, and they act on the key window, so the block runs
                // only in the VM, whose session the app owns (item 243).
                // (GTK's fields have them in their context menu.)
            ];
            if in_vm() {
                steps.extend([
                    mac(Step::Press(ids::MENU_SELECT_ALL)),
                    mac(Step::Press(ids::MENU_CUT)),
                    mac(Step::ExpectValue(ids::EDITOR_GLYPH_FIELD, String::new())),
                    mac(Step::Press(ids::MENU_PASTE)),
                    mac(Step::Press(ids::MENU_PASTE)),
                    mac(Step::ExpectValue(ids::EDITOR_GLYPH_FIELD, "oo".into())),
                ]);
            }
            steps.extend([
                // The font's own Undo still names the font's change, so the text
                // editing never entered the font's history. GNOME keeps Undo in
                // the primary menu.
                Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
                Step::ExpectValue(
                    ids::MENU_UNDO,
                    ids::undo_caption(Some("set advance of o to 600")),
                ),
                // Once the test has read Undo, it closes the menu again.
                Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            ]);
            steps
        },
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    assert_eq!(cli_ok(Some(&ds), &["history"]), history);
}
