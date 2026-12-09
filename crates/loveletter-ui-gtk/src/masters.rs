//! The "Masters" dialog. It edits the axes and masters that a variable font
//! is built from, one line each. These are the same inputs that
//! `loveletter font set-axes`, `font set-master` and `font remove-master`
//! take.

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
        shell.set_status(tr!("Open or create a font to give it masters."));
        return;
    }
    let (axes_text, list_text) = shell.masters_lines();

    let form = gtk::Grid::builder()
        .row_spacing(12)
        .column_spacing(8)
        .margin_start(20)
        .margin_end(20)
        .margin_top(20)
        .margin_bottom(20)
        .build();
    let axes_caption = gtk::Label::builder().label(tr!("Axes")).xalign(1.0).build();
    let axes = gtk::Entry::builder()
        .text(axes_text)
        .placeholder_text("Weight wght 400 400 700")
        .hexpand(true)
        .build();
    identify_named(&axes, ids::MASTERS_AXES, tr!("Axes"));
    let set_axes = button(tr!("Set Axes"), ids::MASTERS_SET_AXES);
    form.attach(&axes_caption, 0, 0, 1, 1);
    form.attach(&axes, 1, 0, 3, 1);
    form.attach(&set_axes, 4, 0, 1, 1);

    let list = gtk::Label::builder()
        .label(&list_text)
        .xalign(0.0)
        .wrap(true)
        .selectable(true)
        .build();
    identify(&list, ids::MASTERS_LIST);
    form.attach(&list, 1, 1, 4, 1);

    let master_caption = gtk::Label::builder()
        .label(tr!("Master"))
        .xalign(1.0)
        .build();
    let name = gtk::Entry::builder()
        .placeholder_text("Bold")
        .width_chars(10)
        .build();
    identify_named(&name, ids::MASTER_NAME, tr!("Master name"));
    let location = gtk::Entry::builder()
        .placeholder_text("Weight 700")
        .width_chars(14)
        .build();
    identify_named(
        &location,
        ids::MASTER_LOCATION,
        tr!("Master location, axis and value"),
    );
    let pen_width = gtk::Entry::builder()
        .placeholder_text("pen 130")
        .width_chars(6)
        .build();
    identify_named(&pen_width, ids::MASTER_PEN_WIDTH, tr!("Master pen width"));
    let set_master = button(tr!("Set Master"), ids::MASTER_SET);
    form.attach(&master_caption, 0, 2, 1, 1);
    form.attach(&name, 1, 2, 1, 1);
    form.attach(&location, 2, 2, 1, 1);
    form.attach(&pen_width, 3, 2, 1, 1);
    form.attach(&set_master, 4, 2, 1, 1);

    let error = gtk::Label::builder()
        .label("")
        .wrap(true)
        .xalign(0.0)
        .css_classes(vec!["error"])
        .build();
    identify(&error, ids::MASTERS_ERROR);
    form.attach(&error, 1, 3, 4, 1);

    let remove = button(tr!("Remove Master"), ids::MASTER_REMOVE);
    let close = button(tr!("Close"), ids::MASTERS_CLOSE);
    close.add_css_class("suggested-action");
    let buttons = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .halign(gtk::Align::End)
        .build();
    buttons.append(&remove);
    buttons.append(&close);
    form.attach(&buttons, 0, 4, 5, 1);

    let dialog = adw::Dialog::builder()
        // Always floating: a dialog shown as a bottom sheet loses its
        // accessible name, and a screen reader then announces an unnamed
        // dialog.
        .presentation_mode(adw::DialogPresentationMode::Floating)
        .title(tr!("Masters"))
        .content_width(600)
        .build();
    identify(&dialog, ids::MASTERS_SHEET);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&form));
    dialog.set_child(Some(&toolbar));
    dialog.set_default_widget(Some(&close));
    dialog.set_focus(Some(&axes));

    // After every change the list shows what the font has now.
    let refresh_list = {
        let shell = shell.clone();
        let list = list.clone();
        let error = error.clone();
        move |outcome: Result<(), String>| {
            match outcome {
                Ok(()) => error.set_label(""),
                Err(text) => error.set_label(&text),
            }
            let (_, list_text) = shell.masters_lines();
            list.set_label(&list_text);
        }
    };

    let shell_for_axes = shell.clone();
    let axes_for_set = axes.clone();
    let refresh_for_axes = refresh_list.clone();
    set_axes.connect_clicked(move |_| {
        refresh_for_axes(shell_for_axes.masters_set_axes(&axes_for_set.text()));
    });
    let shell_for_master = shell.clone();
    let (name_for_set, location_for_set, pen_for_set) =
        (name.clone(), location.clone(), pen_width.clone());
    let refresh_for_master = refresh_list.clone();
    set_master.connect_clicked(move |_| {
        refresh_for_master(shell_for_master.master_set(
            &name_for_set.text(),
            &location_for_set.text(),
            &pen_for_set.text(),
        ));
    });
    let shell_for_remove = shell.clone();
    let name_for_remove = name.clone();
    remove.connect_clicked(move |_| {
        refresh_list(shell_for_remove.master_remove(&name_for_remove.text()));
    });
    let dialog_for_close = dialog.clone();
    close.connect_clicked(move |_| {
        dialog_for_close.close();
    });

    crate::app::present_named(&dialog, &shell.window);
}

fn button(title: &str, id: &str) -> gtk::Button {
    let b = gtk::Button::with_label(title);
    identify(&b, id);
    b
}
