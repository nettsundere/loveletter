//! The "Metrics" dialog: upm, ascender, descender, x-height, cap height and
//! italic angle, then Apply. It takes the same six inputs as
//! `loveletter font set-metrics`. An empty field keeps its current value.

use loveletter_ui_text::tr;
use std::rc::Rc;

use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;
use loveletter_font::{Metrics, Op};
use loveletter_ui_ids as ids;

use crate::app::{Shell, parse_optional};
use crate::identifier::{identify, identify_named};

pub fn show(shell: Rc<Shell>) {
    if !shell.has_font() {
        shell.set_status(tr!("Open or create a font to set its metrics."));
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
    let upm = row(&form, 0, tr!("Upm"), ids::METRICS_UPM);
    let ascender = row(&form, 1, tr!("Ascender"), ids::METRICS_ASCENDER);
    let descender = row(&form, 2, tr!("Descender"), ids::METRICS_DESCENDER);
    let x_height = row(&form, 3, "x-height", ids::METRICS_X_HEIGHT);
    let cap_height = row(&form, 4, tr!("Cap height"), ids::METRICS_CAP_HEIGHT);
    let italic_angle = row(&form, 5, tr!("Italic angle"), ids::METRICS_ITALIC_ANGLE);
    // The same as `font set-metrics --remap`: the glyphs move with the lines.
    let remap = gtk::CheckButton::with_label(tr!("Move glyphs to the new lines"));
    identify(&remap, ids::METRICS_REMAP);
    form.attach(&remap, 1, 6, 2, 1);

    let error = gtk::Label::builder()
        .label("")
        .wrap(true)
        .xalign(0.0)
        .css_classes(vec!["error"])
        .build();
    identify(&error, ids::METRICS_ERROR);
    form.attach(&error, 1, 7, 2, 1);

    let cancel = button(tr!("Cancel"), ids::METRICS_CANCEL);
    let apply = button(tr!("Apply"), ids::METRICS_APPLY);
    apply.add_css_class("suggested-action");
    let buttons = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .halign(gtk::Align::End)
        .build();
    buttons.append(&cancel);
    buttons.append(&apply);
    form.attach(&buttons, 0, 8, 3, 1);

    let dialog = adw::Dialog::builder()
        // Always floating. A dialog shown as a bottom sheet loses its
        // accessible name, and a screen reader then announces an unnamed dialog.
        .presentation_mode(adw::DialogPresentationMode::Floating)
        .title(tr!("Metrics"))
        .content_width(420)
        .build();
    identify(&dialog, ids::METRICS_SHEET);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&form));
    dialog.set_child(Some(&toolbar));
    dialog.set_default_widget(Some(&apply));
    dialog.set_focus(Some(&upm));

    let dialog_for_cancel = dialog.clone();
    cancel.connect_clicked(move |_| {
        dialog_for_cancel.close();
    });

    let dialog_for_apply = dialog.clone();
    let shell_for_apply = shell.clone();
    apply.connect_clicked(move |_| {
        let m = shell_for_apply.current_metrics();
        let metrics = Metrics {
            upm: parse_optional::<u16>(&upm.text()).unwrap_or(m.upm),
            ascender: parse_optional::<f64>(&ascender.text()).unwrap_or(m.ascender),
            descender: parse_optional::<f64>(&descender.text()).unwrap_or(m.descender),
            x_height: parse_optional::<f64>(&x_height.text()).unwrap_or(m.x_height),
            cap_height: parse_optional::<f64>(&cap_height.text()).unwrap_or(m.cap_height),
            italic_angle: parse_optional::<f64>(&italic_angle.text()).unwrap_or(m.italic_angle),
        };
        let op = if remap.is_active() {
            match shell_for_apply.with_font(|font| loveletter_font::remap::remap_op(font, &metrics))
            {
                Some(Ok(op)) => op,
                Some(Err(e)) => {
                    error.set_label(&crate::app::plain_error(
                        tr!("Could not set the metrics"),
                        &e,
                    ));
                    return;
                }
                None => return,
            }
        } else {
            Op::SetMetrics { metrics }
        };
        match shell_for_apply.op_execute(op, tr!("Could not set the metrics")) {
            Ok(()) => {
                dialog_for_apply.close();
            }
            Err(text) => error.set_label(&text),
        }
    });

    crate::app::present_named(&dialog, &shell.window);
}

/// A labelled entry on one row of the form. It starts empty, because an
/// empty field keeps the current metric.
fn row(form: &gtk::Grid, index: i32, label: &str, id: &str) -> gtk::Entry {
    let caption = gtk::Label::builder().label(label).xalign(1.0).build();
    let entry = gtk::Entry::builder()
        .text("")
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
