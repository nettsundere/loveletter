//! The "Copy From Font" sheet. It asks for the font to copy from (typed, or
//! chosen with the platform's open panel), the glyph, and the name that the
//! glyph takes here. These are the inputs that
//! `loveletter glyph copy <name> --from <font> --as <name>` takes.

use std::path::PathBuf;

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

const WIDTH: f64 = 480.0;
const HEIGHT: f64 = 224.0;
const MARGIN: f64 = 20.0;
const ROW_HEIGHT: f64 = 22.0;
const ROW_GAP: f64 = 12.0;
const BUTTON_WIDTH: f64 = 90.0;
const BUTTON_HEIGHT: f64 = 32.0;
const CHOOSE_WIDTH: f64 = 96.0;

/// The sheet window and the controls that the app reads back from it.
#[derive(Debug, Clone)]
pub struct CopySheet {
    pub window: Retained<NSWindow>,
    from: Retained<NSTextField>,
    pub glyph: Retained<NSTextField>,
    pub as_name: Retained<NSTextField>,
    error: Retained<NSTextField>,
}

impl CopySheet {
    /// Build the sheet. Buttons send their actions to `target`, which must
    /// respond to `copyChoose:`, `copyApply:` and `copyCancel:`.
    pub fn new(mtm: MainThreadMarker, target: &AnyObject, glyph: &str) -> Self {
        // The caption column follows the captions in the current language.
        let columns = crate::form::Columns::fit(
            mtm,
            WIDTH,
            MARGIN,
            &[tr!("As:"), tr!("Font:"), tr!("Glyph:")],
            70.0,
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
        window.setTitle(&NSString::from_str(tr!("Copy From Font")));
        window.setAccessibilityIdentifier(Some(&NSString::from_str(ids::COPY_SHEET)));

        let mut y = HEIGHT - MARGIN - ROW_HEIGHT;
        let from = Self::row(
            mtm,
            columns,
            &window,
            y,
            tr!("Font:"),
            "",
            ids::COPY_FROM,
            field_width - CHOOSE_WIDTH - 8.0,
        );
        // SAFETY: the selector is implemented by `target`, which outlives the sheet.
        let choose = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Choose\u{2026}")),
                Some(target),
                Some(sel!(copyChoose:)),
                mtm,
            )
        };
        choose.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - CHOOSE_WIDTH, y - 5.0),
            NSSize::new(CHOOSE_WIDTH, BUTTON_HEIGHT),
        ));
        choose.setAccessibilityIdentifier(Some(&NSString::from_str(ids::COPY_CHOOSE)));
        y -= ROW_HEIGHT + ROW_GAP;
        let glyph = Self::row(
            mtm,
            columns,
            &window,
            y,
            tr!("Glyph:"),
            glyph,
            ids::COPY_GLYPH,
            field_width,
        );
        y -= ROW_HEIGHT + ROW_GAP;
        let as_name = Self::row(
            mtm,
            columns,
            &window,
            y,
            tr!("As:"),
            "",
            ids::COPY_AS,
            field_width,
        );

        let buttons_top = MARGIN - 6.0 + BUTTON_HEIGHT;
        let error = NSTextField::wrappingLabelWithString(ns_string!(""), mtm);
        error.setFrame(NSRect::new(
            NSPoint::new(field_x, buttons_top + 4.0),
            NSSize::new(field_width, y - ROW_GAP - buttons_top - 4.0),
        ));
        error.setTextColor(Some(&NSColor::systemRedColor()));
        error.setAccessibilityIdentifier(Some(&NSString::from_str(ids::COPY_ERROR)));

        // SAFETY: as for `choose`.
        let apply = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Copy")),
                Some(target),
                Some(sel!(copyApply:)),
                mtm,
            )
        };
        apply.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - BUTTON_WIDTH, MARGIN - 6.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        apply.setKeyEquivalent(ns_string!("\r"));
        apply.setAccessibilityIdentifier(Some(&NSString::from_str(ids::COPY_APPLY)));
        // SAFETY: as for `choose`.
        let cancel = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Cancel")),
                Some(target),
                Some(sel!(copyCancel:)),
                mtm,
            )
        };
        cancel.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - 2.0 * BUTTON_WIDTH - 8.0, MARGIN - 6.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        cancel.setKeyEquivalent(ns_string!("\u{1b}"));
        cancel.setAccessibilityIdentifier(Some(&NSString::from_str(ids::COPY_CANCEL)));

        if let Some(content) = window.contentView() {
            content.addSubview(&choose);
            content.addSubview(&error);
            content.addSubview(&cancel);
            content.addSubview(&apply);
        }
        window.setInitialFirstResponder(Some(&from));

        CopySheet {
            window,
            from,
            glyph,
            as_name,
            error,
        }
    }

    /// A labelled editable text field on one row of the form.
    // The columns come as an argument beside the window and the row. That is
    // one argument more than the lint allows, and a struct of the three would
    // not stand for anything.
    #[allow(clippy::too_many_arguments)]
    fn row(
        mtm: MainThreadMarker,
        columns: crate::form::Columns,
        window: &NSWindow,
        y: f64,
        label: &str,
        value: &str,
        id: &str,
        width: f64,
    ) -> Retained<NSTextField> {
        let caption = crate::form::caption(
            mtm,
            label,
            MARGIN,
            y,
            columns.label_width,
            NSTextAlignment::Right,
        );
        let field = NSTextField::textFieldWithString(&NSString::from_str(value), mtm);
        field.setFrame(NSRect::new(
            NSPoint::new(columns.field_x, y),
            NSSize::new(width, ROW_HEIGHT),
        ));
        field.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
        field.setAccessibilityLabel(Some(&NSString::from_str(label.trim_end_matches(':'))));
        if let Some(content) = window.contentView() {
            content.addSubview(&caption);
            content.addSubview(&field);
        }
        field
    }

    /// The font to copy from, as typed or chosen.
    pub fn path(&self) -> PathBuf {
        PathBuf::from(self.from.stringValue().to_string().trim())
    }

    /// Fill the font field from the open panel.
    pub fn set_path(&self, path: &std::path::Path) {
        self.from
            .setStringValue(&NSString::from_str(&path.display().to_string()));
    }

    /// Show why Copy was refused, in the sheet, so the user can fix the input.
    pub fn show_error(&self, text: &str) {
        self.error.setStringValue(&NSString::from_str(text));
    }
}
