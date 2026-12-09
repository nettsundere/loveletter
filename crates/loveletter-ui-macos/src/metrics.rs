//! The "Metrics" sheet: upm, ascender, descender, x-height, cap height and
//! italic angle, then Apply. These are the same six inputs that `loveletter
//! font set-metrics` takes, and an empty field keeps its current value.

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

const WIDTH: f64 = 420.0;
const HEIGHT: f64 = 354.0;
const MARGIN: f64 = 20.0;
const ROW_HEIGHT: f64 = 22.0;
const ROW_GAP: f64 = 12.0;
const BUTTON_WIDTH: f64 = 90.0;
const BUTTON_HEIGHT: f64 = 32.0;

/// The sheet window and the controls that the app reads back from it.
#[derive(Debug, Clone)]
pub struct MetricsSheet {
    pub window: Retained<NSWindow>,
    pub upm: Retained<NSTextField>,
    pub ascender: Retained<NSTextField>,
    pub descender: Retained<NSTextField>,
    pub x_height: Retained<NSTextField>,
    pub cap_height: Retained<NSTextField>,
    pub italic_angle: Retained<NSTextField>,
    /// Also move the glyphs onto the new lines (`--remap`).
    pub remap: Retained<NSButton>,
    error: Retained<NSTextField>,
}

impl MetricsSheet {
    /// Build the sheet. Buttons send their actions to `target`, which must
    /// respond to `metricsApply:` and `metricsCancel:`.
    pub fn new(mtm: MainThreadMarker, target: &AnyObject) -> Self {
        // The caption column is as wide as the captions in the current language.
        let columns = crate::form::Columns::fit(
            mtm,
            WIDTH,
            MARGIN,
            &[
                tr!("Ascender:"),
                tr!("Cap height:"),
                tr!("Descender:"),
                tr!("Italic angle:"),
                tr!("Upm:"),
            ],
            90.0,
        );
        let crate::form::Columns {
            field_x,
            field_width,
            ..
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
        window.setTitle(&NSString::from_str(tr!("Metrics")));
        window.setAccessibilityIdentifier(Some(&NSString::from_str(ids::METRICS_SHEET)));

        let mut y = HEIGHT - MARGIN - ROW_HEIGHT;
        let upm = Self::row(mtm, columns, &window, y, tr!("Upm:"), ids::METRICS_UPM);
        y -= ROW_HEIGHT + ROW_GAP;
        let ascender = Self::row(
            mtm,
            columns,
            &window,
            y,
            tr!("Ascender:"),
            ids::METRICS_ASCENDER,
        );
        y -= ROW_HEIGHT + ROW_GAP;
        let descender = Self::row(
            mtm,
            columns,
            &window,
            y,
            tr!("Descender:"),
            ids::METRICS_DESCENDER,
        );
        y -= ROW_HEIGHT + ROW_GAP;
        let x_height = Self::row(mtm, columns, &window, y, "x-height:", ids::METRICS_X_HEIGHT);
        y -= ROW_HEIGHT + ROW_GAP;
        let cap_height = Self::row(
            mtm,
            columns,
            &window,
            y,
            tr!("Cap height:"),
            ids::METRICS_CAP_HEIGHT,
        );
        y -= ROW_HEIGHT + ROW_GAP;
        let italic_angle = Self::row(
            mtm,
            columns,
            &window,
            y,
            tr!("Italic angle:"),
            ids::METRICS_ITALIC_ANGLE,
        );
        y -= ROW_HEIGHT + ROW_GAP;
        // SAFETY: the checkbox has no target; its state is read on Apply.
        let remap = unsafe {
            NSButton::checkboxWithTitle_target_action(
                &NSString::from_str(tr!("Move glyphs to the new lines")),
                None,
                None,
                mtm,
            )
        };
        remap.setFrame(NSRect::new(
            NSPoint::new(field_x, y),
            NSSize::new(field_width, ROW_HEIGHT),
        ));
        remap.setAccessibilityIdentifier(Some(&NSString::from_str(ids::METRICS_REMAP)));
        if let Some(content) = window.contentView() {
            content.addSubview(&remap);
        }

        let buttons_top = MARGIN - 6.0 + BUTTON_HEIGHT;
        let error = NSTextField::wrappingLabelWithString(ns_string!(""), mtm);
        error.setFrame(NSRect::new(
            NSPoint::new(field_x, buttons_top + 4.0),
            NSSize::new(field_width, y - ROW_GAP - buttons_top - 4.0),
        ));
        error.setTextColor(Some(&NSColor::systemRedColor()));
        error.setAccessibilityIdentifier(Some(&NSString::from_str(ids::METRICS_ERROR)));

        // SAFETY: the selector is implemented by `target`, which outlives the sheet.
        let apply = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Apply")),
                Some(target),
                Some(sel!(metricsApply:)),
                mtm,
            )
        };
        apply.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - BUTTON_WIDTH, MARGIN - 6.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        apply.setKeyEquivalent(ns_string!("\r"));
        apply.setAccessibilityIdentifier(Some(&NSString::from_str(ids::METRICS_APPLY)));
        // SAFETY: as for `apply`.
        let cancel = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Cancel")),
                Some(target),
                Some(sel!(metricsCancel:)),
                mtm,
            )
        };
        cancel.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - 2.0 * BUTTON_WIDTH - 8.0, MARGIN - 6.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        cancel.setKeyEquivalent(ns_string!("\u{1b}"));
        cancel.setAccessibilityIdentifier(Some(&NSString::from_str(ids::METRICS_CANCEL)));

        if let Some(content) = window.contentView() {
            content.addSubview(&error);
            content.addSubview(&cancel);
            content.addSubview(&apply);
        }
        window.setInitialFirstResponder(Some(&upm));

        MetricsSheet {
            window,
            upm,
            ascender,
            descender,
            x_height,
            cap_height,
            italic_angle,
            remap,
            error,
        }
    }

    /// A labelled, editable text field on one row of the form. It starts empty,
    /// so that an empty field keeps the current metric.
    fn row(
        mtm: MainThreadMarker,
        columns: crate::form::Columns,
        window: &NSWindow,
        y: f64,
        label: &str,
        id: &str,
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
        field.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
        field.setAccessibilityLabel(Some(&NSString::from_str(label.trim_end_matches(':'))));
        if let Some(content) = window.contentView() {
            content.addSubview(&caption);
            content.addSubview(&field);
        }
        field
    }

    /// Show in the sheet why Apply was refused, so that the user can fix the input.
    pub fn show_error(&self, text: &str) {
        self.error.setStringValue(&NSString::from_str(text));
    }
}
