//! The "Parts in Glyph" sheet (Glyph > Parts in Glyph…) shows these things:
//! - the other glyphs that the glyph is built from (marks aside), and how each
//!   is drawn (its skeleton with this glyph's pen, or its outline as it is);
//! - a glyph to add as a part at the given X and Y, scale and turn, or to link
//!   to whole;
//! - the chosen part to take out or detach.
//!
//! Add Part, Link, Remove and Detach make the same ops that `glyph add-part`,
//! `glyph link`, `glyph remove-part` and `glyph detach --part` make, one undo
//! step each. The sheet stays open so that a person can build a glyph from
//! several parts.

use loveletter_font::Font;
use loveletter_font::parts::{PartDrawn, is_mark, part_drawn};
use loveletter_ui_ids as ids;
use loveletter_ui_text::{tr, trf};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSBackingStoreType, NSButton, NSColor, NSPopUpButton, NSTextAlignment,
    NSTextField, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{MainThreadMarker, NSArray, NSPoint, NSRect, NSSize, NSString, ns_string};

const WIDTH: f64 = 560.0;
const HEIGHT: f64 = 314.0;
const MARGIN: f64 = 20.0;
const ROW_HEIGHT: f64 = 22.0;
const ROW_GAP: f64 = 10.0;
const BUTTON_WIDTH: f64 = 96.0;
const BUTTON_HEIGHT: f64 = 32.0;

/// One part as the list shows it: the glyph placed, where its origin is,
/// and how it is drawn.
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    pub base: String,
    pub x: f64,
    pub y: f64,
    pub drawn: PartDrawn,
}

/// The parts of `glyph`, marks aside, in component order.
pub fn parts(font: &Font, glyph: &str) -> Vec<Part> {
    font.glyph(glyph)
        .map(|g| {
            g.components
                .iter()
                .filter(|c| !is_mark(font, &c.base))
                .map(|c| Part {
                    base: c.base.clone(),
                    x: c.transform[4],
                    y: c.transform[5],
                    drawn: part_drawn(font, g, c).0,
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The sheet window and the controls the app reads back from it.
#[derive(Debug, Clone)]
pub struct PartsSheet {
    pub window: Retained<NSWindow>,
    list: Retained<NSPopUpButton>,
    source: Retained<NSTextField>,
    x: Retained<NSTextField>,
    y: Retained<NSTextField>,
    scale: Retained<NSTextField>,
    rotate: Retained<NSTextField>,
    remove: Retained<NSButton>,
    detach: Retained<NSButton>,
    error: Retained<NSTextField>,
    /// The parts that the list shows, in its order.
    parts: std::rc::Rc<std::cell::RefCell<Vec<Part>>>,
}

impl PartsSheet {
    /// Build the sheet. Controls send their actions to `target`, which must
    /// respond to `partsAdd:`, `partsLink:`, `partsRemove:`, `partsDetach:`
    /// and `partsDone:`.
    pub fn new(mtm: MainThreadMarker, target: &AnyObject) -> Self {
        // The caption column follows the captions in the current language.
        let columns = crate::form::Columns::fit(
            mtm,
            WIDTH,
            MARGIN,
            &[
                tr!("Glyph:"),
                tr!("Parts:"),
                tr!("Rotate:"),
                tr!("Scale:"),
                tr!("X:"),
                tr!("Y:"),
            ],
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
        window.setTitle(&NSString::from_str(tr!("Parts in Glyph")));
        window.setAccessibilityIdentifier(Some(&NSString::from_str(ids::PARTS_SHEET)));

        let caption = |text: &str, y: f64| {
            crate::form::caption(mtm, text, MARGIN, y, label_width, NSTextAlignment::Right)
        };
        let field = |y: f64, id: &str, label: &str| {
            let f = NSTextField::textFieldWithString(ns_string!(""), mtm);
            f.setFrame(NSRect::new(
                NSPoint::new(field_x, y),
                NSSize::new(field_width, ROW_HEIGHT),
            ));
            f.setPlaceholderString(Some(ns_string!("0")));
            f.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
            f.setAccessibilityLabel(Some(&NSString::from_str(label)));
            f
        };
        let popup = |y: f64, id: &str, label: &str| {
            let p = NSPopUpButton::initWithFrame_pullsDown(
                NSPopUpButton::alloc(mtm),
                NSRect::new(
                    NSPoint::new(field_x - 4.0, y - 1.0),
                    NSSize::new(field_width + 4.0, 24.0),
                ),
                false,
            );
            p.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
            p.setAccessibilityLabel(Some(&NSString::from_str(label)));
            p
        };
        let button = |title: &str, action: Sel, id: &str, x: f64| {
            // SAFETY: the selector is implemented by `target`, which outlives the sheet.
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

        let mut y = HEIGHT - MARGIN - ROW_HEIGHT;
        let list_caption = caption(tr!("Parts:"), y);
        let list = popup(y, ids::PARTS_LIST, tr!("Parts:"));
        y -= ROW_HEIGHT + ROW_GAP;
        let source_caption = caption(tr!("Glyph:"), y);
        let source = field(y, ids::PARTS_GLYPH, tr!("Glyph:"));
        source.setPlaceholderString(None);
        y -= ROW_HEIGHT + ROW_GAP;
        let x_caption = caption(tr!("X:"), y);
        let x = field(y, ids::PARTS_X, tr!("X:"));
        y -= ROW_HEIGHT + ROW_GAP;
        let y_caption = caption(tr!("Y:"), y);
        let y_field = field(y, ids::PARTS_Y, tr!("Y:"));
        y -= ROW_HEIGHT + ROW_GAP;
        let scale_caption = caption(tr!("Scale:"), y);
        let scale = field(y, ids::PARTS_SCALE, tr!("Scale:"));
        scale.setPlaceholderString(Some(ns_string!("1")));
        scale.setToolTip(Some(&NSString::from_str(tr!(
            "Scaled or turned, a part is drawn from its skeleton with this glyph's pen, at the font's weight"
        ))));
        y -= ROW_HEIGHT + ROW_GAP;
        let rotate_caption = caption(tr!("Rotate:"), y);
        let rotate = field(y, ids::PARTS_ROTATE, tr!("Rotate:"));

        let buttons_top = MARGIN - 6.0 + BUTTON_HEIGHT;
        let error = NSTextField::wrappingLabelWithString(ns_string!(""), mtm);
        error.setFrame(NSRect::new(
            NSPoint::new(field_x, buttons_top + 2.0),
            NSSize::new(field_width, y - ROW_GAP - buttons_top - 2.0),
        ));
        error.setTextColor(Some(&NSColor::systemRedColor()));
        error.setAccessibilityIdentifier(Some(&NSString::from_str(ids::PARTS_ERROR)));

        let step = BUTTON_WIDTH + 6.0;
        let right = WIDTH - MARGIN - BUTTON_WIDTH;
        let done = button(tr!("Done"), sel!(partsDone:), ids::PARTS_DONE, right);
        done.setKeyEquivalent(ns_string!("\u{1b}"));
        let add = button(
            tr!("Add Part"),
            sel!(partsAdd:),
            ids::PARTS_ADD,
            right - step,
        );
        let link = button(
            tr!("Link"),
            sel!(partsLink:),
            ids::PARTS_LINK,
            right - 2.0 * step,
        );
        link.setToolTip(Some(&NSString::from_str(tr!(
            "Draw this glyph as the chosen glyph, placed whole; it follows every change to it"
        ))));
        let detach = button(
            tr!("Detach"),
            sel!(partsDetach:),
            ids::PARTS_DETACH,
            right - 3.0 * step,
        );
        detach.setToolTip(Some(&NSString::from_str(tr!(
            "Copy the chosen part in as this glyph's own strokes, to draw it its own way"
        ))));
        let remove = button(
            tr!("Remove"),
            sel!(partsRemove:),
            ids::PARTS_REMOVE,
            right - 4.0 * step,
        );

        if let Some(content) = window.contentView() {
            for c in [
                &list_caption,
                &source_caption,
                &x_caption,
                &y_caption,
                &scale_caption,
                &rotate_caption,
            ] {
                content.addSubview(c);
            }
            content.addSubview(&list);
            content.addSubview(&source);
            content.addSubview(&x);
            content.addSubview(&y_field);
            content.addSubview(&scale);
            content.addSubview(&rotate);
            content.addSubview(&error);
            for b in [&remove, &detach, &link, &add, &done] {
                content.addSubview(b);
            }
        }
        window.setInitialFirstResponder(Some(&source));
        PartsSheet {
            window,
            list,
            source,
            x,
            y: y_field,
            scale,
            rotate,
            remove,
            detach,
            error,
            parts: Default::default(),
        }
    }

    /// Show the glyph's parts. Remove and Detach need a chosen part.
    pub fn fill(&self, parts: &[Part]) {
        self.list.removeAllItems();
        let titles: Vec<Retained<NSString>> = if parts.is_empty() {
            vec![NSString::from_str(tr!("No parts"))]
        } else {
            parts
                .iter()
                .map(|p| NSString::from_str(&ids::part_item(&p.base, p.x, p.y, p.drawn)))
                .collect()
        };
        self.list
            .addItemsWithTitles(&NSArray::from_retained_slice(&titles));
        self.list.selectItemAtIndex(0);
        self.list.setEnabled(!parts.is_empty());
        self.remove.setEnabled(!parts.is_empty());
        self.detach.setEnabled(!parts.is_empty());
        *self.parts.borrow_mut() = parts.to_vec();
    }

    /// The part chosen in the list.
    pub fn chosen_part(&self) -> Option<Part> {
        let i = self.list.indexOfSelectedItem();
        (i >= 0)
            .then(|| self.parts.borrow().get(i as usize).cloned())
            .flatten()
    }

    /// The glyph named to add as a part or to link to.
    pub fn chosen_source(&self) -> Option<String> {
        let name = self.source.stringValue().to_string().trim().to_owned();
        (!name.is_empty()).then_some(name)
    }

    /// Offer a glyph to add or link to: the letter that a look-alike is drawn like.
    pub fn suggest_source(&self, name: &str) {
        self.source.setStringValue(&NSString::from_str(name));
    }

    /// Read where the part goes, its scale and its turn from the fields, or
    /// return the sentence that says what to fix. An empty field reads as 0,
    /// and an empty scale as 1.
    pub fn read(&self) -> Result<((f64, f64), f64, f64), String> {
        let number = |field: &NSTextField, caption: &str| {
            let text = field.stringValue().to_string();
            let text = text.trim();
            if text.is_empty() {
                return Ok(None);
            }
            text.replace(',', ".")
                .parse::<f64>()
                .map(Some)
                .map_err(|_| {
                    trf!(
                        "Write {} as a number.",
                        caption.trim_end_matches([':', '：'])
                    )
                })
        };
        let x = number(&self.x, tr!("X:"))?.unwrap_or(0.0);
        let y = number(&self.y, tr!("Y:"))?.unwrap_or(0.0);
        let (scale, rotate) = ids::part_scale_and_turn(
            number(&self.scale, tr!("Scale:")),
            number(&self.rotate, tr!("Rotate:")),
        )?;
        Ok(((x, y), scale, rotate))
    }

    /// Show why an action was refused, in the sheet.
    pub fn show_error(&self, text: &str) {
        self.error.setStringValue(&NSString::from_str(text));
    }
}
