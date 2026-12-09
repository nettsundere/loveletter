//! The Settings window, where the person chooses the language of the app.
//! It writes the same `settings.json` that `loveletter settings set language`
//! writes. The app reads that file again on every tick, so a change from
//! either side shows at once in every open window.

use loveletter_font::{Language, Settings};
use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSBackingStoreType, NSPopUpButton, NSTextAlignment, NSTextField, NSWindow,
    NSWindowStyleMask,
};
use objc2_foundation::{MainThreadMarker, NSPoint, NSRect, NSSize, NSString};

const WIDTH: f64 = 400.0;
const HEIGHT: f64 = 130.0;
const MARGIN: f64 = 20.0;

#[derive(Debug)]
pub struct SettingsWindow {
    pub window: Retained<NSWindow>,
    caption: Retained<NSTextField>,
    language: Retained<NSPopUpButton>,
    note: Retained<NSTextField>,
}

impl SettingsWindow {
    /// Build the window. Choosing a language sends `chooseLanguage:` to `target`.
    pub fn new(mtm: MainThreadMarker, target: &AnyObject) -> Self {
        // SAFETY: standard initialiser; `setReleasedWhenClosed(false)` keeps
        // ownership with our Retained handle instead of AppKit.
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(WIDTH, HEIGHT)),
                NSWindowStyleMask::Titled | NSWindowStyleMask::Closable,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        // SAFETY: see above.
        unsafe { window.setReleasedWhenClosed(false) };
        window.setAccessibilityIdentifier(Some(&NSString::from_str(ids::SETTINGS_WINDOW)));
        if std::env::var("LOVELETTER_UI_TEST").is_ok() {
            window.setAlphaValue(0.0);
        }
        let content = objc2_app_kit::NSView::new(mtm);
        window.setContentView(Some(&content));

        let row_y = HEIGHT - MARGIN - 28.0;
        let caption = NSTextField::labelWithString(&NSString::from_str(""), mtm);
        caption.setAlignment(NSTextAlignment::Right);
        caption.setFrame(NSRect::new(
            NSPoint::new(MARGIN, row_y + 4.0),
            NSSize::new(100.0, 20.0),
        ));
        content.addSubview(&caption);

        let language = NSPopUpButton::initWithFrame_pullsDown(
            NSPopUpButton::alloc(mtm),
            NSRect::new(
                NSPoint::new(MARGIN + 108.0, row_y),
                NSSize::new(WIDTH - 2.0 * MARGIN - 108.0, 28.0),
            ),
            false,
        );
        language.setAccessibilityIdentifier(Some(&NSString::from_str(ids::SETTINGS_LANGUAGE)));
        // SAFETY: `chooseLanguage:` is implemented by the application delegate.
        unsafe {
            language.setTarget(Some(target));
            language.setAction(Some(sel!(chooseLanguage:)));
        }
        content.addSubview(&language);

        let note = NSTextField::wrappingLabelWithString(&NSString::from_str(""), mtm);
        note.setFrame(NSRect::new(
            NSPoint::new(MARGIN + 108.0, MARGIN - 4.0),
            NSSize::new(WIDTH - 2.0 * MARGIN - 108.0, 44.0),
        ));
        content.addSubview(&note);

        let this = Self {
            window,
            caption,
            language,
            note,
        };
        this.recaption(Settings::load().language);
        this
    }

    /// Write every caption in the current language, and show `chosen`
    /// (`None` is System) as the popup's selection.
    pub fn recaption(&self, chosen: Option<Language>) {
        self.window.setTitle(&NSString::from_str(tr!("Settings")));
        self.caption
            .setStringValue(&NSString::from_str(tr!("Language:")));
        self.note.setStringValue(&NSString::from_str(tr!(
            "The app speaks the system's language unless you choose one here."
        )));
        self.language.removeAllItems();
        self.language
            .addItemWithTitle(&NSString::from_str(tr!("System")));
        for l in Language::ALL {
            self.language
                .addItemWithTitle(&NSString::from_str(l.own_name()));
        }
        let index = chosen
            .and_then(|c| Language::ALL.iter().position(|l| *l == c))
            .map_or(0, |i| i as isize + 1);
        self.language.selectItemAtIndex(index);
    }

    /// The language that the popup shows: `None` for System.
    pub fn chosen(&self) -> Option<Language> {
        let index = self.language.indexOfSelectedItem();
        usize::try_from(index - 1)
            .ok()
            .and_then(|i| Language::ALL.get(i).copied())
    }
}
