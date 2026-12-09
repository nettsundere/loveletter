//! The "Advance" dialog. The person enters the current glyph's advance
//! width, then presses Apply. The dialog takes the same input as
//! `loveletter glyph set-advance`, and nothing more.

use loveletter_ui_text::tr;
use std::rc::Rc;

use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;
use loveletter_font::Op;
use loveletter_ui_ids as ids;

use crate::app::{Shell, trim_number};
use crate::identifier::{identify, identify_named};

pub fn show(shell: Rc<Shell>) {
    if !shell.has_font() {
        shell.set_status(tr!("Open or create a font first."));
        return;
    }
    let Some(name) = shell.field_glyph_name() else {
        return;
    };
    let current = shell.glyph_advance(&name);

    let form = gtk::Grid::builder()
        .row_spacing(12)
        .column_spacing(8)
        .margin_start(20)
        .margin_end(20)
        .margin_top(20)
        .margin_bottom(20)
        .build();
    let caption = gtk::Label::builder()
        .label(tr!("Width"))
        .xalign(1.0)
        .build();
    let width = gtk::Entry::builder()
        .text(trim_number(current))
        .hexpand(true)
        .activates_default(true)
        .build();
    identify_named(&width, ids::ADVANCE_WIDTH, tr!("Width"));
    form.attach(&caption, 0, 0, 1, 1);
    form.attach(&width, 1, 0, 2, 1);

    let error = gtk::Label::builder()
        .label("")
        .wrap(true)
        .xalign(0.0)
        .css_classes(vec!["error"])
        .build();
    identify(&error, ids::ADVANCE_ERROR);
    form.attach(&error, 1, 1, 2, 1);

    let cancel = button(tr!("Cancel"), ids::ADVANCE_CANCEL);
    let apply = button(tr!("Apply"), ids::ADVANCE_APPLY);
    apply.add_css_class("suggested-action");
    let buttons = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .halign(gtk::Align::End)
        .build();
    buttons.append(&cancel);
    buttons.append(&apply);
    form.attach(&buttons, 0, 2, 3, 1);

    let dialog = adw::Dialog::builder()
        // Always floating. A dialog presented as a bottom sheet loses its
        // accessible name, and a screen reader then announces an unnamed
        // dialog.
        .presentation_mode(adw::DialogPresentationMode::Floating)
        .title(tr!("Advance"))
        .content_width(420)
        .build();
    identify(&dialog, ids::ADVANCE_SHEET);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&form));
    dialog.set_child(Some(&toolbar));
    dialog.set_default_widget(Some(&apply));
    dialog.set_focus(Some(&width));

    let dialog_for_cancel = dialog.clone();
    cancel.connect_clicked(move |_| {
        dialog_for_cancel.close();
    });

    let dialog_for_apply = dialog.clone();
    let shell_for_apply = shell.clone();
    apply.connect_clicked(move |_| {
        let Ok(advance) = width.text().parse::<f64>() else {
            error.set_label(tr!("Write the advance as a number, like 600."));
            return;
        };
        let watch = shell_for_apply.watch_relatives(&name);
        match shell_for_apply.op_execute(
            Op::SetAdvance {
                glyph: name.clone(),
                advance,
            },
            tr!("Could not set the advance"),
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

fn button(title: &str, id: &str) -> gtk::Button {
    let button = gtk::Button::builder().label(title).build();
    identify(&button, id);
    button
}
