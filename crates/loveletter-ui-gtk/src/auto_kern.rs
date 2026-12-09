//! The dialog that Font › Auto Kern (and Auto Kern from Words) shows while
//! loveletter works out the pairs. It shows what the work is doing, a bar
//! that moves while the work runs, and Cancel, which leaves the font as it
//! was. The work is `kern auto` (or `kern auto --words`). It runs and writes
//! off the main thread, so the window keeps responding on a font of hundreds
//! of ideographs. Once the font is being written, Cancel no longer works,
//! and the button turns grey to show that.

use gtk::accessible::Property;
use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;
use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;

use crate::identifier::identify;

/// The dialog, the line that shows what the work is doing, and Cancel.
#[derive(Debug, Clone)]
pub struct AutoKernDialog {
    dialog: adw::Dialog,
    progress: gtk::Label,
    cancel: gtk::Button,
}

impl AutoKernDialog {
    /// Build the dialog under the name of the menu item that opened it
    /// (Auto Kern, or Auto Kern from Words: the same work, the same dialog)
    /// and show it over `parent`. Cancel, Escape and the close button all
    /// call `cancel`, which decides whether the dialog may close (see
    /// [`Self::close`]).
    pub fn show(parent: &impl IsA<gtk::Widget>, title: &str, cancel: impl Fn() + 'static) -> Self {
        let progress = gtk::Label::builder()
            .label(ids::auto_kern_progress_line(false))
            .xalign(0.0)
            .wrap(true)
            .build();
        identify(&progress, ids::AUTO_KERN_PROGRESS);
        // How far the work got is not known while it runs, so the bar shows
        // only that it is running (and that the app has not hung).
        let bar = gtk::ProgressBar::builder().pulse_step(0.1).build();
        bar.update_property(&[Property::Label(title)]);
        let pulsing = bar.downgrade();
        // The bar moves while the dialog is up, and stops once the dialog
        // closes.
        gtk::glib::timeout_add_local(std::time::Duration::from_millis(100), move || {
            let Some(bar) = pulsing.upgrade().filter(|bar| bar.root().is_some()) else {
                return gtk::glib::ControlFlow::Break;
            };
            bar.pulse();
            gtk::glib::ControlFlow::Continue
        });
        let cancel_button = gtk::Button::builder().label(tr!("Cancel")).build();
        identify(&cancel_button, ids::AUTO_KERN_CANCEL);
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
        content.append(&bar);
        content.append(&buttons);

        let dialog = adw::Dialog::builder()
            // Always floating, so a screen reader announces the dialog's name.
            .presentation_mode(adw::DialogPresentationMode::Floating)
            .title(title)
            .content_width(420)
            // Escape and the close button ask first, as Cancel does: the
            // work may already be writing, and then the dialog stays.
            .can_close(false)
            .build();
        identify(&dialog, ids::AUTO_KERN_SHEET);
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
        AutoKernDialog {
            dialog,
            progress,
            cancel: cancel_button,
        }
    }

    /// Show what the work is doing. Once the work writes, Cancel no longer
    /// works, so the button turns grey rather than promise what it cannot do.
    pub fn show_progress(&self, writing: bool) {
        let line = ids::auto_kern_progress_line(writing);
        if self.progress.label() != line {
            self.progress.set_label(&line);
        }
        if writing && self.cancel.is_sensitive() {
            self.cancel.set_sensitive(false);
        }
    }

    /// Close the dialog: the work is over, or was cancelled.
    pub fn close(&self) {
        self.dialog.force_close();
    }
}
