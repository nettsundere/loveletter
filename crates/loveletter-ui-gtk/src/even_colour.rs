//! The dialog that Font › Even the Colour shows while loveletter works out
//! each ideograph's fraction of the pen width. The dialog shows how many
//! ideographs, out of how many, are drawn again. Its Cancel button stops the
//! work and leaves the font as it was.
//!
//! The work is `font even`, which measures, sets and writes off the main
//! thread. Once the font is being written, Cancel no longer works, and it
//! goes grey to show that.

use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;
use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;

use crate::identifier::identify;

/// The dialog, the line that shows what the work is doing, and Cancel.
/// Font › Balance the Set and Font › Lay Out Stale Han Characters show the
/// same dialog under their own names.
#[derive(Debug, Clone)]
pub struct EvenColourDialog {
    dialog: adw::Dialog,
    progress: gtk::Label,
    cancel: gtk::Button,
    progress_line: fn(usize, usize) -> String,
}

/// The title and texts of one kind of the dialog: Even the Colour, or
/// Balance the Set.
struct Kind {
    title: &'static str,
    sheet: &'static str,
    progress: &'static str,
    cancel: &'static str,
    progress_line: fn(usize, usize) -> String,
}

impl EvenColourDialog {
    /// Build the dialog and show it over `parent`. Cancel, Escape and the
    /// close button all call `cancel`, which decides whether the dialog
    /// may go (see [`Self::close`]).
    pub fn show(parent: &impl IsA<gtk::Widget>, cancel: impl Fn() + 'static) -> Self {
        Self::of(
            parent,
            cancel,
            Kind {
                title: tr!("Even the Colour"),
                sheet: ids::EVEN_COLOUR_SHEET,
                progress: ids::EVEN_COLOUR_PROGRESS,
                cancel: ids::EVEN_COLOUR_CANCEL,
                progress_line: ids::even_colour_progress_line,
            },
        )
    }

    /// The dialog that Font › Balance the Set shows while `font balance`
    /// runs.
    pub fn balance(parent: &impl IsA<gtk::Widget>, cancel: impl Fn() + 'static) -> Self {
        Self::of(
            parent,
            cancel,
            Kind {
                title: tr!("Balance the Set"),
                sheet: ids::BALANCE_SHEET,
                progress: ids::BALANCE_PROGRESS,
                cancel: ids::BALANCE_CANCEL,
                progress_line: ids::balance_progress_line,
            },
        )
    }

    /// The dialog that Font › Lay Out Stale Han Characters shows while
    /// `glyph compose --stale` runs.
    pub fn compose_stale(parent: &impl IsA<gtk::Widget>, cancel: impl Fn() + 'static) -> Self {
        Self::of(
            parent,
            cancel,
            Kind {
                title: tr!("Lay Out Stale Han Characters"),
                sheet: ids::COMPOSE_STALE_SHEET,
                progress: ids::COMPOSE_STALE_PROGRESS,
                cancel: ids::COMPOSE_STALE_CANCEL,
                progress_line: ids::compose_stale_progress_line,
            },
        )
    }

    fn of(parent: &impl IsA<gtk::Widget>, cancel: impl Fn() + 'static, kind: Kind) -> Self {
        let progress = gtk::Label::builder()
            .label((kind.progress_line)(0, 0))
            .xalign(0.0)
            .wrap(true)
            .build();
        identify(&progress, kind.progress);
        let cancel_button = gtk::Button::builder().label(tr!("Cancel")).build();
        identify(&cancel_button, kind.cancel);
        let buttons = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .halign(gtk::Align::End)
            .build();
        buttons.append(&cancel_button);
        let content = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(16)
            .margin_start(20)
            .margin_end(20)
            .margin_top(20)
            .margin_bottom(20)
            .build();
        content.append(&progress);
        content.append(&buttons);

        let dialog = adw::Dialog::builder()
            // Always floating, so that a screen reader announces the dialog's
            // name.
            .presentation_mode(adw::DialogPresentationMode::Floating)
            .title(kind.title)
            .content_width(420)
            // Escape and the close button ask first, as Cancel does. The work
            // may already be writing the font, and then the dialog stays open.
            .can_close(false)
            .build();
        identify(&dialog, kind.sheet);
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&adw::HeaderBar::new());
        toolbar.set_content(Some(&content));
        dialog.set_child(Some(&toolbar));
        dialog.set_focus(Some(&cancel_button));

        let cancel = std::rc::Rc::new(cancel);
        let cancel_for_button = cancel.clone();
        cancel_button.connect_clicked(move |_| cancel_for_button());
        dialog.connect_close_attempt(move |_| cancel());

        crate::app::present_named(&dialog, parent);
        EvenColourDialog {
            dialog,
            progress,
            cancel: cancel_button,
            progress_line: kind.progress_line,
        }
    }

    /// Show how many ideographs, out of how many, are drawn again in this
    /// round. Once the work is writing the font, show that instead. Cancel
    /// no longer works then, so it goes grey rather than offer what it
    /// cannot do.
    pub fn show_progress(&self, done: usize, total: usize, writing: bool) {
        let line = if writing {
            ids::writing_font_line()
        } else {
            (self.progress_line)(done, total)
        };
        if self.progress.label() != line {
            self.progress.set_label(&line);
        }
        if writing && self.cancel.is_sensitive() {
            self.cancel.set_sensitive(false);
        }
    }

    /// Close the dialog, because the work is over or was cancelled.
    pub fn close(&self) {
        self.dialog.force_close();
    }
}
