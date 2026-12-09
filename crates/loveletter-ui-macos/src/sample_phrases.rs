//! The "Sample Page Phrases" sheet: the font's own phrases for the printed
//! sample page, one per line, as `print phrases --set` keeps them. An empty
//! list returns the page to the built-in phrases, which the sheet shows
//! under the list.

use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSBackingStoreType, NSButton, NSColor, NSScrollView, NSTextField, NSTextView,
    NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{MainThreadMarker, NSPoint, NSRect, NSSize, NSString, ns_string};

const WIDTH: f64 = 520.0;
const HEIGHT: f64 = 340.0;
const MARGIN: f64 = 20.0;
const BUTTON_WIDTH: f64 = 90.0;
const BUTTON_HEIGHT: f64 = 32.0;

#[derive(Debug, Clone)]
pub struct SamplePhrasesSheet {
    pub window: Retained<NSWindow>,
    text: Retained<NSTextView>,
    error: Retained<NSTextField>,
}

impl SamplePhrasesSheet {
    /// Build the sheet with the font's own `phrases` and the `built_in` ones
    /// that the page sets while the list is empty. Buttons send their actions
    /// to `target`, which must respond to `saveSamplePhrases:` and
    /// `cancelSamplePhrases:`.
    pub fn new(
        mtm: MainThreadMarker,
        target: &AnyObject,
        phrases: &[String],
        built_in: &[String],
    ) -> Self {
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
        window.setTitle(&NSString::from_str(tr!("Sample Page Phrases")));
        window.setAccessibilityIdentifier(Some(&NSString::from_str(ids::SAMPLE_PHRASES_SHEET)));

        let inner = WIDTH - 2.0 * MARGIN;
        let about_height = 34.0;
        let about_top = HEIGHT - MARGIN;
        let about = NSTextField::wrappingLabelWithString(
            &NSString::from_str(tr!(
                "One phrase per line. Leave the list empty to print the built-in phrase of each script that the font draws."
            )),
            mtm,
        );
        about.setFrame(NSRect::new(
            NSPoint::new(MARGIN, about_top - about_height),
            NSSize::new(inner, about_height),
        ));

        let buttons_top = MARGIN - 6.0 + BUTTON_HEIGHT;
        let error_height = 34.0;
        let built_in_height = 50.0;
        let built_in_top = buttons_top + 6.0 + error_height + built_in_height;
        let list_top = about_top - about_height - 8.0;
        let list_bottom = built_in_top + 6.0;

        let scroll: Retained<NSScrollView> = NSTextView::scrollableTextView(mtm);
        scroll.setFrame(NSRect::new(
            NSPoint::new(MARGIN, list_bottom),
            NSSize::new(inner, list_top - list_bottom),
        ));
        scroll.setBorderType(objc2_app_kit::NSBorderType::BezelBorder);
        let text = scroll
            .documentView()
            .and_then(|v| v.downcast::<NSTextView>().ok())
            .unwrap_or_else(|| NSTextView::new(mtm));
        text.setString(&NSString::from_str(&phrases.join("\n")));
        text.setRichText(false);
        text.setAccessibilityIdentifier(Some(&NSString::from_str(ids::SAMPLE_PHRASES_TEXT)));
        text.setAccessibilityLabel(Some(&NSString::from_str(tr!("Phrases"))));

        let shown = NSTextField::wrappingLabelWithString(
            &NSString::from_str(&ids::sample_phrases_built_in(built_in)),
            mtm,
        );
        shown.setTextColor(Some(&NSColor::secondaryLabelColor()));
        shown.setFrame(NSRect::new(
            NSPoint::new(MARGIN, built_in_top - built_in_height),
            NSSize::new(inner, built_in_height),
        ));
        shown.setAccessibilityIdentifier(Some(&NSString::from_str(ids::SAMPLE_PHRASES_BUILT_IN)));

        let error = NSTextField::wrappingLabelWithString(ns_string!(""), mtm);
        error.setFrame(NSRect::new(
            NSPoint::new(MARGIN, buttons_top + 6.0),
            NSSize::new(inner, error_height),
        ));
        error.setTextColor(Some(&NSColor::systemRedColor()));
        error.setAccessibilityIdentifier(Some(&NSString::from_str(ids::SAMPLE_PHRASES_ERROR)));

        // SAFETY: the selector is implemented by `target`, which outlives the sheet.
        let save = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Save")),
                Some(target),
                Some(sel!(saveSamplePhrases:)),
                mtm,
            )
        };
        save.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - BUTTON_WIDTH, MARGIN - 6.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        // Return types a new line in the list, so Save takes Command-Return.
        save.setKeyEquivalent(ns_string!("\r"));
        save.setKeyEquivalentModifierMask(objc2_app_kit::NSEventModifierFlags::Command);
        save.setAccessibilityIdentifier(Some(&NSString::from_str(ids::SAMPLE_PHRASES_SAVE)));
        // SAFETY: as for `save`.
        let cancel = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Cancel")),
                Some(target),
                Some(sel!(cancelSamplePhrases:)),
                mtm,
            )
        };
        cancel.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - 2.0 * BUTTON_WIDTH - 8.0, MARGIN - 6.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        cancel.setKeyEquivalent(ns_string!("\u{1b}"));
        cancel.setAccessibilityIdentifier(Some(&NSString::from_str(ids::SAMPLE_PHRASES_CANCEL)));

        if let Some(content) = window.contentView() {
            content.addSubview(&about);
            content.addSubview(&scroll);
            content.addSubview(&shown);
            content.addSubview(&error);
            content.addSubview(&cancel);
            content.addSubview(&save);
        }
        window.setInitialFirstResponder(Some(&text));
        SamplePhrasesSheet {
            window,
            text,
            error,
        }
    }

    /// The phrases as typed, one per line.
    pub fn phrases(&self) -> Vec<String> {
        self.text
            .string()
            .to_string()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    /// Show why Save was refused, in the sheet, so the person can fix it.
    pub fn show_error(&self, text: &str) {
        self.error.setStringValue(&NSString::from_str(text));
    }
}
