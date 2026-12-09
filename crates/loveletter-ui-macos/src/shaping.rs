//! The "Shaping" sheet sets which contextual form of a joining letter the
//! current glyph is. It shows two checkboxes, one for each join that the
//! glyph makes. It edits the same descriptor that
//! `loveletter glyph set-shaping` takes; Clear works as `--none`.

use loveletter_font::Shaping;
use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSBackingStoreType, NSButton, NSColor, NSControlStateValueOff,
    NSControlStateValueOn, NSFont, NSTextAlignment, NSTextField, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{MainThreadMarker, NSPoint, NSRect, NSSize, NSString, ns_string};

const WIDTH: f64 = 420.0;
const HEIGHT: f64 = 210.0;
const MARGIN: f64 = 20.0;
const ROW_HEIGHT: f64 = 22.0;
const ROW_GAP: f64 = 6.0;
const BUTTON_WIDTH: f64 = 90.0;
const BUTTON_HEIGHT: f64 = 32.0;

/// The sheet window and the controls that the app reads back from it.
#[derive(Debug, Clone)]
pub struct ShapingSheet {
    pub window: Retained<NSWindow>,
    join_left: Retained<NSButton>,
    join_right: Retained<NSButton>,
    error: Retained<NSTextField>,
}

impl ShapingSheet {
    /// Build the sheet, filled with the glyph's current descriptor. Buttons
    /// send their actions to `target`, which must respond to
    /// `shapingApply:`, `shapingClear:` and `shapingCancel:`.
    pub fn new(mtm: MainThreadMarker, target: &AnyObject, current: Option<Shaping>) -> Self {
        // The caption column follows the captions in the current language.
        let columns = crate::form::Columns::fit(mtm, WIDTH, MARGIN, &[tr!("Joins:")], 90.0);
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
        window.setTitle(&NSString::from_str(tr!("Shaping")));
        window.setAccessibilityIdentifier(Some(&NSString::from_str(ids::SHAPING_SHEET)));

        let y = HEIGHT - MARGIN - ROW_HEIGHT;
        let caption = crate::form::caption(
            mtm,
            tr!("Joins:"),
            MARGIN,
            y,
            label_width,
            NSTextAlignment::Right,
        );
        // SAFETY: the checkboxes have no target; their state is read on Apply.
        let checkbox = |title: &str, id: &str, on: bool, y: f64| {
            let b = unsafe {
                NSButton::checkboxWithTitle_target_action(
                    &NSString::from_str(title),
                    None,
                    None,
                    mtm,
                )
            };
            b.setFrame(NSRect::new(
                NSPoint::new(field_x, y),
                NSSize::new(field_width, ROW_HEIGHT),
            ));
            b.setState(if on {
                NSControlStateValueOn
            } else {
                NSControlStateValueOff
            });
            b.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
            b
        };
        let join_left = checkbox(
            tr!("Joins to the left"),
            ids::SHAPING_JOIN_LEFT,
            current.is_some_and(|s| s.join_left),
            y,
        );
        let y = y - ROW_HEIGHT - ROW_GAP;
        let join_right = checkbox(
            tr!("Joins to the right"),
            ids::SHAPING_JOIN_RIGHT,
            current.is_some_and(|s| s.join_right),
            y,
        );
        // A note on what the four combinations mean, so that nobody has to
        // remember.
        let y = y - ROW_HEIGHT - ROW_GAP;
        let hint = NSTextField::wrappingLabelWithString(
            &NSString::from_str(tr!(
                "Neither is the isolated form, both the medial; left alone is the initial, right alone the final."
            )),
            mtm,
        );
        hint.setFrame(NSRect::new(
            NSPoint::new(field_x, y - 14.0),
            NSSize::new(field_width, ROW_HEIGHT + 14.0),
        ));
        hint.setFont(Some(&NSFont::systemFontOfSize(11.0)));
        hint.setTextColor(Some(&NSColor::secondaryLabelColor()));

        let buttons_top = MARGIN - 6.0 + BUTTON_HEIGHT;
        let error = NSTextField::wrappingLabelWithString(ns_string!(""), mtm);
        error.setFrame(NSRect::new(
            NSPoint::new(field_x, buttons_top + 4.0),
            NSSize::new(
                field_width,
                (y - 14.0 - ROW_GAP - buttons_top - 4.0).max(18.0),
            ),
        ));
        error.setTextColor(Some(&NSColor::systemRedColor()));
        error.setAccessibilityIdentifier(Some(&NSString::from_str(ids::SHAPING_ERROR)));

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
            tr!("Apply"),
            ids::SHAPING_APPLY,
            sel!(shapingApply:),
            WIDTH - MARGIN - BUTTON_WIDTH,
        );
        apply.setKeyEquivalent(ns_string!("\r"));
        let cancel = button(
            tr!("Cancel"),
            ids::SHAPING_CANCEL,
            sel!(shapingCancel:),
            WIDTH - MARGIN - 2.0 * BUTTON_WIDTH - 8.0,
        );
        cancel.setKeyEquivalent(ns_string!("\u{1b}"));
        // Clear sits apart on the left: it works as `--none`, not as a way to
        // apply.
        let clear = button(
            tr!("Clear"),
            ids::SHAPING_CLEAR,
            sel!(shapingClear:),
            MARGIN,
        );

        if let Some(content) = window.contentView() {
            content.addSubview(&caption);
            content.addSubview(&join_left);
            content.addSubview(&join_right);
            content.addSubview(&hint);
            content.addSubview(&error);
            content.addSubview(&clear);
            content.addSubview(&cancel);
            content.addSubview(&apply);
        }
        window.setInitialFirstResponder(Some(&join_left));

        ShapingSheet {
            window,
            join_left,
            join_right,
            error,
        }
    }

    /// The descriptor that the checkboxes describe.
    pub fn shaping(&self) -> Shaping {
        Shaping {
            join_left: self.join_left.state() == NSControlStateValueOn,
            join_right: self.join_right.state() == NSControlStateValueOn,
        }
    }

    /// Show why Apply was refused, in the sheet, so the user can fix the input.
    pub fn show_error(&self, text: &str) {
        self.error.setStringValue(&NSString::from_str(text));
    }
}
