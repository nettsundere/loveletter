//! The "Transform" dialog: the factors to scale a glyph's drawing by across
//! and up, the point to scale about, then Apply. These are the inputs that
//! `loveletter glyph transform` takes. An empty scale keeps that direction
//! as it is, and both sidebearings stay.

use loveletter_ui_text::tr;
use std::rc::Rc;

use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;
use loveletter_font::Op;
use loveletter_font::glyph_transform::TransformOrigin;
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

    let form = gtk::Grid::builder()
        .row_spacing(12)
        .column_spacing(8)
        .margin_start(20)
        .margin_end(20)
        .margin_top(20)
        .margin_bottom(20)
        .build();
    let scale_x = row(
        &form,
        0,
        tr!("Scale across:"),
        ids::TRANSFORM_SCALE_X,
        tr!("A factor: 0.9 makes the glyph a tenth narrower; empty keeps the width"),
    );
    let scale_y = row(
        &form,
        1,
        tr!("Scale up:"),
        ids::TRANSFORM_SCALE_Y,
        tr!("A factor: 1.1 makes the glyph a tenth taller; empty keeps the height"),
    );
    let about =
        gtk::DropDown::from_strings(&[ids::transform_about_left(), ids::transform_about_centre()]);
    about.set_hexpand(true);
    // GTK names a drop-down by the item that it shows.
    identify(&about, ids::TRANSFORM_ABOUT);
    form.attach(&caption(tr!("Scale about:")), 0, 2, 1, 1);
    form.attach(&about, 1, 2, 2, 1);

    let error = gtk::Label::builder()
        .label("")
        .wrap(true)
        .xalign(0.0)
        .css_classes(vec!["error"])
        .build();
    identify(&error, ids::TRANSFORM_ERROR);
    form.attach(&error, 1, 3, 2, 1);

    let cancel = button(tr!("Cancel"), ids::TRANSFORM_CANCEL);
    let apply = button(tr!("Apply"), ids::TRANSFORM_APPLY);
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
        // Always floating: a dialog presented as a bottom sheet loses its
        // accessible name, so a screen reader announces an unnamed dialog.
        .presentation_mode(adw::DialogPresentationMode::Floating)
        .title(tr!("Transform"))
        .content_width(440)
        .build();
    identify(&dialog, ids::TRANSFORM_SHEET);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&form));
    dialog.set_child(Some(&toolbar));
    dialog.set_default_widget(Some(&apply));
    dialog.set_focus(Some(&scale_x));

    let dialog_for_cancel = dialog.clone();
    cancel.connect_clicked(move |_| {
        dialog_for_cancel.close();
    });

    let dialog_for_apply = dialog.clone();
    let shell_for_apply = shell.clone();
    apply.connect_clicked(move |_| {
        let (Ok(x), Ok(y)) = (scale(&scale_x.text()), scale(&scale_y.text())) else {
            error.set_label(tr!("Write each scale as a number, such as 0.9."));
            return;
        };
        if x.is_none() && y.is_none() {
            error.set_label(tr!("Write a scale across, a scale up, or both."));
            return;
        }
        let origin = if about.selected() == 1 {
            TransformOrigin::Centre
        } else {
            TransformOrigin::Left
        };
        match shell_for_apply.transform_glyph(Op::TransformGlyph {
            glyph: name.clone(),
            scale_x: x.unwrap_or(1.0),
            scale_y: y.unwrap_or(1.0),
            about: origin,
        }) {
            Ok(()) => {
                dialog_for_apply.close();
            }
            Err(text) => error.set_label(&text),
        }
    });

    crate::app::present_named(&dialog, &shell.window);
}

/// A scale as typed: `None` when the field is empty, an error when it is
/// not a number.
fn scale(text: &str) -> Result<Option<f64>, ()> {
    match text.trim() {
        "" => Ok(None),
        text => text.parse::<f64>().map(Some).map_err(|_| ()),
    }
}

fn caption(label: &str) -> gtk::Label {
    gtk::Label::builder().label(label).xalign(1.0).build()
}

/// A labelled entry on one row of the form, empty so that a direction left
/// empty keeps its size.
fn row(form: &gtk::Grid, index: i32, label: &str, id: &str, tip: &str) -> gtk::Entry {
    let entry = gtk::Entry::builder()
        .text("")
        .placeholder_text("1")
        .tooltip_text(tip)
        .hexpand(true)
        .activates_default(true)
        .build();
    identify_named(&entry, id, label);
    form.attach(&caption(label), 0, index, 1, 1);
    form.attach(&entry, 1, index, 2, 1);
    entry
}

fn button(title: &str, id: &str) -> gtk::Button {
    let button = gtk::Button::builder().label(title).build();
    identify(&button, id);
    button
}
