//! The "Marks" dialog (Font > Marks…): choose a mark or start a new one,
//! set its kind and the kind's numbers, and see the glyphs that place it.
//! Apply makes the same op that `loveletter font mark set` makes. Every
//! glyph that places the mark then changes with it, in one undo step. For
//! a mark with several shapes, the dialog shows and edits the first shape;
//! the others stay as they are.

use std::rc::Rc;

use gtk::accessible::Property;
use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;
use loveletter_font::Shape;
use loveletter_font::shapes::{MarkInfo, mark_delete_op, mark_list, mark_set_op, placed_in};
use loveletter_ui_ids as ids;
use loveletter_ui_text::{tr, trf};

use crate::app::Shell;
use crate::identifier::{identify, identify_named};

struct Form {
    mark: gtk::DropDown,
    name: gtk::Entry,
    kind: gtk::DropDown,
    captions: Vec<gtk::Label>,
    params: Vec<gtk::Entry>,
    used: gtk::Label,
    error: gtk::Label,
    /// Delete Mark, sensitive while no glyph places the chosen mark.
    delete: gtk::Button,
    marks: Vec<MarkInfo>,
}

impl Form {
    fn kind(&self) -> &'static str {
        ids::MARK_KINDS
            .get(self.kind.selected() as usize)
            .copied()
            .unwrap_or("drop")
    }

    fn show_kind(&self) {
        let captions = ids::mark_param_captions(self.kind());
        for ((caption, entry), text) in self.captions.iter().zip(&self.params).zip(captions) {
            caption.set_label(text.unwrap_or(""));
            entry.set_sensitive(text.is_some());
            // The caption beside the field changes with the kind, and so
            // does the name that a screen reader reads for the field.
            entry.update_property(&[Property::Label(
                text.unwrap_or("").trim_end_matches([':', '：']),
            )]);
            if text.is_none() {
                entry.set_text("");
            }
        }
    }

    fn fill(&self, mark: Option<&MarkInfo>) {
        self.name.set_text(mark.map_or("", |m| m.name.as_str()));
        let shape = mark.and_then(|m| m.shapes.first());
        let (kind, values) = shape.map_or(("drop", [None; 4]), Shape::params);
        let index = ids::MARK_KINDS.iter().position(|k| *k == kind).unwrap_or(0);
        self.kind.set_selected(index as u32);
        self.show_kind();
        for (entry, v) in self.params.iter().zip(values) {
            entry.set_text(&v.map(ids::tidy_number).unwrap_or_default());
        }
        let used: &[String] = mark.map_or(&[], |m| m.placed_in.as_slice());
        self.used.set_label(&ids::mark_used_in(used));
        // Only a mark that exists and that no glyph places can go.
        self.delete.set_sensitive(mark.is_some() && used.is_empty());
        self.error.set_label("");
    }

    fn chosen(&self) -> Option<&MarkInfo> {
        let i = self.mark.selected() as usize;
        (i > 0).then(|| self.marks.get(i - 1)).flatten()
    }

    fn read(&self) -> Result<(String, &'static str, [Option<f64>; 4]), String> {
        let name = self.name.text().trim().to_owned();
        if name.is_empty() {
            return Err(tr!("Name the mark.").to_string());
        }
        let captions = ids::mark_param_captions(self.kind());
        let mut values = [None; 4];
        for ((entry, caption), value) in self.params.iter().zip(captions).zip(values.iter_mut()) {
            let Some(caption) = caption else {
                continue;
            };
            let text = entry.text();
            let text = text.trim();
            if text.is_empty() {
                continue;
            }
            *value = Some(text.replace(',', ".").parse::<f64>().map_err(|_| {
                trf!(
                    "Write {} as a number.",
                    caption.trim_end_matches([':', '：'])
                )
            })?);
        }
        Ok((name, self.kind(), values))
    }
}

pub fn show(shell: Rc<Shell>) {
    let Some(marks) = shell.with_font(mark_list) else {
        shell.set_status(tr!("Open or create a font first."));
        return;
    };
    let grid = gtk::Grid::builder()
        .row_spacing(10)
        .column_spacing(8)
        .margin_start(20)
        .margin_end(20)
        .margin_top(20)
        .margin_bottom(20)
        .build();
    let caption = |text: &str| gtk::Label::builder().label(text).xalign(1.0).build();

    let mut choices = vec![tr!("New mark").to_string()];
    choices.extend(marks.iter().map(|m| m.name.clone()));
    let choice_refs: Vec<&str> = choices.iter().map(String::as_str).collect();
    let mark = gtk::DropDown::from_strings(&choice_refs);
    mark.set_hexpand(true);
    identify(&mark, ids::MARKS_MARK);
    grid.attach(&caption(tr!("Mark:")), 0, 0, 1, 1);
    grid.attach(&mark, 1, 0, 1, 1);

    let name = gtk::Entry::builder().hexpand(true).build();
    identify_named(&name, ids::MARKS_NAME, tr!("Name:"));
    grid.attach(&caption(tr!("Name:")), 0, 1, 1, 1);
    grid.attach(&name, 1, 1, 1, 1);

    let kinds: Vec<&str> = ids::MARK_KINDS
        .iter()
        .map(|k| ids::mark_kind_caption(k))
        .collect();
    let kind = gtk::DropDown::from_strings(&kinds);
    identify(&kind, ids::MARKS_KIND);
    grid.attach(&caption(tr!("Kind:")), 0, 2, 1, 1);
    grid.attach(&kind, 1, 2, 1, 1);

    let mut captions = Vec::new();
    let mut params = Vec::new();
    for (row, id) in ids::MARKS_PARAMS.iter().enumerate() {
        let label = caption("");
        let entry = gtk::Entry::builder()
            .hexpand(true)
            .activates_default(true)
            .build();
        identify(&entry, id);
        grid.attach(&label, 0, 3 + row as i32, 1, 1);
        grid.attach(&entry, 1, 3 + row as i32, 1, 1);
        captions.push(label);
        params.push(entry);
    }

    let used = gtk::Label::builder()
        .label("")
        .xalign(0.0)
        .wrap(true)
        .build();
    identify(&used, ids::MARKS_USED);
    grid.attach(&caption(tr!("Used in:")), 0, 7, 1, 1);
    grid.attach(&used, 1, 7, 1, 1);

    let error = gtk::Label::builder()
        .label("")
        .wrap(true)
        .xalign(0.0)
        .css_classes(vec!["error"])
        .build();
    identify(&error, ids::MARKS_ERROR);
    grid.attach(&error, 1, 8, 1, 1);

    let cancel = button(tr!("Cancel"), ids::MARKS_CANCEL);
    let apply = button(tr!("Apply"), ids::MARKS_APPLY);
    apply.add_css_class("suggested-action");
    // Delete stands apart, on the left, as GNOME places a destructive
    // button that is not the dialog's answer.
    let delete = button(tr!("Delete Mark"), ids::MARKS_DELETE);
    delete.add_css_class("destructive-action");
    delete.set_tooltip_text(Some(tr!("Delete this mark, which no glyph places")));
    let spacer = gtk::Box::builder().hexpand(true).build();
    let buttons = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .build();
    buttons.append(&delete);
    buttons.append(&spacer);
    buttons.append(&cancel);
    buttons.append(&apply);
    grid.attach(&buttons, 0, 9, 2, 1);

    let form = Rc::new(Form {
        mark: mark.clone(),
        name,
        kind: kind.clone(),
        captions,
        params,
        used,
        error,
        delete: delete.clone(),
        marks,
    });
    if form.marks.is_empty() {
        form.fill(None);
    } else {
        mark.set_selected(1);
        form.fill(form.chosen());
    }
    let f = form.clone();
    mark.connect_selected_notify(move |_| f.fill(f.chosen()));
    let f = form.clone();
    kind.connect_selected_notify(move |_| f.show_kind());

    let dialog = adw::Dialog::builder()
        // Always floating: when libadwaita presents a dialog as a bottom
        // sheet, the dialog loses its accessible name, and a screen reader
        // announces an unnamed dialog.
        .presentation_mode(adw::DialogPresentationMode::Floating)
        .title(tr!("Marks"))
        .content_width(460)
        .build();
    identify(&dialog, ids::MARKS_SHEET);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&grid));
    dialog.set_child(Some(&toolbar));
    dialog.set_default_widget(Some(&apply));
    dialog.set_focus(Some(&form.name));

    let dialog_for_cancel = dialog.clone();
    cancel.connect_clicked(move |_| {
        dialog_for_cancel.close();
    });

    let dialog_for_delete = dialog.clone();
    let shell_for_delete = shell.clone();
    let form_for_delete = form.clone();
    delete.connect_clicked(move |_| {
        let Some(name) = form_for_delete.chosen().map(|m| m.name.clone()) else {
            return;
        };
        let failed = tr!("Could not delete the mark");
        let outcome = match shell_for_delete.with_font(|font| mark_delete_op(font, &name)) {
            Some(Ok(op)) => shell_for_delete.op_execute(op, failed),
            Some(Err(e)) => Err(crate::app::plain_error(failed, &e)),
            None => return,
        };
        match outcome {
            Ok(()) => {
                shell_for_delete.set_last_change(&ids::mark_deleted_line(&name));
                dialog_for_delete.close();
            }
            Err(text) => form_for_delete.error.set_label(&text),
        }
    });

    let dialog_for_apply = dialog.clone();
    let shell_for_apply = shell.clone();
    apply.connect_clicked(move |_| {
        let (name, kind, values) = match form.read() {
            Ok(read) => read,
            Err(text) => {
                form.error.set_label(&text);
                return;
            }
        };
        let op = shell_for_apply.with_font(|font| {
            let existing: Vec<Shape> = mark_list(font)
                .into_iter()
                .find(|m| m.name == name)
                .map(|m| m.shapes)
                .unwrap_or_default();
            Shape::with_params(kind, values, existing.first()).and_then(|first| {
                let mut shapes = existing.clone();
                match shapes.first_mut() {
                    Some(s) => *s = first,
                    None => shapes.push(first),
                }
                mark_set_op(font, &name, shapes)
            })
        });
        let failed = tr!("Could not set the mark");
        let outcome = match op {
            Some(Ok(op)) => shell_for_apply.op_execute(op, failed),
            Some(Err(e)) => Err(crate::app::plain_error(failed, &e)),
            None => return,
        };
        match outcome {
            Ok(()) => {
                let users = shell_for_apply
                    .with_font(|font| placed_in(font, &loveletter_font::mark_glyph_name(&name)))
                    .unwrap_or_default();
                shell_for_apply.set_last_change(&ids::mark_set_line(&name, &users));
                dialog_for_apply.close();
            }
            Err(text) => form.error.set_label(&text),
        }
    });

    crate::app::present_named(&dialog, &shell.window);
}

fn button(title: &str, id: &str) -> gtk::Button {
    let button = gtk::Button::builder().label(title).build();
    identify(&button, id);
    button
}
