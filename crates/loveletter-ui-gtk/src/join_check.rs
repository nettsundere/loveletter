//! The "Join Check…" dialog lists every pair of joined letters with the score that
//! `loveletter font join check` gives it, worst first. Each row has a coloured mark:
//! red for a pair that stays bad, orange for one worth a look, and
//! green for a seamless one. A row opens the letter at fault in the
//! editor, and the list stays up to date as the font changes.
//!
//! Under the list, the dialog shows how legible the words are. The platform's text
//! recogniser reads the test words off the main thread. So the scores show at once,
//! and the legibility line and the misread words fill in when the reading is done.
//!
//! Each row has a thumb up and a thumb down. With them the person marks the pair
//! good or bad by eye (`font join mark`). Learn from My Marks fits the
//! scores to the marks (`font join learn`). The line above the legibility
//! shows how many pairs are marked. After learning, it also shows how closely the
//! scores agree with the marks, what the person's eye weighs most, and which other
//! pairs are probably bad too.

use loveletter_ui_text::tr;
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use gtk::accessible::Property;
use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;
use loveletter_compile::legibility::LegibilityReading;
use loveletter_font::Font;
use loveletter_font::cursive::JoinCheck;
use loveletter_ui_ids as ids;

use crate::app::Shell;
use crate::identifier::{identify, identify_named};

/// How many of the worst pairs the dialog lists. Every marked pair is
/// listed as well, in its place.
pub const ROWS: usize = 300;

/// The list while the dialog is up; the shell redraws it on every change.
#[derive(Debug)]
pub struct JoinCheckView {
    list: gtk::Box,
    summary: gtk::Label,
    legibility: gtk::Label,
    /// The row that holds the legibility line, and the spinner while the recogniser reads.
    legibility_row: gtk::Box,
    /// In the row only while the recogniser reads. So a reading of any
    /// length shows as work in progress, and a driver can wait on it.
    spinner: gtk::Spinner,
    misread: gtk::Label,
    learned: gtk::Label,
    /// Clear Marks, grey while no pair is marked.
    clear: gtk::Button,
    /// The recogniser's reading, in progress or waiting for the next font.
    reading: Rc<RefCell<LegibilityReading>>,
    /// Whether a timer is collecting the reading.
    polling: Rc<Cell<bool>>,
    shell: Weak<Shell>,
}

/// Show a finished reading, or why none could be made.
fn show_legibility(
    legibility: &gtk::Label,
    misread: &gtk::Label,
    result: loveletter_font::Result<loveletter_font::legibility::Legibility>,
) {
    let (line, words) = match result {
        Ok(l) => (ids::join_check_legibility(&l), ids::join_check_misread(&l)),
        Err(e) => (
            ids::join_check_legibility_unavailable(&e.message),
            e.hint
                .as_deref()
                .map(loveletter_ui_text::message)
                .unwrap_or_default(),
        ),
    };
    legibility.set_label(&line);
    misread.set_label(&words);
}

/// The style class a score is marked with.
fn mark_class(score: f64) -> &'static str {
    if score > loveletter_font::cursive::ALTERNATE_ABOVE {
        "error"
    } else if score > loveletter_font::cursive::ALTERNATE_ABOVE / 2.0 {
        "warning"
    } else {
        "success"
    }
}

/// A thumb button. It marks the pair good (`up`) or bad, or takes the mark away.
/// It is shown pressed while the pair has that mark.
fn thumb(
    shell: &Weak<Shell>,
    pair: &loveletter_font::cursive::PairScore,
    up: bool,
    index: usize,
) -> gtk::ToggleButton {
    use loveletter_font::join_marks::JoinVerdict;
    let verdict = if up {
        JoinVerdict::Good
    } else {
        JoinVerdict::Bad
    };
    let label = if up {
        tr!("Looks good")
    } else {
        tr!("Looks bad")
    };
    let icon = if up {
        "thumbs-up-symbolic"
    } else {
        "thumbs-down-symbolic"
    };
    // Use the theme's thumb icon where it has one, else the thumb character. Either
    // one is the button's child, never its label. A screen reader reads the
    // button's name, "Looks good" or "Looks bad", set below.
    let has_icon = gtk::gdk::Display::default()
        .is_some_and(|d| gtk::IconTheme::for_display(&d).has_icon(icon));
    let face: gtk::Widget = if has_icon {
        gtk::Image::from_icon_name(icon).upcast()
    } else {
        gtk::Label::new(Some(if up { "\u{1f44d}" } else { "\u{1f44e}" })).upcast()
    };
    let button = gtk::ToggleButton::builder()
        .child(&face)
        .active(pair.marked == Some(verdict) && !pair.mark_stale)
        .css_classes(if has_icon {
            vec!["flat", "image-button"]
        } else {
            vec!["flat"]
        })
        .tooltip_text(if up {
            tr!("Looks good: mark this join good, press again to take the mark away")
        } else {
            tr!("Looks bad: mark this join bad, press again to take the mark away")
        })
        .build();
    let id = if up {
        ids::join_check_good(index)
    } else {
        ids::join_check_bad(index)
    };
    identify_named(&button, &id, label);
    let shell = shell.clone();
    let (left, right) = (pair.left.clone(), pair.right.clone());
    button.connect_clicked(move |_| {
        if let Some(shell) = shell.upgrade() {
            shell.mark_join(&left, &right, verdict);
        }
    });
    button
}

/// The link button of a pair's row: Connect, as `font join connect` does.
fn connect_button(
    shell: &Weak<Shell>,
    pair: &loveletter_font::cursive::PairScore,
    index: usize,
) -> gtk::Button {
    let button = gtk::Button::builder()
        .icon_name("insert-link-symbolic")
        .css_classes(vec!["flat"])
        .tooltip_text(tr!(
            "Connect: lengthen the exit stroke until this pair's ink meets"
        ))
        .build();
    identify_named(&button, &ids::join_check_connect(index), tr!("Connect"));
    let shell = shell.clone();
    let (left, right) = (pair.left.clone(), pair.right.clone());
    button.connect_clicked(move |_| {
        if let Some(shell) = shell.upgrade() {
            shell.connect_join(&left, &right);
        }
    });
    button
}

impl JoinCheckView {
    /// End the reading in progress, because the dialog closes or the app quits.
    pub fn cancel_legibility(&self) {
        self.reading.borrow_mut().cancel();
    }

    /// Set the line about the marks: how many there are, or what learning found.
    pub fn set_learned(&self, text: &str) {
        self.learned.set_label(text);
    }

    /// Offer Clear Marks while a pair is marked.
    pub fn set_can_clear(&self, marked: bool) {
        self.clear.set_sensitive(marked);
    }

    /// Measure how legible this font's test words are, off the main thread. The
    /// reading starts now, or once the reading in progress ends. A timer collects the result.
    pub fn read_legibility(&self, font: Font) {
        self.reading.borrow_mut().ask(font);
        self.legibility
            .set_label(&ids::join_check_legibility_reading());
        if self.spinner.parent().is_none() {
            self.legibility_row.append(&self.spinner);
            self.spinner.set_spinning(true);
        }
        if self.polling.replace(true) {
            return;
        }
        let reading = self.reading.clone();
        let polling = self.polling.clone();
        let legibility = self.legibility.clone();
        let misread = self.misread.clone();
        let row = self.legibility_row.clone();
        let spinner = self.spinner.clone();
        gtk::glib::timeout_add_local(std::time::Duration::from_millis(100), move || {
            let result = reading.borrow_mut().poll();
            if let Some(result) = result {
                show_legibility(&legibility, &misread, result);
            } else if let Some(step) = loveletter_font::progress::beside() {
                // Still reading: the line says the reader's latest step, as
                // the CLI prints it.
                legibility.set_label(&ids::join_check_legibility_step(&step));
            }
            if reading.borrow().busy() {
                gtk::glib::ControlFlow::Continue
            } else {
                if spinner.parent().is_some() {
                    spinner.set_spinning(false);
                    row.remove(&spinner);
                }
                polling.set(false);
                gtk::glib::ControlFlow::Break
            }
        });
    }

    /// Show the scored pairs, worst first, one pressable line each with its
    /// coloured mark, and the whole list as the list's accessible description.
    /// `stale`: an older Loveletter drew the forms, and the summary
    /// reports that (`joins` in `font join check`).
    pub fn set_check(&self, check: &JoinCheck, stale: bool) {
        while let Some(child) = self.list.first_child() {
            self.list.remove(&child);
        }
        let mut summary = ids::join_check_summary(check.pairs_scored, check.worst, check.median);
        if stale {
            summary.push_str(" \u{b7} ");
            summary.push_str(&ids::join_check_stale_line());
        }
        self.summary.set_label(&summary);
        let mut lines: Vec<String> = check
            .pairs
            .iter()
            .map(|p| {
                ids::join_check_marked_line(
                    &ids::join_check_line(&p.left, &p.right, p.score, &p.fix),
                    p.marked,
                    p.mark_stale,
                    &p.marked_by,
                    &p.mark_implied_by,
                )
            })
            .collect();
        // After the pairs come the faults in the letters' own drawings that the
        // joins reveal (`drawing_faults`). Each fault gets a row with no thumbs.
        // Pressing the row opens the letter, as a pair's row does.
        lines.extend(check.drawing_faults.iter().map(ids::join_check_fault_line));
        self.list
            .update_property(&[Property::Description(&lines.join("\n"))]);
        for (i, (pair, line)) in check.pairs.iter().zip(&lines).enumerate() {
            let mark = gtk::Label::builder()
                .label("\u{25cf}")
                .css_classes(vec![mark_class(pair.score)])
                .build();
            let label = gtk::Label::builder()
                .label(line)
                .xalign(0.0)
                .hexpand(true)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .build();
            let row = gtk::Box::builder()
                .orientation(gtk::Orientation::Horizontal)
                .spacing(6)
                .build();
            row.append(&mark);
            row.append(&label);
            let button = gtk::Button::builder()
                .child(&row)
                .hexpand(true)
                .css_classes(vec!["flat"])
                .tooltip_text(tr!("Open the letter at fault in the editor"))
                .build();
            // The row shows a coloured mark before the line; its name is the
            // line alone.
            identify(&button, &ids::join_check_row(i));
            button.update_property(&[Property::Label(line)]);
            let shell = self.shell.clone();
            let letter = pair.at_fault.clone();
            button.connect_clicked(move |_| {
                if let Some(shell) = shell.upgrade()
                    && !letter.is_empty()
                {
                    shell.open_editor(&letter);
                }
            });
            let line_row = gtk::Box::builder()
                .orientation(gtk::Orientation::Horizontal)
                .spacing(2)
                .build();
            line_row.append(&button);
            line_row.append(&connect_button(&self.shell, pair, i));
            line_row.append(&thumb(&self.shell, pair, true, i));
            line_row.append(&thumb(&self.shell, pair, false, i));
            self.list.append(&line_row);
        }
        for (k, fault) in check.drawing_faults.iter().enumerate() {
            let i = check.pairs.len() + k;
            let line = &lines[i];
            // A fault in a letter's drawing gets the same mark as the worst pair.
            let mark = gtk::Label::builder()
                .label("\u{25cf}")
                .css_classes(vec![mark_class(f64::MAX)])
                .build();
            let label = gtk::Label::builder()
                .label(line)
                .xalign(0.0)
                .hexpand(true)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .build();
            let row = gtk::Box::builder()
                .orientation(gtk::Orientation::Horizontal)
                .spacing(6)
                .build();
            row.append(&mark);
            row.append(&label);
            let button = gtk::Button::builder()
                .child(&row)
                .hexpand(true)
                .css_classes(vec!["flat"])
                .tooltip_text(tr!("Open the letter at fault in the editor"))
                .build();
            // The row shows a coloured mark before the line; its name is the
            // line alone.
            identify(&button, &ids::join_check_row(i));
            button.update_property(&[Property::Label(line)]);
            let shell = self.shell.clone();
            let letter = fault.glyph.clone();
            button.connect_clicked(move |_| {
                if let Some(shell) = shell.upgrade() {
                    shell.open_editor(&letter);
                }
            });
            self.list.append(&button);
        }
    }
}

pub fn show(shell: Rc<Shell>) {
    let joined = shell
        .with_font(loveletter_font::cursive::is_joined)
        .unwrap_or(false);
    if !joined {
        shell.set_status(tr!(
            "Open or create a font whose letters join to check its joins."
        ));
        return;
    }
    let list = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(2)
        .accessible_role(gtk::AccessibleRole::List)
        .build();
    identify_named(&list, ids::JOIN_CHECK_TABLE, tr!("Joined pairs"));
    let scrolled = gtk::ScrolledWindow::builder()
        .child(&list)
        .vexpand(true)
        .hexpand(true)
        .min_content_height(380)
        .build();
    // With no row to take the focus, the pane takes it; it then reads as
    // the list that it holds.
    crate::identifier::name_pane(&scrolled, tr!("Joined pairs"));

    let close = gtk::Button::with_label(tr!("Close"));
    identify(&close, ids::JOIN_CHECK_CLOSE);
    let summary = gtk::Label::builder()
        .xalign(0.0)
        .hexpand(true)
        .css_classes(vec!["dim-label"])
        .build();
    identify(&summary, ids::JOIN_CHECK_SUMMARY);
    let buttons = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .build();
    let learn = gtk::Button::with_label(tr!("Learn from My Marks"));
    identify(&learn, ids::JOIN_CHECK_LEARN);
    learn.set_tooltip_text(Some(tr!(
        "Fit the join scores to the pairs you marked: every pair marked bad then scores worse than every pair marked good"
    )));
    let shell_for_learn = Rc::downgrade(&shell);
    learn.connect_clicked(move |_| {
        if let Some(shell) = shell_for_learn.upgrade() {
            shell.learn_join_marks();
        }
    });
    let clear = gtk::Button::with_label(tr!("Clear Marks"));
    identify(&clear, ids::JOIN_CHECK_CLEAR_MARKS);
    clear.set_tooltip_text(Some(tr!("Take every mark away, in one undo step")));
    clear.set_sensitive(false);
    let shell_for_clear = Rc::downgrade(&shell);
    clear.connect_clicked(move |_| {
        if let Some(shell) = shell_for_clear.upgrade() {
            shell.clear_join_marks();
        }
    });
    buttons.append(&summary);
    buttons.append(&clear);
    buttons.append(&learn);
    buttons.append(&close);

    let legibility = gtk::Label::builder()
        .xalign(0.0)
        .wrap(true)
        .label(ids::join_check_legibility_reading())
        .build();
    identify(&legibility, ids::JOIN_CHECK_LEGIBILITY);
    let legibility_row = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .build();
    legibility_row.append(&legibility);
    // The spinner reports itself as a progress bar to the accessibility tree. With a
    // spinner's default role it would have no name for a screen reader to announce.
    let spinner = gtk::Spinner::builder()
        .accessible_role(gtk::AccessibleRole::ProgressBar)
        .tooltip_text(ids::join_check_legibility_reading())
        .build();
    identify_named(
        &spinner,
        ids::JOIN_CHECK_READING,
        &ids::join_check_legibility_reading(),
    );
    let misread = gtk::Label::builder()
        .xalign(0.0)
        .wrap(true)
        .selectable(true)
        .css_classes(vec!["dim-label", "caption"])
        .tooltip_text(tr!("Test words the platform's text recogniser misread"))
        .build();
    identify(&misread, ids::JOIN_CHECK_MISREAD);
    let learned = gtk::Label::builder()
        .xalign(0.0)
        .wrap(true)
        .selectable(true)
        .css_classes(vec!["caption"])
        .build();
    identify(&learned, ids::JOIN_CHECK_LEARNED);

    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(12)
        .margin_start(20)
        .margin_end(20)
        .margin_top(20)
        .margin_bottom(20)
        .build();
    content.append(&scrolled);
    content.append(&learned);
    content.append(&legibility_row);
    content.append(&misread);
    content.append(&buttons);

    let dialog = adw::Dialog::builder()
        // Always floating. A dialog that GTK presents as a bottom sheet loses its
        // accessible name, and a screen reader then announces an unnamed dialog.
        .presentation_mode(adw::DialogPresentationMode::Floating)
        .title(tr!("Join Check"))
        .content_width(760)
        .content_height(520)
        .build();
    identify(&dialog, ids::JOIN_CHECK_SHEET);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&content));
    dialog.set_child(Some(&toolbar));

    let view = JoinCheckView {
        list,
        summary,
        legibility,
        legibility_row,
        spinner,
        misread,
        learned,
        clear,
        reading: Default::default(),
        polling: Default::default(),
        shell: Rc::downgrade(&shell),
    };
    shell.set_join_check_view(Some(view));
    shell.refresh_join_check_view();

    let dialog_for_close = dialog.clone();
    close.connect_clicked(move |_| {
        dialog_for_close.close();
    });
    let shell_for_closed = Rc::downgrade(&shell);
    dialog.connect_closed(move |_| {
        if let Some(shell) = shell_for_closed.upgrade() {
            shell.set_join_check_view(None);
        }
    });

    crate::app::present_named(&dialog, &shell.window);
}
