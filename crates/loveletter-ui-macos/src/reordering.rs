//! The "Reordering" sheet. It sets which form of a reordered cluster the
//! current glyph is: the consonants of a conjunct, the position of a reduced
//! form, or the reph. The sheet edits the same descriptor that
//! `loveletter glyph set-reordering` takes, and Clear runs it with `--none`.

use loveletter_font::{HalfForm, Reordering};
use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSBackingStoreType, NSButton, NSColor, NSControlStateValueOff,
    NSControlStateValueOn, NSPopUpButton, NSTextAlignment, NSTextField, NSWindow,
    NSWindowStyleMask,
};
use objc2_foundation::{MainThreadMarker, NSArray, NSPoint, NSRect, NSSize, NSString, ns_string};

const WIDTH: f64 = 420.0;
const HEIGHT: f64 = 230.0;
const MARGIN: f64 = 20.0;
const ROW_HEIGHT: f64 = 22.0;
const ROW_GAP: f64 = 12.0;
const BUTTON_WIDTH: f64 = 90.0;
const BUTTON_HEIGHT: f64 = 32.0;

/// The sheet window and the controls the app reads back from it.
#[derive(Debug, Clone)]
pub struct ReorderingSheet {
    pub window: Retained<NSWindow>,
    conjunct_of: Retained<NSTextField>,
    half_form: Retained<NSPopUpButton>,
    reph: Retained<NSButton>,
    error: Retained<NSTextField>,
}

impl ReorderingSheet {
    /// Build the sheet, filled with the glyph's current descriptor. Buttons
    /// send their actions to `target`, which must respond to
    /// `reorderingApply:`, `reorderingClear:` and `reorderingCancel:`.
    pub fn new(mtm: MainThreadMarker, target: &AnyObject, current: Option<&Reordering>) -> Self {
        // The caption column fits the captions in the current language.
        let columns = crate::form::Columns::fit(
            mtm,
            WIDTH,
            MARGIN,
            &[tr!("Conjunct of:"), tr!("Form:")],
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
        window.setTitle(&NSString::from_str(tr!("Reordering")));
        window.setAccessibilityIdentifier(Some(&NSString::from_str(ids::REORDERING_SHEET)));

        let caption = |title: &str, y: f64| {
            crate::form::caption(mtm, title, MARGIN, y, label_width, NSTextAlignment::Right)
        };

        // A conjunct: the consonants it is built from, in order.
        let y = HEIGHT - MARGIN - ROW_HEIGHT;
        let conjunct_caption = caption(tr!("Conjunct of:"), y);
        let conjunct_text = current
            .map(|r| r.conjunct_of.join(", "))
            .unwrap_or_default();
        let conjunct_of =
            NSTextField::textFieldWithString(&NSString::from_str(&conjunct_text), mtm);
        conjunct_of.setFrame(NSRect::new(
            NSPoint::new(field_x, y),
            NSSize::new(field_width, ROW_HEIGHT),
        ));
        conjunct_of.setPlaceholderString(Some(ns_string!("ka, ssa")));
        conjunct_of
            .setAccessibilityIdentifier(Some(&NSString::from_str(ids::REORDERING_CONJUNCT_OF)));
        conjunct_of.setAccessibilityLabel(Some(&NSString::from_str(tr!(
            "Consonants of the conjunct, comma separated"
        ))));

        // A reduced form: where it sits.
        let y = y - ROW_GAP - ROW_HEIGHT;
        let form_caption = caption(tr!("Form:"), y);
        let half_form = NSPopUpButton::initWithFrame_pullsDown(
            NSPopUpButton::alloc(mtm),
            NSRect::new(
                NSPoint::new(field_x - 4.0, y - 1.0),
                NSSize::new(field_width + 4.0, 24.0),
            ),
            false,
        );
        let titles: Vec<Retained<NSString>> = ids::HALF_FORMS
            .iter()
            .map(|w| NSString::from_str(w))
            .collect();
        half_form.addItemsWithTitles(&NSArray::from_retained_slice(&titles));
        let selected = current
            .and_then(|r| r.half_form)
            .and_then(|f| ids::HALF_FORMS.iter().position(|w| *w == f.word()))
            .unwrap_or(0);
        half_form.selectItemAtIndex(selected as isize);
        half_form.setAccessibilityIdentifier(Some(&NSString::from_str(ids::REORDERING_HALF_FORM)));
        half_form.setAccessibilityLabel(Some(&NSString::from_str(tr!(
            "Position of the reduced form"
        ))));

        // The reph.
        let y = y - ROW_GAP - ROW_HEIGHT;
        // SAFETY: the checkbox has no target; its state is read on Apply.
        let reph = unsafe {
            NSButton::checkboxWithTitle_target_action(
                &NSString::from_str(tr!("Reph: the ra and virama that head a cluster")),
                None,
                None,
                mtm,
            )
        };
        reph.setFrame(NSRect::new(
            NSPoint::new(field_x, y),
            NSSize::new(field_width, ROW_HEIGHT),
        ));
        reph.setState(if current.is_some_and(|r| r.reph) {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
        reph.setAccessibilityIdentifier(Some(&NSString::from_str(ids::REORDERING_REPH)));

        let buttons_top = MARGIN - 6.0 + BUTTON_HEIGHT;
        let error = NSTextField::wrappingLabelWithString(ns_string!(""), mtm);
        error.setFrame(NSRect::new(
            NSPoint::new(field_x, buttons_top + 4.0),
            NSSize::new(field_width, (y - ROW_GAP - buttons_top - 4.0).max(18.0)),
        ));
        error.setTextColor(Some(&NSColor::systemRedColor()));
        error.setAccessibilityIdentifier(Some(&NSString::from_str(ids::REORDERING_ERROR)));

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
            ids::REORDERING_APPLY,
            sel!(reorderingApply:),
            WIDTH - MARGIN - BUTTON_WIDTH,
        );
        apply.setKeyEquivalent(ns_string!("\r"));
        let cancel = button(
            tr!("Cancel"),
            ids::REORDERING_CANCEL,
            sel!(reorderingCancel:),
            WIDTH - MARGIN - 2.0 * BUTTON_WIDTH - 8.0,
        );
        cancel.setKeyEquivalent(ns_string!("\u{1b}"));
        // Clear sits apart on the left, because it runs `--none` and does not
        // apply the fields.
        let clear = button(
            tr!("Clear"),
            ids::REORDERING_CLEAR,
            sel!(reorderingClear:),
            MARGIN,
        );

        if let Some(content) = window.contentView() {
            content.addSubview(&conjunct_caption);
            content.addSubview(&conjunct_of);
            content.addSubview(&form_caption);
            content.addSubview(&half_form);
            content.addSubview(&reph);
            content.addSubview(&error);
            content.addSubview(&clear);
            content.addSubview(&cancel);
            content.addSubview(&apply);
        }
        window.setInitialFirstResponder(Some(&conjunct_of));

        ReorderingSheet {
            window,
            conjunct_of,
            half_form,
            reph,
            error,
        }
    }

    /// The descriptor that the fields describe. The op checks whether it
    /// names one form and no more.
    pub fn reordering(&self) -> Reordering {
        let conjunct_of = self
            .conjunct_of
            .stringValue()
            .to_string()
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
        let index = usize::try_from(self.half_form.indexOfSelectedItem()).unwrap_or(0);
        let half_form = ids::HALF_FORMS
            .get(index)
            .and_then(|w| HalfForm::of_word(w));
        Reordering {
            conjunct_of,
            half_form,
            reph: self.reph.state() == NSControlStateValueOn,
        }
    }

    /// Show why Apply was refused, in the sheet, so the user can fix the input.
    pub fn show_error(&self, text: &str) {
        self.error.setStringValue(&NSString::from_str(text));
    }
}
