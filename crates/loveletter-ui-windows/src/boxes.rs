//! The Import Letters from a Picture window. It holds a picture with the
//! boxes drawn over it, and the same boxes as rows that a screen reader can
//! walk. Its commands propose boxes, import them, save them, or take one
//! box for a glyph. Every command belongs to the command line: the window
//! runs it off the main thread against the open font, as an agent does, and
//! shows the reply in its status line.
//!
//! The window adds only the manual work between two commands:
//! - naming a box (press it, type its letter);
//! - moving or reshaping a box (drag it, or type its place);
//! - joining two boxes that are one letter (a detached stem);
//! - removing a box that is a speck;
//! - drawing a box round a letter that no command found.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::AtomicBool;

use loveletter_font::{BackgroundTask, Polled};
use loveletter_ui_ids as ids;
use loveletter_ui_ids::boxes::{
    LetterBox, box_at, boxes_file_of, command_result, corner_at, propose_boxes, read_boxes_file,
    write_boxes_file,
};
use loveletter_ui_text::{tr, trf};
use windows_core::*;

use crate::bindings::*;
use crate::identify::{identify, identify_named};
use crate::shell::Shell;

/// How far a press may move, in picture pixels, and still be a press.
const DRAG_THRESHOLD: f64 = 3.0;
/// How near a box's bottom right corner a drag must start to reshape it.
const CORNER_REACH: f64 = 6.0;

thread_local! {
    /// The window while it is open.
    static OPEN: RefCell<Option<Rc<View>>> = const { RefCell::new(None) };
}

/// A command that the window runs off the main thread: its line for the
/// status, or why it failed.
type Command = BackgroundTask<std::result::Result<String, String>>;

/// What the window does once a command has ended well.
type Then = Box<dyn Fn(&View, &Shell)>;

/// A drag on the picture that is under way: where it began, which box it
/// took and whether by the corner, and where the pointer is now.
#[derive(Debug, Clone, Copy)]
struct Drag {
    from: (f64, f64),
    on: Option<usize>,
    corner: bool,
    to: (f64, f64),
}

impl Drag {
    /// What the drag does to the box that it took: moves the box by the
    /// drag, or reshapes it to the pointer when the drag took its corner.
    fn applied(&self, boxed: &LetterBox) -> LetterBox {
        if self.corner {
            boxed.reshaped(self.to)
        } else {
            boxed.moved(self.to.0 - self.from.0, self.to.1 - self.from.1)
        }
    }
}

struct View {
    window: Window,
    picture: TextBox,
    letters: TextBox,
    letter: TextBox,
    place: TextBox,
    status: TextBlock,
    progress: ProgressRing,
    cancel: Button,
    /// The buttons that start a command, grey while one runs.
    starters: Vec<Button>,
    /// Show Ink: the canvas shows the picture's ink as the tracer reads it.
    show_ink: CheckBox,
    /// Whether the canvas shows the ink now.
    ink: Cell<bool>,
    image: Image,
    overlay: Canvas,
    canvas_value: Rc<RefCell<String>>,
    rows: StackPanel,
    rows_value: Rc<RefCell<String>>,
    boxes: RefCell<Vec<LetterBox>>,
    /// The picture shown, as typed or chosen.
    shown: RefCell<Option<PathBuf>>,
    /// The selected boxes, in the order that they were pressed. Merge keeps
    /// the letter of the first one; the letter field names the last one.
    selected: RefCell<Vec<usize>>,
    /// The box pressed before the current one, so that Merge can join the
    /// two without a modifier key: press one, press the other, Merge.
    previous: Cell<Option<usize>>,
    /// True while the window fills its own fields, so that their handlers
    /// do not take that as typing.
    filling: Cell<bool>,
    drag: Cell<Option<Drag>>,
    job: RefCell<Option<Rc<Command>>>,
    /// The glyph that the editor opened this window for, if it did.
    for_glyph: RefCell<Option<String>>,
}

fn text_of(field: &TextBox) -> String {
    field.Text().map(|t| t.to_string()).unwrap_or_default()
}

fn enable<E: Interface>(control: &E, on: bool) {
    let _ = control.cast::<IControl>().and_then(|c| c.SetIsEnabled(on));
}

fn show_if<E: Interface>(element: &E, shown: bool) {
    let _ = element.cast::<IUIElement>().and_then(|e| {
        e.SetVisibility(if shown {
            Visibility::Visible
        } else {
            Visibility::Collapsed
        })
    });
}

impl View {
    fn say(&self, text: &str) {
        let _ = self.status.SetText(text);
    }

    /// The picture typed into the field, if any.
    fn typed_picture(&self) -> Option<PathBuf> {
        let typed = text_of(&self.picture);
        let typed = typed.trim();
        (!typed.is_empty()).then(|| PathBuf::from(typed))
    }

    /// The sheet's letters as typed, without the spaces between them.
    fn typed_letters(&self) -> String {
        text_of(&self.letters)
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect()
    }

    fn boxes(&self) -> Vec<LetterBox> {
        self.boxes.borrow().clone()
    }

    /// The box pressed last, if any: the box that a typed letter goes to.
    fn selected(&self) -> Option<usize> {
        self.selected.borrow().last().copied()
    }

    /// The box pressed before the current one, when one box is selected.
    fn previous(&self) -> Option<usize> {
        let selected = self.selected.borrow();
        (selected.len() == 1)
            .then(|| self.previous.get())
            .flatten()
            .filter(|p| !selected.contains(p))
    }

    /// Open a picture, and the boxes file beside it when it has one.
    fn open_picture(&self, path: &std::path::Path) -> std::result::Result<(), String> {
        self.filling.set(true);
        let _ = self.picture.SetText(&path.display().to_string());
        self.filling.set(false);
        let beside = boxes_file_of(path);
        let (picture, boxes, note) = if beside.is_file() {
            let (picture, boxes) = read_boxes_file(&beside)?;
            let count = boxes.len();
            (
                picture,
                boxes,
                trf!("{} boxes loaded from {}", count, beside.display()),
            )
        } else {
            (
                path.to_path_buf(),
                Vec::new(),
                tr!("No boxes yet: drag round a letter, or press Propose Boxes.").to_string(),
            )
        };
        self.show_image_file(&picture)?;
        *self.shown.borrow_mut() = Some(path.to_path_buf());
        self.ink.set(false);
        self.set_boxes(boxes);
        self.say(&note);
        // Show Ink stays on for a picture whose ink was written already.
        self.follow_ink();
        Ok(())
    }

    /// Draw `file` on the canvas: the picture, or its ink.
    fn show_image_file(&self, file: &std::path::Path) -> std::result::Result<(), String> {
        let shown = (|| -> Result<()> {
            let uri = Uri::CreateUri(&format!(
                "file:///{}",
                file.display().to_string().replace('\\', "/")
            ))?;
            let source = BitmapImage::CreateInstanceWithUriSource(&uri)?;
            self.image
                .cast::<IImage>()?
                .SetSource(&source.cast::<ImageSource>()?)
        })();
        shown.map_err(|e| trf!("cannot read {}: {}", file.display(), e))
    }

    fn wants_ink(&self) -> bool {
        self.show_ink
            .cast::<IToggleButton>()
            .and_then(|t| t.IsChecked())
            .unwrap_or(false)
    }

    /// Show what Show Ink asks for: the ink that `boxes ink` wrote for the
    /// open picture, or the picture itself. With no ink written for this
    /// picture yet, the switch goes off and the picture stays.
    fn follow_ink(&self) {
        let picture = self.typed_picture();
        let ink = picture.as_deref().map(loveletter_ui_ids::boxes::ink_file);
        let wanted = self.wants_ink() && ink.as_ref().is_some_and(|i| i.is_file());
        if !wanted {
            let _ = self
                .show_ink
                .cast::<IToggleButton>()
                .and_then(|t| t.SetIsChecked(Some(false)));
        }
        let shown = if wanted { ink } else { picture };
        if let Some(shown) = shown
            && self.show_image_file(&shown).is_ok()
        {
            self.ink.set(wanted);
        }
        self.report();
    }

    /// Put `boxes` on the picture and in the list; nothing is selected.
    fn set_boxes(&self, boxes: Vec<LetterBox>) {
        *self.boxes.borrow_mut() = boxes;
        self.selected.borrow_mut().clear();
        self.previous.set(None);
        self.fill_fields();
        let _ = self.rebuild_rows();
        self.redraw();
    }

    /// What the canvas reports: which picture, and how many boxes.
    fn report(&self) {
        let picture = self
            .typed_picture()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "-".to_owned());
        *self.canvas_value.borrow_mut() =
            ids::canvas_value_with_ink(&picture, self.boxes.borrow().len(), self.ink.get());
    }

    /// One row a box, each a button that selects its box. A row reads as
    /// the box's letter and place.
    fn rebuild_rows(&self) -> Result<()> {
        let boxes = self.boxes();
        *self.rows_value.borrow_mut() = boxes
            .iter()
            .map(LetterBox::value)
            .collect::<Vec<_>>()
            .join("\n");
        let children = self.rows.cast::<IPanel>()?.Children()?;
        children.Clear()?;
        let selected = self.selected.borrow().clone();
        for (index, boxed) in boxes.iter().enumerate() {
            let row: ToggleButton = crate::markup::load(&format!(
                r#"<ToggleButton {namespaces} HorizontalAlignment="Stretch" HorizontalContentAlignment="Left"/>"#,
                namespaces = crate::markup::NAMESPACES
            ))?;
            identify_named(&row, &ids::box_id(index), &boxed.value())?;
            row.cast::<IContentControl>()?
                .SetContent(&PropertyValue::CreateString(&row_caption(boxed))?)?;
            row.cast::<IToggleButton>()?
                .SetIsChecked(Some(selected.contains(&index)))?;
            row.cast::<IButtonBase>()?
                .Click(move |_, _| {
                    if let Some(view) = OPEN.with(|o| o.borrow().clone()) {
                        view.select(Some(index));
                    }
                })?
                .forget();
            children.Append(&row)?;
        }
        Ok(())
    }

    /// Show the selection in the rows, as their pressed state.
    fn sync_rows(&self) {
        let selected = self.selected.borrow().clone();
        let Ok(children) = self.rows.cast::<IPanel>().and_then(|p| p.Children()) else {
            return;
        };
        for index in 0..children.Size().unwrap_or(0) {
            if let Ok(row) = children
                .GetAt(index)
                .and_then(|r| r.cast::<IToggleButton>())
            {
                let _ = row.SetIsChecked(Some(selected.contains(&(index as usize))));
            }
        }
    }

    /// Select one box (or none), remembering the one pressed before it.
    fn select(&self, index: Option<usize>) {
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
        self.selection_changed(None);
    }

    /// Shift and a press: add a box to the selection, or take it out.
    fn extend_selection(&self, index: usize) {
        {
            let mut selected = self.selected.borrow_mut();
            if let Some(at) = selected.iter().position(|&i| i == index) {
                selected.remove(at);
            } else {
                selected.push(index);
            }
        }
        self.selection_changed(None);
    }

    /// The letter and place fields show the selected box.
    fn fill_fields(&self) {
        let (letter, place) = self
            .selected()
            .and_then(|i| {
                self.boxes
                    .borrow()
                    .get(i)
                    .map(|b| (b.letter.clone(), b.place()))
            })
            .unwrap_or_default();
        self.filling.set(true);
        if text_of(&self.letter) != letter {
            let _ = self.letter.SetText(&letter);
        }
        if text_of(&self.place) != place {
            let _ = self.place.SetText(&place);
        }
        self.filling.set(false);
    }

    /// The selection or the boxes changed: the fields, the rows and the
    /// picture follow, and the status line says what is selected.
    fn selection_changed(&self, note: Option<String>) {
        self.fill_fields();
        self.sync_rows();
        self.redraw();
        if let Some(note) = note {
            return self.say(&note);
        }
        let count = self.boxes.borrow().len();
        let selection = self.selected.borrow().clone();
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
        {
            let mut boxes = self.boxes.borrow_mut();
            let Some(boxed) = boxes.get_mut(index) else {
                return;
            };
            if boxed.letter == letter {
                return;
            }
            boxed.letter = letter.to_owned();
        }
        self.relabel(index);
        self.redraw();
    }

    /// One row's caption and name follow its box.
    fn relabel(&self, index: usize) {
        let Some(boxed) = self.boxes.borrow().get(index).cloned() else {
            return;
        };
        *self.rows_value.borrow_mut() = self
            .boxes
            .borrow()
            .iter()
            .map(LetterBox::value)
            .collect::<Vec<_>>()
            .join("\n");
        let row = self
            .rows
            .cast::<IPanel>()
            .and_then(|p| p.Children())
            .and_then(|c| c.GetAt(index as u32));
        if let Ok(row) = row {
            let _ = AutomationProperties::SetName(&row, &boxed.value());
            let _ = row
                .cast::<IContentControl>()
                .and_then(|c| c.SetContent(&PropertyValue::CreateString(&row_caption(&boxed))?));
        }
    }

    /// The letter typed for the selected box goes into that box.
    fn take_letter(&self) {
        if self.filling.get() {
            return;
        }
        let typed = text_of(&self.letter);
        if let Some(index) = self.selected() {
            self.set_letter(index, &typed);
        }
    }

    /// The place typed for the selected box moves or reshapes it exactly. A
    /// place that is only half typed changes nothing.
    fn take_place(&self) {
        if self.filling.get() {
            return;
        }
        let Some(index) = self.selected() else {
            return;
        };
        let Some((x, y, w, h)) = ids::parse_box_place(&text_of(&self.place)) else {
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
            boxed.placed(x, y, w, h)
        };
        self.put_box(index, placed);
    }

    /// Put one box at the place `placed`, in the picture and in its row,
    /// and say where it went.
    fn put_box(&self, index: usize, placed: LetterBox) {
        let line = ids::placed_line(index + 1, placed.x, placed.y, placed.w, placed.h);
        {
            let mut boxes = self.boxes.borrow_mut();
            let Some(boxed) = boxes.get_mut(index) else {
                return;
            };
            *boxed = placed;
        }
        self.relabel(index);
        self.redraw();
        self.say(&line);
    }

    /// Move the selected box by a pixel, from the keyboard.
    fn nudge(&self, dx: f64, dy: f64) {
        let Some(index) = self.selected() else {
            return self.say(tr!("Press a box first, then move it."));
        };
        let placed = self.boxes.borrow().get(index).map(|b| b.moved(dx, dy));
        if let Some(placed) = placed {
            self.put_box(index, placed);
            self.fill_fields();
        }
    }

    /// A character typed on the picture names the selected box.
    fn type_letter(&self, ch: char) {
        let Some(index) = self.selected() else {
            return self.say(tr!("Press a box first, then type its letter."));
        };
        self.set_letter(index, &ch.to_string());
        self.selection_changed(Some(trf!("Box {} is `{}`.", index + 1, ch)));
    }

    /// Join `first` and `second` into one box at `first`'s place in the
    /// reading order, keeping `first`'s letter.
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
        ids::merged_line(&letter, count)
    }

    /// Merge the selected boxes: the two or more pressed with Shift held,
    /// or the selected box and the one pressed before it.
    fn merge_selected(&self) {
        let selected = self.selected.borrow().clone();
        let pair = match selected.as_slice() {
            [first, second, ..] => (*first, *second),
            [only] => match self.previous() {
                Some(previous) => (previous, *only),
                None => {
                    return self.say(tr!(
                        "Press the other box too, then Merge: the first pressed keeps its letter."
                    ));
                }
            },
            [] => return self.say(tr!("Press two boxes first, then Merge.")),
        };
        let mut message = self.merge(pair.0, pair.1);
        // More than two selected: merge the rest in, one at a time. Every
        // removal shifts the indices above it.
        let mut rest: Vec<usize> = selected.iter().skip(2).copied().collect();
        rest.sort_unstable_by(|a, b| b.cmp(a));
        for index in rest {
            let kept = self.selected().unwrap_or(0);
            if index != kept {
                message = self.merge(kept, index);
            }
        }
        self.selection_changed(Some(message));
    }

    /// Remove the selected boxes.
    fn delete_selected(&self) {
        let mut selected = self.selected.borrow().clone();
        if selected.is_empty() {
            return self.say(tr!("Press the box to remove first."));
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
        self.selection_changed(Some(ids::deleted_line(removed, count)));
    }

    /// A box drawn on the page, selected at once.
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

    /// A press or a drag ended on the picture: select, move, reshape, or
    /// draw a box.
    fn pressed(&self, from: (f64, f64), to: (f64, f64), shift: bool) {
        let moved =
            (from.0 - to.0).abs() >= DRAG_THRESHOLD || (from.1 - to.1).abs() >= DRAG_THRESHOLD;
        let drag = self.drag.take().map(|d| Drag { to, ..d });
        if !moved {
            let hit = box_at(&self.boxes.borrow(), from);
            match (hit, shift) {
                (Some(index), true) => self.extend_selection(index),
                (hit, _) => self.select(hit),
            }
            return;
        }
        match drag.and_then(|d| d.on.map(|on| (d, on))) {
            Some((drag, on)) => {
                let placed = self.boxes.borrow().get(on).map(|b| drag.applied(b));
                if let Some(placed) = placed {
                    self.put_box(on, placed);
                    self.select(Some(on));
                }
            }
            None => {
                let (x, y) = (from.0.min(to.0).max(0.0), from.1.min(to.1).max(0.0));
                let (w, h) = (
                    (from.0 - to.0).abs().max(1.0),
                    (from.1 - to.1).abs().max(1.0),
                );
                self.add_box(x.round(), y.round(), w.round(), h.round());
            }
        }
    }

    /// Draw the boxes over the picture, the selected ones in the accent
    /// colour, each with its letter, and the box that a drag moves where it
    /// goes.
    fn redraw(&self) {
        self.report();
        let _ = (|| -> Result<()> {
            let children = self.overlay.cast::<IPanel>()?.Children()?;
            children.Clear()?;
            let selected = self.selected.borrow().clone();
            let drag = self.drag.get();
            for (index, boxed) in self.boxes.borrow().iter().enumerate() {
                let shown = match drag {
                    Some(d) if d.on == Some(index) => d.applied(boxed),
                    _ => boxed.clone(),
                };
                children.Append(&outline(&shown, selected.contains(&index))?)?;
            }
            Ok(())
        })();
    }

    /// While a command runs, its line shows with the ring and Cancel, and
    /// the buttons that start a command are grey.
    fn show_working(&self, line: &str) {
        self.say(line);
        for button in &self.starters {
            enable(button, false);
        }
        let _ = self
            .show_ink
            .cast::<IControl>()
            .and_then(|c| c.SetIsEnabled(false));
        enable(&self.cancel, true);
        show_if(&self.progress, true);
        show_if(&self.cancel, true);
        let _ = self.progress.SetIsActive(true);
    }

    fn show_done(&self, message: &str) {
        let _ = self.progress.SetIsActive(false);
        show_if(&self.progress, false);
        show_if(&self.cancel, false);
        let _ = self
            .show_ink
            .cast::<IControl>()
            .and_then(|c| c.SetIsEnabled(true));
        for button in &self.starters {
            enable(button, true);
        }
        self.say(message);
    }
}

/// A row's caption: the box's letter, or a question mark, and its place.
fn row_caption(boxed: &LetterBox) -> String {
    format!(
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
    )
}

/// One box drawn on the overlay: its edge, and its letter at its top left.
fn outline(boxed: &LetterBox, selected: bool) -> Result<UIElement> {
    let brush = if selected {
        "{ThemeResource AccentFillColorDefaultBrush}"
    } else {
        "{ThemeResource SystemFillColorCautionBrush}"
    };
    let letter = boxed
        .letter
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('"', "&quot;");
    let border: Border = crate::markup::load(&format!(
        r#"<Border {namespaces} Width="{w}" Height="{h}" BorderBrush="{brush}" BorderThickness="{t}" IsHitTestVisible="False">
  <TextBlock Text="{letter}" Foreground="{brush}" FontSize="12" Margin="2,0,0,0"/>
</Border>"#,
        namespaces = crate::markup::NAMESPACES,
        w = boxed.w.max(1.0),
        h = boxed.h.max(1.0),
        t = if selected { 2 } else { 1 },
    ))?;
    Canvas::SetLeft(&border, boxed.x)?;
    Canvas::SetTop(&border, boxed.y)?;
    border.cast()
}

/// A command of the window, run off the main thread and followed by the
/// shell's tick.
struct Running {
    task: Rc<Command>,
    then: Then,
}

impl crate::long_work::Job for Running {
    fn poll(&mut self, shell: &Shell) -> bool {
        let result = match self.task.poll() {
            Polled::Running => return false,
            Polled::Done(result) => result,
            Polled::Stopped => Err(tr!("the command stopped without a reply").to_string()),
        };
        if let Some(view) = OPEN.with(|o| o.borrow().clone()) {
            view.job.borrow_mut().take();
            if result.is_ok() {
                (self.then)(&view, shell);
            } else {
                // A job that failed wrote no ink: Show Ink follows what is there.
                view.follow_ink();
            }
            view.show_done(match &result {
                Ok(message) | Err(message) => message,
            });
        }
        true
    }

    fn cancel(&mut self, _shell: &Shell) -> bool {
        self.task.cancel();
        false
    }

    fn sheet(&self) -> &'static str {
        ids::BOXES_WINDOW
    }
}

/// Run `job` off the main thread, one at a time, and `then` once it has
/// ended well.
fn run_in_background(
    view: &View,
    shell: &Shell,
    line: &str,
    job: impl FnOnce(&AtomicBool) -> std::result::Result<String, String> + Send + 'static,
    then: impl Fn(&View, &Shell) + 'static,
) {
    if view.job.borrow().is_some() {
        return;
    }
    let task: Rc<Command> = Rc::new(BackgroundTask::start_answering(job));
    *view.job.borrow_mut() = Some(task.clone());
    view.show_working(line);
    shell.follow_job(Box::new(Running {
        task,
        then: Box::new(then),
    }));
}

/// Run one command of the window against the open font, in its style and
/// as this app, as `run_command` runs the command sheet's.
fn runner(
    place: loveletter_format::SessionPlace,
) -> impl Fn(&[String], &AtomicBool) -> std::result::Result<Option<serde_json::Value>, String> {
    move |args, cancelled| command_result(place.run_command(args, false, cancelled, |_| {}))
}

/// Show Ink: write the picture's ink with `boxes ink` off the main thread,
/// then show it; off again, show the picture.
fn show_ink_action(view: &View, shell: &Shell) {
    if !view.wants_ink() {
        return view.follow_ink();
    }
    let Some(picture) = view.typed_picture() else {
        view.follow_ink();
        return view.say(tr!("Open a picture first."));
    };
    let Some(place) = shell.place() else {
        view.follow_ink();
        return view.say(tr!("Open a font first."));
    };
    let out = loveletter_ui_ids::boxes::ink_file(&picture);
    let run = runner(place);
    run_in_background(
        view,
        shell,
        tr!("Lifting the ink\u{2026}"),
        move |cancelled| {
            loveletter_ui_ids::boxes::write_ink(&|args| run(args, cancelled), &picture, &out)
        },
        |view, _| view.follow_ink(),
    );
}

/// Propose Boxes: the text recogniser's boxes, or the boxes of the ink's
/// own shapes.
fn propose(view: &View, shell: &Shell) {
    let Some(picture) = view.typed_picture() else {
        return view.say(tr!("Open a picture first."));
    };
    let Some(place) = shell.place() else {
        return view.say(tr!("Open a font first."));
    };
    let file = boxes_file_of(&picture);
    let letters = view.typed_letters();
    let job_file = file.clone();
    let run = runner(place);
    run_in_background(
        view,
        shell,
        tr!("Reading the letters\u{2026}"),
        move |cancelled| {
            propose_boxes(
                &|args| run(args, cancelled),
                &picture,
                &letters,
                &job_file,
                cancelled,
            )
        },
        move |view, shell| {
            // The reading may have written boxes: show them.
            if let Ok((picture, _)) = read_boxes_file(&file) {
                let _ = view.open_picture(&picture);
            }
            shell.reload_now();
        },
    );
}

/// Import exactly what the boxes say.
fn import(view: &View, shell: &Shell) {
    view.take_letter();
    let Some(picture) = view.typed_picture() else {
        return view.say(tr!("Open a picture first."));
    };
    let Some(place) = shell.place() else {
        return view.say(tr!("Open a font first."));
    };
    let file = boxes_file_of(&picture);
    if let Err(why) = write_boxes_file(&file, &picture, &view.boxes()) {
        return view.say(&why);
    }
    let args = vec![
        "font".to_string(),
        "import-glyphs".to_string(),
        "--annotations".to_string(),
        file.display().to_string(),
    ];
    let run = runner(place);
    run_in_background(
        view,
        shell,
        tr!("Importing\u{2026}"),
        move |cancelled| {
            let Some(reply) = run(&args, cancelled)? else {
                return Ok(ids::font_as_it_was_line());
            };
            let count = reply["imported"].as_array().map_or(0, |a| a.len());
            Ok(trf!("Imported {} letters.", count))
        },
        |_, shell| shell.reload_now(),
    );
}

/// Save Boxes: write the boxes file beside the picture.
fn save(view: &View, _shell: &Shell) {
    view.take_letter();
    let Some(picture) = view.typed_picture() else {
        return view.say(tr!("Open a picture first."));
    };
    let file = boxes_file_of(&picture);
    match write_boxes_file(&file, &picture, &view.boxes()) {
        Ok(()) => view.say(&trf!("Saved {}", file.display())),
        Err(why) => view.say(&why),
    }
}

/// Use Box for Glyph: the selected box becomes the tracing background of
/// the glyph in the field, as `glyph hint --file --box` sets it.
fn use_box(view: &View, shell: &Shell) {
    view.take_letter();
    let Some(picture) = view.typed_picture() else {
        return view.say(tr!("Open a picture first."));
    };
    let Some(name) = view.for_glyph.borrow().clone() else {
        return view.say(tr!(
            "Opened from the editor, this takes the box for that glyph; Import puts letters into the font instead."
        ));
    };
    let Some(index) = view.selected() else {
        return view.say(tr!("Press the box you want first."));
    };
    let Some(boxed) = view.boxes().get(index).cloned() else {
        return;
    };
    let Some(place) = shell.place() else {
        return view.say(tr!("Open a font first."));
    };
    let args = vec![
        "glyph".to_string(),
        "hint".to_string(),
        name.clone(),
        "--file".to_string(),
        picture.display().to_string(),
        "--box".to_string(),
        format!("{},{},{},{}", boxed.x, boxed.y, boxed.w, boxed.h),
    ];
    let run = runner(place);
    run_in_background(
        view,
        shell,
        tr!("Working\u{2026}"),
        move |cancelled| {
            if run(&args, cancelled)?.is_none() {
                return Ok(ids::font_as_it_was_line());
            }
            Ok(trf!("`{}` now traces from that box.", name))
        },
        |_, shell| shell.reload_now(),
    );
}

/// File › Import Letters from a Picture…
pub fn show() {
    show_for_glyph(None);
}

/// Close the window, when it is open; a command that runs is cancelled.
pub fn close() {
    if let Some(view) = OPEN.with(|o| o.borrow_mut().take()) {
        if let Some(task) = view.job.borrow_mut().take() {
            task.cancel();
        }
        let _ = view.window.Close();
    }
}

/// The window, looking for a box for the glyph `name` when the editor opens
/// it (From a Picture…), or for letters to import.
pub fn show_for_glyph(name: Option<&str>) {
    let Some(shell) = Shell::current() else {
        return;
    };
    if !shell.has_font() {
        return shell.set_status(tr!("Open a font first."));
    }
    let view = match OPEN.with(|o| o.borrow().clone()) {
        Some(view) => {
            let _ = view.window.Activate();
            view
        }
        None => match build() {
            Ok(view) => {
                OPEN.with(|o| *o.borrow_mut() = Some(view.clone()));
                view
            }
            Err(e) => {
                return crate::log::line(&format!(
                    "the Import Letters window could not be shown: {e}"
                ));
            }
        },
    };
    *view.for_glyph.borrow_mut() = name.map(ToOwned::to_owned);
    match name {
        Some(name) => view.say(&trf!(
            "Box the letter for `{}` on the picture, then Use Box for Glyph.",
            name
        )),
        None => view.say(tr!(
            "Open a picture, drag a box round a letter, and say what it is."
        )),
    }
}

fn build() -> Result<Rc<View>> {
    let root: Grid = crate::markup::load(&format!(
        r#"<Grid {namespaces} Padding="16" RowSpacing="10">
  <Grid.RowDefinitions>
    <RowDefinition Height="Auto"/>
    <RowDefinition Height="Auto"/>
    <RowDefinition Height="*"/>
    <RowDefinition Height="Auto"/>
  </Grid.RowDefinitions>
  <Grid ColumnSpacing="8">
    <Grid.ColumnDefinitions>
      <ColumnDefinition Width="Auto"/><ColumnDefinition Width="*"/><ColumnDefinition Width="Auto"/><ColumnDefinition Width="Auto"/><ColumnDefinition Width="*"/>
    </Grid.ColumnDefinitions>
    <TextBlock x:Name="PictureCaption" VerticalAlignment="Center"/>
    <TextBox x:Name="Picture" Grid.Column="1"/>
    <Button x:Name="Open" Grid.Column="2"/>
    <TextBlock x:Name="LettersCaption" Grid.Column="3" VerticalAlignment="Center"/>
    <TextBox x:Name="Letters" Grid.Column="4"/>
  </Grid>
  <StackPanel Grid.Row="1" Orientation="Horizontal" Spacing="8">
    <Button x:Name="Propose"/>
    <Button x:Name="Import" Style="{{ThemeResource AccentButtonStyle}}"/>
    <Button x:Name="Save"/>
    <Button x:Name="Use"/>
    <CheckBox x:Name="ShowInk"/>
  </StackPanel>
  <Grid Grid.Row="2" ColumnSpacing="12">
    <Grid.ColumnDefinitions><ColumnDefinition Width="*"/><ColumnDefinition Width="280"/></Grid.ColumnDefinitions>
    <ContentControl x:Name="CanvasHost" HorizontalContentAlignment="Stretch" VerticalContentAlignment="Stretch" IsTabStop="False"/>
    <Grid Grid.Column="1" RowSpacing="8">
      <Grid.RowDefinitions><RowDefinition Height="*"/><RowDefinition Height="Auto"/></Grid.RowDefinitions>
      <ContentControl x:Name="RowsHost" HorizontalContentAlignment="Stretch" VerticalContentAlignment="Stretch" IsTabStop="False"/>
      <StackPanel Grid.Row="1" Spacing="6">
        <TextBlock x:Name="LetterCaption"/>
        <TextBox x:Name="Letter" MaxLength="8"/>
        <TextBlock x:Name="PlaceCaption"/>
        <TextBox x:Name="Place"/>
        <StackPanel Orientation="Horizontal" Spacing="8">
          <Button x:Name="Merge"/>
          <Button x:Name="Delete"/>
        </StackPanel>
      </StackPanel>
    </Grid>
  </Grid>
  <Grid Grid.Row="3" ColumnSpacing="8">
    <Grid.ColumnDefinitions><ColumnDefinition Width="Auto"/><ColumnDefinition Width="*"/><ColumnDefinition Width="Auto"/><ColumnDefinition Width="Auto"/></Grid.ColumnDefinitions>
    <ProgressRing x:Name="Progress" Width="20" Height="20" IsActive="False" Visibility="Collapsed"/>
    <TextBlock x:Name="Status" Grid.Column="1" TextWrapping="Wrap" VerticalAlignment="Center"/>
    <Button x:Name="Cancel" Grid.Column="2" Visibility="Collapsed"/>
    <Button x:Name="Close" Grid.Column="3"/>
  </Grid>
</Grid>"#,
        namespaces = crate::markup::NAMESPACES
    ))?;
    for (name, words) in [
        ("PictureCaption", tr!("Picture")),
        ("LettersCaption", tr!("Letters")),
        ("LetterCaption", tr!("Letter")),
        ("PlaceCaption", tr!("Box at")),
    ] {
        crate::markup::find::<_, TextBlock>(&root, name)?.SetText(words)?;
    }
    let field = |name: &str, id: &str, words: &str, placeholder: &str| -> Result<TextBox> {
        let field: TextBox = crate::markup::find(&root, name)?;
        identify_named(&field, id, words)?;
        if !placeholder.is_empty() {
            field.SetPlaceholderText(placeholder)?;
        }
        Ok(field)
    };
    let picture = field(
        "Picture",
        ids::BOXES_PICTURE,
        tr!("Picture"),
        tr!("a picture, or choose one"),
    )?;
    let letters = field(
        "Letters",
        ids::BOXES_LETTERS,
        tr!("Letters"),
        tr!("the letters, in reading order"),
    )?;
    let letter = field("Letter", ids::BOXES_LETTER, tr!("Letter"), "")?;
    let place = field(
        "Place",
        ids::BOXES_PLACE,
        tr!("Box at"),
        tr!("x,y,w,h of the selected box"),
    )?;
    let button = |name: &str, id: &str, words: &str| -> Result<Button> {
        let button: Button = crate::markup::find(&root, name)?;
        identify_named(&button, id, words)?;
        button
            .cast::<IContentControl>()?
            .SetContent(&PropertyValue::CreateString(words)?)?;
        Ok(button)
    };
    let open = button("Open", ids::BOXES_OPEN, tr!("Open Picture\u{2026}"))?;
    let propose_button = button("Propose", ids::BOXES_ANNOTATE, tr!("Propose Boxes"))?;
    let import_button = button("Import", ids::BOXES_IMPORT, tr!("Import"))?;
    let save_button = button("Save", ids::BOXES_SAVE, tr!("Save Boxes"))?;
    let use_button = button("Use", ids::BOXES_USE, tr!("Use Box for Glyph"))?;
    let merge = button("Merge", ids::BOXES_MERGE, tr!("Merge"))?;
    let delete = button("Delete", ids::BOXES_DELETE, tr!("Delete Box"))?;
    let show_ink: CheckBox = crate::markup::find(&root, "ShowInk")?;
    identify_named(&show_ink, ids::BOXES_SHOW_INK, tr!("Show Ink"))?;
    show_ink
        .cast::<IContentControl>()?
        .SetContent(&PropertyValue::CreateString(tr!("Show Ink"))?)?;
    ToolTipService::SetToolTip(
        &show_ink,
        &PropertyValue::CreateString(tr!(
            "Show the picture's ink as the tracer reads it, without paper, stains or uneven light"
        ))?,
    )?;
    let cancel = button("Cancel", ids::BOXES_CANCEL, tr!("Cancel"))?;
    let close = button("Close", ids::BOXES_CLOSE, tr!("Close"))?;
    let progress: ProgressRing = crate::markup::find(&root, "Progress")?;
    identify_named(&progress, ids::BOXES_PROGRESS, tr!("Working\u{2026}"))?;
    let status: TextBlock = crate::markup::find(&root, "Status")?;
    identify(&status, ids::BOXES_STATUS)?;

    // The picture at its own size, the boxes over it on a canvas of the
    // same size, in a scroller: a picture pixel is a pixel of the window.
    let scroller: ScrollViewer = crate::markup::load(&format!(
        r#"<ScrollViewer {namespaces} HorizontalScrollBarVisibility="Auto" VerticalScrollBarVisibility="Auto" HorizontalScrollMode="Enabled" MinHeight="300">
  <Grid HorizontalAlignment="Left" VerticalAlignment="Top">
    <Image x:Name="Image" Stretch="None" HorizontalAlignment="Left" VerticalAlignment="Top"/>
    <Canvas x:Name="Overlay" Background="Transparent"/>
  </Grid>
</ScrollViewer>"#,
        namespaces = crate::markup::NAMESPACES
    ))?;
    let image: Image = crate::markup::find(&scroller, "Image")?;
    let overlay: Canvas = crate::markup::find(&scroller, "Overlay")?;
    let (canvas, canvas_value) = crate::picture::shown_file(
        ids::BOXES_CANVAS,
        tr!("The picture and its boxes"),
        &scroller.cast::<UIElement>()?,
    )?;
    // The picture takes the keyboard: the arrows move the selected box, a
    // character names it, and Delete removes it.
    canvas.cast::<IUIElement>()?.SetIsTabStop(true)?;
    crate::markup::find::<_, ContentControl>(&root, "CanvasHost")?
        .cast::<IContentControl>()?
        .SetContent(&canvas)?;
    let rows_scroller: UIElement = crate::markup::load(&format!(
        r#"<ScrollViewer {namespaces} VerticalScrollBarVisibility="Auto">
  <StackPanel x:Name="Rows" Spacing="2"/>
</ScrollViewer>"#,
        namespaces = crate::markup::NAMESPACES
    ))?;
    let rows: StackPanel = crate::markup::find(&rows_scroller, "Rows")?;
    let (rows_list, rows_value) =
        crate::picture::list(ids::BOXES_ROWS, tr!("Boxes"), &rows_scroller)?;
    crate::markup::find::<_, ContentControl>(&root, "RowsHost")?
        .cast::<IContentControl>()?
        .SetContent(&rows_list)?;

    let title = tr!("Import Letters from a Picture");
    let window = Window::new()?;
    window.SetTitle(title)?;
    crate::icon::set(&window);
    window.SetContent(&crate::picture::pane(
        ids::BOXES_WINDOW,
        title,
        &root.cast()?,
    )?)?;

    let view = Rc::new(View {
        window: window.clone(),
        picture: picture.clone(),
        letters,
        letter: letter.clone(),
        place: place.clone(),
        status,
        progress,
        cancel: cancel.clone(),
        starters: vec![
            propose_button.clone(),
            import_button.clone(),
            use_button.clone(),
        ],
        show_ink: show_ink.clone(),
        ink: Cell::new(false),
        image,
        overlay: overlay.clone(),
        canvas_value,
        rows,
        rows_value,
        boxes: RefCell::new(Vec::new()),
        shown: RefCell::new(None),
        selected: RefCell::new(Vec::new()),
        previous: Cell::new(None),
        filling: Cell::new(false),
        drag: Cell::new(None),
        job: RefCell::new(None),
        for_glyph: RefCell::new(None),
    });
    view.report();
    view.say(tr!(
        "Open a picture, drag a box round a letter, and say what it is."
    ));

    let act = |f: fn(&View, &Shell)| {
        move || {
            if let (Some(view), Some(shell)) = (OPEN.with(|o| o.borrow().clone()), Shell::current())
            {
                f(&view, &shell);
            }
        }
    };
    for (button, f) in [
        (&propose_button, propose as fn(&View, &Shell)),
        (&import_button, import),
        (&save_button, save),
        (&use_button, use_box),
        (&merge, |view: &View, _: &Shell| view.merge_selected()),
        (&delete, |view: &View, _: &Shell| view.delete_selected()),
    ] {
        let pressed = act(f);
        button
            .cast::<IButtonBase>()?
            .Click(move |_, _| pressed())?
            .forget();
    }
    let pressed = act(show_ink_action);
    show_ink
        .cast::<IButtonBase>()?
        .Click(move |_, _| pressed())?
        .forget();
    // Open: a picture typed in the field opens at once, so that a paste and
    // a test both work; an empty field asks for one with the file picker.
    open.cast::<IButtonBase>()?
        .Click(|_, _| {
            let (Some(view), Some(shell)) = (OPEN.with(|o| o.borrow().clone()), Shell::current())
            else {
                return;
            };
            if let Some(path) = view.typed_picture() {
                if let Err(why) = view.open_picture(&path) {
                    view.say(&why);
                }
                return;
            }
            shell.pick_file(|path| {
                if let Some(view) = OPEN.with(|o| o.borrow().clone())
                    && let Err(why) = view.open_picture(&path)
                {
                    view.say(&why);
                }
            });
        })?
        .forget();
    let typed_letter = act(|view, _| view.take_letter());
    letter.TextChanged(move |_, _| typed_letter())?.forget();
    let typed_place = act(|view, _| view.take_place());
    place.TextChanged(move |_, _| typed_place())?.forget();
    cancel
        .cast::<IButtonBase>()?
        .Click(|_, _| {
            if let Some(view) = OPEN.with(|o| o.borrow().clone())
                && let Some(task) = view.job.borrow().as_ref()
            {
                task.cancel();
                view.say(tr!("Stopping\u{2026}"));
                enable(&view.cancel, false);
            }
        })?
        .forget();
    let closing = window.clone();
    close
        .cast::<IButtonBase>()?
        .Click(move |_, _| {
            let _ = closing.Close();
        })?
        .forget();

    // The pointer on the picture: a press selects the box under it (Shift
    // adds it to the selection), a drag from a box moves it, a drag from
    // its bottom right corner reshapes it, and a drag on the page draws a
    // box.
    let point_of = |args: &PointerRoutedEventArgs, on: &Canvas| -> Option<(f64, f64)> {
        let point = args.GetCurrentPoint(on).ok()?.Position().ok()?;
        Some((f64::from(point.x), f64::from(point.y)))
    };
    let target = overlay.clone();
    overlay
        .cast::<IUIElement>()?
        .PointerPressed(move |_, args| {
            let (Some(view), Some(args)) = (OPEN.with(|o| o.borrow().clone()), args.as_ref())
            else {
                return;
            };
            let Some(from) = point_of(args, &target) else {
                return;
            };
            let boxes = view.boxes.borrow().clone();
            let corner = corner_at(&boxes, from, CORNER_REACH);
            let on = corner.or_else(|| box_at(&boxes, from));
            view.drag.set(Some(Drag {
                from,
                on,
                corner: corner.is_some(),
                to: from,
            }));
            if let Ok(pointer) = args.Pointer() {
                let _ = target
                    .cast::<IUIElement>()
                    .and_then(|e| e.CapturePointer(&pointer));
            }
            let _ = args.SetHandled(true);
        })?
        .forget();
    let target = overlay.clone();
    overlay
        .cast::<IUIElement>()?
        .PointerMoved(move |_, args| {
            let (Some(view), Some(args)) = (OPEN.with(|o| o.borrow().clone()), args.as_ref())
            else {
                return;
            };
            if let (Some(drag), Some(to)) = (view.drag.get(), point_of(args, &target))
                && drag.on.is_some()
            {
                view.drag.set(Some(Drag { to, ..drag }));
                view.redraw();
            }
        })?
        .forget();
    let target = overlay.clone();
    overlay
        .cast::<IUIElement>()?
        .PointerReleased(move |_, args| {
            let (Some(view), Some(args)) = (OPEN.with(|o| o.borrow().clone()), args.as_ref())
            else {
                return;
            };
            let (Some(drag), Some(to)) = (view.drag.get(), point_of(args, &target)) else {
                return;
            };
            let shift = args
                .KeyModifiers()
                .is_ok_and(|m| (m.0 & VirtualKeyModifiers::Shift.0) != 0);
            let _ = target
                .cast::<IUIElement>()
                .and_then(|e| e.ReleasePointerCaptures());
            view.pressed(drag.from, to, shift);
            let _ = args.SetHandled(true);
        })?
        .forget();
    canvas
        .cast::<IUIElement>()?
        .KeyDown(|_, args| {
            let (Some(view), Some(args)) = (OPEN.with(|o| o.borrow().clone()), args.as_ref())
            else {
                return;
            };
            let key = args.Key().unwrap_or(VirtualKey::None);
            let (dx, dy) = match key {
                VirtualKey::Left => (-1.0, 0.0),
                VirtualKey::Right => (1.0, 0.0),
                VirtualKey::Up => (0.0, -1.0),
                VirtualKey::Down => (0.0, 1.0),
                VirtualKey::Delete => {
                    view.delete_selected();
                    let _ = args.SetHandled(true);
                    return;
                }
                _ => return,
            };
            view.nudge(dx, dy);
            let _ = args.SetHandled(true);
        })?
        .forget();
    canvas
        .cast::<IUIElement>()?
        .CharacterReceived(|_, args| {
            let (Some(view), Some(args)) = (OPEN.with(|o| o.borrow().clone()), args.as_ref())
            else {
                return;
            };
            let typed = args
                .Character()
                .ok()
                .and_then(|c| char::from_u32(u32::from(c)))
                .filter(|c| !c.is_control() && !c.is_whitespace());
            if let Some(ch) = typed {
                view.type_letter(ch);
                let _ = args.SetHandled(true);
            }
        })?
        .forget();
    window
        .Closed(|_, _| {
            if let Some(view) = OPEN.with(|o| o.borrow_mut().take())
                && let Some(task) = view.job.borrow_mut().take()
            {
                task.cancel();
            }
        })?
        .forget();
    window.Activate()?;
    if let Ok(element) = picture.cast::<IUIElement>() {
        let _ = element.Focus(FocusState::Programmatic);
    }
    Ok(view)
}
