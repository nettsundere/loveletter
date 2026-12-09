//! Font › Natural Variation: `font variants on|off`. Turning it on first
//! draws every variant, off the main thread. A dialog shows how many of the
//! variants are drawn so far. Cancel, or closing the dialog, calls the work
//! off and leaves the font as it was. Turning it off removes the variants at
//! once.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;
use loveletter_font::natural_variation::{NaturalVariation, draw_ahead, variants_on};
use loveletter_font::{BackgroundTask, Polled};
use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;

use crate::app::{Shell, plain_error};
use crate::identifier::identify;

/// The check box was set to `on`. When the box is set to the state that the
/// font is already in (a refresh that shows it), nothing changes.
pub fn set(shell: &Rc<Shell>, on: bool) {
    if shell.with_font(|f| f.natural_variation.is_some()) != Some(!on) {
        return;
    }
    if !on {
        shell.apply_variation(None);
        return;
    }
    let Some(font) = shell.with_font(Clone::clone) else {
        return;
    };
    let variation = NaturalVariation::default();
    // Refused up front, without a dialog, when nothing can vary.
    if let Err(e) = variants_on(&font, variation) {
        shell.refresh();
        shell.set_status(&plain_error(tr!("Could not vary the letters"), &e));
        return;
    }

    let progress_line = gtk::Label::builder()
        .label(ids::variation_progress_line(0, 0))
        .xalign(0.0)
        .build();
    identify(&progress_line, ids::NATURAL_VARIATION_PROGRESS);
    let cancel = gtk::Button::builder().label(tr!("Cancel")).build();
    identify(&cancel, ids::NATURAL_VARIATION_CANCEL);
    let buttons = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .halign(gtk::Align::End)
        .build();
    buttons.append(&cancel);
    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(16)
        .margin_start(20)
        .margin_end(20)
        .margin_top(20)
        .margin_bottom(20)
        .build();
    content.append(&progress_line);
    content.append(&buttons);

    let dialog = adw::Dialog::builder()
        // Always floating, so that a screen reader announces the dialog's
        // name.
        .presentation_mode(adw::DialogPresentationMode::Floating)
        .title(tr!("Natural Variation"))
        .content_width(420)
        .build();
    identify(&dialog, ids::NATURAL_VARIATION_SHEET);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&content));
    dialog.set_child(Some(&toolbar));
    dialog.set_focus(Some(&cancel));

    let counts = Arc::new((AtomicUsize::new(0), AtomicUsize::new(0)));
    let told = counts.clone();
    let task: Rc<RefCell<Option<BackgroundTask<bool>>>> = Rc::new(RefCell::new(Some(
        BackgroundTask::start(move |cancelled| {
            draw_ahead(font, variation, cancelled, &|drawn, total| {
                told.0.store(drawn, Ordering::Relaxed);
                told.1.store(total, Ordering::Relaxed);
            })
        }),
    )));

    // Cancel, Escape or the close button: the work stops, and nothing is
    // changed.
    let task_for_close = task.clone();
    let shell_for_close = shell.clone();
    dialog.connect_closed(move |_| {
        if let Some(running) = task_for_close.borrow_mut().take() {
            running.cancel();
            shell_for_close.refresh();
            shell_for_close.set_status(&ids::variation_cancelled_line());
        }
    });
    let dialog_for_cancel = dialog.clone();
    cancel.connect_clicked(move |_| {
        dialog_for_cancel.close();
    });

    let (dialog_for_tick, shell_for_tick) = (dialog.clone(), shell.clone());
    gtk::glib::timeout_add_local(std::time::Duration::from_millis(100), move || {
        let polled = match task.borrow().as_ref() {
            Some(running) => running.poll(),
            // Called off: closing the dialog already reported it.
            None => return gtk::glib::ControlFlow::Break,
        };
        progress_line.set_label(&ids::variation_progress_line(
            counts.0.load(Ordering::Relaxed),
            counts.1.load(Ordering::Relaxed),
        ));
        let finished = match polled {
            Polled::Running => return gtk::glib::ControlFlow::Continue,
            Polled::Done(finished) => finished,
            Polled::Stopped => false,
        };
        task.borrow_mut().take();
        dialog_for_tick.close();
        if finished {
            shell_for_tick.apply_variation(Some(variation));
        } else {
            shell_for_tick.refresh();
            shell_for_tick.set_status(&ids::variation_cancelled_line());
        }
        gtk::glib::ControlFlow::Break
    });

    crate::app::present_named(&dialog, &shell.window);
}
