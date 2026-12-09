//! The "Compose from Structure" sheet: the ideographic description sequence
//! that a Han character is composed from (⿰氵每), then Compose. This is the
//! one input that `loveletter glyph compose --ids` takes, and nothing more.
//! The field proposes the structure that the glyph remembers.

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
const HEIGHT: f64 = 170.0;
const MARGIN: f64 = 20.0;
const ROW_HEIGHT: f64 = 22.0;
const ROW_GAP: f64 = 12.0;
const BUTTON_WIDTH: f64 = 90.0;
const BUTTON_HEIGHT: f64 = 32.0;

/// The sheet window and the controls that the app reads back from it.
#[derive(Debug, Clone)]
pub struct StructureSheet {
    pub window: Retained<NSWindow>,
    pub structure: Retained<NSTextField>,
    error: Retained<NSTextField>,
}

impl StructureSheet {
    /// Build the sheet. Buttons send their actions to `target`, which must
    /// respond to `structureApply:` and `structureCancel:`.
    pub fn new(mtm: MainThreadMarker, target: &AnyObject, structure: &str) -> Self {
        // The caption column is as wide as the captions in the current language.
        let columns = crate::form::Columns::fit(mtm, WIDTH, MARGIN, &[tr!("Structure:")], 80.0);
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
        window.setTitle(&NSString::from_str(tr!("Compose from Structure")));
        window.setAccessibilityIdentifier(Some(&NSString::from_str(ids::STRUCTURE_SHEET)));

        let y = HEIGHT - MARGIN - ROW_HEIGHT;
        let label = tr!("Structure:");
        let caption =
            crate::form::caption(mtm, label, MARGIN, y, label_width, NSTextAlignment::Right);
        let field = NSTextField::textFieldWithString(&NSString::from_str(structure), mtm);
        field.setFrame(NSRect::new(
            NSPoint::new(field_x, y),
            NSSize::new(field_width, ROW_HEIGHT),
        ));
        field.setAccessibilityIdentifier(Some(&NSString::from_str(ids::STRUCTURE_FIELD)));
        field.setAccessibilityLabel(Some(&NSString::from_str(label.trim_end_matches(':'))));

        let buttons_top = MARGIN - 6.0 + BUTTON_HEIGHT;
        let error = NSTextField::wrappingLabelWithString(ns_string!(""), mtm);
        error.setFrame(NSRect::new(
            NSPoint::new(field_x, buttons_top + 4.0),
            NSSize::new(field_width, y - ROW_GAP - buttons_top - 4.0),
        ));
        error.setTextColor(Some(&NSColor::systemRedColor()));
        error.setAccessibilityIdentifier(Some(&NSString::from_str(ids::STRUCTURE_ERROR)));

        // SAFETY: the selector is implemented by `target`, which outlives the sheet.
        let apply = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Compose")),
                Some(target),
                Some(sel!(structureApply:)),
                mtm,
            )
        };
        apply.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - BUTTON_WIDTH, MARGIN - 6.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        apply.setKeyEquivalent(ns_string!("\r"));
        apply.setAccessibilityIdentifier(Some(&NSString::from_str(ids::STRUCTURE_APPLY)));
        // SAFETY: as for `apply`.
        let cancel = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Cancel")),
                Some(target),
                Some(sel!(structureCancel:)),
                mtm,
            )
        };
        cancel.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - 2.0 * BUTTON_WIDTH - 8.0, MARGIN - 6.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        cancel.setKeyEquivalent(ns_string!("\u{1b}"));
        cancel.setAccessibilityIdentifier(Some(&NSString::from_str(ids::STRUCTURE_CANCEL)));

        if let Some(content) = window.contentView() {
            content.addSubview(&caption);
            content.addSubview(&field);
            content.addSubview(&error);
            content.addSubview(&cancel);
            content.addSubview(&apply);
        }
        window.setInitialFirstResponder(Some(&field));

        StructureSheet {
            window,
            structure: field,
            error,
        }
    }

    /// Show in the sheet why Compose was refused, so that the user can fix the input.
    pub fn show_error(&self, text: &str) {
        self.error.setStringValue(&NSString::from_str(text));
    }
}
