//! The "Compose from Structure" dialog: the ideographic description sequence
//! that a Han character is composed from (⿰氵每), then Compose. It is the one
//! input that `loveletter glyph compose --ids` takes, and nothing more. The
//! field proposes the structure that the glyph has stored.

use loveletter_ui_text::tr;
use std::rc::Rc;

use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;
use loveletter_ui_ids as ids;

use crate::app::Shell;
use crate::identifier::{identify, identify_named};

pub fn show(shell: Rc<Shell>) {
    if !shell.has_font() {
        shell.set_status(tr!("Open or create a font first."));
        return;
    }
    let Some(glyph) = shell.field_glyph_name() else {
        return;
    };
    let remembered = shell
        .with_font(|font| font.glyphs.get(&glyph).and_then(|g| g.structure.clone()))
        .flatten()
        .unwrap_or_default();
    let form = gtk::Grid::builder()
        .row_spacing(12)
        .column_spacing(8)
        .margin_start(20)
        .margin_end(20)
        .margin_top(20)
        .margin_bottom(20)
        .build();
    let caption = gtk::Label::builder()
        .label(tr!("Structure:"))
        .xalign(1.0)
        .build();
    let structure = gtk::Entry::builder()
        .text(remembered)
        .hexpand(true)
        .activates_default(true)
        .build();
    identify_named(&structure, ids::STRUCTURE_FIELD, tr!("Structure:"));
    form.attach(&caption, 0, 0, 1, 1);
    form.attach(&structure, 1, 0, 2, 1);

    let error = gtk::Label::builder()
        .label("")
        .wrap(true)
        .xalign(0.0)
        .css_classes(vec!["error"])
        .build();
    identify(&error, ids::STRUCTURE_ERROR);
    form.attach(&error, 1, 1, 2, 1);

    let cancel = button(tr!("Cancel"), ids::STRUCTURE_CANCEL);
    let apply = button(tr!("Compose"), ids::STRUCTURE_APPLY);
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
        // Always floating: a dialog presented as a bottom sheet loses its
        // accessible name, and a screen reader then announces an unnamed dialog.
        .presentation_mode(adw::DialogPresentationMode::Floating)
        .title(tr!("Compose from Structure"))
        .content_width(460)
        .build();
    identify(&dialog, ids::STRUCTURE_SHEET);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&form));
    dialog.set_child(Some(&toolbar));
    dialog.set_default_widget(Some(&apply));
    dialog.set_focus(Some(&structure));

    let dialog_for_cancel = dialog.clone();
    cancel.connect_clicked(move |_| {
        dialog_for_cancel.close();
    });

    let dialog_for_apply = dialog.clone();
    let shell_for_apply = shell.clone();
    apply.connect_clicked(move |_| {
        let text = structure.text().trim().to_owned();
        if text.is_empty() {
            error.set_label(tr!("Write the structure to compose from, e.g. ⿰氵每."));
            return;
        }
        match shell_for_apply.compose_structure(&glyph, &text) {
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
