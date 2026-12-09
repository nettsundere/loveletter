//! The Compare Characters… sheet: every character beside the same character
//! in installed fonts, most different first, as `loveletter font compare`
//! lists them. The fonts field names the fonts in the order to try them;
//! the popup picks the characters (all, a template's or a script's). The
//! picture shows the first pairs side by side, and each row opens its glyph
//! in the editor.

use loveletter_ui_text::tr;

use loveletter_ui_ids as ids;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AllocAnyThread, MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityListRole, NSAutoresizingMaskOptions, NSBackingStoreType,
    NSButton, NSColor, NSFont, NSImage, NSImageScaling, NSImageView, NSPopUpButton, NSScrollView,
    NSTextAlignment, NSTextField, NSView, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{MainThreadMarker, NSPoint, NSRect, NSSize, NSString, ns_string};

const WIDTH: f64 = 820.0;
const HEIGHT: f64 = 660.0;
const MARGIN: f64 = 20.0;
const ROW_HEIGHT: f64 = 22.0;
const FIELD_HEIGHT: f64 = 24.0;
const BUTTON_WIDTH: f64 = 100.0;
const BUTTON_HEIGHT: f64 = 32.0;
const PICTURE_HEIGHT: f64 = 250.0;

#[derive(Debug, Clone)]
pub struct CompareCharsSheet {
    pub window: Retained<NSWindow>,
    fonts: Retained<NSTextField>,
    set: Retained<NSPopUpButton>,
    picture: Retained<NSImageView>,
    scroll: Retained<NSScrollView>,
    status: Retained<NSTextField>,
    /// The sets that the popup offers, by item: `None` for all characters.
    sets: Vec<Option<String>>,
    /// The glyph that each row opens, by row index.
    glyphs: std::rc::Rc<std::cell::RefCell<Vec<String>>>,
}

impl CompareCharsSheet {
    /// Build the sheet with `fonts` in the fonts field and `sets` (templates
    /// and scripts) in the popup after "All characters". Buttons send their
    /// actions to `target`, which must respond to `runCompareChars:`,
    /// `openCompareCharsRow:` and `compareCharsClose:`.
    pub fn new(mtm: MainThreadMarker, target: &AnyObject, fonts: &str, sets: &[String]) -> Self {
        let columns = crate::form::Columns::fit(
            mtm,
            WIDTH,
            MARGIN,
            &[tr!("Fonts:"), tr!("Characters:")],
            80.0,
        );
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
        window.setTitle(&NSString::from_str(tr!("Compare Characters\u{2026}")));
        window.setAccessibilityIdentifier(Some(&NSString::from_str(ids::COMPARE_CHARS_SHEET)));

        let label = |text: &str, y: f64| {
            let l = NSTextField::labelWithString(&NSString::from_str(text), mtm);
            l.setFrame(NSRect::new(
                NSPoint::new(MARGIN, y),
                NSSize::new(columns.label_width, FIELD_HEIGHT),
            ));
            l.setAlignment(NSTextAlignment::Right);
            l
        };
        let fonts_y = HEIGHT - MARGIN - FIELD_HEIGHT;
        let fonts_label = label(tr!("Fonts:"), fonts_y);
        let fonts_field = NSTextField::textFieldWithString(&NSString::from_str(fonts), mtm);
        fonts_field.setFrame(NSRect::new(
            NSPoint::new(columns.field_x, fonts_y),
            NSSize::new(columns.field_width, FIELD_HEIGHT),
        ));
        fonts_field.setToolTip(Some(&NSString::from_str(tr!(
            "The fonts to compare with, tried in this order for each character: installed names or font files, separated by commas"
        ))));
        fonts_field.setAccessibilityIdentifier(Some(&NSString::from_str(ids::COMPARE_CHARS_FONTS)));

        let set_y = fonts_y - FIELD_HEIGHT - 12.0;
        let set_label = label(tr!("Characters:"), set_y);
        let set = NSPopUpButton::initWithFrame_pullsDown(
            NSPopUpButton::alloc(mtm),
            NSRect::new(
                NSPoint::new(columns.field_x, set_y - 2.0),
                NSSize::new(240.0, FIELD_HEIGHT + 4.0),
            ),
            false,
        );
        let mut offered: Vec<Option<String>> = vec![None];
        set.addItemWithTitle(&NSString::from_str(tr!("All characters")));
        for name in sets {
            set.addItemWithTitle(&NSString::from_str(name));
            offered.push(Some(name.clone()));
        }
        set.setAccessibilityIdentifier(Some(&NSString::from_str(ids::COMPARE_CHARS_SET)));

        // SAFETY: every selector is implemented by the target, which outlives the sheet.
        let run = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Compare")),
                Some(target),
                Some(sel!(runCompareChars:)),
                mtm,
            )
        };
        run.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - BUTTON_WIDTH, set_y - 4.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        run.setKeyEquivalent(ns_string!("\r"));
        run.setAccessibilityIdentifier(Some(&NSString::from_str(ids::COMPARE_CHARS_RUN)));

        let picture_top = set_y - 12.0;
        let picture = NSImageView::new(mtm);
        picture.setFrame(NSRect::new(
            NSPoint::new(MARGIN, picture_top - PICTURE_HEIGHT),
            NSSize::new(WIDTH - 2.0 * MARGIN, PICTURE_HEIGHT),
        ));
        picture.setImageScaling(NSImageScaling::ScaleProportionallyDown);
        picture.setAccessibilityIdentifier(Some(&NSString::from_str(ids::COMPARE_CHARS_PICTURE)));

        let list_bottom = MARGIN + BUTTON_HEIGHT + 12.0;
        let list_top = picture_top - PICTURE_HEIGHT - 12.0;
        let scroll = NSScrollView::initWithFrame(
            NSScrollView::alloc(mtm),
            NSRect::new(
                NSPoint::new(MARGIN, list_bottom),
                NSSize::new(WIDTH - 2.0 * MARGIN, list_top - list_bottom),
            ),
        );
        scroll.setHasVerticalScroller(true);
        scroll.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );

        // SAFETY: see above.
        let close = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Close")),
                Some(target),
                Some(sel!(compareCharsClose:)),
                mtm,
            )
        };
        close.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - BUTTON_WIDTH, MARGIN - 6.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        close.setKeyEquivalent(ns_string!("\u{1b}"));
        close.setAccessibilityIdentifier(Some(&NSString::from_str(ids::COMPARE_CHARS_CLOSE)));

        let status = NSTextField::labelWithString(&NSString::from_str(""), mtm);
        status.setFrame(NSRect::new(
            NSPoint::new(MARGIN, MARGIN),
            NSSize::new(WIDTH - 3.0 * MARGIN - BUTTON_WIDTH, ROW_HEIGHT),
        ));
        status.setTextColor(Some(&NSColor::secondaryLabelColor()));
        status.setAccessibilityIdentifier(Some(&NSString::from_str(ids::COMPARE_CHARS_STATUS)));

        if let Some(content) = window.contentView() {
            for view in [&*fonts_label, &*fonts_field, &*set_label, &*status] {
                content.addSubview(view);
            }
            content.addSubview(&set);
            content.addSubview(&run);
            content.addSubview(&picture);
            content.addSubview(&scroll);
            content.addSubview(&close);
        }
        CompareCharsSheet {
            window,
            fonts: fonts_field,
            set,
            picture,
            scroll,
            status,
            sets: offered,
            glyphs: Default::default(),
        }
    }

    /// The fonts named in the field, in order.
    pub fn fonts(&self) -> Vec<String> {
        self.fonts
            .stringValue()
            .to_string()
            .split(',')
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .collect()
    }

    /// The set chosen in the popup; `None` for all characters.
    pub fn set(&self) -> Option<String> {
        let index = self.set.indexOfSelectedItem();
        usize::try_from(index)
            .ok()
            .and_then(|i| self.sets.get(i).cloned())
            .flatten()
    }

    pub fn set_status(&self, text: &str) {
        self.status.setStringValue(&NSString::from_str(text));
    }

    /// Show the picture that `font compare --sheet` wrote at `path`.
    pub fn set_picture(&self, path: &str) {
        // SAFETY: NSImage's designated initialiser; the path string outlives the call.
        let image = NSImage::initWithContentsOfFile(NSImage::alloc(), &NSString::from_str(path));
        self.picture.setImage(image.as_deref());
    }

    /// Show `rows`, one pressable line each, and the whole list as the
    /// list's accessible value.
    pub fn set_rows(
        &self,
        mtm: MainThreadMarker,
        target: &AnyObject,
        rows: &[loveletter_format::CompareRow],
    ) {
        let width = self.scroll.contentSize().width;
        let lines: Vec<String> = rows
            .iter()
            .map(|r| ids::compare_chars_line(&r.ch, &r.glyph, &r.reference, r.difference))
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
        list.setAccessibilityIdentifier(Some(&NSString::from_str(ids::COMPARE_CHARS_TABLE)));
        list.setAccessibilityLabel(Some(&NSString::from_str(tr!("Compare"))));
        let value = NSString::from_str(&lines.join("\n"));
        // SAFETY: an NSString is a valid accessibility value.
        unsafe { list.setAccessibilityValue(Some(&value)) };
        for (i, line) in lines.iter().enumerate() {
            // SAFETY: the selector is implemented by the target, which
            // outlives the sheet.
            let row = unsafe {
                NSButton::buttonWithTitle_target_action(
                    &NSString::from_str(line),
                    Some(target),
                    Some(sel!(openCompareCharsRow:)),
                    mtm,
                )
            };
            row.setBordered(false);
            row.setAlignment(NSTextAlignment::Left);
            row.setFont(Some(&NSFont::systemFontOfSize(13.0)));
            row.setTag(i as isize);
            row.setFrame(NSRect::new(
                NSPoint::new(4.0, height - (i as f64 + 1.0) * ROW_HEIGHT),
                NSSize::new(width - 8.0, ROW_HEIGHT),
            ));
            row.setToolTip(Some(&NSString::from_str(tr!(
                "Open this glyph in the editor"
            ))));
            row.setAccessibilityIdentifier(Some(&NSString::from_str(&ids::compare_chars_row(i))));
            list.addSubview(&row);
        }
        *self.glyphs.borrow_mut() = rows.iter().map(|r| r.glyph.clone()).collect();
        self.scroll.setDocumentView(Some(&list));
    }

    /// The glyph that the row at `index` opens.
    pub fn glyph(&self, index: usize) -> Option<String> {
        self.glyphs.borrow().get(index).cloned()
    }
}
