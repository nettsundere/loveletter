//! The "Add Standard Features" dialog: small capitals, fractions, figure
//! forms and a language's own forms made from the font's own glyphs, as
//! `loveletter font features add smcp,frac,…` makes them. The dialog shows one
//! checkbox for each feature that it can make. Add makes the ticked ones in one
//! undoable step, and the dialog reports what it made and what is left to draw
//! by hand.

use loveletter_ui_text::tr;
use std::rc::Rc;

use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;
use loveletter_font::AlternateFeature;
use loveletter_font::feature_forms::{MADE, add_features_op};
use loveletter_ui_ids as ids;

use crate::app::Shell;
use crate::identifier::identify;

pub fn show(shell: Rc<Shell>) {
    if !shell.has_font() {
        shell.set_status(tr!("Open or create a font first."));
        return;
    }

    let form = gtk::Grid::builder()
        .row_spacing(8)
        .column_spacing(12)
        .margin_start(20)
        .margin_end(20)
        .margin_top(20)
        .margin_bottom(20)
        .build();
    let hint = gtk::Label::builder()
        .label(tr!(
            "Made from the font's own glyphs, in one step you can undo."
        ))
        .wrap(true)
        .xalign(0.0)
        .css_classes(vec!["dim-label"])
        .build();
    form.attach(&hint, 0, 0, 2, 1);
    let rows = MADE.len().div_ceil(2);
    let checks: Vec<(AlternateFeature, gtk::CheckButton)> = MADE
        .iter()
        .enumerate()
        .map(|(i, feature)| {
            let check = gtk::CheckButton::with_label(&ids::alternate_feature_title(*feature));
            identify(&check, &ids::add_feature_check(&feature.tag()));
            form.attach(&check, (i / rows) as i32, 1 + (i % rows) as i32, 1, 1);
            (*feature, check)
        })
        .collect();
    let summary = gtk::Label::builder()
        .label("")
        .wrap(true)
        .xalign(0.0)
        .selectable(true)
        .build();
    identify(&summary, ids::ADD_FEATURES_SUMMARY);
    form.attach(&summary, 0, 1 + rows as i32, 2, 1);

    let cancel = button(tr!("Cancel"), ids::ADD_FEATURES_CANCEL);
    let apply = button(tr!("Add"), ids::ADD_FEATURES_APPLY);
    apply.add_css_class("suggested-action");
    let buttons = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .halign(gtk::Align::End)
        .build();
    buttons.append(&cancel);
    buttons.append(&apply);
    form.attach(&buttons, 0, 2 + rows as i32, 2, 1);

    let dialog = adw::Dialog::builder()
        // The dialog always floats. Presented as a bottom sheet, a dialog loses
        // its accessible name, and a screen reader announces it without a name.
        .presentation_mode(adw::DialogPresentationMode::Floating)
        .title(tr!("Add Standard Features"))
        .content_width(540)
        .build();
    identify(&dialog, ids::ADD_FEATURES_SHEET);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&form));
    dialog.set_child(Some(&toolbar));
    dialog.set_default_widget(Some(&apply));

    let checks = Rc::new(checks);
    let chosen = {
        let checks = checks.clone();
        move || -> Vec<AlternateFeature> {
            checks
                .iter()
                .filter(|(_, c)| c.is_active())
                .map(|(f, _)| *f)
                .collect()
        }
    };
    // Add is offered only while something is ticked.
    let follow = {
        let apply = apply.clone();
        let chosen = chosen.clone();
        Rc::new(move || apply.set_sensitive(!chosen().is_empty()))
    };
    follow();
    for (_, check) in checks.iter() {
        let follow = follow.clone();
        check.connect_toggled(move |_| follow());
    }

    let dialog_for_cancel = dialog.clone();
    cancel.connect_clicked(move |_| {
        dialog_for_cancel.close();
    });

    // Add runs one op from the font crate, which is one undo step. The dialog
    // stays open and reports what it made and what is left to draw. The Cancel
    // button then reads Done.
    let shell_for_apply = shell.clone();
    apply.connect_clicked(move |_| {
        let shell = &shell_for_apply;
        let features = chosen();
        if features.is_empty() {
            show_error(&summary, tr!("Tick the features to make."));
            return;
        }
        let failed = tr!("Could not add the features");
        let built = shell.with_font(|font| add_features_op(font, &features));
        let (op, added) = match built {
            Some(Ok(built)) => built,
            Some(Err(e)) => {
                show_error(&summary, &crate::app::plain_error(failed, &e));
                return;
            }
            None => return,
        };
        match shell.op_execute(op, failed) {
            Ok(()) => {
                let line = ids::features_added_line(&added);
                for (_, check) in checks.iter() {
                    check.set_active(false);
                }
                summary.remove_css_class("error");
                summary.set_label(&line);
                cancel.set_label(tr!("Done"));
                shell.set_status(&line);
            }
            Err(text) => show_error(&summary, &text),
        }
    });

    crate::app::present_named(&dialog, &shell.window);
}

fn show_error(summary: &gtk::Label, text: &str) {
    summary.add_css_class("error");
    summary.set_label(text);
}

fn button(title: &str, id: &str) -> gtk::Button {
    let button = gtk::Button::builder().label(title).build();
    identify(&button, id);
    button
}
