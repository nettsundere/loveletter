//! The Check… sheet: every problem `loveletter check` reports, then every
//! finding `loveletter font review` reports, worst first, each with the
//! command that addresses it. Pressing a row opens its glyph in the editor.
//! The list follows the font as it changes, whoever changed it. **Release
//! Check** reads the family as a foundry's gate reads it (`font
//! release-check`) and puts the gate's findings at the top of the list.

use loveletter_ui_text::tr;

use loveletter_font::CheckRow;
use loveletter_ui_ids as ids;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityListRole, NSAutoresizingMaskOptions, NSBackingStoreType,
    NSButton, NSColor, NSFont, NSScrollView, NSTextAlignment, NSTextField, NSView, NSWindow,
    NSWindowStyleMask,
};
use objc2_foundation::{MainThreadMarker, NSPoint, NSRect, NSSize, NSString, ns_string};

const WIDTH: f64 = 760.0;
const HEIGHT: f64 = 520.0;
const MARGIN: f64 = 20.0;
const ROW_HEIGHT: f64 = 22.0;
const BUTTON_WIDTH: f64 = 90.0;
const RELEASE_BUTTON_WIDTH: f64 = 130.0;
const BUTTON_HEIGHT: f64 = 32.0;

#[derive(Debug, Clone)]
pub struct CheckSheet {
    pub window: Retained<NSWindow>,
    scroll: Retained<NSScrollView>,
    /// "Checking…" while the font is being reviewed, empty once the rows
    /// shown match the current font.
    status: Retained<NSTextField>,
    /// The glyph that each row opens, by row index.
    glyphs: std::rc::Rc<std::cell::RefCell<Vec<String>>>,
}

impl CheckSheet {
    /// Build the sheet, empty and showing "Checking…" until the first rows
    /// arrive through [`CheckSheet::set_rows`]. Buttons send their actions
    /// to `target`, which must respond to `openCheckRow:`, `checkFix:`,
    /// `checkRelease:` and `checkClose:`.
    pub fn new(mtm: MainThreadMarker, target: &AnyObject) -> Self {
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
        window.setTitle(&NSString::from_str(tr!("Check")));
        window.setAccessibilityIdentifier(Some(&NSString::from_str(ids::CHECK_SHEET)));

        let list_bottom = MARGIN + BUTTON_HEIGHT + 12.0;
        let scroll = NSScrollView::initWithFrame(
            NSScrollView::alloc(mtm),
            NSRect::new(
                NSPoint::new(MARGIN, list_bottom),
                NSSize::new(WIDTH - 2.0 * MARGIN, HEIGHT - MARGIN - list_bottom),
            ),
        );
        scroll.setHasVerticalScroller(true);
        scroll.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );

        // SAFETY: every selector is implemented by the target, which outlives the sheet.
        let close = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Close")),
                Some(target),
                Some(sel!(checkClose:)),
                mtm,
            )
        };
        close.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - BUTTON_WIDTH, MARGIN - 6.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        close.setKeyEquivalent(ns_string!("\u{1b}"));
        close.setAccessibilityIdentifier(Some(&NSString::from_str(ids::CHECK_CLOSE)));
        // SAFETY: see above.
        let fix = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Fix")),
                Some(target),
                Some(sel!(checkFix:)),
                mtm,
            )
        };
        fix.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - 2.0 * BUTTON_WIDTH - 8.0, MARGIN - 6.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        fix.setToolTip(Some(&NSString::from_str(tr!(
            "Run the fixes that are complete commands on one glyph, as `font review --fix` does"
        ))));
        fix.setAccessibilityIdentifier(Some(&NSString::from_str(ids::CHECK_FIX)));
        // SAFETY: see above.
        let release = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Release Check")),
                Some(target),
                Some(sel!(checkRelease:)),
                mtm,
            )
        };
        release.setFrame(NSRect::new(
            NSPoint::new(
                WIDTH - MARGIN - 2.0 * BUTTON_WIDTH - RELEASE_BUTTON_WIDTH - 16.0,
                MARGIN - 6.0,
            ),
            NSSize::new(RELEASE_BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        release.setToolTip(Some(&NSString::from_str(tr!(
            "Check the family as a foundry's gate would, as `font release-check` does"
        ))));
        release.setAccessibilityIdentifier(Some(&NSString::from_str(ids::CHECK_RELEASE)));

        let status = NSTextField::labelWithString(&NSString::from_str(tr!("Checking…")), mtm);
        status.setFrame(NSRect::new(
            NSPoint::new(MARGIN, MARGIN),
            NSSize::new(
                WIDTH - 3.0 * MARGIN - 2.0 * BUTTON_WIDTH - RELEASE_BUTTON_WIDTH - 16.0,
                ROW_HEIGHT,
            ),
        ));
        status.setTextColor(Some(&NSColor::secondaryLabelColor()));
        status.setAccessibilityIdentifier(Some(&NSString::from_str(ids::CHECK_STATUS)));

        if let Some(content) = window.contentView() {
            content.addSubview(&scroll);
            content.addSubview(&status);
            content.addSubview(&release);
            content.addSubview(&fix);
            content.addSubview(&close);
        }
        CheckSheet {
            window,
            scroll,
            status,
            glyphs: Default::default(),
        }
    }

    /// Show that the fixes are running.
    pub fn set_fixing(&self, fixing: bool) {
        self.status.setStringValue(&NSString::from_str(if fixing {
            tr!("Fixing…")
        } else {
            ""
        }));
    }

    /// Show that the release check is building every style.
    pub fn set_releasing(&self, releasing: bool) {
        self.status
            .setStringValue(&NSString::from_str(if releasing {
                tr!("Building every style…")
            } else {
                ""
            }));
    }

    /// Show whether the list is being updated.
    pub fn set_checking(&self, checking: bool) {
        self.status.setStringValue(&NSString::from_str(if checking {
            tr!("Checking…")
        } else {
            ""
        }));
    }

    /// Show `rows`, one pressable line each, and the whole list as the
    /// table's accessible value.
    pub fn set_rows(&self, mtm: MainThreadMarker, target: &AnyObject, rows: &[CheckRow]) {
        let width = self.scroll.contentSize().width;
        let lines: Vec<String> = rows
            .iter()
            .map(|r| {
                ids::check_line_noted(
                    &ids::check_line(r.kind, &r.glyph, &r.message, &r.fix),
                    &r.notes,
                )
            })
            .collect();
        let count = lines.len().max(1);
        let height = (count as f64 * ROW_HEIGHT).max(self.scroll.contentSize().height);
        let list = NSView::initWithFrame(
            NSView::alloc(mtm),
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, height)),
        );
        list.setAccessibilityElement(true);
        // SAFETY: constant role string exported by AppKit.
        list.setAccessibilityRole(Some(unsafe { NSAccessibilityListRole }));
        list.setAccessibilityIdentifier(Some(&NSString::from_str(ids::CHECK_TABLE)));
        list.setAccessibilityLabel(Some(&NSString::from_str(tr!("Check"))));
        let value = NSString::from_str(&ids::check_value(&lines));
        // SAFETY: an NSString is a valid accessibility value.
        unsafe { list.setAccessibilityValue(Some(&value)) };

        if lines.is_empty() {
            let nothing =
                NSTextField::labelWithString(&NSString::from_str(ids::review_nothing()), mtm);
            nothing.setFrame(NSRect::new(
                NSPoint::new(4.0, height - ROW_HEIGHT),
                NSSize::new(width - 8.0, ROW_HEIGHT),
            ));
            nothing.setTextColor(Some(&NSColor::secondaryLabelColor()));
            list.addSubview(&nothing);
        }
        for (i, line) in lines.iter().enumerate() {
            // SAFETY: the selector is implemented by the target, which
            // outlives the sheet.
            let row = unsafe {
                NSButton::buttonWithTitle_target_action(
                    &NSString::from_str(line),
                    Some(target),
                    Some(sel!(openCheckRow:)),
                    mtm,
                )
            };
            row.setBordered(false);
            row.setAlignment(NSTextAlignment::Left);
            row.setFont(Some(&NSFont::systemFontOfSize(12.0)));
            row.setTag(i as isize);
            row.setFrame(NSRect::new(
                NSPoint::new(4.0, height - (i as f64 + 1.0) * ROW_HEIGHT),
                NSSize::new(width - 8.0, ROW_HEIGHT),
            ));
            // A release row names a style, not a glyph: its tip is its fix.
            let tip = if rows[i].kind == ids::CHECK_RELEASE_KIND {
                rows[i].fix.clone()
            } else {
                format!("{}\n{}", tr!("Open this glyph in the editor"), rows[i].fix)
            };
            row.setToolTip(Some(&NSString::from_str(&tip)));
            row.setAccessibilityIdentifier(Some(&NSString::from_str(&ids::check_row(i))));
            list.addSubview(&row);
        }
        *self.glyphs.borrow_mut() = rows
            .iter()
            .map(|r| {
                if r.kind == ids::CHECK_RELEASE_KIND {
                    String::new()
                } else {
                    r.glyph.clone()
                }
            })
            .collect();
        self.scroll.setDocumentView(Some(&list));
    }

    /// The glyph that the row at `index` opens.
    pub fn glyph(&self, index: usize) -> Option<String> {
        self.glyphs.borrow().get(index).cloned()
    }
}
