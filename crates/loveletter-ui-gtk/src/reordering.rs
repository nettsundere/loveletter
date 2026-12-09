//! The "Reordering" dialog: which form of a reordered cluster the current
//! glyph is. The form is the consonants of a conjunct, the position of a
//! reduced form, or the reph. This is the same descriptor that `loveletter
//! glyph set-reordering` takes, and Clear is `--none`.

use loveletter_ui_text::tr;
use std::rc::Rc;

use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;
use loveletter_font::{HalfForm, Op, Reordering};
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
    let current = shell.glyph_reordering(&name);

    let form = gtk::Grid::builder()
        .row_spacing(12)
        .column_spacing(8)
        .margin_start(20)
        .margin_end(20)
        .margin_top(20)
        .margin_bottom(20)
        .build();
    // A conjunct: the consonants it is built from, in order.
    let conjunct_caption = gtk::Label::builder()
        .label(tr!("Conjunct of"))
        .xalign(1.0)
        .build();
    let conjunct_of = gtk::Entry::builder()
        .text(
            current
                .as_ref()
                .map(|r| r.conjunct_of.join(", "))
                .unwrap_or_default(),
        )
        .placeholder_text("ka, ssa")
        .hexpand(true)
        .activates_default(true)
        .build();
    identify_named(
        &conjunct_of,
        ids::REORDERING_CONJUNCT_OF,
        tr!("Conjunct of"),
    );
    form.attach(&conjunct_caption, 0, 0, 1, 1);
    form.attach(&conjunct_of, 1, 0, 2, 1);
    // A reduced form: where it sits.
    let form_caption = gtk::Label::builder().label(tr!("Form")).xalign(1.0).build();
    let half_form = gtk::DropDown::from_strings(&ids::HALF_FORMS);
    let selected = current
        .as_ref()
        .and_then(|r| r.half_form)
        .and_then(|f| ids::HALF_FORMS.iter().position(|w| *w == f.word()))
        .unwrap_or(0);
    half_form.set_selected(selected as u32);
    identify(&half_form, ids::REORDERING_HALF_FORM);
    form.attach(&form_caption, 0, 1, 1, 1);
    form.attach(&half_form, 1, 1, 2, 1);
    // The reph.
    let reph = gtk::CheckButton::with_label(tr!("Reph: the ra and virama that head a cluster"));
    reph.set_active(current.as_ref().is_some_and(|r| r.reph));
    identify(&reph, ids::REORDERING_REPH);
    form.attach(&reph, 1, 2, 2, 1);

    let error = gtk::Label::builder()
        .label("")
        .wrap(true)
        .xalign(0.0)
        .css_classes(vec!["error"])
        .build();
    identify(&error, ids::REORDERING_ERROR);
    form.attach(&error, 1, 3, 2, 1);

    // Clear stands apart on the left, because it is `--none` and not a way
    // to apply.
    let clear = button(tr!("Clear"), ids::REORDERING_CLEAR);
    let cancel = button(tr!("Cancel"), ids::REORDERING_CANCEL);
    let apply = button(tr!("Apply"), ids::REORDERING_APPLY);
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
        // accessible name, and a screen reader then announces an unnamed dialog.
        .presentation_mode(adw::DialogPresentationMode::Floating)
        .title(tr!("Reordering"))
        .content_width(420)
        .build();
    identify(&dialog, ids::REORDERING_SHEET);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&form));
    dialog.set_child(Some(&toolbar));
    dialog.set_default_widget(Some(&apply));
    dialog.set_focus(Some(&conjunct_of));

    let dialog_for_cancel = dialog.clone();
    cancel.connect_clicked(move |_| {
        dialog_for_cancel.close();
    });

    // Apply and Clear run the same op, with and without a descriptor. The op
    // checks that the descriptor names exactly one form.
    let commit = {
        let dialog = dialog.clone();
        let shell = shell.clone();
        let error = error.clone();
        let name = name.clone();
        Rc::new(move |reordering: Option<Reordering>| {
            match shell.op_execute(
                Op::SetReordering {
                    glyph: name.clone(),
                    reordering,
                },
                tr!("Could not set the reordering"),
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
        let conjunct_of = conjunct_of
            .text()
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
        let half_form = ids::HALF_FORMS
            .get(half_form.selected() as usize)
            .and_then(|w| HalfForm::of_word(w));
        commit_for_apply(Some(Reordering {
            conjunct_of,
            half_form,
            reph: reph.is_active(),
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
