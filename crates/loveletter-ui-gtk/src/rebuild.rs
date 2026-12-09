//! The "Rebuild" dialog. It replays the font's recorded changes onto a new
//! base, as `loveletter font rebuild --onto <template|font> --from <id>` does.
//! Onto names a template (the font's own template comes first) or another
//! font. From names the first change to replay. After every choice, the dialog
//! works out the dry run again off the main thread. It lists what happens to
//! each change before anything is written. Apply makes the rebuild one undo
//! step in the font that changes, and Cancel leaves everything as it was.

use loveletter_font::rebuild::{self, Outcome, Rebuilt};
use loveletter_font::{BackgroundTask, Error, ErrorCode, FontStore, Polled, Session};
use loveletter_format::{SessionPlace, UfoStore};
use loveletter_ui_text::tr;
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gtk::accessible::Property;
use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;
use loveletter_ui_ids as ids;

use crate::app::{Shell, plain_error};
use crate::identifier::{identify, identify_named};

/// The base that the rebuild replays the changes onto.
#[derive(Debug, Clone)]
enum Onto {
    Template(String),
    Font(PathBuf),
}

/// A dry run that has been worked out: the rebuild, the name of the base
/// that it replays onto, and the font that it changes (`None`: the open font
/// itself).
#[derive(Debug)]
struct Planned {
    rebuilt: Rebuilt,
    onto: String,
    label: String,
    target: Option<PathBuf>,
}

/// The open font's history at the moment a dry run started: the change on
/// top, the change that Redo would make again, and the undo position. Apply
/// writes a dry run only when the font is still in that state. The stamp is
/// read from the ends of the history, so it costs nothing however long the
/// history is.
type Stamp = Option<(Option<u64>, Option<u64>, u64)>;

/// The applied changes as the From list shows them, `(id, summary)`, oldest first.
type Recipe = Vec<(u64, String)>;

type Task = BackgroundTask<loveletter_font::Result<Planned>>;

struct Sheet {
    shell: Rc<Shell>,
    place: SessionPlace,
    actor: String,
    /// The templates that the Onto list shows, in its order; Another font comes after them.
    templates: Vec<String>,
    /// The changes that the From list shows after its first entry, oldest
    /// first. They fill in once the history is read off the main thread.
    from_ids: RefCell<Vec<u64>>,
    from_names: gtk::StringList,
    dialog: adw::Dialog,
    onto: gtk::DropDown,
    font: gtk::Entry,
    choose: gtk::Button,
    from: gtk::DropDown,
    summary: gtk::Label,
    rows: gtk::ListBox,
    apply: gtk::Button,
    /// Raised by every choice, so that the dialog drops a dry run of an older choice.
    generation: Cell<u64>,
    task: RefCell<Option<Task>>,
    planned: RefCell<Option<(Planned, Stamp)>>,
}

pub fn show(shell: Rc<Shell>) {
    // The history is read off the main thread, because reading it whole
    // takes seconds on a font of a thousand changes. From fills once it arrives.
    let Some((own_template, place, actor)) =
        shell.with_session(|s| (s.font().template.clone(), s.place(), s.actor().to_owned()))
    else {
        shell.set_status(tr!("Open or create a font to rebuild it."));
        return;
    };
    let mut templates: Vec<String> = loveletter_font::template::summaries()
        .map(|all| all.into_iter().map(|t| t.name).collect())
        .unwrap_or_else(|_| {
            loveletter_font::template::NAMES
                .iter()
                .map(|n| (*n).to_owned())
                .collect()
        });
    if let Some(own) = templates.iter().position(|t| *t == own_template) {
        let own = templates.remove(own);
        templates.insert(0, own);
    }

    let form = gtk::Grid::builder()
        .row_spacing(12)
        .column_spacing(8)
        .build();
    let caption = |title: &str, row: i32| {
        let label = gtk::Label::builder().label(title).xalign(1.0).build();
        form.attach(&label, 0, row, 1, 1);
    };

    let mut onto_titles: Vec<&str> = templates.iter().map(String::as_str).collect();
    onto_titles.push(ids::rebuild_onto_font());
    let onto = gtk::DropDown::from_strings(&onto_titles);
    onto.set_hexpand(true);
    identify(&onto, ids::REBUILD_ONTO);
    caption(tr!("Onto"), 0);
    form.attach(&onto, 1, 0, 2, 1);

    let font = gtk::Entry::builder()
        .placeholder_text(tr!(
            "Path to a .designspace, a .ufo or a folder holding one"
        ))
        .hexpand(true)
        .sensitive(false)
        .build();
    identify_named(&font, ids::REBUILD_ONTO_FONT, tr!("Font"));
    let choose = gtk::Button::builder()
        .label(tr!("Choose\u{2026}"))
        .sensitive(false)
        .build();
    identify(&choose, ids::REBUILD_CHOOSE_FONT);
    caption(tr!("Font"), 1);
    form.attach(&font, 1, 1, 1, 1);
    form.attach(&choose, 2, 1, 1, 1);

    let from_names = gtk::StringList::new(&[ids::rebuild_from_first()]);
    let from = gtk::DropDown::new(Some(from_names.clone()), gtk::Expression::NONE);
    from.set_hexpand(true);
    // From waits for the history, which is read off the main thread.
    from.set_sensitive(false);
    identify(&from, ids::REBUILD_FROM);
    caption(tr!("From change"), 2);
    form.attach(&from, 1, 2, 2, 1);

    let summary = gtk::Label::builder()
        .label(ids::rebuild_working_line())
        .xalign(0.0)
        .wrap(true)
        .selectable(true)
        .build();
    identify(&summary, ids::REBUILD_SUMMARY);

    let rows = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .css_classes(vec!["boxed-list"])
        .build();
    identify_named(&rows, ids::REBUILD_ROWS, tr!("What the rebuild would do"));
    let scrolled = gtk::ScrolledWindow::builder()
        .child(&rows)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .min_content_height(220)
        .vexpand(true)
        .build();
    // With no row to take the focus, the pane takes it; it then reads as
    // the list that it holds.
    crate::identifier::name_pane(&scrolled, tr!("What the rebuild would do"));

    let cancel = button(tr!("Cancel"), ids::REBUILD_CANCEL);
    let apply = button(tr!("Apply"), ids::REBUILD_APPLY);
    apply.add_css_class("suggested-action");
    apply.set_sensitive(false);
    let buttons = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .halign(gtk::Align::End)
        .build();
    buttons.append(&cancel);
    buttons.append(&apply);

    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(12)
        .margin_start(20)
        .margin_end(20)
        .margin_top(20)
        .margin_bottom(20)
        .build();
    content.append(&form);
    content.append(&summary);
    content.append(&scrolled);
    content.append(&buttons);

    let dialog = adw::Dialog::builder()
        // Always floating: when presented as a bottom sheet, a dialog loses
        // its accessible name, and a screen reader announces an unnamed dialog.
        .presentation_mode(adw::DialogPresentationMode::Floating)
        .title(tr!("Rebuild"))
        .content_width(640)
        .content_height(520)
        .build();
    identify(&dialog, ids::REBUILD_SHEET);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&content));
    dialog.set_child(Some(&toolbar));
    dialog.set_default_widget(Some(&apply));
    dialog.set_focus(Some(&onto));

    let sheet = Rc::new(Sheet {
        shell: shell.clone(),
        place,
        actor,
        templates,
        from_ids: RefCell::new(Vec::new()),
        from_names,
        dialog: dialog.clone(),
        onto: onto.clone(),
        font: font.clone(),
        choose: choose.clone(),
        from: from.clone(),
        summary,
        rows,
        apply: apply.clone(),
        generation: Cell::new(0),
        task: RefCell::new(None),
        planned: RefCell::new(None),
    });

    let s = sheet.clone();
    onto.connect_selected_notify(move |_| {
        let another = s.onto_font_chosen();
        s.font.set_sensitive(another);
        s.choose.set_sensitive(another);
        if another {
            s.font.grab_focus();
        }
        s.changed();
    });
    let s = sheet.clone();
    font.connect_changed(move |_| s.changed());
    let s = sheet.clone();
    from.connect_selected_notify(move |_| s.changed());
    let s = sheet.clone();
    choose.connect_clicked(move |_| {
        let picker = gtk::FileDialog::builder()
            .title(tr!("Choose the font to rebuild onto"))
            .build();
        let target = s.font.clone();
        picker.select_folder(
            Some(&s.shell.window),
            gtk::gio::Cancellable::NONE,
            move |result| {
                if let Ok(file) = result
                    && let Some(p) = file.path()
                {
                    target.set_text(&p.display().to_string());
                }
            },
        );
    });
    let s = sheet.clone();
    apply.connect_clicked(move |_| s.apply());
    let dialog_for_cancel = dialog.clone();
    cancel.connect_clicked(move |_| {
        dialog_for_cancel.close();
    });
    let s = sheet.clone();
    dialog.connect_closed(move |_| s.stop());

    sheet.read_recipe();
    sheet.changed();
    crate::app::present_named(&dialog, &shell.window);
}

impl Sheet {
    fn onto_font_chosen(&self) -> bool {
        self.onto.selected() as usize >= self.templates.len()
    }

    /// The open font's history as it stands now.
    fn stamp(&self) -> Stamp {
        self.shell
            .with_session(|s| {
                s.next_undo_redo()
                    .ok()
                    .map(|(undo, redo)| (undo.map(|e| e.id), redo.map(|e| e.id), s.cursor()))
            })
            .flatten()
    }

    /// Read the applied changes off the main thread; a timer fills From
    /// once they arrive. When the history cannot be read, the list offers no
    /// changes to start from, and the dry run reports why.
    fn read_recipe(self: &Rc<Self>) {
        let place = self.place.clone();
        let reading = BackgroundTask::start(move |_| -> loveletter_font::Result<Recipe> {
            let session = place.open()?;
            Ok(rebuild::recipe(&session)?
                .into_iter()
                .map(|e| (e.id, e.summary))
                .collect())
        });
        let sheet = Rc::downgrade(self);
        gtk::glib::timeout_add_local(std::time::Duration::from_millis(100), move || {
            let Some(sheet) = sheet.upgrade() else {
                return gtk::glib::ControlFlow::Break;
            };
            let recipe = match reading.poll() {
                Polled::Running => return gtk::glib::ControlFlow::Continue,
                Polled::Done(recipe) => recipe.unwrap_or_default(),
                Polled::Stopped => Vec::new(),
            };
            let titles: Vec<String> = recipe
                .iter()
                .map(|(id, summary)| format!("#{id} {summary}"))
                .collect();
            let refs: Vec<&str> = titles.iter().map(String::as_str).collect();
            sheet.from_names.splice(1, 0, &refs);
            *sheet.from_ids.borrow_mut() = recipe.into_iter().map(|(id, _)| id).collect();
            sheet.from.set_sensitive(true);
            gtk::glib::ControlFlow::Break
        });
    }

    /// Cancel the dry run under way, and the dry run of any older choice.
    fn stop(&self) {
        self.generation.set(self.generation.get() + 1);
        if let Some(running) = self.task.borrow_mut().take() {
            running.cancel();
        }
        self.planned.borrow_mut().take();
    }

    /// A choice changed: report that the dry run is being worked out, and
    /// work it out once the choice settles. A typed path settles when the
    /// keys pause.
    fn changed(self: &Rc<Self>) {
        self.stop();
        let generation = self.generation.get();
        self.apply.set_sensitive(false);
        while let Some(child) = self.rows.first_child() {
            self.rows.remove(&child);
        }
        self.rows.update_property(&[Property::Description("")]);
        let onto = if self.onto_font_chosen() {
            let path = self.font.text().trim().to_owned();
            if path.is_empty() {
                // There is nothing to work out until a font is named; the
                // field's placeholder tells the person what to enter.
                self.say("", false);
                return;
            }
            Onto::Font(PathBuf::from(path))
        } else {
            match self.templates.get(self.onto.selected() as usize) {
                Some(name) => Onto::Template(name.clone()),
                None => return,
            }
        };
        let from = match self.from.selected() as usize {
            0 => None,
            i => self.from_ids.borrow().get(i - 1).copied(),
        };
        self.say(ids::rebuild_working_line(), false);
        let sheet = self.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(250), move || {
            if sheet.generation.get() == generation {
                sheet.start(generation, onto, from);
            }
        });
    }

    /// Work out the dry run off the main thread; a timer collects the result.
    fn start(self: &Rc<Self>, generation: u64, onto: Onto, from: Option<u64>) {
        let stamp = self.stamp();
        let place = self.place.clone();
        *self.task.borrow_mut() = Some(BackgroundTask::start_apart(move |_| {
            plan(&place, &onto, from)
        }));
        let sheet = self.clone();
        gtk::glib::timeout_add_local(std::time::Duration::from_millis(100), move || {
            if sheet.generation.get() != generation {
                return gtk::glib::ControlFlow::Break;
            }
            let polled = match sheet.task.borrow().as_ref() {
                Some(running) => running.poll(),
                None => return gtk::glib::ControlFlow::Break,
            };
            let outcome = match polled {
                Polled::Running => {
                    // The replay reports which change of how many it is on.
                    if let Some(p) = loveletter_font::progress::current() {
                        sheet.say(&ids::rebuild_progress_line(p.done, p.of), false);
                    }
                    return gtk::glib::ControlFlow::Continue;
                }
                Polled::Done(outcome) => outcome,
                Polled::Stopped => return gtk::glib::ControlFlow::Break,
            };
            sheet.task.borrow_mut().take();
            match outcome {
                Ok(planned) => sheet.show_planned(planned, stamp),
                Err(e) => sheet.say(&plain_error(tr!("Could not rebuild the font"), &e), true),
            }
            gtk::glib::ControlFlow::Break
        });
    }

    /// Show the dry run's counts and its rows, each change with what happens
    /// to it. Apply becomes available once there is something to write.
    fn show_planned(&self, planned: Planned, stamp: Stamp) {
        let rebuilt = &planned.rebuilt;
        self.say(
            &ids::rebuild_counts_line(
                rebuilt.applied.len(),
                rebuilt.changed.len(),
                rebuilt.skipped.len(),
            ),
            false,
        );
        let lines: Vec<String> = rebuilt
            .rows()
            .into_iter()
            .map(|(outcome, entry)| {
                let word = match outcome {
                    Outcome::Applied => "applied",
                    Outcome::Changed => "changed",
                    Outcome::Skipped => "skipped",
                };
                ids::rebuild_row_line(entry.id, &entry.summary, word, entry.how.as_deref())
            })
            .collect();
        for (i, line) in lines.iter().enumerate() {
            let label = gtk::Label::builder()
                .label(line)
                .xalign(0.0)
                .wrap(true)
                .margin_start(8)
                .margin_end(8)
                .margin_top(6)
                .margin_bottom(6)
                .build();
            let row = gtk::ListBoxRow::builder()
                .child(&label)
                .activatable(false)
                .build();
            // A row of a list is not named by the text that it holds, so the
            // line is its name.
            identify(&row, &ids::rebuild_row(i));
            row.update_property(&[Property::Label(line)]);
            self.rows.append(&row);
        }
        self.rows
            .update_property(&[Property::Description(&lines.join("\n"))]);
        self.apply.set_sensitive(rebuilt.op.is_some());
        *self.planned.borrow_mut() = Some((planned, stamp));
    }

    /// Show in the summary what the dialog is doing, or what went wrong.
    fn say(&self, text: &str, error: bool) {
        if error {
            self.summary.add_css_class("error");
        } else {
            self.summary.remove_css_class("error");
        }
        self.summary.set_label(text);
    }

    /// Write the dry run as one undo step. The write runs off the main thread
    /// in a session of its own, because a rebuild draws every glyph again and
    /// takes seconds on a whole font. Meanwhile the dialog reports the write,
    /// and the window keeps responding. The window follows the write as it
    /// follows any other, and the dialog closes once the write is done. If
    /// the font has changed since the dry run, the dialog works out the dry
    /// run again instead, so Apply never writes a plan made for another font.
    fn apply(self: &Rc<Self>) {
        let Some((planned, stamp)) = self.planned.borrow_mut().take() else {
            return;
        };
        if planned.target.is_none() && stamp != self.stamp() {
            self.changed();
            return;
        }
        self.say(&ids::writing_font_line(), false);
        self.apply.set_sensitive(false);
        self.onto.set_sensitive(false);
        self.from.set_sensitive(false);
        let actor = self.actor.clone();
        let sheet = self.clone();
        self.shell.edit_off_main_thread(
            move |session| {
                match &planned.target {
                    None => rebuild::write(&mut **session, &planned.rebuilt, &planned.label)?,
                    Some(path) => {
                        let mut target = Session::open(UfoStore::open(path)?, &actor)?;
                        rebuild::write(&mut target, &planned.rebuilt, &planned.label)?
                    }
                };
                Ok(planned)
            },
            move |shell, written| match written {
                Ok(planned) => {
                    sheet.dialog.close();
                    if planned.target.is_none() {
                        shell.refresh();
                    }
                    shell.set_last_change(&ids::rebuilt_line(
                        &planned.onto,
                        planned.rebuilt.glyphs.len(),
                    ));
                }
                Err(e) => {
                    sheet.onto.set_sensitive(true);
                    sheet.from.set_sensitive(true);
                    sheet.say(&plain_error(tr!("Could not rebuild the font"), &e), true);
                }
            },
        );
    }
}

/// The dry run, worked out as `font rebuild --dry-run` does, in a session of
/// its own on the open style.
fn plan(place: &SessionPlace, onto: &Onto, from: Option<u64>) -> loveletter_font::Result<Planned> {
    let source = place.open()?;
    match onto {
        Onto::Template(name) => Ok(Planned {
            rebuilt: rebuild::onto_template(&source, name, from)?,
            onto: name.clone(),
            label: rebuild::label(name, None),
            target: None,
        }),
        Onto::Font(path) => {
            if !path.exists() {
                return Err(Error::new(
                    ErrorCode::NotFound,
                    format!("no font at `{}`", path.display()),
                )
                .with_hint("Name a .designspace, a .ufo or a folder holding one."));
            }
            let store = UfoStore::open(path)?;
            if same(store.root(), source.store().root()) {
                return Err(Error::new(
                    ErrorCode::Validation,
                    "the font cannot be rebuilt onto itself",
                )
                .with_hint(
                    "To rebuild it on a fresh copy of its template, choose the template under Onto.",
                ));
            }
            let target = Session::open(store, source.actor())?;
            let rebuilt = rebuild::onto_font(&source, &target, from)?;
            let onto = path.display().to_string();
            Ok(Planned {
                label: rebuild::label(&onto, Some(&source.font().info.family)),
                rebuilt,
                onto,
                target: Some(path.clone()),
            })
        }
    }
}

fn same(a: &Path, b: &Path) -> bool {
    a.canonicalize()
        .ok()
        .zip(b.canonicalize().ok())
        .is_some_and(|(a, b)| a == b)
}

fn button(title: &str, id: &str) -> gtk::Button {
    let button = gtk::Button::builder().label(title).build();
    identify(&button, id);
    button
}
