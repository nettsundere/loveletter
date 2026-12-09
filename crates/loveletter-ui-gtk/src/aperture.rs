//! The "Aperture" dialog: the glyphs whose mouths to open or close (the
//! current glyph first), how open the first one is now, and the change in
//! x-heights, then Apply. It takes the same input that `loveletter glyph
//! aperture` takes, and nothing more.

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
    let Some(name) = shell.field_glyph_name() else {
        return;
    };
    let now = ids::aperture_now(shell.glyph_aperture(&name));

    let form = gtk::Grid::builder()
        .row_spacing(12)
        .column_spacing(8)
        .margin_start(20)
        .margin_end(20)
        .margin_top(20)
        .margin_bottom(20)
        .build();
    let caption = |text: &str| gtk::Label::builder().label(text).xalign(1.0).build();
    let glyphs = gtk::Entry::builder()
        .text(name.as_str())
        .placeholder_text(tr!("Glyphs to change, separated by spaces"))
        .hexpand(true)
        .activates_default(true)
        .build();
    identify_named(&glyphs, ids::APERTURE_GLYPHS, tr!("Glyphs:"));
    form.attach(&caption(tr!("Glyphs:")), 0, 0, 1, 1);
    form.attach(&glyphs, 1, 0, 2, 1);

    let now_label = gtk::Label::builder()
        .label(now.as_str())
        .xalign(0.0)
        .build();
    identify(&now_label, ids::APERTURE_NOW);
    form.attach(&caption(tr!("Now:")), 0, 1, 1, 1);
    form.attach(&now_label, 1, 1, 2, 1);

    let by = gtk::Entry::builder()
        .placeholder_text(tr!("Change in x-heights: positive opens, negative closes"))
        .hexpand(true)
        .activates_default(true)
        .build();
    identify_named(&by, ids::APERTURE_BY, tr!("Change by:"));
    form.attach(&caption(tr!("Change by:")), 0, 2, 1, 1);
    form.attach(&by, 1, 2, 2, 1);

    let error = gtk::Label::builder()
        .label("")
        .wrap(true)
        .xalign(0.0)
        .css_classes(vec!["error"])
        .build();
    identify(&error, ids::APERTURE_ERROR);
    form.attach(&error, 1, 3, 2, 1);

    let cancel = button(tr!("Cancel"), ids::APERTURE_CANCEL);
    let apply = button(tr!("Apply"), ids::APERTURE_APPLY);
    apply.add_css_class("suggested-action");
    let buttons = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .halign(gtk::Align::End)
        .build();
    buttons.append(&cancel);
    buttons.append(&apply);
    form.attach(&buttons, 0, 4, 3, 1);

    let dialog = adw::Dialog::builder()
        // The dialog always floats. Presented as a bottom sheet, a dialog loses
        // its accessible name, and a screen reader announces it without a name.
        .presentation_mode(adw::DialogPresentationMode::Floating)
        .title(tr!("Aperture"))
        .content_width(460)
        .build();
    identify(&dialog, ids::APERTURE_SHEET);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&form));
    dialog.set_child(Some(&toolbar));
    dialog.set_default_widget(Some(&apply));
    dialog.set_focus(Some(&by));

    let dialog_for_cancel = dialog.clone();
    cancel.connect_clicked(move |_| {
        dialog_for_cancel.close();
    });

    let dialog_for_apply = dialog.clone();
    let shell_for_apply = shell.clone();
    apply.connect_clicked(move |_| {
        let names: Vec<String> = glyphs
            .text()
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        if names.is_empty() {
            error.set_label(tr!("Name at least one glyph."));
            return;
        }
        let Ok(amount) = by.text().trim().parse::<f64>() else {
            error.set_label(tr!(
                "Write the change as a number of x-heights, like -0.05."
            ));
            return;
        };
        match shell_for_apply.aperture_execute(&names, amount, tr!("Could not change the aperture"))
        {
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
