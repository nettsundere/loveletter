//! Font › Names and Licence…: the family and style names, the version, and
//! what the font states about who made it and how it is shared, then Apply.
//! These are the same inputs that `loveletter font set-info` takes. For a
//! style of a family, "Rename the style's files too" is its `--files`.

use loveletter_font::{FontInfo, InfoEdit};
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
/// The sheet with its eleven rows: the two names, the check box and the
/// eight statements.
const HEIGHT: f64 = 224.0 + 8.0 * (ROW_HEIGHT + ROW_GAP);
const MARGIN: f64 = 20.0;
const ROW_HEIGHT: f64 = 22.0;
const ROW_GAP: f64 = 12.0;
const BUTTON_WIDTH: f64 = 90.0;
const BUTTON_HEIGHT: f64 = 32.0;

/// The sheet window and the controls the app reads back from it.
#[derive(Debug, Clone)]
pub struct RenameSheet {
    pub window: Retained<NSWindow>,
    pub family: Retained<NSTextField>,
    pub style: Retained<NSTextField>,
    /// `--files`: rename the style's designspace entry, UFO and folder too.
    pub files: Retained<NSButton>,
    version: Retained<NSTextField>,
    copyright: Retained<NSTextField>,
    license: Retained<NSTextField>,
    license_url: Retained<NSTextField>,
    designer: Retained<NSTextField>,
    designer_url: Retained<NSTextField>,
    manufacturer: Retained<NSTextField>,
    manufacturer_url: Retained<NSTextField>,
    /// What the font said when the sheet opened.
    shown: FontInfo,
    error: Retained<NSTextField>,
}

impl RenameSheet {
    /// Build the sheet. Buttons send their actions to `target`, which must
    /// respond to `renameApply:` and `renameCancel:`.
    pub fn new(mtm: MainThreadMarker, target: &AnyObject, shown: &FontInfo) -> Self {
        // The eight statements under the names, each with its caption, what
        // the font says now and the identifier of its field.
        let statements: [(&str, &Option<String>, &str); 8] = [
            (tr!("Version:"), &shown.version, ids::RENAME_VERSION),
            (tr!("Copyright:"), &shown.copyright, ids::RENAME_COPYRIGHT),
            (tr!("Licence:"), &shown.license, ids::RENAME_LICENSE),
            (
                tr!("Licence link:"),
                &shown.license_url,
                ids::RENAME_LICENSE_URL,
            ),
            (tr!("Designer:"), &shown.designer, ids::RENAME_DESIGNER),
            (
                tr!("Designer's link:"),
                &shown.designer_url,
                ids::RENAME_DESIGNER_URL,
            ),
            (
                tr!("Manufacturer:"),
                &shown.manufacturer,
                ids::RENAME_MANUFACTURER,
            ),
            (
                tr!("Manufacturer's link:"),
                &shown.manufacturer_url,
                ids::RENAME_MANUFACTURER_URL,
            ),
        ];
        // The caption column fits the width of the captions in the current language.
        let mut captions = vec![tr!("Family:"), tr!("Style:")];
        captions.extend(statements.iter().map(|(caption, _, _)| *caption));
        let columns = crate::form::Columns::fit(mtm, WIDTH, MARGIN, &captions, 70.0);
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
        window.setTitle(&NSString::from_str(tr!("Names and Licence")));
        window.setAccessibilityIdentifier(Some(&NSString::from_str(ids::RENAME_SHEET)));

        let mut y = HEIGHT - MARGIN - ROW_HEIGHT;
        let family = Self::row(
            mtm,
            columns,
            &window,
            y,
            tr!("Family:"),
            &shown.family,
            ids::RENAME_FAMILY,
        );
        y -= ROW_HEIGHT + ROW_GAP;
        let style = Self::row(
            mtm,
            columns,
            &window,
            y,
            tr!("Style:"),
            &shown.style_name,
            ids::RENAME_STYLE,
        );
        y -= ROW_HEIGHT + ROW_GAP;
        // SAFETY: the checkbox has no target; its state is read on Apply.
        let files = unsafe {
            NSButton::checkboxWithTitle_target_action(
                &NSString::from_str(tr!("Rename the style's files too")),
                None,
                None,
                mtm,
            )
        };
        files.setFrame(NSRect::new(
            NSPoint::new(field_x, y),
            NSSize::new(field_width, ROW_HEIGHT),
        ));
        files.setAccessibilityIdentifier(Some(&NSString::from_str(ids::RENAME_FILES)));
        if let Some(content) = window.contentView() {
            content.addSubview(&files);
        }
        let [
            version,
            copyright,
            license,
            license_url,
            designer,
            designer_url,
            manufacturer,
            manufacturer_url,
        ] = statements.map(|(caption, said, id)| {
            y -= ROW_HEIGHT + ROW_GAP;
            Self::row(
                mtm,
                columns,
                &window,
                y,
                caption,
                said.as_deref().unwrap_or_default(),
                id,
            )
        });

        let buttons_top = MARGIN - 6.0 + BUTTON_HEIGHT;
        let error = NSTextField::wrappingLabelWithString(ns_string!(""), mtm);
        error.setFrame(NSRect::new(
            NSPoint::new(field_x, buttons_top + 4.0),
            NSSize::new(field_width, y - ROW_GAP - buttons_top - 4.0),
        ));
        error.setTextColor(Some(&NSColor::systemRedColor()));
        error.setAccessibilityIdentifier(Some(&NSString::from_str(ids::RENAME_ERROR)));

        // SAFETY: the selector is implemented by `target`, which outlives the sheet.
        let apply = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Apply")),
                Some(target),
                Some(sel!(renameApply:)),
                mtm,
            )
        };
        apply.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - BUTTON_WIDTH, MARGIN - 6.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        apply.setKeyEquivalent(ns_string!("\r"));
        apply.setAccessibilityIdentifier(Some(&NSString::from_str(ids::RENAME_APPLY)));
        // SAFETY: as for `apply`.
        let cancel = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Cancel")),
                Some(target),
                Some(sel!(renameCancel:)),
                mtm,
            )
        };
        cancel.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - 2.0 * BUTTON_WIDTH - 8.0, MARGIN - 6.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        cancel.setKeyEquivalent(ns_string!("\u{1b}"));
        cancel.setAccessibilityIdentifier(Some(&NSString::from_str(ids::RENAME_CANCEL)));

        if let Some(content) = window.contentView() {
            content.addSubview(&error);
            content.addSubview(&cancel);
            content.addSubview(&apply);
        }
        window.setInitialFirstResponder(Some(&family));

        RenameSheet {
            window,
            family,
            style,
            files,
            version,
            copyright,
            license,
            license_url,
            designer,
            designer_url,
            manufacturer,
            manufacturer_url,
            shown: shown.clone(),
            error,
        }
    }

    /// What the person changed in the sheet. A field that still shows what
    /// the font said when the sheet opened is not part of the edit.
    pub fn edit(&self) -> InfoEdit {
        let typed = |field: &NSTextField| Some(field.stringValue().to_string());
        InfoEdit {
            family: typed(&self.family),
            style: typed(&self.style),
            version: typed(&self.version),
            copyright: typed(&self.copyright),
            license: typed(&self.license),
            license_url: typed(&self.license_url),
            designer: typed(&self.designer),
            designer_url: typed(&self.designer_url),
            manufacturer: typed(&self.manufacturer),
            manufacturer_url: typed(&self.manufacturer_url),
        }
        .only_changed_from(&self.shown)
    }

    /// A labelled editable text field on one row of the form.
    fn row(
        mtm: MainThreadMarker,
        columns: crate::form::Columns,
        window: &NSWindow,
        y: f64,
        label: &str,
        value: &str,
        id: &str,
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
            NSSize::new(columns.field_width, ROW_HEIGHT),
        ));
        field.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
        field.setAccessibilityLabel(Some(&NSString::from_str(label.trim_end_matches(':'))));
        if let Some(content) = window.contentView() {
            content.addSubview(&caption);
            content.addSubview(&field);
        }
        field
    }

    /// Show why Apply was refused, in the sheet, so the user can fix the input.
    pub fn show_error(&self, text: &str) {
        self.error.setStringValue(&NSString::from_str(text));
    }
}
