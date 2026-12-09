//! The Reference Fonts dialog (☰ > Reference Fonts…): the fonts installed on
//! the computer that loveletter reads for a default kerning voice, as `kern
//! reference show` reads them. Each line says whether the reference votes or
//! why it is left out. A person marks a reference good or bad by eye (`kern
//! reference mark`), and Use Their Voice keeps the median voice on the font
//! (`kern reference show --set`).

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Duration;

use gtk::accessible::Property;
use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;
use loveletter_compile::kern_reference::ReferenceSet;
use loveletter_font::FontStore;
use loveletter_font::kern_reference::ReferenceVerdict;
use loveletter_ui_ids::{self as ids, ReferenceRow};
use loveletter_ui_text::tr;

use crate::app::{Shell, plain_error};
use crate::identifier::{identify, identify_named};

type Reading = Receiver<loveletter_font::Result<ReferenceSet>>;

#[derive(Debug)]
struct ReferencesView {
    head: gtk::Box,
    spinner: gtk::Spinner,
    summary: gtk::Label,
    list: gtk::Box,
    marks: gtk::Label,
    error: gtk::Label,
    good: gtk::Button,
    bad: gtk::Button,
    clear: gtk::Button,
    set: gtk::Button,
    rows: RefCell<Vec<ReferenceRow>>,
    selected: RefCell<Option<String>>,
    voice: Cell<Option<loveletter_font::Voice>>,
    voting: Cell<usize>,
    busy: Cell<bool>,
    shell: Weak<Shell>,
    /// Set when the dialog closes: it stops the reading that runs for it.
    stop: RefCell<std::sync::Arc<std::sync::atomic::AtomicBool>>,
}

impl ReferencesView {
    /// Read the references off the main thread, and show them when they are
    /// in. The readings are kept, so only a first reading takes long.
    fn read(self: &Rc<Self>) {
        let Some(shell) = self.shell.upgrade() else {
            return;
        };
        let Some((font, root)) = shell
            .with_session(|session| (session.font().clone(), session.store().root().to_path_buf()))
        else {
            return;
        };
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        *self.stop.borrow_mut() = stop.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(loveletter_compile::kern_reference::installed_references(
                &font, &root, &stop,
            ));
        });
        self.set_reading(true);
        let weak = Rc::downgrade(self);
        let reading: Reading = rx;
        gtk::glib::timeout_add_local(Duration::from_millis(100), move || {
            let Some(view) = weak.upgrade() else {
                return gtk::glib::ControlFlow::Break;
            };
            let read = match reading.try_recv() {
                Ok(read) => read,
                Err(TryRecvError::Empty) => return gtk::glib::ControlFlow::Continue,
                Err(TryRecvError::Disconnected) => Err(loveletter_font::Error::new(
                    loveletter_font::ErrorCode::Internal,
                    tr!("the reading of the reference fonts stopped without a result"),
                )),
            };
            view.set_reading(false);
            match read {
                Ok(set) => view.show(&set),
                Err(e) => view
                    .error
                    .set_label(&plain_error(tr!("Could not read the reference fonts"), &e)),
            }
            gtk::glib::ControlFlow::Break
        });
    }

    /// Show that the references are being read, or that the reading ended.
    /// The spinner is in the dialog only while the reading runs.
    fn set_reading(&self, reading: bool) {
        if reading {
            if !self.busy.replace(true) {
                self.head.prepend(&self.spinner);
            }
            self.spinner.start();
            if self.rows.borrow().is_empty() {
                self.summary
                    .set_label(tr!("Reading the reference fonts\u{2026}"));
            }
        } else if self.busy.replace(false) {
            self.spinner.stop();
            self.head.remove(&self.spinner);
        }
        self.enable_buttons();
    }

    fn show(self: &Rc<Self>, set: &ReferenceSet) {
        let Some(shell) = self.shell.upgrade() else {
            return;
        };
        let Some((rows, marks)) = shell.with_session(|session| {
            let font = session.font();
            let rows: Vec<ReferenceRow> = set
                .references
                .iter()
                .map(|r| {
                    ReferenceRow::new(
                        font,
                        &r.file,
                        &r.family,
                        &r.style,
                        r.votes,
                        r.excluded.as_deref(),
                    )
                })
                .collect();
            (rows, ids::reference_marks_line(font))
        }) else {
            return;
        };
        self.summary
            .set_label(&ids::references_summary(set.voting, set.references.len()));
        self.marks.set_label(&marks);
        self.voice.set(set.voice);
        self.voting.set(set.voting);
        *self.rows.borrow_mut() = rows;
        self.draw_list();
    }

    /// Draw the list again: after a reading, or to show the chosen row.
    fn draw_list(self: &Rc<Self>) {
        while let Some(child) = self.list.first_child() {
            self.list.remove(&child);
        }
        let rows = self.rows.borrow().clone();
        let lines: Vec<String> = rows.iter().map(|r| r.line.clone()).collect();
        self.list
            .update_property(&[Property::Description(&ids::references_value(&lines))]);
        let selected = self.selected.borrow().clone();
        if selected
            .as_ref()
            .is_some_and(|file| !rows.iter().any(|r| &r.file == file))
        {
            *self.selected.borrow_mut() = None;
        }
        if lines.is_empty() {
            let nothing = gtk::Label::builder()
                .label(ids::references_value(&lines))
                .xalign(0.0)
                .wrap(true)
                .css_classes(vec!["dim-label"])
                .build();
            self.list.append(&nothing);
        }
        for (i, row) in rows.iter().enumerate() {
            let chosen = selected.as_deref() == Some(row.file.as_str());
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
                .tooltip_text(&row.file)
                .css_classes(vec!["flat"])
                .build();
            identify(&button, &ids::reference_row(i));
            button.update_state(&[gtk::accessible::State::Selected(Some(chosen))]);
            let weak = Rc::downgrade(self);
            button.connect_clicked(move |_| {
                if let Some(view) = weak.upgrade() {
                    view.choose(i);
                }
            });
            self.list.append(&button);
        }
        self.enable_buttons();
    }

    fn choose(self: &Rc<Self>, index: usize) {
        let Some(row) = self.rows.borrow().get(index).cloned() else {
            return;
        };
        *self.selected.borrow_mut() = Some(row.file);
        self.error.set_label("");
        self.draw_list();
    }

    /// The chosen reference's row, if it is still listed.
    fn chosen(&self) -> Option<ReferenceRow> {
        let file = self.selected.borrow().clone()?;
        self.rows.borrow().iter().find(|r| r.file == file).cloned()
    }

    /// A mark button acts while a chosen reference would change by it; Use
    /// Their Voice while a reference votes. None acts while the reading runs.
    fn enable_buttons(&self) {
        let idle = !self.busy.get();
        let chosen = self.chosen();
        let would = |verdict| idle && chosen.as_ref().is_some_and(|r| r.would_change(verdict));
        self.good.set_sensitive(would(Some(ReferenceVerdict::Good)));
        self.bad.set_sensitive(would(Some(ReferenceVerdict::Bad)));
        self.clear.set_sensitive(would(None));
        self.set.set_sensitive(idle && self.voice.get().is_some());
    }

    /// Mark Good, Mark Bad or Clear Mark: the op that `kern reference mark`
    /// makes on the chosen reference, in one undo step. Who votes changes, so
    /// the references are read again.
    fn mark(self: &Rc<Self>, verdict: Option<ReferenceVerdict>) {
        let Some(shell) = self.shell.upgrade() else {
            return;
        };
        let Some(row) = self.chosen() else {
            self.error
                .set_label(tr!("Choose a reference in the list to mark it."));
            return;
        };
        let content =
            loveletter_compile::kern_reference::content_of(std::path::Path::new(&row.file));
        let op = shell.with_session(|session| {
            loveletter_font::kern_reference::mark_op(
                session.font(),
                &row.file,
                verdict,
                "",
                session.actor(),
                content.as_deref(),
            )
        });
        let op = match op {
            Some(Ok(op)) => op,
            Some(Err(e)) => {
                self.error
                    .set_label(&plain_error(tr!("Could not mark the reference"), &e));
                return;
            }
            None => return,
        };
        match shell.op_execute(op, tr!("Could not mark the reference")) {
            Ok(()) => {
                self.error.set_label("");
                self.read();
            }
            Err(text) => self.error.set_label(&text),
        }
    }
}

pub fn show(shell: Rc<Shell>) {
    if !shell.has_font() {
        shell.set_status(tr!("Open or create a font to see its reference fonts."));
        return;
    }
    let spinner = gtk::Spinner::new();
    identify_named(
        &spinner,
        ids::REFERENCES_READING,
        tr!("Reading the reference fonts\u{2026}"),
    );
    let summary = gtk::Label::builder().xalign(0.0).hexpand(true).build();
    identify(&summary, ids::REFERENCES_SUMMARY);
    let head = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    head.append(&summary);
    let list = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(2)
        .accessible_role(gtk::AccessibleRole::List)
        .build();
    identify_named(&list, ids::REFERENCES_TABLE, tr!("Reference Fonts"));
    let scrolled = gtk::ScrolledWindow::builder()
        .child(&list)
        .vexpand(true)
        .hexpand(true)
        .min_content_height(300)
        .build();
    // With no row to take the focus, the pane takes it; it then reads as
    // the list that it holds.
    crate::identifier::name_pane(&scrolled, tr!("Reference Fonts"));
    let marks = gtk::Label::builder()
        .xalign(0.0)
        .css_classes(vec!["dim-label"])
        .build();
    identify(&marks, ids::REFERENCES_MARKS);
    let error = gtk::Label::builder()
        .xalign(0.0)
        .wrap(true)
        .css_classes(vec!["error"])
        .build();
    identify(&error, ids::REFERENCES_ERROR);
    let good = gtk::Button::with_label(tr!("Mark Good"));
    good.set_tooltip_text(Some(tr!(
        "A good mark lets the reference vote even where the filter left it out"
    )));
    identify(&good, ids::REFERENCES_GOOD);
    let bad = gtk::Button::with_label(tr!("Mark Bad"));
    bad.set_tooltip_text(Some(tr!("A bad mark keeps the reference from voting")));
    identify(&bad, ids::REFERENCES_BAD);
    let clear = gtk::Button::with_label(tr!("Clear Mark"));
    identify(&clear, ids::REFERENCES_CLEAR);
    let set = gtk::Button::with_label(tr!("Use Their Voice"));
    set.set_tooltip_text(Some(tr!(
        "Keep the median voice of the references that vote on the font"
    )));
    set.add_css_class("suggested-action");
    identify(&set, ids::REFERENCES_SET);
    let close = gtk::Button::with_label(tr!("Close"));
    identify(&close, ids::REFERENCES_CLOSE);
    let marking = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    marking.append(&good);
    marking.append(&bad);
    marking.append(&clear);
    // GNOME puts the button that closes on the left and the action on the
    // right.
    let spacer = gtk::Box::builder().hexpand(true).build();
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    buttons.append(&close);
    buttons.append(&spacer);
    buttons.append(&set);
    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(12)
        .margin_start(20)
        .margin_end(20)
        .margin_top(20)
        .margin_bottom(20)
        .build();
    content.append(&head);
    content.append(&scrolled);
    content.append(&marking);
    content.append(&marks);
    content.append(&error);
    content.append(&buttons);
    let dialog = adw::Dialog::builder()
        // Always floating: a dialog presented as a bottom sheet loses its
        // accessible name.
        .presentation_mode(adw::DialogPresentationMode::Floating)
        .title(tr!("Reference Fonts"))
        .content_width(640)
        .content_height(520)
        .build();
    identify(&dialog, ids::REFERENCES_SHEET);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&content));
    dialog.set_child(Some(&toolbar));

    let view = Rc::new(ReferencesView {
        head,
        spinner,
        summary,
        list,
        marks,
        error,
        good: good.clone(),
        bad: bad.clone(),
        clear: clear.clone(),
        set: set.clone(),
        rows: RefCell::new(Vec::new()),
        selected: RefCell::new(None),
        voice: Cell::new(None),
        voting: Cell::new(0),
        busy: Cell::new(false),
        shell: Rc::downgrade(&shell),
        stop: RefCell::default(),
    });
    for (button, verdict) in [
        (&good, Some(ReferenceVerdict::Good)),
        (&bad, Some(ReferenceVerdict::Bad)),
        (&clear, None),
    ] {
        let view = Rc::downgrade(&view);
        button.connect_clicked(move |_| {
            if let Some(view) = view.upgrade() {
                view.mark(verdict);
            }
        });
    }
    let weak_for_set = Rc::downgrade(&view);
    let dialog_for_set = dialog.clone();
    let shell_for_set = shell.clone();
    set.connect_clicked(move |_| {
        let Some(view_for_set) = weak_for_set.upgrade() else {
            return;
        };
        let Some(voice) = view_for_set.voice.get() else {
            view_for_set.error.set_label(tr!(
                "No reference votes, so there is no voice to use. Mark one good to let it vote."
            ));
            return;
        };
        match shell_for_set.set_voice(Some(voice)) {
            Ok(()) => {
                shell_for_set
                    .set_last_change(&ids::references_voice_line(view_for_set.voting.get()));
                dialog_for_set.close();
            }
            Err(text) => view_for_set.error.set_label(&text),
        }
    });
    let dialog_for_close = dialog.clone();
    close.connect_clicked(move |_| {
        dialog_for_close.close();
    });
    view.read();
    // The dialog keeps the view while it is open. When it closes, the
    // reading that runs for it stops.
    let view_for_closed = RefCell::new(Some(view));
    dialog.connect_closed(move |_| {
        if let Some(view) = view_for_closed.borrow_mut().take() {
            view.stop
                .borrow()
                .store(true, std::sync::atomic::Ordering::Relaxed);
        }
    });
    crate::app::present_named(&dialog, &shell.window);
    close.grab_focus();
}
