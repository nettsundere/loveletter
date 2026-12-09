//! The History dialog (☰ > History…, Ctrl+H): the font's changes, newest
//! first, as `loveletter history` lists them, with who made each one. A
//! person who watches an agent work sees here what it did, and can take back
//! a change and every change after it (`loveletter undo --id`).
//!
//! Each row ends with the time of its change, as a dim label at the row's
//! end. A long line is cut short before that label, so the time always
//! shows.
//!
//! Above the list, Since and Until cut it to a stretch of days, as `history
//! --since` and `--until` do. Each is an entry with a button at its end that
//! opens a calendar. The entry takes a day as the person's locale writes
//! one (`14/11/2026`), and as the CLI takes a date (`2026-11-14`). After
//! Enter it shows the day in the locale's form. The entry is the control
//! for the keyboard and for a screen reader, which reads and types its
//! text. The calendar is for the pointer: a calendar of GTK says nothing of
//! its days to a screen reader. A day chosen in the calendar is written
//! into the entry. An empty entry cuts nothing, and shows today's date as
//! an example.
//!
//! The list shows the newest changes of the stretch. When the stretch holds
//! more, a line under the list says how many.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use gtk::accessible::Property;
use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;
use loveletter_font::date_bound::{Bound, Edge, bound, day_bound};
use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;

use crate::app::Shell;
use crate::identifier::{identify, identify_named};

/// How many changes the dialog lists, newest first, as `history` does by
/// default.
pub const LISTED: usize = 50;

/// One change as the list shows it.
#[derive(Debug, Clone)]
pub struct HistoryRow {
    pub id: u64,
    pub line: String,
    /// When the change was made, in seconds since 1970, as `history` gives
    /// it in `at`.
    pub at: u64,
    /// Whether the change is in effect; an undone one waits for Redo.
    pub applied: bool,
}

#[derive(Debug)]
pub struct HistoryView {
    list: gtk::Box,
    /// How many changes the list leaves out, when it leaves any out.
    count: gtk::Label,
    error: gtk::Label,
    undo: gtk::Button,
    rows: RefCell<Vec<HistoryRow>>,
    selected: Cell<Option<u64>>,
    /// The Since and Until dates as the entries hold them. `None` cuts
    /// nothing.
    since: Cell<Option<Bound>>,
    until: Cell<Option<Bound>>,
    shell: Weak<Shell>,
}

/// The name of a date, as its label shows it and as a screen reader reads
/// it for the entry.
fn date_name(edge: Edge) -> &'static str {
    match edge {
        Edge::First => tr!("Since"),
        Edge::Last => tr!("Until"),
    }
}

/// What the text of a date's entry names. The CLI's forms are read first
/// (`2026-11-14`, `2026-11-14T18:48`): they are exact, and no locale reads
/// them as another day. Any other text is read as the person's locale
/// writes a day (`14/11/2026`), by GLib. No text names no date.
fn read(text: &str, edge: Edge) -> loveletter_font::Result<Option<Bound>> {
    if text.trim().is_empty() {
        return Ok(None);
    }
    bound(text, date_name(edge), edge)
        .or_else(|unread| {
            crate::when::read_day(text)
                .and_then(|(year, month, day)| day_bound(year, month, day, edge))
                .ok_or(unread)
        })
        .map(Some)
}

/// The whole day that `date` cuts the list at, if it is a whole day: a text
/// with a time of day names less than a day, and the entry keeps it as it
/// was typed.
fn whole_day(date: Bound, edge: Edge) -> Option<crate::when::Day> {
    let (year, month, day) = crate::when::day_at(date.seconds)?;
    (day_bound(year, month, day, edge) == Some(date)).then_some((year, month, day))
}

/// One date: its label, its entry, and the button at the entry's end that
/// opens a calendar.
fn date_field(shell: &Rc<Shell>, edge: Edge) -> gtk::Box {
    let (id, calendar_id, days_id, help) = match edge {
        Edge::First => (
            ids::HISTORY_SINCE,
            ids::HISTORY_SINCE_CALENDAR,
            ids::HISTORY_SINCE_DAYS,
            tr!("List only the changes made on this day or later"),
        ),
        Edge::Last => (
            ids::HISTORY_UNTIL,
            ids::HISTORY_UNTIL_CALENDAR,
            ids::HISTORY_UNTIL_DAYS,
            tr!("List only the changes made on this day or earlier"),
        ),
    };
    let label = gtk::Label::new(Some(date_name(edge)));
    // The empty entry shows today as the locale writes a day: an example of
    // what to type.
    let entry = gtk::Entry::builder()
        .placeholder_text(crate::when::today_text())
        .tooltip_text(help)
        .width_chars(12)
        .build();
    identify_named(&entry, id, date_name(edge));
    label.set_mnemonic_widget(Some(&entry));
    let calendar = gtk::Calendar::new();
    identify_named(&calendar, days_id, tr!("Choose a day in a calendar"));
    let popover = gtk::Popover::builder().child(&calendar).build();
    let open = gtk::MenuButton::builder()
        .icon_name("x-office-calendar-symbolic")
        .popover(&popover)
        .tooltip_text(tr!("Choose a day in a calendar"))
        .build();
    identify_named(&open, calendar_id, tr!("Choose a day in a calendar"));
    // The list follows the entry's text: a text that reads as a date cuts
    // the list, and no text, or a text that does not read as a date, cuts
    // nothing. Enter on a text that is no date says why. Enter on a day
    // writes it back as the locale writes a day, so the person sees what
    // the entry read.
    let apply = {
        let shell = Rc::downgrade(shell);
        move |entry: &gtk::Entry, entered: bool| {
            let Some(shell) = shell.upgrade() else {
                return;
            };
            let Some(view) = shell.history_view() else {
                return;
            };
            let text = entry.text();
            let read = read(&text, edge);
            let date = read.as_ref().ok().copied().flatten();
            match edge {
                Edge::First => view.since.set(date),
                Edge::Last => view.until.set(date),
            }
            entry.remove_css_class("error");
            view.show_error("");
            if let (Err(e), true) = (&read, entered) {
                entry.add_css_class("error");
                view.show_error(&format!(
                    "{} {}",
                    crate::app::plain_error(tr!("Could not read the date"), e),
                    ids::history_date_example(&crate::when::today_text())
                ));
            }
            shell.refresh_history_view();
            if entered && let Some(day) = date.and_then(|date| whole_day(date, edge)) {
                let shown = crate::when::day_text(day);
                if shown != text.as_str() {
                    entry.set_text(&shown);
                    entry.set_position(-1);
                }
            }
        }
    };
    let typed = apply.clone();
    entry.connect_changed(move |entry| typed(entry, false));
    entry.connect_activate(move |entry| apply(entry, true));
    // The calendar opens on the day that the entry holds. While it is set
    // so, its change is not the person's.
    let following = Rc::new(Cell::new(false));
    {
        let (entry, calendar, following) = (entry.clone(), calendar.clone(), following.clone());
        popover.connect_show(move |_| {
            let held = read(&entry.text(), edge)
                .ok()
                .flatten()
                .and_then(|date| gtk::glib::DateTime::from_unix_local(date.seconds).ok());
            if let Some(held) = held {
                following.set(true);
                calendar.select_day(&held);
                following.set(false);
            }
        });
    }
    // When the calendar closes, the keyboard goes back to the entry, which
    // holds the day and takes Enter. GTK gives the focus back to the button
    // as the popover goes, so the entry takes it a moment later.
    {
        let entry = entry.clone();
        popover.connect_closed(move |_| {
            let entry = entry.clone();
            gtk::glib::idle_add_local_once(move || {
                entry.grab_focus_without_selecting();
            });
        });
    }
    let written = entry.clone();
    calendar.connect_day_selected(move |calendar| {
        if following.get() {
            return;
        }
        let date = calendar.date();
        let (Ok(month), Ok(day)) = (
            u32::try_from(date.month()),
            u32::try_from(date.day_of_month()),
        ) else {
            return;
        };
        written.set_text(&crate::when::day_text((date.year(), month, day)));
    });
    let field = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    field.add_css_class("linked");
    field.append(&entry);
    field.append(&open);
    let whole = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    whole.append(&label);
    whole.append(&field);
    whole
}

impl HistoryView {
    /// The stretch of time that the list is cut to, as `history --since`
    /// and `--until` read the two dates: a day is taken whole.
    pub fn bounds(&self) -> (Option<Bound>, Option<Bound>) {
        (self.since.get(), self.until.get())
    }

    /// Show `rows`, newest first, keeping the chosen change while it is
    /// still listed. `cut` says that a date cuts the list, so an empty list
    /// says that the dates left nothing. `in_range` is how many changes the
    /// stretch holds, as `history` says it: when the list shows fewer, the
    /// line under it says so.
    pub fn set_rows(&self, rows: Vec<HistoryRow>, cut: bool, in_range: usize) {
        let count = ids::history_count_line(rows.len(), in_range, crate::when::count);
        self.count.set_visible(!count.is_empty());
        self.count.set_label(&count);
        while let Some(child) = self.list.first_child() {
            self.list.remove(&child);
        }
        let lines: Vec<String> = rows.iter().map(|r| r.line.clone()).collect();
        self.list
            .update_property(&[Property::Description(&ids::history_value_between(
                &lines, cut,
            ))]);
        if self
            .selected
            .get()
            .is_some_and(|id| !rows.iter().any(|r| r.id == id))
        {
            self.selected.set(None);
        }
        if lines.is_empty() {
            let nothing = gtk::Label::builder()
                .label(ids::history_value_between(&lines, cut))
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
                .hexpand(true)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .css_classes(if chosen {
                    vec!["heading"]
                } else {
                    Vec::<&str>::new()
                })
                .build();
            let when = crate::when::short(row.at);
            let time = gtk::Label::builder()
                .label(&when)
                .xalign(1.0)
                .css_classes(vec!["dim-label", "numeric"])
                .build();
            identify(&time, &ids::history_when(i));
            let cells = gtk::Box::new(gtk::Orientation::Horizontal, 12);
            cells.append(&label);
            cells.append(&time);
            let button = gtk::Button::builder()
                .child(&cells)
                .css_classes(vec!["flat"])
                .build();
            // Orca reads the time with the row, in the words of the locale.
            // The tooltip shows a line that was cut short whole, with the
            // date and the time of day, and Orca reads it as the description.
            identify_named(
                &button,
                &ids::history_row(i),
                &ids::history_row_heard(&row.line, &when),
            );
            button.set_tooltip_text(Some(&ids::history_row_heard(
                &row.line,
                &crate::when::full(row.at),
            )));
            button.update_state(&[gtk::accessible::State::Selected(Some(chosen))]);
            let shell = self.shell.clone();
            button.connect_clicked(move |_| {
                if let Some(shell) = shell.upgrade() {
                    shell.history_choose(i);
                }
            });
            self.list.append(&button);
        }
        *self.rows.borrow_mut() = rows;
        self.enable_buttons();
    }

    /// Choose the change at `index`, and return its row.
    pub fn choose(&self, index: usize) -> Option<HistoryRow> {
        let row = self.rows.borrow().get(index).cloned()?;
        self.selected.set(Some(row.id));
        self.enable_buttons();
        Some(row)
    }

    /// The chosen change's row, if it is still listed.
    pub fn chosen(&self) -> Option<HistoryRow> {
        let id = self.selected.get()?;
        self.rows.borrow().iter().find(|r| r.id == id).cloned()
    }

    /// The changes in effect from the newest down to the chosen one, newest
    /// first: what Undo Back to This Change takes back, as `undo --id` takes
    /// them.
    pub fn back_to_chosen(&self) -> Vec<u64> {
        let Some(chosen) = self.chosen().filter(|r| r.applied) else {
            return Vec::new();
        };
        self.rows
            .borrow()
            .iter()
            .filter(|r| r.applied && r.id >= chosen.id)
            .map(|r| r.id)
            .collect()
    }

    /// Undo Back to This Change acts on a chosen change that is in effect.
    fn enable_buttons(&self) {
        self.undo
            .set_sensitive(self.chosen().is_some_and(|r| r.applied));
    }

    /// Show why something was refused, or clear it with "".
    pub fn show_error(&self, text: &str) {
        self.error.set_label(text);
    }
}

pub fn show(shell: Rc<Shell>) {
    if shell.history_view().is_some() {
        return;
    }
    if !shell.has_font() {
        shell.set_status(tr!("Open or create a font to see its history."));
        return;
    }
    let list = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(2)
        .accessible_role(gtk::AccessibleRole::List)
        .build();
    identify_named(&list, ids::HISTORY_TABLE, tr!("History"));
    let scrolled = gtk::ScrolledWindow::builder()
        .child(&list)
        .vexpand(true)
        .hexpand(true)
        .min_content_height(300)
        .build();
    // With no row to take the focus, the pane takes it; it then reads as
    // the list that it holds.
    crate::identifier::name_pane(&scrolled, tr!("History"));
    let count = gtk::Label::builder()
        .xalign(0.0)
        .wrap(true)
        .visible(false)
        .css_classes(vec!["dim-label", "caption"])
        .build();
    identify(&count, ids::HISTORY_COUNT);
    let error = gtk::Label::builder()
        .xalign(0.0)
        .wrap(true)
        .css_classes(vec!["error"])
        .build();
    identify(&error, ids::HISTORY_ERROR);
    let undo = gtk::Button::with_label(tr!("Undo Back to This Change"));
    undo.set_tooltip_text(Some(tr!("Undo this change and every change after it")));
    identify(&undo, ids::HISTORY_UNDO);
    let close = gtk::Button::with_label(tr!("Close"));
    identify(&close, ids::HISTORY_CLOSE);
    let spacer = gtk::Box::builder().hexpand(true).build();
    // GNOME puts the button that closes on the left and the action on the
    // right.
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    buttons.append(&close);
    buttons.append(&spacer);
    buttons.append(&undo);
    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(12)
        .margin_start(20)
        .margin_end(20)
        .margin_top(20)
        .margin_bottom(20)
        .build();
    let dates = gtk::Box::new(gtk::Orientation::Horizontal, 18);
    dates.append(&date_field(&shell, Edge::First));
    dates.append(&date_field(&shell, Edge::Last));
    content.append(&dates);
    content.append(&scrolled);
    content.append(&count);
    content.append(&error);
    content.append(&buttons);
    let dialog = adw::Dialog::builder()
        // Always floating: a dialog presented as a bottom sheet loses its
        // accessible name.
        .presentation_mode(adw::DialogPresentationMode::Floating)
        .title(tr!("History"))
        .content_width(640)
        .content_height(480)
        .build();
    identify(&dialog, ids::HISTORY_SHEET);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&content));
    dialog.set_child(Some(&toolbar));
    let view = Rc::new(HistoryView {
        list,
        count,
        error,
        undo: undo.clone(),
        rows: RefCell::new(Vec::new()),
        selected: Cell::new(None),
        since: Cell::new(None),
        until: Cell::new(None),
        shell: Rc::downgrade(&shell),
    });
    shell.set_history_view(Some(view));
    shell.refresh_history_view();
    let for_undo = Rc::downgrade(&shell);
    undo.connect_clicked(move |_| {
        if let Some(shell) = for_undo.upgrade() {
            shell.history_undo();
        }
    });
    let dialog_for_close = dialog.clone();
    close.connect_clicked(move |_| {
        dialog_for_close.close();
    });
    let shell_for_closed = Rc::downgrade(&shell);
    dialog.connect_closed(move |_| {
        if let Some(shell) = shell_for_closed.upgrade() {
            shell.set_history_view(None);
        }
    });
    crate::app::present_named(&dialog, &shell.window);
    close.grab_focus();
}
