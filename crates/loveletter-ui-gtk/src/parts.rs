//! The "Parts in Glyph" dialog (Glyph > Parts in Glyph…). It lists the other
//! glyphs that the glyph is built from (marks aside) and how each is drawn:
//! its skeleton with this glyph's pen, or its outline as it is. A person can
//! add a glyph as a part at the X and Y given, with the scale and turn asked,
//! or link to a glyph whole. The chosen part can be taken out or detached.
//! Add Part, Link, Remove and Detach make the same ops as `glyph add-part`,
//! `glyph link`, `glyph remove-part` and `glyph detach --part`, one undo step
//! each. The dialog stays up so that a person can build a glyph from several
//! parts.
//!
//! Font > Link Look-alikes is here too: `font link-lookalikes`, one step.

use std::cell::RefCell;
use std::rc::Rc;

use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;
use loveletter_font::Font;
use loveletter_font::parts::{
    PartDrawn, add_part_op, detach_op, is_mark, link_op, part_drawn, remove_part_op,
};
use loveletter_ui_ids as ids;
use loveletter_ui_text::{tr, trf};

use crate::app::Shell;
use crate::identifier::{identify, identify_named};

/// One part as the list shows it: the glyph placed, where its origin is,
/// and how it is drawn.
#[derive(Debug, Clone)]
struct Part {
    base: String,
    x: f64,
    y: f64,
    drawn: PartDrawn,
}

fn parts(font: &Font, glyph: &str) -> Vec<Part> {
    font.glyph(glyph)
        .map(|g| {
            g.components
                .iter()
                .filter(|c| !is_mark(font, &c.base))
                .map(|c| Part {
                    base: c.base.clone(),
                    x: c.transform[4],
                    y: c.transform[5],
                    drawn: part_drawn(font, g, c).0,
                })
                .collect()
        })
        .unwrap_or_default()
}

struct Form {
    shell: Rc<Shell>,
    glyph: String,
    list: gtk::DropDown,
    source: gtk::Entry,
    x: gtk::Entry,
    y: gtk::Entry,
    scale: gtk::Entry,
    rotate: gtk::Entry,
    remove: gtk::Button,
    detach: gtk::Button,
    error: gtk::Label,
    /// What the list shows, in its order.
    parts: RefCell<Vec<Part>>,
}

impl Form {
    fn fill(&self) {
        let parts = self
            .shell
            .with_font(|font| parts(font, &self.glyph))
            .unwrap_or_default();
        let items: Vec<String> = if parts.is_empty() {
            vec![tr!("No parts").to_string()]
        } else {
            parts
                .iter()
                .map(|p| ids::part_item(&p.base, p.x, p.y, p.drawn))
                .collect()
        };
        let refs: Vec<&str> = items.iter().map(String::as_str).collect();
        self.list.set_model(Some(&gtk::StringList::new(&refs)));
        self.list.set_selected(0);
        for w in [
            self.list.upcast_ref::<gtk::Widget>(),
            self.remove.upcast_ref(),
            self.detach.upcast_ref(),
        ] {
            w.set_sensitive(!parts.is_empty());
        }
        *self.parts.borrow_mut() = parts;
    }

    fn chosen_part(&self) -> Option<Part> {
        self.parts
            .borrow()
            .get(self.list.selected() as usize)
            .cloned()
    }

    /// The glyph named to add as a part or to link to.
    fn chosen_source(&self) -> Option<String> {
        let name = self.source.text().trim().to_owned();
        (!name.is_empty()).then_some(name)
    }

    /// Read where the part goes, its scale and its turn from the fields. An
    /// empty field means 0, or 1 for the scale.
    fn read(&self) -> Result<((f64, f64), f64, f64), String> {
        let number = |entry: &gtk::Entry, caption: &str| {
            let text = entry.text();
            let text = text.trim();
            if text.is_empty() {
                return Ok(None);
            }
            text.replace(',', ".")
                .parse::<f64>()
                .map(Some)
                .map_err(|_| {
                    trf!(
                        "Write {} as a number.",
                        caption.trim_end_matches([':', '：'])
                    )
                })
        };
        let x = number(&self.x, tr!("X:"))?.unwrap_or(0.0);
        let y = number(&self.y, tr!("Y:"))?.unwrap_or(0.0);
        let (scale, rotate) = ids::part_scale_and_turn(
            number(&self.scale, tr!("Scale:")),
            number(&self.rotate, tr!("Rotate:")),
        )?;
        Ok(((x, y), scale, rotate))
    }

    fn change(&self, action: ids::PartAction) {
        let failed = tr!("Could not change the parts");
        let glyph = self.glyph.as_str();
        let (op, part) = match action {
            ids::PartAction::Added | ids::PartAction::Linked => {
                let Some(source) = self.chosen_source() else {
                    return self.error.set_label(tr!("Name a glyph to add or link to."));
                };
                let op = if action == ids::PartAction::Added {
                    let (at, scale, rotate) = match self.read() {
                        Ok(read) => read,
                        Err(text) => return self.error.set_label(&text),
                    };
                    self.shell
                        .with_font(|font| add_part_op(font, glyph, &source, at, scale, rotate))
                } else {
                    self.shell
                        .with_font(|font| link_op(font, glyph, &source).map(|(op, _)| op))
                };
                (op, source)
            }
            ids::PartAction::Removed | ids::PartAction::Detached => {
                let Some(part) = self.chosen_part() else {
                    return self.error.set_label(tr!("Choose a part first."));
                };
                let op = self.shell.with_font(|font| {
                    if action == ids::PartAction::Removed {
                        remove_part_op(font, glyph, &part.base)
                    } else {
                        detach_op(font, glyph, Some(&part.base))
                    }
                });
                (op, part.base)
            }
        };
        let op = match op {
            Some(Ok(op)) => op,
            Some(Err(e)) => return self.error.set_label(&crate::app::plain_error(failed, &e)),
            None => return,
        };
        match self.shell.op_execute(op, failed) {
            Ok(()) => {
                self.shell
                    .set_last_change(&ids::part_line(action, &part, glyph));
                self.error.set_label("");
                self.fill();
            }
            Err(text) => self.error.set_label(&text),
        }
    }
}

pub fn show(shell: Rc<Shell>) {
    if !shell.has_font() {
        shell.set_status(tr!("Open or create a font first."));
        return;
    }
    let Some(glyph) = shell.field_glyph_name() else {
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
    let list = gtk::DropDown::from_strings(&[]);
    list.set_hexpand(true);
    identify(&list, ids::PARTS_LIST);
    grid.attach(&caption(tr!("Parts:")), 0, 0, 1, 1);
    grid.attach(&list, 1, 0, 1, 1);
    // For a look-alike, the dialog suggests the letter that it is drawn like.
    let suggested = shell
        .with_font(|font| {
            font.glyph(&glyph)
                .ok()
                .and_then(|g| loveletter_font::look_alikes::source_glyph(font, g))
                .map(|g| g.name.clone())
        })
        .flatten()
        .unwrap_or_default();
    let source = gtk::Entry::builder().hexpand(true).text(suggested).build();
    identify_named(&source, ids::PARTS_GLYPH, tr!("Glyph:"));
    grid.attach(&caption(tr!("Glyph:")), 0, 1, 1, 1);
    grid.attach(&source, 1, 1, 1, 1);
    let entry = |id: &str, name: &str| {
        let e = gtk::Entry::builder()
            .hexpand(true)
            .placeholder_text("0")
            .build();
        identify_named(&e, id, name);
        e
    };
    let (x, y) = (
        entry(ids::PARTS_X, tr!("X:")),
        entry(ids::PARTS_Y, tr!("Y:")),
    );
    grid.attach(&caption(tr!("X:")), 0, 2, 1, 1);
    grid.attach(&x, 1, 2, 1, 1);
    grid.attach(&caption(tr!("Y:")), 0, 3, 1, 1);
    grid.attach(&y, 1, 3, 1, 1);
    let (scale, rotate) = (
        entry(ids::PARTS_SCALE, tr!("Scale:")),
        entry(ids::PARTS_ROTATE, tr!("Rotate:")),
    );
    scale.set_placeholder_text(Some("1"));
    scale.set_tooltip_text(Some(tr!(
        "Scaled or turned, a part is drawn from its skeleton with this glyph's pen, at the font's weight"
    )));
    grid.attach(&caption(tr!("Scale:")), 0, 4, 1, 1);
    grid.attach(&scale, 1, 4, 1, 1);
    grid.attach(&caption(tr!("Rotate:")), 0, 5, 1, 1);
    grid.attach(&rotate, 1, 5, 1, 1);
    let error = gtk::Label::builder()
        .label("")
        .wrap(true)
        .xalign(0.0)
        .css_classes(vec!["error"])
        .build();
    identify(&error, ids::PARTS_ERROR);
    grid.attach(&error, 1, 6, 1, 1);

    let remove = button(tr!("Remove"), ids::PARTS_REMOVE);
    let detach = button(tr!("Detach"), ids::PARTS_DETACH);
    detach.set_tooltip_text(Some(tr!(
        "Copy the chosen part in as this glyph's own strokes, to draw it its own way"
    )));
    let link = button(tr!("Link"), ids::PARTS_LINK);
    link.set_tooltip_text(Some(tr!(
        "Draw this glyph as the chosen glyph, placed whole; it follows every change to it"
    )));
    let add = button(tr!("Add Part"), ids::PARTS_ADD);
    let done = button(tr!("Done"), ids::PARTS_DONE);
    done.add_css_class("suggested-action");
    let buttons = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .halign(gtk::Align::End)
        .build();
    for b in [&remove, &detach, &link, &add, &done] {
        buttons.append(b);
    }
    grid.attach(&buttons, 0, 7, 2, 1);

    let form = Rc::new(Form {
        shell: shell.clone(),
        glyph,
        list,
        source: source.clone(),
        x,
        y,
        scale,
        rotate,
        remove: remove.clone(),
        detach: detach.clone(),
        error,
        parts: RefCell::default(),
    });
    form.fill();
    for (b, action) in [
        (&add, ids::PartAction::Added),
        (&link, ids::PartAction::Linked),
        (&remove, ids::PartAction::Removed),
        (&detach, ids::PartAction::Detached),
    ] {
        let f = form.clone();
        b.connect_clicked(move |_| f.change(action));
    }

    let dialog = adw::Dialog::builder()
        // Always floating: when libadwaita presents a dialog as a bottom
        // sheet, the dialog loses its accessible name, and a screen reader
        // announces an unnamed dialog.
        .presentation_mode(adw::DialogPresentationMode::Floating)
        .title(tr!("Parts in Glyph"))
        .content_width(560)
        .build();
    identify(&dialog, ids::PARTS_SHEET);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&grid));
    dialog.set_child(Some(&toolbar));
    dialog.set_default_widget(Some(&done));
    dialog.set_focus(Some(&source));
    let dialog_for_done = dialog.clone();
    done.connect_clicked(move |_| {
        dialog_for_done.close();
    });
    crate::app::present_named(&dialog, &shell.window);
}

/// Font > Link Look-alikes: what `font link-lookalikes` does, one undo step;
/// the status row reports how many were linked and which ones are drawn
/// their own way.
pub fn link_look_alikes(shell: &Shell) {
    let failed = tr!("Could not link the look-alikes");
    let Some(found) = shell.with_font(loveletter_font::look_alikes::link_look_alikes) else {
        shell.set_status(tr!("Open or create a font first."));
        return;
    };
    let found = match found {
        Ok(found) => found,
        Err(e) => return shell.set_status(&crate::app::plain_error(failed, &e)),
    };
    let different: Vec<String> = found.different.iter().map(|d| d.glyph.clone()).collect();
    if let Some(op) = found.op
        && let Err(text) = shell.op_execute(op, failed)
    {
        return shell.set_status(&text);
    }
    shell.set_status(&ids::look_alikes_line(found.linked.len(), &different));
}

fn button(title: &str, id: &str) -> gtk::Button {
    let button = gtk::Button::builder().label(title).build();
    identify(&button, id);
    button
}
