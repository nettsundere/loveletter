//! The "Release for the Web" dialog (☰ › Release for the Web…). It takes the
//! inputs that `loveletter font release-web` takes: the languages as check
//! boxes, more characters, a site's pages, the folder and Slices. It runs the
//! same release off the main thread, with a progress bar and Cancel, and
//! shows the reply as a table with a row for each style. The folder that it
//! writes matches the CLI's, file for file. `loveletter_ui_ids::web_release`
//! describes what the dialog says.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;
use loveletter_compile::web_release::{self, LANGUAGES, Request, WebRelease};
use loveletter_font::{BackgroundTask, ErrorCode, FontStore, Polled};
use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;

use crate::app::{Shell, plain_error};
use crate::identifier::{identify, identify_named};

/// The dialog's controls, and the release that it runs.
struct Sheet {
    shell: Rc<Shell>,
    dialog: adw::Dialog,
    languages: Vec<(&'static str, gtk::CheckButton)>,
    characters: gtk::Entry,
    pages: gtk::Entry,
    path: gtk::Entry,
    slices: gtk::CheckButton,
    the_rest: gtk::Entry,
    /// The bar that fills as the styles are built and cut. It is in the
    /// dialog only while a release runs, in `working`, so that it leaves the
    /// accessibility tree once the release ends.
    progress: gtk::ProgressBar,
    working: gtk::Box,
    status: gtk::Label,
    /// Holds the table, which a reply replaces.
    table: gtk::Box,
    run: gtk::Button,
    cancel: gtk::Button,
    task: RefCell<Option<BackgroundTask<loveletter_font::Result<WebRelease>>>>,
}

pub fn show(shell: Rc<Shell>) {
    let Some((font, proposed)) = shell.with_session(|s| {
        let font = s.font().clone();
        let proposed = proposed_folder(s.store().root(), &font.info.family);
        (font, proposed)
    }) else {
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
    let caption = |text: &str| gtk::Label::builder().label(text).xalign(1.0).build();

    // The languages, ticked at first where the font draws them.
    let boxes = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(16)
        .build();
    let mut languages = Vec::new();
    for language in &LANGUAGES {
        let Some((_, id)) = ids::web_release::LANGUAGE_BOXES
            .iter()
            .find(|(tag, _)| *tag == language.tag)
        else {
            continue;
        };
        let check = gtk::CheckButton::with_label(ids::web_release::language_caption(language.tag));
        check.set_active(web_release::covers(&font, language));
        identify(&check, id);
        boxes.append(&check);
        languages.push((language.tag, check));
    }
    form.attach(&caption(tr!("Languages:")), 0, 0, 1, 1);
    form.attach(&boxes, 1, 0, 2, 1);

    let characters = gtk::Entry::builder()
        .hexpand(true)
        .activates_default(true)
        .placeholder_text(tr!("More characters, such as \u{2192} \u{22ef} \u{2116}"))
        .build();
    identify_named(
        &characters,
        ids::RELEASE_WEB_CHARACTERS,
        tr!("Characters to keep"),
    );
    form.attach(&caption(tr!("Characters:")), 0, 1, 1, 1);
    form.attach(&characters, 1, 1, 2, 1);

    let pages = gtk::Entry::builder()
        .hexpand(true)
        .activates_default(true)
        .placeholder_text(tr!("A site's folder or pages (optional)"))
        .build();
    identify_named(
        &pages,
        ids::RELEASE_WEB_PAGES,
        tr!("A site's pages to read characters from"),
    );
    let choose_pages = button(tr!("Choose\u{2026}"), ids::RELEASE_WEB_PAGES_CHOOSE);
    form.attach(&caption(tr!("Pages:")), 0, 2, 1, 1);
    form.attach(&pages, 1, 2, 1, 1);
    form.attach(&choose_pages, 2, 2, 1, 1);

    let path = gtk::Entry::builder()
        .text(proposed.display().to_string())
        .hexpand(true)
        .activates_default(true)
        .build();
    identify_named(&path, ids::RELEASE_WEB_PATH, tr!("Folder"));
    let choose_path = button(tr!("Choose\u{2026}"), ids::RELEASE_WEB_CHOOSE);
    form.attach(&caption(tr!("Folder:")), 0, 3, 1, 1);
    form.attach(&path, 1, 3, 1, 1);
    form.attach(&choose_path, 2, 3, 1, 1);

    let the_rest = gtk::Entry::builder()
        .hexpand(true)
        .activates_default(true)
        .placeholder_text(tr!("A word such as rest (optional)"))
        .build();
    identify_named(
        &the_rest,
        ids::RELEASE_WEB_THE_REST,
        tr!("The word for the face of the other characters"),
    );
    form.attach(&caption(tr!("Other characters:")), 0, 4, 1, 1);
    form.attach(&the_rest, 1, 4, 2, 1);
    form.attach(&dim(ids::web_release::the_rest_about()), 1, 5, 2, 1);

    let slices = gtk::CheckButton::with_label(tr!("Split Han characters into slices"));
    identify(&slices, ids::RELEASE_WEB_SLICES);
    form.attach(&slices, 1, 6, 2, 1);
    form.attach(&dim(ids::web_release::slices_about()), 1, 7, 2, 1);
    form.attach(&dim(ids::web_release::about()), 1, 8, 2, 1);

    let table = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .build();
    table.append(&results(None));
    form.attach(&table, 0, 9, 3, 1);

    let progress = gtk::ProgressBar::new();
    identify(&progress, ids::RELEASE_WEB_PROGRESS);
    let working = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .build();
    form.attach(&working, 0, 10, 3, 1);
    let status = gtk::Label::builder()
        .label("")
        .wrap(true)
        .xalign(0.0)
        .css_classes(vec!["dim-label"])
        .build();
    identify(&status, ids::RELEASE_WEB_STATUS);
    form.attach(&status, 0, 11, 3, 1);

    // GNOME's order: Cancel on the left, the action on the right.
    let cancel = button(tr!("Cancel"), ids::RELEASE_WEB_CANCEL);
    let run = button(tr!("Release"), ids::RELEASE_WEB_RUN);
    run.add_css_class("suggested-action");
    let buttons = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .halign(gtk::Align::End)
        .build();
    buttons.append(&cancel);
    buttons.append(&run);
    form.attach(&buttons, 0, 12, 3, 1);

    let dialog = adw::Dialog::builder()
        // The dialog always floats. Presented as a bottom sheet, a dialog loses
        // its accessible name, and a screen reader announces it without a name.
        .presentation_mode(adw::DialogPresentationMode::Floating)
        .title(tr!("Release for the Web"))
        .content_width(640)
        .build();
    identify(&dialog, ids::RELEASE_WEB_SHEET);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    let scroller = gtk::ScrolledWindow::builder()
        .child(&form)
        .propagate_natural_height(true)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .build();
    toolbar.set_content(Some(&scroller));
    dialog.set_child(Some(&toolbar));
    dialog.set_default_widget(Some(&run));
    dialog.set_focus(Some(&characters));

    let sheet = Rc::new(Sheet {
        shell: shell.clone(),
        dialog: dialog.clone(),
        languages,
        characters,
        pages,
        path,
        slices,
        the_rest,
        progress,
        working,
        status,
        table,
        run,
        cancel,
        task: RefCell::new(None),
    });
    sheet.follow_inputs();

    for (_, check) in &sheet.languages {
        let s = Rc::downgrade(&sheet);
        check.connect_toggled(move |_| {
            if let Some(s) = s.upgrade() {
                s.follow_inputs();
            }
        });
    }
    for entry in [&sheet.characters, &sheet.pages, &sheet.path] {
        let s = Rc::downgrade(&sheet);
        entry.connect_changed(move |_| {
            if let Some(s) = s.upgrade() {
                s.follow_inputs();
            }
        });
    }
    let s = Rc::downgrade(&sheet);
    choose_pages.connect_clicked(move |_| {
        if let Some(s) = s.upgrade() {
            s.choose(true);
        }
    });
    let s = Rc::downgrade(&sheet);
    choose_path.connect_clicked(move |_| {
        if let Some(s) = s.upgrade() {
            s.choose(false);
        }
    });
    let s = Rc::downgrade(&sheet);
    sheet.run.connect_clicked(move |_| {
        if let Some(s) = s.upgrade() {
            Sheet::start(&s);
        }
    });
    let s = Rc::downgrade(&sheet);
    sheet.cancel.connect_clicked(move |_| {
        if let Some(s) = s.upgrade()
            && !s.stop()
        {
            s.dialog.close();
        }
    });
    // The dialog owns the sheet until it closes. Closing it while a release
    // runs stops the release.
    let keep = RefCell::new(Some(sheet.clone()));
    dialog.connect_closed(move |_| {
        if let Some(s) = keep.borrow_mut().take() {
            s.stop();
        }
    });

    crate::app::present_named(&dialog, &shell.window);
}

impl Sheet {
    /// What the dialog asks for, as `font release-web` takes it.
    fn request(&self) -> Request {
        let pages = self.pages.text().trim().to_owned();
        Request {
            languages: self
                .languages
                .iter()
                .filter(|(_, check)| check.is_active())
                .map(|(tag, _)| (*tag).to_owned())
                .collect(),
            characters: self.characters.text().to_string(),
            characters_from: if pages.is_empty() {
                Vec::new()
            } else {
                vec![PathBuf::from(pages)]
            },
            slices: self.slices.is_active(),
            // A word in the field asks for the rest face, as `--the-rest`
            // does; an empty field asks for none.
            the_rest: Some(self.the_rest.text().trim().to_owned()).filter(|tag| !tag.is_empty()),
            // The source line is worked out by the release command from the
            // session's newest change.
        }
    }

    fn out(&self) -> PathBuf {
        PathBuf::from(self.path.text().trim())
    }

    fn running(&self) -> bool {
        self.task.borrow().is_some()
    }

    /// Release is offered only when the dialog asks for some character and
    /// names a folder, and no release runs; the status line says what is
    /// missing.
    fn follow_inputs(&self) {
        if self.running() {
            return;
        }
        let request = self.request();
        let asked = !request.languages.is_empty()
            || !request.characters.trim().is_empty()
            || !request.characters_from.is_empty();
        let folder = !self.out().as_os_str().is_empty();
        self.run.set_sensitive(asked && folder);
        let hint = if !asked {
            ids::web_release::nothing_asked_line()
        } else if !folder {
            ids::web_release::no_folder_line()
        } else {
            ""
        };
        let showing = self.status.label();
        if !hint.is_empty()
            || showing == ids::web_release::nothing_asked_line()
            || showing == ids::web_release::no_folder_line()
        {
            self.say(hint, false);
        }
    }

    /// Choose…: the platform's file chooser picks the folder to write into,
    /// or (`pages`) the site's folder to read characters from.
    fn choose(&self, pages: bool) {
        let picker = gtk::FileDialog::builder()
            .title(tr!("Release for the Web"))
            .build();
        let target = if pages {
            self.pages.clone()
        } else {
            self.path.clone()
        };
        picker.select_folder(
            Some(&self.shell.window),
            gtk::gio::Cancellable::NONE,
            move |result| {
                if let Ok(file) = result
                    && let Some(p) = file.path()
                {
                    target.set_text(&p.display().to_string());
                }
            },
        );
    }

    /// Release: exactly what `loveletter font release-web` does, off the main
    /// thread, so that the window keeps responding.
    fn start(this: &Rc<Self>) {
        if this.running() {
            return;
        }
        // Never release a font that is older than the one on disk.
        this.shell.reload_now();
        let Some((store, font)) = this
            .shell
            .with_session(|s| (s.store().clone(), s.font().clone()))
        else {
            return;
        };
        let request = this.request();
        let out = this.out();
        // The release keeps every core busy for minutes, so it runs on a
        // pool of its own: the window's own work never waits behind it.
        *this.task.borrow_mut() = Some(BackgroundTask::start_answering(move |cancelled| {
            loveletter_font::background::apart(|| {
                web_release::release_web(&store, &font, &request, &out, cancelled)
            })
        }));
        this.set_busy(true);
        this.say(ids::web_release::starting_line(), false);
        let s = Rc::downgrade(this);
        gtk::glib::timeout_add_local(Duration::from_millis(100), move || match s.upgrade() {
            Some(s) if s.poll() => gtk::glib::ControlFlow::Continue,
            _ => gtk::glib::ControlFlow::Break,
        });
    }

    /// Cancel: ask a running release to stop. It stops at its next step and
    /// writes nothing; the dialog says so once it has. Returns whether a
    /// release was running.
    fn stop(&self) -> bool {
        match self.task.borrow().as_ref() {
            Some(task) => {
                task.cancel();
                self.cancel.set_sensitive(false);
                true
            }
            None => false,
        }
    }

    /// The timer's work: show the step that the release is on, and the reply
    /// once it is written. Returns whether the release still runs.
    fn poll(&self) -> bool {
        let polled = match self.task.borrow().as_ref() {
            Some(task) => task.poll(),
            None => return false,
        };
        match polled {
            Polled::Running => {
                if let Some(p) =
                    loveletter_font::progress::current().filter(|p| p.what == web_release::PROGRESS)
                {
                    self.progress
                        .set_fraction(p.done as f64 / p.of.max(1) as f64);
                    self.say(
                        &ids::web_release::progress_line(p.done, p.of, &p.detail),
                        false,
                    );
                }
                true
            }
            Polled::Done(result) => {
                self.task.borrow_mut().take();
                self.set_busy(false);
                match result {
                    Ok(reply) => self.show_reply(&reply),
                    Err(e) if e.code == ErrorCode::Stopped => {
                        self.say(ids::web_release::stopped_line(), false)
                    }
                    Err(e) => self.say(
                        &plain_error(tr!("Could not release the family for the web"), &e),
                        true,
                    ),
                }
                false
            }
            Polled::Stopped => {
                self.task.borrow_mut().take();
                self.set_busy(false);
                self.say(ids::web_release::stopped_line(), false);
                false
            }
        }
    }

    /// Fill the table with the reply, and say where the files went.
    fn show_reply(&self, reply: &WebRelease) {
        let value = serde_json::to_value(reply).unwrap_or_default();
        while let Some(child) = self.table.first_child() {
            self.table.remove(&child);
        }
        self.table.append(&results(Some(&value)));
        self.say(
            &ids::web_release::done_line(reply.styles.len(), &reply.dir),
            false,
        );
        self.cancel.set_label(tr!("Done"));
        let name = Path::new(&reply.dir)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.shell
            .set_last_change(&ids::web_release::last_change_line(&name));
    }

    /// While the release runs, the inputs and Release wait, the progress bar
    /// shows, and Cancel stops the release.
    fn set_busy(&self, busy: bool) {
        self.run.set_sensitive(!busy);
        self.cancel.set_sensitive(true);
        self.progress.set_fraction(0.0);
        if busy && self.progress.parent().is_none() {
            self.working.append(&self.progress);
        } else if !busy && self.progress.parent().is_some() {
            self.working.remove(&self.progress);
        }
        for (_, check) in &self.languages {
            check.set_sensitive(!busy);
        }
        for entry in [&self.characters, &self.pages, &self.path, &self.the_rest] {
            entry.set_sensitive(!busy);
        }
        self.slices.set_sensitive(!busy);
        if busy {
            self.cancel.set_label(tr!("Cancel"));
        } else {
            self.follow_inputs();
        }
    }

    /// Show `text` on the status line, marked as an error when it is one.
    fn say(&self, text: &str, error: bool) {
        if error {
            self.status.add_css_class("error");
            self.status.remove_css_class("dim-label");
        } else {
            self.status.remove_css_class("error");
            self.status.add_css_class("dim-label");
        }
        self.status.set_label(text);
    }
}

/// The table of a reply, or an empty one before the first release.
fn results(reply: Option<&serde_json::Value>) -> gtk::Widget {
    let columns: Vec<String> = ids::web_release::columns()
        .iter()
        .map(|c| (*c).to_owned())
        .collect();
    let (rows, value) = match reply {
        Some(reply) => (
            ids::web_release::rows(reply)
                .into_iter()
                .map(|r| r.to_vec())
                .collect(),
            ids::web_release::table_value(reply),
        ),
        None => (Vec::new(), String::new()),
    };
    crate::command_sheet::described_table(
        ids::RELEASE_WEB_TABLE,
        tr!("Each style for the web"),
        &columns,
        &rows,
        Some(&value),
    )
}

fn dim(text: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .wrap(true)
        .xalign(0.0)
        .css_classes(vec!["dim-label"])
        .build()
}

fn button(title: &str, id: &str) -> gtk::Button {
    let button = gtk::Button::builder().label(title).build();
    identify(&button, id);
    button
}

/// Where the web release goes unless the person chooses otherwise: a folder
/// beside the source, named after the family (`sea-of-love-web`).
pub fn proposed_folder(root: &Path, family: &str) -> PathBuf {
    let words: Vec<String> = family
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect();
    let name = if words.is_empty() {
        "family".to_owned()
    } else {
        words.join("-")
    };
    root.join(format!("{name}-web"))
}
