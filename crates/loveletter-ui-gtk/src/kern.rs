//! The "Set Kern Pair" dialog: two glyphs and the kerning value between them,
//! then Apply. These are the same three inputs that `loveletter kern set`
//! takes. Under the fields, the dialog draws the pair at the value being
//! typed, before anything is written (what `kern try` draws for one value).
//! After Apply, the dialog names the pairs that the voice re-kerned along
//! with the hand pair (`kern set`'s `rekerned_pairs`). Keep Only This Pair
//! undoes that re-kern and keeps the pair, as `kern set --no-rekern` does.
//! Tick Vertical to kern a column pair instead, as `kern set --vertical`
//! does. The captions then read Upper and Lower, and the preview draws the
//! column. Apply is one undo step with nothing re-kerned, so the dialog
//! closes once the pair is set.

use loveletter_ui_text::tr;
use std::cell::RefCell;
use std::rc::Rc;

use gtk::accessible::Property;
use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;
use loveletter_render::{Scene, SceneOptions, column_pair_scene, layout_sha, text_scene};
use loveletter_ui_ids as ids;

use crate::app::Shell;
use crate::draw::{Palette, draw_scene};
use crate::identifier::{identify, identify_named};

/// The pair drawn at the value being typed, in pixels.
const PREVIEW_HEIGHT: i32 = 96;

/// What Apply set, kept for Keep Only This Pair: the pair, its value, the
/// history entry of the change and how many pairs the change re-kerned.
#[derive(Debug, Clone)]
struct Applied {
    left: String,
    right: String,
    value: f64,
    id: u64,
    rekerned: usize,
}

pub fn show(shell: Rc<Shell>) {
    if !shell.has_font() {
        shell.set_status(tr!("Open or create a font to kern it."));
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
    // The Vertical box. When it is ticked, the pair is kerned in a column,
    // the captions read Upper and Lower, and the preview draws the column.
    let vertical = gtk::CheckButton::builder().label(tr!("Vertical")).build();
    identify(&vertical, ids::KERN_SET_VERTICAL);
    form.attach(&vertical, 1, 0, 2, 1);

    let (left, left_caption) = row(&form, 1, tr!("Left"), ids::KERN_SET_LEFT);
    let (right, right_caption) = row(&form, 2, tr!("Right"), ids::KERN_SET_RIGHT);
    let (value, _) = row(&form, 3, tr!("Value"), ids::KERN_SET_VALUE);

    // The pair at the value being typed: its accessible description names
    // the layout it draws, as the preview strip's does.
    let scene: Rc<RefCell<Option<Scene>>> = Rc::new(RefCell::new(None));
    let preview = gtk::DrawingArea::builder()
        .content_height(PREVIEW_HEIGHT)
        .hexpand(true)
        .accessible_role(gtk::AccessibleRole::Img)
        .build();
    identify_named(&preview, ids::KERN_SET_PREVIEW, tr!("Preview"));
    preview.update_property(&[Property::Description(&ids::preview_value("-"))]);
    let drawn = scene.clone();
    preview.set_draw_func(move |area, cr, width, height| {
        if let Some(scene) = drawn.borrow().as_ref() {
            let palette = Palette::from_widget(area);
            draw_scene(cr, scene, f64::from(width), f64::from(height), &palette);
        }
    });
    form.attach(&preview, 1, 4, 2, 1);

    let rekerned = gtk::Label::builder()
        .label("")
        .wrap(true)
        .max_width_chars(40)
        .xalign(0.0)
        .css_classes(vec!["dim-label"])
        .build();
    identify(&rekerned, ids::KERN_SET_REKERNED);
    form.attach(&rekerned, 1, 5, 2, 1);

    let error = gtk::Label::builder()
        .label("")
        .wrap(true)
        // Without such a bound, a wrapping label requests the width of its
        // whole text. The dialog is then measured shorter than it becomes
        // once a refusal with its next step appears.
        .max_width_chars(40)
        .xalign(0.0)
        .css_classes(vec!["error"])
        .build();
    identify(&error, ids::KERN_SET_ERROR);
    form.attach(&error, 1, 6, 2, 1);

    let keep_only = button(tr!("Keep Only This Pair"), ids::KERN_SET_KEEP_ONLY);
    keep_only.set_visible(false);
    let cancel = button(tr!("Cancel"), ids::KERN_SET_CANCEL);
    let apply = button(tr!("Apply"), ids::KERN_SET_APPLY);
    apply.add_css_class("suggested-action");
    let buttons = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .build();
    buttons.append(&keep_only);
    let spacer = gtk::Box::builder().hexpand(true).build();
    buttons.append(&spacer);
    buttons.append(&cancel);
    buttons.append(&apply);
    form.attach(&buttons, 0, 7, 3, 1);

    let dialog = adw::Dialog::builder()
        // Always floating: presented as a bottom sheet, a dialog loses its
        // accessible name, and a screen reader hears an unnamed dialog.
        .presentation_mode(adw::DialogPresentationMode::Floating)
        .title(tr!("Set Kern Pair"))
        .content_width(460)
        .build();
    identify(&dialog, ids::KERN_SET_SHEET);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&form));
    dialog.set_child(Some(&toolbar));
    dialog.set_default_widget(Some(&apply));
    dialog.set_focus(Some(&left));

    // The pair drawn as it is typed: the two glyphs with the kern typed
    // between them, with nothing written (what `kern try` draws for one
    // value). In Vertical mode, the column that the two glyphs form, as
    // `kern set --vertical` would write it.
    let redraw = {
        let (shell, left, right, value, vertical) = (
            shell.clone(),
            left.clone(),
            right.clone(),
            value.clone(),
            vertical.clone(),
        );
        let (preview, scene) = (preview.clone(), scene.clone());
        Rc::new(move || {
            let (l, r) = (left.text().to_string(), right.text().to_string());
            let (l, r) = (l.trim().to_owned(), r.trim().to_owned());
            let kern = value.text().trim().parse::<f64>().unwrap_or(0.0);
            let drawn = shell
                .with_font(|font| {
                    if vertical.is_active() {
                        return column_pair_scene(font, &l, &r, kern);
                    }
                    if !(font.glyphs.contains_key(&l) && font.glyphs.contains_key(&r)) {
                        return None;
                    }
                    let layout = loveletter_font::layout_pair(font, &l, &r, kern);
                    let scene = text_scene(font, &layout, &SceneOptions::SHAPE).ok()?;
                    Some((scene, layout_sha(font, &layout)))
                })
                .flatten();
            // When nothing is drawn, the value is a layout of nothing
            // (`layout:-`). The macOS sheet and the preview strip show the
            // same value, so a scenario reads one value on both platforms.
            let value = drawn.as_ref().map_or_else(
                || {
                    if vertical.is_active() {
                        ids::preview_column_value("-")
                    } else {
                        ids::preview_value("-")
                    }
                },
                |(_, sha)| {
                    if vertical.is_active() {
                        ids::preview_column_value(sha)
                    } else {
                        ids::preview_value(sha)
                    }
                },
            );
            *scene.borrow_mut() = drawn.map(|(scene, _)| scene);
            preview.update_property(&[Property::Description(&value)]);
            preview.queue_draw();
        })
    };
    for entry in [&left, &right, &value] {
        let redraw = redraw.clone();
        entry.connect_changed(move |_| redraw());
    }
    // Ticking Vertical relabels the sides and draws the column at once.
    let relabel = {
        let (vertical, left_caption, right_caption) = (
            vertical.clone(),
            left_caption.clone(),
            right_caption.clone(),
        );
        move || {
            let (l, r) = if vertical.is_active() {
                (tr!("Upper"), tr!("Lower"))
            } else {
                (tr!("Left"), tr!("Right"))
            };
            left_caption.set_label(l);
            right_caption.set_label(r);
        }
    };
    {
        let relabel = relabel.clone();
        let redraw = redraw.clone();
        vertical.connect_toggled(move |_| {
            relabel();
            redraw();
        });
    }
    relabel();
    redraw();

    let dialog_for_cancel = dialog.clone();
    cancel.connect_clicked(move |_| {
        dialog_for_cancel.close();
    });

    let applied: Rc<RefCell<Option<Applied>>> = Rc::new(RefCell::new(None));
    let dialog_for_apply = dialog.clone();
    let shell_for_apply = shell.clone();
    let (rekerned_for_apply, keep_only_for_apply, cancel_for_apply, error_for_apply) = (
        rekerned.clone(),
        keep_only.clone(),
        cancel.clone(),
        error.clone(),
    );
    let applied_for_apply = applied.clone();
    apply.connect_clicked(move |_| {
        let left = left.text().to_string();
        let right = right.text().to_string();
        let value = value.text().to_string();
        if left.trim().is_empty() || right.trim().is_empty() {
            error_for_apply.set_label(tr!("Name both glyphs of the pair."));
            return;
        }
        let Ok(value) = value.trim().parse::<f64>() else {
            error_for_apply.set_label(tr!("Write the kern value as a number, like -40."));
            return;
        };
        // Vertical: `kern set --vertical`, one undo step, nothing re-kerned,
        // so the dialog closes once the pair is set.
        if vertical.is_active() {
            match shell_for_apply.set_vertical_hand_pair(
                left.trim(),
                right.trim(),
                value,
                tr!("Could not set the pair"),
            ) {
                Ok(()) => {
                    dialog_for_apply.close();
                }
                Err(text) => error_for_apply.set_label(&text),
            }
            return;
        }
        // As in `kern set`: a named class must exist and belong to its side.
        match shell_for_apply.set_hand_pair_naming_moves(
            left.trim(),
            right.trim(),
            value,
            tr!("Could not set the pair"),
        ) {
            Ok((moved, Some(id))) if !moved.is_empty() => {
                // Other pairs moved with the hand pair. The dialog stays
                // open, names them, and offers to keep only the hand pair.
                rekerned_for_apply.set_label(&ids::kern_set_rekerned_line(&moved));
                error_for_apply.set_label("");
                keep_only_for_apply.set_visible(true);
                cancel_for_apply.set_label(tr!("Done"));
                *applied_for_apply.borrow_mut() = Some(Applied {
                    left: left.trim().to_owned(),
                    right: right.trim().to_owned(),
                    value,
                    id,
                    rekerned: moved.len(),
                });
            }
            Ok(_) => {
                dialog_for_apply.close();
            }
            Err(text) => error_for_apply.set_label(&text),
        }
    });

    let shell_for_keep = shell.clone();
    let (rekerned_for_keep, error_for_keep) = (rekerned.clone(), error.clone());
    keep_only.connect_clicked(move |button| {
        let Some(applied) = applied.borrow_mut().take() else {
            return;
        };
        match shell_for_keep.keep_only_hand_pair(
            &applied.left,
            &applied.right,
            applied.value,
            applied.id,
            tr!("Could not set the pair"),
        ) {
            Ok(()) => {
                rekerned_for_keep.set_label(&ids::kern_set_kept_only_line(
                    &applied.left,
                    &applied.right,
                    applied.rekerned,
                ));
                button.set_visible(false);
            }
            Err(text) => error_for_keep.set_label(&text),
        }
    });

    crate::app::present_named(&dialog, &shell.window);
}

/// A labelled entry on one row of the form, and its caption, kept so the
/// Vertical mode can relabel it. The caption names the entry for a screen
/// reader, and the name follows the caption when Vertical relabels it.
fn row(form: &gtk::Grid, index: i32, label: &str, id: &str) -> (gtk::Entry, gtk::Label) {
    let entry = gtk::Entry::builder()
        .text("")
        .hexpand(true)
        .activates_default(true)
        .build();
    let caption = gtk::Label::builder()
        .label(label)
        .xalign(1.0)
        .mnemonic_widget(&entry)
        .build();
    identify(&entry, id);
    form.attach(&caption, 0, index, 1, 1);
    form.attach(&entry, 1, index, 2, 1);
    (entry, caption)
}

fn button(title: &str, id: &str) -> gtk::Button {
    let button = gtk::Button::builder().label(title).build();
    identify(&button, id);
    button
}
