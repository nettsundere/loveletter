//! The "Sidebearings" dialog: the space on each side of the ink, then Apply.
//! These are the same inputs that `loveletter glyph set-sidebearings` takes.
//! An empty side keeps its current value.

use loveletter_ui_text::tr;
use std::rc::Rc;

use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;
use loveletter_font::Op;
use loveletter_ui_ids as ids;

use crate::app::{Shell, parse_optional};
use crate::identifier::{identify, identify_named};

pub fn show(shell: Rc<Shell>) {
    if !shell.has_font() {
        shell.set_status(tr!("Open or create a font first."));
        return;
    }
    let Some(name) = shell.field_glyph_name() else {
        return;
    };

    let form = gtk::Grid::builder()
        .row_spacing(12)
        .column_spacing(8)
        .margin_start(20)
        .margin_end(20)
        .margin_top(20)
        .margin_bottom(20)
        .build();
    let left = row(&form, 0, tr!("Left"), ids::SIDEBEARINGS_LEFT);
    let right = row(&form, 1, tr!("Right"), ids::SIDEBEARINGS_RIGHT);

    let error = gtk::Label::builder()
        .label("")
        .wrap(true)
        .xalign(0.0)
        .css_classes(vec!["error"])
        .build();
    identify(&error, ids::SIDEBEARINGS_ERROR);
    form.attach(&error, 1, 2, 2, 1);

    let cancel = button(tr!("Cancel"), ids::SIDEBEARINGS_CANCEL);
    let apply = button(tr!("Apply"), ids::SIDEBEARINGS_APPLY);
    apply.add_css_class("suggested-action");
    let buttons = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .halign(gtk::Align::End)
        .build();
    buttons.append(&cancel);
    buttons.append(&apply);
    form.attach(&buttons, 0, 3, 3, 1);

    let dialog = adw::Dialog::builder()
        // Always floating: a dialog presented as a bottom sheet loses its
        // accessible name, so a screen reader announces an unnamed dialog.
        .presentation_mode(adw::DialogPresentationMode::Floating)
        .title(tr!("Sidebearings"))
        .content_width(420)
        .build();
    identify(&dialog, ids::SIDEBEARINGS_SHEET);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&form));
    dialog.set_child(Some(&toolbar));
    dialog.set_default_widget(Some(&apply));
    dialog.set_focus(Some(&left));

    let dialog_for_cancel = dialog.clone();
    cancel.connect_clicked(move |_| {
        dialog_for_cancel.close();
    });

    let dialog_for_apply = dialog.clone();
    let shell_for_apply = shell.clone();
    apply.connect_clicked(move |_| {
        let left = parse_optional::<f64>(&left.text());
        let right = parse_optional::<f64>(&right.text());
        if left.is_none() && right.is_none() {
            error.set_label(tr!("Write the left side, the right side, or both."));
            return;
        }
        let watch = shell_for_apply.watch_relatives(&name);
        match shell_for_apply.op_execute(
            Op::SetSidebearings {
                glyph: name.clone(),
                left,
                right,
            },
            tr!("Could not set the sidebearings"),
        ) {
            Ok(()) => {
                dialog_for_apply.close();
                shell_for_apply.add_relatives_left_behind(watch.as_ref());
            }
            Err(text) => error.set_label(&text),
        }
    });

    crate::app::present_named(&dialog, &shell.window);
}

/// A labelled entry on one row of the form, empty so an empty side keeps its
/// current value.
fn row(form: &gtk::Grid, index: i32, label: &str, id: &str) -> gtk::Entry {
    let caption = gtk::Label::builder().label(label).xalign(1.0).build();
    let entry = gtk::Entry::builder()
        .text("")
        .hexpand(true)
        .activates_default(true)
        .build();
    identify_named(&entry, id, label);
    form.attach(&caption, 0, index, 1, 1);
    form.attach(&entry, 1, index, 2, 1);
    entry
}

fn button(title: &str, id: &str) -> gtk::Button {
    let button = gtk::Button::builder().label(title).build();
    identify(&button, id);
    button
}
