//! The "New Font" sheet: the person enters a family, a style and the folder to
//! write into, then presses Create. These are the same three inputs that
//! `loveletter font new` takes, and nothing more.

use loveletter_ui_text::tr;
use std::path::{Path, PathBuf};

use loveletter_ui_ids as ids;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSBackingStoreType, NSButton, NSColor, NSTextAlignment, NSTextField, NSWindow,
    NSWindowStyleMask,
};
use objc2_foundation::{MainThreadMarker, NSPoint, NSRect, NSSize, NSString, ns_string};

const WIDTH: f64 = 480.0;
const HEIGHT: f64 = 216.0;
const MARGIN: f64 = 20.0;
const ROW_HEIGHT: f64 = 22.0;
const ROW_GAP: f64 = 12.0;
const BUTTON_WIDTH: f64 = 90.0;
const BUTTON_HEIGHT: f64 = 32.0;

/// The sheet window and the controls the app reads back from it.
#[derive(Debug, Clone)]
pub struct NewFontSheet {
    pub window: Retained<NSWindow>,
    pub family: Retained<NSTextField>,
    pub style: Retained<NSTextField>,
    pub folder: Retained<NSTextField>,
    error: Retained<NSTextField>,
}

impl NewFontSheet {
    /// Build the sheet. Buttons send their actions to `target`, which must
    /// respond to `chooseNewFontFolder:`, `createNewFont:` and `cancelNewFont:`.
    pub fn new(mtm: MainThreadMarker, target: &AnyObject, folder: &Path) -> Self {
        // The caption column is as wide as the captions in the current language.
        let columns = crate::form::Columns::fit(
            mtm,
            WIDTH,
            MARGIN,
            &[tr!("Family:"), tr!("Folder:"), tr!("Style:")],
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
        window.setTitle(&NSString::from_str(tr!("New Font")));
        window.setAccessibilityIdentifier(Some(&NSString::from_str(ids::NEW_FONT_SHEET)));

        let mut y = HEIGHT - MARGIN - ROW_HEIGHT;
        let family = Self::row(
            mtm,
            columns,
            &window,
            y,
            tr!("Family:"),
            ids::NEW_FONT_DEFAULT_FAMILY,
            ids::NEW_FONT_FAMILY,
            field_width,
        );
        y -= ROW_HEIGHT + ROW_GAP;
        let style = Self::row(
            mtm,
            columns,
            &window,
            y,
            tr!("Style:"),
            ids::NEW_FONT_DEFAULT_STYLE,
            ids::NEW_FONT_STYLE,
            field_width,
        );
        y -= ROW_HEIGHT + ROW_GAP;
        let folder_field = Self::row(
            mtm,
            columns,
            &window,
            y,
            tr!("Folder:"),
            &folder.display().to_string(),
            ids::NEW_FONT_FOLDER,
            field_width - BUTTON_WIDTH - 8.0,
        );
        // SAFETY: the selector is implemented by `target`, which outlives the sheet.
        let choose = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Choose\u{2026}")),
                Some(target),
                Some(sel!(chooseNewFontFolder:)),
                mtm,
            )
        };
        choose.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - BUTTON_WIDTH, y - 5.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        choose.setAccessibilityIdentifier(Some(&NSString::from_str(ids::NEW_FONT_CHOOSE_FOLDER)));

        // The refusal message fills the space between the last row and the buttons.
        let buttons_top = MARGIN - 6.0 + BUTTON_HEIGHT;
        let error = NSTextField::wrappingLabelWithString(ns_string!(""), mtm);
        error.setFrame(NSRect::new(
            NSPoint::new(field_x, buttons_top + 4.0),
            NSSize::new(field_width, y - ROW_GAP - buttons_top - 4.0),
        ));
        error.setTextColor(Some(&NSColor::systemRedColor()));
        error.setAccessibilityIdentifier(Some(&NSString::from_str(ids::NEW_FONT_ERROR)));

        // SAFETY: as for `choose`.
        let create = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Create")),
                Some(target),
                Some(sel!(createNewFont:)),
                mtm,
            )
        };
        create.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - BUTTON_WIDTH, MARGIN - 6.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        create.setKeyEquivalent(ns_string!("\r"));
        create.setAccessibilityIdentifier(Some(&NSString::from_str(ids::NEW_FONT_CREATE)));
        // SAFETY: as for `choose`.
        let cancel = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Cancel")),
                Some(target),
                Some(sel!(cancelNewFont:)),
                mtm,
            )
        };
        cancel.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - 2.0 * BUTTON_WIDTH - 8.0, MARGIN - 6.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        cancel.setKeyEquivalent(ns_string!("\u{1b}"));
        cancel.setAccessibilityIdentifier(Some(&NSString::from_str(ids::NEW_FONT_CANCEL)));

        if let Some(content) = window.contentView() {
            content.addSubview(&choose);
            content.addSubview(&error);
            content.addSubview(&cancel);
            content.addSubview(&create);
        }
        window.setInitialFirstResponder(Some(&family));

        NewFontSheet {
            window,
            family,
            style,
            folder: folder_field,
            error,
        }
    }

    /// A labelled editable text field on one row of the form.
    // The columns are passed beside the window and the row. That is one argument
    // more than the lint allows, and a struct of the three would have no meaningful name.
    #[allow(clippy::too_many_arguments)]
    fn row(
        mtm: MainThreadMarker,
        columns: crate::form::Columns,
        window: &NSWindow,
        y: f64,
        label: &str,
        value: &str,
        id: &str,
        width: f64,
    ) -> Retained<NSTextField> {
        let caption = crate::form::caption(
            mtm,
            label,
            MARGIN,
            y,
            columns.label_width,
            NSTextAlignment::Right,
        );
        let field = NSTextField::textFieldWithString(&NSString::from_str(value), mtm);
        field.setFrame(NSRect::new(
            NSPoint::new(columns.field_x, y),
            NSSize::new(width, ROW_HEIGHT),
        ));
        field.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
        field.setAccessibilityLabel(Some(&NSString::from_str(label.trim_end_matches(':'))));
        if let Some(content) = window.contentView() {
            content.addSubview(&caption);
            content.addSubview(&field);
        }
        field
    }

    pub fn family_name(&self) -> String {
        self.family.stringValue().to_string()
    }

    pub fn style_name(&self) -> String {
        self.style.stringValue().to_string()
    }

    pub fn folder_path(&self) -> PathBuf {
        expand_home(&self.folder.stringValue().to_string())
    }

    pub fn set_folder(&self, folder: &Path) {
        self.folder
            .setStringValue(&NSString::from_str(&folder.display().to_string()));
    }

    /// Show why Create was refused, in the sheet, so the user can fix the input.
    pub fn show_error(&self, text: &str) {
        self.error.setStringValue(&NSString::from_str(text));
    }
}

/// Where a new font goes unless the user says otherwise: Documents, or home.
pub fn default_folder() -> PathBuf {
    let home = std::env::home_dir().unwrap_or_else(|| PathBuf::from("/"));
    let documents = home.join("Documents");
    if documents.is_dir() { documents } else { home }
}

/// `~` and `~/x` mean the home directory, as in the shell that runs the CLI.
fn expand_home(text: &str) -> PathBuf {
    let text = text.trim();
    if let Some(rest) = text.strip_prefix('~')
        && (rest.is_empty() || rest.starts_with('/'))
        && let Some(home) = std::env::home_dir()
    {
        return home.join(rest.trim_start_matches('/'));
    }
    PathBuf::from(text)
}
