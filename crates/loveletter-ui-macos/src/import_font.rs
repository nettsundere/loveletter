//! The "Import Font" sheet. It asks for a shipping font file (typed, or
//! chosen with the open panel), the folder that the new font goes in, and the
//! names of the new font. These are the inputs that
//! `loveletter font import-ttf <path> --out <dir> --family --style` takes.
//! The new font opens once it is written.

use std::path::{Path, PathBuf};

use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSBackingStoreType, NSButton, NSColor, NSTextAlignment, NSTextField, NSWindow,
    NSWindowStyleMask,
};
use objc2_foundation::{MainThreadMarker, NSPoint, NSRect, NSSize, NSString, ns_string};

const WIDTH: f64 = 520.0;
const HEIGHT: f64 = 262.0;
const MARGIN: f64 = 20.0;
const ROW_HEIGHT: f64 = 22.0;
const ROW_GAP: f64 = 12.0;
const BUTTON_WIDTH: f64 = 90.0;
const BUTTON_HEIGHT: f64 = 32.0;
const CHOOSE_WIDTH: f64 = 96.0;

/// The sheet window and the controls that the app reads back from it.
#[derive(Debug, Clone)]
pub struct ImportSheet {
    pub window: Retained<NSWindow>,
    path: Retained<NSTextField>,
    out: Retained<NSTextField>,
    pub family: Retained<NSTextField>,
    pub style: Retained<NSTextField>,
    error: Retained<NSTextField>,
    apply: Retained<NSButton>,
}

impl ImportSheet {
    /// Build the sheet. Buttons send their actions to `target`, which must
    /// respond to `importChoose:`, `importChooseOut:`, `importApply:` and
    /// `importCancel:`.
    pub fn new(mtm: MainThreadMarker, target: &AnyObject) -> Self {
        // The caption column follows the captions in the current language.
        let columns = crate::form::Columns::fit(
            mtm,
            WIDTH,
            MARGIN,
            &[tr!("Family:"), tr!("Folder:"), tr!("Font:"), tr!("Style:")],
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
        window.setTitle(&NSString::from_str(tr!("Import Font")));
        window.setAccessibilityIdentifier(Some(&NSString::from_str(ids::IMPORT_SHEET)));

        let mut y = HEIGHT - MARGIN - ROW_HEIGHT;
        let path = Self::row(
            mtm,
            columns,
            &window,
            y,
            tr!("Font:"),
            ids::IMPORT_PATH,
            field_width - CHOOSE_WIDTH - 8.0,
        );
        Self::choose(
            mtm,
            &window,
            target,
            y,
            sel!(importChoose:),
            ids::IMPORT_CHOOSE,
        );
        y -= ROW_HEIGHT + ROW_GAP;
        let out = Self::row(
            mtm,
            columns,
            &window,
            y,
            tr!("Folder:"),
            ids::IMPORT_OUT,
            field_width - CHOOSE_WIDTH - 8.0,
        );
        Self::choose(
            mtm,
            &window,
            target,
            y,
            sel!(importChooseOut:),
            ids::IMPORT_CHOOSE_OUT,
        );
        y -= ROW_HEIGHT + ROW_GAP;
        let family = Self::row(
            mtm,
            columns,
            &window,
            y,
            tr!("Family:"),
            ids::IMPORT_FAMILY,
            field_width,
        );
        y -= ROW_HEIGHT + ROW_GAP;
        let style = Self::row(
            mtm,
            columns,
            &window,
            y,
            tr!("Style:"),
            ids::IMPORT_STYLE,
            field_width,
        );

        let buttons_top = MARGIN - 6.0 + BUTTON_HEIGHT;
        let error = NSTextField::wrappingLabelWithString(ns_string!(""), mtm);
        error.setFrame(NSRect::new(
            NSPoint::new(field_x, buttons_top + 4.0),
            NSSize::new(field_width, y - ROW_GAP - buttons_top - 4.0),
        ));
        error.setTextColor(Some(&NSColor::systemRedColor()));
        error.setAccessibilityIdentifier(Some(&NSString::from_str(ids::IMPORT_ERROR)));

        // SAFETY: the selectors are implemented by `target`, which outlives the sheet.
        let apply = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Import")),
                Some(target),
                Some(sel!(importApply:)),
                mtm,
            )
        };
        apply.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - BUTTON_WIDTH, MARGIN - 6.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        apply.setKeyEquivalent(ns_string!("\r"));
        apply.setAccessibilityIdentifier(Some(&NSString::from_str(ids::IMPORT_APPLY)));
        // SAFETY: as above.
        let cancel = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Cancel")),
                Some(target),
                Some(sel!(importCancel:)),
                mtm,
            )
        };
        cancel.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - 2.0 * BUTTON_WIDTH - 8.0, MARGIN - 6.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        cancel.setKeyEquivalent(ns_string!("\u{1b}"));
        cancel.setAccessibilityIdentifier(Some(&NSString::from_str(ids::IMPORT_CANCEL)));

        if let Some(content) = window.contentView() {
            content.addSubview(&error);
            content.addSubview(&cancel);
            content.addSubview(&apply);
        }
        window.setInitialFirstResponder(Some(&path));

        ImportSheet {
            window,
            path,
            out,
            family,
            style,
            error,
            apply,
        }
    }

    fn choose(
        mtm: MainThreadMarker,
        window: &NSWindow,
        target: &AnyObject,
        y: f64,
        action: objc2::runtime::Sel,
        id: &str,
    ) {
        // SAFETY: the selector is implemented by `target`, which outlives the sheet.
        let choose = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Choose\u{2026}")),
                Some(target),
                Some(action),
                mtm,
            )
        };
        choose.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - CHOOSE_WIDTH, y - 5.0),
            NSSize::new(CHOOSE_WIDTH, BUTTON_HEIGHT),
        ));
        choose.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
        if let Some(content) = window.contentView() {
            content.addSubview(&choose);
        }
    }

    /// A labelled editable text field on one row of the form.
    fn row(
        mtm: MainThreadMarker,
        columns: crate::form::Columns,
        window: &NSWindow,
        y: f64,
        label: &str,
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
        let field = NSTextField::textFieldWithString(ns_string!(""), mtm);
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

    /// The font file, as typed or chosen.
    pub fn path(&self) -> PathBuf {
        PathBuf::from(self.path.stringValue().to_string().trim())
    }

    /// Where the new font goes, as typed or chosen.
    pub fn out(&self) -> PathBuf {
        PathBuf::from(self.out.stringValue().to_string().trim())
    }

    pub fn set_path(&self, path: &Path) {
        self.path
            .setStringValue(&NSString::from_str(&path.display().to_string()));
    }

    pub fn set_out(&self, path: &Path) {
        self.out
            .setStringValue(&NSString::from_str(&path.display().to_string()));
    }

    /// Show why Import was refused, in the sheet, so the person can fix the
    /// input.
    pub fn show_error(&self, text: &str) {
        self.error.setTextColor(Some(&NSColor::systemRedColor()));
        self.error.setStringValue(&NSString::from_str(text));
    }

    /// Show in plain text what the sheet is doing (or that the import was
    /// cancelled), in the place where a refusal would show.
    pub fn show_progress(&self, text: &str) {
        self.error
            .setTextColor(Some(&NSColor::secondaryLabelColor()));
        self.error.setStringValue(&NSString::from_str(text));
    }

    /// While an import runs, the Import button is disabled; Cancel stops the
    /// import.
    pub fn set_busy(&self, busy: bool) {
        self.apply.setEnabled(!busy);
    }
}
