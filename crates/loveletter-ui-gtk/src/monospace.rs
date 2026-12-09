//! The "Monospace" dialog: a shared advance width, or proportional again.
//! These are the same two moves that `loveletter font set-monospace --advance
//! <width>` and `--off` make.

use loveletter_ui_text::tr;
use std::rc::Rc;

use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;
use loveletter_font::Op;
use loveletter_ui_ids as ids;

use crate::app::Shell;
use crate::identifier::{identify, identify_named};

pub fn show(shell: Rc<Shell>) {
    if !shell.has_font() {
        shell.set_status(tr!("Open or create a font to set its width."));
        return;
    }
    let form = gtk::Grid::builder()
        .row_spacing(12)
        .column_spacing(8)
        .margin_start(20)
        .margin_end(20)
        .margin_top(20)
        .margin_bottom(20)
        .build();
    let width_caption = gtk::Label::builder()
        .label(tr!("Width"))
        .xalign(1.0)
        .build();
    let width = gtk::Entry::builder()
        .placeholder_text(tr!("Every glyph shares this advance"))
        .hexpand(true)
        .activates_default(true)
        .build();
    identify_named(&width, ids::MONOSPACE_WIDTH, tr!("Width"));
    form.attach(&width_caption, 0, 0, 1, 1);
    form.attach(&width, 1, 0, 2, 1);

    let error = gtk::Label::builder()
        .label("")
        .wrap(true)
        .xalign(0.0)
        .css_classes(vec!["error"])
        .build();
    identify(&error, ids::MONOSPACE_ERROR);
    form.attach(&error, 1, 1, 2, 1);

    let proportional = button(tr!("Proportional"), ids::MONOSPACE_PROPORTIONAL);
    let cancel = button(tr!("Cancel"), ids::MONOSPACE_CANCEL);
    let apply = button(tr!("Apply"), ids::MONOSPACE_APPLY);
    apply.add_css_class("suggested-action");
    let buttons = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .halign(gtk::Align::End)
        .build();
    buttons.append(&proportional);
    buttons.append(&cancel);
    buttons.append(&apply);
    form.attach(&buttons, 0, 2, 3, 1);

    let dialog = adw::Dialog::builder()
        // Always floating: when it is presented as a bottom sheet, a dialog
        // loses its accessible name, and a screen reader announces an unnamed
        // dialog.
        .presentation_mode(adw::DialogPresentationMode::Floating)
        .title(tr!("Monospace"))
        .content_width(420)
        .build();
    identify(&dialog, ids::MONOSPACE_SHEET);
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

    let error_for_proportional = error.clone();
    let dialog_for_apply = dialog.clone();
    let shell_for_apply = shell.clone();
    apply.connect_clicked(move |_| {
        let Ok(width) = width.text().parse::<f64>() else {
            error.set_label(tr!("Write the shared width as a number, like 600."));
            return;
        };
        match shell_for_apply.op_execute(
            Op::SetMonospace {
                advance: Some(width),
            },
            tr!("Could not set the width"),
        ) {
            Ok(()) => {
                dialog_for_apply.close();
            }
            Err(text) => error.set_label(&text),
        }
    });

    let dialog_for_proportional = dialog.clone();
    let shell_for_proportional = shell.clone();
    proportional.connect_clicked(move |_| {
        match shell_for_proportional.op_execute(
            Op::SetMonospace { advance: None },
            tr!("Could not make the font proportional"),
        ) {
            Ok(()) => {
                dialog_for_proportional.close();
            }
            Err(text) => error_for_proportional.set_label(&text),
        }
    });

    crate::app::present_named(&dialog, &shell.window);
}

fn button(title: &str, id: &str) -> gtk::Button {
    let button = gtk::Button::builder().label(title).build();
    identify(&button, id);
    button
}
