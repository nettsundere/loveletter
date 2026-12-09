//! The sheet that Font > Auto Kern (and Auto Kern from Words) shows while
//! loveletter works out the pairs. It shows what the work is doing, a bar
//! that moves while the work runs, and Cancel, which leaves the font as it
//! was. The work is `kern auto` (or `kern auto --words`). It is computed and
//! written off the main thread, so the window stays responsive on a font of
//! hundreds of ideographs. Once the font is being written, Cancel no longer
//! works, and it turns grey to show that.

use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSBackingStoreType, NSButton, NSProgressIndicator, NSProgressIndicatorStyle,
    NSTextField, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{MainThreadMarker, NSPoint, NSRect, NSSize, NSString, ns_string};

const WIDTH: f64 = 420.0;
const HEIGHT: f64 = 130.0;
const MARGIN: f64 = 20.0;
const ROW_HEIGHT: f64 = 22.0;
const BAR_HEIGHT: f64 = 20.0;
const BUTTON_WIDTH: f64 = 90.0;
const BUTTON_HEIGHT: f64 = 32.0;

/// The sheet window, the line that shows what the work is doing, and Cancel.
#[derive(Debug, Clone)]
pub struct AutoKernSheet {
    pub window: Retained<NSWindow>,
    progress: Retained<NSTextField>,
    cancel: Retained<NSButton>,
}

impl AutoKernSheet {
    /// Build the sheet under the name of the menu item that opened it
    /// (Auto Kern, or Auto Kern from Words: the same work, the same sheet).
    /// Cancel sends `autoKernCancel:` to `target`.
    pub fn titled(mtm: MainThreadMarker, target: &AnyObject, title: &str) -> Self {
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
        window.setTitle(&NSString::from_str(title));
        window.setAccessibilityIdentifier(Some(&NSString::from_str(ids::AUTO_KERN_SHEET)));

        let progress = NSTextField::labelWithString(
            &NSString::from_str(&ids::auto_kern_progress_line(false)),
            mtm,
        );
        progress.setFrame(NSRect::new(
            NSPoint::new(MARGIN, HEIGHT - MARGIN - ROW_HEIGHT - 4.0),
            NSSize::new(WIDTH - 2.0 * MARGIN, ROW_HEIGHT),
        ));
        progress.setAccessibilityIdentifier(Some(&NSString::from_str(ids::AUTO_KERN_PROGRESS)));

        // The app does not know how far the work has got, so the bar shows
        // only that the work is running (and that the app has not hung).
        let bar = NSProgressIndicator::initWithFrame(
            NSProgressIndicator::alloc(mtm),
            NSRect::new(
                NSPoint::new(MARGIN, HEIGHT - MARGIN - ROW_HEIGHT - BAR_HEIGHT - 8.0),
                NSSize::new(WIDTH - 2.0 * MARGIN, BAR_HEIGHT),
            ),
        );
        bar.setStyle(NSProgressIndicatorStyle::Bar);
        bar.setIndeterminate(true);
        bar.setAccessibilityLabel(Some(&NSString::from_str(title)));
        // SAFETY: plain message to a progress indicator we own.
        unsafe { bar.startAnimation(None) };

        // SAFETY: the selector is implemented by `target`, which outlives the sheet.
        let cancel = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Cancel")),
                Some(target),
                Some(sel!(autoKernCancel:)),
                mtm,
            )
        };
        cancel.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - BUTTON_WIDTH, MARGIN - 6.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        cancel.setKeyEquivalent(ns_string!("\u{1b}"));
        cancel.setAccessibilityIdentifier(Some(&NSString::from_str(ids::AUTO_KERN_CANCEL)));

        if let Some(content) = window.contentView() {
            content.addSubview(&progress);
            content.addSubview(&bar);
            content.addSubview(&cancel);
        }
        AutoKernSheet {
            window,
            progress,
            cancel,
        }
    }

    /// Show what the work is doing. Once the work writes the font, Cancel can
    /// no longer stop it, so Cancel turns grey rather than offer what it
    /// cannot do.
    pub fn show_progress(&self, writing: bool) {
        let line = ids::auto_kern_progress_line(writing);
        if self.progress.stringValue().to_string() != line {
            self.progress.setStringValue(&NSString::from_str(&line));
        }
        if writing && self.cancel.isEnabled() {
            self.cancel.setEnabled(false);
        }
    }
}
