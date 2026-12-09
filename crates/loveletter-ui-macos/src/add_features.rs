//! The "Add Standard Features" sheet: small capitals, fractions, figure
//! forms and a language's own forms made from the font's own glyphs, as
//! `loveletter font features add smcp,frac,…` makes them. The sheet shows one
//! checkbox for each feature that it can make. Add makes the ticked ones in one
//! undoable step, and the sheet reports what it made and what is left to draw
//! by hand.

use loveletter_font::AlternateFeature;
use loveletter_font::feature_forms::MADE;
use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSBackingStoreType, NSButton, NSColor, NSControlStateValueOff,
    NSControlStateValueOn, NSTextField, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{MainThreadMarker, NSPoint, NSRect, NSSize, NSString, ns_string};

const WIDTH: f64 = 540.0;
const MARGIN: f64 = 20.0;
const COLUMN_WIDTH: f64 = (WIDTH - 2.0 * MARGIN - 12.0) / 2.0;
const ROW_HEIGHT: f64 = 24.0;
const HINT_HEIGHT: f64 = 18.0;
const SUMMARY_HEIGHT: f64 = 64.0;
const BUTTON_WIDTH: f64 = 90.0;
const BUTTON_HEIGHT: f64 = 32.0;

/// The sheet window and the controls the app reads back from it.
#[derive(Debug, Clone)]
pub struct AddFeaturesSheet {
    pub window: Retained<NSWindow>,
    checks: Vec<(AlternateFeature, Retained<NSButton>)>,
    apply: Retained<NSButton>,
    cancel: Retained<NSButton>,
    summary: Retained<NSTextField>,
}

impl AddFeaturesSheet {
    /// Build the sheet with nothing ticked. Buttons send their actions to
    /// `target`, which must respond to `addFeaturesApply:`,
    /// `addFeaturesCancel:` and `addFeaturesToggled:`.
    pub fn new(mtm: MainThreadMarker, target: &AnyObject) -> Self {
        let rows = MADE.len().div_ceil(2);
        let height = MARGIN
            + HINT_HEIGHT
            + 8.0
            + rows as f64 * ROW_HEIGHT
            + 8.0
            + SUMMARY_HEIGHT
            + 8.0
            + BUTTON_HEIGHT;
        // SAFETY: standard initialiser; `setReleasedWhenClosed(false)` keeps
        // ownership with our Retained handle instead of AppKit.
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(WIDTH, height)),
                NSWindowStyleMask::Titled,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        // SAFETY: see above.
        unsafe { window.setReleasedWhenClosed(false) };
        window.setTitle(&NSString::from_str(tr!("Add Standard Features")));
        window.setAccessibilityIdentifier(Some(&NSString::from_str(ids::ADD_FEATURES_SHEET)));

        let top = height - MARGIN - HINT_HEIGHT;
        let hint = NSTextField::labelWithString(
            &NSString::from_str(tr!(
                "Made from the font's own glyphs, in one step you can undo."
            )),
            mtm,
        );
        hint.setFrame(NSRect::new(
            NSPoint::new(MARGIN, top),
            NSSize::new(WIDTH - 2.0 * MARGIN, HINT_HEIGHT),
        ));
        hint.setTextColor(Some(&NSColor::secondaryLabelColor()));

        let checks: Vec<(AlternateFeature, Retained<NSButton>)> = MADE
            .iter()
            .enumerate()
            .map(|(i, feature)| {
                let column = (i / rows) as f64;
                let row = (i % rows) as f64;
                // SAFETY: the target implements `addFeaturesToggled:` and
                // outlives the sheet.
                let check = unsafe {
                    NSButton::checkboxWithTitle_target_action(
                        &NSString::from_str(&ids::alternate_feature_title(*feature)),
                        Some(target),
                        Some(sel!(addFeaturesToggled:)),
                        mtm,
                    )
                };
                check.setFrame(NSRect::new(
                    NSPoint::new(
                        MARGIN + column * (COLUMN_WIDTH + 12.0),
                        top - 8.0 - (row + 1.0) * ROW_HEIGHT,
                    ),
                    NSSize::new(COLUMN_WIDTH, ROW_HEIGHT - 2.0),
                ));
                check.setAccessibilityIdentifier(Some(&NSString::from_str(
                    &ids::add_feature_check(&feature.tag()),
                )));
                (*feature, check)
            })
            .collect();

        let buttons_top = MARGIN - 6.0 + BUTTON_HEIGHT;
        let summary = NSTextField::wrappingLabelWithString(ns_string!(""), mtm);
        summary.setFrame(NSRect::new(
            NSPoint::new(MARGIN, buttons_top + 8.0),
            NSSize::new(WIDTH - 2.0 * MARGIN, SUMMARY_HEIGHT),
        ));
        summary.setSelectable(true);
        summary.setAccessibilityIdentifier(Some(&NSString::from_str(ids::ADD_FEATURES_SUMMARY)));

        // SAFETY: every selector is implemented by `target`, which outlives the sheet.
        let button = |title: &str, id: &str, action: objc2::runtime::Sel, x: f64| {
            let b = unsafe {
                NSButton::buttonWithTitle_target_action(
                    &NSString::from_str(title),
                    Some(target),
                    Some(action),
                    mtm,
                )
            };
            b.setFrame(NSRect::new(
                NSPoint::new(x, MARGIN - 6.0),
                NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
            ));
            b.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
            b
        };
        let apply = button(
            tr!("Add"),
            ids::ADD_FEATURES_APPLY,
            sel!(addFeaturesApply:),
            WIDTH - MARGIN - BUTTON_WIDTH,
        );
        apply.setKeyEquivalent(ns_string!("\r"));
        let cancel = button(
            tr!("Cancel"),
            ids::ADD_FEATURES_CANCEL,
            sel!(addFeaturesCancel:),
            WIDTH - MARGIN - 2.0 * BUTTON_WIDTH - 8.0,
        );
        cancel.setKeyEquivalent(ns_string!("\u{1b}"));

        if let Some(content) = window.contentView() {
            content.addSubview(&hint);
            for (_, check) in &checks {
                content.addSubview(check);
            }
            content.addSubview(&summary);
            content.addSubview(&cancel);
            content.addSubview(&apply);
        }
        if let Some((_, first)) = checks.first() {
            window.setInitialFirstResponder(Some(first));
        }

        let sheet = AddFeaturesSheet {
            window,
            checks,
            apply,
            cancel,
            summary,
        };
        sheet.follow();
        sheet
    }

    /// The ticked features, in the order that the sheet lists them.
    pub fn chosen(&self) -> Vec<AlternateFeature> {
        self.checks
            .iter()
            .filter(|(_, c)| c.state() == NSControlStateValueOn)
            .map(|(f, _)| *f)
            .collect()
    }

    /// Add is offered only while something is ticked.
    pub fn follow(&self) {
        self.apply.setEnabled(!self.chosen().is_empty());
    }

    /// Show what Add made: the boxes clear, Cancel reads Done, and the line
    /// reports what was made and what is left to draw.
    pub fn show_made(&self, text: &str) {
        for (_, check) in &self.checks {
            check.setState(NSControlStateValueOff);
        }
        self.cancel.setTitle(&NSString::from_str(tr!("Done")));
        self.summary.setTextColor(Some(&NSColor::labelColor()));
        self.summary.setStringValue(&NSString::from_str(text));
        self.follow();
    }

    /// Show why Add was refused, in the sheet, so the user can fix the input.
    pub fn show_error(&self, text: &str) {
        self.summary.setTextColor(Some(&NSColor::systemRedColor()));
        self.summary.setStringValue(&NSString::from_str(text));
    }
}
