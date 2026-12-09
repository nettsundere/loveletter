//! The sheet that Font > Natural Variation shows while loveletter draws the
//! variants. It shows what the work is doing and how many variants are done
//! out of how many. Cancel stops the work and leaves the font as it was. The
//! work is `font variants on`, run off the main thread.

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

/// The sheet window and the line that shows how far the drawing got.
#[derive(Debug, Clone)]
pub struct VariationSheet {
    pub window: Retained<NSWindow>,
    progress: Retained<NSTextField>,
}

impl VariationSheet {
    /// Build the sheet. Cancel sends `naturalVariationCancel:` to `target`.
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
        window.setTitle(&NSString::from_str(tr!("Natural Variation")));
        window.setAccessibilityIdentifier(Some(&NSString::from_str(ids::NATURAL_VARIATION_SHEET)));

        let progress = NSTextField::labelWithString(
            &NSString::from_str(&ids::variation_progress_line(0, 0)),
            mtm,
        );
        progress.setFrame(NSRect::new(
            NSPoint::new(MARGIN, HEIGHT - MARGIN - ROW_HEIGHT - 8.0),
            NSSize::new(WIDTH - 2.0 * MARGIN, ROW_HEIGHT),
        ));
        progress
            .setAccessibilityIdentifier(Some(&NSString::from_str(ids::NATURAL_VARIATION_PROGRESS)));

        // SAFETY: the selector is implemented by `target`, which outlives the sheet.
        let cancel = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Cancel")),
                Some(target),
                Some(sel!(naturalVariationCancel:)),
                mtm,
            )
        };
        cancel.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - BUTTON_WIDTH, MARGIN - 6.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        cancel.setKeyEquivalent(ns_string!("\u{1b}"));
        cancel.setAccessibilityIdentifier(Some(&NSString::from_str(ids::NATURAL_VARIATION_CANCEL)));

        if let Some(content) = window.contentView() {
            content.addSubview(&progress);
            content.addSubview(&cancel);
        }
        VariationSheet { window, progress }
    }

    /// Say how many variants are drawn of how many.
    pub fn show_progress(&self, drawn: usize, total: usize) {
        self.progress
            .setStringValue(&NSString::from_str(&ids::variation_progress_line(
                drawn, total,
            )));
    }
}
