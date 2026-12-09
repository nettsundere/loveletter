//! The "Export" dialog: where to write the font and as what (TrueType, or
//! a WOFF2 or WOFF web font made from it), then Export. It takes the same
//! inputs that `loveletter font build --out --budget` takes. It reads the
//! format off the file's extension, as the command does. After the export,
//! the dialog reports how big the file is. Over the budget, it also names the
//! feature that made the file so big, as `font build` replies under `size`.

use loveletter_ui_text::tr;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;
use loveletter_compile::export::{ExportFormat, FORMATS};
use loveletter_ui_ids as ids;

use crate::app::{Shell, plain_error};
use crate::identifier::{identify, identify_named};

pub fn show(shell: Rc<Shell>) {
    let Some(proposed) = shell.proposed_export_path() else {
        shell.set_status(tr!("Open or create a font to export it."));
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
    let caption = gtk::Label::builder()
        .label(tr!("Save as"))
        .xalign(1.0)
        .build();
    let path = gtk::Entry::builder()
        .text(proposed.display().to_string())
        .hexpand(true)
        .activates_default(true)
        .build();
    identify_named(&path, ids::EXPORT_PATH, tr!("Save as"));
    let choose = button(tr!("Choose\u{2026}"), ids::EXPORT_CHOOSE);
    form.attach(&caption, 0, 0, 1, 1);
    form.attach(&path, 1, 0, 1, 1);
    form.attach(&choose, 2, 0, 1, 1);
    // What the file is: the TrueType, or a web font made from it. The menu
    // shows the path's format. When the person picks a format, the menu gives
    // the path its extension.
    let format_caption = gtk::Label::builder()
        .label(tr!("Format:"))
        .xalign(1.0)
        .build();
    let format = gtk::DropDown::from_strings(&ids::export_format_titles());
    format.set_hexpand(true);
    // GTK names a drop-down by the item that it shows.
    identify(&format, ids::EXPORT_FORMAT);
    let format_of = |path: &gtk::Entry| {
        let picked = ExportFormat::of_path(Path::new(path.text().as_str().trim()));
        FORMATS.iter().position(|f| *f == picked).unwrap_or(0) as u32
    };
    format.set_selected(format_of(&path));
    let path_for_format = path.clone();
    format.connect_selected_notify(move |format| {
        let Some(picked) = FORMATS.get(format.selected() as usize) else {
            return;
        };
        let now = PathBuf::from(path_for_format.text().as_str().trim());
        if now.as_os_str().is_empty() {
            return;
        }
        let then = picked.applied_to(&now);
        if then != now {
            path_for_format.set_text(&then.display().to_string());
        }
    });
    let format_for_path = format.clone();
    path.connect_changed(move |path| {
        let shown = format_of(path);
        if format_for_path.selected() != shown {
            format_for_path.set_selected(shown);
        }
    });
    form.attach(&format_caption, 0, 1, 1, 1);
    form.attach(&format, 1, 1, 2, 1);

    let error = gtk::Label::builder()
        .label("")
        .wrap(true)
        .xalign(0.0)
        .css_classes(vec!["error"])
        .build();
    identify(&error, ids::EXPORT_ERROR);
    let variable = gtk::CheckButton::with_label(tr!("Variable font from every master"));
    identify(&variable, ids::EXPORT_VARIABLE);
    form.attach(&variable, 1, 2, 2, 1);
    // The largest file size that the dialog accepts without a warning.
    let budget_caption = gtk::Label::builder()
        .label(tr!("Size budget:"))
        .xalign(1.0)
        .build();
    let budget = gtk::Entry::builder()
        .text(ids::export_budget_default())
        .width_chars(10)
        .halign(gtk::Align::Start)
        .activates_default(true)
        .build();
    identify_named(&budget, ids::EXPORT_BUDGET, tr!("Size budget:"));
    form.attach(&budget_caption, 0, 3, 1, 1);
    form.attach(&budget, 1, 3, 2, 1);
    // The built file's size, and over the budget, what made it so big.
    let size = gtk::Label::builder()
        .label("")
        .wrap(true)
        .xalign(0.0)
        .selectable(true)
        .build();
    identify(&size, ids::EXPORT_SIZE);
    form.attach(&size, 1, 4, 2, 1);
    form.attach(&error, 1, 5, 2, 1);

    let cancel = button(tr!("Cancel"), ids::EXPORT_CANCEL);
    let run = button(tr!("Export"), ids::EXPORT_RUN);
    run.add_css_class("suggested-action");
    let buttons = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .halign(gtk::Align::End)
        .build();
    buttons.append(&cancel);
    buttons.append(&run);
    form.attach(&buttons, 0, 6, 3, 1);

    let dialog = adw::Dialog::builder()
        // The dialog always floats. Presented as a bottom sheet, a dialog loses
        // its accessible name, and a screen reader announces it without a name.
        .presentation_mode(adw::DialogPresentationMode::Floating)
        .title(tr!("Export Font"))
        .content_width(480)
        .build();
    identify(&dialog, ids::EXPORT_SHEET);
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
        let picker = gtk::FileDialog::builder().title(tr!("Export Font")).build();
        if let Some(name) = PathBuf::from(path_for_choose.text().as_str()).file_name() {
            picker.set_initial_name(Some(&name.to_string_lossy()));
        }
        let target = path_for_choose.clone();
        picker.save(Some(&window), gtk::gio::Cancellable::NONE, move |result| {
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
    let cancel_for_run = cancel.clone();
    run.connect_clicked(move |_| {
        let out = PathBuf::from(path.text().as_str().trim());
        if out.as_os_str().is_empty() {
            error.set_label(tr!("Say where to write the font."));
            return;
        }
        let Ok(budget) = loveletter_compile::size_budget::parse_size(budget.text().as_str()) else {
            error.add_css_class("error");
            error.set_label(tr!("The size budget must be a size, such as 500 KB."));
            return;
        };
        let rx = match shell_for_run.export_in_background(&out, variable.is_active(), budget) {
            Ok(rx) => rx,
            Err(e) => {
                error.set_label(&plain_error(tr!("Could not export the font"), &e));
                return;
            }
        };
        // The build runs on its own thread, so the window keeps responding. The
        // dialog shows that the build is running, and the result arrives here
        // when the build is done.
        run_for_busy.set_sensitive(false);
        error.remove_css_class("error");
        error.set_label(tr!("Exporting\u{2026}"));
        let dialog = dialog_for_run.clone();
        let shell = shell_for_run.clone();
        let error = error.clone();
        let run = run_for_busy.clone();
        let size = size.clone();
        let cancel = cancel_for_run.clone();
        gtk::glib::timeout_add_local(std::time::Duration::from_millis(100), move || {
            match rx.try_recv() {
                Ok(Ok(exported)) => {
                    run.set_sensitive(true);
                    let report = &exported.size;
                    let cause = report.cause.as_deref().and_then(|cause| {
                        let f = report.features.iter().find(|f| f.feature == cause)?;
                        Some((f.feature.as_str(), f.bytes, f.glyphs, f.share))
                    });
                    let mut said = ids::export_said(
                        &exported.name,
                        exported.web,
                        report.bytes,
                        report.budget,
                        report.over_budget,
                        cause,
                    );
                    if let Some(first) = exported.installed.first() {
                        said = format!(
                            "{said} {}",
                            ids::export_installed_older_line(
                                &first.family,
                                &first.style,
                                &first.path,
                                &first.version,
                                first.built.as_deref(),
                                exported.installed.len() - 1,
                            )
                        );
                    }
                    // When the file is over the budget, or an older installed
                    // copy shadows it, the dialog stays open with the warning.
                    // The person then reads it where they already look.
                    // Otherwise the dialog closes, and the status line shows
                    // the size.
                    if report.over_budget || !exported.installed.is_empty() {
                        error.set_label("");
                        size.add_css_class("warning");
                        size.set_label(&said);
                        cancel.set_label(tr!("Close"));
                    } else {
                        dialog.close();
                        shell.set_status(&said);
                    }
                    shell.set_last_change(&exported.line);
                    gtk::glib::ControlFlow::Break
                }
                Ok(Err(e)) => {
                    run.set_sensitive(true);
                    error.add_css_class("error");
                    error.set_label(&plain_error(tr!("Could not export the font"), &e));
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

fn button(title: &str, id: &str) -> gtk::Button {
    let button = gtk::Button::builder().label(title).build();
    identify(&button, id);
    button
}

/// Where an exported font goes unless the user says otherwise: TrueType.
pub fn proposed_path(root: &Path, family: &str, style: &str) -> PathBuf {
    root.join(format!(
        "{}-{}.ttf",
        family.replace(' ', ""),
        style.replace(' ', "")
    ))
}
