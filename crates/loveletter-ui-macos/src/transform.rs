//! The "Transform" sheet: the factors to scale a glyph's drawing by across
//! and up, the point to scale about, then Apply. These are the inputs that
//! `loveletter glyph transform` takes. An empty scale keeps that direction
//! as it is, and both sidebearings stay.

use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSBackingStoreType, NSButton, NSColor, NSPopUpButton, NSTextAlignment,
    NSTextField, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{MainThreadMarker, NSPoint, NSRect, NSSize, NSString, ns_string};

const WIDTH: f64 = 440.0;
const HEIGHT: f64 = 226.0;
const MARGIN: f64 = 20.0;
const ROW_HEIGHT: f64 = 22.0;
const ROW_GAP: f64 = 12.0;
const BUTTON_WIDTH: f64 = 90.0;
const BUTTON_HEIGHT: f64 = 32.0;

/// The sheet window and the controls the app reads back from it.
#[derive(Debug, Clone)]
pub struct TransformSheet {
    pub window: Retained<NSWindow>,
    pub scale_x: Retained<NSTextField>,
    pub scale_y: Retained<NSTextField>,
    about: Retained<NSPopUpButton>,
    error: Retained<NSTextField>,
}

impl TransformSheet {
    /// Build the sheet. Buttons send their actions to `target`, which must
    /// respond to `transformApply:` and `transformCancel:`.
    pub fn new(mtm: MainThreadMarker, target: &AnyObject) -> Self {
        // The caption column fits the width of the captions in the current language.
        let columns = crate::form::Columns::fit(
            mtm,
            WIDTH,
            MARGIN,
            &[tr!("Scale across:"), tr!("Scale up:"), tr!("Scale about:")],
            110.0,
        );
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
        window.setTitle(&NSString::from_str(tr!("Transform")));
        window.setAccessibilityIdentifier(Some(&NSString::from_str(ids::TRANSFORM_SHEET)));

        let mut y = HEIGHT - MARGIN - ROW_HEIGHT;
        let scale_x = Self::row(
            mtm,
            columns,
            &window,
            y,
            tr!("Scale across:"),
            ids::TRANSFORM_SCALE_X,
            tr!("A factor: 0.9 makes the glyph a tenth narrower; empty keeps the width"),
        );
        y -= ROW_HEIGHT + ROW_GAP;
        let scale_y = Self::row(
            mtm,
            columns,
            &window,
            y,
            tr!("Scale up:"),
            ids::TRANSFORM_SCALE_Y,
            tr!("A factor: 1.1 makes the glyph a tenth taller; empty keeps the height"),
        );
        y -= ROW_HEIGHT + ROW_GAP;
        let about_caption = crate::form::caption(
            mtm,
            tr!("Scale about:"),
            MARGIN,
            y,
            columns.label_width,
            NSTextAlignment::Right,
        );
        let about = NSPopUpButton::initWithFrame_pullsDown(
            NSPopUpButton::alloc(mtm),
            NSRect::new(
                NSPoint::new(columns.field_x, y - 3.0),
                NSSize::new(columns.field_width, ROW_HEIGHT + 4.0),
            ),
            false,
        );
        for title in [ids::transform_about_left(), ids::transform_about_centre()] {
            about.addItemWithTitle(&NSString::from_str(title));
        }
        about.setAccessibilityIdentifier(Some(&NSString::from_str(ids::TRANSFORM_ABOUT)));
        about.setAccessibilityLabel(Some(&NSString::from_str(
            tr!("Scale about:").trim_end_matches([':', '：']),
        )));

        let buttons_top = MARGIN - 6.0 + BUTTON_HEIGHT;
        let error = NSTextField::wrappingLabelWithString(ns_string!(""), mtm);
        error.setFrame(NSRect::new(
            NSPoint::new(columns.field_x, buttons_top + 4.0),
            NSSize::new(columns.field_width, y - ROW_GAP - buttons_top - 4.0),
        ));
        error.setTextColor(Some(&NSColor::systemRedColor()));
        error.setAccessibilityIdentifier(Some(&NSString::from_str(ids::TRANSFORM_ERROR)));

        // SAFETY: the selector is implemented by `target`, which outlives the sheet.
        let apply = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Apply")),
                Some(target),
                Some(sel!(transformApply:)),
                mtm,
            )
        };
        apply.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - BUTTON_WIDTH, MARGIN - 6.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        apply.setKeyEquivalent(ns_string!("\r"));
        apply.setAccessibilityIdentifier(Some(&NSString::from_str(ids::TRANSFORM_APPLY)));
        // SAFETY: as for `apply`.
        let cancel = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Cancel")),
                Some(target),
                Some(sel!(transformCancel:)),
                mtm,
            )
        };
        cancel.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - 2.0 * BUTTON_WIDTH - 8.0, MARGIN - 6.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        cancel.setKeyEquivalent(ns_string!("\u{1b}"));
        cancel.setAccessibilityIdentifier(Some(&NSString::from_str(ids::TRANSFORM_CANCEL)));

        if let Some(content) = window.contentView() {
            content.addSubview(&about_caption);
            content.addSubview(&about);
            content.addSubview(&error);
            content.addSubview(&cancel);
            content.addSubview(&apply);
        }
        // Tab walks the controls in the order that they stand.
        window.setAutorecalculatesKeyViewLoop(true);
        window.setInitialFirstResponder(Some(&scale_x));

        TransformSheet {
            window,
            scale_x,
            scale_y,
            about,
            error,
        }
    }

    /// A labelled editable text field on one row of the form. It starts empty,
    /// so that a direction left empty keeps its size.
    fn row(
        mtm: MainThreadMarker,
        columns: crate::form::Columns,
        window: &NSWindow,
        y: f64,
        label: &str,
        id: &str,
        tip: &str,
    ) -> Retained<NSTextField> {
        let caption = crate::form::caption(
            mtm,
            label,
            MARGIN,
            y,
            columns.label_width,
            NSTextAlignment::Right,
        );
        let field = NSTextField::textFieldWithString(ns_string!(""), mtm);
        field.setFrame(NSRect::new(
            NSPoint::new(columns.field_x, y),
            NSSize::new(columns.field_width, ROW_HEIGHT),
        ));
        field.setPlaceholderString(Some(ns_string!("1")));
        field.setToolTip(Some(&NSString::from_str(tip)));
        field.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
        field.setAccessibilityLabel(Some(&NSString::from_str(
            label.trim_end_matches([':', '：']),
        )));
        if let Some(content) = window.contentView() {
            content.addSubview(&caption);
            content.addSubview(&field);
        }
        field
    }

    /// The point chosen to scale about.
    pub fn about(&self) -> loveletter_font::glyph_transform::TransformOrigin {
        if self.about.indexOfSelectedItem() == 1 {
            loveletter_font::glyph_transform::TransformOrigin::Centre
        } else {
            loveletter_font::glyph_transform::TransformOrigin::Left
        }
    }

    /// Show why Apply was refused, in the sheet, so the user can fix the input.
    pub fn show_error(&self, text: &str) {
        self.error.setStringValue(&NSString::from_str(text));
    }
}
