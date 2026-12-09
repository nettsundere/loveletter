//! The "Add Glyphs from Template" sheet: every built-in template, each with
//! how many glyphs it would add to the font, the same move that
//! `loveletter font add-template <name>` makes. A template that the font
//! already has in full is shown disabled, so that the list never changes
//! shape.

use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSBackingStoreType, NSButton, NSColor, NSControlStateValueOff,
    NSControlStateValueOn, NSTextField, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{MainThreadMarker, NSPoint, NSRect, NSSize, NSString, ns_string};

const WIDTH: f64 = 460.0;
const MARGIN: f64 = 20.0;
const INTRO_HEIGHT: f64 = 36.0;
const ROW_HEIGHT: f64 = 22.0;
const ROW_GAP: f64 = 4.0;
const ERROR_HEIGHT: f64 = 36.0;
const BUTTON_WIDTH: f64 = 90.0;
const BUTTON_HEIGHT: f64 = 32.0;

/// One template in the sheet: its name, its script, and how many glyphs it
/// would add (`0` for a template that the font has in full).
#[derive(Debug, Clone)]
pub struct TemplateChoice {
    pub name: String,
    pub script: String,
    pub missing: usize,
}

/// The sheet window and the controls that the app reads back from it.
#[derive(Debug, Clone)]
pub struct AddTemplateSheet {
    pub window: Retained<NSWindow>,
    choices: Vec<(TemplateChoice, Retained<NSButton>)>,
    error: Retained<NSTextField>,
}

impl AddTemplateSheet {
    /// Build the sheet. Buttons send their actions to `target`, which must
    /// respond to `addTemplateAdd:`, `addTemplateCancel:` and
    /// `addTemplateChoose:`.
    pub fn new(mtm: MainThreadMarker, target: &AnyObject, choices: Vec<TemplateChoice>) -> Self {
        let rows = choices.len() as f64;
        let height = MARGIN
            + INTRO_HEIGHT
            + rows * (ROW_HEIGHT + ROW_GAP)
            + ERROR_HEIGHT
            + BUTTON_HEIGHT
            + MARGIN;
        // SAFETY: standard initialiser; `setReleasedWhenClosed(false)` keeps
        // ownership with our Retained handle instead of AppKit.
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(WIDTH, height)),
                NSWindowStyleMask::Titled,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        // SAFETY: see above.
        unsafe { window.setReleasedWhenClosed(false) };
        window.setTitle(&NSString::from_str(tr!("Add Glyphs from Template")));
        window.setAccessibilityIdentifier(Some(&NSString::from_str(ids::ADD_TEMPLATE_SHEET)));

        let inner = WIDTH - 2.0 * MARGIN;
        let mut y = height - MARGIN - INTRO_HEIGHT;
        let intro = NSTextField::wrappingLabelWithString(
            &NSString::from_str(tr!(
                "Adds a placeholder for each glyph of the template the font does not have yet."
            )),
            mtm,
        );
        intro.setFrame(NSRect::new(
            NSPoint::new(MARGIN, y),
            NSSize::new(inner, INTRO_HEIGHT),
        ));

        // The first template with something to add starts chosen, so that Add
        // does something sensible straight away.
        let first = choices.iter().position(|c| c.missing > 0);
        let mut buttons = Vec::with_capacity(choices.len());
        for (i, choice) in choices.into_iter().enumerate() {
            y -= ROW_HEIGHT + ROW_GAP;
            // SAFETY: `addTemplateChoose:` is implemented by `target`, which
            // outlives the sheet. Radio buttons that share a superview and an
            // action form one group.
            let radio = unsafe {
                NSButton::radioButtonWithTitle_target_action(
                    &NSString::from_str(&ids::add_template_caption(&choice.script, choice.missing)),
                    Some(target),
                    Some(sel!(addTemplateChoose:)),
                    mtm,
                )
            };
            radio.setFrame(NSRect::new(
                NSPoint::new(MARGIN, y),
                NSSize::new(inner, ROW_HEIGHT),
            ));
            radio.setEnabled(choice.missing > 0);
            radio.setState(if Some(i) == first {
                NSControlStateValueOn
            } else {
                NSControlStateValueOff
            });
            radio.setAccessibilityIdentifier(Some(&NSString::from_str(&ids::add_template_choice(
                &choice.name,
            ))));
            buttons.push((choice, radio));
        }

        let buttons_top = MARGIN - 6.0 + BUTTON_HEIGHT;
        let error = NSTextField::wrappingLabelWithString(ns_string!(""), mtm);
        error.setFrame(NSRect::new(
            NSPoint::new(MARGIN, buttons_top + 4.0),
            NSSize::new(inner, ERROR_HEIGHT - 4.0),
        ));
        error.setTextColor(Some(&NSColor::systemRedColor()));
        error.setAccessibilityIdentifier(Some(&NSString::from_str(ids::ADD_TEMPLATE_ERROR)));

        // SAFETY: every selector is implemented by `target`, which outlives the sheet.
        let add = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Add")),
                Some(target),
                Some(sel!(addTemplateAdd:)),
                mtm,
            )
        };
        add.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - BUTTON_WIDTH, MARGIN - 6.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        add.setKeyEquivalent(ns_string!("\r"));
        add.setEnabled(first.is_some());
        add.setAccessibilityIdentifier(Some(&NSString::from_str(ids::ADD_TEMPLATE_ADD)));
        // SAFETY: as for `add`.
        let cancel = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Cancel")),
                Some(target),
                Some(sel!(addTemplateCancel:)),
                mtm,
            )
        };
        cancel.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - 2.0 * BUTTON_WIDTH - 8.0, MARGIN - 6.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        cancel.setKeyEquivalent(ns_string!("\u{1b}"));
        cancel.setAccessibilityIdentifier(Some(&NSString::from_str(ids::ADD_TEMPLATE_CANCEL)));

        if let Some(content) = window.contentView() {
            content.addSubview(&intro);
            for (_, radio) in &buttons {
                content.addSubview(radio);
            }
            content.addSubview(&error);
            content.addSubview(&cancel);
            content.addSubview(&add);
        }
        if let Some((_, radio)) = first.and_then(|i| buttons.get(i)) {
            window.setInitialFirstResponder(Some(radio));
        }

        AddTemplateSheet {
            window,
            choices: buttons,
            error,
        }
    }

    /// The template chosen now, if any.
    pub fn chosen(&self) -> Option<&TemplateChoice> {
        self.choices
            .iter()
            .find(|(_, radio)| radio.state() == NSControlStateValueOn)
            .map(|(choice, _)| choice)
    }

    /// Show in the sheet why Add was refused, so that the user can choose again.
    pub fn show_error(&self, text: &str) {
        self.error.setStringValue(&NSString::from_str(text));
    }
}
