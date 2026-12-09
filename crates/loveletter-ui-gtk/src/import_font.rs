//! The "Import Font" dialog: a shipping font file (typed, or chosen with the
//! platform's file dialog), the folder that the new font goes in, and the
//! font's names in loveletter. These are the inputs that `loveletter font
//! import-ttf <path> --out <dir> --family --style` takes. The app opens the
//! new font once it is written.

use loveletter_font::{BackgroundTask, Polled};
use loveletter_ui_text::tr;
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;
use loveletter_ui_ids as ids;

use crate::app::Shell;
use crate::identifier::{identify, identify_named};

pub fn show(shell: Rc<Shell>) {
    let form = gtk::Grid::builder()
        .row_spacing(12)
        .column_spacing(8)
        .margin_start(20)
        .margin_end(20)
        .margin_top(20)
        .margin_bottom(20)
        .build();
    let path = row(&form, 0, tr!("Font"), "", ids::IMPORT_PATH, 1);
    let choose = button(tr!("Choose\u{2026}"), ids::IMPORT_CHOOSE);
    form.attach(&choose, 2, 0, 1, 1);
    let out = row(&form, 1, tr!("Folder"), "", ids::IMPORT_OUT, 1);
    let choose_out = button(tr!("Choose\u{2026}"), ids::IMPORT_CHOOSE_OUT);
    form.attach(&choose_out, 2, 1, 1, 1);
    let family = row(&form, 2, tr!("Family"), "", ids::IMPORT_FAMILY, 2);
    let style = row(&form, 3, tr!("Style"), "", ids::IMPORT_STYLE, 2);

    let error = gtk::Label::builder()
        .label("")
        .wrap(true)
        .xalign(0.0)
        .css_classes(vec!["error"])
        .build();
    identify(&error, ids::IMPORT_ERROR);
    form.attach(&error, 1, 4, 2, 1);

    let cancel = button(tr!("Cancel"), ids::IMPORT_CANCEL);
    let apply = button(tr!("Import"), ids::IMPORT_APPLY);
    apply.add_css_class("suggested-action");
    let buttons = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .halign(gtk::Align::End)
        .build();
    buttons.append(&cancel);
    buttons.append(&apply);
    form.attach(&buttons, 0, 5, 3, 1);

    let dialog = adw::Dialog::builder()
        .presentation_mode(adw::DialogPresentationMode::Floating)
        .title(tr!("Import Font"))
        .content_width(520)
        .build();
    identify(&dialog, ids::IMPORT_SHEET);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&form));
    dialog.set_child(Some(&toolbar));
    dialog.set_default_widget(Some(&apply));
    dialog.set_focus(Some(&path));

    let window = shell.window.clone();
    let target = path.clone();
    choose.connect_clicked(move |_| {
        let picker = gtk::FileDialog::builder()
            .title(tr!("Choose a .ttf, .otf or .ttc file"))
            .build();
        let target = target.clone();
        picker.open(Some(&window), gtk::gio::Cancellable::NONE, move |result| {
            if let Ok(file) = result
                && let Some(p) = file.path()
            {
                target.set_text(&p.display().to_string());
            }
        });
    });
    let window = shell.window.clone();
    let target = out.clone();
    choose_out.connect_clicked(move |_| {
        let picker = gtk::FileDialog::builder()
            .title(tr!("Choose a folder for the new font"))
            .build();
        let target = target.clone();
        picker.select_folder(Some(&window), gtk::gio::Cancellable::NONE, move |result| {
            if let Ok(file) = result
                && let Some(p) = file.path()
            {
                target.set_text(&p.display().to_string());
            }
        });
    });

    // The import runs off the main thread. The dialog shows that it is
    // running, the Import button waits, and Cancel stops the import. A timer
    // tick collects the result.
    type Task = BackgroundTask<loveletter_font::Result<Option<loveletter_compile::ImportedTo>>>;
    let task: Rc<RefCell<Option<Task>>> = Rc::new(RefCell::new(None));

    let dialog_for_cancel = dialog.clone();
    let task_for_cancel = task.clone();
    let error_for_cancel = error.clone();
    let apply_for_cancel = apply.clone();
    cancel.connect_clicked(move |_| {
        if let Some(running) = task_for_cancel.borrow_mut().take() {
            running.cancel();
            say(&error_for_cancel, tr!("Import cancelled"), false);
            apply_for_cancel.set_sensitive(true);
            return;
        }
        dialog_for_cancel.close();
    });

    let dialog_for_apply = dialog.clone();
    let shell_for_apply = shell.clone();
    apply.connect_clicked(move |button| {
        let source = PathBuf::from(path.text().trim());
        if source.as_os_str().is_empty() {
            say(&error, tr!("Choose the font file to import."), true);
            return;
        }
        let folder = PathBuf::from(out.text().trim());
        if folder.as_os_str().is_empty() {
            say(&error, tr!("Choose where the new font goes."), true);
            return;
        }
        let family = family.text().trim().to_owned();
        let style = style.text().trim().to_owned();
        *task.borrow_mut() = Some(BackgroundTask::start(move |cancelled| {
            loveletter_compile::import_ttf_to(
                &source,
                &folder,
                (!family.is_empty()).then_some(family.as_str()),
                (!style.is_empty()).then_some(style.as_str()),
                0,
                cancelled,
            )
        }));
        say(&error, tr!("Importing\u{2026}"), false);
        button.set_sensitive(false);
        let (task, error, button) = (task.clone(), error.clone(), button.clone());
        let (dialog, shell) = (dialog_for_apply.clone(), shell_for_apply.clone());
        gtk::glib::timeout_add_local(std::time::Duration::from_millis(50), move || {
            let polled = match task.borrow().as_ref() {
                Some(running) => running.poll(),
                // Cancelled: the Cancel button's handler already showed that.
                None => return gtk::glib::ControlFlow::Break,
            };
            let outcome = match polled {
                Polled::Running => return gtk::glib::ControlFlow::Continue,
                Polled::Done(outcome) => outcome,
                Polled::Stopped => Ok(None),
            };
            task.borrow_mut().take();
            button.set_sensitive(true);
            match outcome {
                Ok(Some(imported)) => {
                    dialog.close();
                    shell.imported_font(&imported);
                }
                Ok(None) => say(&error, tr!("Import cancelled"), false),
                Err(e) => say(
                    &error,
                    &crate::app::plain_error(tr!("Could not import the font"), &e),
                    true,
                ),
            }
            gtk::glib::ControlFlow::Break
        });
    });

    crate::app::present_named(&dialog, &shell.window);
}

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

/// Say something in the dialog's message line: a refusal in the error
/// colour, progress in plain text.
fn say(label: &gtk::Label, text: &str, error: bool) {
    if error {
        label.add_css_class("error");
    } else {
        label.remove_css_class("error");
    }
    label.set_label(text);
}
