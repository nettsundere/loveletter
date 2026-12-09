//! The "Aperture" sheet. It shows the glyphs whose openings to widen or
//! narrow (the current glyph first), and how open the first one is now. The
//! person enters the change in x-heights, then presses Apply. The sheet takes
//! the same input as `loveletter glyph aperture`, and nothing more.

use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSBackingStoreType, NSButton, NSColor, NSTextAlignment, NSTextField, NSWindow,
    NSWindowStyleMask,
};
use objc2_foundation::{MainThreadMarker, NSPoint, NSRect, NSSize, NSString, ns_string};

const WIDTH: f64 = 460.0;
const HEIGHT: f64 = 220.0;
const MARGIN: f64 = 20.0;
const ROW_HEIGHT: f64 = 22.0;
const ROW_GAP: f64 = 12.0;
const BUTTON_WIDTH: f64 = 90.0;
const BUTTON_HEIGHT: f64 = 32.0;

/// The sheet window and the controls that the app reads back from it.
#[derive(Debug, Clone)]
pub struct ApertureSheet {
    pub window: Retained<NSWindow>,
    pub glyphs: Retained<NSTextField>,
    pub by: Retained<NSTextField>,
    error: Retained<NSTextField>,
}

impl ApertureSheet {
    /// Build the sheet. Buttons send their actions to `target`, which must
    /// respond to `apertureApply:` and `apertureCancel:`.
    pub fn new(mtm: MainThreadMarker, target: &AnyObject, glyph: &str, now: &str) -> Self {
        // The caption column follows the captions in the current language.
        let columns = crate::form::Columns::fit(
            mtm,
            WIDTH,
            MARGIN,
            &[tr!("Change by:"), tr!("Glyphs:"), tr!("Now:")],
            90.0,
        );
        let crate::form::Columns {
            label_width,
            field_x,
            field_width,
        } = columns;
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
        window.setTitle(&NSString::from_str(tr!("Aperture")));
        window.setAccessibilityIdentifier(Some(&NSString::from_str(ids::APERTURE_SHEET)));

        let caption = |text: &str, y: f64| {
            crate::form::caption(mtm, text, MARGIN, y, label_width, NSTextAlignment::Right)
        };
        let field = |text: &str, y: f64, id: &str, label: &str| {
            let f = NSTextField::textFieldWithString(&NSString::from_str(text), mtm);
            f.setFrame(NSRect::new(
                NSPoint::new(field_x, y),
                NSSize::new(field_width, ROW_HEIGHT),
            ));
            f.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
            f.setAccessibilityLabel(Some(&NSString::from_str(label)));
            f.setPlaceholderString(Some(&NSString::from_str(label)));
            f
        };

        let y_glyphs = HEIGHT - MARGIN - ROW_HEIGHT;
        let y_now = y_glyphs - ROW_HEIGHT - ROW_GAP;
        let y_by = y_now - ROW_HEIGHT - ROW_GAP;
        let glyphs_caption = caption(tr!("Glyphs:"), y_glyphs);
        let glyphs = field(
            glyph,
            y_glyphs,
            ids::APERTURE_GLYPHS,
            tr!("Glyphs to change, separated by spaces"),
        );
        let now_caption = caption(tr!("Now:"), y_now);
        let now_label = NSTextField::labelWithString(&NSString::from_str(now), mtm);
        now_label.setFrame(NSRect::new(
            NSPoint::new(field_x, y_now),
            NSSize::new(field_width, ROW_HEIGHT),
        ));
        now_label.setAccessibilityIdentifier(Some(&NSString::from_str(ids::APERTURE_NOW)));
        let by_caption = caption(tr!("Change by:"), y_by);
        let by = field(
            "",
            y_by,
            ids::APERTURE_BY,
            tr!("Change in x-heights: positive opens, negative closes"),
        );

        let buttons_top = MARGIN - 6.0 + BUTTON_HEIGHT;
        let error = NSTextField::wrappingLabelWithString(ns_string!(""), mtm);
        error.setFrame(NSRect::new(
            NSPoint::new(field_x, buttons_top + 4.0),
            NSSize::new(field_width, y_by - ROW_GAP - buttons_top - 4.0),
        ));
        error.setTextColor(Some(&NSColor::systemRedColor()));
        error.setAccessibilityIdentifier(Some(&NSString::from_str(ids::APERTURE_ERROR)));

        // SAFETY: the selector is implemented by `target`, which outlives the sheet.
        let apply = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Apply")),
                Some(target),
                Some(sel!(apertureApply:)),
                mtm,
            )
        };
        apply.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - BUTTON_WIDTH, MARGIN - 6.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        apply.setKeyEquivalent(ns_string!("\r"));
        apply.setAccessibilityIdentifier(Some(&NSString::from_str(ids::APERTURE_APPLY)));
        // SAFETY: as for `apply`.
        let cancel = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Cancel")),
                Some(target),
                Some(sel!(apertureCancel:)),
                mtm,
            )
        };
        cancel.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - 2.0 * BUTTON_WIDTH - 8.0, MARGIN - 6.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        cancel.setKeyEquivalent(ns_string!("\u{1b}"));
        cancel.setAccessibilityIdentifier(Some(&NSString::from_str(ids::APERTURE_CANCEL)));

        if let Some(content) = window.contentView() {
            content.addSubview(&glyphs_caption);
            content.addSubview(&glyphs);
            content.addSubview(&now_caption);
            content.addSubview(&now_label);
            content.addSubview(&by_caption);
            content.addSubview(&by);
            content.addSubview(&error);
            content.addSubview(&cancel);
            content.addSubview(&apply);
        }
        window.setInitialFirstResponder(Some(&by));

        ApertureSheet {
            window,
            glyphs,
            by,
            error,
        }
    }

    /// Show why Apply was refused, in the sheet, so the user can fix the input.
    pub fn show_error(&self, text: &str) {
        self.error.setStringValue(&NSString::from_str(text));
    }
}
