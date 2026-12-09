//! The "Export Web Specimen" dialog: which folder to write the specimen
//! into and which styles it holds (every style of the family at first, or
//! one), then Export. It takes the same inputs that `loveletter font specimen
//! --web [--style]` takes, and it writes the same folder as the CLI, file for
//! file. When the specimen is written, an alert reports where it went and
//! offers to show it in Files.

use loveletter_ui_text::{tr, trf};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;
use loveletter_ui_ids as ids;

use crate::app::{Shell, plain_error};
use crate::identifier::{identify, identify_named};

pub fn show(shell: Rc<Shell>) {
    let Some(proposed) = shell.proposed_web_specimen_folder() else {
        shell.set_status(tr!("Open or create a font to export it."));
        return;
    };
    let styles: Vec<String> = shell
        .with_session(|s| {
            let mut names: Vec<String> = s.styles().into_iter().map(|s| s.name).collect();
            if names.is_empty() {
                names.push(s.style());
            }
            names
        })
        .unwrap_or_default();

    let form = gtk::Grid::builder()
        .row_spacing(12)
        .column_spacing(8)
        .margin_start(20)
        .margin_end(20)
        .margin_top(20)
        .margin_bottom(20)
        .build();
    let caption = gtk::Label::builder()
        .label(tr!("Folder"))
        .xalign(1.0)
        .build();
    let path = gtk::Entry::builder()
        .text(proposed.display().to_string())
        .hexpand(true)
        .activates_default(true)
        .build();
    identify_named(&path, ids::WEB_SPECIMEN_PATH, tr!("Folder"));
    let choose = button(tr!("Choose\u{2026}"), ids::WEB_SPECIMEN_CHOOSE);
    form.attach(&caption, 0, 0, 1, 1);
    form.attach(&path, 1, 0, 1, 1);
    form.attach(&choose, 2, 0, 1, 1);

    // Which styles: every style of the family, or one. A lone font has one
    // style, which the dialog shows but does not offer as a choice.
    let style_caption = gtk::Label::builder()
        .label(tr!("Style"))
        .xalign(1.0)
        .build();
    let mut titles: Vec<String> = Vec::new();
    if styles.len() > 1 {
        titles.push(ids::web_specimen_every_style(styles.len()));
    }
    titles.extend(styles.iter().cloned());
    let title_refs: Vec<&str> = titles.iter().map(String::as_str).collect();
    let style = gtk::DropDown::from_strings(&title_refs);
    style.set_hexpand(true);
    style.set_sensitive(styles.len() > 1);
    identify(&style, ids::WEB_SPECIMEN_STYLE);
    form.attach(&style_caption, 0, 1, 1, 1);
    form.attach(&style, 1, 1, 2, 1);

    // A caption next to the choice explains what the folder will hold.
    let about = gtk::Label::builder()
        .label(tr!(
            "A folder with the font files, the CSS a browser needs and a page of samples: open it in a browser to see the font as readers will."
        ))
        .wrap(true)
        .xalign(0.0)
        .css_classes(vec!["dim-label"])
        .build();
    form.attach(&about, 1, 2, 2, 1);
    let error = gtk::Label::builder()
        .label("")
        .wrap(true)
        .xalign(0.0)
        .css_classes(vec!["error"])
        .build();
    identify(&error, ids::WEB_SPECIMEN_ERROR);
    form.attach(&error, 1, 3, 2, 1);

    let cancel = button(tr!("Cancel"), ids::WEB_SPECIMEN_CANCEL);
    let run = button(tr!("Export"), ids::WEB_SPECIMEN_RUN);
    run.add_css_class("suggested-action");
    let buttons = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .halign(gtk::Align::End)
        .build();
    buttons.append(&cancel);
    buttons.append(&run);
    form.attach(&buttons, 0, 4, 3, 1);

    let dialog = adw::Dialog::builder()
        // The dialog always floats. Presented as a bottom sheet, a dialog loses
        // its accessible name, and a screen reader announces it without a name.
        .presentation_mode(adw::DialogPresentationMode::Floating)
        .title(tr!("Export Web Specimen"))
        .content_width(520)
        .build();
    identify(&dialog, ids::WEB_SPECIMEN_SHEET);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&form));
    dialog.set_child(Some(&toolbar));
    dialog.set_default_widget(Some(&run));
    dialog.set_focus(Some(&path));

    let dialog_for_cancel = dialog.clone();
    cancel.connect_clicked(move |_| {
        dialog_for_cancel.close();
    });

    let window = shell.window.clone();
    let path_for_choose = path.clone();
    choose.connect_clicked(move |_| {
        let picker = gtk::FileDialog::builder()
            .title(tr!("Export Web Specimen"))
            .build();
        let target = path_for_choose.clone();
        picker.select_folder(Some(&window), gtk::gio::Cancellable::NONE, move |result| {
            if let Ok(file) = result
                && let Some(p) = file.path()
            {
                target.set_text(&p.display().to_string());
            }
        });
    });

    let dialog_for_run = dialog.clone();
    let shell_for_run = shell.clone();
    let run_for_busy = run.clone();
    run.connect_clicked(move |_| {
        let out = PathBuf::from(path.text().as_str().trim());
        if out.as_os_str().is_empty() {
            error.set_label(tr!("Say which folder to write the specimen into."));
            return;
        }
        // The first item is every style; the others are the styles by name.
        let picked = (styles.len() > 1)
            .then(|| (style.selected() as usize).checked_sub(1))
            .flatten()
            .and_then(|i| styles.get(i).cloned());
        let rx = match shell_for_run.web_specimen_in_background(&out, picked.as_deref()) {
            Ok(rx) => rx,
            Err(e) => {
                error.set_label(&plain_error(tr!("Could not export the web specimen"), &e));
                return;
            }
        };
        // The build runs on its own thread, so the window keeps responding. The
        // dialog shows that the build is running, and the result arrives here
        // when the build is done.
        run_for_busy.set_sensitive(false);
        error.remove_css_class("error");
        error.set_label(tr!("Writing the specimen\u{2026}"));
        let dialog = dialog_for_run.clone();
        let shell = shell_for_run.clone();
        let error = error.clone();
        let run = run_for_busy.clone();
        gtk::glib::timeout_add_local(std::time::Duration::from_millis(100), move || {
            match rx.try_recv() {
                Ok(Ok(specimen)) => {
                    run.set_sensitive(true);
                    dialog.close();
                    let name = specimen
                        .dir()
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    shell.set_last_change(&ids::web_specimen_line(&name));
                    offer_to_show(&shell, specimen.page());
                    gtk::glib::ControlFlow::Break
                }
                Ok(Err(e)) => {
                    run.set_sensitive(true);
                    error.add_css_class("error");
                    error.set_label(&plain_error(tr!("Could not export the web specimen"), &e));
                    gtk::glib::ControlFlow::Break
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => gtk::glib::ControlFlow::Continue,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    run.set_sensitive(true);
                    error.set_label(tr!("The export stopped without a result."));
                    gtk::glib::ControlFlow::Break
                }
            }
        });
    });

    crate::app::present_named(&dialog, &shell.window);
}

/// Report where the specimen went, and offer to show its page in Files.
fn offer_to_show(shell: &Rc<Shell>, page: &Path) {
    let window = shell.window.clone();
    let file = gtk::gio::File::for_path(page);
    crate::alert::show(
        &shell.window,
        &crate::alert::Alert {
            id: ids::WEB_SPECIMEN_DONE,
            title: tr!("Web specimen written"),
            detail: &trf!(
                "Open {} in a browser to see the font as readers will. The page warns when its CSS spaces joined letters apart.",
                page.display()
            ),
            answers: &[
                crate::alert::Answer {
                    id: "ok",
                    caption: tr!("OK"),
                    name: ids::WEB_SPECIMEN_OK,
                },
                crate::alert::Answer {
                    id: "show",
                    caption: tr!("Show in Files"),
                    name: ids::WEB_SPECIMEN_REVEAL,
                },
            ],
            default: "show",
            close: "ok",
            destructive: None,
        },
        move |answer| {
            if answer == "show" {
                gtk::FileLauncher::new(Some(&file)).open_containing_folder(
                    Some(&window),
                    gtk::gio::Cancellable::NONE,
                    |_| {},
                );
            }
        },
    );
}

fn button(title: &str, id: &str) -> gtk::Button {
    let button = gtk::Button::builder().label(title).build();
    identify(&button, id);
    button
}

/// Where the specimen goes unless the user says otherwise: a folder next to
/// the source, named for the family and style.
pub fn proposed_folder(root: &Path, family: &str, style: &str) -> PathBuf {
    root.join(format!(
        "{}-{}-web",
        family.replace(' ', ""),
        style.replace(' ', "")
    ))
}
