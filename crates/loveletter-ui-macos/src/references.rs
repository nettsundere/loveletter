//! The Reference Fonts sheet (Font > Reference Fonts…): the fonts installed
//! on the computer that loveletter reads for a default kerning voice, as
//! `kern reference show` reads them. Each line says whether the reference
//! votes or why it is left out. A person marks a reference good or bad by
//! eye (`kern reference mark`), and Use Their Voice keeps the median voice
//! on the font (`kern reference show --set`).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use loveletter_font::kern_reference::ReferenceVerdict;
use loveletter_ui_ids::{self as ids, ReferenceRow};
use loveletter_ui_text::tr;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityListRole, NSAutoresizingMaskOptions, NSBackingStoreType,
    NSButton, NSColor, NSFont, NSProgressIndicator, NSProgressIndicatorStyle, NSScrollView,
    NSTextAlignment, NSTextField, NSView, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{MainThreadMarker, NSPoint, NSRect, NSSize, NSString, ns_string};

const WIDTH: f64 = 640.0;
const HEIGHT: f64 = 480.0;
const MARGIN: f64 = 20.0;
const ROW_HEIGHT: f64 = 22.0;
const BUTTON_WIDTH: f64 = 90.0;
const MARK_BUTTON: f64 = 110.0;
const WIDE_BUTTON: f64 = 140.0;
const BUTTON_HEIGHT: f64 = 32.0;
const SPINNER: f64 = 16.0;

#[derive(Debug, Clone)]
pub struct ReferencesSheet {
    pub window: Retained<NSWindow>,
    summary: Retained<NSTextField>,
    spinner: Retained<NSProgressIndicator>,
    scroll: Retained<NSScrollView>,
    marks: Retained<NSTextField>,
    error: Retained<NSTextField>,
    good: Retained<NSButton>,
    bad: Retained<NSButton>,
    clear: Retained<NSButton>,
    set: Retained<NSButton>,
    rows: Rc<RefCell<Vec<ReferenceRow>>>,
    selected: Rc<RefCell<Option<String>>>,
    can_set: Rc<Cell<bool>>,
    busy: Rc<Cell<bool>>,
}

impl ReferencesSheet {
    /// Build the sheet, reading. Controls send their actions to `target`,
    /// which must respond to `referencesRow:`, `referencesGood:`,
    /// `referencesBad:`, `referencesClear:`, `referencesSet:` and
    /// `referencesClose:`.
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
        window.setTitle(&NSString::from_str(tr!("Reference Fonts")));
        window.setAccessibilityIdentifier(Some(&NSString::from_str(ids::REFERENCES_SHEET)));
        let content = window.contentView();
        let add = |view: &NSView| {
            if let Some(content) = &content {
                content.addSubview(view);
            }
        };

        let summary_y = HEIGHT - MARGIN - ROW_HEIGHT;
        let spinner = NSProgressIndicator::initWithFrame(
            NSProgressIndicator::alloc(mtm),
            NSRect::new(
                NSPoint::new(MARGIN, summary_y + (ROW_HEIGHT - SPINNER) / 2.0),
                NSSize::new(SPINNER, SPINNER),
            ),
        );
        spinner.setStyle(NSProgressIndicatorStyle::Spinning);
        spinner.setIndeterminate(true);
        spinner.setAccessibilityIdentifier(Some(&NSString::from_str(ids::REFERENCES_READING)));
        spinner.setAccessibilityLabel(Some(&NSString::from_str(tr!(
            "Reading the reference fonts\u{2026}"
        ))));
        add(&spinner);
        let summary = NSTextField::labelWithString(ns_string!(""), mtm);
        summary.setFrame(NSRect::new(
            NSPoint::new(MARGIN + SPINNER + 8.0, summary_y),
            NSSize::new(WIDTH - 2.0 * MARGIN - SPINNER - 8.0, ROW_HEIGHT),
        ));
        summary.setAccessibilityIdentifier(Some(&NSString::from_str(ids::REFERENCES_SUMMARY)));
        add(&summary);

        let buttons_y = MARGIN - 6.0;
        let error_y = buttons_y + BUTTON_HEIGHT + 4.0;
        let marks_y = error_y + ROW_HEIGHT;
        let list_bottom = marks_y + ROW_HEIGHT + 6.0;
        let list_top = summary_y - 8.0;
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

        let marks = NSTextField::labelWithString(ns_string!(""), mtm);
        marks.setFrame(NSRect::new(
            NSPoint::new(MARGIN, marks_y),
            NSSize::new(WIDTH - 2.0 * MARGIN, ROW_HEIGHT),
        ));
        marks.setTextColor(Some(&NSColor::secondaryLabelColor()));
        marks.setAccessibilityIdentifier(Some(&NSString::from_str(ids::REFERENCES_MARKS)));
        add(&marks);

        let error = NSTextField::wrappingLabelWithString(ns_string!(""), mtm);
        error.setFrame(NSRect::new(
            NSPoint::new(MARGIN, error_y),
            NSSize::new(WIDTH - 2.0 * MARGIN, ROW_HEIGHT),
        ));
        error.setTextColor(Some(&NSColor::systemRedColor()));
        error.setAccessibilityIdentifier(Some(&NSString::from_str(ids::REFERENCES_ERROR)));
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
        let good = button(
            tr!("Mark Good"),
            sel!(referencesGood:),
            ids::REFERENCES_GOOD,
            MARGIN,
            MARK_BUTTON,
        );
        good.setToolTip(Some(&NSString::from_str(tr!(
            "A good mark lets the reference vote even where the filter left it out"
        ))));
        let bad = button(
            tr!("Mark Bad"),
            sel!(referencesBad:),
            ids::REFERENCES_BAD,
            MARGIN + MARK_BUTTON + 8.0,
            MARK_BUTTON,
        );
        bad.setToolTip(Some(&NSString::from_str(tr!(
            "A bad mark keeps the reference from voting"
        ))));
        let clear = button(
            tr!("Clear Mark"),
            sel!(referencesClear:),
            ids::REFERENCES_CLEAR,
            MARGIN + 2.0 * (MARK_BUTTON + 8.0),
            MARK_BUTTON,
        );
        let close = button(
            tr!("Close"),
            sel!(referencesClose:),
            ids::REFERENCES_CLOSE,
            WIDTH - MARGIN - BUTTON_WIDTH,
            BUTTON_WIDTH,
        );
        close.setKeyEquivalent(ns_string!("\u{1b}"));
        let set = button(
            tr!("Use Their Voice"),
            sel!(referencesSet:),
            ids::REFERENCES_SET,
            WIDTH - MARGIN - BUTTON_WIDTH - 8.0 - WIDE_BUTTON,
            WIDE_BUTTON,
        );
        set.setToolTip(Some(&NSString::from_str(tr!(
            "Keep the median voice of the references that vote on the font"
        ))));

        let sheet = ReferencesSheet {
            window,
            summary,
            spinner,
            scroll,
            marks,
            error,
            good,
            bad,
            clear,
            set,
            rows: Rc::default(),
            selected: Rc::default(),
            can_set: Rc::default(),
            // The spinner is in the window already: the sheet opens reading.
            busy: Rc::new(Cell::new(true)),
        };
        sheet.set_reading(true);
        sheet
    }

    /// Show that the references are being read, or that the reading ended.
    /// The spinner is in the window only while the reading runs.
    pub fn set_reading(&self, reading: bool) {
        if reading {
            if !self.busy.replace(true)
                && let Some(content) = self.window.contentView()
            {
                content.addSubview(&self.spinner);
            }
            // SAFETY: plain message to a progress indicator we own.
            unsafe { self.spinner.startAnimation(None) };
            if self.rows.borrow().is_empty() {
                self.summary.setStringValue(&NSString::from_str(tr!(
                    "Reading the reference fonts\u{2026}"
                )));
            }
        } else {
            // SAFETY: plain message to a progress indicator we own.
            unsafe { self.spinner.stopAnimation(None) };
            self.spinner.removeFromSuperview();
            self.busy.set(false);
        }
        self.enable_buttons();
    }

    /// Show what the reading found: the references, how many vote, and the
    /// marks. `can_set` is whether any reference votes.
    pub fn show(
        &self,
        mtm: MainThreadMarker,
        target: &AnyObject,
        rows: Vec<ReferenceRow>,
        summary: &str,
        marks: &str,
        can_set: bool,
    ) {
        self.summary.setStringValue(&NSString::from_str(summary));
        self.marks.setStringValue(&NSString::from_str(marks));
        self.can_set.set(can_set);
        *self.rows.borrow_mut() = rows;
        self.draw_list(mtm, target);
    }

    /// Draw the list again: after a reading, or to show the chosen row.
    pub fn draw_list(&self, mtm: MainThreadMarker, target: &AnyObject) {
        let rows = self.rows.borrow().clone();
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
        list.setAccessibilityIdentifier(Some(&NSString::from_str(ids::REFERENCES_TABLE)));
        list.setAccessibilityLabel(Some(&NSString::from_str(tr!("Reference Fonts"))));
        let value = NSString::from_str(&ids::references_value(&lines));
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
        let selected = self.selected.borrow().clone();
        if selected
            .as_ref()
            .is_some_and(|file| !rows.iter().any(|r| &r.file == file))
        {
            *self.selected.borrow_mut() = None;
        }
        for (i, row) in rows.iter().enumerate() {
            // SAFETY: the selector is implemented by `target`, which outlives
            // the sheet.
            let button = unsafe {
                NSButton::buttonWithTitle_target_action(
                    &NSString::from_str(&row.line),
                    Some(target),
                    Some(sel!(referencesRow:)),
                    mtm,
                )
            };
            button.setBordered(false);
            button.setAlignment(NSTextAlignment::Left);
            let chosen = selected.as_deref() == Some(row.file.as_str());
            let font = if chosen {
                NSFont::boldSystemFontOfSize(12.0)
            } else {
                NSFont::systemFontOfSize(12.0)
            };
            button.setFont(Some(&font));
            button.setTag(i as isize);
            button.setToolTip(Some(&NSString::from_str(&row.file)));
            button.setFrame(NSRect::new(
                NSPoint::new(4.0, height - (i as f64 + 1.0) * ROW_HEIGHT),
                NSSize::new(width - 8.0, ROW_HEIGHT),
            ));
            button.setAccessibilityIdentifier(Some(&NSString::from_str(&ids::reference_row(i))));
            button.setAccessibilitySelected(chosen);
            list.addSubview(&button);
        }
        self.scroll.setDocumentView(Some(&list));
        self.enable_buttons();
    }

    /// Choose the reference at `index`; returns its row.
    pub fn choose(&self, index: usize) -> Option<ReferenceRow> {
        let row = self.rows.borrow().get(index).cloned()?;
        *self.selected.borrow_mut() = Some(row.file.clone());
        self.enable_buttons();
        Some(row)
    }

    /// The chosen reference's row, if it is still listed.
    pub fn chosen(&self) -> Option<ReferenceRow> {
        let file = self.selected.borrow().clone()?;
        self.rows.borrow().iter().find(|r| r.file == file).cloned()
    }

    /// A mark button acts while a chosen reference would change by it; Use
    /// Their Voice while a reference votes. None acts while the reading runs.
    fn enable_buttons(&self) {
        let idle = !self.busy.get();
        let chosen = self.chosen();
        let would = |verdict| idle && chosen.as_ref().is_some_and(|r| r.would_change(verdict));
        self.good.setEnabled(would(Some(ReferenceVerdict::Good)));
        self.bad.setEnabled(would(Some(ReferenceVerdict::Bad)));
        self.clear.setEnabled(would(None));
        self.set.setEnabled(idle && self.can_set.get());
    }

    /// Show why something was refused, or clear it with "".
    pub fn show_error(&self, text: &str) {
        self.error.setStringValue(&NSString::from_str(text));
    }
}
