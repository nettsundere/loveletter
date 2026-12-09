//! The Notes sheet is how a person steers an agent. In it the person can:
//!
//! - write a note about the open glyph, its selected point, a marked region
//!   of it, or the preview's text;
//! - see every note, open and resolved, oldest first;
//! - choose a note to open its glyph, reopen or delete it, or undo exactly
//!   the change that resolved it.
//!
//! It shows the same notes that `loveletter note list` shows, and offers the
//! same ops.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::rc::Rc;

use loveletter_font::model::NoteTarget;
use loveletter_font::{BackgroundTask, Polled};
use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityListRole, NSAutoresizingMaskOptions, NSBackingStoreType,
    NSButton, NSColor, NSControlStateValueOn, NSFont, NSPopUpButton, NSScrollView, NSTextAlignment,
    NSTextField, NSView, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{MainThreadMarker, NSArray, NSPoint, NSRect, NSSize, NSString, ns_string};

const WIDTH: f64 = 760.0;
const HEIGHT: f64 = 560.0;
const MARGIN: f64 = 20.0;
const ROW_HEIGHT: f64 = 22.0;
const BUTTON_WIDTH: f64 = 90.0;
const WIDE_BUTTON: f64 = 150.0;
const BUTTON_HEIGHT: f64 = 32.0;

/// One note as the list shows it, with what its buttons need.
#[derive(Debug, Clone)]
pub struct NoteRow {
    pub id: u64,
    pub line: String,
    /// The glyph that choosing the row opens, when the note is about a glyph.
    pub glyph: Option<String>,
    /// The history entry that resolved it; `None` while it is open.
    pub resolved_by: Option<u64>,
}

#[derive(Debug, Clone)]
pub struct NotesSheet {
    pub window: Retained<NSWindow>,
    target: Retained<NSPopUpButton>,
    text: Retained<NSTextField>,
    /// A region typed in font units: x, y, width, height.
    region: [Retained<NSTextField>; 4],
    open_only: Retained<NSButton>,
    scroll: Retained<NSScrollView>,
    error: Retained<NSTextField>,
    undo_change: Retained<NSButton>,
    resolve: Retained<NSButton>,
    reopen: Retained<NSButton>,
    delete: Retained<NSButton>,
    /// What the note is about, for each choice in the target popup.
    targets: Rc<RefCell<Vec<NoteTarget>>>,
    rows: Rc<RefCell<Vec<NoteRow>>>,
    selected: Rc<Cell<Option<u64>>>,
    /// The name of each change that resolved a note, once read from the
    /// history; `None` for a change that is no longer in it.
    summaries: Rc<RefCell<BTreeMap<u64, Option<String>>>>,
    /// The names that are being read off the main thread, and the changes
    /// that they belong to.
    reading: Rc<RefCell<Option<Reading>>>,
}

/// The changes whose names are being read, and the read in progress.
type Reading = (
    BTreeSet<u64>,
    BackgroundTask<loveletter_font::Result<BTreeMap<u64, String>>>,
);

impl NotesSheet {
    /// Build the sheet. Controls send their actions to `target`, which must
    /// respond to `notesAdd:`, `notesOpenOnly:`, `notesRow:`,
    /// `notesUndoChange:`, `notesReopen:`, `notesDelete:` and `notesClose:`.
    pub fn new(mtm: MainThreadMarker, target: &AnyObject) -> Self {
        // The caption column follows the captions in the current language.
        let label_width = crate::form::caption_column(
            mtm,
            &[
                tr!("About:"),
                tr!("Height:"),
                tr!("Note:"),
                tr!("Region:"),
                tr!("Width:"),
                tr!("X:"),
                tr!("Y:"),
            ],
            60.0,
        );
        let field_x = MARGIN + label_width + 8.0;
        // SAFETY: standard initialiser; `setReleasedWhenClosed(false)` keeps
        // ownership with our Retained handle instead of AppKit.
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(WIDTH, HEIGHT)),
                NSWindowStyleMask::Titled,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        // SAFETY: see above.
        unsafe { window.setReleasedWhenClosed(false) };
        window.setTitle(&NSString::from_str(tr!("Notes")));
        window.setAccessibilityIdentifier(Some(&NSString::from_str(ids::NOTES_SHEET)));
        let content = window.contentView();
        let add = |view: &NSView| {
            if let Some(content) = &content {
                content.addSubview(view);
            }
        };

        let mut y = HEIGHT - MARGIN - ROW_HEIGHT;
        add(&crate::form::caption(
            mtm,
            tr!("About:"),
            MARGIN,
            y,
            label_width,
            NSTextAlignment::Right,
        ));
        let target_popup = NSPopUpButton::initWithFrame_pullsDown(
            NSPopUpButton::alloc(mtm),
            NSRect::new(
                NSPoint::new(field_x, y - 2.0),
                NSSize::new(WIDTH - field_x - MARGIN, 26.0),
            ),
            false,
        );
        target_popup.setAccessibilityIdentifier(Some(&NSString::from_str(ids::NOTES_TARGET)));
        target_popup.setAccessibilityLabel(Some(&NSString::from_str(
            tr!("About:").trim_end_matches(':'),
        )));
        target_popup.setToolTip(Some(&NSString::from_str(tr!(
            "Shift-drag on the canvas to mark a region for a note"
        ))));
        add(&target_popup);

        // A region by keyboard: four numbers in font units. Mark Region then
        // marks the region on the canvas and offers it in the popup above.
        y -= ROW_HEIGHT + 12.0;
        add(&crate::form::caption(
            mtm,
            tr!("Region:"),
            MARGIN,
            y,
            label_width,
            NSTextAlignment::Right,
        ));
        let region_tip =
            tr!("Type a region in font units, then Mark Region; or Shift-drag on the canvas");
        let mut x_at = field_x;
        let mut region_field = |caption: &str, id: &str| {
            let caption_width = if caption.chars().count() > 3 {
                56.0
            } else {
                20.0
            };
            add(&crate::form::caption(
                mtm,
                caption,
                x_at,
                y,
                caption_width,
                NSTextAlignment::Right,
            ));
            x_at += caption_width + 4.0;
            let f = NSTextField::textFieldWithString(ns_string!(""), mtm);
            f.setFrame(NSRect::new(
                NSPoint::new(x_at, y),
                NSSize::new(64.0, ROW_HEIGHT),
            ));
            f.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
            f.setAccessibilityLabel(Some(&NSString::from_str(caption.trim_end_matches(':'))));
            f.setToolTip(Some(&NSString::from_str(region_tip)));
            add(&f);
            x_at += 64.0 + 10.0;
            f
        };
        let region = [
            region_field(tr!("X:"), ids::NOTES_REGION_X),
            region_field(tr!("Y:"), ids::NOTES_REGION_Y),
            region_field(tr!("Width:"), ids::NOTES_REGION_WIDTH),
            region_field(tr!("Height:"), ids::NOTES_REGION_HEIGHT),
        ];
        // SAFETY: the selector is implemented by `target`, which outlives the sheet.
        let mark_region = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Mark Region")),
                Some(target),
                Some(sel!(notesMarkRegion:)),
                mtm,
            )
        };
        mark_region.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - WIDE_BUTTON, y - 6.0),
            NSSize::new(WIDE_BUTTON, BUTTON_HEIGHT),
        ));
        mark_region.setAccessibilityIdentifier(Some(&NSString::from_str(ids::NOTES_MARK_REGION)));
        mark_region.setToolTip(Some(&NSString::from_str(region_tip)));
        add(&mark_region);

        y -= ROW_HEIGHT + 12.0;
        add(&crate::form::caption(
            mtm,
            tr!("Note:"),
            MARGIN,
            y,
            label_width,
            NSTextAlignment::Right,
        ));
        let text = NSTextField::textFieldWithString(ns_string!(""), mtm);
        text.setFrame(NSRect::new(
            NSPoint::new(field_x, y),
            NSSize::new(WIDTH - field_x - MARGIN - WIDE_BUTTON - 8.0, ROW_HEIGHT),
        ));
        text.setAccessibilityIdentifier(Some(&NSString::from_str(ids::NOTES_TEXT)));
        text.setAccessibilityLabel(Some(&NSString::from_str(
            tr!("Note:").trim_end_matches(':'),
        )));
        add(&text);
        // SAFETY: every selector is implemented by `target`, which outlives the sheet.
        let add_button = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Add Note")),
                Some(target),
                Some(sel!(notesAdd:)),
                mtm,
            )
        };
        add_button.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - WIDE_BUTTON, y - 6.0),
            NSSize::new(WIDE_BUTTON, BUTTON_HEIGHT),
        ));
        add_button.setKeyEquivalent(ns_string!("\r"));
        add_button.setAccessibilityIdentifier(Some(&NSString::from_str(ids::NOTES_ADD)));
        add(&add_button);

        y -= ROW_HEIGHT + 10.0;
        // SAFETY: as above.
        let open_only = unsafe {
            NSButton::checkboxWithTitle_target_action(
                &NSString::from_str(tr!("Open notes only")),
                Some(target),
                Some(sel!(notesOpenOnly:)),
                mtm,
            )
        };
        open_only.setFrame(NSRect::new(
            NSPoint::new(field_x, y),
            NSSize::new(300.0, ROW_HEIGHT),
        ));
        open_only.setAccessibilityIdentifier(Some(&NSString::from_str(ids::NOTES_OPEN_ONLY)));
        add(&open_only);

        let buttons_y = MARGIN - 6.0;
        let error_y = buttons_y + BUTTON_HEIGHT + 4.0;
        let list_bottom = error_y + ROW_HEIGHT + 6.0;
        let list_top = y - 8.0;
        let scroll = NSScrollView::initWithFrame(
            NSScrollView::alloc(mtm),
            NSRect::new(
                NSPoint::new(MARGIN, list_bottom),
                NSSize::new(WIDTH - 2.0 * MARGIN, list_top - list_bottom),
            ),
        );
        scroll.setHasVerticalScroller(true);
        scroll.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        add(&scroll);

        let error = NSTextField::wrappingLabelWithString(ns_string!(""), mtm);
        error.setFrame(NSRect::new(
            NSPoint::new(MARGIN, error_y),
            NSSize::new(WIDTH - 2.0 * MARGIN, ROW_HEIGHT),
        ));
        error.setTextColor(Some(&NSColor::systemRedColor()));
        error.setAccessibilityIdentifier(Some(&NSString::from_str(ids::NOTES_ERROR)));
        add(&error);

        let button = |title: &str, action, id: &str, x: f64, width: f64| {
            // SAFETY: as above.
            let b = unsafe {
                NSButton::buttonWithTitle_target_action(
                    &NSString::from_str(title),
                    Some(target),
                    Some(action),
                    mtm,
                )
            };
            b.setFrame(NSRect::new(
                NSPoint::new(x, buttons_y),
                NSSize::new(width, BUTTON_HEIGHT),
            ));
            b.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
            add(&b);
            b
        };
        let delete = button(
            tr!("Delete Note"),
            sel!(notesDelete:),
            ids::NOTES_DELETE,
            MARGIN,
            WIDE_BUTTON - 20.0,
        );
        let reopen = button(
            tr!("Reopen"),
            sel!(notesReopen:),
            ids::NOTES_REOPEN,
            MARGIN + WIDE_BUTTON - 12.0,
            WIDE_BUTTON - 20.0,
        );
        let undo_change = button(
            tr!("Undo That Change"),
            sel!(notesUndoChange:),
            ids::NOTES_UNDO_CHANGE,
            MARGIN + 2.0 * WIDE_BUTTON - 24.0,
            WIDE_BUTTON + 20.0,
        );
        // After Undo That Change, which ends 466 points in; Close starts at 650.
        let resolve = button(
            tr!("Resolve"),
            sel!(notesResolve:),
            ids::NOTES_RESOLVE,
            MARGIN + 3.0 * WIDE_BUTTON + 4.0,
            WIDE_BUTTON - 20.0,
        );
        resolve.setToolTip(Some(&NSString::from_str(tr!(
            "Mark the chosen note answered by the newest change made since it was written"
        ))));
        let close = button(
            tr!("Close"),
            sel!(notesClose:),
            ids::NOTES_CLOSE,
            WIDTH - MARGIN - BUTTON_WIDTH,
            BUTTON_WIDTH,
        );
        close.setKeyEquivalent(ns_string!("\u{1b}"));
        window.setInitialFirstResponder(Some(&text));

        let sheet = NotesSheet {
            window,
            target: target_popup,
            text,
            region,
            open_only,
            scroll,
            error,
            undo_change,
            resolve,
            reopen,
            delete,
            targets: Rc::default(),
            rows: Rc::default(),
            selected: Rc::default(),
            summaries: Rc::default(),
            reading: Rc::default(),
        };
        sheet.enable_buttons();
        sheet
    }

    /// Offer these targets for a new note, keeping the chosen one when it
    /// is still offered.
    pub fn set_targets(&self, choices: &[(String, NoteTarget)]) {
        let chosen = self.chosen_target();
        self.target.removeAllItems();
        let titles: Vec<Retained<NSString>> =
            choices.iter().map(|(t, _)| NSString::from_str(t)).collect();
        self.target
            .addItemsWithTitles(&NSArray::from_retained_slice(&titles));
        let keep = chosen.and_then(|c| choices.iter().position(|(_, t)| *t == c));
        if let Some(i) = keep {
            self.target.selectItemAtIndex(i as isize);
        }
        self.target.setEnabled(!choices.is_empty());
        *self.targets.borrow_mut() = choices.iter().map(|(_, t)| t.clone()).collect();
    }

    /// Choose `target` in the popup when it is offered.
    pub fn select_target(&self, target: &NoteTarget) {
        let at = self.targets.borrow().iter().position(|t| t == target);
        if let Some(i) = at {
            self.target.selectItemAtIndex(i as isize);
        }
    }

    /// What the new note is about, as the popup currently shows.
    pub fn chosen_target(&self) -> Option<NoteTarget> {
        let i = usize::try_from(self.target.indexOfSelectedItem()).ok()?;
        self.targets.borrow().get(i).cloned()
    }

    /// Show a region (font units) in the region fields.
    pub fn show_region(&self, x: f64, y: f64, width: f64, height: f64) {
        for (field, v) in self.region.iter().zip([x, y, width, height]) {
            field.setStringValue(&NSString::from_str(&ids::tidy_number(v.round())));
        }
    }

    /// The typed region, when all four fields are numbers and the region has
    /// an area.
    pub fn region(&self) -> Option<(f64, f64, f64, f64)> {
        let mut v = [0.0; 4];
        for (slot, field) in v.iter_mut().zip(self.region.iter()) {
            *slot = field.stringValue().to_string().trim().parse::<f64>().ok()?;
        }
        let [x, y, width, height] = v;
        (v.iter().all(|n| n.is_finite()) && width > 0.0 && height > 0.0)
            .then_some((x, y, width, height))
    }

    /// Choose the note with this id, when it is listed.
    pub fn choose_id(&self, id: u64) {
        if self.rows.borrow().iter().any(|r| r.id == id) {
            self.selected.set(Some(id));
            self.enable_buttons();
        }
    }

    pub fn text(&self) -> String {
        self.text.stringValue().to_string()
    }

    pub fn clear_text(&self) {
        self.text.setStringValue(ns_string!(""));
    }

    pub fn open_only(&self) -> bool {
        self.open_only.state() == NSControlStateValueOn
    }

    /// Show `rows`, one pressable line each, and set the whole list as the
    /// accessible value of the table. The chosen note stays chosen while it
    /// is listed.
    pub fn set_rows(&self, mtm: MainThreadMarker, target: &AnyObject, rows: Vec<NoteRow>) {
        let width = self.scroll.contentSize().width;
        let lines: Vec<String> = rows.iter().map(|r| r.line.clone()).collect();
        let height = (lines.len().max(1) as f64 * ROW_HEIGHT).max(self.scroll.contentSize().height);
        let list = NSView::initWithFrame(
            NSView::alloc(mtm),
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, height)),
        );
        list.setAccessibilityElement(true);
        // SAFETY: constant role string exported by AppKit.
        list.setAccessibilityRole(Some(unsafe { NSAccessibilityListRole }));
        list.setAccessibilityIdentifier(Some(&NSString::from_str(ids::NOTES_TABLE)));
        list.setAccessibilityLabel(Some(&NSString::from_str(tr!("Notes"))));
        let value = NSString::from_str(&ids::notes_value(&lines));
        // SAFETY: an NSString is a valid accessibility value.
        unsafe { list.setAccessibilityValue(Some(&value)) };
        if lines.is_empty() {
            let nothing =
                NSTextField::labelWithString(&NSString::from_str(&ids::notes_value(&lines)), mtm);
            nothing.setFrame(NSRect::new(
                NSPoint::new(4.0, height - ROW_HEIGHT),
                NSSize::new(width - 8.0, ROW_HEIGHT),
            ));
            nothing.setTextColor(Some(&NSColor::secondaryLabelColor()));
            list.addSubview(&nothing);
        }
        if self
            .selected
            .get()
            .is_some_and(|id| !rows.iter().any(|r| r.id == id))
        {
            self.selected.set(None);
        }
        for (i, row) in rows.iter().enumerate() {
            // SAFETY: the selector is implemented by `target`, which outlives the sheet.
            let button = unsafe {
                NSButton::buttonWithTitle_target_action(
                    &NSString::from_str(&row.line),
                    Some(target),
                    Some(sel!(notesRow:)),
                    mtm,
                )
            };
            button.setBordered(false);
            button.setAlignment(NSTextAlignment::Left);
            let chosen = self.selected.get() == Some(row.id);
            let font = if chosen {
                NSFont::boldSystemFontOfSize(12.0)
            } else {
                NSFont::systemFontOfSize(12.0)
            };
            button.setFont(Some(&font));
            button.setTag(i as isize);
            button.setFrame(NSRect::new(
                NSPoint::new(4.0, height - (i as f64 + 1.0) * ROW_HEIGHT),
                NSSize::new(width - 8.0, ROW_HEIGHT),
            ));
            if row.glyph.is_some() {
                button.setToolTip(Some(&NSString::from_str(tr!(
                    "Open this note's glyph in the editor"
                ))));
            }
            button.setAccessibilityIdentifier(Some(&NSString::from_str(&ids::notes_row(i))));
            button.setAccessibilitySelected(chosen);
            list.addSubview(&button);
        }
        *self.rows.borrow_mut() = rows;
        self.scroll.setDocumentView(Some(&list));
        self.enable_buttons();
    }

    /// Choose the row at `index`; returns it.
    pub fn choose(&self, index: usize) -> Option<NoteRow> {
        let row = self.rows.borrow().get(index).cloned()?;
        self.selected.set(Some(row.id));
        self.enable_buttons();
        Some(row)
    }

    /// The chosen note's row, if it is still listed.
    pub fn chosen(&self) -> Option<NoteRow> {
        let id = self.selected.get()?;
        self.rows.borrow().iter().find(|r| r.id == id).cloned()
    }

    /// Reopen and Undo That Change apply to a resolved note, Delete to any.
    fn enable_buttons(&self) {
        let chosen = self.chosen();
        let resolved = chosen.as_ref().is_some_and(|r| r.resolved_by.is_some());
        self.delete.setEnabled(chosen.is_some());
        self.reopen.setEnabled(resolved);
        self.undo_change.setEnabled(resolved);
        self.resolve.setEnabled(chosen.is_some() && !resolved);
    }

    /// The name of change `by`: `None` while it is still being read,
    /// `Some(None)` when it is no longer in the history.
    pub fn summary(&self, by: u64) -> Option<Option<String>> {
        self.summaries.borrow().get(&by).cloned()
    }

    /// Read the names of the changes in `wanted` that are not read yet, from
    /// the history beside `root`. The read runs off the main thread, because
    /// the history of a long-lived font can reach a gigabyte. Meanwhile the
    /// list says that it is reading them, and [`Self::poll_summaries`] fills
    /// them in.
    pub fn read_summaries(&self, root: PathBuf, wanted: BTreeSet<u64>) {
        let known = self.summaries.borrow();
        let reading = self.reading.borrow();
        let unread: BTreeSet<u64> = wanted
            .into_iter()
            .filter(|id| !known.contains_key(id))
            .filter(|id| {
                !reading
                    .as_ref()
                    .is_some_and(|(asked, _)| asked.contains(id))
            })
            .collect();
        drop((known, reading));
        if unread.is_empty() {
            return;
        }
        // The changes that an earlier read was asked for are asked for again,
        // with the rest.
        let asked: BTreeSet<u64> = match self.reading.borrow_mut().take() {
            Some((earlier, task)) => {
                task.cancel();
                earlier.into_iter().chain(unread).collect()
            }
            None => unread,
        };
        let ids = asked.clone();
        let task =
            BackgroundTask::start(move |_| loveletter_font::notes::change_summaries(&root, &ids));
        *self.reading.borrow_mut() = Some((asked, task));
    }

    /// Runs on each tick. Returns `Some` once the names arrive. If the history
    /// could not be read, it holds that error, and the list shows those
    /// changes as no longer in the history. The list is then set again.
    pub fn poll_summaries(&self) -> Option<loveletter_font::Result<()>> {
        let polled = self
            .reading
            .borrow()
            .as_ref()
            .map(|(_, task)| task.poll())?;
        let read = match polled {
            Polled::Running => return None,
            Polled::Done(read) => read,
            Polled::Stopped => Ok(BTreeMap::new()),
        };
        let (asked, _) = self.reading.borrow_mut().take()?;
        let mut known = self.summaries.borrow_mut();
        let found = read.as_ref().ok();
        for id in asked {
            known.insert(id, found.and_then(|f| f.get(&id).cloned()));
        }
        Some(read.map(|_| ()))
    }

    /// Stop reading the names: the sheet is closing.
    pub fn stop(&self) {
        if let Some((_, task)) = self.reading.borrow_mut().take() {
            task.cancel();
        }
    }

    /// Show why something was refused, or clear it with "".
    pub fn show_error(&self, text: &str) {
        self.error.setStringValue(&NSString::from_str(text));
    }
}
