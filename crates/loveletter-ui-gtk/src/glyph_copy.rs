//! The "Copy From Font" dialog: the font to copy from (typed, or chosen
//! with the platform's file dialog), the glyph, and its name in this font.
//! These are the inputs that `loveletter glyph copy <name> --from <font> --as <name>` takes.

use loveletter_ui_text::tr;
use std::path::PathBuf;
use std::rc::Rc;

use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;
use loveletter_ui_ids as ids;

use crate::app::Shell;
use crate::identifier::{identify, identify_named};

pub fn show(shell: Rc<Shell>) {
    if !shell.has_font() {
        shell.set_status(tr!("Open or create a font to copy a glyph into it."));
        return;
    }
    let form = gtk::Grid::builder()
        .row_spacing(12)
        .column_spacing(8)
        .margin_start(20)
        .margin_end(20)
        .margin_top(20)
        .margin_bottom(20)
        .build();
    let from = row(&form, 0, tr!("Font"), "", ids::COPY_FROM, 1);
    let choose = button(tr!("Choose\u{2026}"), ids::COPY_CHOOSE);
    form.attach(&choose, 2, 0, 1, 1);
    let glyph = row(
        &form,
        1,
        tr!("Glyph"),
        shell.editor_field_text().trim(),
        ids::COPY_GLYPH,
        2,
    );
    let as_name = row(&form, 2, tr!("As"), "", ids::COPY_AS, 2);

    let error = gtk::Label::builder()
        .label("")
        .wrap(true)
        .xalign(0.0)
        .css_classes(vec!["error"])
        .build();
    identify(&error, ids::COPY_ERROR);
    form.attach(&error, 1, 3, 2, 1);

    let cancel = button(tr!("Cancel"), ids::COPY_CANCEL);
    let apply = button(tr!("Copy"), ids::COPY_APPLY);
    apply.add_css_class("suggested-action");
    let buttons = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .halign(gtk::Align::End)
        .build();
    buttons.append(&cancel);
    buttons.append(&apply);
    form.attach(&buttons, 0, 4, 3, 1);

    let dialog = adw::Dialog::builder()
        // Always floating: when libadwaita presents a dialog as a bottom
        // sheet, the dialog loses its accessible name, and a screen reader
        // announces an unnamed dialog.
        .presentation_mode(adw::DialogPresentationMode::Floating)
        .title(tr!("Copy From Font"))
        .content_width(480)
        .build();
    identify(&dialog, ids::COPY_SHEET);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&form));
    dialog.set_child(Some(&toolbar));
    dialog.set_default_widget(Some(&apply));
    dialog.set_focus(Some(&from));

    let window = shell.window.clone();
    let path_for_choose = from.clone();
    choose.connect_clicked(move |_| {
        let picker = gtk::FileDialog::builder()
            .title(tr!("Copy From Font"))
            .build();
        let target = path_for_choose.clone();
        picker.open(Some(&window), gtk::gio::Cancellable::NONE, move |result| {
            if let Ok(file) = result
                && let Some(p) = file.path()
            {
                target.set_text(&p.display().to_string());
            }
        });
    });

    let dialog_for_cancel = dialog.clone();
    cancel.connect_clicked(move |_| {
        dialog_for_cancel.close();
    });

    let dialog_for_apply = dialog.clone();
    let shell_for_apply = shell.clone();
    apply.connect_clicked(move |_| {
        let source = PathBuf::from(from.text().trim());
        if source.as_os_str().is_empty() {
            error.set_label(tr!("Choose the font to copy from."));
            return;
        }
        let name = glyph.text().trim().to_owned();
        if name.is_empty() {
            error.set_label(tr!("Name the glyph to copy."));
            return;
        }
        let as_name = as_name.text().trim().to_owned();
        let as_name = (!as_name.is_empty()).then_some(as_name);
        match shell_for_apply.copy_glyph(&source, &name, as_name.as_deref()) {
            Ok(()) => {
                dialog_for_apply.close();
            }
            Err(text) => error.set_label(&text),
        }
    });

    crate::app::present_named(&dialog, &shell.window);
}

/// A labelled entry on one row of the form, `span` columns wide.
fn row(form: &gtk::Grid, index: i32, label: &str, value: &str, id: &str, span: i32) -> gtk::Entry {
    let caption = gtk::Label::builder().label(label).xalign(1.0).build();
    let entry = gtk::Entry::builder()
        .text(value)
        .hexpand(true)
        .activates_default(true)
        .build();
    identify_named(&entry, id, label);
    form.attach(&caption, 0, index, 1, 1);
    form.attach(&entry, 1, index, span, 1);
    entry
}

fn button(title: &str, id: &str) -> gtk::Button {
    let button = gtk::Button::builder().label(title).build();
    identify(&button, id);
    button
}
