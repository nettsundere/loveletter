//! The "Export Web Specimen" sheet. The person chooses the folder to write
//! the specimen into, and which styles it holds: every style of the family
//! at first, or one. Then they press Export. These are the same inputs that
//! `loveletter font specimen --web [--style]` takes. The folder that the
//! sheet writes matches the CLI's, file for file.

use loveletter_ui_text::tr;
use std::path::{Path, PathBuf};

use loveletter_ui_ids as ids;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSBackingStoreType, NSButton, NSColor, NSPopUpButton, NSTextAlignment,
    NSTextField, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{MainThreadMarker, NSPoint, NSRect, NSSize, NSString, ns_string};

const WIDTH: f64 = 520.0;
const HEIGHT: f64 = 236.0;
const MARGIN: f64 = 20.0;
const ROW_HEIGHT: f64 = 22.0;
const BUTTON_WIDTH: f64 = 90.0;
const BUTTON_HEIGHT: f64 = 32.0;

#[derive(Debug, Clone)]
pub struct WebSpecimenSheet {
    pub window: Retained<NSWindow>,
    path: Retained<NSTextField>,
    style: Retained<NSPopUpButton>,
    /// The family's style names, the first style first.
    styles: Vec<String>,
    run: Retained<NSButton>,
    error: Retained<NSTextField>,
}

impl WebSpecimenSheet {
    /// Build the sheet for a family of `styles` (one name for a lone font).
    /// Buttons send their actions to `target`, which must respond to
    /// `chooseWebSpecimenPath:`, `runWebSpecimen:` and `cancelWebSpecimen:`.
    pub fn new(
        mtm: MainThreadMarker,
        target: &AnyObject,
        proposed: &Path,
        styles: Vec<String>,
    ) -> Self {
        // The caption column follows the captions in the current language.
        let columns =
            crate::form::Columns::fit(mtm, WIDTH, MARGIN, &[tr!("Folder:"), tr!("Style:")], 70.0);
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
        window.setTitle(&NSString::from_str(tr!("Export Web Specimen")));
        window.setAccessibilityIdentifier(Some(&NSString::from_str(ids::WEB_SPECIMEN_SHEET)));

        let y = HEIGHT - MARGIN - ROW_HEIGHT;
        let caption = crate::form::caption(
            mtm,
            tr!("Folder:"),
            MARGIN,
            y,
            label_width,
            NSTextAlignment::Right,
        );
        let path = NSTextField::textFieldWithString(
            &NSString::from_str(&proposed.display().to_string()),
            mtm,
        );
        path.setFrame(NSRect::new(
            NSPoint::new(field_x, y),
            NSSize::new(field_width - BUTTON_WIDTH - 8.0, ROW_HEIGHT),
        ));
        path.setAccessibilityIdentifier(Some(&NSString::from_str(ids::WEB_SPECIMEN_PATH)));
        path.setAccessibilityLabel(Some(&NSString::from_str(tr!("Folder"))));
        // SAFETY: the selector is implemented by `target`, which outlives the sheet.
        let choose = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Choose\u{2026}")),
                Some(target),
                Some(sel!(chooseWebSpecimenPath:)),
                mtm,
            )
        };
        choose.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - BUTTON_WIDTH, y - 5.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        choose.setAccessibilityIdentifier(Some(&NSString::from_str(ids::WEB_SPECIMEN_CHOOSE)));

        // Which styles: every style of the family, or one. A lone font has
        // one style, which is shown but not offered as a choice.
        let style_y = y - ROW_HEIGHT - 12.0;
        let style_caption = crate::form::caption(
            mtm,
            tr!("Style:"),
            MARGIN,
            style_y,
            label_width,
            NSTextAlignment::Right,
        );
        let style = NSPopUpButton::initWithFrame_pullsDown(
            NSPopUpButton::alloc(mtm),
            NSRect::new(
                NSPoint::new(field_x - 3.0, style_y - 3.0),
                NSSize::new(field_width - BUTTON_WIDTH - 2.0, 26.0),
            ),
            false,
        );
        if styles.len() > 1 {
            style.addItemWithTitle(&NSString::from_str(&ids::web_specimen_every_style(
                styles.len(),
            )));
        }
        for name in &styles {
            style.addItemWithTitle(&NSString::from_str(name));
        }
        style.setEnabled(styles.len() > 1);
        style.setAccessibilityIdentifier(Some(&NSString::from_str(ids::WEB_SPECIMEN_STYLE)));
        style.setAccessibilityLabel(Some(&NSString::from_str(tr!("Style"))));

        // What the folder will hold, shown where the choice is made.
        let about = NSTextField::wrappingLabelWithString(
            &NSString::from_str(tr!(
                "A folder with the font files, the CSS a browser needs and a page of samples: open it in a browser to see the font as readers will."
            )),
            mtm,
        );
        about.setTextColor(Some(&NSColor::secondaryLabelColor()));
        let about_top = style_y - 10.0;
        let about_height = 34.0;
        about.setFrame(NSRect::new(
            NSPoint::new(field_x, about_top - about_height),
            NSSize::new(field_width, about_height),
        ));

        let buttons_top = MARGIN - 6.0 + BUTTON_HEIGHT;
        let error = NSTextField::wrappingLabelWithString(ns_string!(""), mtm);
        error.setFrame(NSRect::new(
            NSPoint::new(field_x, buttons_top + 4.0),
            NSSize::new(
                field_width,
                about_top - about_height - 6.0 - buttons_top - 4.0,
            ),
        ));
        error.setTextColor(Some(&NSColor::systemRedColor()));
        error.setAccessibilityIdentifier(Some(&NSString::from_str(ids::WEB_SPECIMEN_ERROR)));

        // SAFETY: as for `choose`.
        let run = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Export")),
                Some(target),
                Some(sel!(runWebSpecimen:)),
                mtm,
            )
        };
        run.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - BUTTON_WIDTH, MARGIN - 6.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        run.setKeyEquivalent(ns_string!("\r"));
        run.setAccessibilityIdentifier(Some(&NSString::from_str(ids::WEB_SPECIMEN_RUN)));
        // SAFETY: as for `choose`.
        let cancel = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Cancel")),
                Some(target),
                Some(sel!(cancelWebSpecimen:)),
                mtm,
            )
        };
        cancel.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - 2.0 * BUTTON_WIDTH - 8.0, MARGIN - 6.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        cancel.setKeyEquivalent(ns_string!("\u{1b}"));
        cancel.setAccessibilityIdentifier(Some(&NSString::from_str(ids::WEB_SPECIMEN_CANCEL)));

        if let Some(content) = window.contentView() {
            content.addSubview(&caption);
            content.addSubview(&path);
            content.addSubview(&choose);
            content.addSubview(&style_caption);
            content.addSubview(&style);
            content.addSubview(&about);
            content.addSubview(&error);
            content.addSubview(&cancel);
            content.addSubview(&run);
        }
        window.setInitialFirstResponder(Some(&path));
        WebSpecimenSheet {
            window,
            path,
            style,
            styles,
            run,
            error,
        }
    }

    pub fn path(&self) -> PathBuf {
        PathBuf::from(self.path.stringValue().to_string().trim())
    }

    /// The one style to write, or `None` for every style of the family.
    pub fn style(&self) -> Option<String> {
        if self.styles.len() < 2 {
            return None;
        }
        let picked = usize::try_from(self.style.indexOfSelectedItem()).ok()?;
        picked
            .checked_sub(1)
            .and_then(|i| self.styles.get(i))
            .cloned()
    }

    pub fn set_path(&self, path: &Path) {
        self.path
            .setStringValue(&NSString::from_str(&path.display().to_string()));
    }

    /// Show why Export was refused, in the sheet, so the user can fix the input.
    pub fn show_error(&self, text: &str) {
        self.error.setTextColor(Some(&NSColor::systemRedColor()));
        self.error.setStringValue(&NSString::from_str(text));
    }

    /// While the specimen is written on a background thread, show that it
    /// is being written, and disable the Export button until it is done.
    pub fn set_busy(&self, busy: bool) {
        self.run.setEnabled(!busy);
        if busy {
            self.error
                .setTextColor(Some(&NSColor::secondaryLabelColor()));
            self.error
                .setStringValue(&NSString::from_str(tr!("Writing the specimen\u{2026}")));
        }
    }
}

/// Where the specimen goes unless the user chooses otherwise: a folder next
/// to the source, named after the family and style.
pub fn proposed_folder(root: &Path, family: &str, style: &str) -> PathBuf {
    root.join(format!(
        "{}-{}-web",
        family.replace(' ', ""),
        style.replace(' ', "")
    ))
}
