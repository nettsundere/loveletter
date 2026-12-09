//! The "Compare With…" dialog: a reference font, then the distance table.
//! It is the same table that `loveletter font distance --against <ttf>`
//! prints. For each quality, the table shows the normalised delta, its
//! weighted share of the total, and the command that changes it. The total
//! comes last. Under the table, the preview's text is set in this font over
//! the reference, as in the picture that `loveletter render text --against`
//! writes.

use loveletter_ui_text::tr;
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use gtk::accessible::Property;
use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;
use loveletter_render::Scene;
use loveletter_ui_ids as ids;

use crate::app::{Shell, plain_error};
use crate::draw::{Palette, draw_scene};
use crate::identifier::{identify, identify_named};

pub fn show(shell: Rc<Shell>) {
    if !shell.has_font() {
        shell.set_status(tr!("Open or create a font to compare it."));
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
    let caption = gtk::Label::builder()
        .label(tr!("Reference"))
        .xalign(1.0)
        .build();
    let path = gtk::Entry::builder()
        .text(shell.compare_path().display().to_string())
        .placeholder_text("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf")
        .hexpand(true)
        .activates_default(true)
        .build();
    identify_named(&path, ids::COMPARE_PATH, tr!("Reference"));
    let choose = button(tr!("Choose\u{2026}"), ids::COMPARE_CHOOSE);
    let run = button(tr!("Compare"), ids::COMPARE_RUN);
    run.add_css_class("suggested-action");
    form.attach(&caption, 0, 0, 1, 1);
    form.attach(&path, 1, 0, 1, 1);
    form.attach(&choose, 2, 0, 1, 1);
    form.attach(&run, 3, 0, 1, 1);

    let table = gtk::Label::builder()
        .label("")
        .xalign(0.0)
        .wrap(true)
        .selectable(true)
        .css_classes(vec!["monospace"])
        .build();
    identify(&table, ids::COMPARE_TABLE);
    form.attach(&table, 1, 1, 3, 1);

    let error = gtk::Label::builder()
        .label("")
        .wrap(true)
        .xalign(0.0)
        .css_classes(vec!["error"])
        .build();
    identify(&error, ids::COMPARE_ERROR);
    form.attach(&error, 1, 3, 3, 1);

    let proof_scene: Rc<RefCell<Option<Scene>>> = Rc::new(RefCell::new(None));
    let proof = gtk::DrawingArea::builder()
        .content_height(150)
        .hexpand(true)
        .accessible_role(gtk::AccessibleRole::Img)
        .build();
    identify_named(
        &proof,
        ids::COMPARE_PROOF,
        tr!("This font over the reference"),
    );
    proof.update_property(&[Property::Description("-")]);
    let scene_for_draw = proof_scene.clone();
    proof.set_draw_func(move |area, cr, width, height| {
        if let Some(scene) = scene_for_draw.borrow().as_ref() {
            let palette = Palette::from_widget(area);
            draw_scene(cr, scene, f64::from(width), f64::from(height), &palette);
        }
    });
    form.attach(&proof, 1, 2, 3, 1);

    let close = button(tr!("Close"), ids::COMPARE_CLOSE);
    let buttons = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .halign(gtk::Align::End)
        .build();
    buttons.append(&close);
    form.attach(&buttons, 0, 4, 4, 1);

    let dialog = adw::Dialog::builder()
        // Always floating: a dialog presented as a bottom sheet loses its
        // accessible name, and a screen reader then announces an unnamed dialog.
        .presentation_mode(adw::DialogPresentationMode::Floating)
        .title(tr!("Compare With"))
        .content_width(720)
        .build();
    identify(&dialog, ids::COMPARE_SHEET);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&form));
    dialog.set_child(Some(&toolbar));
    dialog.set_default_widget(Some(&run));
    dialog.set_focus(Some(&path));

    let dialog_for_close = dialog.clone();
    close.connect_clicked(move |_| {
        dialog_for_close.close();
    });

    let window = shell.window.clone();
    let path_for_choose = path.clone();
    choose.connect_clicked(move |_| {
        let picker = gtk::FileDialog::builder()
            .title(tr!("Reference Font"))
            .build();
        let target = path_for_choose.clone();
        picker.open(Some(&window), gtk::gio::Cancellable::NONE, move |result| {
            if let Ok(file) = result
                && let Some(p) = file.path()
            {
                target.set_text(&p.display().to_string());
            }
        });
    });

    let shell_for_run = shell.clone();
    run.connect_clicked(move |_| {
        let reference = PathBuf::from(path.text().as_str().trim());
        if reference.as_os_str().is_empty() {
            error.set_label(tr!("Name the built font to compare against."));
            return;
        }
        let outcome = shell_for_run
            .distance_table(&reference)
            .and_then(|text| Ok((text, shell_for_run.proof_against(&reference)?)));
        let (scene, value) = match outcome {
            Ok((text, (scene, value))) => {
                error.set_label("");
                table.set_label(&text);
                (Some(scene), value)
            }
            Err(e) => {
                error.set_label(&plain_error(tr!("Could not compare"), &e));
                (None, "-".to_owned())
            }
        };
        *proof_scene.borrow_mut() = scene;
        proof.update_property(&[Property::Description(&value)]);
        proof.queue_draw();
    });

    crate::app::present_named(&dialog, &shell.window);
}

fn button(title: &str, id: &str) -> gtk::Button {
    let b = gtk::Button::with_label(title);
    identify(&b, id);
    b
}
