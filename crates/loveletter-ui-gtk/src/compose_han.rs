//! Font › Compose Han…: the dialog runs one of two commands as one undo step.
//! `font compose --han <n>` composes the most frequent ideographs that the
//! font lacks, on the list that it is scored on. `font compose --han
//! --missing [--block <range>] [--placeholders]` composes every character of
//! a block that the font lacks. The dialog also sets the frequency list that
//! the font is scored on (`font coverage --save-frequency <file>`,
//! `font coverage --clear-frequency`), each as its own undo step.
//!
//! Compose is grey while the form cannot succeed, and the line under the form
//! explains why. The work runs off the main thread (see
//! [`Shell::start_compose_han`]). The form turns grey, a bar pulses, and
//! Cancel can stop the work until the font is being written.

use std::cell::Cell;
use std::path::Path;
use std::rc::{Rc, Weak};

use gtk::accessible::Property;
use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;
use loveletter_font::Op;
use loveletter_font::han_frequency::{SavedFrequencyList, read_frequency_file};
use loveletter_font::han_missing::{Block, HanRequest};
use loveletter_ui_ids as ids;
use loveletter_ui_text::{tr, trf};

use crate::app::{Shell, plain_error};
use crate::identifier::{identify, identify_named};

/// The dialog and every control that the work reads or greys out.
#[derive(Debug)]
pub struct ComposeHanDialog {
    shell: Weak<Shell>,
    dialog: adw::Dialog,
    what: gtk::DropDown,
    count: gtk::Entry,
    block: gtk::Entry,
    placeholders: gtk::CheckButton,
    frequency: gtk::Label,
    file: gtk::Entry,
    choose: gtk::Button,
    save: gtk::Button,
    clear: gtk::Button,
    progress: gtk::Label,
    bar: gtk::ProgressBar,
    cancel: gtk::Button,
    apply: gtk::Button,
    /// The work is in progress, so the form stays grey.
    working: Cell<bool>,
}

/// Build the dialog over the main window and keep it in the shell.
pub fn show(shell: &Rc<Shell>) {
    if shell.compose_han_open() {
        return;
    }
    if shell.with_font(|_| ()).is_none() {
        shell.set_status(tr!("Open or create a font first."));
        return;
    }
    let form = gtk::Grid::builder()
        .row_spacing(12)
        .column_spacing(8)
        .build();
    let caption = |title: &str, row: i32, target: &gtk::Widget| {
        let label = gtk::Label::builder()
            .label(title)
            .xalign(1.0)
            .mnemonic_widget(target)
            .build();
        form.attach(&label, 0, row, 1, 1);
    };

    let titles = [
        ids::compose_han_what_frequent(),
        ids::compose_han_what_missing(),
    ];
    let refs: Vec<&str> = titles.iter().map(String::as_str).collect();
    let what = gtk::DropDown::from_strings(&refs);
    what.set_hexpand(true);
    identify(&what, ids::COMPOSE_HAN_WHAT);
    caption(tr!("Compose:"), 0, what.upcast_ref());
    form.attach(&what, 1, 0, 2, 1);

    let count = gtk::Entry::builder().text("100").hexpand(true).build();
    count.set_input_purpose(gtk::InputPurpose::Digits);
    identify_named(&count, ids::COMPOSE_HAN_COUNT, tr!("How many:"));
    caption(tr!("How many:"), 1, count.upcast_ref());
    form.attach(&count, 1, 1, 2, 1);

    let block = gtk::Entry::builder()
        .text(ids::COMPOSE_HAN_DEFAULT_BLOCK)
        .hexpand(true)
        .sensitive(false)
        .build();
    identify_named(&block, ids::COMPOSE_HAN_BLOCK, tr!("Block:"));
    caption(tr!("Block:"), 2, block.upcast_ref());
    form.attach(&block, 1, 2, 2, 1);

    let placeholders = gtk::CheckButton::builder()
        .label(tr!(
            "Add a placeholder cross for each part nothing drawn looks like"
        ))
        .sensitive(false)
        .build();
    identify(&placeholders, ids::COMPOSE_HAN_PLACEHOLDERS);
    form.attach(&placeholders, 1, 3, 2, 1);

    let frequency = gtk::Label::builder().xalign(0.0).wrap(true).build();
    identify(&frequency, ids::COMPOSE_HAN_FREQUENCY);
    caption(tr!("Frequency list:"), 4, frequency.upcast_ref());
    form.attach(&frequency, 1, 4, 2, 1);

    let file = gtk::Entry::builder()
        .placeholder_text(tr!("A file of one character per line, most frequent first"))
        .hexpand(true)
        .build();
    identify_named(
        &file,
        ids::COMPOSE_HAN_FREQUENCY_FILE,
        tr!("Frequency list:"),
    );
    let choose = button(tr!("Choose\u{2026}"), ids::COMPOSE_HAN_FREQUENCY_CHOOSE);
    form.attach(&file, 1, 5, 1, 1);
    form.attach(&choose, 2, 5, 1, 1);

    let save = button(tr!("Save with Font"), ids::COMPOSE_HAN_FREQUENCY_SAVE);
    save.set_sensitive(false);
    let clear = button(tr!("Use Built-in"), ids::COMPOSE_HAN_FREQUENCY_CLEAR);
    let list_buttons = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .build();
    list_buttons.append(&save);
    list_buttons.append(&clear);
    form.attach(&list_buttons, 1, 6, 2, 1);

    let intro = gtk::Label::builder()
        .label(tr!(
            "Composes the characters from their structures (Henry Chan's, MIT): the parts first, as one undo step."
        ))
        .xalign(0.0)
        .wrap(true)
        .build();
    let progress = gtk::Label::builder().xalign(0.0).wrap(true).build();
    identify(&progress, ids::COMPOSE_HAN_PROGRESS);
    let bar = gtk::ProgressBar::builder().visible(false).build();
    bar.update_property(&[Property::Label(&ids::compose_han_title())]);

    let cancel = button(tr!("Cancel"), ids::COMPOSE_HAN_CANCEL);
    let apply = button(tr!("Compose"), ids::COMPOSE_HAN_APPLY);
    apply.add_css_class("suggested-action");
    // The GNOME order: Cancel on the left, the action on the right.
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
    content.append(&intro);
    content.append(&form);
    content.append(&progress);
    content.append(&bar);
    content.append(&buttons);

    let dialog = adw::Dialog::builder()
        // Always floating, so that a screen reader announces the name of the dialog.
        .presentation_mode(adw::DialogPresentationMode::Floating)
        .title(ids::compose_han_title())
        .content_width(520)
        // Escape and the close button ask first, as Cancel does: the work may
        // already be writing, and then the dialog stays.
        .can_close(false)
        .build();
    identify(&dialog, ids::COMPOSE_HAN_SHEET);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&content));
    dialog.set_child(Some(&toolbar));
    dialog.set_default_widget(Some(&apply));
    dialog.set_focus(Some(&what));

    let sheet = Rc::new(ComposeHanDialog {
        shell: Rc::downgrade(shell),
        dialog: dialog.clone(),
        what: what.clone(),
        count: count.clone(),
        block: block.clone(),
        placeholders,
        frequency,
        file: file.clone(),
        choose: choose.clone(),
        save: save.clone(),
        clear: clear.clone(),
        progress,
        bar,
        cancel: cancel.clone(),
        apply: apply.clone(),
        working: Cell::new(false),
    });

    let s = Rc::downgrade(&sheet);
    what.connect_selected_notify(move |_| {
        if let Some(s) = s.upgrade() {
            s.follow_form();
        }
    });
    for entry in [&count, &block] {
        let s = Rc::downgrade(&sheet);
        entry.connect_changed(move |_| {
            if let Some(s) = s.upgrade() {
                s.follow_form();
            }
        });
        // Return in a field starts composing, as the default button would.
        let s = Rc::downgrade(&sheet);
        entry.connect_activate(move |_| {
            if let Some(s) = s.upgrade() {
                s.compose();
            }
        });
    }
    let s = Rc::downgrade(&sheet);
    file.connect_changed(move |_| {
        if let Some(s) = s.upgrade() {
            s.follow_form();
        }
    });
    let s = Rc::downgrade(&sheet);
    file.connect_activate(move |_| {
        if let Some(s) = s.upgrade() {
            s.save_list();
        }
    });
    let s = Rc::downgrade(&sheet);
    choose.connect_clicked(move |_| {
        let Some(s) = s.upgrade() else {
            return;
        };
        let Some(shell) = s.shell.upgrade() else {
            return;
        };
        let picker = gtk::FileDialog::builder()
            .title(tr!("Choose the frequency list to save with the font"))
            .build();
        let target = s.file.clone();
        picker.open(
            Some(&shell.window),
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
    let s = Rc::downgrade(&sheet);
    save.connect_clicked(move |_| {
        if let Some(s) = s.upgrade() {
            s.save_list();
        }
    });
    let s = Rc::downgrade(&sheet);
    clear.connect_clicked(move |_| {
        if let Some(s) = s.upgrade() {
            s.clear_list();
        }
    });
    let s = Rc::downgrade(&sheet);
    apply.connect_clicked(move |_| {
        if let Some(s) = s.upgrade() {
            s.compose();
        }
    });
    let s = Rc::downgrade(&sheet);
    cancel.connect_clicked(move |_| {
        if let Some(s) = s.upgrade() {
            s.ask_to_close();
        }
    });
    let s = Rc::downgrade(&sheet);
    dialog.connect_close_attempt(move |_| {
        if let Some(s) = s.upgrade() {
            s.ask_to_close();
        }
    });

    // The list that the font is scored on can change while the dialog is open
    // (an agent saves one, or Undo takes one back), and the line follows it.
    let s = Rc::downgrade(&sheet);
    gtk::glib::timeout_add_local(std::time::Duration::from_millis(500), move || {
        match s.upgrade() {
            Some(s) => {
                s.follow_list();
                gtk::glib::ControlFlow::Continue
            }
            None => gtk::glib::ControlFlow::Break,
        }
    });

    sheet.follow_list();
    sheet.follow_form();
    shell.keep_compose_han(sheet.clone());
    crate::app::present_named(&dialog, &shell.window);
}

impl ComposeHanDialog {
    fn missing_chosen(&self) -> bool {
        self.what.selected() == 1
    }

    /// What the form asks for, or why it cannot be composed.
    fn request(&self) -> Result<HanRequest, String> {
        if self.missing_chosen() {
            let block = Block::parse(&self.block.text())
                .map_err(|_| ids::compose_han_invalid_block_line())?;
            Ok(HanRequest::Missing {
                block,
                placeholders: self.placeholders.is_active(),
            })
        } else {
            match self.count.text().trim().parse::<usize>() {
                Ok(n) if n > 0 => Ok(HanRequest::Frequent(n)),
                _ => Err(ids::compose_han_invalid_count_line()),
            }
        }
    }

    /// The form changed. The fields that belong to the other choice turn grey.
    /// Compose stays grey, with the reason under the form, while the form
    /// cannot succeed.
    fn follow_form(&self) {
        if self.working.get() {
            return;
        }
        let missing = self.missing_chosen();
        self.count.set_sensitive(!missing);
        self.block.set_sensitive(missing);
        self.placeholders.set_sensitive(missing);
        self.save.set_sensitive(!self.file.text().trim().is_empty());
        let reason = self.request().err().unwrap_or_default();
        if self.progress.label() != reason {
            self.progress.set_label(&reason);
        }
        self.apply.set_sensitive(reason.is_empty());
    }

    /// Show which list the font is scored on. Use Built-in is grey when that is
    /// already the built-in lists.
    fn follow_list(&self) {
        let Some(shell) = self.shell.upgrade() else {
            return;
        };
        let saved = shell
            .with_font(|f| {
                f.frequency_list
                    .as_ref()
                    .map(|l| (l.name.clone(), l.characters.chars().count()))
            })
            .flatten();
        let line = ids::compose_han_frequency_line(saved.as_ref().map(|(n, c)| (n.as_str(), *c)));
        if self.frequency.label() != line {
            self.frequency.set_label(&line);
        }
        self.clear
            .set_sensitive(saved.is_some() && !self.working.get());
    }

    /// Save with Font: save the typed list with the font, as `font coverage
    /// --save-frequency <file>` saves it, in one undo step.
    fn save_list(&self) {
        let Some(shell) = self.shell.upgrade() else {
            return;
        };
        let typed = self.file.text().trim().to_owned();
        if typed.is_empty() || self.working.get() {
            return;
        }
        let failed = tr!("Could not save the frequency list");
        let list = match read_frequency_file(Path::new(&typed)) {
            Ok(list) => list,
            Err(e) => return shell.set_status(&plain_error(failed, &e)),
        };
        let saved = SavedFrequencyList::from_list(&list);
        let name = saved.name.clone();
        let op = Op::SetFrequencyList { list: Some(saved) };
        match shell.op_execute(op, failed) {
            Ok(()) => shell.set_status(&trf!("Saved the frequency list {} with the font", name)),
            Err(text) => shell.set_status(&text),
        }
        self.follow_list();
    }

    /// Use Built-in: forget the saved list, as `font coverage
    /// --clear-frequency` forgets it, in one undo step.
    fn clear_list(&self) {
        let Some(shell) = self.shell.upgrade() else {
            return;
        };
        if self.working.get() {
            return;
        }
        let op = Op::SetFrequencyList { list: None };
        match shell.op_execute(op, tr!("Could not save the frequency list")) {
            Ok(()) => shell.set_status(tr!("The font is judged on the built-in lists again")),
            Err(text) => shell.set_status(&text),
        }
        self.follow_list();
    }

    /// Compose: the form turns grey, and the work starts off the main thread.
    fn compose(&self) {
        if self.working.get() {
            return;
        }
        let Ok(request) = self.request() else {
            return;
        };
        let Some(shell) = self.shell.upgrade() else {
            return;
        };
        if !shell.start_compose_han(request) {
            return;
        }
        self.working.set(true);
        for widget in [
            self.what.upcast_ref::<gtk::Widget>(),
            self.count.upcast_ref(),
            self.block.upcast_ref(),
            self.placeholders.upcast_ref(),
            self.file.upcast_ref(),
            self.choose.upcast_ref(),
            self.save.upcast_ref(),
            self.clear.upcast_ref(),
            self.apply.upcast_ref(),
        ] {
            widget.set_sensitive(false);
        }
        self.bar.set_visible(true);
        self.show_progress(false);
        self.dialog.set_focus(Some(&self.cancel));
    }

    /// Show what the work is doing, and pulse the bar so that the person sees
    /// that the app is working. Once the work writes the font, Cancel can no
    /// longer stop it, so it turns grey instead of promising what it cannot do.
    pub fn show_progress(&self, writing: bool) {
        let line = ids::compose_han_progress_line(writing);
        if self.progress.label() != line {
            self.progress.set_label(&line);
        }
        self.bar.pulse();
        if writing && self.cancel.is_sensitive() {
            self.cancel.set_sensitive(false);
        }
    }

    /// Cancel, Escape or the close button. Before Compose, the dialog closes
    /// and nothing has changed. While the work runs, it is cancelled if it is
    /// not writing yet.
    fn ask_to_close(&self) {
        match self.shell.upgrade() {
            Some(shell) if self.working.get() => shell.cancel_compose_han(),
            Some(shell) => shell.drop_compose_han(),
            None => self.close(),
        }
    }

    /// Close the dialog.
    pub fn close(&self) {
        self.dialog.force_close();
    }
}

fn button(title: &str, id: &str) -> gtk::Button {
    let button = gtk::Button::builder()
        .label(title)
        .use_underline(false)
        .build();
    identify(&button, id);
    button
}
