//! The Compare Text window: the same text set in labelled rows, one per
//! source, as `loveletter render rows` sets them. A source is a style of the
//! font, the font as it stood some changes ago, or another font (a file, or
//! an installed font by name). The window runs the command and shows its
//! picture. It is a window of its own, not a sheet, so that a person keeps
//! it open beside the font while they or an agent change it; it sets the
//! rows again after every change.

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AllocAnyThread, MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityListRole, NSAutoresizingMaskOptions, NSBackingStoreType,
    NSButton, NSColor, NSFont, NSImage, NSImageView, NSPopUpButton, NSScrollView, NSTextAlignment,
    NSTextField, NSView, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{MainThreadMarker, NSPoint, NSRect, NSSize, NSString, ns_string};

const WIDTH: f64 = 820.0;
const HEIGHT: f64 = 640.0;
const MARGIN: f64 = 20.0;
const FIELD_HEIGHT: f64 = 24.0;
const ROW_HEIGHT: f64 = 24.0;
const BUTTON_WIDTH: f64 = 100.0;
const BUTTON_HEIGHT: f64 = 32.0;
const SIZE_WIDTH: f64 = 56.0;
const SOURCE_WIDTH: f64 = 170.0;
/// The rows list shows this many rows before it scrolls.
const LIST_ROWS: f64 = 5.0;

/// What one run of `render rows` was asked for. The window runs again when
/// what it would ask for now differs from what it last asked for.
#[derive(Debug, Clone, PartialEq)]
pub struct Asked {
    pub text: String,
    /// The size field as typed, in pixels per em.
    pub size: String,
    /// The rows, as `render rows --row` names their sources.
    pub rows: Vec<String>,
}

/// What the source menu's chosen item asks for.
enum Kind {
    Style(String),
    ChangesAgo,
    AnotherFont,
}

#[derive(Debug)]
pub struct CompareTextWindow {
    pub window: Retained<NSWindow>,
    text: Retained<NSTextField>,
    size: Retained<NSTextField>,
    source: Retained<NSPopUpButton>,
    value: Retained<NSTextField>,
    choose: Retained<NSButton>,
    /// The next row's own caption; empty for the one that the command writes.
    caption: Retained<NSTextField>,
    list: Retained<NSScrollView>,
    picture: Retained<NSImageView>,
    pictures: Retained<NSScrollView>,
    status: Retained<NSTextField>,
    /// The font that the rows belong to: its designspace or UFO.
    font: RefCell<PathBuf>,
    /// The family's styles, the first items of the source menu.
    styles: RefCell<Vec<String>>,
    /// The rows, top to bottom, as `render rows --row` names their sources.
    rows: RefCell<Vec<String>>,
    /// What the last run asked for, once one ran.
    last: RefCell<Option<Asked>>,
    /// The picture shown, which goes once the next one is in.
    shown_file: RefCell<Option<PathBuf>>,
    /// The list of rows that the last one replaced.
    replaced_list: RefCell<Option<Retained<NSView>>>,
}

impl CompareTextWindow {
    /// Build the window for the font at `font`, with a row for every style
    /// of its family (`styles`), as `render rows` sets them when no row is
    /// named, and `text` in the text field. Controls send their actions to
    /// `target`, which must respond to `compareTextSourceChanged:`,
    /// `compareTextChoose:`, `compareTextAdd:`, `compareTextRemove:` and
    /// `compareTextClose:`.
    pub fn new(
        mtm: MainThreadMarker,
        target: &AnyObject,
        font: &Path,
        styles: &[String],
        text: &str,
    ) -> Self {
        let columns = crate::form::Columns::fit(
            mtm,
            WIDTH,
            MARGIN,
            &[tr!("Text:"), tr!("Add row:"), tr!("Caption:")],
            70.0,
        );
        // SAFETY: standard initialiser; `setReleasedWhenClosed(false)` keeps
        // ownership with our Retained handle instead of AppKit.
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(WIDTH, HEIGHT)),
                NSWindowStyleMask::Titled
                    | NSWindowStyleMask::Closable
                    | NSWindowStyleMask::Miniaturizable
                    | NSWindowStyleMask::Resizable,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        // SAFETY: see above.
        unsafe { window.setReleasedWhenClosed(false) };
        window.setTitle(&NSString::from_str(tr!("Compare Text")));
        window.setAccessibilityIdentifier(Some(&NSString::from_str(ids::COMPARE_TEXT_WINDOW)));
        window.setContentMinSize(NSSize::new(WIDTH, HEIGHT));
        // A blackbox test drives this window through the accessibility tree,
        // which does not need the window to be seen.
        if std::env::var("LOVELETTER_UI_TEST").is_ok() {
            window.setAlphaValue(0.0);
        }
        let content = NSView::new(mtm);
        window.setContentView(Some(&content));
        let pinned_top = NSAutoresizingMaskOptions::ViewMinYMargin;
        let wide_top =
            NSAutoresizingMaskOptions::ViewMinYMargin | NSAutoresizingMaskOptions::ViewWidthSizable;
        let right_top =
            NSAutoresizingMaskOptions::ViewMinYMargin | NSAutoresizingMaskOptions::ViewMinXMargin;

        // SAFETY: every selector is implemented by the target, which outlives the window.
        let button = |title: &str, id: &str, action: objc2::runtime::Sel| {
            let b = unsafe {
                NSButton::buttonWithTitle_target_action(
                    &NSString::from_str(title),
                    Some(target),
                    Some(action),
                    mtm,
                )
            };
            b.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
            b
        };

        // The text, and the size that every row is set at.
        let text_y = HEIGHT - MARGIN - FIELD_HEIGHT;
        let text_caption = crate::form::caption(
            mtm,
            tr!("Text:"),
            MARGIN,
            text_y,
            columns.label_width,
            NSTextAlignment::Right,
        );
        text_caption.setAutoresizingMask(pinned_top);
        let size_caption_width = crate::form::caption_column(mtm, &[tr!("Size:")], 36.0);
        let size_x = WIDTH - MARGIN - SIZE_WIDTH - 28.0;
        let size_caption_x = size_x - 8.0 - size_caption_width;
        let text_field = NSTextField::textFieldWithString(&NSString::from_str(text), mtm);
        text_field.setFrame(NSRect::new(
            NSPoint::new(columns.field_x, text_y),
            NSSize::new(size_caption_x - 16.0 - columns.field_x, FIELD_HEIGHT),
        ));
        text_field.setAutoresizingMask(wide_top);
        text_field.setAccessibilityIdentifier(Some(&NSString::from_str(ids::COMPARE_TEXT_TEXT)));
        text_field.setAccessibilityLabel(Some(&NSString::from_str(tr!("Text:"))));
        text_field.setToolTip(Some(&NSString::from_str(tr!(
            "Type the text to set in every row."
        ))));
        let size_caption = crate::form::caption(
            mtm,
            tr!("Size:"),
            size_caption_x,
            text_y,
            size_caption_width,
            NSTextAlignment::Right,
        );
        size_caption.setAutoresizingMask(right_top);
        let size_field = NSTextField::textFieldWithString(
            &NSString::from_str(&ids::COMPARE_TEXT_DEFAULT_SIZE.to_string()),
            mtm,
        );
        size_field.setFrame(NSRect::new(
            NSPoint::new(size_x, text_y),
            NSSize::new(SIZE_WIDTH, FIELD_HEIGHT),
        ));
        size_field.setAutoresizingMask(right_top);
        size_field.setAccessibilityIdentifier(Some(&NSString::from_str(ids::COMPARE_TEXT_SIZE)));
        size_field.setAccessibilityLabel(Some(&NSString::from_str(tr!("Pixels per em"))));
        size_field.setToolTip(Some(&NSString::from_str(tr!("Pixels per em"))));
        let px = NSTextField::labelWithString(ns_string!("px"), mtm);
        px.setFrame(NSRect::new(
            NSPoint::new(size_x + SIZE_WIDTH + 4.0, text_y + 3.0),
            NSSize::new(24.0, crate::form::CAPTION_HEIGHT),
        ));
        px.setAutoresizingMask(right_top);
        px.setTextColor(Some(&NSColor::secondaryLabelColor()));

        // The next row: its source, and the value that some sources take.
        let add_y = text_y - FIELD_HEIGHT - 14.0;
        let add_caption = crate::form::caption(
            mtm,
            tr!("Add row:"),
            MARGIN,
            add_y,
            columns.label_width,
            NSTextAlignment::Right,
        );
        add_caption.setAutoresizingMask(pinned_top);
        let source = NSPopUpButton::initWithFrame_pullsDown(
            NSPopUpButton::alloc(mtm),
            NSRect::new(
                NSPoint::new(columns.field_x, add_y - 2.0),
                NSSize::new(SOURCE_WIDTH, FIELD_HEIGHT + 4.0),
            ),
            false,
        );
        source.setAutoresizingMask(pinned_top);
        source.setAccessibilityIdentifier(Some(&NSString::from_str(ids::COMPARE_TEXT_SOURCE)));
        source.setAccessibilityLabel(Some(&NSString::from_str(tr!("Source of the next row"))));
        source.setToolTip(Some(&NSString::from_str(tr!(
            "The same text in a style, the font some changes ago, or another font, one row each"
        ))));
        // SAFETY: the target implements `compareTextSourceChanged:` and outlives the window.
        unsafe {
            source.setTarget(Some(target));
            source.setAction(Some(sel!(compareTextSourceChanged:)));
        }
        let add = button(tr!("Add Row"), ids::COMPARE_TEXT_ADD, sel!(compareTextAdd:));
        let add_x = WIDTH - MARGIN - BUTTON_WIDTH;
        add.setFrame(NSRect::new(
            NSPoint::new(add_x, add_y - 5.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        add.setAutoresizingMask(right_top);
        add.setToolTip(Some(&NSString::from_str(tr!(
            "The same text in a style, the font some changes ago, or another font, one row each"
        ))));
        let choose = button(
            tr!("Choose\u{2026}"),
            ids::COMPARE_TEXT_CHOOSE,
            sel!(compareTextChoose:),
        );
        let choose_x = add_x - 8.0 - BUTTON_WIDTH;
        choose.setFrame(NSRect::new(
            NSPoint::new(choose_x, add_y - 5.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        choose.setAutoresizingMask(right_top);
        choose.setToolTip(Some(&NSString::from_str(tr!(
            "Choose a font to set the row in: a .designspace, a .ufo, or a built font (.ttf, .otf or .ttc)"
        ))));
        let value_x = columns.field_x + SOURCE_WIDTH + 8.0;
        let value = NSTextField::textFieldWithString(ns_string!(""), mtm);
        value.setFrame(NSRect::new(
            NSPoint::new(value_x, add_y),
            NSSize::new(choose_x - 8.0 - value_x, FIELD_HEIGHT),
        ));
        value.setAutoresizingMask(wide_top);
        value.setAccessibilityIdentifier(Some(&NSString::from_str(ids::COMPARE_TEXT_VALUE)));
        value.setAccessibilityLabel(Some(&NSString::from_str(tr!(
            "A font file or an installed font's name"
        ))));
        // Return in the field adds the row.
        // SAFETY: the target implements `compareTextAdd:` and outlives the window.
        unsafe {
            value.setTarget(Some(target));
            value.setAction(Some(sel!(compareTextAdd:)));
        }
        // Only Return adds the row, not leaving the field.
        if let Some(cell) = value.cell() {
            cell.setSendsActionOnEndEditing(false);
        }

        // The next row's own caption.
        let caption_y = add_y - FIELD_HEIGHT - 12.0;
        let caption_caption = crate::form::caption(
            mtm,
            tr!("Caption:"),
            MARGIN,
            caption_y,
            columns.label_width,
            NSTextAlignment::Right,
        );
        caption_caption.setAutoresizingMask(pinned_top);
        let caption = NSTextField::textFieldWithString(ns_string!(""), mtm);
        caption.setFrame(NSRect::new(
            NSPoint::new(columns.field_x, caption_y),
            NSSize::new(choose_x - 8.0 - columns.field_x, FIELD_HEIGHT),
        ));
        caption.setAutoresizingMask(wide_top);
        caption.setAccessibilityIdentifier(Some(&NSString::from_str(ids::COMPARE_TEXT_CAPTION)));
        caption.setAccessibilityLabel(Some(&NSString::from_str(tr!("Caption:"))));
        caption.setPlaceholderString(Some(&NSString::from_str(tr!(
            "Optional: the name over the row"
        ))));
        caption.setToolTip(Some(&NSString::from_str(tr!(
            "A caption of your own for the next row, such as before; left empty, the caption names the source"
        ))));
        // Return in the field adds the row, as it does in the value field.
        // SAFETY: the target implements `compareTextAdd:` and outlives the window.
        unsafe {
            caption.setTarget(Some(target));
            caption.setAction(Some(sel!(compareTextAdd:)));
        }
        if let Some(cell) = caption.cell() {
            cell.setSendsActionOnEndEditing(false);
        }

        // The rows, then the picture of them.
        let list_top = caption_y - 14.0;
        let list_height = LIST_ROWS * ROW_HEIGHT + 4.0;
        let list = NSScrollView::initWithFrame(
            NSScrollView::alloc(mtm),
            NSRect::new(
                NSPoint::new(columns.field_x, list_top - list_height),
                NSSize::new(WIDTH - MARGIN - columns.field_x, list_height),
            ),
        );
        list.setHasVerticalScroller(true);
        list.setBorderType(objc2_app_kit::NSBorderType::BezelBorder);
        list.setAutoresizingMask(wide_top);
        let rows_caption = crate::form::caption(
            mtm,
            tr!("Rows"),
            MARGIN,
            list_top - ROW_HEIGHT,
            columns.label_width,
            NSTextAlignment::Right,
        );
        rows_caption.setAutoresizingMask(pinned_top);

        let bottom = MARGIN + BUTTON_HEIGHT + 8.0;
        let pictures_top = list_top - list_height - 12.0;
        let pictures = NSScrollView::initWithFrame(
            NSScrollView::alloc(mtm),
            NSRect::new(
                NSPoint::new(MARGIN, bottom),
                NSSize::new(WIDTH - 2.0 * MARGIN, pictures_top - bottom),
            ),
        );
        pictures.setHasVerticalScroller(true);
        pictures.setHasHorizontalScroller(true);
        pictures.setBorderType(objc2_app_kit::NSBorderType::BezelBorder);
        pictures.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        let picture = NSImageView::new(mtm);
        picture.setAccessibilityIdentifier(Some(&NSString::from_str(ids::COMPARE_TEXT_PICTURE)));
        picture.setAccessibilityLabel(Some(&NSString::from_str(tr!("Text rows"))));
        let none = NSString::from_str("-");
        // SAFETY: an NSString is a valid accessibility value.
        unsafe { picture.setAccessibilityValue(Some(&none)) };
        pictures.setDocumentView(Some(&picture));

        // The status line and Close.
        let close = button(
            tr!("Close"),
            ids::COMPARE_TEXT_CLOSE,
            sel!(compareTextClose:),
        );
        close.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - BUTTON_WIDTH, MARGIN - 6.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        close.setKeyEquivalent(ns_string!("\u{1b}"));
        close.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
        let status = NSTextField::labelWithString(ns_string!(""), mtm);
        status.setFrame(NSRect::new(
            NSPoint::new(MARGIN, MARGIN),
            NSSize::new(WIDTH - 3.0 * MARGIN - BUTTON_WIDTH, ROW_HEIGHT),
        ));
        status.setTextColor(Some(&NSColor::secondaryLabelColor()));
        status.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
        status.setAccessibilityIdentifier(Some(&NSString::from_str(ids::COMPARE_TEXT_STATUS)));

        for view in [
            &*text_caption,
            &*text_field,
            &*size_caption,
            &*size_field,
            &*px,
            &*add_caption,
            &*value,
            &*caption_caption,
            &*caption,
            &*rows_caption,
            &*status,
        ] {
            content.addSubview(view);
        }
        content.addSubview(&source);
        content.addSubview(&choose);
        content.addSubview(&add);
        content.addSubview(&list);
        content.addSubview(&pictures);
        content.addSubview(&close);
        // Tab walks the controls in the order that they stand.
        window.setAutorecalculatesKeyViewLoop(true);
        let first: &NSView = &text_field;
        window.setInitialFirstResponder(Some(first));

        let this = CompareTextWindow {
            window,
            text: text_field,
            size: size_field,
            source,
            value,
            choose,
            caption,
            list,
            picture,
            pictures,
            status,
            font: RefCell::new(font.to_path_buf()),
            styles: RefCell::new(Vec::new()),
            rows: RefCell::new(styles.iter().map(|s| format!("style:{s}")).collect()),
            last: RefCell::new(None),
            shown_file: RefCell::new(None),
            replaced_list: RefCell::new(None),
        };
        this.follow_styles(styles);
        this.show_rows(mtm, target);
        this
    }

    /// Offer `styles` as the first items of the source menu. The menu is
    /// filled again only when the family's styles changed, and the item
    /// chosen stays chosen.
    pub fn follow_styles(&self, styles: &[String]) {
        if *self.styles.borrow() == styles {
            return;
        }
        let chosen = self
            .source
            .titleOfSelectedItem()
            .map(|t| t.to_string())
            .unwrap_or_default();
        self.source.removeAllItems();
        for title in styles.iter().map(String::as_str).chain([
            ids::compare_text_changes_item(),
            ids::compare_text_font_item(),
        ]) {
            self.source.addItemWithTitle(&NSString::from_str(title));
        }
        self.source
            .selectItemWithTitle(&NSString::from_str(&chosen));
        if self.source.indexOfSelectedItem() < 0 {
            self.source.selectItemAtIndex(0);
        }
        *self.styles.borrow_mut() = styles.to_vec();
        self.source_changed();
    }

    /// What the source menu's chosen item asks for.
    fn kind(&self) -> Kind {
        let index = usize::try_from(self.source.indexOfSelectedItem()).unwrap_or(0);
        let styles = self.styles.borrow();
        match index.checked_sub(styles.len()) {
            None => Kind::Style(styles.get(index).cloned().unwrap_or_default()),
            Some(0) => Kind::ChangesAgo,
            Some(_) => Kind::AnotherFont,
        }
    }

    /// The value field and Choose… serve only the sources that take a value:
    /// how many changes ago (1 to start with), or another font.
    pub fn source_changed(&self) {
        let (value, choose) = match self.kind() {
            Kind::Style(_) => {
                self.value.setStringValue(ns_string!(""));
                self.value.setPlaceholderString(None);
                (false, false)
            }
            Kind::ChangesAgo => {
                self.value.setStringValue(ns_string!("1"));
                self.value.setPlaceholderString(None);
                self.value.setAccessibilityLabel(Some(&NSString::from_str(
                    ids::compare_text_changes_item(),
                )));
                (true, false)
            }
            Kind::AnotherFont => {
                self.value.setStringValue(ns_string!(""));
                let hint = NSString::from_str(tr!("A font file or an installed font's name"));
                self.value.setPlaceholderString(Some(&hint));
                self.value.setAccessibilityLabel(Some(&hint));
                (true, true)
            }
        };
        self.value.setEnabled(value);
        self.choose.setEnabled(choose);
    }

    /// The source of the row that Add Row would add, as `render rows --row`
    /// names it with the caption typed, or what to type first.
    pub fn next_row(&self) -> Result<String, &'static str> {
        let caption = self.caption.stringValue().to_string();
        if caption.contains('=') {
            return Err(tr!("A caption cannot hold \u{201c}=\u{201d}."));
        }
        self.next_source()
            .map(|source| ids::compare_text_row_source(&source, &caption))
    }

    /// The source that the menu and the value field name.
    fn next_source(&self) -> Result<String, &'static str> {
        let value = self.value.stringValue().to_string();
        let value = value.trim();
        match self.kind() {
            Kind::Style(name) => Ok(format!("style:{name}")),
            Kind::ChangesAgo => match value.parse::<usize>() {
                Ok(n) if n > 0 => Ok(format!("before:{n}")),
                _ => Err(tr!(
                    "Type how many changes ago, a whole number of 1 or more."
                )),
            },
            Kind::AnotherFont if value.is_empty() => Err(tr!(
                "Type a font file or the name of an installed font, or press Choose\u{2026}."
            )),
            Kind::AnotherFont => Ok(format!("font:{value}")),
        }
    }

    pub fn add_row(&self, mtm: MainThreadMarker, target: &AnyObject, source: String) {
        self.rows.borrow_mut().push(source);
        self.caption.setStringValue(ns_string!(""));
        self.show_rows(mtm, target);
    }

    pub fn remove_row(&self, mtm: MainThreadMarker, target: &AnyObject, index: usize) {
        {
            let mut rows = self.rows.borrow_mut();
            if index >= rows.len() {
                return;
            }
            rows.remove(index);
        }
        self.show_rows(mtm, target);
    }

    /// The font that the rows belong to: its designspace or UFO.
    pub fn font(&self) -> PathBuf {
        self.font.borrow().clone()
    }

    /// Whether the person has the window open: on screen, or in the Dock.
    pub fn open(&self) -> bool {
        self.window.isVisible() || self.window.isMiniaturized()
    }

    /// Start again from a row for every style of the family: another font
    /// (at `font`) is open now.
    pub fn reset_rows(
        &self,
        mtm: MainThreadMarker,
        target: &AnyObject,
        font: &Path,
        styles: &[String],
    ) {
        *self.font.borrow_mut() = font.to_path_buf();
        *self.rows.borrow_mut() = styles.iter().map(|s| format!("style:{s}")).collect();
        *self.last.borrow_mut() = None;
        self.follow_styles(styles);
        self.show_rows(mtm, target);
        self.clear_picture();
    }

    /// Take the text, the size and the rows of `asked`: a window built again
    /// in another language keeps what the person set up.
    pub fn restore(&self, mtm: MainThreadMarker, target: &AnyObject, asked: &Asked) {
        self.text.setStringValue(&NSString::from_str(&asked.text));
        self.size.setStringValue(&NSString::from_str(&asked.size));
        *self.rows.borrow_mut() = asked.rows.clone();
        self.show_rows(mtm, target);
    }

    /// Fill the value field with a file that the person chose.
    pub fn set_value_path(&self, path: &Path) {
        self.value
            .setStringValue(&NSString::from_str(&path.display().to_string()));
    }

    /// What a run would ask for now.
    pub fn asked(&self) -> Asked {
        Asked {
            text: self.text.stringValue().to_string(),
            size: self.size.stringValue().to_string().trim().to_owned(),
            rows: self.rows.borrow().clone(),
        }
    }

    /// Whether the fields or the rows moved since the last run.
    pub fn behind(&self) -> bool {
        self.last.borrow().as_ref() != Some(&self.asked())
    }

    /// Remember what a run asked for, whether or not it could run.
    pub fn ran(&self, asked: Asked) {
        *self.last.borrow_mut() = Some(asked);
    }

    pub fn set_status(&self, text: &str) {
        self.status.setStringValue(&NSString::from_str(text));
    }

    /// Show the picture at `path`, drawn at `scale` pixels per point, with
    /// `value` as its accessible value, which names what each row drew. The
    /// picture shown before goes.
    pub fn show_picture(&self, path: &Path, scale: f64, value: &str) {
        let image = NSImage::initWithContentsOfFile(
            NSImage::alloc(),
            &NSString::from_str(&path.display().to_string()),
        );
        if let Some(image) = &image {
            let pixels = image.size();
            let size = NSSize::new(pixels.width / scale, pixels.height / scale);
            image.setSize(size);
            self.picture
                .setFrame(NSRect::new(NSPoint::new(0.0, 0.0), size));
        }
        self.picture.setImage(image.as_deref());
        let value = NSString::from_str(value);
        // SAFETY: an NSString is a valid accessibility value.
        unsafe { self.picture.setAccessibilityValue(Some(&value)) };
        // The first row stands at the top: show it.
        if let Some(doc) = self.pictures.documentView() {
            let top = NSRect::new(
                NSPoint::new(0.0, doc.frame().size.height - 1.0),
                NSSize::new(1.0, 1.0),
            );
            doc.scrollRectToVisible(top);
        }
        let before = self.shown_file.replace(Some(path.to_path_buf()));
        if let Some(before) = before.filter(|b| b != path) {
            let _ = std::fs::remove_file(before);
        }
    }

    /// No rows: no picture.
    pub fn clear_picture(&self) {
        self.picture.setImage(None);
        let none = NSString::from_str("-");
        // SAFETY: an NSString is a valid accessibility value.
        unsafe { self.picture.setAccessibilityValue(Some(&none)) };
        if let Some(before) = self.shown_file.take() {
            let _ = std::fs::remove_file(before);
        }
    }

    /// Show the rows, one line each with its Remove button, and all of them
    /// as the list's accessible value.
    fn show_rows(&self, mtm: MainThreadMarker, target: &AnyObject) {
        let lines: Vec<String> = self
            .rows
            .borrow()
            .iter()
            .map(|r| ids::compare_text_row_line(r))
            .collect();
        let width = self.list.contentSize().width;
        let height = (lines.len() as f64 * ROW_HEIGHT).max(self.list.contentSize().height);
        let list = NSView::initWithFrame(
            NSView::alloc(mtm),
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, height)),
        );
        list.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
        list.setAccessibilityElement(true);
        // SAFETY: constant role string exported by AppKit.
        list.setAccessibilityRole(Some(unsafe { NSAccessibilityListRole }));
        list.setAccessibilityIdentifier(Some(&NSString::from_str(ids::COMPARE_TEXT_ROWS)));
        list.setAccessibilityLabel(Some(&NSString::from_str(tr!("Rows"))));
        let value = NSString::from_str(&lines.join("\n"));
        // SAFETY: an NSString is a valid accessibility value.
        unsafe { list.setAccessibilityValue(Some(&value)) };
        let remove_width = 90.0;
        for (i, line) in lines.iter().enumerate() {
            let y = height - (i as f64 + 1.0) * ROW_HEIGHT;
            let label = NSTextField::labelWithString(&NSString::from_str(line), mtm);
            label.setFrame(NSRect::new(
                NSPoint::new(8.0, y + 3.0),
                NSSize::new(width - remove_width - 24.0, crate::form::CAPTION_HEIGHT),
            ));
            label.setFont(Some(&NSFont::systemFontOfSize(13.0)));
            label.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
            // SAFETY: the selector is implemented by the target, which
            // outlives the window.
            let remove = unsafe {
                NSButton::buttonWithTitle_target_action(
                    &NSString::from_str(tr!("Remove")),
                    Some(target),
                    Some(sel!(compareTextRemove:)),
                    mtm,
                )
            };
            remove.setTag(i as isize);
            remove.setFrame(NSRect::new(
                NSPoint::new(width - remove_width - 8.0, y),
                NSSize::new(remove_width, ROW_HEIGHT),
            ));
            remove.setControlSize(objc2_app_kit::NSControlSize::Small);
            remove.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
            remove.setToolTip(Some(&NSString::from_str(tr!("Remove this row"))));
            remove.setAccessibilityIdentifier(Some(&NSString::from_str(
                &ids::compare_text_remove(i),
            )));
            remove.setAccessibilityLabel(Some(&NSString::from_str(&format!(
                "{} {line}",
                tr!("Remove")
            ))));
            list.addSubview(&label);
            list.addSubview(&remove);
        }
        // A Remove button that was just pressed sits in the list it
        // replaces: that list is kept until the next one replaces it, so
        // the button outlives its own action.
        let replaced = self.list.documentView();
        self.list.setDocumentView(Some(&list));
        *self.replaced_list.borrow_mut() = replaced;
    }
}
