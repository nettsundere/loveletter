//! The "Set Kern Pair" sheet: the person enters two glyphs and the kerning value
//! between them, then presses Apply. These are the same three inputs that
//! `loveletter kern set` takes.
//!
//! Under the fields, the sheet draws the pair at the value being typed, before
//! anything is written (what `kern try` draws for one value). After Apply, the sheet
//! names the pairs that the voice re-kerned along with the hand pair (`rekerned_pairs`
//! of `kern set`). Keep Only This Pair undoes that re-kern and keeps the pair, as
//! `kern set --no-rekern` does.
//!
//! Tick Vertical to kern a column pair instead, as `kern set --vertical` does. The
//! captions then say Upper and Lower, and the preview draws the column. Apply is one
//! undo step that re-kerns nothing, so the sheet closes once the pair is set.

use std::cell::RefCell;
use std::rc::Rc;

use loveletter_font::Op;
use loveletter_render::Scene;
use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSBackingStoreType, NSButton, NSColor, NSControlStateValueOn, NSTextAlignment,
    NSTextField, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{MainThreadMarker, NSPoint, NSRect, NSSize, NSString, ns_string};

use crate::preview::PreviewView;

const WIDTH: f64 = 460.0;
const HEIGHT: f64 = 430.0;
const MARGIN: f64 = 20.0;
const ROW_HEIGHT: f64 = 22.0;
const ROW_GAP: f64 = 12.0;
const BUTTON_WIDTH: f64 = 90.0;
const KEEP_ONLY_WIDTH: f64 = 170.0;
const BUTTON_HEIGHT: f64 = 32.0;
/// The height of the preview that draws the pair at the value being typed.
const PREVIEW_HEIGHT: f64 = 96.0;
/// The height of a line of wrapping text.
const LINE_HEIGHT: f64 = 17.0;

/// What Apply set, kept for Keep Only This Pair: the change to the hand pair,
/// the history entry that it made, and how many pairs it re-kerned.
#[derive(Debug, Clone)]
pub struct Applied {
    pub op: Op,
    pub id: u64,
    pub left: String,
    pub right: String,
    pub rekerned: usize,
}

/// The sheet window and the controls the app reads back from it.
#[derive(Debug, Clone)]
pub struct KernSetSheet {
    pub window: Retained<NSWindow>,
    pub left: Retained<NSTextField>,
    pub right: Retained<NSTextField>,
    pub value: Retained<NSTextField>,
    /// The Vertical box. When it is ticked, the pair is a column (upper over lower).
    vertical: Retained<NSButton>,
    /// The captions of the two sides, relabelled Upper/Lower in Vertical mode.
    left_caption: Retained<NSTextField>,
    right_caption: Retained<NSTextField>,
    preview: Retained<PreviewView>,
    rekerned: Retained<NSTextField>,
    keep_only: Retained<NSButton>,
    cancel: Retained<NSButton>,
    error: Retained<NSTextField>,
    /// The fields as last drawn, `left|right|value`. With it, the tick draws a value
    /// that was set from outside the field editor.
    drawn: Rc<RefCell<String>>,
    /// What the last Apply set, while Keep Only This Pair is offered.
    applied: Rc<RefCell<Option<Applied>>>,
}

impl KernSetSheet {
    /// Build the sheet. Buttons send their actions to `target`, which must
    /// respond to `kernSetApply:`, `kernSetCancel:`, `kernSetKeepOnly:` and
    /// `kernSetVertical:`.
    pub fn new(mtm: MainThreadMarker, target: &AnyObject) -> Self {
        // The caption column is as wide as the captions in the current language.
        let columns = crate::form::Columns::fit(
            mtm,
            WIDTH,
            MARGIN,
            &[
                tr!("Left:"),
                tr!("Lower:"),
                tr!("Right:"),
                tr!("Upper:"),
                tr!("Value:"),
            ],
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
        window.setTitle(&NSString::from_str(tr!("Set Kern Pair")));
        window.setAccessibilityIdentifier(Some(&NSString::from_str(ids::KERN_SET_SHEET)));

        // The Vertical box. When it is ticked, the pair is a column, the captions
        // say Upper and Lower, and the preview draws the column.
        let mut y = HEIGHT - MARGIN - ROW_HEIGHT;
        // SAFETY: the selector is implemented by `target`, which outlives the sheet.
        let vertical = unsafe {
            NSButton::checkboxWithTitle_target_action(
                &NSString::from_str(tr!("Vertical")),
                Some(target),
                Some(sel!(kernSetVertical:)),
                mtm,
            )
        };
        vertical.setFrame(NSRect::new(
            NSPoint::new(field_x, y),
            NSSize::new(field_width, ROW_HEIGHT),
        ));
        vertical.setAccessibilityIdentifier(Some(&NSString::from_str(ids::KERN_SET_VERTICAL)));
        vertical.setAccessibilityLabel(Some(&NSString::from_str(tr!("Vertical"))));
        y -= ROW_HEIGHT + ROW_GAP;
        let (left, left_caption) =
            Self::row(mtm, columns, &window, y, tr!("Left:"), ids::KERN_SET_LEFT);
        y -= ROW_HEIGHT + ROW_GAP;
        let (right, right_caption) =
            Self::row(mtm, columns, &window, y, tr!("Right:"), ids::KERN_SET_RIGHT);
        y -= ROW_HEIGHT + ROW_GAP;
        let (value, _) = Self::row(mtm, columns, &window, y, tr!("Value:"), ids::KERN_SET_VALUE);

        // The pair at the value being typed. It uses the same canvas as the preview
        // strip, and its name lets the test compare it with the CLI's `kern try`.
        y -= ROW_GAP + PREVIEW_HEIGHT;
        let preview = PreviewView::named(
            mtm,
            NSRect::new(
                NSPoint::new(field_x, y),
                NSSize::new(field_width, PREVIEW_HEIGHT),
            ),
            ids::KERN_SET_PREVIEW,
            tr!("Preview"),
        );
        preview.show(None, &ids::preview_value("-"));

        // After Apply, this line names what else moved.
        y -= 6.0 + 2.0 * LINE_HEIGHT;
        let rekerned = NSTextField::wrappingLabelWithString(ns_string!(""), mtm);
        rekerned.setFrame(NSRect::new(
            NSPoint::new(field_x, y),
            NSSize::new(field_width, 2.0 * LINE_HEIGHT),
        ));
        rekerned.setTextColor(Some(&NSColor::secondaryLabelColor()));
        rekerned.setAccessibilityIdentifier(Some(&NSString::from_str(ids::KERN_SET_REKERNED)));

        let buttons_top = MARGIN - 6.0 + BUTTON_HEIGHT;
        let error = NSTextField::wrappingLabelWithString(ns_string!(""), mtm);
        error.setFrame(NSRect::new(
            NSPoint::new(field_x, buttons_top + 4.0),
            NSSize::new(
                field_width,
                (y - ROW_GAP - buttons_top - 4.0).max(LINE_HEIGHT),
            ),
        ));
        error.setTextColor(Some(&NSColor::systemRedColor()));
        error.setAccessibilityIdentifier(Some(&NSString::from_str(ids::KERN_SET_ERROR)));

        // SAFETY: the selector is implemented by `target`, which outlives the sheet.
        let apply = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Apply")),
                Some(target),
                Some(sel!(kernSetApply:)),
                mtm,
            )
        };
        apply.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - BUTTON_WIDTH, MARGIN - 6.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        apply.setKeyEquivalent(ns_string!("\r"));
        apply.setAccessibilityIdentifier(Some(&NSString::from_str(ids::KERN_SET_APPLY)));
        // SAFETY: as for `apply`.
        let cancel = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Cancel")),
                Some(target),
                Some(sel!(kernSetCancel:)),
                mtm,
            )
        };
        cancel.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - 2.0 * BUTTON_WIDTH - 8.0, MARGIN - 6.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        cancel.setKeyEquivalent(ns_string!("\u{1b}"));
        cancel.setAccessibilityIdentifier(Some(&NSString::from_str(ids::KERN_SET_CANCEL)));
        // SAFETY: as for `apply`.
        let keep_only = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Keep Only This Pair")),
                Some(target),
                Some(sel!(kernSetKeepOnly:)),
                mtm,
            )
        };
        keep_only.setFrame(NSRect::new(
            NSPoint::new(MARGIN, MARGIN - 6.0),
            NSSize::new(KEEP_ONLY_WIDTH, BUTTON_HEIGHT),
        ));
        keep_only.setAccessibilityIdentifier(Some(&NSString::from_str(ids::KERN_SET_KEEP_ONLY)));
        keep_only.setHidden(true);

        if let Some(content) = window.contentView() {
            content.addSubview(&vertical);
            content.addSubview(&preview);
            content.addSubview(&rekerned);
            content.addSubview(&error);
            content.addSubview(&keep_only);
            content.addSubview(&cancel);
            content.addSubview(&apply);
        }
        window.setInitialFirstResponder(Some(&left));

        KernSetSheet {
            window,
            left,
            right,
            value,
            vertical,
            left_caption,
            right_caption,
            preview,
            rekerned,
            keep_only,
            cancel,
            error,
            drawn: Rc::new(RefCell::new(String::new())),
            applied: Rc::new(RefCell::new(None)),
        }
    }

    /// A labelled editable text field on one row of the form, and its
    /// caption, kept so that the Vertical mode can relabel it.
    fn row(
        mtm: MainThreadMarker,
        columns: crate::form::Columns,
        window: &NSWindow,
        y: f64,
        label: &str,
        id: &str,
    ) -> (Retained<NSTextField>, Retained<NSTextField>) {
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
        (field, caption)
    }

    /// The three fields, so that the app can observe typing in them.
    pub fn fields(&self) -> [&NSTextField; 3] {
        [&self.left, &self.right, &self.value]
    }

    /// The fields as typed: `(left, right, value)`.
    pub fn typed(&self) -> (String, String, String) {
        (
            self.left.stringValue().to_string(),
            self.right.stringValue().to_string(),
            self.value.stringValue().to_string(),
        )
    }

    /// Whether the sheet is in its Vertical mode, where the pair is a column.
    pub fn vertical(&self) -> bool {
        self.vertical.state() == NSControlStateValueOn
    }

    /// Relabel the two sides for the mode: Upper/Lower in a column,
    /// Left/Right on a line, for the eye and for a screen reader.
    pub fn apply_vertical_labels(&self) {
        let (l, r) = if self.vertical() {
            (tr!("Upper:"), tr!("Lower:"))
        } else {
            (tr!("Left:"), tr!("Right:"))
        };
        self.left_caption.setStringValue(&NSString::from_str(l));
        self.right_caption.setStringValue(&NSString::from_str(r));
        self.left
            .setAccessibilityLabel(Some(&NSString::from_str(l.trim_end_matches(':'))));
        self.right
            .setAccessibilityLabel(Some(&NSString::from_str(r.trim_end_matches(':'))));
    }

    /// The fields and the mode as last drawn. With this key, the tick draws a value
    /// set from outside the field editor, or a mode switched outside its action.
    fn drawn_key(&self) -> String {
        let (l, r, v) = self.typed();
        format!("{l}|{r}|{v}|{}", self.vertical())
    }

    /// Whether the fields or the mode differ from what the preview last drew.
    pub fn behind(&self) -> bool {
        *self.drawn.borrow() != self.drawn_key()
    }

    /// Draw the pair at the typed value: draw `scene`, with `value` as its accessible
    /// value (`preview_value` for a line, `preview_column_value` for a column).
    /// Draw nothing (`None`, "-") while the fields do not yet
    /// name a pair that the font draws.
    pub fn draw(&self, scene: Option<Scene>, value: &str) {
        *self.drawn.borrow_mut() = self.drawn_key();
        self.preview.show(scene, value);
    }

    /// After Apply, show what else moved, and offer to keep only the pair.
    /// When no pair was re-kerned, the sheet closes instead, so this is called
    /// only when there is something to show.
    pub fn show_applied(&self, applied: Applied, line: &str) {
        self.rekerned.setStringValue(&NSString::from_str(line));
        self.error.setStringValue(ns_string!(""));
        self.keep_only.setHidden(false);
        // The pair is set, so the button that closes the sheet is Done, not Cancel.
        self.cancel.setTitle(&NSString::from_str(tr!("Done")));
        *self.applied.borrow_mut() = Some(applied);
    }

    /// What the last Apply set, taken for Keep Only This Pair.
    pub fn take_applied(&self) -> Option<Applied> {
        self.applied.borrow_mut().take()
    }

    /// After Keep Only This Pair, show once that only the pair stays.
    pub fn show_kept_only(&self, line: &str) {
        self.rekerned.setStringValue(&NSString::from_str(line));
        self.keep_only.setHidden(true);
    }

    /// Keep Only This Pair could not be done, because what Apply set is gone
    /// (its change was undone before the refusal). So the button is hidden,
    /// rather than staying enabled for a press that would do nothing.
    pub fn hide_keep_only(&self) {
        self.keep_only.setHidden(true);
    }

    /// Show why Apply was refused, in the sheet, so the user can fix the input.
    pub fn show_error(&self, text: &str) {
        self.error.setStringValue(&NSString::from_str(text));
    }
}
