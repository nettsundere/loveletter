//! The About window: the logo, the name, the version, the author and a link
//! to the repository. It shows exactly what `loveletter version` reports, so
//! the two surfaces cannot disagree. It is a small titled window rather than AppKit's standard panel,
//! because a screen reader and the blackbox driver read its labels by identifier.

use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AllocAnyThread, MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityLinkRole, NSBackingStoreType, NSButton, NSColor, NSFont,
    NSImage, NSImageView, NSTextAlignment, NSTextField, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{MainThreadMarker, NSData, NSPoint, NSRect, NSSize, NSString, ns_string};

const WIDTH: f64 = 320.0;
const HEIGHT: f64 = 324.0;
const LOGO: f64 = 128.0;
const MARGIN: f64 = 20.0;

/// The same picture that the app icon uses: an envelope sealed with a red heart.
static LOGO_PNG: &[u8] = include_bytes!("../../../assets/icon-256.png");

#[derive(Debug)]
pub struct AboutWindow {
    pub window: Retained<NSWindow>,
}

impl AboutWindow {
    /// Build the window. Close sends `closeAbout:` to `target`, and the link
    /// to the repository sends `openRepository:`.
    pub fn new(mtm: MainThreadMarker, target: &AnyObject, version: &str) -> Self {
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
        window.setTitle(&NSString::from_str(tr!("About Loveletter")));
        window.setAccessibilityIdentifier(Some(&NSString::from_str(ids::ABOUT_WINDOW)));
        if std::env::var("LOVELETTER_UI_TEST").is_ok() {
            window.setAlphaValue(0.0);
        }
        let content = objc2_app_kit::NSView::new(mtm);
        window.setContentView(Some(&content));

        let mut y = HEIGHT - MARGIN - LOGO;
        let logo = NSImageView::new(mtm);
        logo.setFrame(NSRect::new(
            NSPoint::new((WIDTH - LOGO) / 2.0, y),
            NSSize::new(LOGO, LOGO),
        ));
        let data = NSData::with_bytes(LOGO_PNG);
        if let Some(image) = NSImage::initWithData(NSImage::alloc(), &data) {
            logo.setImage(Some(&image));
        }
        logo.setAccessibilityIdentifier(Some(&NSString::from_str(ids::ABOUT_LOGO)));
        logo.setAccessibilityLabel(Some(&NSString::from_str(tr!(
            "A cream envelope sealed with a red heart-shaped wax seal"
        ))));
        content.addSubview(&logo);

        let line = |text: &str, id: &str, size: f64, bold: bool, y: f64| -> Retained<NSTextField> {
            let label = NSTextField::labelWithString(&NSString::from_str(text), mtm);
            label.setAlignment(NSTextAlignment::Center);
            let font = if bold {
                NSFont::boldSystemFontOfSize(size)
            } else {
                NSFont::systemFontOfSize(size)
            };
            label.setFont(Some(&font));
            label.setFrame(NSRect::new(
                NSPoint::new(MARGIN, y),
                NSSize::new(WIDTH - 2.0 * MARGIN, size + 8.0),
            ));
            label.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
            content.addSubview(&label);
            label
        };
        y -= 34.0;
        line(ids::APP_TITLE, ids::ABOUT_NAME, 18.0, true, y);
        y -= 24.0;
        line(
            &ids::about_version_line(version),
            ids::ABOUT_VERSION,
            12.0,
            false,
            y,
        );
        y -= 22.0;
        let author = line(
            &ids::about_author_line(ids::APP_AUTHOR),
            ids::ABOUT_AUTHOR,
            12.0,
            false,
            y,
        );
        author.setTextColor(Some(&NSColor::secondaryLabelColor()));

        // The repository, as a link: a button without a border, in the
        // system's link colour, that shows the address. VoiceOver reads the
        // address and says that it is a link. Nothing opens until the person
        // presses it.
        y -= 26.0;
        // SAFETY: `openRepository:` is implemented by the application delegate.
        let repository = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(ids::APP_REPOSITORY),
                Some(target),
                Some(sel!(openRepository:)),
                mtm,
            )
        };
        repository.setBordered(false);
        repository.setFont(Some(&NSFont::systemFontOfSize(12.0)));
        repository.setContentTintColor(Some(&NSColor::linkColor()));
        repository.setFrame(NSRect::new(
            NSPoint::new(MARGIN, y),
            NSSize::new(WIDTH - 2.0 * MARGIN, 20.0),
        ));
        repository.setAccessibilityIdentifier(Some(&NSString::from_str(ids::ABOUT_REPOSITORY)));
        // SAFETY: the role is a constant string of AppKit.
        repository.setAccessibilityRole(Some(unsafe { NSAccessibilityLinkRole }));
        repository.setAccessibilityHelp(Some(&NSString::from_str(ids::about_repository_help())));
        repository.setToolTip(Some(&NSString::from_str(ids::about_repository_help())));
        content.addSubview(&repository);

        // SAFETY: `closeAbout:` is implemented by the application delegate.
        let close = unsafe {
            NSButton::buttonWithTitle_target_action(
                ns_string!("OK"),
                Some(target),
                Some(sel!(closeAbout:)),
                mtm,
            )
        };
        close.setFrame(NSRect::new(
            NSPoint::new((WIDTH - 80.0) / 2.0, MARGIN - 4.0),
            NSSize::new(80.0, 32.0),
        ));
        close.setKeyEquivalent(ns_string!("\r"));
        close.setAccessibilityIdentifier(Some(&NSString::from_str(ids::ABOUT_CLOSE)));
        content.addSubview(&close);

        Self { window }
    }
}
