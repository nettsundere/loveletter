//! The "Spacing & Kerning" sheet: the sidebearings of one glyph and the
//! kern of one pair. It takes the same inputs that `loveletter glyph set-sidebearings`
//! and `loveletter kern set` / `kern delete` take, and nothing more. Beside
//! them, it explains why the loaded pair has its kern (`kern explain`),
//! and whether the font's kerning still matches its shapes (`kern list`).

// The menu that opens this sheet lands in a follow-up owned by the app
// maintainers; until then the entry points are intentionally unused.
#![allow(dead_code)]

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

const WIDTH: f64 = 560.0;
const HEIGHT: f64 = 500.0;
const MARGIN: f64 = 20.0;
const ROW_HEIGHT: f64 = 22.0;
const ROW_GAP: f64 = 12.0;
const BUTTON_WIDTH: f64 = 90.0;
const BUTTON_HEIGHT: f64 = 32.0;
/// Width of the sidebearing and pair fields.
const SIDE_WIDTH: f64 = 120.0;
/// Height of a wrapping line of text, and the gap between two sentences.
const LINE_HEIGHT: f64 = 17.0;
const SENTENCE_GAP: f64 = 6.0;

/// The sheet window and the controls the app reads back from it.
#[derive(Debug, Clone)]
pub struct SpacingSheet {
    pub window: Retained<NSWindow>,
    glyph: Retained<NSTextField>,
    left: Retained<NSTextField>,
    right: Retained<NSTextField>,
    pair_left: Retained<NSTextField>,
    pair_right: Retained<NSTextField>,
    kern: Retained<NSTextField>,
    /// The three sentences of `kern explain` for the loaded pair: why
    /// the measurement gives its value, what value the font holds,
    /// and the next step when the two differ.
    because: Retained<NSTextField>,
    in_font: Retained<NSTextField>,
    next: Retained<NSTextField>,
    error: Retained<NSTextField>,
}

impl SpacingSheet {
    /// Build the sheet. Buttons send their actions to `target`, which must
    /// respond to `spacingSetSidebearings:`, `spacingLoadKern:`,
    /// `spacingSetKern:`, `spacingClearKern:` and `spacingClose:`.
    pub fn new(
        mtm: MainThreadMarker,
        target: &AnyObject,
        glyph: &str,
        left: &str,
        right: &str,
        kerning_state: &str,
    ) -> Self {
        // The caption column is as wide as the captions in the current language.
        let label_width = crate::form::caption_column(
            mtm,
            &[
                tr!("Glyph:"),
                tr!("Kern:"),
                tr!("Left:"),
                tr!("Pair:"),
                tr!("Right:"),
            ],
            60.0,
        );
        let field_x = MARGIN + label_width + 8.0;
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
        window.setTitle(&NSString::from_str(tr!("Spacing & Kerning")));
        window.setAccessibilityIdentifier(Some(&NSString::from_str(ids::SPACING_SHEET)));

        let caption = |title: &str, x: f64, y: f64, width: f64| {
            crate::form::caption(mtm, title, x, y, width, NSTextAlignment::Right)
        };
        let field = |text: &str, id: &str, label: &str, x: f64, y: f64, width: f64| {
            let f = NSTextField::textFieldWithString(&NSString::from_str(text), mtm);
            f.setFrame(NSRect::new(
                NSPoint::new(x, y),
                NSSize::new(width, ROW_HEIGHT),
            ));
            f.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
            f.setAccessibilityLabel(Some(&NSString::from_str(label)));
            f
        };
        // SAFETY: every selector is implemented by the target, which outlives the sheet.
        let button =
            |title: &str, id: &str, action: objc2::runtime::Sel, x: f64, y: f64, width: f64| {
                let b = unsafe {
                    NSButton::buttonWithTitle_target_action(
                        &NSString::from_str(title),
                        Some(target),
                        Some(action),
                        mtm,
                    )
                };
                b.setFrame(NSRect::new(
                    NSPoint::new(x, y),
                    NSSize::new(width, BUTTON_HEIGHT),
                ));
                b.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
                b
            };

        let right_caption_x = field_x + SIDE_WIDTH + 8.0;
        let right_field_x = right_caption_x + 44.0 + 4.0;

        // One glyph: its name, and the white on each side of its ink.
        let glyph_y = HEIGHT - MARGIN - ROW_HEIGHT;
        let glyph_caption = caption(tr!("Glyph:"), MARGIN, glyph_y, label_width);
        let glyph_field = field(
            glyph,
            ids::SPACING_GLYPH,
            tr!("Glyph"),
            field_x,
            glyph_y,
            WIDTH - field_x - MARGIN,
        );

        let side_y = glyph_y - ROW_HEIGHT - ROW_GAP;
        let left_caption = caption(tr!("Left:"), MARGIN, side_y, label_width);
        let left_field = field(
            left,
            ids::SPACING_LEFT,
            tr!("Left sidebearing"),
            field_x,
            side_y,
            SIDE_WIDTH,
        );
        let right_caption = caption(tr!("Right:"), right_caption_x, side_y, 44.0);
        let right_field = field(
            right,
            ids::SPACING_RIGHT,
            tr!("Right sidebearing"),
            right_field_x,
            side_y,
            SIDE_WIDTH,
        );
        let set_sidebearings = button(
            tr!("Set"),
            ids::SPACING_SET_SIDEBEARINGS,
            sel!(spacingSetSidebearings:),
            WIDTH - MARGIN - BUTTON_WIDTH,
            side_y - 5.0,
            BUTTON_WIDTH,
        );

        // One pair: two glyphs and the kern between them.
        let pair_y = side_y - ROW_HEIGHT - ROW_GAP;
        let pair_caption = caption(tr!("Pair:"), MARGIN, pair_y, label_width);
        let pair_left_field = field(
            glyph,
            ids::SPACING_PAIR_LEFT,
            tr!("Left glyph of the pair"),
            field_x,
            pair_y,
            SIDE_WIDTH,
        );
        let pair_right_caption = caption(tr!("Right:"), right_caption_x, pair_y, 44.0);
        let pair_right_field = field(
            "",
            ids::SPACING_PAIR_RIGHT,
            tr!("Right glyph of the pair"),
            right_field_x,
            pair_y,
            SIDE_WIDTH,
        );

        let kern_y = pair_y - ROW_HEIGHT - ROW_GAP;
        let kern_caption = caption(tr!("Kern:"), MARGIN, kern_y, label_width);
        let kern_field = field(
            "",
            ids::SPACING_KERN,
            tr!("Kern value"),
            field_x,
            kern_y,
            SIDE_WIDTH,
        );
        let load_kern = button(
            tr!("Load"),
            ids::SPACING_LOAD_KERN,
            sel!(spacingLoadKern:),
            right_caption_x,
            kern_y - 5.0,
            60.0,
        );

        // Why the loaded pair has its kern: three sentences. Each sentence is
        // hidden while it is empty.
        let text_width = WIDTH - field_x - MARGIN;
        // A sentence makes sense on its own, so it needs no label.
        let sentence = |id: &str, y: f64, lines: f64, secondary: bool| {
            let line = NSTextField::wrappingLabelWithString(ns_string!(""), mtm);
            line.setFrame(NSRect::new(
                NSPoint::new(field_x, y),
                NSSize::new(text_width, lines * LINE_HEIGHT),
            ));
            if secondary {
                line.setTextColor(Some(&NSColor::secondaryLabelColor()));
            }
            line.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
            line.setHidden(true);
            line
        };
        let because_y = kern_y - ROW_GAP - 3.0 * LINE_HEIGHT;
        let because = sentence(ids::SPACING_KERN_BECAUSE, because_y, 3.0, true);
        let in_font_y = because_y - SENTENCE_GAP - 2.0 * LINE_HEIGHT;
        let in_font = sentence(ids::SPACING_KERN_IN_FONT, in_font_y, 2.0, true);
        // A person acts on the next step, so it uses the text colour.
        let next_y = in_font_y - SENTENCE_GAP - 2.0 * LINE_HEIGHT;
        let next = sentence(ids::SPACING_KERN_NEXT, next_y, 2.0, false);

        // Whether the font's kerning still matches its shapes: `state` in `kern
        // list`. It gets three lines, because the text for a table that is out of date
        // explains why and what to do.
        let state_y = next_y - ROW_GAP - 3.0 * LINE_HEIGHT;
        let state = NSTextField::wrappingLabelWithString(&NSString::from_str(kerning_state), mtm);
        state.setFrame(NSRect::new(
            NSPoint::new(field_x, state_y),
            NSSize::new(text_width, 3.0 * LINE_HEIGHT),
        ));
        state.setTextColor(Some(&NSColor::secondaryLabelColor()));
        state.setAccessibilityIdentifier(Some(&NSString::from_str(ids::SPACING_KERNING_STATE)));

        // Refusals in plain words, then Set Kern, Clear and Close.
        let buttons_top = MARGIN - 6.0 + BUTTON_HEIGHT;
        let error = NSTextField::wrappingLabelWithString(ns_string!(""), mtm);
        error.setFrame(NSRect::new(
            NSPoint::new(field_x, buttons_top + 4.0),
            NSSize::new(text_width, state_y - ROW_GAP - buttons_top - 4.0),
        ));
        error.setTextColor(Some(&NSColor::systemRedColor()));
        error.setAccessibilityIdentifier(Some(&NSString::from_str(ids::SPACING_ERROR)));

        let set_kern = button(
            tr!("Set Kern"),
            ids::SPACING_SET_KERN,
            sel!(spacingSetKern:),
            WIDTH - MARGIN - 3.0 * BUTTON_WIDTH - 16.0,
            MARGIN - 6.0,
            BUTTON_WIDTH,
        );
        let clear = button(
            tr!("Clear Kern"),
            ids::SPACING_CLEAR_KERN,
            sel!(spacingClearKern:),
            WIDTH - MARGIN - 2.0 * BUTTON_WIDTH - 8.0,
            MARGIN - 6.0,
            BUTTON_WIDTH,
        );
        let close = button(
            tr!("Close"),
            ids::SPACING_CLOSE,
            sel!(spacingClose:),
            WIDTH - MARGIN - BUTTON_WIDTH,
            MARGIN - 6.0,
            BUTTON_WIDTH,
        );
        close.setKeyEquivalent(ns_string!("\r"));

        if let Some(content) = window.contentView() {
            for view in [
                &glyph_caption,
                &glyph_field,
                &left_caption,
                &left_field,
                &right_caption,
                &right_field,
                &pair_caption,
                &pair_left_field,
                &pair_right_caption,
                &pair_right_field,
                &kern_caption,
                &kern_field,
                &because,
                &in_font,
                &next,
                &state,
                &error,
            ] {
                content.addSubview(view);
            }
            for b in [&set_sidebearings, &load_kern, &set_kern, &clear, &close] {
                content.addSubview(b);
            }
        }
        window.setInitialFirstResponder(Some(&glyph_field));
        SpacingSheet {
            window,
            glyph: glyph_field,
            left: left_field,
            right: right_field,
            pair_left: pair_left_field,
            pair_right: pair_right_field,
            kern: kern_field,
            because,
            in_font,
            next,
            error,
        }
    }

    /// The glyph named in the glyph field, as typed.
    pub fn glyph_name(&self) -> String {
        self.glyph.stringValue().to_string()
    }

    /// The sidebearing fields as typed: `(left, right)`; empty means keep.
    pub fn sidebearing_fields(&self) -> (String, String) {
        (
            self.left.stringValue().to_string(),
            self.right.stringValue().to_string(),
        )
    }

    /// The pair fields as typed: `(left, right, kern)`.
    pub fn pair_fields(&self) -> (String, String, String) {
        (
            self.pair_left.stringValue().to_string(),
            self.pair_right.stringValue().to_string(),
            self.kern.stringValue().to_string(),
        )
    }

    /// Fill the kern field with the pair's current value, as `kern get` reads it.
    pub fn set_kern(&self, value: &str) {
        self.kern.setStringValue(&NSString::from_str(value));
    }

    /// Show why the loaded pair has its kern: the sentences of `kern explain`,
    /// already in the app's language. An empty sentence is hidden, and all
    /// three are hidden until a pair is loaded (`None`).
    pub fn show_explanation(&self, sentences: Option<(&str, &str, &str)>) {
        let (because, in_font, next) = sentences.unwrap_or(("", "", ""));
        for (line, text) in [
            (&self.because, because),
            (&self.in_font, in_font),
            (&self.next, next),
        ] {
            line.setStringValue(&NSString::from_str(text));
            line.setHidden(text.is_empty());
        }
    }

    /// Show why a change was refused, in the sheet, so the user can fix the input.
    pub fn show_error(&self, text: &str) {
        self.error.setStringValue(&NSString::from_str(text));
    }
}

/// Present the sheet on the app's main window. Returns it so the app can
/// hold it and read the fields back, exactly as the other sheets do.
pub fn show(
    mtm: MainThreadMarker,
    target: &AnyObject,
    window: &NSWindow,
    glyph: &str,
    left: &str,
    right: &str,
    kerning_state: &str,
) -> SpacingSheet {
    let sheet = SpacingSheet::new(mtm, target, glyph, left, right, kerning_state);
    crate::app::begin_sheet(window, &sheet.window);
    sheet
}
