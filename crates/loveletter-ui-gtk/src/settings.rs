//! Preferences: the language of the app's text. The dialog writes the same
//! `settings.json` that `loveletter settings set language` writes. The app
//! re-reads that file on every tick, so a change from either side shows at
//! once. The dialog follows the GNOME HIG: a page, a group, and a
//! row with the choice as its suffix.

use std::rc::Rc;

use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;
use loveletter_font::{Language, Settings};
use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;

use crate::app::Shell;
use crate::identifier::identify;

/// The dialog, built in the current language. Choosing a language saves it
/// and tells the shell to follow.
pub fn build(shell: &Rc<Shell>) -> adw::PreferencesDialog {
    let mut names = vec![tr!("System")];
    names.extend(Language::ALL.iter().map(|l| l.own_name()));
    let model = gtk::StringList::new(&names);
    let language = gtk::DropDown::builder()
        .model(&model)
        .valign(gtk::Align::Center)
        .build();
    identify(&language, ids::SETTINGS_LANGUAGE);
    let chosen = Settings::load().language;
    let index = chosen
        .and_then(|c| Language::ALL.iter().position(|l| *l == c))
        .map_or(0, |i| i as u32 + 1);
    language.set_selected(index);

    let row = adw::ActionRow::builder()
        .title(tr!("Language"))
        .subtitle(tr!(
            "The app speaks the system's language unless you choose one here."
        ))
        .build();
    // The row labels the picker with its own title, which a screen reader
    // reads with the language shown.
    row.add_suffix(&language);
    let group = adw::PreferencesGroup::new();
    group.add(&row);
    let page = adw::PreferencesPage::new();
    page.add(&group);

    let dialog = adw::PreferencesDialog::builder()
        // Floating, as every dialog here, because a bottom sheet loses the name.
        .presentation_mode(adw::DialogPresentationMode::Floating)
        .title(tr!("Preferences"))
        .build();
    dialog.add(&page);
    identify(&dialog, ids::SETTINGS_WINDOW);

    let shell = shell.clone();
    language.connect_selected_notify(move |dropdown| {
        let chosen = dropdown
            .selected()
            .checked_sub(1)
            .and_then(|i| Language::ALL.get(i as usize).copied());
        match Settings::update(|s| s.language = chosen) {
            Ok(_) => shell.follow_language(),
            Err(e) => shell.set_status(&crate::app::plain_error(
                tr!("Could not save the settings"),
                &e,
            )),
        }
    });
    dialog
}
