//! The "Notes" dialog, where a person steers an agent. A person can:
//! - write a note about the open glyph, its selected point, a marked region
//!   of it, or the preview's text;
//! - see every note, open and resolved, oldest first;
//! - choose one to open its glyph, reopen or delete it, or undo exactly the
//!   change that resolved it.
//!
//! The dialog shows the same notes that `loveletter note list` shows, and
//! offers the same ops.

use loveletter_ui_text::tr;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::rc::{Rc, Weak};

use gtk::accessible::Property;
use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;
use loveletter_font::model::NoteTarget;
use loveletter_font::{BackgroundTask, Polled};
use loveletter_ui_ids as ids;

use crate::app::Shell;
use crate::identifier::{identify, identify_named};

/// One note as the list shows it, with the data that its buttons need.
#[derive(Debug, Clone)]
pub struct NoteRow {
    pub id: u64,
    pub line: String,
    /// The glyph that opens when the row is chosen, if the note is attached
    /// to a glyph.
    pub glyph: Option<String>,
    /// The history entry that resolved the note; `None` while it is open.
    pub resolved_by: Option<u64>,
}

/// The dialog's controls while it is open. The shell redraws it on every
/// change.
#[derive(Debug)]
pub struct NotesView {
    target: gtk::DropDown,
    target_names: gtk::StringList,
    targets: RefCell<Vec<NoteTarget>>,
    text: gtk::Entry,
    /// A region typed in font units: x, y, width, height.
    region: [gtk::Entry; 4],
    /// The part of the preview's text that was selected when the dialog
    /// opened.
    selection: RefCell<Option<String>>,
    open_only: gtk::CheckButton,
    list: gtk::Box,
    error: gtk::Label,
    undo_change: gtk::Button,
    resolve: gtk::Button,
    reopen: gtk::Button,
    delete: gtk::Button,
    rows: RefCell<Vec<NoteRow>>,
    selected: Cell<Option<u64>>,
    /// The name of each change that resolved a note, once read from the
    /// history; `None` for a change that is no longer in it.
    summaries: RefCell<BTreeMap<u64, Option<String>>>,
    /// The changes whose names are being read off the main thread, and the
    /// task that reads them.
    reading: RefCell<Option<(BTreeSet<u64>, Rc<Reading>)>>,
    shell: Weak<Shell>,
}

type Reading = BackgroundTask<loveletter_font::Result<BTreeMap<u64, String>>>;

impl NotesView {
    /// Offer these targets for a new note, keeping the chosen one when it
    /// is still offered.
    pub fn set_targets(&self, choices: &[(String, NoteTarget)]) {
        let chosen = self.chosen_target();
        let titles: Vec<&str> = choices.iter().map(|(t, _)| t.as_str()).collect();
        self.target_names
            .splice(0, self.target_names.n_items(), &titles);
        *self.targets.borrow_mut() = choices.iter().map(|(_, t)| t.clone()).collect();
        if let Some(chosen) = chosen {
            self.select_target(&chosen);
        }
        self.target.set_sensitive(!choices.is_empty());
    }

    /// Choose `target` in the picker when it is offered.
    pub fn select_target(&self, target: &NoteTarget) {
        let at = self.targets.borrow().iter().position(|t| t == target);
        if let Some(i) = at {
            self.target.set_selected(i as u32);
        }
    }

    /// What the new note is about, as the picker currently shows.
    pub fn chosen_target(&self) -> Option<NoteTarget> {
        self.targets
            .borrow()
            .get(self.target.selected() as usize)
            .cloned()
    }

    pub fn text(&self) -> String {
        self.text.text().to_string()
    }

    /// The preview text selected when the dialog opened, if any.
    pub fn selection(&self) -> Option<String> {
        self.selection.borrow().clone()
    }

    /// Show a region (font units) in the region fields.
    pub fn show_region(&self, x: f64, y: f64, width: f64, height: f64) {
        for (field, v) in self.region.iter().zip([x, y, width, height]) {
            field.set_text(&ids::tidy_number(v.round()));
        }
    }

    /// The typed region, when all four fields hold numbers and the region
    /// has an area.
    pub fn region(&self) -> Option<(f64, f64, f64, f64)> {
        let mut v = [0.0; 4];
        for (slot, field) in v.iter_mut().zip(self.region.iter()) {
            *slot = field.text().trim().parse::<f64>().ok()?;
        }
        let [x, y, width, height] = v;
        (v.iter().all(|n| n.is_finite()) && width > 0.0 && height > 0.0)
            .then_some((x, y, width, height))
    }

    /// Choose the note with this id, when it is listed.
    pub fn choose_id(&self, id: u64) {
        if self.rows.borrow().iter().any(|r| r.id == id) {
            self.selected.set(Some(id));
            self.enable_buttons();
        }
    }

    pub fn clear_text(&self) {
        self.text.set_text("");
    }

    pub fn open_only(&self) -> bool {
        self.open_only.is_active()
    }

    /// Show `rows`, one pressable line each, and set the whole list as the
    /// list's accessible description. The chosen note stays chosen while it
    /// is listed.
    pub fn set_rows(&self, rows: Vec<NoteRow>) {
        while let Some(child) = self.list.first_child() {
            self.list.remove(&child);
        }
        let lines: Vec<String> = rows.iter().map(|r| r.line.clone()).collect();
        self.list
            .update_property(&[Property::Description(&ids::notes_value(&lines))]);
        if self
            .selected
            .get()
            .is_some_and(|id| !rows.iter().any(|r| r.id == id))
        {
            self.selected.set(None);
        }
        if lines.is_empty() {
            let nothing = gtk::Label::builder()
                .label(ids::notes_value(&lines))
                .xalign(0.0)
                .wrap(true)
                .css_classes(vec!["dim-label"])
                .build();
            self.list.append(&nothing);
        }
        for (i, row) in rows.iter().enumerate() {
            let chosen = self.selected.get() == Some(row.id);
            let label = gtk::Label::builder()
                .label(&row.line)
                .xalign(0.0)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .css_classes(if chosen {
                    vec!["heading"]
                } else {
                    Vec::<&str>::new()
                })
                .build();
            let button = gtk::Button::builder()
                .child(&label)
                .css_classes(vec!["flat"])
                .build();
            if row.glyph.is_some() {
                button.set_tooltip_text(Some(tr!("Open this note's glyph in the editor")));
            }
            identify(&button, &ids::notes_row(i));
            button.update_state(&[gtk::accessible::State::Selected(Some(chosen))]);
            let shell = self.shell.clone();
            button.connect_clicked(move |_| {
                if let Some(shell) = shell.upgrade() {
                    shell.notes_choose(i);
                }
            });
            self.list.append(&button);
        }
        *self.rows.borrow_mut() = rows;
        self.enable_buttons();
    }

    /// Choose the row at `index`, and return it.
    pub fn choose(&self, index: usize) -> Option<NoteRow> {
        let row = self.rows.borrow().get(index).cloned()?;
        self.selected.set(Some(row.id));
        self.enable_buttons();
        Some(row)
    }

    /// The chosen note's row, if it is still listed.
    pub fn chosen(&self) -> Option<NoteRow> {
        let id = self.selected.get()?;
        self.rows.borrow().iter().find(|r| r.id == id).cloned()
    }

    /// Reopen and Undo That Change apply to a resolved note, Delete to any.
    fn enable_buttons(&self) {
        let chosen = self.chosen();
        let resolved = chosen.as_ref().is_some_and(|r| r.resolved_by.is_some());
        self.delete.set_sensitive(chosen.is_some());
        self.reopen.set_sensitive(resolved);
        self.undo_change.set_sensitive(resolved);
        self.resolve.set_sensitive(chosen.is_some() && !resolved);
    }

    /// The name of change `by`: `None` while it is still being read,
    /// `Some(None)` when it is no longer in the history.
    pub fn summary(&self, by: u64) -> Option<Option<String>> {
        self.summaries.borrow().get(&by).cloned()
    }

    /// Read the names of the changes in `wanted` that are not read yet. They
    /// come from the history beside `root`, and are read off the main thread,
    /// because the history of a long-lived font can reach a gigabyte. The
    /// list shows that it is reading them, and a timer fills them in once
    /// they arrive.
    pub fn read_summaries(self: &Rc<Self>, root: PathBuf, wanted: BTreeSet<u64>) {
        let unread: BTreeSet<u64> = {
            let known = self.summaries.borrow();
            let reading = self.reading.borrow();
            wanted
                .into_iter()
                .filter(|id| !known.contains_key(id))
                .filter(|id| {
                    !reading
                        .as_ref()
                        .is_some_and(|(asked, _)| asked.contains(id))
                })
                .collect()
        };
        if unread.is_empty() {
            return;
        }
        // The changes that an earlier read was asked for are asked for again,
        // together with the rest.
        let asked: BTreeSet<u64> = match self.reading.borrow_mut().take() {
            Some((earlier, task)) => {
                task.cancel();
                earlier.into_iter().chain(unread).collect()
            }
            None => unread,
        };
        let ids = asked.clone();
        let task = Rc::new(BackgroundTask::start(move |_| {
            loveletter_font::notes::change_summaries(&root, &ids)
        }));
        *self.reading.borrow_mut() = Some((asked, task.clone()));
        let view = Rc::downgrade(self);
        gtk::glib::timeout_add_local(std::time::Duration::from_millis(100), move || {
            let Some(view) = view.upgrade() else {
                return gtk::glib::ControlFlow::Break;
            };
            let read = match task.poll() {
                Polled::Running => return gtk::glib::ControlFlow::Continue,
                // Called off for a read that asks for more. That read fills
                // the list.
                Polled::Stopped if task.cancelled() => return gtk::glib::ControlFlow::Break,
                Polled::Stopped => Ok(BTreeMap::new()),
                Polled::Done(read) => read,
            };
            let Some((asked, _)) = view.reading.borrow_mut().take() else {
                return gtk::glib::ControlFlow::Break;
            };
            {
                let mut known = view.summaries.borrow_mut();
                let found = read.as_ref().ok();
                for id in asked {
                    known.insert(id, found.and_then(|f| f.get(&id).cloned()));
                }
            }
            if let Some(shell) = view.shell.upgrade() {
                shell.refresh_notes_view();
                if let Err(e) = &read {
                    view.show_error(&crate::app::plain_error(
                        tr!("Could not read the history"),
                        e,
                    ));
                }
            }
            gtk::glib::ControlFlow::Break
        });
    }

    /// Show why something was refused, or clear it with "".
    pub fn show_error(&self, text: &str) {
        self.error.set_label(text);
    }
}

pub fn show(shell: Rc<Shell>) {
    if shell.notes_view().is_some() {
        return;
    }
    if !shell.has_font() {
        shell.set_status(tr!("Open or create a font to write notes on it."));
        return;
    }
    let caption = |text: &str| {
        gtk::Label::builder()
            .label(text)
            .xalign(1.0)
            .width_chars(8)
            .build()
    };
    let target_names = gtk::StringList::new(&[]);
    let target = gtk::DropDown::builder()
        .model(&target_names)
        .hexpand(true)
        .tooltip_text(tr!("Shift-drag on the canvas to mark a region for a note"))
        .build();
    // GTK names the drop-down by the target that it shows.
    identify(&target, ids::NOTES_TARGET);
    let about = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    about.append(&caption(tr!("About:")));
    about.append(&target);

    // Entering a region by keyboard: type four numbers in font units. Mark
    // Region then marks it on the canvas and offers it above.
    let region_tip =
        tr!("Type a region in font units, then Mark Region; or Shift-drag on the canvas");
    let region_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    region_row.append(&caption(tr!("Region:")));
    let region_field = |label: &str, id: &str| {
        let entry = gtk::Entry::builder()
            .width_chars(6)
            .tooltip_text(region_tip)
            .build();
        identify_named(&entry, id, label);
        region_row.append(&gtk::Label::new(Some(label)));
        region_row.append(&entry);
        entry
    };
    let region = [
        region_field(tr!("X:"), ids::NOTES_REGION_X),
        region_field(tr!("Y:"), ids::NOTES_REGION_Y),
        region_field(tr!("Width:"), ids::NOTES_REGION_WIDTH),
        region_field(tr!("Height:"), ids::NOTES_REGION_HEIGHT),
    ];
    let mark_region = gtk::Button::builder()
        .label(tr!("Mark Region"))
        .tooltip_text(region_tip)
        .build();
    identify(&mark_region, ids::NOTES_MARK_REGION);
    region_row.append(&mark_region);

    let text = gtk::Entry::builder().hexpand(true).build();
    identify_named(&text, ids::NOTES_TEXT, tr!("Note:"));
    let add = gtk::Button::with_label(tr!("Add Note"));
    add.add_css_class("suggested-action");
    identify(&add, ids::NOTES_ADD);
    let note_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    note_row.append(&caption(tr!("Note:")));
    note_row.append(&text);
    note_row.append(&add);

    let open_only = gtk::CheckButton::with_label(tr!("Open notes only"));
    identify(&open_only, ids::NOTES_OPEN_ONLY);

    let list = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(2)
        .accessible_role(gtk::AccessibleRole::List)
        .build();
    identify_named(&list, ids::NOTES_TABLE, tr!("Notes"));
    let scrolled = gtk::ScrolledWindow::builder()
        .child(&list)
        .vexpand(true)
        .hexpand(true)
        .min_content_height(300)
        .build();
    // With no row to take the focus, the pane takes it; it then reads as
    // the list that it holds.
    crate::identifier::name_pane(&scrolled, tr!("Notes"));

    let error = gtk::Label::builder()
        .xalign(0.0)
        .wrap(true)
        .css_classes(vec!["error"])
        .build();
    identify(&error, ids::NOTES_ERROR);

    let delete = gtk::Button::with_label(tr!("Delete Note"));
    identify(&delete, ids::NOTES_DELETE);
    let reopen = gtk::Button::with_label(tr!("Reopen"));
    identify(&reopen, ids::NOTES_REOPEN);
    let undo_change = gtk::Button::with_label(tr!("Undo That Change"));
    identify(&undo_change, ids::NOTES_UNDO_CHANGE);
    let resolve = gtk::Button::with_label(tr!("Resolve"));
    resolve.set_tooltip_text(Some(tr!(
        "Mark the chosen note answered by the newest change made since it was written"
    )));
    identify(&resolve, ids::NOTES_RESOLVE);
    let close = gtk::Button::with_label(tr!("Close"));
    identify(&close, ids::NOTES_CLOSE);
    let spacer = gtk::Box::builder().hexpand(true).build();
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    buttons.append(&delete);
    buttons.append(&reopen);
    buttons.append(&undo_change);
    buttons.append(&resolve);
    buttons.append(&spacer);
    buttons.append(&close);

    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(12)
        .margin_start(20)
        .margin_end(20)
        .margin_top(20)
        .margin_bottom(20)
        .build();
    content.append(&about);
    content.append(&region_row);
    content.append(&note_row);
    content.append(&open_only);
    content.append(&scrolled);
    content.append(&error);
    content.append(&buttons);

    let dialog = adw::Dialog::builder()
        // Always floating. A dialog presented as a bottom sheet loses its
        // accessible name, and a screen reader then announces an unnamed
        // dialog.
        .presentation_mode(adw::DialogPresentationMode::Floating)
        .title(tr!("Notes"))
        .content_width(760)
        .content_height(560)
        .build();
    identify(&dialog, ids::NOTES_SHEET);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&content));
    dialog.set_child(Some(&toolbar));

    let view = Rc::new(NotesView {
        target,
        target_names,
        targets: RefCell::new(Vec::new()),
        text: text.clone(),
        region,
        selection: RefCell::new(shell.preview_selected_text()),
        open_only: open_only.clone(),
        list,
        error,
        undo_change: undo_change.clone(),
        resolve: resolve.clone(),
        reopen: reopen.clone(),
        delete: delete.clone(),
        rows: RefCell::new(Vec::new()),
        selected: Cell::new(None),
        summaries: RefCell::new(BTreeMap::new()),
        reading: RefCell::new(None),
        shell: Rc::downgrade(&shell),
    });
    shell.set_notes_view(Some(view.clone()));
    if let Some(r) = shell.editor_marked_region() {
        view.show_region(r.x0, r.y0, r.width(), r.height());
    }
    shell.refresh_notes_view();
    shell.choose_marked_note_target();
    let for_mark_region = Rc::downgrade(&shell);
    mark_region.connect_clicked(move |_| {
        if let Some(shell) = for_mark_region.upgrade() {
            shell.notes_mark_region();
        }
    });

    let for_add = Rc::downgrade(&shell);
    let add_note = move || {
        if let Some(shell) = for_add.upgrade() {
            shell.notes_add();
        }
    };
    let add_note_for_enter = add_note.clone();
    add.connect_clicked(move |_| add_note());
    text.connect_activate(move |_| add_note_for_enter());
    let for_open_only = Rc::downgrade(&shell);
    open_only.connect_toggled(move |_| {
        if let Some(shell) = for_open_only.upgrade() {
            shell.refresh_notes_view();
        }
    });
    let for_delete = Rc::downgrade(&shell);
    delete.connect_clicked(move |_| {
        if let Some(shell) = for_delete.upgrade() {
            shell.notes_change(loveletter_font::notes::delete);
        }
    });
    let for_reopen = Rc::downgrade(&shell);
    reopen.connect_clicked(move |_| {
        if let Some(shell) = for_reopen.upgrade() {
            shell.notes_change(loveletter_font::notes::reopen);
        }
    });
    let for_resolve = Rc::downgrade(&shell);
    resolve.connect_clicked(move |_| {
        if let Some(shell) = for_resolve.upgrade() {
            shell.notes_resolve();
        }
    });
    let for_undo = Rc::downgrade(&shell);
    undo_change.connect_clicked(move |_| {
        if let Some(shell) = for_undo.upgrade() {
            shell.notes_undo_change();
        }
    });
    let dialog_for_close = dialog.clone();
    close.connect_clicked(move |_| {
        dialog_for_close.close();
    });
    let shell_for_closed = Rc::downgrade(&shell);
    dialog.connect_closed(move |_| {
        if let Some(shell) = shell_for_closed.upgrade() {
            if let Some((_, task)) = shell
                .notes_view()
                .and_then(|view| view.reading.borrow_mut().take())
            {
                task.cancel();
            }
            shell.set_notes_view(None);
        }
    });

    crate::app::present_named(&dialog, &shell.window);
    text.grab_focus();
}
