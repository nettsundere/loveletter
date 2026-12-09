//! The "Anchors" dialog: the attachment points of the current glyph as JSON,
//! then Apply. This is the same input that `loveletter glyph set-anchors`
//! takes.

use loveletter_ui_text::{tr, trf};
use std::rc::Rc;

use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;
use loveletter_font::{Anchor, Op};
use loveletter_ui_ids as ids;

use crate::app::Shell;
use crate::identifier::{identify, identify_named};

pub fn show(shell: Rc<Shell>) {
    if !shell.has_font() {
        shell.set_status(tr!("Open or create a font first."));
        return;
    }
    let Some(name) = shell.field_glyph_name() else {
        return;
    };
    let current = shell.glyph_anchors_json(&name);

    let form = gtk::Grid::builder()
        .row_spacing(12)
        .column_spacing(8)
        .margin_start(20)
        .margin_end(20)
        .margin_top(20)
        .margin_bottom(20)
        .build();
    let caption = gtk::Label::builder()
        .label(tr!("Anchors"))
        .xalign(1.0)
        .build();
    let anchors = gtk::Entry::builder()
        .text(current)
        .placeholder_text("[{\"name\":\"top\",\"x\":0,\"y\":700}]")
        .hexpand(true)
        .activates_default(true)
        .build();
    identify_named(&anchors, ids::ANCHORS_FIELD, tr!("Anchors"));
    form.attach(&caption, 0, 0, 1, 1);
    form.attach(&anchors, 1, 0, 2, 1);

    let error = gtk::Label::builder()
        .label("")
        .wrap(true)
        .xalign(0.0)
        .css_classes(vec!["error"])
        .build();
    identify(&error, ids::ANCHORS_ERROR);
    form.attach(&error, 1, 1, 2, 1);

    let cancel = button(tr!("Cancel"), ids::ANCHORS_CANCEL);
    let apply = button(tr!("Apply"), ids::ANCHORS_APPLY);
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
        // Always floating: when it is presented as a bottom sheet, a dialog
        // loses its accessible name, and a screen reader announces an unnamed
        // dialog.
        .presentation_mode(adw::DialogPresentationMode::Floating)
        .title(tr!("Anchors"))
        .content_width(420)
        .build();
    identify(&dialog, ids::ANCHORS_SHEET);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&form));
    dialog.set_child(Some(&toolbar));
    dialog.set_default_widget(Some(&apply));
    dialog.set_focus(Some(&anchors));

    let dialog_for_cancel = dialog.clone();
    cancel.connect_clicked(move |_| {
        dialog_for_cancel.close();
    });

    let dialog_for_apply = dialog.clone();
    let shell_for_apply = shell.clone();
    apply.connect_clicked(move |_| {
        let text = anchors.text().to_string();
        let anchors: Vec<Anchor> = match text.trim() {
            "" => Vec::new(),
            t => match serde_json::from_str(t) {
                Ok(anchors) => anchors,
                Err(e) => {
                    error.set_label(&trf!("Anchors is not valid JSON: {}", e));
                    return;
                }
            },
        };
        match shell_for_apply.op_execute(
            Op::SetAnchors {
                glyph: name.clone(),
                anchors,
            },
            tr!("Could not set the anchors"),
        ) {
            Ok(()) => {
                dialog_for_apply.close();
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
