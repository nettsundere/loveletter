//! The sheet that Font > Even the Colour shows while loveletter works out
//! each character's fraction of the pen width. It shows what the work is
//! doing and how many of the ideographs are drawn again. Its Cancel button
//! stops the work and leaves the font as it was. The work is `font even`,
//! which measures, sets and writes off the main thread. Once the font is
//! being written, Cancel no longer works, and it turns grey to show that.

use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSBackingStoreType, NSButton, NSTextField, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{MainThreadMarker, NSPoint, NSRect, NSSize, NSString, ns_string};

const WIDTH: f64 = 420.0;
const HEIGHT: f64 = 120.0;
const MARGIN: f64 = 20.0;
const ROW_HEIGHT: f64 = 22.0;
const BUTTON_WIDTH: f64 = 90.0;
const BUTTON_HEIGHT: f64 = 32.0;

/// The sheet window, the line that shows how far the work has got, and Cancel.
/// Font > Balance the Set and Font > Lay Out Stale Han Characters show the
/// same sheet under their own names.
#[derive(Debug, Clone)]
pub struct EvenColourSheet {
    pub window: Retained<NSWindow>,
    progress: Retained<NSTextField>,
    cancel: Retained<NSButton>,
    progress_line: fn(usize, usize) -> String,
}

/// The title and texts of one kind of the sheet: Even the Colour, or
/// Balance the Set.
struct Kind {
    title: &'static str,
    sheet: &'static str,
    progress: &'static str,
    cancel: &'static str,
    cancel_action: objc2::runtime::Sel,
    progress_line: fn(usize, usize) -> String,
}

impl EvenColourSheet {
    /// Build the sheet. Cancel sends `evenColourCancel:` to `target`.
    pub fn new(mtm: MainThreadMarker, target: &AnyObject) -> Self {
        Self::of(
            mtm,
            target,
            Kind {
                title: tr!("Even the Colour"),
                sheet: ids::EVEN_COLOUR_SHEET,
                progress: ids::EVEN_COLOUR_PROGRESS,
                cancel: ids::EVEN_COLOUR_CANCEL,
                cancel_action: sel!(evenColourCancel:),
                progress_line: ids::even_colour_progress_line,
            },
        )
    }

    /// The sheet that Font > Balance the Set shows while `font balance` runs.
    /// Cancel sends `balanceCancel:` to `target`.
    pub fn balance(mtm: MainThreadMarker, target: &AnyObject) -> Self {
        Self::of(
            mtm,
            target,
            Kind {
                title: tr!("Balance the Set"),
                sheet: ids::BALANCE_SHEET,
                progress: ids::BALANCE_PROGRESS,
                cancel: ids::BALANCE_CANCEL,
                cancel_action: sel!(balanceCancel:),
                progress_line: ids::balance_progress_line,
            },
        )
    }

    /// The sheet that Font > Lay Out Stale Han Characters shows while
    /// `glyph compose --stale` runs. Cancel sends `composeStaleCancel:` to
    /// `target`.
    pub fn compose_stale(mtm: MainThreadMarker, target: &AnyObject) -> Self {
        Self::of(
            mtm,
            target,
            Kind {
                title: tr!("Lay Out Stale Han Characters"),
                sheet: ids::COMPOSE_STALE_SHEET,
                progress: ids::COMPOSE_STALE_PROGRESS,
                cancel: ids::COMPOSE_STALE_CANCEL,
                cancel_action: sel!(composeStaleCancel:),
                progress_line: ids::compose_stale_progress_line,
            },
        )
    }

    fn of(mtm: MainThreadMarker, target: &AnyObject, kind: Kind) -> Self {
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
        window.setTitle(&NSString::from_str(kind.title));
        window.setAccessibilityIdentifier(Some(&NSString::from_str(kind.sheet)));

        let progress =
            NSTextField::labelWithString(&NSString::from_str(&(kind.progress_line)(0, 0)), mtm);
        progress.setFrame(NSRect::new(
            NSPoint::new(MARGIN, HEIGHT - MARGIN - ROW_HEIGHT - 8.0),
            NSSize::new(WIDTH - 2.0 * MARGIN, ROW_HEIGHT),
        ));
        progress.setAccessibilityIdentifier(Some(&NSString::from_str(kind.progress)));

        // SAFETY: the selector is implemented by `target`, which outlives the sheet.
        let cancel = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Cancel")),
                Some(target),
                Some(kind.cancel_action),
                mtm,
            )
        };
        cancel.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - BUTTON_WIDTH, MARGIN - 6.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        cancel.setKeyEquivalent(ns_string!("\u{1b}"));
        cancel.setAccessibilityIdentifier(Some(&NSString::from_str(kind.cancel)));

        if let Some(content) = window.contentView() {
            content.addSubview(&progress);
            content.addSubview(&cancel);
        }
        EvenColourSheet {
            window,
            progress,
            cancel,
            progress_line: kind.progress_line,
        }
    }

    /// Show how many of the ideographs are drawn again in this round. Once
    /// the work writes the font, show that instead, and grey out Cancel
    /// rather than offer what it cannot do.
    pub fn show_progress(&self, done: usize, total: usize, writing: bool) {
        let line = if writing {
            ids::writing_font_line()
        } else {
            (self.progress_line)(done, total)
        };
        if self.progress.stringValue().to_string() != line {
            self.progress.setStringValue(&NSString::from_str(&line));
        }
        if writing && self.cancel.isEnabled() {
            self.cancel.setEnabled(false);
        }
    }
}
