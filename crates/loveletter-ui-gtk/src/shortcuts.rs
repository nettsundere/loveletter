//! Keyboard Shortcuts: the page that lists what the app's keys do, as the
//! GNOME Human Interface Guidelines ask every app to have.
//!
//! The page is a libadwaita dialog of groups and rows, as libadwaita's own
//! shortcuts dialog is from 1.8 on. The app runs on libadwaita 1.5, which
//! has none. GTK's older shortcuts window is not used: a screen reader gets
//! it as a panel without a name.
//!
//! A row for an action of the application shows the key that the
//! application gave that action, read from the application. So the page
//! cannot name a key that the action no longer has, and an action without a
//! key has no row. The editor's own keys have no action. Their rows name the
//! key as `editor.rs` handles it.

use std::rc::Rc;

use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;
use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;

use crate::app::{Shell, present_named};
use crate::identifier::identify;

/// A row that names what a key does, with the key drawn as key caps.
fn row(title: &str, accelerator: &str) -> adw::ActionRow {
    let keys = gtk::ShortcutLabel::builder()
        .accelerator(accelerator)
        .valign(gtk::Align::Center)
        .build();
    let row = adw::ActionRow::builder().title(title).build();
    row.add_suffix(&keys);
    row
}

/// A group of rows under a title. A row without a key is left out.
fn group(title: &str, rows: &[Option<adw::ActionRow>]) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder().title(title).build();
    for row in rows.iter().flatten() {
        group.add(row);
    }
    group
}

/// Open the page over the window of `shell`.
pub fn show(shell: &Rc<Shell>) {
    let app = shell.window.application();
    // The row of an action, with the first key that the application gave it.
    let action = |title: &str, name: &str| {
        let keys = app.as_ref()?.accels_for_action(name);
        Some(row(title, keys.first()?))
    };
    let key = |title: &str, accelerator: &str| Some(row(title, accelerator));

    let page = adw::PreferencesPage::new();
    page.add(&group(
        tr!("File"),
        &[
            action(tr!("New Font"), "app.new"),
            action(tr!("Open"), "app.open"),
            action(tr!("Export"), "app.export"),
            action(tr!("Print Sample Page\u{2026}"), "app.printSample"),
            action(tr!("Preferences"), "app.preferences"),
            action(tr!("Keyboard Shortcuts"), "app.shortcuts"),
            action(tr!("Quit"), "app.quit"),
        ],
    ));
    page.add(&group(
        tr!("Commands"),
        &[
            action(tr!("Undo"), "app.undo"),
            action(tr!("Redo"), "app.redo"),
            action(tr!("Import Letters from a Picture"), "app.importLetters"),
            action(tr!("Check"), "app.check"),
            action(tr!("Proof"), "app.proof"),
            action(tr!("Compare Text"), "app.compareText"),
            action(tr!("Notes"), "app.notes"),
            action(tr!("History"), "app.history"),
        ],
    ));
    page.add(&group(
        tr!("Text fields"),
        &[
            key(tr!("Select all"), "<Primary>a"),
            key(tr!("Cut"), "<Primary>x"),
            key(tr!("Copy"), "<Primary>c"),
            key(tr!("Paste"), "<Primary>v"),
        ],
    ));
    page.add(&group(
        tr!("The editor"),
        &[
            key(tr!("Next point"), "Tab"),
            key(tr!("Move the selection"), "Left Right Up Down"),
            key(
                tr!("Move the selection by 10"),
                "<Shift>Left <Shift>Right <Shift>Up <Shift>Down",
            ),
            key(
                tr!("Move the selection by 100"),
                "<Primary>Left <Primary>Right <Primary>Up <Primary>Down",
            ),
            key(tr!("Zoom in"), "<Primary>equal"),
            key(tr!("Zoom out"), "<Primary>minus"),
            key(tr!("Fit the drawing"), "<Primary>0"),
            key(tr!("Previous glyph"), "<Primary>Page_Up"),
            key(tr!("Next glyph"), "<Primary>Page_Down"),
            key(tr!("Show Neighbours"), "<Primary><Shift>n"),
        ],
    ));

    let content = adw::ToolbarView::new();
    content.add_top_bar(&adw::HeaderBar::new());
    content.set_content(Some(&page));
    let dialog = adw::Dialog::builder()
        // Floating, as every dialog here, because a bottom sheet loses the name.
        .presentation_mode(adw::DialogPresentationMode::Floating)
        .title(tr!("Keyboard Shortcuts"))
        .content_width(480)
        .content_height(640)
        .child(&content)
        .build();
    identify(&dialog, ids::SHORTCUTS_WINDOW);
    present_named(&dialog, &shell.window);
}
