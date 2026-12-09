//! The Hinting Check… sheet. A background task builds the font and hints it
//! from its skeleton, as `loveletter font hint check` does. While the task
//! runs, a line under the list shows how far it got. Then the sheet lists one
//! row per glyph, with the glyphs that could not be hinted first. Each row
//! says which zone edges and stems the skeleton gave, and how many of them
//! were hinted. Pressing a row shows that glyph's pixels at 11, 12, 13 and
//! 16 px, unhinted above and hinted below, and opens the glyph in the editor.
//! Closing the sheet cancels the check.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use loveletter_compile::hinting::{GlyphHintState, GlyphHinting, HintCheck};
use loveletter_font::{BackgroundTask, Font, Polled, Result};
use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AllocAnyThread, MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityListRole, NSAutoresizingMaskOptions, NSBackingStoreType,
    NSButton, NSColor, NSFont, NSImage, NSImageView, NSScrollView, NSTextAlignment, NSTextField,
    NSView, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{MainThreadMarker, NSData, NSPoint, NSRect, NSSize, NSString, ns_string};

const WIDTH: f64 = 820.0;
const HEIGHT: f64 = 540.0;
const MARGIN: f64 = 20.0;
const ROW_HEIGHT: f64 = 22.0;
const BUTTON_WIDTH: f64 = 90.0;
const BUTTON_HEIGHT: f64 = 32.0;
/// The width of the list; the preview takes the rest of the sheet.
const LIST_WIDTH: f64 = 440.0;

type Run = BackgroundTask<Result<Option<HintCheck>>>;

/// One row as the sheet shows it.
pub fn line(row: &GlyphHinting) -> String {
    let zones = row.zones.len();
    let stems = row.stems.len();
    let zones_hinted = row.zones.iter().filter(|z| z.hinted).count();
    let stems_hinted = row.stems.iter().filter(|s| s.hinted).count();
    match row.state {
        GlyphHintState::Unhinted => ids::hint_check_unhinted_line(&row.glyph, row.note.as_deref()),
        GlyphHintState::Partly => {
            ids::hint_check_partly_line(&row.glyph, zones_hinted, zones, stems_hinted, stems)
        }
        GlyphHintState::Hinted => ids::hint_check_hinted_line(&row.glyph, zones, stems),
        GlyphHintState::Parts => ids::hint_check_parts_line(&row.glyph),
        GlyphHintState::Empty => ids::hint_check_empty_line(&row.glyph),
    }
}

/// The colour a row is marked with.
fn colour(state: GlyphHintState) -> Retained<NSColor> {
    match state {
        GlyphHintState::Unhinted => NSColor::systemRedColor(),
        GlyphHintState::Partly => NSColor::systemOrangeColor(),
        GlyphHintState::Hinted => NSColor::systemGreenColor(),
        GlyphHintState::Parts | GlyphHintState::Empty => NSColor::secondaryLabelColor(),
    }
}

#[derive(Debug, Clone)]
pub struct HintCheckSheet {
    pub window: Retained<NSWindow>,
    scroll: Retained<NSScrollView>,
    summary: Retained<NSTextField>,
    preview: Retained<NSImageView>,
    caption: Retained<NSTextField>,
    /// The running check, and how many glyphs it has hinted out of how many.
    task: Rc<RefCell<Option<Run>>>,
    progress: Arc<(AtomicUsize, AtomicUsize)>,
    /// The finished check: the report, and the hinted font that the preview
    /// draws.
    done: Rc<RefCell<Option<HintCheck>>>,
    /// The glyph that each row shows, by row index.
    glyphs: Rc<RefCell<Vec<String>>>,
}

impl HintCheckSheet {
    /// Build the sheet and start the check of `font` (built from `source`)
    /// on a background task. Buttons send their actions to `target`, which
    /// must respond to `openHintCheckRow:` and `hintCheckClose:`.
    pub fn new(
        mtm: MainThreadMarker,
        target: &AnyObject,
        font: Font,
        source: std::path::PathBuf,
    ) -> Self {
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
        window.setTitle(&NSString::from_str(tr!("Hinting Check")));
        window.setAccessibilityIdentifier(Some(&NSString::from_str(ids::HINT_CHECK_SHEET)));

        let list_bottom = MARGIN + BUTTON_HEIGHT + 12.0;
        let scroll = NSScrollView::initWithFrame(
            NSScrollView::alloc(mtm),
            NSRect::new(
                NSPoint::new(MARGIN, list_bottom),
                NSSize::new(LIST_WIDTH, HEIGHT - MARGIN - list_bottom),
            ),
        );
        scroll.setHasVerticalScroller(true);
        scroll.setAutoresizingMask(NSAutoresizingMaskOptions::ViewHeightSizable);

        let side = MARGIN + LIST_WIDTH + MARGIN;
        let side_width = WIDTH - side - MARGIN;
        let preview = NSImageView::new(mtm);
        let preview_height = 200.0;
        preview.setFrame(NSRect::new(
            NSPoint::new(side, HEIGHT - MARGIN - preview_height),
            NSSize::new(side_width, preview_height),
        ));
        preview.setAccessibilityIdentifier(Some(&NSString::from_str(ids::HINT_CHECK_PREVIEW)));
        let caption = NSTextField::wrappingLabelWithString(
            &NSString::from_str(&ids::hint_check_preview_caption(None)),
            mtm,
        );
        caption.setFrame(NSRect::new(
            NSPoint::new(
                side,
                HEIGHT - MARGIN - preview_height - 8.0 - 3.0 * ROW_HEIGHT,
            ),
            NSSize::new(side_width, 3.0 * ROW_HEIGHT),
        ));
        caption.setFont(Some(&NSFont::systemFontOfSize(11.0)));
        caption.setTextColor(Some(&NSColor::secondaryLabelColor()));
        caption
            .setAccessibilityIdentifier(Some(&NSString::from_str(ids::HINT_CHECK_PREVIEW_CAPTION)));

        // SAFETY: the selector is implemented by the target, which outlives the sheet.
        let close = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Close")),
                Some(target),
                Some(sel!(hintCheckClose:)),
                mtm,
            )
        };
        close.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - BUTTON_WIDTH, MARGIN - 6.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        close.setKeyEquivalent(ns_string!("\u{1b}"));
        close.setAccessibilityIdentifier(Some(&NSString::from_str(ids::HINT_CHECK_CLOSE)));

        let summary =
            NSTextField::labelWithString(&NSString::from_str(&ids::hint_check_building()), mtm);
        summary.setFrame(NSRect::new(
            NSPoint::new(MARGIN, MARGIN),
            NSSize::new(WIDTH - 3.0 * MARGIN - BUTTON_WIDTH, ROW_HEIGHT),
        ));
        summary.setTextColor(Some(&NSColor::secondaryLabelColor()));
        summary.setAccessibilityIdentifier(Some(&NSString::from_str(ids::HINT_CHECK_SUMMARY)));

        if let Some(content) = window.contentView() {
            content.addSubview(&scroll);
            content.addSubview(&preview);
            content.addSubview(&caption);
            content.addSubview(&summary);
            content.addSubview(&close);
        }

        let progress = Arc::new((AtomicUsize::new(0), AtomicUsize::new(0)));
        let told = progress.clone();
        let task = BackgroundTask::start(move |cancelled| {
            loveletter_compile::hinting::check(&font, &source, cancelled, &|done, total| {
                told.0.store(done, Ordering::Relaxed);
                told.1.store(total, Ordering::Relaxed);
            })
        });
        HintCheckSheet {
            window,
            scroll,
            summary,
            preview,
            caption,
            task: Rc::new(RefCell::new(Some(task))),
            progress,
            done: Default::default(),
            glyphs: Default::default(),
        }
    }

    /// Cancel the check, if it is still running.
    pub fn cancel(&self) {
        if let Some(task) = self.task.borrow_mut().take() {
            task.cancel();
        }
    }

    /// On each timer tick, show how far the check got. When the check is
    /// done, list the rows.
    pub fn poll(&self, mtm: MainThreadMarker, target: &AnyObject) {
        let polled = match self.task.borrow().as_ref() {
            Some(task) => task.poll(),
            None => return,
        };
        let result = match polled {
            Polled::Running => {
                let total = self.progress.1.load(Ordering::Relaxed);
                let line = if total == 0 {
                    ids::hint_check_building()
                } else {
                    ids::hint_check_progress(self.progress.0.load(Ordering::Relaxed), total)
                };
                self.summary.setStringValue(&NSString::from_str(&line));
                return;
            }
            Polled::Done(result) => result,
            Polled::Stopped => Ok(None),
        };
        self.task.borrow_mut().take();
        match result {
            Ok(Some(check)) => {
                self.set_rows(mtm, target, &check);
                *self.done.borrow_mut() = Some(check);
            }
            Ok(None) => {}
            Err(e) => self
                .summary
                .setStringValue(&NSString::from_str(&crate::app::plain_error(
                    tr!("Could not check the hinting"),
                    &e,
                ))),
        }
    }

    fn set_rows(&self, mtm: MainThreadMarker, target: &AnyObject, check: &HintCheck) {
        let rows = check.report.for_review();
        let count = |state: GlyphHintState| rows.iter().filter(|r| r.state == state).count();
        let drawn = rows
            .iter()
            .filter(|r| r.state != GlyphHintState::Empty && r.state != GlyphHintState::Parts)
            .count();
        self.summary
            .setStringValue(&NSString::from_str(&ids::hint_check_summary(
                check.report.glyphs_hinted,
                drawn,
                count(GlyphHintState::Unhinted),
                count(GlyphHintState::Partly),
            )));
        let width = self.scroll.contentSize().width;
        let lines: Vec<String> = rows.iter().map(|r| line(r)).collect();
        let height = (lines.len().max(1) as f64 * ROW_HEIGHT).max(self.scroll.contentSize().height);
        let list = NSView::initWithFrame(
            NSView::alloc(mtm),
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, height)),
        );
        list.setAccessibilityElement(true);
        // SAFETY: constant role string exported by AppKit.
        list.setAccessibilityRole(Some(unsafe { NSAccessibilityListRole }));
        list.setAccessibilityIdentifier(Some(&NSString::from_str(ids::HINT_CHECK_TABLE)));
        list.setAccessibilityLabel(Some(&NSString::from_str(tr!("Hinting Check"))));
        let value = NSString::from_str(&lines.join("\n"));
        // SAFETY: an NSString is a valid accessibility value.
        unsafe { list.setAccessibilityValue(Some(&value)) };
        const MARK: f64 = 18.0;
        for (i, (text, row)) in lines.iter().zip(&rows).enumerate() {
            let y = height - (i as f64 + 1.0) * ROW_HEIGHT;
            let mark = NSTextField::labelWithString(ns_string!("\u{25cf}"), mtm);
            mark.setTextColor(Some(&colour(row.state)));
            mark.setFrame(NSRect::new(
                NSPoint::new(4.0, y),
                NSSize::new(MARK, ROW_HEIGHT),
            ));
            list.addSubview(&mark);
            // SAFETY: the selector is implemented by the target, which
            // outlives the sheet.
            let button = unsafe {
                NSButton::buttonWithTitle_target_action(
                    &NSString::from_str(text),
                    Some(target),
                    Some(sel!(openHintCheckRow:)),
                    mtm,
                )
            };
            button.setBordered(false);
            button.setAlignment(NSTextAlignment::Left);
            button.setFont(Some(&NSFont::systemFontOfSize(12.0)));
            button.setTag(i as isize);
            button.setFrame(NSRect::new(
                NSPoint::new(4.0 + MARK, y),
                NSSize::new(width - 8.0 - MARK, ROW_HEIGHT),
            ));
            button.setToolTip(Some(&NSString::from_str(tr!(
                "Show the glyph's pixels and open it in the editor"
            ))));
            button.setAccessibilityIdentifier(Some(&NSString::from_str(&ids::hint_check_row(i))));
            list.addSubview(&button);
        }
        *self.glyphs.borrow_mut() = rows.iter().map(|r| r.glyph.clone()).collect();
        self.scroll.setDocumentView(Some(&list));
    }

    /// Show the pixels of the glyph at row `index`, and give its name back
    /// for the editor.
    pub fn select(&self, index: usize) -> Option<String> {
        let glyph = self.glyphs.borrow().get(index).cloned()?;
        let png = self
            .done
            .borrow()
            .as_ref()
            .and_then(|c| loveletter_compile::hinting::preview_png(&c.ttf, &glyph).ok());
        let caption = ids::hint_check_preview_caption(Some(&glyph));
        match png {
            Some(png) => {
                let data = NSData::with_bytes(&png);
                let image = NSImage::initWithData(NSImage::alloc(), &data);
                self.preview.setImage(image.as_deref());
            }
            None => self.preview.setImage(None),
        }
        self.preview
            .setAccessibilityLabel(Some(&NSString::from_str(&caption)));
        self.caption.setStringValue(&NSString::from_str(&caption));
        Some(glyph)
    }
}
