//! The History sheet (Edit > History…): the font's changes, newest first, as
//! `loveletter history` lists them, with who made each one. A person who
//! watches an agent work sees here what it did, and can take back any one
//! change by itself (`loveletter undo --id`), not only the latest.
//!
//! Each row ends with the time of its change, in a column of its own at the
//! right edge. A long line is cut short before that column, so the time
//! always shows.
//!
//! Above the list, Since and Until cut it to a stretch of days, as `history
//! --since` and `--until` do. A date field of the Mac always holds a date,
//! so a check box before each field says whether its date cuts the list.
//! VoiceOver reads each field by the name of its check box, and the check
//! box names the field as the control that it turns on.
//!
//! The list shows the newest changes of the stretch. When the stretch holds
//! more, a line under the list says how many.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use loveletter_font::date_bound::{Bound, Edge, day_bound_at};
use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityListRole, NSAutoresizingMaskOptions, NSBackingStoreType,
    NSButton, NSColor, NSControlStateValueOn, NSDatePicker, NSDatePickerElementFlags,
    NSDatePickerStyle, NSFont, NSLineBreakMode, NSScrollView, NSTextAlignment, NSTextField, NSView,
    NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{
    MainThreadMarker, NSArray, NSDate, NSPoint, NSRect, NSSize, NSString, ns_string,
};

const WIDTH: f64 = 640.0;
const HEIGHT: f64 = 480.0;
const MARGIN: f64 = 20.0;
const ROW_HEIGHT: f64 = 22.0;
const BUTTON_WIDTH: f64 = 90.0;
const WIDE_BUTTON: f64 = 220.0;
/// The room between a row's line and the time of its change.
const COLUMN_GAP: f64 = 12.0;
/// The row of the Since and Until dates above the list.
const DATES_HEIGHT: f64 = 24.0;
const CHECK_WIDTH: f64 = 70.0;
const DATE_WIDTH: f64 = 120.0;
const BUTTON_HEIGHT: f64 = 32.0;
/// The line under the list that says how many changes the list leaves out.
const COUNT_HEIGHT: f64 = 16.0;

/// How many changes the sheet lists, newest first, as `history` does by
/// default.
pub const LISTED: usize = 50;

/// One change as the list shows it.
#[derive(Debug, Clone)]
pub struct HistoryRow {
    pub id: u64,
    pub line: String,
    /// When the change was made, in seconds since 1970, as `history` gives
    /// it in `at`.
    pub at: u64,
    /// Whether the change is in effect; an undone one waits for Redo.
    pub applied: bool,
}

#[derive(Debug, Clone)]
pub struct HistorySheet {
    pub window: Retained<NSWindow>,
    scroll: Retained<NSScrollView>,
    count: Retained<NSTextField>,
    error: Retained<NSTextField>,
    undo: Retained<NSButton>,
    since_on: Retained<NSButton>,
    since: Retained<NSDatePicker>,
    until_on: Retained<NSButton>,
    until: Retained<NSDatePicker>,
    rows: Rc<RefCell<Vec<HistoryRow>>>,
    selected: Rc<Cell<Option<u64>>>,
}

impl HistorySheet {
    /// Build the sheet. Controls send their actions to `target`, which must
    /// respond to `historyRow:`, `historyDates:`, `historyUndo:` and
    /// `historyClose:`.
    pub fn new(mtm: MainThreadMarker, target: &AnyObject) -> Self {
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
        window.setTitle(&NSString::from_str(tr!("History")));
        window.setAccessibilityIdentifier(Some(&NSString::from_str(ids::HISTORY_SHEET)));
        let content = window.contentView();
        let add = |view: &NSView| {
            if let Some(content) = &content {
                content.addSubview(view);
            }
        };

        let buttons_y = MARGIN - 6.0;
        let error_y = buttons_y + BUTTON_HEIGHT + 4.0;
        let count_y = error_y + ROW_HEIGHT + 2.0;
        let list_bottom = count_y + COUNT_HEIGHT + 6.0;
        let dates_y = HEIGHT - MARGIN - DATES_HEIGHT;
        let list_top = dates_y - 8.0;
        // One date of the two: the check box that turns it on, then its
        // field, which is greyed out until the box is checked.
        let date = |title: &str, on_id: &str, id: &str, help: &str, x: f64| {
            // SAFETY: the selector is implemented by `target`, which
            // outlives the sheet.
            let on = unsafe {
                NSButton::checkboxWithTitle_target_action(
                    &NSString::from_str(title),
                    Some(target),
                    Some(sel!(historyDates:)),
                    mtm,
                )
            };
            on.setFrame(NSRect::new(
                NSPoint::new(x, dates_y),
                NSSize::new(CHECK_WIDTH, DATES_HEIGHT),
            ));
            on.setAccessibilityIdentifier(Some(&NSString::from_str(on_id)));
            on.setToolTip(Some(&NSString::from_str(help)));
            on.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinYMargin);
            add(&on);
            let field = NSDatePicker::initWithFrame(
                NSDatePicker::alloc(mtm),
                NSRect::new(
                    NSPoint::new(x + CHECK_WIDTH, dates_y),
                    NSSize::new(DATE_WIDTH, DATES_HEIGHT),
                ),
            );
            field.setDatePickerStyle(NSDatePickerStyle::TextFieldAndStepper);
            field.setDatePickerElements(NSDatePickerElementFlags::YearMonthDay);
            field.setDateValue(&NSDate::now());
            field.setEnabled(false);
            // SAFETY: the selector is implemented by `target`, which
            // outlives the sheet.
            unsafe {
                field.setTarget(Some(target));
                field.setAction(Some(sel!(historyDates:)));
            }
            field.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
            field.setAccessibilityLabel(Some(&NSString::from_str(title)));
            field.setToolTip(Some(&NSString::from_str(help)));
            field.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinYMargin);
            add(&field);
            // The check box turns the field on: VoiceOver offers the field
            // from the check box as the element that it is linked to.
            let linked = NSArray::from_slice(&[&*field as &AnyObject]);
            // SAFETY: the array holds a view, which is an accessibility
            // element, as the attribute expects.
            unsafe { on.setAccessibilityLinkedUIElements(Some(&linked)) };
            (on, field)
        };
        let (since_on, since) = date(
            tr!("Since"),
            ids::HISTORY_SINCE_ON,
            ids::HISTORY_SINCE,
            tr!("List only the changes made on this day or later"),
            MARGIN,
        );
        let (until_on, until) = date(
            tr!("Until"),
            ids::HISTORY_UNTIL_ON,
            ids::HISTORY_UNTIL,
            tr!("List only the changes made on this day or earlier"),
            MARGIN + CHECK_WIDTH + DATE_WIDTH + 24.0,
        );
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

        let count = NSTextField::labelWithString(ns_string!(""), mtm);
        count.setFrame(NSRect::new(
            NSPoint::new(MARGIN, count_y),
            NSSize::new(WIDTH - 2.0 * MARGIN, COUNT_HEIGHT),
        ));
        count.setFont(Some(&NSFont::systemFontOfSize(
            NSFont::smallSystemFontSize(),
        )));
        count.setTextColor(Some(&NSColor::secondaryLabelColor()));
        count.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
        count.setAccessibilityIdentifier(Some(&NSString::from_str(ids::HISTORY_COUNT)));
        count.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
        count.setHidden(true);
        add(&count);

        let error = NSTextField::wrappingLabelWithString(ns_string!(""), mtm);
        error.setFrame(NSRect::new(
            NSPoint::new(MARGIN, error_y),
            NSSize::new(WIDTH - 2.0 * MARGIN, ROW_HEIGHT),
        ));
        error.setTextColor(Some(&NSColor::systemRedColor()));
        error.setAccessibilityIdentifier(Some(&NSString::from_str(ids::HISTORY_ERROR)));
        add(&error);

        let button = |title: &str, action, id: &str, x: f64, width: f64| {
            // SAFETY: the selector is implemented by `target`, which outlives
            // the sheet.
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
        let undo = button(
            tr!("Undo Back to This Change"),
            sel!(historyUndo:),
            ids::HISTORY_UNDO,
            MARGIN,
            WIDE_BUTTON,
        );
        undo.setToolTip(Some(&NSString::from_str(tr!(
            "Undo this change and every change after it"
        ))));
        let close = button(
            tr!("Close"),
            sel!(historyClose:),
            ids::HISTORY_CLOSE,
            WIDTH - MARGIN - BUTTON_WIDTH,
            BUTTON_WIDTH,
        );
        close.setKeyEquivalent(ns_string!("\u{1b}"));

        let sheet = HistorySheet {
            window,
            scroll,
            count,
            error,
            undo,
            since_on,
            since,
            until_on,
            until,
            rows: Rc::default(),
            selected: Rc::default(),
        };
        sheet.enable_buttons();
        sheet
    }

    /// A check box or a date changed: a date field takes a date only while
    /// its check box is on.
    pub fn follow_dates(&self) {
        self.since
            .setEnabled(self.since_on.state() == NSControlStateValueOn);
        self.until
            .setEnabled(self.until_on.state() == NSControlStateValueOn);
    }

    /// The stretch of days that the list is cut to: the first second of
    /// the Since day and the last second of the Until day, as `history
    /// --since` and `--until` read a date. A date whose check box is off
    /// cuts nothing.
    pub fn bounds(&self) -> (Option<Bound>, Option<Bound>) {
        let bound = |on: &NSButton, field: &NSDatePicker, edge| {
            // The field holds an instant within the day that it shows. A
            // count of seconds since 1970 fits a whole number.
            (on.state() == NSControlStateValueOn)
                .then(|| field.dateValue().timeIntervalSince1970().floor() as i64)
                .and_then(|instant| day_bound_at(instant, edge))
        };
        (
            bound(&self.since_on, &self.since, Edge::First),
            bound(&self.until_on, &self.until, Edge::Last),
        )
    }

    /// Show `rows`, newest first, keeping the chosen change while it is
    /// still listed. `cut` says that a date cuts the list, so an empty list
    /// says that the dates left nothing. `in_range` is how many changes the
    /// stretch holds, as `history` says it: when the list shows fewer, the
    /// line under it says so.
    pub fn set_rows(
        &self,
        mtm: MainThreadMarker,
        target: &AnyObject,
        rows: Vec<HistoryRow>,
        cut: bool,
        in_range: usize,
    ) {
        let count = ids::history_count_line(rows.len(), in_range, crate::when::count);
        self.count.setStringValue(&NSString::from_str(&count));
        self.count.setHidden(count.is_empty());
        // A long line that is cut short shows whole in the tooltip.
        self.count.setToolTip(
            (!count.is_empty())
                .then(|| NSString::from_str(&count))
                .as_deref(),
        );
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
        list.setAccessibilityIdentifier(Some(&NSString::from_str(ids::HISTORY_TABLE)));
        list.setAccessibilityLabel(Some(&NSString::from_str(tr!("History"))));
        let value = NSString::from_str(&ids::history_value_between(&lines, cut));
        // SAFETY: an NSString is a valid accessibility value.
        unsafe { list.setAccessibilityValue(Some(&value)) };
        if lines.is_empty() {
            let nothing = NSTextField::wrappingLabelWithString(&value, mtm);
            nothing.setFrame(NSRect::new(
                NSPoint::new(4.0, height - 2.0 * ROW_HEIGHT),
                NSSize::new(width - 8.0, 2.0 * ROW_HEIGHT),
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
        // The column of times is as wide as the widest time in it, so that a
        // list of today's changes leaves the lines nearly the whole row.
        let times: Vec<Retained<NSTextField>> = rows
            .iter()
            .enumerate()
            .map(|(i, row)| {
                let time = NSTextField::labelWithString(
                    &NSString::from_str(&crate::when::short(row.at)),
                    mtm,
                );
                time.setFont(Some(&NSFont::systemFontOfSize(12.0)));
                time.setTextColor(Some(&NSColor::secondaryLabelColor()));
                time.setAlignment(NSTextAlignment::Right);
                time.setToolTip(Some(&crate::when::full(row.at)));
                time.setAccessibilityIdentifier(Some(&NSString::from_str(&ids::history_when(i))));
                time.setAccessibilityHelp(Some(&crate::when::full(row.at)));
                time.sizeToFit();
                time
            })
            .collect();
        let time_width = times
            .iter()
            .map(|time| time.frame().size.width.ceil())
            .fold(0.0, f64::max);
        let line_width = (width - 8.0 - time_width - COLUMN_GAP).max(0.0);
        for (i, row) in rows.iter().enumerate() {
            // SAFETY: the selector is implemented by `target`, which outlives
            // the sheet.
            let button = unsafe {
                NSButton::buttonWithTitle_target_action(
                    &NSString::from_str(&row.line),
                    Some(target),
                    Some(sel!(historyRow:)),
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
            if let Some(cell) = button.cell() {
                cell.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
            }
            let y = height - (i as f64 + 1.0) * ROW_HEIGHT;
            button.setFrame(NSRect::new(
                NSPoint::new(4.0, y),
                NSSize::new(line_width, ROW_HEIGHT),
            ));
            button.setAccessibilityIdentifier(Some(&NSString::from_str(&ids::history_row(i))));
            button.setAccessibilitySelected(chosen);
            list.addSubview(&button);
            if let Some(time) = times.get(i) {
                // VoiceOver reads the time with the row, in the words of
                // the system's formatter.
                button.setAccessibilityLabel(Some(&NSString::from_str(&ids::history_row_heard(
                    &row.line,
                    &time.stringValue().to_string(),
                ))));
                // A long line that is cut short shows whole in the tooltip.
                button.setToolTip(Some(&NSString::from_str(&row.line)));
                let text_height = time.frame().size.height;
                time.setFrame(NSRect::new(
                    NSPoint::new(
                        width - 4.0 - time_width,
                        y + ((ROW_HEIGHT - text_height) / 2.0).floor(),
                    ),
                    NSSize::new(time_width, text_height),
                ));
                list.addSubview(time);
            }
        }
        *self.rows.borrow_mut() = rows;
        self.scroll.setDocumentView(Some(&list));
        self.enable_buttons();
    }

    /// Choose the change at `index`; returns its row.
    pub fn choose(&self, index: usize) -> Option<HistoryRow> {
        let row = self.rows.borrow().get(index).cloned()?;
        self.selected.set(Some(row.id));
        self.enable_buttons();
        Some(row)
    }

    /// The chosen change's row, if it is still listed.
    pub fn chosen(&self) -> Option<HistoryRow> {
        let id = self.selected.get()?;
        self.rows.borrow().iter().find(|r| r.id == id).cloned()
    }

    /// The changes in effect from the newest down to the chosen one,
    /// newest first: what Undo Back to This Change takes back, as `undo
    /// --id` takes them.
    pub fn back_to_chosen(&self) -> Vec<u64> {
        let Some(chosen) = self.chosen().filter(|r| r.applied) else {
            return Vec::new();
        };
        self.rows
            .borrow()
            .iter()
            .filter(|r| r.applied && r.id >= chosen.id)
            .map(|r| r.id)
            .collect()
    }

    /// Undo Back to This Change acts on a chosen change that is in effect.
    fn enable_buttons(&self) {
        self.undo
            .setEnabled(self.chosen().is_some_and(|r| r.applied));
    }

    /// Show why something was refused, or clear it with "".
    pub fn show_error(&self, text: &str) {
        self.error.setStringValue(&NSString::from_str(text));
    }
}
