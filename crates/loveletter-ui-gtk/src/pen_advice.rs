//! The "Pen Advice" dialog. It shows the pen that loveletter reads off the
//! font's own loops and joins, what is wrong with that pen, and better pens
//! ranked best first, as `loveletter font pen advice` reports them. The reading
//! takes seconds, so it runs off the main thread while the dialog shows that it
//! is reading, and Close cancels it. Apply sets the chosen pen as one undo
//! step. The write also runs off the main thread, because a new pen draws every
//! letter again, and the dialog shows that it is writing.

use loveletter_font::pen_advice::PenAdvice;
use loveletter_font::{BackgroundTask, Polled};
use loveletter_ui_text::tr;
use std::cell::RefCell;
use std::rc::Rc;

use gtk::accessible::Property;
use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;
use loveletter_ui_ids as ids;

use crate::app::{Shell, plain_error};
use crate::identifier::{identify, identify_named};

/// Open the dialog over `parent` (the main window, or the editor's when
/// the editor's button opened it) and start reading the open font.
pub fn show(shell: Rc<Shell>, parent: &impl IsA<gtk::Widget>) {
    let Some(font) = shell.font_now() else {
        shell.set_status(tr!("Open or create a font to ask about its pen."));
        return;
    };

    let problems = gtk::Label::builder()
        .label(ids::pen_advice_reading_line())
        .xalign(0.0)
        .wrap(true)
        .selectable(true)
        .hexpand(true)
        .build();
    identify(&problems, ids::PEN_ADVICE_PROBLEMS);
    // Shows work under way, to the eye and to a screen reader.
    let spinner = gtk::Spinner::builder()
        .spinning(true)
        .accessible_role(gtk::AccessibleRole::ProgressBar)
        .tooltip_text(ids::pen_advice_reading_line())
        .build();
    spinner.update_property(&[Property::Label(ids::pen_advice_reading_line())]);
    let problems_row = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .build();
    problems_row.append(&problems);
    problems_row.append(&spinner);

    let list = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::Single)
        .css_classes(vec!["boxed-list"])
        .build();
    identify_named(&list, ids::PEN_ADVICE_CANDIDATES, tr!("Better pens"));
    // The row that the person presses or activates (Return, a click) is the chosen one.
    list.connect_row_activated(|list, row| list.select_row(Some(row)));
    let scrolled = gtk::ScrolledWindow::builder()
        .child(&list)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .min_content_height(200)
        .vexpand(true)
        .build();
    // With no row to take the focus, the pane takes it; it then reads as
    // the list that it holds.
    crate::identifier::name_pane(&scrolled, tr!("Better pens"));

    let command = gtk::Label::builder()
        .label("")
        .xalign(0.0)
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .selectable(true)
        .css_classes(vec!["monospace", "dim-label"])
        .build();
    identify(&command, ids::PEN_ADVICE_COMMAND);

    // Why Apply was refused, when it is.
    let error = gtk::Label::builder()
        .label("")
        .xalign(0.0)
        .wrap(true)
        .css_classes(vec!["error"])
        .visible(false)
        .build();

    let close = button(tr!("Close"), ids::PEN_ADVICE_CLOSE);
    let apply = button(tr!("Apply"), ids::PEN_ADVICE_APPLY);
    apply.add_css_class("suggested-action");
    apply.set_sensitive(false);
    let buttons = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .halign(gtk::Align::End)
        .build();
    buttons.append(&close);
    buttons.append(&apply);

    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(12)
        .margin_start(20)
        .margin_end(20)
        .margin_top(20)
        .margin_bottom(20)
        .build();
    content.append(&problems_row);
    content.append(&scrolled);
    content.append(&command);
    content.append(&error);
    content.append(&buttons);

    let dialog = adw::Dialog::builder()
        // Always floating: when presented as a bottom sheet, a dialog loses
        // its accessible name, and a screen reader announces an unnamed dialog.
        .presentation_mode(adw::DialogPresentationMode::Floating)
        .title(tr!("Pen Advice"))
        .content_width(640)
        .content_height(480)
        .build();
    identify(&dialog, ids::PEN_ADVICE_SHEET);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&content));
    dialog.set_child(Some(&toolbar));
    dialog.set_default_widget(Some(&apply));
    dialog.set_focus(Some(&close));

    let advice: Rc<RefCell<Option<PenAdvice>>> = Rc::new(RefCell::new(None));

    // The command for the chosen row, shown under the list.
    let advice_for_row = advice.clone();
    let command_for_row = command.clone();
    let apply_for_row = apply.clone();
    list.connect_row_selected(move |_, row| {
        let chosen = row.and_then(|row| {
            let index = usize::try_from(row.index()).ok()?;
            advice_for_row
                .borrow()
                .as_ref()?
                .candidates
                .get(index)
                .map(|c| c.command.clone())
        });
        apply_for_row.set_sensitive(chosen.is_some());
        command_for_row.set_label(chosen.as_deref().unwrap_or(""));
    });

    // The reading runs off the main thread, and a timer collects it. Closing
    // the dialog cancels it, so it stops at once rather than keep reading for
    // nobody.
    type Task = BackgroundTask<loveletter_font::Result<PenAdvice>>;
    let reading = BackgroundTask::start_apart(move |cancelled| {
        loveletter_font::pen_advice::advise_until(&font, &|| {
            cancelled.load(std::sync::atomic::Ordering::Relaxed)
        })
    });
    let task: Rc<RefCell<Option<Task>>> = Rc::new(RefCell::new(Some(reading)));
    let task_for_poll = task.clone();
    let advice_for_poll = advice.clone();
    let (list_for_poll, problems_for_poll) = (list.clone(), problems.clone());
    let spinner_for_poll = spinner.clone();
    gtk::glib::timeout_add_local(std::time::Duration::from_millis(100), move || {
        let polled = match task_for_poll.borrow().as_ref() {
            Some(running) => running.poll(),
            // The dialog closed, so there is nothing to show the result in.
            None => return gtk::glib::ControlFlow::Break,
        };
        let outcome = match polled {
            Polled::Running => return gtk::glib::ControlFlow::Continue,
            Polled::Done(outcome) => outcome,
            Polled::Stopped => return gtk::glib::ControlFlow::Break,
        };
        task_for_poll.borrow_mut().take();
        // Hidden, not removed: the spinner turns again while Apply writes.
        spinner_for_poll.set_spinning(false);
        spinner_for_poll.set_visible(false);
        match outcome {
            Ok(found) => {
                show_advice(&problems_for_poll, &list_for_poll, &found);
                *advice_for_poll.borrow_mut() = Some(found);
                if let Some(first) = list_for_poll.row_at_index(0) {
                    list_for_poll.select_row(Some(&first));
                }
            }
            Err(e) => problems_for_poll.set_label(&plain_error(tr!("Could not read the pen"), &e)),
        }
        gtk::glib::ControlFlow::Break
    });

    let dialog_for_close = dialog.clone();
    close.connect_clicked(move |_| {
        dialog_for_close.close();
    });
    dialog.connect_closed(move |_| {
        if let Some(running) = task.borrow_mut().take() {
            running.cancel();
        }
    });

    let writing = PenWriting {
        dialog: dialog.clone(),
        problems: problems.clone(),
        spinner: spinner.clone(),
        list: list.clone(),
        close: close.clone(),
        apply: apply.clone(),
        error,
        findings: String::new(),
    };
    let list_for_apply = list.clone();
    apply.connect_clicked(move |_| {
        let Some(op) = list_for_apply.selected_row().and_then(|row| {
            let index = usize::try_from(row.index()).ok()?;
            advice
                .borrow()
                .as_ref()?
                .candidates
                .get(index)
                .map(|c| c.op.clone())
        }) else {
            return;
        };
        shell.write_pen(
            op,
            PenWriting {
                findings: writing.problems.label().to_string(),
                ..writing.clone()
            },
        );
    });

    crate::app::present_named(&dialog, parent);
}

/// The dialog while Apply writes the chosen pen off the main thread (see
/// `Shell::write_pen`). It shows that it is writing, and its spinner turns.
/// Nothing in it responds until the write is done, because a write is never
/// cancelled halfway. Then it closes, or it reports why the write failed and
/// is usable again.
#[derive(Debug, Clone)]
pub struct PenWriting {
    dialog: adw::Dialog,
    problems: gtk::Label,
    spinner: gtk::Spinner,
    list: gtk::ListBox,
    close: gtk::Button,
    apply: gtk::Button,
    error: gtk::Label,
    /// What the reading found, shown again when the write fails.
    findings: String,
}

impl PenWriting {
    /// Report that the pen is being written; nothing responds meanwhile.
    pub fn start(&self) {
        self.error.set_visible(false);
        self.problems.set_label(&ids::writing_font_line());
        self.spinner
            .update_property(&[Property::Label(&ids::writing_font_line())]);
        self.spinner.set_visible(true);
        self.spinner.set_spinning(true);
        self.set_sensitive(false);
    }

    /// The pen is written, so the dialog closes.
    pub fn close(&self) {
        self.dialog.force_close();
    }

    /// The write failed: report why, show the findings again, and make the
    /// dialog usable again.
    pub fn failed(&self, text: &str) {
        self.spinner.set_spinning(false);
        self.spinner.set_visible(false);
        self.problems.set_label(&self.findings);
        self.error.set_label(text);
        self.error.set_visible(true);
        self.set_sensitive(true);
    }

    fn set_sensitive(&self, sensitive: bool) {
        self.dialog.set_can_close(sensitive);
        self.list.set_sensitive(sensitive);
        self.close.set_sensitive(sensitive);
        self.apply.set_sensitive(sensitive);
    }
}

/// Show what the reading found, one line each, and the better pens as rows.
/// When there are none, the list reports that.
fn show_advice(problems: &gtk::Label, list: &gtk::ListBox, advice: &PenAdvice) {
    let mut lines = vec![ids::pen_advice_problems_line(advice.problems)];
    lines.extend(advice.found.iter().map(|p| p.message.clone()));
    problems.set_label(&lines.join("\n"));

    let rows: Vec<String> = advice
        .candidates
        .iter()
        .map(|c| {
            ids::pen_candidate_line(
                &c.change,
                c.problems,
                c.closed_loops,
                c.hairline_joins,
                c.faint_hairlines,
            )
        })
        .collect();
    for (i, line) in rows.iter().enumerate() {
        let label = gtk::Label::builder()
            .label(line)
            .xalign(0.0)
            .wrap(true)
            .margin_start(8)
            .margin_end(8)
            .margin_top(6)
            .margin_bottom(6)
            .build();
        let row = gtk::ListBoxRow::builder().child(&label).build();
        identify(&row, &ids::pen_advice_candidate(i));
        // A row is named by the line that it shows.
        row.update_property(&[Property::Label(line)]);
        list.append(&row);
    }
    let said = if rows.is_empty() {
        let none = if advice.problems == 0 {
            ids::pen_advice_problems_line(0)
        } else {
            ids::pen_advice_none_better_line().to_owned()
        };
        let placeholder = gtk::Label::builder()
            .label(&none)
            .wrap(true)
            .margin_top(12)
            .margin_bottom(12)
            .css_classes(vec!["dim-label"])
            .build();
        list.set_placeholder(Some(&placeholder));
        none
    } else {
        rows.join("\n")
    };
    list.update_property(&[Property::Description(&said)]);
}

fn button(title: &str, id: &str) -> gtk::Button {
    let button = gtk::Button::builder().label(title).build();
    identify(&button, id);
    button
}
