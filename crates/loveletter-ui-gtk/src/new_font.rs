//! The "New Font" dialog: the person enters a family, a style and the folder to
//! write into, then presses Create. These are the same three inputs that
//! `loveletter font new` takes, and nothing more.

use loveletter_ui_text::tr;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;
use loveletter_font::Metrics;
use loveletter_format::UfoStore;
use loveletter_ui_ids as ids;

use crate::app::{Shell, plain_error};
use crate::identifier::{identify, identify_named};

pub fn show(shell: Rc<Shell>) {
    let folder = shell
        .last_folder
        .borrow()
        .clone()
        .unwrap_or_else(default_folder);

    let form = gtk::Grid::builder()
        .row_spacing(12)
        .column_spacing(8)
        .margin_start(20)
        .margin_end(20)
        .margin_top(20)
        .margin_bottom(20)
        .build();
    let family = row(
        &form,
        0,
        tr!("Family"),
        ids::NEW_FONT_DEFAULT_FAMILY,
        ids::NEW_FONT_FAMILY,
    );
    let style = row(
        &form,
        1,
        tr!("Style"),
        ids::NEW_FONT_DEFAULT_STYLE,
        ids::NEW_FONT_STYLE,
    );
    let folder_field = row(
        &form,
        2,
        tr!("Folder"),
        &folder.display().to_string(),
        ids::NEW_FONT_FOLDER,
    );
    let choose = button(tr!("Choose\u{2026}"), ids::NEW_FONT_CHOOSE_FOLDER);
    form.attach(&choose, 2, 2, 1, 1);

    let error = gtk::Label::builder()
        .label("")
        .wrap(true)
        .xalign(0.0)
        .css_classes(vec!["error"])
        .build();
    identify(&error, ids::NEW_FONT_ERROR);
    form.attach(&error, 1, 3, 2, 1);

    let cancel = button(tr!("Cancel"), ids::NEW_FONT_CANCEL);
    let create = button(tr!("Create"), ids::NEW_FONT_CREATE);
    create.add_css_class("suggested-action");
    let buttons = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .halign(gtk::Align::End)
        .build();
    buttons.append(&cancel);
    buttons.append(&create);
    form.attach(&buttons, 0, 4, 3, 1);

    let dialog = adw::Dialog::builder()
        // Always floating. A dialog that GTK presents as a bottom sheet loses its
        // accessible name, and a screen reader then announces an unnamed dialog.
        .presentation_mode(adw::DialogPresentationMode::Floating)
        .title(tr!("New Font"))
        .content_width(480)
        .build();
    identify(&dialog, ids::NEW_FONT_SHEET);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&form));
    dialog.set_child(Some(&toolbar));
    dialog.set_default_widget(Some(&create));
    dialog.set_focus(Some(&family));

    let dialog_for_cancel = dialog.clone();
    cancel.connect_clicked(move |_| {
        dialog_for_cancel.close();
    });

    let window = shell.window.clone();
    let folder_for_choose = folder_field.clone();
    choose.connect_clicked(move |_| {
        let picker = gtk::FileDialog::builder()
            .title(tr!("Choose Folder"))
            .build();
        let target = folder_for_choose.clone();
        picker.select_folder(Some(&window), gtk::gio::Cancellable::NONE, move |result| {
            if let Ok(file) = result
                && let Some(path) = file.path()
            {
                target.set_text(&path.display().to_string());
            }
        });
    });

    let dialog_for_create = dialog.clone();
    let shell_for_create = shell.clone();
    create.connect_clicked(move |_| {
        let folder = expand_home(&folder_field.text());
        let created = new_font_store(&folder, family.text().as_str(), style.text().as_str())
            .and_then(|store| {
                let path = store
                    .designspace_path()
                    .unwrap_or_else(|| store.ufo_path())
                    .to_path_buf();
                loveletter_format::FamilySession::open(&path, None, crate::app::ACTOR)
            });
        match created {
            Ok(session) => {
                let created = session.store().designspace_path().map(Path::to_path_buf);
                *shell_for_create.last_folder.borrow_mut() = Some(folder);
                dialog_for_create.close();
                shell_for_create.set_session(session);
                if let Some(path) = created {
                    shell_for_create.remember(&path);
                }
            }
            Err(e) => error.set_label(&plain_error(tr!("Could not create the font"), &e)),
        }
    });

    crate::app::present_named(&dialog, &shell.window);
}

/// A labelled entry on one row of the form.
fn row(form: &gtk::Grid, index: i32, label: &str, value: &str, id: &str) -> gtk::Entry {
    let caption = gtk::Label::builder().label(label).xalign(1.0).build();
    let entry = gtk::Entry::builder()
        .text(value)
        .hexpand(true)
        .activates_default(true)
        .build();
    identify_named(&entry, id, label);
    form.attach(&caption, 0, index, 1, 1);
    form.attach(
        &entry,
        1,
        index,
        if id == ids::NEW_FONT_FOLDER { 1 } else { 2 },
        1,
    );
    entry
}

fn button(title: &str, id: &str) -> gtk::Button {
    let button = gtk::Button::builder().label(title).build();
    identify(&button, id);
    button
}

/// Does what `loveletter font new` does: it creates a font from the default template.
fn new_font_store(folder: &Path, family: &str, style: &str) -> loveletter_font::Result<UfoStore> {
    let template = loveletter_font::template::builtin(DEFAULT_TEMPLATE)?;
    let font =
        loveletter_font::Font::from_template(family, style, Metrics::default(), Some(&template))?;
    UfoStore::create(folder, &font)
}

const DEFAULT_TEMPLATE: &str = "latin-basic";

/// Where a new font goes unless the user says otherwise: Documents, or home.
fn default_folder() -> PathBuf {
    let home = std::env::home_dir().unwrap_or_else(|| PathBuf::from("/"));
    let documents = home.join("Documents");
    if documents.is_dir() { documents } else { home }
}

/// `~` and `~/x` mean the home directory, as in the shell that runs the CLI.
fn expand_home(text: &str) -> PathBuf {
    let text = text.trim();
    if let Some(rest) = text.strip_prefix('~')
        && (rest.is_empty() || rest.starts_with('/'))
        && let Some(home) = std::env::home_dir()
    {
        return home.join(rest.trim_start_matches('/'));
    }
    Path::new(text).to_path_buf()
}
