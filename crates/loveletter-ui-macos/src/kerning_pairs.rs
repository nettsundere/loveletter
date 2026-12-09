//! The Kerning Pairs sheet (Font > Kerning Pairs…): every pair that `kern
//! list` lists, with whether it was set by hand. A search narrows the list
//! by glyph names or characters, and Vertical lists the column pairs, as
//! `kern list --vertical` does.

use std::cell::RefCell;

use loveletter_font::Font;
use loveletter_ui_ids::{self as ids, kerning_pairs};
use loveletter_ui_text::tr;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityListRole, NSAutoresizingMaskOptions, NSBackingStoreType,
    NSButton, NSColor, NSControlStateValueOn, NSFont, NSScrollView, NSSearchField, NSTextAlignment,
    NSTextField, NSView, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{MainThreadMarker, NSPoint, NSRect, NSSize, NSString, ns_string};

const WIDTH: f64 = 520.0;
const HEIGHT: f64 = 520.0;
const MARGIN: f64 = 20.0;
const ROW_HEIGHT: f64 = 20.0;
const FIELD_HEIGHT: f64 = 22.0;
const BUTTON_WIDTH: f64 = 90.0;
const MARK_BUTTON: f64 = 110.0;
const BUTTON_HEIGHT: f64 = 32.0;

/// What the list was drawn for: the search, the two switches, and the
/// font's kerning, so the tick draws it again only when one moved.
#[derive(Debug, Clone, PartialEq, Default)]
struct Drawn {
    search: String,
    by_hand: bool,
    vertical: bool,
}

#[derive(Debug, Clone)]
pub struct PairsSheet {
    pub window: Retained<NSWindow>,
    search: Retained<NSSearchField>,
    by_hand: Retained<NSButton>,
    vertical: Retained<NSButton>,
    summary: Retained<NSTextField>,
    scroll: Retained<NSScrollView>,
    error: Retained<NSTextField>,
    good: Retained<NSButton>,
    clear: Retained<NSButton>,
    drawn: std::rc::Rc<RefCell<Option<Drawn>>>,
    /// The pairs listed, top to bottom, and the chosen one by its sides.
    rows: std::rc::Rc<RefCell<Vec<kerning_pairs::Pair>>>,
    selected: std::rc::Rc<RefCell<Option<(String, String)>>>,
}

impl PairsSheet {
    /// Build the sheet. Controls send their actions to `target`, which must
    /// respond to `pairsFollow:`, `pairsRow:`, `pairsMarkGood:`,
    /// `pairsClearMark:` and `pairsClose:`.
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
        window.setTitle(&NSString::from_str(tr!("Kerning Pairs")));
        window.setAccessibilityIdentifier(Some(&NSString::from_str(ids::PAIRS_SHEET)));
        let content = window.contentView();
        let add = |view: &NSView| {
            if let Some(content) = &content {
                content.addSubview(view);
            }
        };

        let mut y = HEIGHT - MARGIN - FIELD_HEIGHT;
        let search = NSSearchField::initWithFrame(
            NSSearchField::alloc(mtm),
            NSRect::new(
                NSPoint::new(MARGIN, y),
                NSSize::new(WIDTH - 2.0 * MARGIN, FIELD_HEIGHT),
            ),
        );
        search.setPlaceholderString(Some(&NSString::from_str(tr!("Search pairs"))));
        search.setToolTip(Some(&NSString::from_str(tr!(
            "A glyph's name or character, or two of them for one pair (AV or A V)"
        ))));
        search.setAccessibilityIdentifier(Some(&NSString::from_str(ids::PAIRS_SEARCH)));
        search.setAccessibilityLabel(Some(&NSString::from_str(tr!("Search pairs"))));
        // SAFETY: the action is implemented by `target`, which outlives the
        // sheet.
        unsafe {
            search.setTarget(Some(target));
            search.setAction(Some(sel!(pairsFollow:)));
        }
        add(&search);

        y -= FIELD_HEIGHT + 10.0;
        let check = |title: &str, id: &str, x: f64| {
            // SAFETY: the action is implemented by `target`, which outlives
            // the sheet.
            let b = unsafe {
                NSButton::checkboxWithTitle_target_action(
                    &NSString::from_str(title),
                    Some(target),
                    Some(sel!(pairsFollow:)),
                    mtm,
                )
            };
            b.setFrame(NSRect::new(
                NSPoint::new(x, y),
                NSSize::new(200.0, FIELD_HEIGHT),
            ));
            b.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
            add(&b);
            b
        };
        let by_hand = check(tr!("Only Set by Hand"), ids::PAIRS_BY_HAND, MARGIN);
        let vertical = check(tr!("Vertical"), ids::PAIRS_VERTICAL, MARGIN + 210.0);

        y -= FIELD_HEIGHT + 6.0;
        let summary = NSTextField::wrappingLabelWithString(ns_string!(""), mtm);
        summary.setFrame(NSRect::new(
            NSPoint::new(MARGIN, y - FIELD_HEIGHT),
            NSSize::new(WIDTH - 2.0 * MARGIN, 2.0 * FIELD_HEIGHT),
        ));
        summary.setTextColor(Some(&NSColor::secondaryLabelColor()));
        summary.setAccessibilityIdentifier(Some(&NSString::from_str(ids::PAIRS_SUMMARY)));
        add(&summary);

        let buttons_y = MARGIN - 6.0;
        let error_y = buttons_y + BUTTON_HEIGHT + 4.0;
        let list_bottom = error_y + FIELD_HEIGHT + 6.0;
        let list_top = y - FIELD_HEIGHT - 6.0;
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
        add(&scroll);

        // SAFETY: the selector is implemented by `target`, which outlives
        // the sheet.
        let close = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Close")),
                Some(target),
                Some(sel!(pairsClose:)),
                mtm,
            )
        };
        close.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - BUTTON_WIDTH, buttons_y),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        close.setKeyEquivalent(ns_string!("\u{1b}"));
        close.setAccessibilityIdentifier(Some(&NSString::from_str(ids::PAIRS_CLOSE)));
        add(&close);
        let mark = |title: &str, action, id: &str, x: f64, tip: &str| {
            // SAFETY: the selector is implemented by `target`, which
            // outlives the sheet.
            let b = unsafe {
                NSButton::buttonWithTitle_target_action(
                    &NSString::from_str(title),
                    Some(target),
                    Some(action),
                    mtm,
                )
            };
            b.setFrame(NSRect::new(
                NSPoint::new(x, buttons_y),
                NSSize::new(MARK_BUTTON, BUTTON_HEIGHT),
            ));
            b.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
            b.setToolTip(Some(&NSString::from_str(tip)));
            b.setEnabled(false);
            add(&b);
            b
        };
        let good = mark(
            tr!("Mark Good"),
            sel!(pairsMarkGood:),
            ids::PAIRS_MARK_GOOD,
            MARGIN,
            tr!(
                "The voice learns from the pair: an agent's pair, or one the measure kerned, kept at its value"
            ),
        );
        let clear = mark(
            tr!("Clear Mark"),
            sel!(pairsClearMark:),
            ids::PAIRS_CLEAR_MARK,
            MARGIN + MARK_BUTTON + 8.0,
            tr!("Take back the good mark on an agent's pair"),
        );
        let error = NSTextField::wrappingLabelWithString(ns_string!(""), mtm);
        error.setFrame(NSRect::new(
            NSPoint::new(MARGIN, error_y),
            NSSize::new(WIDTH - 2.0 * MARGIN, FIELD_HEIGHT),
        ));
        error.setTextColor(Some(&NSColor::systemRedColor()));
        error.setAccessibilityIdentifier(Some(&NSString::from_str(ids::PAIRS_ERROR)));
        add(&error);
        window.setInitialFirstResponder(Some(&search));

        PairsSheet {
            window,
            search,
            by_hand,
            vertical,
            summary,
            scroll,
            error,
            good,
            clear,
            drawn: std::rc::Rc::default(),
            rows: std::rc::Rc::default(),
            selected: std::rc::Rc::default(),
        }
    }

    fn asked(&self) -> Drawn {
        Drawn {
            search: self.search.stringValue().to_string(),
            by_hand: self.by_hand.state() == NSControlStateValueOn,
            vertical: self.vertical.state() == NSControlStateValueOn,
        }
    }

    /// Draw the list again when the search or a switch moved since it was
    /// drawn: the tick calls this, so a search typed or set from outside the
    /// field editor (accessibility, scripts) both narrow the list.
    pub fn follow(&self, mtm: MainThreadMarker, target: &AnyObject, font: &Font) {
        if self.drawn.borrow().as_ref() != Some(&self.asked()) {
            self.draw(mtm, target, font);
        }
    }

    /// Choose the pair at `index`, and draw the list again to show it.
    pub fn choose(&self, mtm: MainThreadMarker, target: &AnyObject, font: &Font, index: usize) {
        let Some(pair) = self.rows.borrow().get(index).cloned() else {
            return;
        };
        *self.selected.borrow_mut() = Some((pair.first, pair.second));
        self.show_error("");
        self.draw(mtm, target, font);
    }

    /// The chosen pair, while it is listed.
    pub fn chosen(&self) -> Option<kerning_pairs::Pair> {
        let (first, second) = self.selected.borrow().clone()?;
        self.rows
            .borrow()
            .iter()
            .find(|p| p.first == first && p.second == second)
            .cloned()
    }

    /// Show why a mark was refused, or clear it with "".
    pub fn show_error(&self, text: &str) {
        self.error.setStringValue(&NSString::from_str(text));
    }

    /// Mark Good and Clear Mark act on a chosen pair that they would change.
    fn enable_buttons(&self) {
        let chosen = self.chosen();
        self.good
            .setEnabled(chosen.as_ref().is_some_and(|p| p.can_mark_good()));
        self.clear
            .setEnabled(chosen.as_ref().is_some_and(|p| p.can_clear_mark()));
    }

    /// Draw the list for the search and the switches as they stand, from
    /// `font` as it stands: after a change to the font, whoever made it.
    pub fn draw(&self, mtm: MainThreadMarker, target: &AnyObject, font: &Font) {
        let asked = self.asked();
        let pairs = kerning_pairs::pairs(font, asked.vertical);
        let by_character = kerning_pairs::glyphs_by_character(font);
        let found = kerning_pairs::matching(&pairs, &by_character, &asked.search, asked.by_hand);
        let listed: Vec<kerning_pairs::Pair> = found
            .iter()
            .take(kerning_pairs::LISTED)
            .map(|p| (*p).clone())
            .collect();
        let lines: Vec<String> = listed.iter().map(kerning_pairs::line).collect();
        let by_hand = pairs.iter().filter(|p| p.by_hand).count();
        let searched = !asked.search.trim().is_empty() || asked.by_hand;
        self.summary
            .setStringValue(&NSString::from_str(&kerning_pairs::summary(
                pairs.len(),
                by_hand,
                found.len(),
                searched,
            )));

        let width = self.scroll.contentSize().width;
        let height = (lines.len().max(1) as f64 * ROW_HEIGHT).max(self.scroll.contentSize().height);
        let list = NSView::initWithFrame(
            NSView::alloc(mtm),
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, height)),
        );
        list.setAccessibilityElement(true);
        // SAFETY: constant role string exported by AppKit.
        list.setAccessibilityRole(Some(unsafe { NSAccessibilityListRole }));
        list.setAccessibilityIdentifier(Some(&NSString::from_str(ids::PAIRS_TABLE)));
        list.setAccessibilityLabel(Some(&NSString::from_str(tr!("Kerning Pairs"))));
        let value = NSString::from_str(&kerning_pairs::value(&lines, pairs.len()));
        // SAFETY: an NSString is a valid accessibility value.
        unsafe { list.setAccessibilityValue(Some(&value)) };
        if lines.is_empty() {
            let label = NSTextField::labelWithString(&value, mtm);
            label.setFrame(NSRect::new(
                NSPoint::new(4.0, height - ROW_HEIGHT),
                NSSize::new(width - 8.0, ROW_HEIGHT),
            ));
            label.setTextColor(Some(&NSColor::secondaryLabelColor()));
            list.addSubview(&label);
        }
        let selected = self.selected.borrow().clone();
        for (i, (pair, line)) in listed.iter().zip(&lines).enumerate() {
            // SAFETY: the selector is implemented by `target`, which
            // outlives the sheet.
            let button = unsafe {
                NSButton::buttonWithTitle_target_action(
                    &NSString::from_str(line),
                    Some(target),
                    Some(sel!(pairsRow:)),
                    mtm,
                )
            };
            button.setBordered(false);
            button.setAlignment(NSTextAlignment::Left);
            let chosen = selected
                .as_ref()
                .is_some_and(|(first, second)| *first == pair.first && *second == pair.second);
            let font = if chosen {
                NSFont::boldSystemFontOfSize(12.0)
            } else {
                NSFont::systemFontOfSize(12.0)
            };
            button.setFont(Some(&font));
            button.setTag(i as isize);
            button.setFrame(NSRect::new(
                NSPoint::new(4.0, height - (i as f64 + 1.0) * ROW_HEIGHT),
                NSSize::new(width - 8.0, ROW_HEIGHT),
            ));
            button.setAccessibilityIdentifier(Some(&NSString::from_str(&ids::pair_row(i))));
            button.setAccessibilitySelected(chosen);
            list.addSubview(&button);
        }
        *self.rows.borrow_mut() = listed;
        self.scroll.setDocumentView(Some(&list));
        *self.drawn.borrow_mut() = Some(asked);
        self.enable_buttons();
    }
}
