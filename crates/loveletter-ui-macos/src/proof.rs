//! The Proof… sheet shows the latest proof that `loveletter font proof`
//! draws: every page of every style, and what moved since the previous
//! proof. Each changed item is a row that shows the item framed on its page.
//! While the sheet is open, the app proofs again after every change, whoever
//! made it. There is no setting: opening the sheet is the request.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use loveletter_render::{ProofPage, ProofShown};
use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AllocAnyThread, MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityListRole, NSBackingStoreType, NSButton, NSColor, NSFont,
    NSImage, NSImageView, NSPopUpButton, NSScrollView, NSTextAlignment, NSTextField, NSView,
    NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{MainThreadMarker, NSArray, NSPoint, NSRect, NSSize, NSString, ns_string};

const WIDTH: f64 = 960.0;
const HEIGHT: f64 = 640.0;
const MARGIN: f64 = 20.0;
const LIST_WIDTH: f64 = 280.0;
const ROW_HEIGHT: f64 = 22.0;
const BUTTON_WIDTH: f64 = 110.0;
const BUTTON_HEIGHT: f64 = 32.0;

/// Where a changed item is: its page and its cell (x, y, width, height).
type ItemPlace = (String, (u32, u32, u32, u32));

/// What the sheet shows, kept so that the sheet can respond when the person
/// chooses a row or a page.
#[derive(Debug, Default)]
struct Shown {
    pages: Vec<ProofPage>,
    diffs: Vec<String>,
    /// For each row: the page (large size) and the frame of the cell on it.
    rows: Vec<Option<ItemPlace>>,
}

#[derive(Debug, Clone)]
pub struct ProofSheet {
    pub window: Retained<NSWindow>,
    status: Retained<NSTextField>,
    /// The field for the built font to proof against, when it names one.
    against: Retained<NSTextField>,
    list: Retained<NSScrollView>,
    page: Retained<NSPopUpButton>,
    picture: Retained<NSImageView>,
    pictures: Retained<NSScrollView>,
    run: Retained<NSButton>,
    shown: Rc<RefCell<Shown>>,
}

impl ProofSheet {
    /// Build the sheet. It shows "Proofing…" until the first proof is ready.
    /// Controls send their actions to `target`, which must respond to
    /// `openProofRow:`, `proofPageChanged:`, `runProof:`, `proofClose:` and
    /// `chooseProofAgainst:`.
    pub fn new(mtm: MainThreadMarker, target: &AnyObject) -> Self {
        // The caption column follows the captions in the current language.
        let label_width = crate::form::caption_column(mtm, &[tr!("Built font:")], 80.0);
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
        window.setTitle(&NSString::from_str(tr!("Proof")));
        window.setAccessibilityIdentifier(Some(&NSString::from_str(ids::PROOF_SHEET)));

        // SAFETY: every selector is implemented by the target, which outlives the sheet.
        let button = |title: &str, id: &str, action: objc2::runtime::Sel, x: f64| {
            let b = unsafe {
                NSButton::buttonWithTitle_target_action(
                    &NSString::from_str(title),
                    Some(target),
                    Some(action),
                    mtm,
                )
            };
            b.setFrame(NSRect::new(
                NSPoint::new(x, MARGIN - 6.0),
                NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
            ));
            b.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
            b
        };
        let close = button(
            tr!("Close"),
            ids::PROOF_CLOSE,
            sel!(proofClose:),
            WIDTH - MARGIN - BUTTON_WIDTH,
        );
        close.setKeyEquivalent(ns_string!("\u{1b}"));
        let run = button(
            tr!("Proof Again"),
            ids::PROOF_RUN,
            sel!(runProof:),
            WIDTH - MARGIN - 2.0 * BUTTON_WIDTH - 8.0,
        );
        run.setToolTip(Some(&NSString::from_str(tr!(
            "Proof every pair, capital and punctuation mark again now"
        ))));

        let top = HEIGHT - MARGIN - ROW_HEIGHT;
        let status = NSTextField::labelWithString(&NSString::from_str(ids::proof_busy()), mtm);
        status.setFrame(NSRect::new(
            NSPoint::new(MARGIN, top),
            NSSize::new(WIDTH - 3.0 * MARGIN - 300.0, ROW_HEIGHT),
        ));
        status.setTextColor(Some(&NSColor::secondaryLabelColor()));
        status.setAccessibilityIdentifier(Some(&NSString::from_str(ids::PROOF_STATUS)));

        let page = NSPopUpButton::initWithFrame_pullsDown(
            NSPopUpButton::alloc(mtm),
            NSRect::new(
                NSPoint::new(WIDTH - MARGIN - 300.0, top - 2.0),
                NSSize::new(300.0, 26.0),
            ),
            false,
        );
        page.setAccessibilityIdentifier(Some(&NSString::from_str(ids::PROOF_PAGE)));
        page.setAccessibilityLabel(Some(&NSString::from_str(tr!("Proof page"))));
        // SAFETY: the target implements `proofPageChanged:` and outlives the sheet.
        unsafe {
            page.setTarget(Some(target));
            page.setAction(Some(sel!(proofPageChanged:)));
        }

        // The built font to proof against: a path, filled in by Choose… or
        // typed. When the field is empty, the proof compares against the last
        // proof.
        let against_y = top - ROW_HEIGHT - 8.0;
        let against_caption = crate::form::caption(
            mtm,
            tr!("Built font:"),
            MARGIN,
            against_y,
            label_width,
            NSTextAlignment::Right,
        );
        let against = NSTextField::textFieldWithString(ns_string!(""), mtm);
        let field_x = MARGIN + label_width + 8.0;
        against.setFrame(NSRect::new(
            NSPoint::new(field_x, against_y),
            NSSize::new(WIDTH - field_x - MARGIN - BUTTON_WIDTH - 8.0, ROW_HEIGHT),
        ));
        against.setPlaceholderString(Some(ns_string!("release/Family-Regular.ttf")));
        against.setAccessibilityIdentifier(Some(&NSString::from_str(ids::PROOF_AGAINST_PATH)));
        against.setAccessibilityLabel(Some(&NSString::from_str(tr!(
            "A built font (.ttf, .otf or .ttc) to proof against instead of the last proof"
        ))));
        against.setToolTip(Some(&NSString::from_str(tr!(
            "A built font (.ttf, .otf or .ttc) to proof against instead of the last proof"
        ))));
        let choose = button(
            tr!("Choose\u{2026}"),
            ids::PROOF_AGAINST_CHOOSE,
            sel!(chooseProofAgainst:),
            WIDTH - MARGIN - BUTTON_WIDTH,
        );
        choose.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - BUTTON_WIDTH, against_y - 5.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        choose.setToolTip(Some(&NSString::from_str(tr!(
            "Choose a built font (.ttf, .otf or .ttc) to proof against"
        ))));

        let bottom = MARGIN + BUTTON_HEIGHT + 8.0;
        let body = against_y - 10.0 - bottom;
        let list = NSScrollView::initWithFrame(
            NSScrollView::alloc(mtm),
            NSRect::new(NSPoint::new(MARGIN, bottom), NSSize::new(LIST_WIDTH, body)),
        );
        list.setHasVerticalScroller(true);
        let picture_x = MARGIN + LIST_WIDTH + 12.0;
        let pictures = NSScrollView::initWithFrame(
            NSScrollView::alloc(mtm),
            NSRect::new(
                NSPoint::new(picture_x, bottom),
                NSSize::new(WIDTH - picture_x - MARGIN, body),
            ),
        );
        pictures.setHasVerticalScroller(true);
        pictures.setHasHorizontalScroller(true);
        let picture = NSImageView::new(mtm);
        picture.setAccessibilityIdentifier(Some(&NSString::from_str(ids::PROOF_PICTURE)));
        picture.setAccessibilityLabel(Some(&NSString::from_str(tr!("Proof page"))));
        pictures.setDocumentView(Some(&picture));

        if let Some(content) = window.contentView() {
            content.addSubview(&status);
            content.addSubview(&page);
            content.addSubview(&against_caption);
            content.addSubview(&against);
            content.addSubview(&choose);
            content.addSubview(&list);
            content.addSubview(&pictures);
            content.addSubview(&run);
            content.addSubview(&close);
        }
        let sheet = ProofSheet {
            window,
            status,
            against,
            list,
            page,
            picture,
            pictures,
            run,
            shown: Rc::default(),
        };
        sheet.set_rows(mtm, target, &[]);
        sheet
    }

    /// Show that a proof is running: set the status line and disable Proof
    /// Again.
    pub fn set_busy(&self) {
        self.status
            .setStringValue(&NSString::from_str(ids::proof_busy()));
        self.run.setEnabled(false);
    }

    /// The built font to proof against, when the field names one.
    pub fn against_path(&self) -> Option<PathBuf> {
        let text = self.against.stringValue().to_string();
        let text = text.trim();
        (!text.is_empty()).then(|| PathBuf::from(text))
    }

    pub fn set_against_path(&self, path: &Path) {
        self.against
            .setStringValue(&NSString::from_str(&path.display().to_string()));
    }

    /// Show why the proof could not be made.
    pub fn show_error(&self, text: &str) {
        self.status.setTextColor(Some(&NSColor::systemRedColor()));
        self.status.setStringValue(&NSString::from_str(text));
        self.run.setEnabled(true);
    }

    /// Show a proof: the line, the changed items, the pages, and the first
    /// picture of what moved (or else the first page).
    pub fn show(&self, mtm: MainThreadMarker, target: &AnyObject, shown: &ProofShown) {
        let report = &shown.report;
        self.status
            .setTextColor(Some(&NSColor::secondaryLabelColor()));
        // Against a built font: how many items differ, ranked. Otherwise:
        // what moved since the last proof.
        let status = match &report.against {
            Some(against) => ids::proof_against_status_line(
                against.changed_count,
                against.items,
                against.missing.len(),
                &against.labels[1],
            ),
            None => ids::proof_status_line(
                report.first,
                report.changed.len(),
                report.pages.len(),
                shown.nothing_new,
            ),
        };
        self.status.setStringValue(&NSString::from_str(&status));
        self.run.setEnabled(true);
        let lines: Vec<String> = report
            .changed
            .iter()
            .take(ids::PROOF_ROWS)
            .map(|c| match (&report.against, c.share) {
                (Some(_), Some(share)) => ids::proof_against_row_line(&c.text, &c.section, share),
                _ => ids::proof_row_line(&c.text, &c.section, &c.style),
            })
            .collect();
        {
            let mut kept = self.shown.borrow_mut();
            kept.pages = report.pages.clone();
            kept.diffs = report.diffs.clone();
            kept.rows = report
                .changed
                .iter()
                .take(ids::PROOF_ROWS)
                .map(|c| {
                    c.cells
                        .iter()
                        .max_by_key(|cell| cell.size)
                        .map(|cell| (cell.page.clone(), (cell.x, cell.y, cell.width, cell.height)))
                })
                .collect();
        }
        self.set_rows(mtm, target, &lines);
        self.page.removeAllItems();
        let titles: Vec<Retained<NSString>> = report
            .pages
            .iter()
            .map(|p| NSString::from_str(&ids::proof_page_line(&p.style, &p.section, p.size)))
            .collect();
        self.page
            .addItemsWithTitles(&NSArray::from_retained_slice(&titles));
        let first = report
            .diffs
            .first()
            .and_then(|d| {
                let name = Path::new(d).file_name()?;
                report
                    .pages
                    .iter()
                    .position(|p| Path::new(&p.path).file_name() == Some(name))
            })
            .unwrap_or(0);
        if !report.pages.is_empty() {
            self.page.selectItemAtIndex(first as isize);
            self.show_page(first);
        }
    }

    /// Show the page chosen in the menu, as a picture.
    pub fn page_changed(&self) {
        if let Ok(index) = usize::try_from(self.page.indexOfSelectedItem()) {
            self.show_page(index);
        }
    }

    /// When a row is pressed, show its page at the large size, scrolled to
    /// its cell.
    pub fn open_row(&self, index: usize) {
        let row = self.shown.borrow().rows.get(index).cloned().flatten();
        let Some((page, (x, y, w, h))) = row else {
            return;
        };
        // The cell names the picture that a person opens: the page or,
        // against a built font, the page's picture of what differs, which has
        // the same name.
        let name = Path::new(&page).file_name().map(ToOwned::to_owned);
        let at = self
            .shown
            .borrow()
            .pages
            .iter()
            .position(|p| Path::new(&p.path).file_name().map(ToOwned::to_owned) == name);
        let Some(at) = at else {
            return;
        };
        self.page.selectItemAtIndex(at as isize);
        self.show_page(at);
        // The picture is not flipped: its y runs up from the bottom.
        let height = self.picture.frame().size.height;
        let cell = NSRect::new(
            NSPoint::new(f64::from(x), height - f64::from(y) - f64::from(h)),
            NSSize::new(f64::from(w), f64::from(h)),
        );
        self.picture.scrollRectToVisible(cell);
    }

    /// Show page `index`: its picture of what moved when it has one.
    fn show_page(&self, index: usize) {
        let path = {
            let shown = self.shown.borrow();
            let Some(page) = shown.pages.get(index) else {
                return;
            };
            let name = Path::new(&page.path).file_name();
            shown
                .diffs
                .iter()
                .find(|d| Path::new(d).file_name() == name)
                .cloned()
                .unwrap_or_else(|| page.path.clone())
        };
        let image = NSImage::initWithContentsOfFile(NSImage::alloc(), &NSString::from_str(&path));
        if let Some(image) = &image {
            let size = image.size();
            self.picture
                .setFrame(NSRect::new(NSPoint::new(0.0, 0.0), size));
        }
        self.picture.setImage(image.as_deref());
        let value = NSString::from_str(&path);
        // SAFETY: an NSString is a valid accessibility value.
        unsafe { self.picture.setAccessibilityValue(Some(&value)) };
        if let Some(doc) = self.pictures.documentView() {
            let top = NSRect::new(
                NSPoint::new(0.0, doc.frame().size.height - 1.0),
                NSSize::new(1.0, 1.0),
            );
            doc.scrollRectToVisible(top);
        }
    }

    /// Show the changed items, one pressable row each, and set all of them as
    /// the accessible value of the list.
    fn set_rows(&self, mtm: MainThreadMarker, target: &AnyObject, lines: &[String]) {
        let width = self.list.contentSize().width;
        let height = (lines.len().max(1) as f64 * ROW_HEIGHT).max(self.list.contentSize().height);
        let list = NSView::initWithFrame(
            NSView::alloc(mtm),
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, height)),
        );
        list.setAccessibilityElement(true);
        // SAFETY: constant role string exported by AppKit.
        list.setAccessibilityRole(Some(unsafe { NSAccessibilityListRole }));
        list.setAccessibilityIdentifier(Some(&NSString::from_str(ids::PROOF_LIST)));
        list.setAccessibilityLabel(Some(&NSString::from_str(tr!("Changed items"))));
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
                    Some(sel!(openProofRow:)),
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
            row.setToolTip(Some(&NSString::from_str(tr!("Show this item on its page"))));
            row.setAccessibilityIdentifier(Some(&NSString::from_str(&ids::proof_row(i))));
            list.addSubview(&row);
        }
        self.list.setDocumentView(Some(&list));
    }
}
