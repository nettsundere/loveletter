//! The "Overshoot and Ink Traps" dialog. It sets the overall overshoot, each
//! zone's own overshoot (an empty field is derived from the overall one), the
//! ink traps in the crotches, and narrowing where strokes crowd, then Apply
//! applies them. These are the same rules that `loveletter font set-style
//! --rules` sets.

use loveletter_ui_text::tr;
use std::rc::Rc;

use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;
use loveletter_font::{Op, Zone};
use loveletter_ui_ids as ids;

use crate::app::Shell;
use crate::identifier::{identify, identify_named};

pub fn show(shell: Rc<Shell>) {
    let Some(font) = shell.font_now() else {
        shell.set_status(tr!("Open or create a font to set its overshoot."));
        return;
    };
    let rules = font.style.rules.clone();
    let form = gtk::Grid::builder()
        .row_spacing(12)
        .column_spacing(8)
        .margin_start(20)
        .margin_end(20)
        .margin_top(20)
        .margin_bottom(20)
        .build();

    let entry = |row: i32, caption: &str, id: &str, text: &str, placeholder: &str| {
        let label = gtk::Label::builder()
            .label(caption.trim_end_matches([':', '：']))
            .xalign(1.0)
            .build();
        let field = gtk::Entry::builder()
            .text(text)
            .placeholder_text(placeholder)
            .hexpand(true)
            .activates_default(true)
            .build();
        identify_named(&field, id, caption);
        form.attach(&label, 0, row, 1, 1);
        form.attach(&field, 1, row, 2, 1);
        field
    };
    let all = entry(
        0,
        tr!("Overshoot:"),
        ids::OVERSHOOT_ALL,
        &trim(rules.overshoot),
        "",
    );
    let mut zones: Vec<(Zone, gtk::Entry)> = Vec::new();
    for (row, (zone, id, caption)) in (1..).zip(ids::overshoot_zone_fields()) {
        let field = entry(
            row,
            caption,
            id,
            &ids::overshoot_zone_text(&rules, zone),
            &ids::overshoot_zone_placeholder(&rules, zone),
        );
        zones.push((zone, field));
    }
    let hint = gtk::Label::builder()
        .label(tr!("Empty zones are derived from the overshoot."))
        .wrap(true)
        .xalign(0.0)
        .css_classes(vec!["dim-label"])
        .build();
    form.attach(&hint, 1, 6, 2, 1);
    let ink_traps = gtk::CheckButton::builder()
        .label(tr!("Ink traps in crotches"))
        .active(rules.ink_traps)
        .build();
    identify(&ink_traps, ids::INK_TRAPS);
    form.attach(&ink_traps, 1, 7, 2, 1);
    let narrow_where_crowded = gtk::CheckButton::builder()
        .label(tr!("Narrow strokes where they crowd"))
        .active(rules.narrow_where_crowded)
        .build();
    identify(&narrow_where_crowded, ids::NARROW_WHERE_CROWDED);
    form.attach(&narrow_where_crowded, 1, 8, 2, 1);

    let error = gtk::Label::builder()
        .label("")
        .wrap(true)
        .xalign(0.0)
        .css_classes(vec!["error"])
        .build();
    identify(&error, ids::OVERSHOOT_ERROR);
    form.attach(&error, 1, 9, 2, 1);

    let cancel = button(tr!("Cancel"), ids::OVERSHOOT_CANCEL);
    let apply = button(tr!("Apply"), ids::OVERSHOOT_APPLY);
    apply.add_css_class("suggested-action");
    let buttons = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .halign(gtk::Align::End)
        .build();
    buttons.append(&cancel);
    buttons.append(&apply);
    form.attach(&buttons, 0, 10, 3, 1);

    let dialog = adw::Dialog::builder()
        // Always floating: a dialog shown as a bottom sheet loses its
        // accessible name, and a screen reader then announces an unnamed
        // dialog.
        .presentation_mode(adw::DialogPresentationMode::Floating)
        .title(tr!("Overshoot and Ink Traps"))
        .content_width(420)
        .build();
    identify(&dialog, ids::OVERSHOOT_SHEET);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&form));
    dialog.set_child(Some(&toolbar));
    dialog.set_default_widget(Some(&apply));
    dialog.set_focus(Some(&all));

    let dialog_for_cancel = dialog.clone();
    cancel.connect_clicked(move |_| {
        dialog_for_cancel.close();
    });

    let dialog_for_apply = dialog.clone();
    let shell_for_apply = shell.clone();
    apply.connect_clicked(move |_| {
        // The style as it is now: another surface may have changed it
        // since the dialog opened.
        let Some(font) = shell_for_apply.font_now() else {
            return;
        };
        let mut style = font.style.clone();
        let texts: Vec<(Zone, String)> = zones
            .iter()
            .map(|(zone, field)| (*zone, field.text().to_string()))
            .collect();
        match ids::overshoot_rules(
            &style.rules,
            &all.text(),
            &texts,
            ink_traps.is_active(),
            narrow_where_crowded.is_active(),
        ) {
            Ok(rules) => style.rules = rules,
            Err(text) => {
                error.set_label(&text);
                return;
            }
        }
        match shell_for_apply.op_execute(Op::SetStyle { style }, tr!("Could not set the overshoot"))
        {
            Ok(()) => {
                dialog_for_apply.close();
            }
            Err(text) => error.set_label(&text),
        }
    });

    crate::app::present_named(&dialog, &shell.window);
}

fn trim(v: f64) -> String {
    if v.fract() == 0.0 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}

fn button(title: &str, id: &str) -> gtk::Button {
    let button = gtk::Button::builder().label(title).build();
    identify(&button, id);
    button
}
