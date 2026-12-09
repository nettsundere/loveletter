//! Font › Names and Licence…: the family and style names, the version, and
//! what the font states about who made it and how it is shared, then Apply.
//! These are the same inputs that `loveletter font set-info` takes. "Rename
//! the style's files too" is its `--files`, for a style of a family.

use loveletter_ui_text::tr;
use std::rc::Rc;

use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;
use loveletter_font::{InfoEdit, Op};
use loveletter_ui_ids as ids;

use crate::app::Shell;
use crate::identifier::{identify, identify_named};

pub fn show(shell: Rc<Shell>) {
    let Some(shown) = shell.current_info() else {
        shell.set_status(tr!("Open or create a font to set its names and licence."));
        return;
    };
    let form = gtk::Grid::builder()
        .row_spacing(12)
        .column_spacing(8)
        .margin_start(20)
        .margin_end(20)
        .margin_top(20)
        .margin_bottom(20)
        .build();
    let said = |field: &Option<String>| field.clone().unwrap_or_default();
    let family = row(&form, 0, tr!("Family"), &shown.family, ids::RENAME_FAMILY);
    let style = row(&form, 1, tr!("Style"), &shown.style_name, ids::RENAME_STYLE);
    let files = gtk::CheckButton::with_label(tr!("Rename the style's files too"));
    identify(&files, ids::RENAME_FILES);
    form.attach(&files, 1, 2, 2, 1);
    let version = row(
        &form,
        3,
        tr!("Version"),
        &said(&shown.version),
        ids::RENAME_VERSION,
    );
    let copyright = row(
        &form,
        4,
        tr!("Copyright"),
        &said(&shown.copyright),
        ids::RENAME_COPYRIGHT,
    );
    let license = row(
        &form,
        5,
        tr!("Licence"),
        &said(&shown.license),
        ids::RENAME_LICENSE,
    );
    let license_url = link_row(
        &form,
        6,
        tr!("Licence link"),
        &said(&shown.license_url),
        ids::RENAME_LICENSE_URL,
    );
    let designer = row(
        &form,
        7,
        tr!("Designer"),
        &said(&shown.designer),
        ids::RENAME_DESIGNER,
    );
    let designer_url = link_row(
        &form,
        8,
        tr!("Designer's link"),
        &said(&shown.designer_url),
        ids::RENAME_DESIGNER_URL,
    );
    let manufacturer = row(
        &form,
        9,
        tr!("Manufacturer"),
        &said(&shown.manufacturer),
        ids::RENAME_MANUFACTURER,
    );
    let manufacturer_url = link_row(
        &form,
        10,
        tr!("Manufacturer's link"),
        &said(&shown.manufacturer_url),
        ids::RENAME_MANUFACTURER_URL,
    );

    let error = gtk::Label::builder()
        .label("")
        .wrap(true)
        .xalign(0.0)
        .css_classes(vec!["error"])
        .build();
    identify(&error, ids::RENAME_ERROR);
    form.attach(&error, 1, 11, 2, 1);

    let cancel = button(tr!("Cancel"), ids::RENAME_CANCEL);
    let apply = button(tr!("Apply"), ids::RENAME_APPLY);
    apply.add_css_class("suggested-action");
    let buttons = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .halign(gtk::Align::End)
        .build();
    buttons.append(&cancel);
    buttons.append(&apply);
    form.attach(&buttons, 0, 12, 3, 1);

    let dialog = adw::Dialog::builder()
        // Always floating: a dialog presented as a bottom sheet loses its
        // accessible name, so a screen reader announces an unnamed dialog.
        .presentation_mode(adw::DialogPresentationMode::Floating)
        .title(tr!("Names and Licence"))
        .content_width(520)
        .build();
    identify(&dialog, ids::RENAME_SHEET);
    // In a short window the form scrolls, so every field and the buttons
    // stay within reach.
    let scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .propagate_natural_height(true)
        .child(&form)
        .build();
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&scroll));
    dialog.set_child(Some(&toolbar));
    dialog.set_default_widget(Some(&apply));
    dialog.set_focus(Some(&family));

    let dialog_for_cancel = dialog.clone();
    cancel.connect_clicked(move |_| {
        dialog_for_cancel.close();
    });

    let dialog_for_apply = dialog.clone();
    let shell_for_apply = shell.clone();
    apply.connect_clicked(move |_| {
        if family.text().trim().is_empty() {
            error.set_label(tr!("A font needs a family name."));
            return;
        }
        let typed = |entry: &gtk::Entry| Some(entry.text().to_string());
        // Only what the person changed in the sheet is an edit.
        let edit = InfoEdit {
            family: typed(&family),
            style: typed(&style),
            version: typed(&version),
            copyright: typed(&copyright),
            license: typed(&license),
            license_url: typed(&license_url),
            designer: typed(&designer),
            designer_url: typed(&designer_url),
            manufacturer: typed(&manufacturer),
            manufacturer_url: typed(&manufacturer_url),
        }
        .only_changed_from(&shown);
        let current = shell_for_apply.current_info().unwrap_or_default();
        // A version or a link that cannot be stored is refused here, with
        // the reason and the next step in the sheet.
        let info = match edit.applied_to(&current) {
            Ok(info) => info,
            Err(e) => {
                error.set_label(&crate::app::plain_error(
                    tr!("Could not change the names and licence"),
                    &e,
                ));
                return;
            }
        };
        if files.is_active()
            && let Some(outcome) = shell_for_apply.rename_family_style(&info)
        {
            match outcome {
                Ok(()) => {
                    dialog_for_apply.close();
                }
                Err(e) => error.set_label(&crate::app::plain_error(
                    tr!("Could not rename the font"),
                    &e,
                )),
            }
            return;
        }
        if info == current {
            dialog_for_apply.close();
            return;
        }
        match shell_for_apply.op_execute(
            Op::SetInfo { info },
            tr!("Could not change the names and licence"),
        ) {
            Ok(()) => {
                dialog_for_apply.close();
            }
            Err(text) => error.set_label(&text),
        }
    });

    crate::app::present_named(&dialog, &shell.window);
}

/// A labelled entry for a web address: the on-screen keyboard offers the
/// keys of an address, and nothing corrects the spelling.
fn link_row(form: &gtk::Grid, index: i32, label: &str, value: &str, id: &str) -> gtk::Entry {
    let entry = row(form, index, label, value, id);
    entry.set_input_purpose(gtk::InputPurpose::Url);
    entry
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
    form.attach(&entry, 1, index, 2, 1);
    entry
}

fn button(title: &str, id: &str) -> gtk::Button {
    let button = gtk::Button::builder().label(title).build();
    identify(&button, id);
    button
}
