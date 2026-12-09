//! The About dialog: libadwaita's own, with the logo, the name, the version,
//! the author and the repository — exactly what `loveletter version` reports.

use loveletter_ui_text::tr;
use std::rc::Rc;

use gtk::accessible::Property;
use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;
use loveletter_ui_ids as ids;

use crate::app::Shell;
use crate::identifier::{identify, identify_named, identify_row};

/// The same picture the app icon uses: an envelope sealed with a red heart.
static LOGO_PNG: &[u8] = include_bytes!("../../../assets/icon-256.png");

/// The name that the icon theme knows the envelope by.
const ICON_NAME: &str = "loveletter";

/// Make the envelope the icon of every window of the app: the task
/// switcher, the dock and the About dialog then show it. GTK takes an icon
/// *name*, so the app loads the picture through the icon theme, as native
/// apps do. An installed app has it under
/// hicolor/256x256/apps/loveletter.png. A development build adds the
/// workspace's own `assets/icons` to the theme's search path. If that
/// fails, it writes the embedded PNG where the theme can find it.
pub fn use_the_envelope_icon() {
    if let Some(display) = gtk::gdk::Display::default() {
        let theme = gtk::IconTheme::for_display(&display);
        if !theme.has_icon(ICON_NAME) {
            let workspace =
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/icons");
            if workspace.is_dir() {
                theme.add_search_path(&workspace);
            } else {
                let dir = std::env::temp_dir().join("loveletter-icons/hicolor/256x256/apps");
                if std::fs::create_dir_all(&dir).is_ok()
                    && std::fs::write(dir.join("loveletter.png"), LOGO_PNG).is_ok()
                {
                    theme.add_search_path(std::env::temp_dir().join("loveletter-icons"));
                }
            }
        }
    }
    gtk::Window::set_default_icon_name(ICON_NAME);
}

pub fn show(shell: &Rc<Shell>) {
    let dialog = adw::AboutDialog::builder()
        .application_name(ids::APP_TITLE)
        .version(env!("CARGO_PKG_VERSION"))
        .developer_name(ids::APP_AUTHOR)
        .comments(tr!("A font design tool for humans and AI harnesses."))
        .license_type(gtk::License::MitX11)
        // libadwaita shows these as its own rows, Website and Report an
        // Issue. A row opens its address only when the person presses it.
        .website(ids::APP_REPOSITORY)
        .issue_url(ids::about_issues_address())
        .build();
    // libadwaita takes an icon *name*; the app put the envelope under that
    // name when it started (`use_the_envelope_icon`).
    dialog.set_application_icon(ICON_NAME);
    // The dialog's content says the same facts that the CLI prints, as one
    // description, for a screen reader and the blackbox driver.
    if let Some(child) = dialog.child() {
        identify_named(&child, ids::ABOUT_WINDOW, tr!("About Loveletter"));
        child.update_property(&[Property::Description(&format!(
            "{} {} {} {}",
            ids::APP_TITLE,
            ids::about_version_line(env!("CARGO_PKG_VERSION")),
            ids::about_author_line(ids::APP_AUTHOR),
            ids::APP_REPOSITORY
        ))]);
        // libadwaita puts the Website row on its Details page, because the
        // dialog has a description. Both rows keep the names that libadwaita
        // gives them (Details, Website).
        if let Some(row) = row_called(&child, "details_row") {
            identify(&row, ids::ABOUT_DETAILS);
        }
        if let Some(row) = row_called(&child, "details_website_row") {
            // The row keeps libadwaita's name for it (Website, without the
            // mark of its access key). Its description is the address, so a
            // screen reader reads where the row leads before the person
            // presses it. libadwaita describes a row by its subtitle, which
            // this row lacks, so `identify_row` cuts that relation.
            let name = row
                .downcast_ref::<adw::PreferencesRow>()
                .map(|row| row.title().replace('_', ""))
                .unwrap_or_default();
            identify_row(&row, ids::ABOUT_REPOSITORY, &name, ids::APP_REPOSITORY);
        }
    }
    dialog.present(Some(&shell.window));
}

/// A row of libadwaita's About dialog, found under `widget` by the name that
/// libadwaita's own layout gives it (`details_website_row`, `details_row`).
fn row_called(widget: &gtk::Widget, name: &str) -> Option<gtk::Widget> {
    if widget.buildable_id().is_some_and(|id| id == name) {
        return Some(widget.clone());
    }
    let mut child = widget.first_child();
    while let Some(next) = child {
        if let Some(row) = row_called(&next, name) {
            return Some(row);
        }
        child = next.next_sibling();
    }
    None
}
