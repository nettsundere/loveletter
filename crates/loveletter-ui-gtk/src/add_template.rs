//! The "Add Glyphs from Template" dialog. It lists every built-in template,
//! each with the number of glyphs that it would add to the font. Adding one
//! does what `loveletter font add-template <name>` does. A template that the
//! font already has in full is still shown, but insensitive, so the list
//! never changes shape.

use loveletter_ui_text::tr;
use std::rc::Rc;

use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;
use loveletter_ui_ids as ids;

use crate::app::Shell;
use crate::identifier::identify;

pub fn show(shell: Rc<Shell>) {
    let counts = match shell.template_counts() {
        Ok(counts) => counts,
        Err(text) => {
            shell.set_status(&text);
            return;
        }
    };
    let form = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(8)
        .margin_start(20)
        .margin_end(20)
        .margin_top(20)
        .margin_bottom(20)
        .build();
    let intro = gtk::Label::builder()
        .label(tr!(
            "Adds a placeholder for each glyph of the template the font does not have yet."
        ))
        .wrap(true)
        .xalign(0.0)
        .build();
    form.append(&intro);

    // The first template with something to add is chosen at the start, so
    // Add does something sensible straight away.
    let first = counts.iter().position(|(_, _, missing)| *missing > 0);
    let mut choices: Vec<(String, gtk::CheckButton)> = Vec::with_capacity(counts.len());
    let list = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(8)
        .build();
    for (i, (name, script, missing)) in counts.into_iter().enumerate() {
        let radio = gtk::CheckButton::with_label(&ids::add_template_caption(&script, missing));
        if let Some((_, leader)) = choices.first() {
            radio.set_group(Some(leader));
        }
        radio.set_sensitive(missing > 0);
        radio.set_active(Some(i) == first);
        identify(&radio, &ids::add_template_choice(&name));
        list.append(&radio);
        choices.push((name, radio));
    }
    // The list of templates grows with every script that loveletter learns,
    // but the window does not. The list takes its natural height while it
    // fits, and scrolls once it does not. So every choice stays reachable,
    // and the buttons stay in view, as the HIG asks of a dialog taller than
    // its window.
    let scrolled = gtk::ScrolledWindow::builder()
        .child(&list)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .propagate_natural_height(true)
        .vexpand(true)
        .build();
    form.append(&scrolled);

    let error = gtk::Label::builder()
        .label("")
        .wrap(true)
        .xalign(0.0)
        .css_classes(vec!["error"])
        .build();
    identify(&error, ids::ADD_TEMPLATE_ERROR);
    form.append(&error);

    let cancel = button(tr!("Cancel"), ids::ADD_TEMPLATE_CANCEL);
    let add = button(tr!("Add"), ids::ADD_TEMPLATE_ADD);
    add.add_css_class("suggested-action");
    add.set_sensitive(first.is_some());
    let buttons = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .halign(gtk::Align::End)
        .build();
    buttons.append(&cancel);
    buttons.append(&add);
    form.append(&buttons);

    let dialog = adw::Dialog::builder()
        // Always floating. A dialog presented as a bottom sheet loses its
        // accessible name, and a screen reader then announces an unnamed
        // dialog.
        .presentation_mode(adw::DialogPresentationMode::Floating)
        .title(tr!("Add Glyphs from Template"))
        .content_width(460)
        .build();
    identify(&dialog, ids::ADD_TEMPLATE_SHEET);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&form));
    dialog.set_child(Some(&toolbar));
    dialog.set_default_widget(Some(&add));
    if let Some((_, radio)) = first.and_then(|i| choices.get(i)) {
        dialog.set_focus(Some(radio));
    }

    // A new choice clears an old refusal.
    for (_, radio) in &choices {
        let error = error.clone();
        radio.connect_toggled(move |_| error.set_label(""));
    }

    let dialog_for_cancel = dialog.clone();
    cancel.connect_clicked(move |_| {
        dialog_for_cancel.close();
    });

    let dialog_for_add = dialog.clone();
    let shell_for_add = shell.clone();
    add.connect_clicked(move |_| {
        let Some((name, _)) = choices.iter().find(|(_, radio)| radio.is_active()) else {
            return;
        };
        match shell_for_add.add_template(name) {
            Ok(()) => {
                dialog_for_add.close();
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
