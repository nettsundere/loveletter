//! The "New Glyph" sheet asks for a name, an optional code point, an
//! advance, and the glyphs that the new glyph is a ligature of, then offers
//! Create. These are the same inputs that `loveletter glyph new` takes. A
//! filled "Ligature of" field is `--ligature-of`. The ligature is made in one
//! undo step, and it is as wide as its parts unless the advance was changed.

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
const HEIGHT: f64 = 214.0;
const MARGIN: f64 = 20.0;
const ROW_HEIGHT: f64 = 22.0;
const ROW_GAP: f64 = 12.0;
const BUTTON_WIDTH: f64 = 90.0;
const BUTTON_HEIGHT: f64 = 32.0;

/// The sheet window and the controls the app reads back from it.
#[derive(Debug, Clone)]
pub struct NewGlyphSheet {
    pub window: Retained<NSWindow>,
    pub name: Retained<NSTextField>,
    pub unicode: Retained<NSTextField>,
    pub advance: Retained<NSTextField>,
    pub ligature_of: Retained<NSTextField>,
    error: Retained<NSTextField>,
}

impl NewGlyphSheet {
    /// Build the sheet. Buttons send their actions to `target`, which must
    /// respond to `createNewGlyph:` and `cancelNewGlyph:`.
    pub fn new(mtm: MainThreadMarker, target: &AnyObject) -> Self {
        // The caption column fits the captions in the current language.
        let columns = crate::form::Columns::fit(
            mtm,
            WIDTH,
            MARGIN,
            &[
                tr!("Advance:"),
                tr!("Code:"),
                tr!("Ligature of:"),
                tr!("Name:"),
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
        window.setTitle(&NSString::from_str(tr!("New Glyph")));
        window.setAccessibilityIdentifier(Some(&NSString::from_str(ids::NEW_GLYPH_SHEET)));

        let mut y = HEIGHT - MARGIN - ROW_HEIGHT;
        let name = Self::row(
            mtm,
            columns,
            &window,
            y,
            tr!("Name:"),
            "",
            ids::NEW_GLYPH_NAME,
            field_width,
        );
        y -= ROW_HEIGHT + ROW_GAP;
        let unicode = Self::row(
            mtm,
            columns,
            &window,
            y,
            tr!("Code:"),
            "",
            ids::NEW_GLYPH_UNICODE,
            field_width,
        );
        y -= ROW_HEIGHT + ROW_GAP;
        let advance = Self::row(
            mtm,
            columns,
            &window,
            y,
            tr!("Advance:"),
            "500",
            ids::NEW_GLYPH_ADVANCE,
            field_width,
        );
        y -= ROW_HEIGHT + ROW_GAP;
        let ligature_of = Self::row(
            mtm,
            columns,
            &window,
            y,
            tr!("Ligature of:"),
            "",
            ids::NEW_GLYPH_LIGATURE_OF,
            field_width,
        );
        ligature_of.setPlaceholderString(Some(&NSString::from_str(tr!(
            "Empty for a plain glyph, or f, i"
        ))));

        let buttons_top = MARGIN - 6.0 + BUTTON_HEIGHT;
        let error = NSTextField::wrappingLabelWithString(ns_string!(""), mtm);
        error.setFrame(NSRect::new(
            NSPoint::new(field_x, buttons_top + 4.0),
            NSSize::new(field_width, y - ROW_GAP - buttons_top - 4.0),
        ));
        error.setTextColor(Some(&NSColor::systemRedColor()));
        error.setAccessibilityIdentifier(Some(&NSString::from_str(ids::NEW_GLYPH_ERROR)));

        // SAFETY: the selector is implemented by `target`, which outlives the sheet.
        let create = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Create")),
                Some(target),
                Some(sel!(createNewGlyph:)),
                mtm,
            )
        };
        create.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - BUTTON_WIDTH, MARGIN - 6.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        create.setKeyEquivalent(ns_string!("\r"));
        create.setAccessibilityIdentifier(Some(&NSString::from_str(ids::NEW_GLYPH_CREATE)));
        // SAFETY: as for `create`.
        let cancel = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Cancel")),
                Some(target),
                Some(sel!(cancelNewGlyph:)),
                mtm,
            )
        };
        cancel.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - 2.0 * BUTTON_WIDTH - 8.0, MARGIN - 6.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        cancel.setKeyEquivalent(ns_string!("\u{1b}"));
        cancel.setAccessibilityIdentifier(Some(&NSString::from_str(ids::NEW_GLYPH_CANCEL)));

        if let Some(content) = window.contentView() {
            content.addSubview(&error);
            content.addSubview(&cancel);
            content.addSubview(&create);
        }
        window.setInitialFirstResponder(Some(&name));

        NewGlyphSheet {
            window,
            name,
            unicode,
            advance,
            ligature_of,
            error,
        }
    }

    /// A labelled editable text field on one row of the form.
    // The columns are passed beside the window and the row. That is one
    // argument more than the lint allows, and a struct of the three would
    // have no meaningful name.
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

    /// Show why Create was refused, in the sheet, so the user can fix the input.
    pub fn show_error(&self, text: &str) {
        self.error.setStringValue(&NSString::from_str(text));
    }
}
