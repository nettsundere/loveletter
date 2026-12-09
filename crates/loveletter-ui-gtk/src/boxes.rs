//! The "Import Letters from a Picture" window for the GTK shell. It offers the
//! same operations as the macOS shell, because the command line implements
//! them for both.
//!
//! The window holds a picture with the boxes drawn over it, and the same boxes
//! as rows that a screen reader can walk. It shows the letter of the selected
//! box. Its commands propose boxes, import them, save them, or take one box
//! for a glyph. Every command belongs to the command line. The shell runs it on
//! a background thread against the font that it has open, and shows the reply
//! in the status line.
//!
//! The window adds only the manual work between two commands:
//! - naming a box (press it, type a letter);
//! - joining two boxes that are one letter (a detached stem);
//! - removing a box that is a speck.

use loveletter_ui_text::{tr, trf};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use loveletter_font::{BackgroundTask, Polled};
use loveletter_ui_ids as ids;
use loveletter_ui_ids::boxes::{
    LetterBox, box_at, command_result, corner_at, propose_boxes, read_boxes_file, write_boxes_file,
};

use gtk::accessible::Property;
use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;

use crate::app::Shell;
use crate::identifier::{identify, identify_named};

/// A press that moves less than this is a press, not a drag.
const DRAG_THRESHOLD: f64 = 3.0;
/// How near a box's bottom right corner a press must land, in pixels on
/// screen, to take hold of the corner and reshape the box, rather than take
/// hold of the box and move it.
const CORNER: f64 = 6.0;

/// A drag on the picture that is under way. It records where the drag began,
/// which box it took and whether by the corner, and where the pointer is now.
#[derive(Debug, Clone, Copy)]
struct Drag {
    from: (f64, f64),
    on: Option<usize>,
    corner: bool,
    to: (f64, f64),
}

impl Drag {
    /// What the drag does to the box that it took: moves the box by the drag,
    /// or reshapes it to the pointer when the drag took it by its corner.
    fn applied(&self, boxed: &LetterBox) -> LetterBox {
        if self.corner {
            boxed.reshaped(self.to)
        } else {
            boxed.moved(self.to.0 - self.from.0, self.to.1 - self.from.1)
        }
    }
}

/// The window and everything in it.
#[derive(Debug)]
pub struct BoxesWindow {
    pub window: adw::Window,
    picture: gtk::Entry,
    /// The sheet's letters in reading order, which Propose uses to name the
    /// ink's shapes.
    letters: gtk::Entry,
    letter: gtk::Entry,
    /// The selected box's place as x,y,w,h. It shows the place, and a person
    /// types into it to move the box.
    place: gtk::Entry,
    status: gtk::Label,
    /// The row of the status line. The spinner and Cancel of a running command
    /// are added to it and removed from it (`show_working`, `show_done`). A
    /// test waits for them to appear or disappear.
    status_row: gtk::Box,
    progress: gtk::Spinner,
    cancel: gtk::Button,
    /// The buttons that start a command, grey while one runs.
    propose: gtk::Button,
    import: gtk::Button,
    use_box: gtk::Button,
    /// Show Ink: the canvas shows the picture's ink as the tracer reads it.
    show_ink: gtk::CheckButton,
    /// Whether the canvas shows the ink now.
    ink: Cell<bool>,
    /// The command that is running off the main thread, if any. It handles
    /// Cancel itself, because only it knows whether its command can still stop.
    job: RefCell<Option<BackgroundTask<Result<String, String>>>>,
    canvas: gtk::Picture,
    /// The boxes and their letters, drawn over the picture.
    drawing: gtk::DrawingArea,
    rows: gtk::ListBox,
    boxes: RefCell<Vec<LetterBox>>,
    /// The selected boxes, in the order that they were pressed. Merge keeps
    /// the letter of the first one. The letter field and a typed key name the
    /// last one.
    selected: RefCell<Vec<usize>>,
    /// The box pressed before the current one, so Merge can join the two
    /// without a modifier key: press one, press the other, Merge.
    previous: Cell<Option<usize>>,
    /// True while the window sets the list's own selection, so that the
    /// handler of the list's signal does not treat that change as a press.
    syncing: Cell<bool>,
    /// The glyph that this window is looking for a box for, when the editor
    /// opened it.
    for_glyph: RefCell<Option<String>>,
    /// The drag that is under way on the picture, so that the box follows the
    /// pointer.
    drag: Cell<Option<Drag>>,
}

impl BoxesWindow {
    /// Say something in the status line.
    pub fn say(&self, text: &str) {
        self.status.set_label(text);
    }

    /// A command started. The status line shows what the command is doing,
    /// and the spinner and Cancel appear beside it. The buttons that start a
    /// command are greyed out until the command answers.
    fn show_working(&self, line: &str) {
        self.say(line);
        self.progress
            .update_property(&[Property::Description(line)]);
        self.show_ink.set_sensitive(false);
        for button in [&self.propose, &self.import, &self.use_box] {
            button.set_sensitive(false);
        }
        self.cancel.set_sensitive(true);
        if self.progress.parent().is_none() {
            self.status_row.append(&self.progress);
            self.status_row.append(&self.cancel);
            self.progress.set_spinning(true);
        }
    }

    /// Cancel was pressed. The window asks the command to stop, and greys out
    /// Cancel until the command answers. The answer tells whether it could stop.
    fn cancel_job(&self) {
        if let Some(task) = self.job.borrow().as_ref() {
            task.cancel();
            self.say(tr!("Stopping\u{2026}"));
            self.cancel.set_sensitive(false);
        }
    }

    /// The command answered. The spinner and Cancel disappear, the buttons
    /// become available again, and the status line reports how the command
    /// ended.
    fn show_done(&self, message: &str) {
        if self.progress.parent().is_some() {
            self.progress.set_spinning(false);
            self.status_row.remove(&self.progress);
            self.status_row.remove(&self.cancel);
        }
        self.show_ink.set_sensitive(true);
        for button in [&self.propose, &self.import, &self.use_box] {
            button.set_sensitive(true);
        }
        self.say(message);
    }

    /// The picture typed into the field, if any: the picture that Open should
    /// take.
    pub fn typed_picture(&self) -> Option<PathBuf> {
        let typed = self.picture.text().to_string();
        let typed = typed.trim();
        (!typed.is_empty()).then(|| PathBuf::from(typed))
    }

    /// The sheet's letters as typed, without the spaces a person puts
    /// between them.
    pub fn typed_letters(&self) -> String {
        self.letters
            .text()
            .to_string()
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect()
    }

    /// The boxes file that holds the work on this picture.
    pub fn boxes_file(&self) -> Option<PathBuf> {
        self.picture_path()
            .map(|path| Path::new(&path).with_extension("boxes.json"))
    }

    pub fn picture_path(&self) -> Option<String> {
        let text = self.picture.text().to_string();
        (!text.trim().is_empty()).then(|| text.trim().to_owned())
    }

    pub fn boxes(&self) -> Vec<LetterBox> {
        self.boxes.borrow().clone()
    }

    /// The box pressed last, if any: the box that a typed letter goes to.
    pub fn selected(&self) -> Option<usize> {
        self.selected.borrow().last().copied()
    }

    /// Every selected box, in the order they were pressed.
    pub fn selection(&self) -> Vec<usize> {
        self.selected.borrow().clone()
    }

    /// The box pressed before the current one, when one box is selected.
    fn previous(&self) -> Option<usize> {
        let selected = self.selected.borrow();
        (selected.len() == 1)
            .then(|| self.previous.get())
            .flatten()
            .filter(|p| !selected.contains(p))
    }

    pub fn target_glyph(&self) -> Option<String> {
        self.for_glyph.borrow().clone()
    }

    /// Point the window at one glyph, or at nothing again.
    pub fn set_for_glyph(&self, name: Option<&str>) {
        *self.for_glyph.borrow_mut() = name.map(|n| n.to_owned());
        match name {
            Some(name) => self.say(&trf!(
                "Box the letter for `{}` on the picture, then Use Box for Glyph.",
                name
            )),
            None => self.say(tr!(
                "Open a picture, drag a box round a letter, and say what it is."
            )),
        }
    }

    /// Open a picture, and the boxes file beside it when it has one.
    pub fn open_picture(&self, path: &Path) -> Result<(), String> {
        self.picture.set_text(&path.display().to_string());
        self.canvas.set_filename(Some(path));
        // The canvas describes what it holds, as the preview does, so that a
        // screen reader and a test can both read the picture and the number of
        // boxes on it.
        let beside = path.with_extension("boxes.json");
        let (boxes, note) = if beside.is_file() {
            let (picture, boxes) = read_boxes_file(&beside)?;
            self.canvas.set_filename(Some(&picture));
            let count = boxes.len();
            (
                boxes,
                trf!("{} boxes loaded from {}", count, beside.display()),
            )
        } else {
            (
                Vec::new(),
                tr!("No boxes yet: drag round a letter, or press Propose Boxes.").to_string(),
            )
        };
        self.set_boxes(boxes);
        self.say(&note);
        // Show Ink stays on for a picture whose ink was written already.
        self.follow_ink();
        Ok(())
    }

    /// Show what Show Ink asks for: the ink that `boxes ink` wrote for the
    /// open picture, or the picture itself. With no ink written for this
    /// picture yet, the switch goes off and the picture stays.
    pub fn follow_ink(&self) {
        let picture = self.typed_picture();
        let ink = picture.as_deref().map(loveletter_ui_ids::boxes::ink_file);
        let wanted = self.show_ink.is_active() && ink.as_ref().is_some_and(|i| i.is_file());
        if !wanted && self.show_ink.is_active() {
            // Turning the switch off from here must not start its handler's
            // work: `syncing` says the change is the window's own.
            self.syncing.set(true);
            self.show_ink.set_active(false);
            self.syncing.set(false);
        }
        let shown = if wanted { ink } else { picture };
        self.canvas.set_filename(shown.as_deref());
        self.ink.set(wanted);
        self.report(self.boxes.borrow().len());
    }

    /// One row's text and accessible value, from its box.
    fn label_row(row: &gtk::ListBoxRow, boxed: &LetterBox) {
        if let Some(label) = row.child().and_downcast::<gtk::Label>() {
            label.set_label(&format!(
                "{} at {},{} {}x{}",
                if boxed.letter.is_empty() {
                    "?"
                } else {
                    &boxed.letter
                },
                boxed.x,
                boxed.y,
                boxed.w,
                boxed.h
            ));
        }
        // A row reads as its name, so the name carries the box's value.
        row.update_property(&[Property::Label(&ids::box_value(
            &boxed.letter,
            boxed.x,
            boxed.y,
            boxed.w,
            boxed.h,
        ))]);
    }

    /// Put `boxes` on the picture and in the list.
    pub fn set_boxes(&self, boxes: Vec<LetterBox>) {
        self.syncing.set(true);
        while let Some(child) = self.rows.first_child() {
            self.rows.remove(&child);
        }
        for (index, boxed) in boxes.iter().enumerate() {
            let row = gtk::ListBoxRow::new();
            let label = gtk::Label::builder().xalign(0.0).build();
            row.set_child(Some(&label));
            identify(&row, &ids::box_id(index));
            Self::label_row(&row, boxed);
            self.rows.append(&row);
        }
        self.syncing.set(false);
        let count = boxes.len();
        *self.boxes.borrow_mut() = boxes;
        self.selected.borrow_mut().clear();
        self.previous.set(None);
        self.letter.set_text("");
        self.place.set_text("");
        self.report(count);
        self.drawing.queue_draw();
    }

    /// Describe what the canvas holds: which picture, and how many boxes.
    fn report(&self, count: usize) {
        let picture = self.picture_path().unwrap_or_else(|| "-".to_owned());
        self.canvas
            .update_property(&[Property::Description(&ids::canvas_value_with_ink(
                &picture,
                count,
                self.ink.get(),
            ))]);
    }

    /// A press on a row changed the list's selection (the path that a screen
    /// reader takes). Keep the order of presses, and the box pressed before.
    fn note_selection(&self, rows: Vec<usize>) {
        if self.syncing.get() {
            return;
        }
        {
            let mut selected = self.selected.borrow_mut();
            let last = selected.last().copied();
            selected.retain(|i| rows.contains(i));
            for index in rows {
                if !selected.contains(&index) {
                    selected.push(index);
                }
            }
            match selected.as_slice() {
                [only] if last != Some(*only) => self.previous.set(last),
                [] => self.previous.set(None),
                _ => {}
            }
        }
        self.selection_changed(None);
    }

    /// Select one box (or none), remembering the one pressed before it.
    pub fn select(&self, index: Option<usize>) {
        let last = self.selected();
        match index {
            Some(index) => {
                if last != Some(index) {
                    self.previous.set(last);
                }
                *self.selected.borrow_mut() = vec![index];
            }
            None => {
                self.previous.set(None);
                self.selected.borrow_mut().clear();
            }
        }
        self.sync_rows();
        self.selection_changed(None);
    }

    /// Shift-press: add a box to the selection, or take it out again.
    fn extend_selection(&self, index: usize) {
        {
            let mut selected = self.selected.borrow_mut();
            if let Some(at) = selected.iter().position(|&i| i == index) {
                selected.remove(at);
            } else {
                selected.push(index);
            }
        }
        self.sync_rows();
        self.selection_changed(None);
    }

    /// Make the list show the window's own selection.
    fn sync_rows(&self) {
        self.syncing.set(true);
        self.rows.unselect_all();
        for index in self.selected.borrow().iter() {
            if let Some(row) = self.rows.row_at_index(*index as i32) {
                self.rows.select_row(Some(&row));
            }
        }
        self.syncing.set(false);
    }

    /// The selection or the boxes changed. Update the letter field, redraw,
    /// and report in the status line what happened, or what is selected.
    fn selection_changed(&self, note: Option<String>) {
        let text = self
            .selected()
            .and_then(|i| self.boxes.borrow().get(i).map(|b| b.letter.clone()))
            .unwrap_or_default();
        if self.letter.text().as_str() != text {
            self.letter.set_text(&text);
        }
        let place = self
            .selected()
            .and_then(|i| self.boxes.borrow().get(i).map(LetterBox::place))
            .unwrap_or_default();
        if self.place.text().as_str() != place {
            self.place.set_text(&place);
        }
        self.drawing.queue_draw();
        if let Some(note) = note {
            self.say(&note);
            return;
        }
        let count = self.boxes.borrow().len();
        let selection = self.selection();
        match (selection.as_slice(), self.previous()) {
            ([], _) => {}
            ([only], Some(previous)) => self.say(&trf!(
                "Box {} of {} selected: type its letter. Merge joins it with box {}.",
                only + 1,
                count,
                previous + 1
            )),
            ([only], None) => self.say(&trf!(
                "Box {} of {} selected: type its letter.",
                only + 1,
                count
            )),
            (many, _) => self.say(&trf!(
                "{} boxes selected. Merge joins them; box {} keeps its letter.",
                many.len(),
                many[0] + 1
            )),
        }
    }

    /// Name one box's letter, in the box and in its row.
    fn set_letter(&self, index: usize, letter: &str) {
        let mut boxes = self.boxes.borrow_mut();
        let Some(boxed) = boxes.get_mut(index) else {
            return;
        };
        if boxed.letter == letter {
            return;
        }
        boxed.letter = letter.to_owned();
        if let Some(row) = self.rows.row_at_index(index as i32) {
            Self::label_row(&row, boxed);
        }
        drop(boxes);
        self.drawing.queue_draw();
    }

    /// Put the letter typed for the selected box into that box.
    pub fn take_letter(&self) {
        let typed = self.letter.text().to_string();
        if let Some(index) = self.selected() {
            self.set_letter(index, &typed);
        }
    }

    /// Put the place typed for the selected box into that box, which moves or
    /// reshapes the box exactly. A place that is only half typed changes nothing.
    pub fn take_place(&self) {
        let Some(index) = self.selected() else {
            return;
        };
        let Some((x, y, w, h)) = ids::parse_box_place(self.place.text().as_str()) else {
            return;
        };
        let placed = {
            let boxes = self.boxes.borrow();
            let Some(boxed) = boxes.get(index) else {
                return;
            };
            if (boxed.x, boxed.y, boxed.w, boxed.h) == (x, y, w, h) {
                return;
            }
            LetterBox {
                x,
                y,
                w,
                h,
                baseline: boxed.baseline.map(|b| b + (y - boxed.y)),
                ..boxed.clone()
            }
        };
        self.put_box(index, placed);
    }

    /// Put one box at the place `placed`, in the picture and in its row, and
    /// report where it went.
    fn put_box(&self, index: usize, placed: LetterBox) {
        let line = ids::placed_line(index + 1, placed.x, placed.y, placed.w, placed.h);
        {
            let mut boxes = self.boxes.borrow_mut();
            let Some(boxed) = boxes.get_mut(index) else {
                return;
            };
            *boxed = placed;
            if let Some(row) = self.rows.row_at_index(index as i32) {
                Self::label_row(&row, boxed);
            }
        }
        self.drawing.queue_draw();
        self.say(&line);
    }

    /// Move the selected box by a nudge of the keyboard.
    fn nudge(&self, dx: f64, dy: f64) {
        let Some(index) = self.selected() else {
            self.say(tr!("Press a box first, then move it."));
            return;
        };
        let placed = self.boxes.borrow().get(index).map(|b| b.moved(dx, dy));
        if let Some(placed) = placed {
            self.put_box(index, placed);
            let place = self
                .boxes
                .borrow()
                .get(index)
                .map(LetterBox::place)
                .unwrap_or_default();
            self.place.set_text(&place);
        }
    }

    /// A key on the canvas: one character names the selected box.
    fn type_letter(&self, ch: char) {
        let Some(index) = self.selected() else {
            self.say(tr!("Press a box first, then type its letter."));
            return;
        };
        self.set_letter(index, &ch.to_string());
        self.selection_changed(Some(trf!("Box {} is `{}`.", index + 1, ch)));
    }

    /// Join `first` and `second` into one box at `first`'s place in the
    /// reading order, keeping `first`'s letter. The returned text goes to the
    /// status line.
    fn merge(&self, first: usize, second: usize) -> String {
        let (kept, letter, boxes) = {
            let boxes = self.boxes.borrow();
            let (Some(a), Some(b)) = (boxes.get(first), boxes.get(second)) else {
                return tr!("That box is gone.").to_string();
            };
            let union = a.union(b);
            let letter = union.letter.clone();
            let kept = first.min(second);
            let mut all = boxes.clone();
            all[kept] = union;
            all.remove(first.max(second));
            (kept, letter, all)
        };
        let count = boxes.len();
        self.set_boxes(boxes);
        *self.selected.borrow_mut() = vec![kept];
        self.sync_rows();
        ids::merged_line(&letter, count)
    }

    /// Merge the selected boxes: the two or more pressed with shift held, or
    /// the selected box and the one pressed before it.
    pub fn merge_selected(&self) -> Result<String, String> {
        let selected = self.selection();
        let pair = match selected.as_slice() {
            [first, second, ..] => (*first, *second),
            [only] => match self.previous() {
                Some(previous) => (previous, *only),
                None => {
                    return Err(tr!(
                        "Press the other box too, then Merge: the first pressed keeps its letter."
                    )
                    .to_string());
                }
            },
            [] => return Err(tr!("Press two boxes first, then Merge.").to_string()),
        };
        let mut message = self.merge(pair.0, pair.1);
        // More than two selected: merge the rest in, one at a time. Every
        // removal shifts the indices above it, so the loop accounts for that.
        let mut rest: Vec<usize> = selected.iter().skip(2).copied().collect();
        rest.sort_unstable_by(|a, b| b.cmp(a));
        for index in rest {
            let kept = self.selected().unwrap_or(0);
            if index != kept {
                message = self.merge(kept, index);
            }
        }
        self.selection_changed(Some(message.clone()));
        Ok(message)
    }

    /// Remove the selected boxes.
    pub fn delete_selected(&self) -> Result<String, String> {
        let mut selected = self.selection();
        if selected.is_empty() {
            return Err(tr!("Press the box to remove first.").to_string());
        }
        selected.sort_unstable_by(|a, b| b.cmp(a));
        selected.dedup();
        let removed = selected.len();
        let mut boxes = self.boxes();
        for index in selected {
            if index < boxes.len() {
                boxes.remove(index);
            }
        }
        let count = boxes.len();
        self.set_boxes(boxes);
        let message = ids::deleted_line(removed, count);
        self.selection_changed(Some(message.clone()));
        Ok(message)
    }

    /// A drag on the page makes a box there.
    fn add_box(&self, x: f64, y: f64, w: f64, h: f64) {
        let mut boxes = self.boxes();
        boxes.push(LetterBox {
            letter: String::new(),
            x,
            y,
            w,
            h,
            baseline: None,
        });
        let index = boxes.len() - 1;
        self.set_boxes(boxes);
        self.select(Some(index));
    }

    /// Where the picture lies in the drawing: its scale and top-left corner,
    /// as `ContentFit::Contain` places it. None without a picture.
    fn fit(&self, width: f64, height: f64) -> Option<(f64, f64, f64)> {
        let paintable = self.canvas.paintable()?;
        let (iw, ih) = (
            f64::from(paintable.intrinsic_width()),
            f64::from(paintable.intrinsic_height()),
        );
        if iw <= 0.0 || ih <= 0.0 {
            return None;
        }
        let scale = (width / iw).min(height / ih);
        Some((
            scale,
            (width - iw * scale) / 2.0,
            (height - ih * scale) / 2.0,
        ))
    }

    /// A point in the drawing, in the picture's own pixels.
    fn to_picture(&self, point: (f64, f64), width: f64, height: f64) -> Option<(f64, f64)> {
        let (scale, ox, oy) = self.fit(width, height)?;
        Some(((point.0 - ox) / scale, (point.1 - oy) / scale))
    }

    /// A drag began on the picture. Take the box under it, by its corner when
    /// the press is within `reach` of that corner (in picture pixels).
    fn drag_began(&self, from: (f64, f64), reach: f64) {
        let boxes = self.boxes.borrow();
        let corner = corner_at(&boxes, from, reach);
        let on = corner.or_else(|| box_at(&boxes, from));
        self.drag.set(Some(Drag {
            from,
            on,
            corner: corner.is_some(),
            to: from,
        }));
    }

    /// The pointer moved during a drag: the box that the drag took follows it.
    fn drag_moved(&self, to: (f64, f64)) {
        if let Some(drag) = self.drag.get()
            && drag.on.is_some()
        {
            self.drag.set(Some(Drag { to, ..drag }));
            self.drawing.queue_draw();
        }
    }

    /// A press or a drag ended on the picture: select, join, move, reshape,
    /// or draw a box.
    fn pressed(&self, from: (f64, f64), to: (f64, f64), shift: bool) {
        let moved =
            (from.0 - to.0).abs() >= DRAG_THRESHOLD || (from.1 - to.1).abs() >= DRAG_THRESHOLD;
        let drag = self.drag.take().map(|d| Drag { to, ..d });
        let corner = drag.is_some_and(|d| d.corner);
        let on = drag
            .and_then(|d| d.on)
            .or_else(|| box_at(&self.boxes.borrow(), from));
        match on {
            // A press on a box selects it. A drag from one box onto another
            // joins them, and the box dropped on keeps its letter. A drag
            // anywhere else moves the box there. A drag of its corner
            // reshapes it.
            Some(index) => {
                let dropped_on = box_at(&self.boxes.borrow(), to);
                match dropped_on {
                    Some(target) if moved && !corner && target != index => {
                        let message = self.merge(target, index);
                        self.selection_changed(Some(message));
                    }
                    _ if moved => {
                        let drag = drag.unwrap_or(Drag {
                            from,
                            on,
                            corner: false,
                            to,
                        });
                        let placed = self.boxes.borrow().get(index).map(|b| drag.applied(b));
                        if let Some(placed) = placed {
                            *self.selected.borrow_mut() = vec![index];
                            self.sync_rows();
                            self.put_box(index, placed.clone());
                            self.place.set_text(&placed.place());
                            let letter = placed.letter.clone();
                            if self.letter.text().as_str() != letter {
                                self.letter.set_text(&letter);
                            }
                        }
                    }
                    _ if shift => self.extend_selection(index),
                    _ => self.select(Some(index)),
                }
            }
            None if moved => {
                self.add_box(
                    from.0.min(to.0),
                    from.1.min(to.1),
                    (from.0 - to.0).abs(),
                    (from.1 - to.1).abs(),
                );
            }
            None => self.select(None),
        }
    }

    /// The boxes over the picture, each with its letter in the corner, the
    /// selected ones in the accent colour.
    fn draw(&self, cr: &gtk::cairo::Context, width: f64, height: f64) {
        let Some((scale, ox, oy)) = self.fit(width, height) else {
            return;
        };
        let selected = self.selected.borrow();
        cr.select_font_face(
            "Sans",
            gtk::cairo::FontSlant::Normal,
            gtk::cairo::FontWeight::Bold,
        );
        cr.set_font_size(12.0);
        for (index, boxed) in self.boxes.borrow().iter().enumerate() {
            let is_selected = selected.contains(&index);
            let (x, y) = (ox + boxed.x * scale, oy + boxed.y * scale);
            let (w, h) = (boxed.w * scale, boxed.h * scale);
            if is_selected {
                cr.set_source_rgba(0.21, 0.52, 0.89, 1.0);
                cr.set_line_width(2.0);
            } else {
                cr.set_source_rgba(0.85, 0.15, 0.15, 1.0);
                cr.set_line_width(1.0);
            }
            cr.rectangle(x, y, w, h);
            let _ = cr.stroke();
            if boxed.letter.is_empty() {
                continue;
            }
            // The letter on a pad of the box's colour, so that it stays
            // readable over ink.
            let Ok(extents) = cr.text_extents(&boxed.letter) else {
                continue;
            };
            let (pad_w, pad_h) = (extents.x_advance() + 6.0, 16.0);
            cr.rectangle(x, y, pad_w, pad_h);
            let _ = cr.fill();
            cr.set_source_rgba(1.0, 1.0, 1.0, 1.0);
            cr.move_to(x + 3.0, y + 12.0);
            let _ = cr.show_text(&boxed.letter);
        }
        // The box being dragged, where it will land if the person lets go now.
        if let Some(drag) = self.drag.get()
            && let Some(index) = drag.on
            && let Some(boxed) = self.boxes.borrow().get(index)
        {
            let ghost = drag.applied(boxed);
            cr.set_source_rgba(0.21, 0.52, 0.89, 1.0);
            cr.set_line_width(2.0);
            cr.set_dash(&[4.0, 3.0], 0.0);
            cr.rectangle(
                ox + ghost.x * scale,
                oy + ghost.y * scale,
                ghost.w * scale,
                ghost.h * scale,
            );
            let _ = cr.stroke();
            cr.set_dash(&[], 0.0);
        }
    }
}

/// Show the picture window pointed at one glyph. The editor opens the window
/// this way.
pub fn show_for_glyph(shell: &Rc<Shell>, glyph: Option<&str>) {
    show(shell);
    if let Some(window) = shell.boxes_window() {
        window.set_for_glyph(glyph);
    }
}

/// Show the picture window, or bring it forward if it is already up.
pub fn show(shell: &Rc<Shell>) {
    if let Some(window) = shell.boxes_window() {
        window.window.present();
        return;
    }
    let window = build(shell);
    shell.keep_boxes_window(window);
}

fn build(shell: &Rc<Shell>) -> Rc<BoxesWindow> {
    let picture = gtk::Entry::builder()
        .placeholder_text(tr!("a picture, or choose one"))
        .hexpand(true)
        .build();
    identify_named(&picture, ids::BOXES_PICTURE, tr!("Picture"));
    let choose = gtk::Button::with_label(tr!("Open Picture\u{2026}"));
    identify(&choose, ids::BOXES_OPEN);
    // The sheet's letters, in reading order. With them, Propose names the
    // ink's shapes. Without them, it leaves the names to the person.
    let letters = gtk::Entry::builder()
        .placeholder_text(tr!("the letters, in reading order"))
        .hexpand(true)
        .build();
    identify_named(&letters, ids::BOXES_LETTERS, tr!("Letters"));
    let picture_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    picture_row.append(&gtk::Label::new(Some(tr!("Picture"))));
    picture_row.append(&picture);
    picture_row.append(&choose);
    let show_ink = gtk::CheckButton::with_label(tr!("Show Ink"));
    show_ink.set_tooltip_text(Some(tr!(
        "Show the picture's ink as the tracer reads it, without paper, stains or uneven light"
    )));
    identify(&show_ink, ids::BOXES_SHOW_INK);
    picture_row.append(&show_ink);
    picture_row.append(&gtk::Label::new(Some(tr!("Letters"))));
    picture_row.append(&letters);

    // The picture, with the boxes drawn over it: a press on a box selects
    // it, a drag on the page makes a box, a drag from one box onto another
    // joins them.
    let canvas = gtk::Picture::new();
    canvas.set_can_shrink(true);
    canvas.set_content_fit(gtk::ContentFit::Contain);
    canvas.set_vexpand(true);
    identify_named(&canvas, ids::BOXES_CANVAS, tr!("The picture and its boxes"));
    canvas.update_property(&[Property::Description(&ids::canvas_value("-", 0))]);
    let drawing = gtk::DrawingArea::new();
    drawing.set_hexpand(true);
    drawing.set_vexpand(true);
    let overlay = gtk::Overlay::builder().child(&canvas).build();
    overlay.add_overlay(&drawing);
    let drag = gtk::GestureDrag::new();

    // The boxes as real rows. A screen reader reads them, and a test can find
    // one by name and press it. Pressing several with the modifier key held
    // selects them together, for Merge.
    let rows = gtk::ListBox::new();
    rows.set_selection_mode(gtk::SelectionMode::Multiple);
    let scroll = gtk::ScrolledWindow::builder()
        .child(&rows)
        .min_content_height(120)
        .build();
    // With no box to take the focus, the pane takes it; it then reads as
    // the list that it holds.
    crate::identifier::name_pane(&scroll, tr!("Boxes"));

    let letter = gtk::Entry::builder().width_chars(6).build();
    identify_named(&letter, ids::BOXES_LETTER, tr!("Letter"));
    // Where the selected box is, as x,y,w,h in the picture's pixels. The field
    // shows the place when a box is pressed. A person types into it to move or
    // reshape the box exactly, as `boxes set --box` does.
    let place = gtk::Entry::builder()
        .width_chars(18)
        .placeholder_text(tr!("x,y,w,h of the selected box"))
        .build();
    identify_named(&place, ids::BOXES_PLACE, tr!("Box at"));
    let letter_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    letter_row.append(&gtk::Label::new(Some(tr!("Letter"))));
    letter_row.append(&letter);
    letter_row.append(&gtk::Label::new(Some(tr!("Box at"))));
    letter_row.append(&place);

    let propose = gtk::Button::with_label(tr!("Propose Boxes"));
    identify(&propose, ids::BOXES_ANNOTATE);
    let merge = gtk::Button::with_label(tr!("Merge"));
    identify(&merge, ids::BOXES_MERGE);
    let delete = gtk::Button::with_label(tr!("Delete Box"));
    identify(&delete, ids::BOXES_DELETE);
    let import = gtk::Button::with_label(tr!("Import"));
    import.add_css_class("suggested-action");
    identify(&import, ids::BOXES_IMPORT);
    let save = gtk::Button::with_label(tr!("Save Boxes"));
    identify(&save, ids::BOXES_SAVE);
    let use_box = gtk::Button::with_label(tr!("Use Box for Glyph"));
    identify(&use_box, ids::BOXES_USE);
    let close = gtk::Button::with_label(tr!("Close"));
    identify(&close, ids::BOXES_CLOSE);
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    for button in [&propose, &merge, &delete, &import, &save, &use_box, &close] {
        buttons.append(button);
    }

    let status = gtk::Label::builder()
        .label(tr!(
            "Open a picture, drag a box round a letter, and say what it is."
        ))
        .xalign(0.0)
        .hexpand(true)
        .build();
    identify(&status, ids::BOXES_STATUS);
    // The progress of a command is not known while it runs, so the spinner
    // shows only that the command is working (and that the app has not hung).
    // The spinner and Cancel are in the row only while a command runs. GTK's
    // accessibility tree treats a spinner as a nameless group unless its role
    // is set to progress indicator. With that role, a screen reader reads its
    // name, and its description says what the command is doing.
    let progress = gtk::Spinner::builder()
        .accessible_role(gtk::AccessibleRole::ProgressBar)
        .build();
    identify_named(&progress, ids::BOXES_PROGRESS, tr!("Working\u{2026}"));
    let cancel = gtk::Button::with_label(tr!("Cancel"));
    identify(&cancel, ids::BOXES_CANCEL);
    let status_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    status_row.append(&status);

    let content = gtk::Box::new(gtk::Orientation::Vertical, 8);
    content.set_margin_top(12);
    content.set_margin_bottom(12);
    content.set_margin_start(12);
    content.set_margin_end(12);
    content.append(&picture_row);
    content.append(&overlay);
    content.append(&scroll);
    content.append(&letter_row);
    content.append(&buttons);
    content.append(&status_row);

    let window = adw::Window::builder()
        .title(tr!("Import Letters from a Picture"))
        .default_width(960)
        .default_height(720)
        .content(&content)
        .build();
    // A screen reader names the window by its title.
    identify(&window, ids::BOXES_WINDOW);
    // gtk widgets are reference-counted, so the window holds its own handles,
    // and the closures below keep the handles that they were built with.
    let this = Rc::new(BoxesWindow {
        window: window.clone(),
        picture: picture.clone(),
        letters: letters.clone(),
        letter: letter.clone(),
        place: place.clone(),
        status: status.clone(),
        status_row: status_row.clone(),
        progress: progress.clone(),
        cancel: cancel.clone(),
        propose: propose.clone(),
        import: import.clone(),
        use_box: use_box.clone(),
        show_ink: show_ink.clone(),
        ink: Cell::new(false),
        job: RefCell::new(None),
        canvas: canvas.clone(),
        drawing: drawing.clone(),
        rows: rows.clone(),
        boxes: RefCell::new(Vec::new()),
        selected: RefCell::new(Vec::new()),
        previous: Cell::new(None),
        syncing: Cell::new(false),
        for_glyph: RefCell::new(None),
        drag: Cell::new(None),
    });

    let shell_for_close = shell.clone();
    let this_for_close = Rc::downgrade(&this);
    window.connect_close_request(move |_| {
        // The window asks a command that is still running to stop, because its
        // answer has nowhere to go.
        if let Some(this) = this_for_close.upgrade()
            && let Some(task) = this.job.borrow_mut().take()
        {
            task.cancel();
        }
        shell_for_close.forget_boxes_window();
        gtk::glib::Propagation::Proceed
    });

    let this_for_draw = this.clone();
    drawing.set_draw_func(move |_, cr, width, height| {
        this_for_draw.draw(cr, f64::from(width), f64::from(height));
    });

    // Open: a picture typed in the field takes precedence, so that a test and
    // a paste both work.
    let this_for_open = this.clone();
    let shell_for_open = shell.clone();
    choose.connect_clicked(move |_| {
        if let Some(path) = this_for_open.typed_picture() {
            if let Err(why) = this_for_open.open_picture(&path) {
                this_for_open.say(&why);
            }
            return;
        }
        let dialog = gtk::FileDialog::builder()
            .title(tr!("Choose a picture of letters"))
            .build();
        let this_for_chosen = this_for_open.clone();
        dialog.open(
            Some(&shell_for_open.window),
            gtk::gio::Cancellable::NONE,
            move |result| {
                let Ok(file) = result else {
                    return;
                };
                let Some(path) = file.path() else {
                    return;
                };
                if let Err(why) = this_for_chosen.open_picture(&path) {
                    this_for_chosen.say(&why);
                }
            },
        );
    });

    // Selecting rows shows the letter of the last one. Typing a letter names
    // the box.
    let this_for_select = this.clone();
    rows.connect_selected_rows_changed(move |rows| {
        let indices = rows
            .selected_rows()
            .iter()
            .map(|r| r.index())
            .filter(|i| *i >= 0)
            .map(|i| i as usize)
            .collect();
        this_for_select.note_selection(indices);
    });
    // Activating a row (Return, or a screen reader's press) selects it too.
    let this_for_activate = this.clone();
    rows.connect_row_activated(move |_, row| {
        if row.index() >= 0 {
            this_for_activate.select(Some(row.index() as usize));
        }
    });
    let this_for_letter = this.clone();
    letter.connect_changed(move |_| this_for_letter.take_letter());
    let this_for_place = this.clone();
    place.connect_changed(move |_| this_for_place.take_place());

    // A key on the picture names the selected box, and Delete removes it.
    // Keys typed into a field stay in the field.
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    let this_for_keys = this.clone();
    keys.connect_key_pressed(move |_, key, _, state| {
        let focus_is_text = GtkWindowExt::focus(&this_for_keys.window)
            .is_some_and(|w: gtk::Widget| w.is::<gtk::Entry>() || w.is::<gtk::Text>());
        // Alt and the arrows move the selected box by a pixel, or by ten with
        // Shift held. The arrows alone move through the list of boxes.
        if !focus_is_text && state.contains(gtk::gdk::ModifierType::ALT_MASK) {
            let step = if state.contains(gtk::gdk::ModifierType::SHIFT_MASK) {
                10.0
            } else {
                1.0
            };
            let by = match key {
                gtk::gdk::Key::Left => Some((-step, 0.0)),
                gtk::gdk::Key::Right => Some((step, 0.0)),
                gtk::gdk::Key::Up => Some((0.0, -step)),
                gtk::gdk::Key::Down => Some((0.0, step)),
                _ => None,
            };
            if let Some((dx, dy)) = by {
                this_for_keys.nudge(dx, dy);
                return gtk::glib::Propagation::Stop;
            }
        }
        if focus_is_text
            || state.contains(gtk::gdk::ModifierType::CONTROL_MASK)
            || state.contains(gtk::gdk::ModifierType::ALT_MASK)
        {
            return gtk::glib::Propagation::Proceed;
        }
        match key {
            gtk::gdk::Key::BackSpace | gtk::gdk::Key::Delete => {
                match this_for_keys.delete_selected() {
                    Ok(message) | Err(message) => this_for_keys.say(&message),
                }
                gtk::glib::Propagation::Stop
            }
            other => match other.to_unicode() {
                Some(ch) if !ch.is_control() && !ch.is_whitespace() => {
                    this_for_keys.type_letter(ch);
                    gtk::glib::Propagation::Stop
                }
                _ => gtk::glib::Propagation::Proceed,
            },
        }
    });
    window.add_controller(keys);

    // A drag takes the box under the press, by its corner when the press is
    // that near the corner. The box follows the pointer until the person lets
    // go.
    let this_for_begin = this.clone();
    drag.connect_drag_begin(move |_, x, y| {
        let (width, height) = (
            f64::from(this_for_begin.drawing.width()),
            f64::from(this_for_begin.drawing.height()),
        );
        let (Some(from), Some((scale, _, _))) = (
            this_for_begin.to_picture((x, y), width, height),
            this_for_begin.fit(width, height),
        ) else {
            return;
        };
        this_for_begin.drag_began(from, CORNER / scale.max(f64::EPSILON));
    });
    let this_for_update = this.clone();
    drag.connect_drag_update(move |gesture, offset_x, offset_y| {
        let Some((start_x, start_y)) = gesture.start_point() else {
            return;
        };
        let (width, height) = (
            f64::from(this_for_update.drawing.width()),
            f64::from(this_for_update.drawing.height()),
        );
        if let Some(to) =
            this_for_update.to_picture((start_x + offset_x, start_y + offset_y), width, height)
        {
            this_for_update.drag_moved(to);
        }
    });

    // A press or a drag on the picture, in the picture's own pixels.
    let this_for_drag = this.clone();
    drag.connect_drag_end(move |gesture, offset_x, offset_y| {
        // gtk returns the offsets, and the drag gesture keeps where it started.
        let Some((start_x, start_y)) = gesture.start_point() else {
            return;
        };
        let (width, height) = (
            f64::from(this_for_drag.drawing.width()),
            f64::from(this_for_drag.drawing.height()),
        );
        let (Some(from), Some(to)) = (
            this_for_drag.to_picture((start_x, start_y), width, height),
            this_for_drag.to_picture((start_x + offset_x, start_y + offset_y), width, height),
        ) else {
            return;
        };
        let shift = gesture
            .current_event_state()
            .contains(gtk::gdk::ModifierType::SHIFT_MASK);
        this_for_drag.pressed(from, to, shift);
    });

    let this_for_ink = this.clone();
    let shell_for_ink = shell.clone();
    show_ink.connect_toggled(move |_| show_ink_action(&shell_for_ink, &this_for_ink));

    let this_for_propose = this.clone();
    let shell_for_propose = shell.clone();
    propose.connect_clicked(move |_| propose_boxes_action(&shell_for_propose, &this_for_propose));

    let this_for_merge = this.clone();
    merge.connect_clicked(move |_| {
        this_for_merge.take_letter();
        match this_for_merge.merge_selected() {
            Ok(message) | Err(message) => this_for_merge.say(&message),
        }
    });

    let this_for_delete = this.clone();
    delete.connect_clicked(move |_| match this_for_delete.delete_selected() {
        Ok(message) | Err(message) => this_for_delete.say(&message),
    });

    let this_for_import = this.clone();
    let shell_for_import = shell.clone();
    import.connect_clicked(move |_| import_boxes(&shell_for_import, &this_for_import));

    let this_for_cancel = this.clone();
    cancel.connect_clicked(move |_| this_for_cancel.cancel_job());

    let this_for_save = this.clone();
    save.connect_clicked(move |_| save_boxes(&this_for_save));

    let this_for_use = this.clone();
    let shell_for_use = shell.clone();
    use_box.connect_clicked(move |_| use_box_for_glyph(&shell_for_use, &this_for_use));

    let window_for_close = window.clone();
    close.connect_clicked(move |_| window_for_close.close());
    // Adding the gesture to the drawing moves the gesture value, so this
    // call comes last.
    drawing.add_controller(drag);

    window.present();
    this
}

/// Run `job` off the main thread, and meanwhile show `line`, the spinner and
/// Cancel in the window. Return the job's answer on the main thread, where
/// the window and the shell run. The status line shows the answer, and
/// `then` runs after a successful one.
///
/// Only what the job owns crosses the thread boundary, so nothing that the UI
/// owns is sent. The job handles Cancel itself (see `run_cli`), because only
/// it knows whether its command can still be stopped.
fn run_in_background(
    window: &Rc<BoxesWindow>,
    line: &str,
    job: impl FnOnce(&AtomicBool) -> Result<String, String> + Send + 'static,
    then: impl Fn(&Rc<BoxesWindow>) + 'static,
) {
    // One job at a time. The buttons are greyed out meanwhile, but a key
    // still works, so this check is needed.
    if window.job.borrow().is_some() {
        return;
    }
    *window.job.borrow_mut() = Some(BackgroundTask::start_answering(job));
    window.show_working(line);
    let window = window.clone();
    gtk::glib::timeout_add_local(Duration::from_millis(100), move || {
        let polled = match window.job.borrow().as_ref() {
            Some(task) => task.poll(),
            // The job was taken: the window closed while it ran.
            None => return gtk::glib::ControlFlow::Break,
        };
        let result = match polled {
            Polled::Running => return gtk::glib::ControlFlow::Continue,
            Polled::Done(result) => result,
            Polled::Stopped => Err(tr!("the command stopped without a reply").to_string()),
        };
        *window.job.borrow_mut() = None;
        if result.is_ok() {
            then(&window);
        } else {
            // A job that failed wrote no ink: Show Ink follows what is there.
            window.follow_ink();
        }
        window.show_done(match &result {
            Ok(message) | Err(message) => message,
        });
        gtk::glib::ControlFlow::Break
    });
}

/// Show Ink: write the picture's ink with `boxes ink` off the main thread,
/// then show it; off again, show the picture.
fn show_ink_action(shell: &Rc<Shell>, window: &Rc<BoxesWindow>) {
    if window.syncing.get() {
        return;
    }
    if !window.show_ink.is_active() {
        window.follow_ink();
        return;
    }
    let Some(picture) = window.typed_picture() else {
        window.follow_ink();
        window.say(tr!("Open a picture first."));
        return;
    };
    let Some(place) = shell.boxes_place() else {
        window.follow_ink();
        window.say(tr!("Open a font first."));
        return;
    };
    let out = loveletter_ui_ids::boxes::ink_file(&picture);
    run_in_background(
        window,
        tr!("Lifting the ink\u{2026}"),
        move |cancelled| {
            loveletter_ui_ids::boxes::write_ink(
                &|args| run(&place, args, cancelled),
                &picture,
                &out,
            )
        },
        |window| window.follow_ink(),
    );
}

/// Propose boxes from the picture: the text recogniser's boxes, or the boxes
/// of the ink's own shapes.
fn propose_boxes_action(shell: &Rc<Shell>, window: &Rc<BoxesWindow>) {
    let Some(picture) = window.typed_picture() else {
        window.say(tr!("Open a picture first."));
        return;
    };
    let Some(place) = shell.boxes_place() else {
        window.say(tr!("Open a font first."));
        return;
    };
    let file = picture.with_extension("boxes.json");
    let letters = window.typed_letters();
    let shell = shell.clone();
    let job_file = file.clone();
    run_in_background(
        window,
        tr!("Reading the letters\u{2026}"),
        move |cancelled| {
            propose_boxes(
                &|args| run(&place, args, cancelled),
                &picture,
                &letters,
                &job_file,
                cancelled,
            )
        },
        move |window| {
            // The reading may have written boxes: show them.
            if let Ok((picture, boxes)) = read_boxes_file(&file)
                && window.open_picture(&picture).is_ok()
            {
                window.set_boxes(boxes);
            }
            shell.tick();
        },
    );
}

/// Import exactly what the boxes file says.
fn import_boxes(shell: &Rc<Shell>, window: &Rc<BoxesWindow>) {
    window.take_letter();
    let (Some(picture), Some(file)) = (window.typed_picture(), window.boxes_file()) else {
        window.say(tr!("Open a picture first."));
        return;
    };
    let Some(place) = shell.boxes_place() else {
        window.say(tr!("Open a font first."));
        return;
    };
    if let Err(why) = write_boxes_file(&file, &picture, &window.boxes()) {
        window.say(&why);
        return;
    }
    let args = vec![
        "font".to_string(),
        "import-glyphs".to_string(),
        "--annotations".to_string(),
        file.display().to_string(),
    ];
    let shell = shell.clone();
    run_in_background(
        window,
        tr!("Importing\u{2026}"),
        move |cancelled| {
            let Some(reply) = run(&place, &args, cancelled)? else {
                return Ok(ids::font_as_it_was_line());
            };
            let count = reply["imported"].as_array().map_or(0, |a| a.len());
            Ok(trf!("Imported {} letters.", count))
        },
        move |_| shell.tick(),
    );
}

/// Write the boxes file beside the picture.
fn save_boxes(window: &Rc<BoxesWindow>) {
    window.take_letter();
    let (Some(picture), Some(file)) = (window.typed_picture(), window.boxes_file()) else {
        window.say(tr!("Open a picture first."));
        return;
    };
    match write_boxes_file(&file, &picture, &window.boxes()) {
        Ok(()) => window.say(&trf!("Saved {}", file.display())),
        Err(why) => window.say(&why),
    }
}

/// The selected box becomes the tracing background of the glyph that the
/// editor opened this window for.
fn use_box_for_glyph(shell: &Rc<Shell>, window: &Rc<BoxesWindow>) {
    window.take_letter();
    let Some(picture) = window.typed_picture() else {
        window.say(tr!("Open a picture first."));
        return;
    };
    let Some(name) = window.target_glyph() else {
        window.say(
            tr!("Opened from the editor, this takes the box for that glyph; Import puts letters into the font instead."),
        );
        return;
    };
    let Some(index) = window.selected() else {
        window.say(tr!("Press the box you want first."));
        return;
    };
    let Some(boxed) = window.boxes().get(index).cloned() else {
        return;
    };
    let Some(place) = shell.boxes_place() else {
        window.say(tr!("Open a font first."));
        return;
    };
    let area = format!("{},{},{},{}", boxed.x, boxed.y, boxed.w, boxed.h);
    let args = vec![
        "glyph".to_string(),
        "hint".to_string(),
        name.clone(),
        "--file".to_string(),
        picture.display().to_string(),
        "--box".to_string(),
        area,
    ];
    let shell = shell.clone();
    run_in_background(
        window,
        tr!("Working\u{2026}"),
        move |cancelled| {
            if run(&place, &args, cancelled)?.is_none() {
                return Ok(ids::font_as_it_was_line());
            }
            Ok(trf!("`{}` now traces from that box.", name))
        },
        move |_| shell.tick(),
    );
}

/// Run one command of the window on the open font, as the window's own
/// actor, and return its `result`; `None` once Cancel stopped it. The command
/// is stopped only outside a save, so a save is never torn.
fn run(
    place: &loveletter_format::SessionPlace,
    args: &[String],
    cancelled: &AtomicBool,
) -> Result<Option<serde_json::Value>, String> {
    command_result(place.run_command(args, false, cancelled, |_| {}))
}
