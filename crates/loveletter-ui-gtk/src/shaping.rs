//! The "Shaping" dialog: which contextual form of a joining letter the
//! current glyph is, as two check buttons for the joins that it makes. This
//! is the same descriptor that `loveletter glyph set-shaping` takes; Clear
//! is `--none`.

use loveletter_ui_text::tr;
use std::rc::Rc;

use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;
use loveletter_font::{Op, Shaping};
use loveletter_ui_ids as ids;

use crate::app::Shell;
use crate::identifier::identify;

pub fn show(shell: Rc<Shell>) {
    if !shell.has_font() {
        shell.set_status(tr!("Open or create a font first."));
        return;
    }
    let Some(name) = shell.field_glyph_name() else {
        return;
    };
    let current = shell.glyph_shaping(&name);

    let form = gtk::Grid::builder()
        .row_spacing(12)
        .column_spacing(8)
        .margin_start(20)
        .margin_end(20)
        .margin_top(20)
        .margin_bottom(20)
        .build();
    let caption = gtk::Label::builder()
        .label(tr!("Joins"))
        .xalign(1.0)
        .valign(gtk::Align::Start)
        .build();
    let join_left = gtk::CheckButton::with_label(tr!("Joins to the left"));
    join_left.set_active(current.is_some_and(|s| s.join_left));
    identify(&join_left, ids::SHAPING_JOIN_LEFT);
    let join_right = gtk::CheckButton::with_label(tr!("Joins to the right"));
    join_right.set_active(current.is_some_and(|s| s.join_right));
    identify(&join_right, ids::SHAPING_JOIN_RIGHT);
    // What the four combinations mean, so nobody has to remember.
    let hint = gtk::Label::builder()
        .label(
            tr!("Neither is the isolated form, both the medial; left alone is the initial, right alone the final."),
        )
        .wrap(true)
        .xalign(0.0)
        .css_classes(vec!["dim-label", "caption"])
        .build();
    form.attach(&caption, 0, 0, 1, 1);
    form.attach(&join_left, 1, 0, 2, 1);
    form.attach(&join_right, 1, 1, 2, 1);
    form.attach(&hint, 1, 2, 2, 1);

    let error = gtk::Label::builder()
        .label("")
        .wrap(true)
        .xalign(0.0)
        .css_classes(vec!["error"])
        .build();
    identify(&error, ids::SHAPING_ERROR);
    form.attach(&error, 1, 3, 2, 1);

    // Clear sits apart on the left: it is `--none`, not a way to apply.
    let clear = button(tr!("Clear"), ids::SHAPING_CLEAR);
    let cancel = button(tr!("Cancel"), ids::SHAPING_CANCEL);
    let apply = button(tr!("Apply"), ids::SHAPING_APPLY);
    apply.add_css_class("suggested-action");
    let buttons = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .build();
    buttons.append(&clear);
    let spacer = gtk::Box::builder().hexpand(true).build();
    buttons.append(&spacer);
    buttons.append(&cancel);
    buttons.append(&apply);
    form.attach(&buttons, 0, 4, 3, 1);

    let dialog = adw::Dialog::builder()
        // Always floating: a dialog presented as a bottom sheet loses its
        // accessible name, so a screen reader announces an unnamed dialog.
        .presentation_mode(adw::DialogPresentationMode::Floating)
        .title(tr!("Shaping"))
        .content_width(420)
        .build();
    identify(&dialog, ids::SHAPING_SHEET);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&form));
    dialog.set_child(Some(&toolbar));
    dialog.set_default_widget(Some(&apply));
    dialog.set_focus(Some(&join_left));

    let dialog_for_cancel = dialog.clone();
    cancel.connect_clicked(move |_| {
        dialog_for_cancel.close();
    });

    // Apply and Clear run the same op with and without a descriptor.
    let commit = {
        let dialog = dialog.clone();
        let shell = shell.clone();
        let error = error.clone();
        let name = name.clone();
        Rc::new(move |shaping: Option<Shaping>| {
            match shell.op_execute(
                Op::SetShaping {
                    glyph: name.clone(),
                    shaping,
                },
                tr!("Could not set the shaping"),
            ) {
                Ok(()) => {
                    dialog.close();
                }
                Err(text) => error.set_label(&text),
            }
        })
    };
    let commit_for_apply = commit.clone();
    apply.connect_clicked(move |_| {
        commit_for_apply(Some(Shaping {
            join_left: join_left.is_active(),
            join_right: join_right.is_active(),
        }));
    });
    clear.connect_clicked(move |_| commit(None));

    crate::app::present_named(&dialog, &shell.window);
}

fn button(title: &str, id: &str) -> gtk::Button {
    let button = gtk::Button::builder().label(title).build();
    identify(&button, id);
    button
}
