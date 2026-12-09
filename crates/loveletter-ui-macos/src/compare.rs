//! The "Compare With…" sheet: a reference font, then the distance table.
//! This is the same table that `loveletter font distance --against <ttf>`
//! prints. Each quality has a line with the normalised delta, its weighted
//! share and the command that changes it, and the total comes last. Under
//! the table, the preview's text in this font sits over the reference. This
//! is the picture that `loveletter render text --against` writes.

use loveletter_ui_text::tr;
use std::path::{Path, PathBuf};

use loveletter_render::Scene;
use loveletter_ui_ids as ids;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSBackingStoreType, NSButton, NSColor, NSFont, NSTextAlignment, NSTextField,
    NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{MainThreadMarker, NSPoint, NSRect, NSSize, NSString, ns_string};

use crate::preview::PreviewView;

const WIDTH: f64 = 720.0;
const HEIGHT: f64 = 580.0;
/// The proof under the table: two lines and their captions.
const PROOF_HEIGHT: f64 = 150.0;
const MARGIN: f64 = 20.0;
const ROW_HEIGHT: f64 = 22.0;
const BUTTON_WIDTH: f64 = 90.0;
const BUTTON_HEIGHT: f64 = 32.0;

#[derive(Debug, Clone)]
pub struct CompareSheet {
    pub window: Retained<NSWindow>,
    path: Retained<NSTextField>,
    table: Retained<NSTextField>,
    proof: Retained<PreviewView>,
    error: Retained<NSTextField>,
}

impl CompareSheet {
    /// Build the sheet. Buttons send their actions to `target`, which must
    /// respond to `chooseComparePath:`, `runCompare:` and `compareClose:`.
    pub fn new(mtm: MainThreadMarker, target: &AnyObject, proposed: &Path) -> Self {
        // The caption column is as wide as the captions in the current
        // language.
        let columns = crate::form::Columns::fit(mtm, WIDTH, MARGIN, &[tr!("Reference:")], 80.0);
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
        window.setTitle(&NSString::from_str(tr!("Compare With")));
        window.setAccessibilityIdentifier(Some(&NSString::from_str(ids::COMPARE_SHEET)));

        // SAFETY: every selector is implemented by the target, which outlives the sheet.
        let button = |title: &str, id: &str, action: objc2::runtime::Sel, x: f64, y: f64| {
            let b = unsafe {
                NSButton::buttonWithTitle_target_action(
                    &NSString::from_str(title),
                    Some(target),
                    Some(action),
                    mtm,
                )
            };
            b.setFrame(NSRect::new(
                NSPoint::new(x, y),
                NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
            ));
            b.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
            b
        };

        let y = HEIGHT - MARGIN - ROW_HEIGHT;
        let caption = crate::form::caption(
            mtm,
            tr!("Reference:"),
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
            NSSize::new(field_width - 2.0 * BUTTON_WIDTH - 16.0, ROW_HEIGHT),
        ));
        path.setPlaceholderString(Some(ns_string!("/System/Library/Fonts/Helvetica.ttc")));
        path.setAccessibilityIdentifier(Some(&NSString::from_str(ids::COMPARE_PATH)));
        path.setAccessibilityLabel(Some(&NSString::from_str(tr!("Reference font file"))));
        let choose = button(
            tr!("Choose\u{2026}"),
            ids::COMPARE_CHOOSE,
            sel!(chooseComparePath:),
            WIDTH - MARGIN - 2.0 * BUTTON_WIDTH - 8.0,
            y - 5.0,
        );
        let run = button(
            tr!("Compare"),
            ids::COMPARE_RUN,
            sel!(runCompare:),
            WIDTH - MARGIN - BUTTON_WIDTH,
            y - 5.0,
        );
        run.setKeyEquivalent(ns_string!("\r"));

        // The table: one axis per line. The CLI's `largest` sorts the axes
        // largest first; here every axis stays in the designer's order.
        let buttons_top = MARGIN - 6.0 + BUTTON_HEIGHT;
        let error_height = 40.0;
        let proof_bottom = buttons_top + error_height + 8.0;
        let table_bottom = proof_bottom + PROOF_HEIGHT + 8.0;
        let proof = PreviewView::new(
            mtm,
            NSRect::new(
                NSPoint::new(field_x, proof_bottom),
                NSSize::new(field_width, PROOF_HEIGHT),
            ),
        );
        proof.setAccessibilityIdentifier(Some(&NSString::from_str(ids::COMPARE_PROOF)));
        proof.setAccessibilityLabel(Some(&NSString::from_str(tr!(
            "The preview text in this font and in the reference"
        ))));
        proof.show(None, "-");
        let table = NSTextField::wrappingLabelWithString(ns_string!(""), mtm);
        table.setFrame(NSRect::new(
            NSPoint::new(field_x, table_bottom),
            NSSize::new(field_width, y - 12.0 - table_bottom),
        ));
        // Weight 0 is the regular weight of the system's monospaced face.
        table.setFont(Some(&NSFont::monospacedSystemFontOfSize_weight(11.0, 0.0)));
        table.setSelectable(true);
        table.setAccessibilityIdentifier(Some(&NSString::from_str(ids::COMPARE_TABLE)));
        table.setAccessibilityLabel(Some(&NSString::from_str(tr!("Distance per quality"))));

        let error = NSTextField::wrappingLabelWithString(ns_string!(""), mtm);
        error.setFrame(NSRect::new(
            NSPoint::new(field_x, buttons_top + 4.0),
            NSSize::new(field_width, error_height),
        ));
        error.setTextColor(Some(&NSColor::systemRedColor()));
        error.setAccessibilityIdentifier(Some(&NSString::from_str(ids::COMPARE_ERROR)));

        let close = button(
            tr!("Close"),
            ids::COMPARE_CLOSE,
            sel!(compareClose:),
            WIDTH - MARGIN - BUTTON_WIDTH,
            MARGIN - 6.0,
        );
        close.setKeyEquivalent(ns_string!("\u{1b}"));

        if let Some(content) = window.contentView() {
            for view in [&caption, &path, &table, &error] {
                content.addSubview(view);
            }
            content.addSubview(&proof);
            for b in [&choose, &run, &close] {
                content.addSubview(b);
            }
        }
        window.setInitialFirstResponder(Some(&path));
        CompareSheet {
            window,
            path,
            table,
            proof,
            error,
        }
    }

    pub fn path(&self) -> PathBuf {
        PathBuf::from(self.path.stringValue().to_string().trim())
    }

    pub fn set_path(&self, path: &Path) {
        self.path
            .setStringValue(&NSString::from_str(&path.display().to_string()));
    }

    pub fn set_table(&self, text: &str) {
        self.table.setStringValue(&NSString::from_str(text));
    }

    /// Show the proof, or clear it; `value` names the two lines it draws.
    pub fn set_proof(&self, scene: Option<Scene>, value: &str) {
        self.proof.show(scene, value);
    }

    /// Show why the comparison was refused, in the sheet.
    pub fn show_error(&self, text: &str) {
        self.error.setStringValue(&NSString::from_str(text));
    }
}
