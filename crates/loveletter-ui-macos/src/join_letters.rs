//! The sheet that Font > Join Letters shows while the letters join, or stop
//! joining. It shows what the work is doing, a bar that moves while the work
//! runs, and Cancel, which leaves the font as it was. The work is
//! `font join on|off`, plus the joining of letters in the family's other
//! styles. It runs off the main thread. Once the font is being written,
//! Cancel no longer has an effect, and it turns grey to show that.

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

/// The sheet window, the line that shows what the work is doing, and
/// Cancel.
#[derive(Debug, Clone)]
pub struct JoinLettersSheet {
    pub window: Retained<NSWindow>,
    progress: Retained<NSTextField>,
    cancel: Retained<NSButton>,
}

impl JoinLettersSheet {
    /// Build the sheet. Cancel sends `joinLettersCancel:` to `target`.
    pub fn new(mtm: MainThreadMarker, target: &AnyObject, on: bool) -> Self {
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
        window.setTitle(&NSString::from_str(tr!("Join Letters")));
        window.setAccessibilityIdentifier(Some(&NSString::from_str(ids::JOIN_LETTERS_SHEET)));

        let progress = NSTextField::labelWithString(
            &NSString::from_str(&ids::joining_progress_line(on, false, &[])),
            mtm,
        );
        progress.setFrame(NSRect::new(
            NSPoint::new(MARGIN, HEIGHT - MARGIN - ROW_HEIGHT - 4.0),
            NSSize::new(WIDTH - 2.0 * MARGIN, ROW_HEIGHT),
        ));
        progress.setAccessibilityIdentifier(Some(&NSString::from_str(ids::JOIN_LETTERS_PROGRESS)));

        // The progress of the work is not known while it runs. So the bar
        // shows only that the work is running, and that the app has not hung.
        let bar = NSProgressIndicator::initWithFrame(
            NSProgressIndicator::alloc(mtm),
            NSRect::new(
                NSPoint::new(MARGIN, HEIGHT - MARGIN - ROW_HEIGHT - BAR_HEIGHT - 8.0),
                NSSize::new(WIDTH - 2.0 * MARGIN, BAR_HEIGHT),
            ),
        );
        bar.setStyle(NSProgressIndicatorStyle::Bar);
        bar.setIndeterminate(true);
        bar.setAccessibilityLabel(Some(&NSString::from_str(tr!("Join Letters"))));
        // SAFETY: plain message to a progress indicator we own.
        unsafe { bar.startAnimation(None) };

        // SAFETY: the selector is implemented by `target`, which outlives the sheet.
        let cancel = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Cancel")),
                Some(target),
                Some(sel!(joinLettersCancel:)),
                mtm,
            )
        };
        cancel.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - BUTTON_WIDTH, MARGIN - 6.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        cancel.setKeyEquivalent(ns_string!("\u{1b}"));
        cancel.setAccessibilityIdentifier(Some(&NSString::from_str(ids::JOIN_LETTERS_CANCEL)));

        if let Some(content) = window.contentView() {
            content.addSubview(&progress);
            content.addSubview(&bar);
            content.addSubview(&cancel);
        }
        JoinLettersSheet {
            window,
            progress,
            cancel,
        }
    }

    /// Show what the work is doing. Once the work writes the font, Cancel no
    /// longer has an effect. It turns grey, so that it does not offer what
    /// it cannot do.
    pub fn show_progress(&self, line: &str, writing: bool) {
        let shown = self.progress.stringValue().to_string();
        if shown != line {
            self.progress.setStringValue(&NSString::from_str(line));
        }
        if writing && self.cancel.isEnabled() {
            self.cancel.setEnabled(false);
        }
    }
}

const READY_WIDTH: f64 = 540.0;
const READY_HEIGHT: f64 = 340.0;
const LIST_HEIGHT: f64 = 170.0;
const WIDE_BUTTON: f64 = 170.0;

/// The sheet that Join Letters shows before the letters join. It shows:
/// - how many letter ends already plug in, and what joining would produce;
/// - the letters that do not plug in, and why (`font join readiness`);
/// - Convert to Cursive (`font join convert`), Cancel and Join.
#[derive(Debug, Clone)]
pub struct JoinReadinessSheet {
    pub window: Retained<NSWindow>,
    score: Retained<NSTextField>,
    prediction: Retained<NSTextField>,
    letters: Retained<NSTextField>,
    convert: Retained<NSButton>,
}

impl JoinReadinessSheet {
    /// Build the sheet on `readiness`. Its buttons send
    /// `joinReadinessConvert:`, `joinReadinessCancel:` and
    /// `joinReadinessJoin:` to `target`.
    pub fn new(
        mtm: MainThreadMarker,
        target: &AnyObject,
        readiness: &loveletter_font::join_readiness::Readiness,
    ) -> Self {
        // SAFETY: standard initialiser; `setReleasedWhenClosed(false)` keeps
        // ownership with our Retained handle instead of AppKit.
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                NSRect::new(
                    NSPoint::new(0.0, 0.0),
                    NSSize::new(READY_WIDTH, READY_HEIGHT),
                ),
                NSWindowStyleMask::Titled,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        // SAFETY: see above.
        unsafe { window.setReleasedWhenClosed(false) };
        window.setTitle(&NSString::from_str(tr!("Join Letters")));
        window.setAccessibilityIdentifier(Some(&NSString::from_str(ids::JOIN_READINESS_SHEET)));

        let inner = READY_WIDTH - 2.0 * MARGIN;
        let score = NSTextField::labelWithString(ns_string!(""), mtm);
        score.setFrame(NSRect::new(
            NSPoint::new(MARGIN, READY_HEIGHT - MARGIN - ROW_HEIGHT),
            NSSize::new(inner, ROW_HEIGHT),
        ));
        score.setAccessibilityIdentifier(Some(&NSString::from_str(ids::JOIN_READINESS_SCORE)));

        let prediction = NSTextField::wrappingLabelWithString(ns_string!(""), mtm);
        prediction.setFrame(NSRect::new(
            NSPoint::new(MARGIN, READY_HEIGHT - MARGIN - 2.0 * ROW_HEIGHT - 6.0),
            NSSize::new(inner, ROW_HEIGHT),
        ));
        prediction
            .setAccessibilityIdentifier(Some(&NSString::from_str(ids::JOIN_READINESS_PREDICTION)));

        let letters = NSTextField::wrappingLabelWithString(ns_string!(""), mtm);
        letters.setFrame(NSRect::new(
            NSPoint::new(
                MARGIN,
                READY_HEIGHT - MARGIN - 2.0 * ROW_HEIGHT - 16.0 - LIST_HEIGHT,
            ),
            NSSize::new(inner, LIST_HEIGHT),
        ));
        letters.setAccessibilityIdentifier(Some(&NSString::from_str(ids::JOIN_READINESS_LETTERS)));
        letters.setAccessibilityLabel(Some(&NSString::from_str(tr!(
            "Letters that do not plug in"
        ))));
        letters.setSelectable(true);

        // SAFETY: the selectors are implemented by `target`, which outlives the sheet.
        let button = |title: &str, action, id: &str| unsafe {
            let b = NSButton::buttonWithTitle_target_action(
                &NSString::from_str(title),
                Some(target),
                Some(action),
                mtm,
            );
            b.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
            b
        };
        let join = button(
            tr!("Join"),
            sel!(joinReadinessJoin:),
            ids::JOIN_READINESS_JOIN,
        );
        join.setFrame(NSRect::new(
            NSPoint::new(READY_WIDTH - MARGIN - BUTTON_WIDTH, MARGIN - 6.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        join.setKeyEquivalent(ns_string!("\r"));
        let cancel = button(
            tr!("Cancel"),
            sel!(joinReadinessCancel:),
            ids::JOIN_READINESS_CANCEL,
        );
        cancel.setFrame(NSRect::new(
            NSPoint::new(
                READY_WIDTH - MARGIN - 2.0 * BUTTON_WIDTH - 8.0,
                MARGIN - 6.0,
            ),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        cancel.setKeyEquivalent(ns_string!("\u{1b}"));
        let convert = button(
            tr!("Convert to Cursive"),
            sel!(joinReadinessConvert:),
            ids::JOIN_READINESS_CONVERT,
        );
        convert.setFrame(NSRect::new(
            NSPoint::new(MARGIN, MARGIN - 6.0),
            NSSize::new(WIDE_BUTTON, BUTTON_HEIGHT),
        ));

        if let Some(content) = window.contentView() {
            content.addSubview(&score);
            content.addSubview(&prediction);
            content.addSubview(&letters);
            content.addSubview(&convert);
            content.addSubview(&cancel);
            content.addSubview(&join);
        }
        let sheet = JoinReadinessSheet {
            window,
            score,
            prediction,
            letters,
            convert,
        };
        sheet.show(readiness);
        sheet
    }

    /// Show `readiness`: the count, what joining would produce, and the ends
    /// that do not plug in. Convert stays offered while any end does not
    /// plug in.
    pub fn show(&self, readiness: &loveletter_font::join_readiness::Readiness) {
        self.score
            .setStringValue(&NSString::from_str(&ids::readiness_line(
                readiness.ends_ready,
                readiness.ends,
                readiness.score,
            )));
        let quality = serde_json::to_value(readiness.prediction.quality)
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_default();
        self.prediction
            .setStringValue(&NSString::from_str(&ids::readiness_prediction_line(
                &quality,
            )));
        let ends: Vec<(String, String)> = readiness
            .not_ready
            .iter()
            .map(|n| (n.letter.clone(), n.reason.clone()))
            .collect();
        self.letters
            .setStringValue(&NSString::from_str(&ids::not_ready_lines(&ends, 8)));
        self.convert.setEnabled(!readiness.not_ready.is_empty());
    }
}
