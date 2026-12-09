//! The "Marks in Glyph" sheet (Glyph > Marks in Glyph…). It lists the glyph's
//! placed marks as items to choose, and shows where the chosen one sits (X, Y,
//! scale, turn). It also offers a new mark to place. Place makes the same op as
//! `glyph place-mark`, Move makes a moved placement, and Remove makes the same op as
//! `glyph remove-mark`. Each is one undo step. The sheet stays up so that a person
//! can place several marks.

use loveletter_font::shapes::Placement;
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

const WIDTH: f64 = 480.0;
const HEIGHT: f64 = 300.0;
const MARGIN: f64 = 20.0;
const ROW_HEIGHT: f64 = 22.0;
const ROW_GAP: f64 = 10.0;
const BUTTON_WIDTH: f64 = 86.0;
const BUTTON_HEIGHT: f64 = 32.0;

/// The sheet window and the controls the app reads back from it.
#[derive(Debug, Clone)]
pub struct PlacementsSheet {
    pub window: Retained<NSWindow>,
    list: Retained<NSPopUpButton>,
    mark: Retained<NSPopUpButton>,
    x: Retained<NSTextField>,
    y: Retained<NSTextField>,
    scale: Retained<NSTextField>,
    rotate: Retained<NSTextField>,
    move_button: Retained<NSButton>,
    remove: Retained<NSButton>,
    place: Retained<NSButton>,
    error: Retained<NSTextField>,
    /// The component index of each list item, in list order.
    indices: std::rc::Rc<std::cell::RefCell<Vec<usize>>>,
}

impl PlacementsSheet {
    /// Build the sheet. Controls send their actions to `target`, which must
    /// respond to `placementsChosen:`, `placementsPlace:`, `placementsMove:`,
    /// `placementsRemove:` and `placementsDone:`.
    pub fn new(mtm: MainThreadMarker, target: &AnyObject) -> Self {
        // The caption column is as wide as the captions in the current language.
        let columns = crate::form::Columns::fit(
            mtm,
            WIDTH,
            MARGIN,
            &[
                tr!("Mark:"),
                tr!("Placed:"),
                tr!("Rotate:"),
                tr!("Scale:"),
                tr!("X:"),
                tr!("Y:"),
            ],
            90.0,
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
        window.setTitle(&NSString::from_str(tr!("Marks in Glyph")));
        window.setAccessibilityIdentifier(Some(&NSString::from_str(ids::PLACEMENTS_SHEET)));

        let caption = |text: &str, y: f64| {
            crate::form::caption(mtm, text, MARGIN, y, label_width, NSTextAlignment::Right)
        };
        let field = |y: f64, id: &str, label: &str| {
            let f = NSTextField::textFieldWithString(ns_string!(""), mtm);
            f.setFrame(NSRect::new(
                NSPoint::new(field_x, y),
                NSSize::new(field_width, ROW_HEIGHT),
            ));
            f.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
            f.setAccessibilityLabel(Some(&NSString::from_str(label)));
            f
        };
        let popup = |y: f64, id: &str, label: &str, action: Option<Sel>| {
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
            if let Some(action) = action {
                // SAFETY: the action is implemented by `target`, which
                // outlives the sheet.
                unsafe {
                    p.setTarget(Some(target));
                    p.setAction(Some(action));
                }
            }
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
        let list_caption = caption(tr!("Placed:"), y);
        let list = popup(
            y,
            ids::PLACEMENTS_LIST,
            tr!("Placed:"),
            Some(sel!(placementsChosen:)),
        );
        let mut rows = Vec::new();
        for (text, id) in [
            (tr!("X:"), ids::PLACEMENTS_X),
            (tr!("Y:"), ids::PLACEMENTS_Y),
            (tr!("Scale:"), ids::PLACEMENTS_SCALE),
            (tr!("Rotate:"), ids::PLACEMENTS_ROTATE),
        ] {
            y -= ROW_HEIGHT + ROW_GAP;
            rows.push((caption(text, y), field(y, id, text)));
        }
        y -= ROW_HEIGHT + ROW_GAP;
        let mark_caption = caption(tr!("Mark:"), y);
        let mark = popup(y, ids::PLACEMENTS_MARK, tr!("Mark:"), None);

        let buttons_top = MARGIN - 6.0 + BUTTON_HEIGHT;
        let error = NSTextField::wrappingLabelWithString(ns_string!(""), mtm);
        error.setFrame(NSRect::new(
            NSPoint::new(field_x, buttons_top + 2.0),
            NSSize::new(field_width, y - ROW_GAP - buttons_top - 2.0),
        ));
        error.setTextColor(Some(&NSColor::systemRedColor()));
        error.setAccessibilityIdentifier(Some(&NSString::from_str(ids::PLACEMENTS_ERROR)));

        let step = BUTTON_WIDTH + 8.0;
        let done = button(
            tr!("Done"),
            sel!(placementsDone:),
            ids::PLACEMENTS_DONE,
            WIDTH - MARGIN - BUTTON_WIDTH,
        );
        done.setKeyEquivalent(ns_string!("\u{1b}"));
        let place = button(
            tr!("Place"),
            sel!(placementsPlace:),
            ids::PLACEMENTS_PLACE,
            WIDTH - MARGIN - BUTTON_WIDTH - step,
        );
        let move_button = button(
            tr!("Move"),
            sel!(placementsMove:),
            ids::PLACEMENTS_MOVE,
            WIDTH - MARGIN - BUTTON_WIDTH - 2.0 * step,
        );
        let remove = button(
            tr!("Remove"),
            sel!(placementsRemove:),
            ids::PLACEMENTS_REMOVE,
            WIDTH - MARGIN - BUTTON_WIDTH - 3.0 * step,
        );

        if let Some(content) = window.contentView() {
            content.addSubview(&list_caption);
            content.addSubview(&list);
            for (c, f) in &rows {
                content.addSubview(c);
                content.addSubview(f);
            }
            content.addSubview(&mark_caption);
            content.addSubview(&mark);
            content.addSubview(&error);
            for b in [&remove, &move_button, &place, &done] {
                content.addSubview(b);
            }
        }
        let mut fields = rows.into_iter().map(|(_, f)| f);
        let mut next = || fields.next().unwrap_or_else(|| NSTextField::new(mtm));
        let (x, y_field, scale, rotate) = (next(), next(), next(), next());
        window.setInitialFirstResponder(Some(&x));
        PlacementsSheet {
            window,
            list,
            mark,
            x,
            y: y_field,
            scale,
            rotate,
            move_button,
            remove,
            place,
            error,
            indices: Default::default(),
        }
    }

    /// Show the glyph's placed marks and the marks that can be placed. The
    /// item for component `select` is chosen when it is in the list, else the
    /// first item. Move and Remove need a placed mark; Place needs a mark to place.
    pub fn fill(&self, placed: &[Placement], marks: &[String], select: Option<usize>) {
        self.list.removeAllItems();
        let titles: Vec<Retained<NSString>> = if placed.is_empty() {
            vec![NSString::from_str(tr!("No marks placed"))]
        } else {
            placed
                .iter()
                .map(|p| {
                    NSString::from_str(&ids::placement_item(
                        &p.mark,
                        p.x,
                        p.y,
                        p.scale,
                        p.rotate_deg,
                    ))
                })
                .collect()
        };
        self.list
            .addItemsWithTitles(&NSArray::from_retained_slice(&titles));
        *self.indices.borrow_mut() = placed.iter().map(|p| p.index).collect();
        let chosen = select
            .and_then(|i| placed.iter().position(|p| p.index == i))
            .unwrap_or(0);
        self.list.selectItemAtIndex(chosen as isize);
        self.list.setEnabled(!placed.is_empty());
        self.move_button.setEnabled(!placed.is_empty());
        self.remove.setEnabled(!placed.is_empty());
        let previous = self.mark.titleOfSelectedItem().map(|t| t.to_string());
        self.mark.removeAllItems();
        let names: Vec<Retained<NSString>> = marks.iter().map(|m| NSString::from_str(m)).collect();
        self.mark
            .addItemsWithTitles(&NSArray::from_retained_slice(&names));
        if let Some(previous) = previous {
            self.mark
                .selectItemWithTitle(&NSString::from_str(&previous));
        }
        self.mark.setEnabled(!marks.is_empty());
        self.place.setEnabled(!marks.is_empty());
        if let Some(p) = placed.get(chosen) {
            self.show(p);
        }
        if marks.is_empty() {
            self.show_error(tr!("Define a mark first with Font \u{203a} Marks\u{2026}"));
        } else {
            self.show_error("");
        }
    }

    /// Put a placement's numbers in the fields.
    pub fn show(&self, p: &Placement) {
        for (field, v) in [
            (&self.x, p.x),
            (&self.y, p.y),
            (&self.scale, p.scale),
            (&self.rotate, p.rotate_deg),
        ] {
            field.setStringValue(&NSString::from_str(&ids::tidy_number(v)));
        }
    }

    /// The component index of the chosen placed mark.
    pub fn chosen_placement(&self) -> Option<usize> {
        let i = self.list.indexOfSelectedItem();
        (i >= 0)
            .then(|| self.indices.borrow().get(i as usize).copied())
            .flatten()
    }

    /// The mark chosen as a new mark to place.
    pub fn chosen_mark(&self) -> Option<String> {
        self.mark.titleOfSelectedItem().map(|t| t.to_string())
    }

    /// X, Y, scale and turn read from the fields, or the sentence that says what
    /// to fix. An empty scale means 1, and an empty turn means 0.
    pub fn read(&self) -> Result<((f64, f64), f64, f64), String> {
        let number = |field: &NSTextField, caption: &str, empty: Option<f64>| {
            let text = field.stringValue().to_string();
            let text = text.trim();
            if text.is_empty()
                && let Some(v) = empty
            {
                return Ok(v);
            }
            text.replace(',', ".").parse::<f64>().map_err(|_| {
                trf!(
                    "Write {} as a number.",
                    caption.trim_end_matches([':', '：'])
                )
            })
        };
        let x = number(&self.x, tr!("X:"), None)?;
        let y = number(&self.y, tr!("Y:"), None)?;
        let scale = number(&self.scale, tr!("Scale:"), Some(1.0))?;
        let rotate = number(&self.rotate, tr!("Rotate:"), Some(0.0))?;
        Ok(((x, y), scale, rotate))
    }

    /// Show why an action was refused, in the sheet.
    pub fn show_error(&self, text: &str) {
        self.error.setStringValue(&NSString::from_str(text));
    }
}
