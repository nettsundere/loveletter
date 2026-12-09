//! The "Marks in Glyph" dialog (Glyph > Marks in Glyph…) shows three things:
//! the glyph's placed marks as items to choose, where the chosen one sits
//! (X, Y, scale, turn), and a mark to place anew. Place, Move and Remove make
//! the same ops that `glyph place-mark`, a moved placement and `glyph
//! remove-mark` make, one undo step each. The dialog stays open so that a
//! person can place several marks.

use std::cell::RefCell;
use std::rc::Rc;

use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;
use loveletter_font::shapes::{
    Placement, mark_list, move_placement_op, place_mark_op, placements, remove_placements_op,
};
use loveletter_ui_ids as ids;
use loveletter_ui_text::{tr, trf};

use crate::app::Shell;
use crate::identifier::{identify, identify_named};

struct Form {
    shell: Rc<Shell>,
    glyph: String,
    list: gtk::DropDown,
    mark: gtk::DropDown,
    x: gtk::Entry,
    y: gtk::Entry,
    scale: gtk::Entry,
    rotate: gtk::Entry,
    move_button: gtk::Button,
    remove: gtk::Button,
    place: gtk::Button,
    error: gtk::Label,
    /// What the list shows, in its order.
    placed: RefCell<Vec<Placement>>,
    /// The marks the Mark list offers, in its order.
    marks: RefCell<Vec<String>>,
}

impl Form {
    /// Show the glyph's placed marks and the font's marks. When `select` is
    /// given, choose the placement at that component.
    fn fill(&self, select: Option<usize>) {
        let (placed, marks) = self
            .shell
            .with_font(|font| {
                (
                    placements(font, &self.glyph).unwrap_or_default(),
                    mark_list(font)
                        .into_iter()
                        .map(|m| m.name)
                        .collect::<Vec<_>>(),
                )
            })
            .unwrap_or_default();
        let items: Vec<String> = if placed.is_empty() {
            vec![tr!("No marks placed").to_string()]
        } else {
            placed
                .iter()
                .map(|p| ids::placement_item(&p.mark, p.x, p.y, p.scale, p.rotate_deg))
                .collect()
        };
        let refs: Vec<&str> = items.iter().map(String::as_str).collect();
        self.list.set_model(Some(&gtk::StringList::new(&refs)));
        let chosen = select
            .and_then(|i| placed.iter().position(|p| p.index == i))
            .unwrap_or(0);
        self.list.set_selected(chosen as u32);
        for w in [
            self.list.upcast_ref::<gtk::Widget>(),
            self.move_button.upcast_ref(),
            self.remove.upcast_ref(),
        ] {
            w.set_sensitive(!placed.is_empty());
        }
        let previous = self
            .marks
            .borrow()
            .get(self.mark.selected() as usize)
            .cloned();
        let refs: Vec<&str> = marks.iter().map(String::as_str).collect();
        self.mark.set_model(Some(&gtk::StringList::new(&refs)));
        if let Some(i) = previous.and_then(|p| marks.iter().position(|m| *m == p)) {
            self.mark.set_selected(i as u32);
        }
        self.mark.set_sensitive(!marks.is_empty());
        self.place.set_sensitive(!marks.is_empty());
        if let Some(p) = placed.get(chosen) {
            self.show(p);
        }
        self.error.set_label(if marks.is_empty() {
            tr!("Define a mark first with Font \u{203a} Marks\u{2026}")
        } else {
            ""
        });
        *self.placed.borrow_mut() = placed;
        *self.marks.borrow_mut() = marks;
    }

    fn show(&self, p: &Placement) {
        self.x.set_text(&ids::tidy_number(p.x));
        self.y.set_text(&ids::tidy_number(p.y));
        self.scale.set_text(&ids::tidy_number(p.scale));
        self.rotate.set_text(&ids::tidy_number(p.rotate_deg));
    }

    fn chosen(&self) -> Option<Placement> {
        self.placed
            .borrow()
            .get(self.list.selected() as usize)
            .cloned()
    }

    fn read(&self) -> Result<((f64, f64), f64, f64), String> {
        let number = |entry: &gtk::Entry, caption: &str, empty: Option<f64>| {
            let text = entry.text();
            let text = text.trim();
            if text.is_empty()
                && let Some(v) = empty
            {
                return Ok(v);
            }
            text.replace(',', ".").parse::<f64>().map_err(|_| {
                trf!(
                    "Write {} as a number.",
                    caption.trim_end_matches([':', '：'])
                )
            })
        };
        let x = number(&self.x, tr!("X:"), None)?;
        let y = number(&self.y, tr!("Y:"), None)?;
        let scale = number(&self.scale, tr!("Scale:"), Some(1.0))?;
        let rotate = number(&self.rotate, tr!("Rotate:"), Some(0.0))?;
        Ok(((x, y), scale, rotate))
    }

    fn change(&self, action: ids::PlacementAction) {
        let failed = tr!("Could not place the mark");
        let (op, mark, select) = match action {
            ids::PlacementAction::Placed => {
                let Some(mark) = self
                    .marks
                    .borrow()
                    .get(self.mark.selected() as usize)
                    .cloned()
                else {
                    self.error
                        .set_label(tr!("Define a mark first with Font \u{203a} Marks\u{2026}"));
                    return;
                };
                let (at, scale, rotate) = match self.read() {
                    Ok(f) => f,
                    Err(text) => return self.error.set_label(&text),
                };
                let op = self.shell.with_font(|font| {
                    let next = font.glyph(&self.glyph).map_or(0, |g| g.components.len());
                    place_mark_op(font, &self.glyph, &mark, at, scale, rotate).map(|op| (op, next))
                });
                match op {
                    Some(Ok((op, next))) => (op, mark, Some(next)),
                    Some(Err(e)) => {
                        return self.error.set_label(&crate::app::plain_error(failed, &e));
                    }
                    None => return,
                }
            }
            ids::PlacementAction::Moved | ids::PlacementAction::Removed => {
                let Some(p) = self.chosen() else {
                    return self.error.set_label(tr!("Choose a placed mark first."));
                };
                let op = if action == ids::PlacementAction::Moved {
                    let (at, scale, rotate) = match self.read() {
                        Ok(f) => f,
                        Err(text) => return self.error.set_label(&text),
                    };
                    self.shell.with_font(|font| {
                        move_placement_op(font, &self.glyph, p.index, at, scale, rotate)
                    })
                } else {
                    self.shell
                        .with_font(|font| remove_placements_op(font, &self.glyph, &[p.index]))
                };
                let select = (action == ids::PlacementAction::Moved).then_some(p.index);
                match op {
                    Some(Ok(op)) => (op, p.mark, select),
                    Some(Err(e)) => {
                        return self.error.set_label(&crate::app::plain_error(failed, &e));
                    }
                    None => return,
                }
            }
        };
        match self.shell.op_execute(op, failed) {
            Ok(()) => {
                self.shell
                    .set_last_change(&ids::placement_line(action, &mark, &self.glyph));
                self.fill(select);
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
    identify(&list, ids::PLACEMENTS_LIST);
    grid.attach(&caption(tr!("Placed:")), 0, 0, 1, 1);
    grid.attach(&list, 1, 0, 1, 1);
    let entry = |id: &str, name: &str| {
        let e = gtk::Entry::builder().hexpand(true).build();
        identify_named(&e, id, name);
        e
    };
    let (x, y, scale, rotate) = (
        entry(ids::PLACEMENTS_X, tr!("X:")),
        entry(ids::PLACEMENTS_Y, tr!("Y:")),
        entry(ids::PLACEMENTS_SCALE, tr!("Scale:")),
        entry(ids::PLACEMENTS_ROTATE, tr!("Rotate:")),
    );
    for (row, (text, e)) in [
        (tr!("X:"), &x),
        (tr!("Y:"), &y),
        (tr!("Scale:"), &scale),
        (tr!("Rotate:"), &rotate),
    ]
    .into_iter()
    .enumerate()
    {
        grid.attach(&caption(text), 0, 1 + row as i32, 1, 1);
        grid.attach(e, 1, 1 + row as i32, 1, 1);
    }
    let mark = gtk::DropDown::from_strings(&[]);
    identify(&mark, ids::PLACEMENTS_MARK);
    grid.attach(&caption(tr!("Mark:")), 0, 5, 1, 1);
    grid.attach(&mark, 1, 5, 1, 1);
    let error = gtk::Label::builder()
        .label("")
        .wrap(true)
        .xalign(0.0)
        .css_classes(vec!["error"])
        .build();
    identify(&error, ids::PLACEMENTS_ERROR);
    grid.attach(&error, 1, 6, 1, 1);

    let remove = button(tr!("Remove"), ids::PLACEMENTS_REMOVE);
    let move_button = button(tr!("Move"), ids::PLACEMENTS_MOVE);
    let place = button(tr!("Place"), ids::PLACEMENTS_PLACE);
    let done = button(tr!("Done"), ids::PLACEMENTS_DONE);
    done.add_css_class("suggested-action");
    let buttons = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .halign(gtk::Align::End)
        .build();
    for b in [&remove, &move_button, &place, &done] {
        buttons.append(b);
    }
    grid.attach(&buttons, 0, 7, 2, 1);

    let form = Rc::new(Form {
        shell: shell.clone(),
        glyph,
        list: list.clone(),
        mark,
        x,
        y,
        scale,
        rotate,
        move_button: move_button.clone(),
        remove: remove.clone(),
        place: place.clone(),
        error,
        placed: RefCell::default(),
        marks: RefCell::default(),
    });
    form.fill(None);
    let f = form.clone();
    list.connect_selected_notify(move |_| {
        if let Some(p) = f.chosen() {
            f.show(&p);
        }
    });
    for (b, action) in [
        (&place, ids::PlacementAction::Placed),
        (&move_button, ids::PlacementAction::Moved),
        (&remove, ids::PlacementAction::Removed),
    ] {
        let f = form.clone();
        b.connect_clicked(move |_| f.change(action));
    }

    let dialog = adw::Dialog::builder()
        // The dialog always floats. Presented as a bottom sheet, a dialog loses
        // its accessible name, and a screen reader announces it without a name.
        .presentation_mode(adw::DialogPresentationMode::Floating)
        .title(tr!("Marks in Glyph"))
        .content_width(480)
        .build();
    identify(&dialog, ids::PLACEMENTS_SHEET);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&grid));
    dialog.set_child(Some(&toolbar));
    dialog.set_default_widget(Some(&done));
    dialog.set_focus(Some(&form.x));
    let dialog_for_done = dialog.clone();
    done.connect_clicked(move |_| {
        dialog_for_done.close();
    });
    crate::app::present_named(&dialog, &shell.window);
}

fn button(title: &str, id: &str) -> gtk::Button {
    let button = gtk::Button::builder().label(title).build();
    identify(&button, id);
    button
}
