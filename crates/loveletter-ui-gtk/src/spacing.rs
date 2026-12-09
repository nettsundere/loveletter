//! The "Spacing & Kerning" dialog: the sidebearings of one glyph and the
//! kern of one pair, with the current values shown. It takes the same inputs
//! that `loveletter glyph set-sidebearings` and `loveletter kern set` / `kern
//! delete` take, and nothing more.

// The app maintainers will add the menu that opens this dialog in a later
// change. Until then the entry point is intentionally unused.
#![allow(dead_code)]

use loveletter_ui_text::tr;
use std::rc::Rc;

use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;
use loveletter_font::{Font, Op};
use loveletter_ui_ids as ids;

use crate::app::{Shell, plain_error, trim_number};
use crate::identifier::{identify, identify_named};

/// Open the dialog. `font` is the open font, which gives the current values.
/// `glyph` is the main window's current glyph, which the dialog proposes for
/// both sections.
pub fn show(shell: Rc<Shell>, font: &Font, glyph: &str) {
    let font = font.clone();

    // The glyph's current sidebearings, shown as the fields' starting point.
    let (left_text, right_text) = match font
        .glyph(glyph)
        .ok()
        .and_then(|g| loveletter_font::sidebearings_of(&font, g).ok().flatten())
    {
        // Rounded to the tenth, as `glyph measure` reports them: the raw
        // bounds carry float noise like 0.0119 that nobody typed.
        Some((left, right)) => (
            trim_number((left * 10.0).round() / 10.0),
            trim_number((right * 10.0).round() / 10.0),
        ),
        None => (String::new(), String::new()),
    };

    let form = gtk::Grid::builder()
        .row_spacing(12)
        .column_spacing(8)
        .margin_start(20)
        .margin_end(20)
        .margin_top(20)
        .margin_bottom(20)
        .build();

    // One glyph: its name, and the white on each side of its ink.
    let glyph_entry = entry(glyph, ids::SPACING_GLYPH, 20, tr!("Glyph"));
    glyph_entry.set_hexpand(true);
    form.attach(&label(tr!("Glyph")), 0, 0, 1, 1);
    form.attach(&glyph_entry, 1, 0, 3, 1);

    let left = entry(&left_text, ids::SPACING_LEFT, 9, tr!("Left sidebearing"));
    let right = entry(&right_text, ids::SPACING_RIGHT, 9, tr!("Right sidebearing"));
    let set_sidebearings = button(tr!("Set"), ids::SPACING_SET_SIDEBEARINGS);
    form.attach(&label(tr!("Left")), 0, 1, 1, 1);
    form.attach(&left, 1, 1, 1, 1);
    form.attach(&label(tr!("Right")), 2, 1, 1, 1);
    form.attach(&right, 3, 1, 1, 1);
    form.attach(&set_sidebearings, 4, 1, 1, 1);

    // One pair: two glyphs and the kern between them.
    let pair_left = entry(
        glyph,
        ids::SPACING_PAIR_LEFT,
        12,
        tr!("Left glyph of the pair"),
    );
    let pair_right = entry(
        "",
        ids::SPACING_PAIR_RIGHT,
        12,
        tr!("Right glyph of the pair"),
    );
    form.attach(&label(tr!("Pair")), 0, 2, 1, 1);
    form.attach(&pair_left, 1, 2, 1, 1);
    form.attach(&label(tr!("Right")), 2, 2, 1, 1);
    form.attach(&pair_right, 3, 2, 1, 1);

    let kern = entry("", ids::SPACING_KERN, 9, tr!("Kern value"));
    let load_kern = button(tr!("Load"), ids::SPACING_LOAD_KERN);
    form.attach(&label(tr!("Kern")), 0, 3, 1, 1);
    form.attach(&kern, 1, 3, 1, 1);
    form.attach(&load_kern, 2, 3, 1, 1);

    // Why the loaded pair is kerned as it is: `kern explain`'s sentences.
    // Each line is shown only while it has text.
    let because = sentence(ids::SPACING_KERN_BECAUSE);
    let in_font = sentence(ids::SPACING_KERN_IN_FONT);
    let next = sentence(ids::SPACING_KERN_NEXT);
    form.attach(&because, 1, 4, 4, 1);
    form.attach(&in_font, 1, 5, 4, 1);
    form.attach(&next, 1, 6, 4, 1);

    // Whether a kern set here moves the rest of the font with it.
    let state = gtk::Label::builder()
        .label(ids::kerning_state_line(&font))
        .wrap(true)
        .max_width_chars(LINE_CHARS)
        .xalign(0.0)
        .css_classes(vec!["dim-label"])
        .build();
    identify(&state, ids::SPACING_KERNING_STATE);
    form.attach(&state, 1, 7, 4, 1);

    let error = gtk::Label::builder()
        .label("")
        .wrap(true)
        .max_width_chars(LINE_CHARS)
        .xalign(0.0)
        .css_classes(vec!["error"])
        .build();
    identify(&error, ids::SPACING_ERROR);
    form.attach(&error, 1, 8, 4, 1);

    let clear = button(tr!("Clear Kern"), ids::SPACING_CLEAR_KERN);
    let set_kern = button(tr!("Set Kern"), ids::SPACING_SET_KERN);
    set_kern.add_css_class("suggested-action");
    let close = button(tr!("Close"), ids::SPACING_CLOSE);
    let buttons = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .halign(gtk::Align::End)
        .build();
    buttons.append(&clear);
    buttons.append(&set_kern);
    buttons.append(&close);
    form.attach(&buttons, 0, 9, 5, 1);

    let dialog = adw::Dialog::builder()
        // The dialog always floats. Presented as a bottom sheet, a dialog loses
        // its accessible name, and a screen reader announces it without a name.
        .presentation_mode(adw::DialogPresentationMode::Floating)
        .title(tr!("Spacing & Kerning"))
        .content_width(560)
        .build();
    identify(&dialog, ids::SPACING_SHEET);
    // The sentences appear and disappear with the loaded pair. In a window
    // too short for all of them, the dialog scrolls rather than spilling over.
    let scrolled = gtk::ScrolledWindow::builder()
        .child(&form)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .propagate_natural_height(true)
        .build();
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&scrolled));
    dialog.set_child(Some(&toolbar));
    dialog.set_default_widget(Some(&set_kern));
    dialog.set_focus(Some(&glyph_entry));

    let dialog_for_close = dialog.clone();
    close.connect_clicked(move |_| {
        dialog_for_close.close();
    });

    // Set: empty sides keep their current value, exactly as the CLI does.
    let shell_for_sidebearings = shell.clone();
    let (
        glyph_for_sidebearings,
        left_for_sidebearings,
        right_for_sidebearings,
        error_for_sidebearings,
    ) = (
        glyph_entry.clone(),
        left.clone(),
        right.clone(),
        error.clone(),
    );
    let error_for_sidebearings_dialog = dialog.clone();
    set_sidebearings.connect_clicked(move |_| {
        let name = glyph_for_sidebearings.text().to_string();
        let name = name.trim();
        if name.is_empty() {
            error_for_sidebearings.set_label(tr!("Name the glyph to space."));
            return;
        }
        let hint = tr!("Write the sidebearings as numbers, or leave a side empty to keep it.");
        let left_value = match optional_number(&left_for_sidebearings.text()) {
            Ok(value) => value,
            Err(()) => {
                error_for_sidebearings.set_label(hint);
                return;
            }
        };
        let right_value = match optional_number(&right_for_sidebearings.text()) {
            Ok(value) => value,
            Err(()) => {
                error_for_sidebearings.set_label(hint);
                return;
            }
        };
        match shell_for_sidebearings.op_execute(
            Op::SetSidebearings {
                glyph: name.to_owned(),
                left: left_value,
                right: right_value,
            },
            tr!("Could not set the sidebearings"),
        ) {
            // Done, as on macOS: the dialog closes on a change it made.
            Ok(()) => {
                error_for_sidebearings_dialog.close();
            }
            Err(text) => error_for_sidebearings.set_label(&text),
        }
    });

    // Load: fill the kern field with the pair's current value, and explain
    // why the pair is kerned as it is.
    let (pair_left_for_load, pair_right_for_load, kern_for_load) =
        (pair_left.clone(), pair_right.clone(), kern.clone());
    let (because_for_load, in_font_for_load, next_for_load, error_for_load) =
        (because, in_font, next, error.clone());
    let shell_for_load = shell.clone();
    load_kern.connect_clicked(move |_| {
        let left = pair_left_for_load.text().to_string();
        let right = pair_right_for_load.text().to_string();
        let (left, right) = (left.trim(), right.trim());
        if left.is_empty() || right.is_empty() {
            return;
        }
        // The font as it is now, not as it was when the dialog opened.
        kern_for_load.set_text(&trim_number(shell_for_load.kern_of(left, right)));
        let lines = [&because_for_load, &in_font_for_load, &next_for_load];
        match shell_for_load.with_font(|font| loveletter_font::explain_pair(font, left, right)) {
            Some(Ok(explained)) => {
                error_for_load.set_label("");
                let said = [
                    Some(explained.because),
                    Some(explained.in_font),
                    explained.next,
                ];
                for (line, text) in lines.into_iter().zip(said) {
                    say(line, text.as_deref());
                }
            }
            Some(Err(e)) => {
                for line in lines {
                    say(line, None);
                }
                error_for_load.set_label(&plain_error(tr!("Could not read the pair"), &e));
            }
            None => {}
        }
    });

    // Set Kern: one value for the pair.
    let shell_for_set_kern = shell.clone();
    let (pair_left_for_set, pair_right_for_set, kern_for_set, error_for_set) = (
        pair_left.clone(),
        pair_right.clone(),
        kern.clone(),
        error.clone(),
    );
    let error_for_set_dialog = dialog.clone();
    set_kern.connect_clicked(move |_| {
        let left = pair_left_for_set.text().to_string();
        let right = pair_right_for_set.text().to_string();
        let (left, right) = (left.trim(), right.trim());
        if left.is_empty() || right.is_empty() {
            error_for_set.set_label(tr!("Name both glyphs of the pair."));
            return;
        }
        let Some(value) = required_number(&kern_for_set.text()) else {
            error_for_set.set_label(tr!("Kern must be a number."));
            return;
        };
        // As with `kern set`, a named class must exist and be on its side of
        // the pair.
        match shell_for_set_kern.set_hand_pair(left, right, value, tr!("Could not set the kern")) {
            // Done, as on macOS: the dialog closes on a change it made.
            Ok(()) => {
                error_for_set_dialog.close();
            }
            Err(text) => error_for_set.set_label(&text),
        }
    });

    // Clear: remove the pair's kern.
    let shell_for_clear = shell.clone();
    let (pair_left_for_clear, pair_right_for_clear, error_for_clear) =
        (pair_left, pair_right, error);
    let error_for_clear_dialog = dialog.clone();
    clear.connect_clicked(move |_| {
        let left = pair_left_for_clear.text().to_string();
        let right = pair_right_for_clear.text().to_string();
        let (left, right) = (left.trim(), right.trim());
        if left.is_empty() || right.is_empty() {
            error_for_clear.set_label(tr!("Name both glyphs of the pair."));
            return;
        }
        // As with `kern delete`, a pair that the measure kerned is kept at 0
        // by hand.
        let op = shell_for_clear.clear_pair_op(left, right);
        match shell_for_clear.op_execute(op, tr!("Could not clear the kern")) {
            // Done, as on macOS: the dialog closes on a change it made.
            Ok(()) => {
                error_for_clear_dialog.close();
            }
            Err(text) => error_for_clear.set_label(&text),
        }
    });

    crate::app::present_named(&dialog, &shell.window);
}

/// An optional number: empty means "keep the current value", and anything
/// else must parse. The CLI accepts an absent side, not a malformed one, so
/// this function tells the two apart.
fn optional_number(text: &str) -> Result<Option<f64>, ()> {
    let text = text.trim();
    if text.is_empty() {
        Ok(None)
    } else {
        text.parse().map(Some).map_err(|_| ())
    }
}

/// A required number, as `kern set` takes it.
fn required_number(text: &str) -> Option<f64> {
    let text = text.trim();
    if text.is_empty() {
        None
    } else {
        text.parse().ok()
    }
}

/// The largest width that a wrapping line of the dialog asks for, in
/// characters. Without this bound, a label asks for the width of its whole
/// text, and GTK then measures the dialog shorter than it turns out.
const LINE_CHARS: i32 = 56;

/// One of the sentences about the pair: wrapped, and hidden until it has text.
fn sentence(id: &str) -> gtk::Label {
    let line = gtk::Label::builder()
        .label("")
        .wrap(true)
        .max_width_chars(LINE_CHARS)
        .xalign(0.0)
        .visible(false)
        .build();
    identify(&line, id);
    line
}

/// Show `text` on a sentence line in the app's language, or hide the line.
fn say(line: &gtk::Label, text: Option<&str>) {
    match text.filter(|t| !t.is_empty()) {
        Some(text) => {
            line.set_label(&loveletter_ui_text::message(text));
            line.set_visible(true);
        }
        None => {
            line.set_label("");
            line.set_visible(false);
        }
    }
}

fn label(text: &str) -> gtk::Label {
    gtk::Label::builder().label(text).xalign(1.0).build()
}

/// An entry that a screen reader names by `caption`.
fn entry(text: &str, id: &str, chars: i32, caption: &str) -> gtk::Entry {
    let e = gtk::Entry::builder().text(text).width_chars(chars).build();
    identify_named(&e, id, caption);
    e
}

fn button(title: &str, id: &str) -> gtk::Button {
    let b = gtk::Button::builder().label(title).build();
    identify(&b, id);
    b
}
