//! The "Compose Ligatures" dialog. The person names the letter whose
//! ligatures to compose from the font's own letters, then presses Compose.
//! The dialog takes the one input that `loveletter font add-ligatures
//! --compose` takes, and nothing more.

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
        shell.set_status(tr!("Open or create a font to compose its ligatures."));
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
    let caption = gtk::Label::builder()
        .label(tr!("Letter"))
        .xalign(1.0)
        .build();
    let letter = gtk::Entry::builder()
        .text("f")
        .hexpand(true)
        .activates_default(true)
        .build();
    identify_named(&letter, ids::COMPOSE_LETTER, tr!("Letter"));
    form.attach(&caption, 0, 0, 1, 1);
    form.attach(&letter, 1, 0, 2, 1);

    let error = gtk::Label::builder()
        .label("")
        .wrap(true)
        .xalign(0.0)
        .css_classes(vec!["error"])
        .build();
    identify(&error, ids::COMPOSE_ERROR);
    form.attach(&error, 1, 1, 2, 1);

    let cancel = button(tr!("Cancel"), ids::COMPOSE_CANCEL);
    let apply = button(tr!("Compose"), ids::COMPOSE_APPLY);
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
        .title(tr!("Compose Ligatures"))
        .content_width(420)
        .build();
    identify(&dialog, ids::COMPOSE_SHEET);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&form));
    dialog.set_child(Some(&toolbar));
    dialog.set_default_widget(Some(&apply));
    dialog.set_focus(Some(&letter));

    let dialog_for_cancel = dialog.clone();
    cancel.connect_clicked(move |_| {
        dialog_for_cancel.close();
    });

    let dialog_for_apply = dialog.clone();
    let shell_for_apply = shell.clone();
    apply.connect_clicked(move |_| {
        let lead = letter.text().trim().to_owned();
        if lead.is_empty() {
            error.set_label(tr!("Name the letter whose ligatures to compose."));
            return;
        }
        match shell_for_apply.compose_ligatures(&lead) {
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
