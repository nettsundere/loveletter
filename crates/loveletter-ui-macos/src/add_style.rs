//! The "Add Style" sheet: a name, the style's place on the family's axes,
//! the style that it starts from, and whether it is drawn at its weight.
//! These are the same inputs that `loveletter font add-style` takes. When
//! the place is empty, the app reads it from the name as the CLI does. The
//! check box turned off is `--weight keep`.

use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSBackingStoreType, NSButton, NSColor, NSControlStateValueOn, NSPopUpButton,
    NSTextAlignment, NSTextField, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{MainThreadMarker, NSPoint, NSRect, NSSize, NSString, ns_string};

const WIDTH: f64 = 460.0;
const HEIGHT: f64 = 264.0;
const MARGIN: f64 = 20.0;
const ROW_HEIGHT: f64 = 22.0;
const ROW_GAP: f64 = 12.0;
const BUTTON_WIDTH: f64 = 90.0;
const BUTTON_HEIGHT: f64 = 32.0;

/// The sheet window and the controls the app reads back from it.
#[derive(Debug, Clone)]
pub struct AddStyleSheet {
    pub window: Retained<NSWindow>,
    pub name: Retained<NSTextField>,
    pub location: Retained<NSTextField>,
    pub from: Retained<NSPopUpButton>,
    at_weight: Retained<NSButton>,
    add: Retained<NSButton>,
    error: Retained<NSTextField>,
}

impl AddStyleSheet {
    /// Build the sheet. `styles` are the family's styles, with the one to
    /// start from (`current`) selected. Buttons send their actions to
    /// `target`, which must respond to `addStyleApply:` and `addStyleCancel:`.
    pub fn new(
        mtm: MainThreadMarker,
        target: &AnyObject,
        styles: &[String],
        current: &str,
    ) -> Self {
        // The caption column fits the width of the captions in the current language.
        let columns = crate::form::Columns::fit(
            mtm,
            WIDTH,
            MARGIN,
            &[tr!("Name:"), tr!("Place:"), tr!("Start from:")],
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
        window.setTitle(&NSString::from_str(tr!("Add Style")));
        window.setAccessibilityIdentifier(Some(&NSString::from_str(ids::ADD_STYLE_SHEET)));

        let mut y = HEIGHT - MARGIN - ROW_HEIGHT;
        let name = Self::field(mtm, columns, &window, y, tr!("Name:"), ids::ADD_STYLE_NAME);
        name.setPlaceholderString(Some(ns_string!("Bold")));
        y -= ROW_HEIGHT + ROW_GAP;
        let location = Self::field(
            mtm,
            columns,
            &window,
            y,
            tr!("Place:"),
            ids::ADD_STYLE_LOCATION,
        );
        location.setPlaceholderString(Some(&NSString::from_str(tr!(
            "Weight=700, Italic=1 — empty reads it off the name"
        ))));
        y -= ROW_HEIGHT + ROW_GAP;
        let caption = crate::form::caption(
            mtm,
            tr!("Start from:"),
            MARGIN,
            y,
            label_width,
            NSTextAlignment::Right,
        );
        let from = NSPopUpButton::initWithFrame_pullsDown(
            NSPopUpButton::alloc(mtm),
            NSRect::new(
                NSPoint::new(field_x, y - 2.0),
                NSSize::new(field_width, ROW_HEIGHT + 4.0),
            ),
            false,
        );
        for style in styles {
            from.addItemWithTitle(&NSString::from_str(style));
        }
        from.selectItemWithTitle(&NSString::from_str(current));
        from.setAccessibilityIdentifier(Some(&NSString::from_str(ids::ADD_STYLE_FROM)));
        y -= ROW_HEIGHT + ROW_GAP;
        // SAFETY: the check box has no target; its state is read on Add.
        let at_weight = unsafe {
            NSButton::checkboxWithTitle_target_action(
                &NSString::from_str(tr!("Draw at its weight")),
                None,
                None,
                mtm,
            )
        };
        at_weight.setFrame(NSRect::new(
            NSPoint::new(field_x, y),
            NSSize::new(field_width, ROW_HEIGHT),
        ));
        at_weight.setState(NSControlStateValueOn);
        at_weight.setToolTip(Some(&NSString::from_str(tr!(
            "Draws the new style at the weight its place says (Bold is 700): a wider pen, narrow letters keep their counters open, outlines no pen draws grow, and every glyph is spaced again. One undo step in the new style. Off: the drawing is copied as it is."
        ))));
        at_weight.setAccessibilityIdentifier(Some(&NSString::from_str(ids::ADD_STYLE_AT_WEIGHT)));

        let buttons_top = MARGIN - 6.0 + BUTTON_HEIGHT;
        let error = NSTextField::wrappingLabelWithString(ns_string!(""), mtm);
        error.setFrame(NSRect::new(
            NSPoint::new(field_x, buttons_top + 4.0),
            NSSize::new(
                field_width,
                (y - ROW_GAP - buttons_top - 4.0).max(ROW_HEIGHT),
            ),
        ));
        error.setTextColor(Some(&NSColor::systemRedColor()));
        error.setAccessibilityIdentifier(Some(&NSString::from_str(ids::ADD_STYLE_ERROR)));

        // SAFETY: the selector is implemented by `target`, which outlives the sheet.
        let add = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Add")),
                Some(target),
                Some(sel!(addStyleApply:)),
                mtm,
            )
        };
        add.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - BUTTON_WIDTH, MARGIN - 6.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        add.setKeyEquivalent(ns_string!("\r"));
        add.setAccessibilityIdentifier(Some(&NSString::from_str(ids::ADD_STYLE_APPLY)));
        // SAFETY: as for `add`.
        let cancel = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Cancel")),
                Some(target),
                Some(sel!(addStyleCancel:)),
                mtm,
            )
        };
        cancel.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - 2.0 * BUTTON_WIDTH - 8.0, MARGIN - 6.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        cancel.setKeyEquivalent(ns_string!("\u{1b}"));
        cancel.setAccessibilityIdentifier(Some(&NSString::from_str(ids::ADD_STYLE_CANCEL)));

        if let Some(content) = window.contentView() {
            content.addSubview(&caption);
            content.addSubview(&from);
            content.addSubview(&at_weight);
            content.addSubview(&error);
            content.addSubview(&cancel);
            content.addSubview(&add);
        }
        window.setInitialFirstResponder(Some(&name));

        AddStyleSheet {
            window,
            name,
            location,
            from,
            at_weight,
            add,
            error,
        }
    }

    /// A labelled, empty text field on one row of the form.
    fn field(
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

    /// The style to start from, as selected.
    pub fn start_style(&self) -> Option<String> {
        self.from.titleOfSelectedItem().map(|t| t.to_string())
    }

    /// The weight to draw the new style at: the weight of its place, or the
    /// drawing as it is when the check box is off.
    pub fn weight(&self) -> loveletter_format::StyleWeight {
        if self.at_weight.state() == NSControlStateValueOn {
            loveletter_format::StyleWeight::FromPlace
        } else {
            loveletter_format::StyleWeight::Keep
        }
    }

    /// Show why Add was refused, in the sheet, so the input can be fixed.
    pub fn show_error(&self, text: &str) {
        self.error.setTextColor(Some(&NSColor::systemRedColor()));
        self.error.setStringValue(&NSString::from_str(text));
    }

    /// Show the progress of the work (or that it was cancelled) in plain text,
    /// where a refusal would appear.
    pub fn show_progress(&self, text: &str) {
        self.error
            .setTextColor(Some(&NSColor::secondaryLabelColor()));
        self.error.setStringValue(&NSString::from_str(text));
    }

    /// While the style is being added, Add is disabled, and Cancel cancels the work.
    pub fn set_busy(&self, busy: bool) {
        self.add.setEnabled(!busy);
    }
}
