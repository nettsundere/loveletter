//! The "New Glyph" dialog: a name, an optional code point, an advance, and
//! the glyphs that it is a ligature of, then Create. It takes the same inputs
//! as `loveletter glyph new`. A filled "Ligature of" field works as
//! `--ligature-of`: the dialog makes one undo step, and the new glyph is as
//! wide as its parts unless the advance was changed.

use loveletter_ui_text::tr;
use std::rc::Rc;

use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;
use loveletter_font::Op;
use loveletter_ui_ids as ids;

use crate::app::{Shell, plain_error};
use crate::identifier::{identify, identify_named};

pub fn show(shell: Rc<Shell>) {
    let form = gtk::Grid::builder()
        .row_spacing(12)
        .column_spacing(8)
        .margin_start(20)
        .margin_end(20)
        .margin_top(20)
        .margin_bottom(20)
        .build();
    let name = row(&form, 0, tr!("Name"), "", ids::NEW_GLYPH_NAME);
    let unicode = row(&form, 1, tr!("Code"), "", ids::NEW_GLYPH_UNICODE);
    let advance = row(&form, 2, tr!("Advance"), "500", ids::NEW_GLYPH_ADVANCE);
    let ligature_of = row(&form, 3, tr!("Ligature of"), "", ids::NEW_GLYPH_LIGATURE_OF);
    ligature_of.set_placeholder_text(Some(tr!("Empty for a plain glyph, or f, i")));

    let error = gtk::Label::builder()
        .label("")
        .wrap(true)
        .xalign(0.0)
        .css_classes(vec!["error"])
        .build();
    identify(&error, ids::NEW_GLYPH_ERROR);
    form.attach(&error, 1, 4, 2, 1);

    let cancel = button(tr!("Cancel"), ids::NEW_GLYPH_CANCEL);
    let create = button(tr!("Create"), ids::NEW_GLYPH_CREATE);
    create.add_css_class("suggested-action");
    let buttons = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .halign(gtk::Align::End)
        .build();
    buttons.append(&cancel);
    buttons.append(&create);
    form.attach(&buttons, 0, 5, 3, 1);

    let dialog = adw::Dialog::builder()
        // Always floating. A dialog shown as a bottom sheet loses its
        // accessible name, and a screen reader then announces an unnamed dialog.
        .presentation_mode(adw::DialogPresentationMode::Floating)
        .title(tr!("New Glyph"))
        .content_width(420)
        .build();
    identify(&dialog, ids::NEW_GLYPH_SHEET);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&form));
    dialog.set_child(Some(&toolbar));
    dialog.set_default_widget(Some(&create));
    dialog.set_focus(Some(&name));

    let dialog_for_cancel = dialog.clone();
    cancel.connect_clicked(move |_| {
        dialog_for_cancel.close();
    });

    let dialog_for_create = dialog.clone();
    let shell_for_create = shell.clone();
    create.connect_clicked(move |_| {
        let name = name.text().to_string();
        let name = name.trim();
        if name.is_empty() {
            error.set_label(tr!("A glyph needs a name."));
            return;
        }
        let advance_text = advance.text().trim().to_owned();
        let advance = advance_text.parse::<f64>().unwrap_or(500.0);
        let mut unicodes = Vec::new();
        if let Some(ch) = parse_code_point(&unicode.text()) {
            unicodes.push(ch);
        }
        let parts: Vec<String> = ligature_of
            .text()
            .split(',')
            .map(|p| p.trim().to_owned())
            .filter(|p| !p.is_empty())
            .collect();
        let op = if parts.is_empty() {
            Ok(Op::AddGlyph {
                name: name.to_owned(),
                unicodes,
                advance,
            })
        } else {
            // As wide as its parts, unless the advance was changed.
            let width = (advance_text != "500").then_some(advance);
            let Some(op) = shell_for_create.with_font(|font| {
                loveletter_font::ops::new_ligature_op(
                    font,
                    name,
                    &parts,
                    loveletter_font::model::LigatureKind::Liga,
                    unicodes,
                    width,
                )
            }) else {
                // No font is open, so there is nothing to add a glyph to.
                dialog_for_create.close();
                return;
            };
            op
        };
        match op.and_then(|op| shell_for_create.glyph_execute(op)) {
            Ok(()) => {
                dialog_for_create.close();
            }
            Err(e) => error.set_label(&plain_error(tr!("Could not add the glyph"), &e)),
        }
    });

    crate::app::present_named(&dialog, &shell.window);
}

/// A labelled entry on one row of the form.
fn row(form: &gtk::Grid, index: i32, label: &str, value: &str, id: &str) -> gtk::Entry {
    let caption = gtk::Label::builder().label(label).xalign(1.0).build();
    let entry = gtk::Entry::builder()
        .text(value)
        .hexpand(true)
        .activates_default(true)
        .build();
    identify_named(&entry, id, label);
    form.attach(&caption, 0, index, 1, 1);
    form.attach(&entry, 1, index, 2, 1);
    entry
}

fn button(title: &str, id: &str) -> gtk::Button {
    let button = gtk::Button::builder().label(title).build();
    identify(&button, id);
    button
}

/// A code point typed as `a` or `U+0041`, or `None` for an empty field.
fn parse_code_point(text: &str) -> Option<char> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let hex = text.strip_prefix("U+").or_else(|| text.strip_prefix("u+"));
    match hex {
        Some(digits) => u32::from_str_radix(digits, 16)
            .ok()
            .and_then(char::from_u32),
        None => text.chars().next(),
    }
}
