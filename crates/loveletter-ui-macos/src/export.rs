//! The "Export" sheet: where to write the font and in which format
//! (TrueType, or a WOFF2 or WOFF web font made from it), then Export. These
//! are the same inputs that `loveletter font build --out --budget` takes.
//! The sheet reads the format off the file's extension, as the command
//! does. After the export, the sheet shows the size of the file. Over the
//! budget, it names the feature that made the file too big, as `font build`
//! replies under `size`.

use loveletter_ui_text::tr;
use std::path::{Path, PathBuf};

use loveletter_compile::export::{ExportFormat, FORMATS};
use loveletter_ui_ids as ids;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSBackingStoreType, NSButton, NSColor, NSPopUpButton, NSTextAlignment,
    NSTextField, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{MainThreadMarker, NSPoint, NSRect, NSSize, NSString, ns_string};

const WIDTH: f64 = 480.0;
// Tall enough for a size warning and an installed copy's path together.
const HEIGHT: f64 = 382.0;
const MARGIN: f64 = 20.0;
const ROW_HEIGHT: f64 = 22.0;
const BUTTON_WIDTH: f64 = 90.0;
const BUTTON_HEIGHT: f64 = 32.0;

#[derive(Debug, Clone)]
pub struct ExportSheet {
    pub window: Retained<NSWindow>,
    path: Retained<NSTextField>,
    format: Retained<NSPopUpButton>,
    variable: Retained<NSButton>,
    run: Retained<NSButton>,
    cancel: Retained<NSButton>,
    error: Retained<NSTextField>,
    budget: Retained<NSTextField>,
    size: Retained<NSTextField>,
}

impl ExportSheet {
    /// Build the sheet. Buttons send their actions to `target`, which must
    /// respond to `chooseExportPath:`, `exportFormatChanged:`, `runExport:`
    /// and `cancelExport:`.
    pub fn new(mtm: MainThreadMarker, target: &AnyObject, proposed: &Path) -> Self {
        // The caption column is as wide as the captions in the current
        // language.
        let columns = crate::form::Columns::fit(
            mtm,
            WIDTH,
            MARGIN,
            &[tr!("Format:"), tr!("Save as:"), tr!("Size budget:")],
            70.0,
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
        window.setTitle(&NSString::from_str(tr!("Export Font")));
        window.setAccessibilityIdentifier(Some(&NSString::from_str(ids::EXPORT_SHEET)));

        let y = HEIGHT - MARGIN - ROW_HEIGHT;
        let caption = crate::form::caption(
            mtm,
            tr!("Save as:"),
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
        path.setAccessibilityIdentifier(Some(&NSString::from_str(ids::EXPORT_PATH)));
        path.setAccessibilityLabel(Some(&NSString::from_str(tr!("File"))));
        // SAFETY: the selector is implemented by `target`, which outlives the sheet.
        let choose = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Choose\u{2026}")),
                Some(target),
                Some(sel!(chooseExportPath:)),
                mtm,
            )
        };
        choose.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - BUTTON_WIDTH, y - 5.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        choose.setAccessibilityIdentifier(Some(&NSString::from_str(ids::EXPORT_CHOOSE)));

        // The file's format: the TrueType, or a web font made from it. The
        // menu shows the format of the path. Picking a format gives the
        // path its extension.
        let format_y = y - ROW_HEIGHT - 10.0;
        let format_caption = crate::form::caption(
            mtm,
            tr!("Format:"),
            MARGIN,
            format_y,
            label_width,
            NSTextAlignment::Right,
        );
        let format = NSPopUpButton::initWithFrame_pullsDown(
            NSPopUpButton::alloc(mtm),
            NSRect::new(
                NSPoint::new(field_x - 3.0, format_y - 3.0),
                NSSize::new(field_width - BUTTON_WIDTH - 2.0, 26.0),
            ),
            false,
        );
        for title in ids::export_format_titles() {
            format.addItemWithTitle(&NSString::from_str(title));
        }
        // SAFETY: the selector is implemented by `target`, which outlives the sheet.
        unsafe {
            format.setTarget(Some(target));
            format.setAction(Some(sel!(exportFormatChanged:)));
        }
        format.setAccessibilityIdentifier(Some(&NSString::from_str(ids::EXPORT_FORMAT)));
        format.setAccessibilityLabel(Some(&NSString::from_str(tr!("Format"))));

        // SAFETY: the checkbox has no target; its state is read when exporting.
        let variable = unsafe {
            NSButton::checkboxWithTitle_target_action(
                &NSString::from_str(tr!("Variable font from every master")),
                None,
                None,
                mtm,
            )
        };
        variable.setFrame(NSRect::new(
            NSPoint::new(field_x, format_y - ROW_HEIGHT - 10.0),
            NSSize::new(field_width, ROW_HEIGHT),
        ));
        variable.setAccessibilityIdentifier(Some(&NSString::from_str(ids::EXPORT_VARIABLE)));
        // How big the file may be before the sheet warns.
        let budget_y = format_y - 2.0 * (ROW_HEIGHT + 10.0);
        let budget_caption = crate::form::caption(
            mtm,
            tr!("Size budget:"),
            MARGIN,
            budget_y,
            label_width + 30.0,
            NSTextAlignment::Right,
        );
        let budget = NSTextField::textFieldWithString(
            &NSString::from_str(&ids::export_budget_default()),
            mtm,
        );
        budget.setFrame(NSRect::new(
            NSPoint::new(field_x + 30.0, budget_y),
            NSSize::new(120.0, ROW_HEIGHT),
        ));
        budget.setAccessibilityIdentifier(Some(&NSString::from_str(ids::EXPORT_BUDGET)));
        budget.setAccessibilityLabel(Some(&NSString::from_str(tr!("Size budget:"))));
        let buttons_top = MARGIN - 6.0 + BUTTON_HEIGHT;
        let error_height = 36.0;
        let error = NSTextField::wrappingLabelWithString(ns_string!(""), mtm);
        error.setFrame(NSRect::new(
            NSPoint::new(field_x, buttons_top + 4.0),
            NSSize::new(field_width, error_height),
        ));
        error.setTextColor(Some(&NSColor::systemRedColor()));
        error.setAccessibilityIdentifier(Some(&NSString::from_str(ids::EXPORT_ERROR)));
        // The built file's size and, over the budget, what made it too big.
        let size_bottom = buttons_top + 8.0 + error_height;
        let size = NSTextField::wrappingLabelWithString(ns_string!(""), mtm);
        size.setFrame(NSRect::new(
            NSPoint::new(field_x, size_bottom),
            NSSize::new(field_width, budget_y - 8.0 - size_bottom),
        ));
        size.setSelectable(true);
        size.setAccessibilityIdentifier(Some(&NSString::from_str(ids::EXPORT_SIZE)));

        // SAFETY: as for `choose`.
        let run = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Export")),
                Some(target),
                Some(sel!(runExport:)),
                mtm,
            )
        };
        run.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - BUTTON_WIDTH, MARGIN - 6.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        run.setKeyEquivalent(ns_string!("\r"));
        run.setAccessibilityIdentifier(Some(&NSString::from_str(ids::EXPORT_RUN)));
        // SAFETY: as for `choose`.
        let cancel = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Cancel")),
                Some(target),
                Some(sel!(cancelExport:)),
                mtm,
            )
        };
        cancel.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - 2.0 * BUTTON_WIDTH - 8.0, MARGIN - 6.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        cancel.setKeyEquivalent(ns_string!("\u{1b}"));
        cancel.setAccessibilityIdentifier(Some(&NSString::from_str(ids::EXPORT_CANCEL)));

        if let Some(content) = window.contentView() {
            content.addSubview(&caption);
            content.addSubview(&path);
            content.addSubview(&choose);
            content.addSubview(&format_caption);
            content.addSubview(&format);
            content.addSubview(&variable);
            content.addSubview(&budget_caption);
            content.addSubview(&budget);
            content.addSubview(&size);
            content.addSubview(&error);
            content.addSubview(&cancel);
            content.addSubview(&run);
        }
        window.setInitialFirstResponder(Some(&path));
        let sheet = ExportSheet {
            window,
            path,
            format,
            variable,
            run,
            cancel,
            error,
            budget,
            size,
        };
        sheet.show_format_of_path();
        sheet
    }

    pub fn path(&self) -> PathBuf {
        PathBuf::from(self.path.stringValue().to_string().trim())
    }

    pub fn variable(&self) -> bool {
        self.variable.state() == objc2_app_kit::NSControlStateValueOn
    }

    /// The size budget as typed (`500 KB`).
    pub fn budget(&self) -> String {
        self.budget.stringValue().to_string()
    }

    /// Show the exported file's size, in the warning colour when `over` is
    /// true (the file is over the budget). The sheet stays up, and its
    /// Cancel reads Close, since the file is already written.
    pub fn show_size(&self, text: &str, over: bool) {
        let colour = if over {
            NSColor::systemOrangeColor()
        } else {
            NSColor::secondaryLabelColor()
        };
        self.size.setTextColor(Some(&colour));
        self.size.setStringValue(&NSString::from_str(text));
        self.error.setStringValue(ns_string!(""));
        self.cancel.setTitle(&NSString::from_str(tr!("Close")));
    }

    pub fn set_path(&self, path: &Path) {
        self.path
            .setStringValue(&NSString::from_str(&path.display().to_string()));
        self.show_format_of_path();
    }

    /// The Format menu shows the format that the path's extension names.
    pub fn show_format_of_path(&self) {
        let format = ExportFormat::of_path(&self.path());
        if let Some(i) = FORMATS.iter().position(|f| *f == format) {
            self.format.selectItemAtIndex(i as isize);
        }
    }

    /// The format picked in the menu, given to the path as its extension.
    pub fn apply_format(&self) {
        let picked = usize::try_from(self.format.indexOfSelectedItem()).ok();
        let Some(format) = picked.and_then(|i| FORMATS.get(i)) else {
            return;
        };
        let path = self.path();
        if !path.as_os_str().is_empty() {
            self.set_path(&format.applied_to(&path));
        }
    }

    /// Show why Export was refused, in the sheet, so the user can fix the input.
    pub fn show_error(&self, text: &str) {
        self.error.setTextColor(Some(&NSColor::systemRedColor()));
        self.error.setStringValue(&NSString::from_str(text));
    }

    /// While the font builds on a background thread, show that, and disable
    /// the Export button until the build is done.
    pub fn set_busy(&self, busy: bool) {
        self.run.setEnabled(!busy);
        if busy {
            self.error
                .setTextColor(Some(&NSColor::secondaryLabelColor()));
            self.error
                .setStringValue(&NSString::from_str(tr!("Exporting\u{2026}")));
        }
    }
}
