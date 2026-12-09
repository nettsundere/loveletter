//! The Join Check… sheet: every pair of joined letters, scored as
//! `loveletter font join check` scores it, worst first. A coloured mark sits
//! by each row: red for a pair that stays bad, orange for one worth a look,
//! green for a seamless one. Pressing a row opens the letter at fault in the
//! editor, and the list follows the font as it changes. Under the list, the
//! sheet shows how the words read. The platform's text recogniser reads the
//! test words off the main thread. So the scores show at once, and the
//! legibility line and the misread words fill in when the reading is done.
//!
//! Each row carries a thumb up and a thumb down. The person marks the pair
//! good or bad by eye (`font join mark`), and Learn from My Marks fits the
//! scores to the marks (`font join learn`). The line above the legibility
//! line reports how many pairs are marked. After learning, it also reports
//! how far the scores agree with the marks, what the eye weighs most, and
//! which other pairs are probably bad too.

use loveletter_ui_text::tr;

use loveletter_compile::legibility::LegibilityReading;
use loveletter_font::Font;
use loveletter_font::cursive::JoinCheck;
use loveletter_ui_ids as ids;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityListRole, NSAutoresizingMaskOptions, NSBackingStoreType,
    NSButton, NSButtonType, NSColor, NSControlSize, NSControlStateValueOff, NSControlStateValueOn,
    NSFont, NSImage, NSProgressIndicator, NSProgressIndicatorStyle, NSScrollView, NSTextAlignment,
    NSTextField, NSView, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{MainThreadMarker, NSPoint, NSRect, NSSize, NSString, ns_string};

const WIDTH: f64 = 760.0;
const HEIGHT: f64 = 580.0;
const MARGIN: f64 = 20.0;
const ROW_HEIGHT: f64 = 22.0;
const MARK_WIDTH: f64 = 18.0;
const BUTTON_WIDTH: f64 = 90.0;
const BUTTON_HEIGHT: f64 = 32.0;
/// Room for the misread words: four lines.
const MISREAD_HEIGHT: f64 = 64.0;
/// The side of the spinner shown while the recogniser reads.
const SPINNER: f64 = 16.0;
/// Room for what was learned from the marks: three lines.
const LEARNED_HEIGHT: f64 = 48.0;
const THUMB_WIDTH: f64 = 26.0;
const LEARN_WIDTH: f64 = 190.0;
const CLEAR_WIDTH: f64 = 120.0;
/// How many of the worst pairs the sheet lists; every marked pair is
/// listed besides, in its place.
pub const ROWS: usize = 300;

#[derive(Debug, Clone)]
pub struct JoinCheckSheet {
    pub window: Retained<NSWindow>,
    scroll: Retained<NSScrollView>,
    summary: Retained<NSTextField>,
    legibility: Retained<NSTextField>,
    /// In the sheet only while the recogniser reads, so that a reading of
    /// any length shows as work under way and a driver can wait on it.
    spinner: Retained<NSProgressIndicator>,
    /// Whether the spinner is in the sheet now.
    spinning: std::rc::Rc<std::cell::Cell<bool>>,
    misread: Retained<NSTextField>,
    learned: Retained<NSTextField>,
    /// Clear Marks, grey while no pair is marked.
    clear: Retained<NSButton>,
    /// The recogniser's reading, under way or waiting for the next font.
    reading: std::rc::Rc<std::cell::RefCell<LegibilityReading>>,
    /// The letter that each row opens, by row index.
    letters: std::rc::Rc<std::cell::RefCell<Vec<String>>>,
    /// The pair that each row's thumbs mark, by row index.
    pairs: std::rc::Rc<std::cell::RefCell<Vec<(String, String)>>>,
}

/// A thumb: an SF Symbol, filled while the pair is marked that way.
fn thumb(
    mtm: MainThreadMarker,
    target: &AnyObject,
    up: bool,
    on: bool,
    index: usize,
) -> Retained<NSButton> {
    let symbol = match (up, on) {
        (true, false) => "hand.thumbsup",
        (true, true) => "hand.thumbsup.fill",
        (false, false) => "hand.thumbsdown",
        (false, true) => "hand.thumbsdown.fill",
    };
    let label = if up {
        tr!("Looks good")
    } else {
        tr!("Looks bad")
    };
    let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(
        &NSString::from_str(symbol),
        Some(&NSString::from_str(label)),
    );
    // SAFETY: the selectors are implemented by the target, which outlives
    // the sheet.
    let button = unsafe {
        NSButton::buttonWithTitle_target_action(
            &NSString::from_str(if image.is_some() { "" } else { label }),
            Some(target),
            Some(if up {
                sel!(markJoinGood:)
            } else {
                sel!(markJoinBad:)
            }),
            mtm,
        )
    };
    if let Some(image) = image {
        button.setImage(Some(&image));
    }
    button.setButtonType(NSButtonType::PushOnPushOff);
    button.setState(if on {
        NSControlStateValueOn
    } else {
        NSControlStateValueOff
    });
    button.setBordered(false);
    button.setTag(index as isize);
    button.setToolTip(Some(&NSString::from_str(if up {
        tr!("Looks good: mark this join good, press again to take the mark away")
    } else {
        tr!("Looks bad: mark this join bad, press again to take the mark away")
    })));
    button.setAccessibilityLabel(Some(&NSString::from_str(label)));
    button.setAccessibilityIdentifier(Some(&NSString::from_str(&if up {
        ids::join_check_good(index)
    } else {
        ids::join_check_bad(index)
    })));
    button
}

/// The link button of a pair's row: Connect, as `font join connect` does.
fn connect_button(mtm: MainThreadMarker, target: &AnyObject, index: usize) -> Retained<NSButton> {
    let label = tr!("Connect");
    let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(
        &NSString::from_str("link"),
        Some(&NSString::from_str(label)),
    );
    // SAFETY: the selector is implemented by the target, which outlives the
    // sheet.
    let button = unsafe {
        NSButton::buttonWithTitle_target_action(
            &NSString::from_str(if image.is_some() { "" } else { label }),
            Some(target),
            Some(sel!(connectJoin:)),
            mtm,
        )
    };
    if let Some(image) = image {
        button.setImage(Some(&image));
    }
    button.setBordered(false);
    button.setTag(index as isize);
    button.setToolTip(Some(&NSString::from_str(tr!(
        "Connect: lengthen the exit stroke until this pair's ink meets"
    ))));
    button.setAccessibilityLabel(Some(&NSString::from_str(label)));
    button.setAccessibilityIdentifier(Some(&NSString::from_str(&ids::join_check_connect(index))));
    button
}

/// The colour that a score is marked with.
fn colour(score: f64) -> Retained<NSColor> {
    if score > loveletter_font::cursive::ALTERNATE_ABOVE {
        NSColor::systemRedColor()
    } else if score > loveletter_font::cursive::ALTERNATE_ABOVE / 2.0 {
        NSColor::systemOrangeColor()
    } else {
        NSColor::systemGreenColor()
    }
}

impl JoinCheckSheet {
    /// Build the sheet, empty until [`JoinCheckSheet::set_check`]. Buttons
    /// send their actions to `target`, which must respond to
    /// `openJoinCheckRow:`, `markJoinGood:`, `markJoinBad:`, `connectJoin:`,
    /// `learnJoinMarks:` and `joinCheckClose:`.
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
        window.setTitle(&NSString::from_str(tr!("Join Check")));
        window.setAccessibilityIdentifier(Some(&NSString::from_str(ids::JOIN_CHECK_SHEET)));

        let misread_bottom = MARGIN + BUTTON_HEIGHT + 12.0;
        let legibility_bottom = misread_bottom + MISREAD_HEIGHT + 4.0;
        let learned_bottom = legibility_bottom + ROW_HEIGHT + 4.0;
        let list_bottom = learned_bottom + LEARNED_HEIGHT + 8.0;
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

        // SAFETY: the selector is implemented by the target, which outlives the sheet.
        let close = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Close")),
                Some(target),
                Some(sel!(joinCheckClose:)),
                mtm,
            )
        };
        close.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - BUTTON_WIDTH, MARGIN - 6.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        close.setKeyEquivalent(ns_string!("\u{1b}"));
        close.setAccessibilityIdentifier(Some(&NSString::from_str(ids::JOIN_CHECK_CLOSE)));

        // SAFETY: the selector is implemented by the target, which outlives the sheet.
        let learn = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Learn from My Marks")),
                Some(target),
                Some(sel!(learnJoinMarks:)),
                mtm,
            )
        };
        learn.setFrame(NSRect::new(
            NSPoint::new(
                WIDTH - 2.0 * MARGIN - BUTTON_WIDTH - LEARN_WIDTH,
                MARGIN - 6.0,
            ),
            NSSize::new(LEARN_WIDTH, BUTTON_HEIGHT),
        ));
        learn.setToolTip(Some(&NSString::from_str(tr!(
            "Fit the join scores to the pairs you marked: every pair marked bad then scores worse than every pair marked good"
        ))));
        learn.setAccessibilityIdentifier(Some(&NSString::from_str(ids::JOIN_CHECK_LEARN)));
        // SAFETY: the selector is implemented by `target`, which outlives the sheet.
        let clear = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Clear Marks")),
                Some(target),
                Some(sel!(clearJoinMarks:)),
                mtm,
            )
        };
        clear.setFrame(NSRect::new(
            NSPoint::new(
                WIDTH - 3.0 * MARGIN - BUTTON_WIDTH - LEARN_WIDTH - CLEAR_WIDTH,
                MARGIN - 6.0,
            ),
            NSSize::new(CLEAR_WIDTH, BUTTON_HEIGHT),
        ));
        clear.setToolTip(Some(&NSString::from_str(tr!(
            "Take every mark away, in one undo step"
        ))));
        clear.setEnabled(false);
        clear.setAccessibilityIdentifier(Some(&NSString::from_str(ids::JOIN_CHECK_CLEAR_MARKS)));

        let summary = NSTextField::labelWithString(&NSString::from_str(""), mtm);
        summary.setFrame(NSRect::new(
            NSPoint::new(MARGIN, MARGIN),
            NSSize::new(
                WIDTH - 5.0 * MARGIN - BUTTON_WIDTH - LEARN_WIDTH - CLEAR_WIDTH,
                ROW_HEIGHT,
            ),
        ));
        summary.setTextColor(Some(&NSColor::secondaryLabelColor()));
        summary.setAccessibilityIdentifier(Some(&NSString::from_str(ids::JOIN_CHECK_SUMMARY)));

        let legibility = NSTextField::labelWithString(
            &NSString::from_str(&ids::join_check_legibility_reading()),
            mtm,
        );
        legibility.setFrame(NSRect::new(
            NSPoint::new(MARGIN, legibility_bottom),
            NSSize::new(WIDTH - 2.0 * MARGIN, ROW_HEIGHT),
        ));
        legibility.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
        legibility
            .setAccessibilityIdentifier(Some(&NSString::from_str(ids::JOIN_CHECK_LEGIBILITY)));

        let spinner = NSProgressIndicator::initWithFrame(
            NSProgressIndicator::alloc(mtm),
            NSRect::new(
                NSPoint::new(WIDTH - MARGIN - SPINNER, legibility_bottom + 3.0),
                NSSize::new(SPINNER, SPINNER),
            ),
        );
        spinner.setStyle(NSProgressIndicatorStyle::Spinning);
        spinner.setIndeterminate(true);
        spinner.setControlSize(NSControlSize::Small);
        spinner.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
        spinner.setAccessibilityLabel(Some(&NSString::from_str(
            &ids::join_check_legibility_reading(),
        )));
        spinner.setAccessibilityIdentifier(Some(&NSString::from_str(ids::JOIN_CHECK_READING)));

        let misread = NSTextField::wrappingLabelWithString(&NSString::from_str(""), mtm);
        misread.setFrame(NSRect::new(
            NSPoint::new(MARGIN, misread_bottom),
            NSSize::new(WIDTH - 2.0 * MARGIN, MISREAD_HEIGHT),
        ));
        misread.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
        misread.setFont(Some(&NSFont::systemFontOfSize(11.0)));
        misread.setTextColor(Some(&NSColor::secondaryLabelColor()));
        misread.setToolTip(Some(&NSString::from_str(tr!(
            "Test words the platform's text recogniser misread"
        ))));
        misread.setAccessibilityIdentifier(Some(&NSString::from_str(ids::JOIN_CHECK_MISREAD)));

        let learned = NSTextField::wrappingLabelWithString(&NSString::from_str(""), mtm);
        learned.setFrame(NSRect::new(
            NSPoint::new(MARGIN, learned_bottom),
            NSSize::new(WIDTH - 2.0 * MARGIN, LEARNED_HEIGHT),
        ));
        learned.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
        learned.setFont(Some(&NSFont::systemFontOfSize(11.0)));
        learned.setSelectable(true);
        learned.setAccessibilityIdentifier(Some(&NSString::from_str(ids::JOIN_CHECK_LEARNED)));

        if let Some(content) = window.contentView() {
            content.addSubview(&scroll);
            content.addSubview(&learned);
            content.addSubview(&learn);
            content.addSubview(&clear);
            content.addSubview(&legibility);
            content.addSubview(&misread);
            content.addSubview(&summary);
            content.addSubview(&close);
        }
        JoinCheckSheet {
            window,
            scroll,
            summary,
            legibility,
            spinner,
            spinning: Default::default(),
            misread,
            learned,
            clear,
            reading: Default::default(),
            letters: Default::default(),
            pairs: Default::default(),
        }
    }

    /// The line about the marks: how many, or what learning found.
    pub fn set_learned(&self, text: &str) {
        self.learned.setStringValue(&NSString::from_str(text));
    }

    /// Offer Clear Marks while a pair is marked.
    pub fn set_can_clear(&self, marked: bool) {
        self.clear.setEnabled(marked);
    }

    /// Read how this font's test words read, off the main thread: now, or
    /// once the reading under way ends. The legibility line shows that the
    /// sheet is reading until [`JoinCheckSheet::poll_legibility`] finds the
    /// result.
    pub fn read_legibility(&self, font: Font) {
        self.reading.borrow_mut().ask(font);
        self.legibility
            .setStringValue(&NSString::from_str(&ids::join_check_legibility_reading()));
        if !self.spinning.get()
            && let Some(content) = self.window.contentView()
        {
            content.addSubview(&self.spinner);
            // SAFETY: plain message to a progress indicator we own.
            unsafe { self.spinner.startAnimation(None) };
            self.spinning.set(true);
        }
    }

    /// End the reading under way, because the sheet closes or the app quits.
    pub fn cancel_legibility(&self) {
        self.reading.borrow_mut().cancel();
    }

    /// The tick: a finished reading fills the legibility line and the
    /// misread words, or the line reports why no reading could be made.
    pub fn poll_legibility(&self) {
        let Some(result) = self.reading.borrow_mut().poll() else {
            // Still reading: the line says the reader's latest step, as the
            // CLI prints it.
            if let Some(step) = loveletter_font::progress::beside() {
                self.legibility
                    .setStringValue(&NSString::from_str(&ids::join_check_legibility_step(&step)));
            }
            return;
        };
        let (line, misread) = match result {
            Ok(l) => (ids::join_check_legibility(&l), ids::join_check_misread(&l)),
            Err(e) => (
                ids::join_check_legibility_unavailable(&e.message),
                e.hint
                    .as_deref()
                    .map(loveletter_ui_text::message)
                    .unwrap_or_default(),
            ),
        };
        self.legibility.setStringValue(&NSString::from_str(&line));
        self.misread.setStringValue(&NSString::from_str(&misread));
        if !self.reading.borrow().busy() && self.spinning.replace(false) {
            // SAFETY: plain message to a progress indicator we own.
            unsafe { self.spinner.stopAnimation(None) };
            self.spinner.removeFromSuperview();
        }
    }

    /// Show the scored pairs, worst first, one pressable line each with its
    /// coloured mark, and the whole list as the table's accessible value.
    /// `stale`: the forms were drawn by an older Loveletter, and the summary
    /// reports that (`joins` in `font join check`).
    pub fn set_check(
        &self,
        mtm: MainThreadMarker,
        target: &AnyObject,
        check: &JoinCheck,
        stale: bool,
    ) {
        let mut summary = ids::join_check_summary(check.pairs_scored, check.worst, check.median);
        if stale {
            summary.push_str(" \u{b7} ");
            summary.push_str(&ids::join_check_stale_line());
        }
        self.summary.setStringValue(&NSString::from_str(&summary));
        let width = self.scroll.contentSize().width;
        let mut lines: Vec<String> = check
            .pairs
            .iter()
            .map(|p| {
                ids::join_check_marked_line(
                    &ids::join_check_line(&p.left, &p.right, p.score, &p.fix),
                    p.marked,
                    p.mark_stale,
                    &p.marked_by,
                    &p.mark_implied_by,
                )
            })
            .collect();
        // After the pairs come the faults in the letters' own drawings that
        // show up at the joins (`drawing_faults`). Each fault gets a row with
        // no mark to give. Pressing the row opens the letter, as a pair's row
        // does.
        lines.extend(check.drawing_faults.iter().map(ids::join_check_fault_line));
        let count = lines.len().max(1);
        let height = (count as f64 * ROW_HEIGHT).max(self.scroll.contentSize().height);
        let list = NSView::initWithFrame(
            NSView::alloc(mtm),
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, height)),
        );
        list.setAccessibilityElement(true);
        // SAFETY: constant role string exported by AppKit.
        list.setAccessibilityRole(Some(unsafe { NSAccessibilityListRole }));
        list.setAccessibilityIdentifier(Some(&NSString::from_str(ids::JOIN_CHECK_TABLE)));
        list.setAccessibilityLabel(Some(&NSString::from_str(tr!("Join Check"))));
        let value = NSString::from_str(&lines.join("\n"));
        // SAFETY: an NSString is a valid accessibility value.
        unsafe { list.setAccessibilityValue(Some(&value)) };
        for (i, line) in lines.iter().enumerate() {
            let y = height - (i as f64 + 1.0) * ROW_HEIGHT;
            let pair = check.pairs.get(i);
            let mark = NSTextField::labelWithString(ns_string!("\u{25cf}"), mtm);
            // A fault in a letter's drawing is marked as the worst pair is.
            mark.setTextColor(Some(&colour(pair.map_or(f64::MAX, |p| p.score))));
            mark.setFrame(NSRect::new(
                NSPoint::new(4.0, y),
                NSSize::new(MARK_WIDTH, ROW_HEIGHT),
            ));
            list.addSubview(&mark);
            // SAFETY: the selector is implemented by the target, which
            // outlives the sheet.
            let row = unsafe {
                NSButton::buttonWithTitle_target_action(
                    &NSString::from_str(line),
                    Some(target),
                    Some(sel!(openJoinCheckRow:)),
                    mtm,
                )
            };
            row.setBordered(false);
            row.setAlignment(NSTextAlignment::Left);
            row.setFont(Some(&NSFont::systemFontOfSize(12.0)));
            row.setTag(i as isize);
            row.setFrame(NSRect::new(
                NSPoint::new(4.0 + MARK_WIDTH, y),
                NSSize::new(width - 8.0 - MARK_WIDTH - 3.0 * THUMB_WIDTH, ROW_HEIGHT),
            ));
            use loveletter_font::join_marks::JoinVerdict;
            let fresh = |v: JoinVerdict| pair.is_some_and(|p| p.marked == Some(v) && !p.mark_stale);
            // Only a pair's row gets thumbs.
            for (k, up) in pair.map_or(&[][..], |_| &[(0.0, true), (1.0, false)][..]) {
                let (k, up) = (*k, *up);
                let on = fresh(if up {
                    JoinVerdict::Good
                } else {
                    JoinVerdict::Bad
                });
                let t = thumb(mtm, target, up, on, i);
                t.setFrame(NSRect::new(
                    NSPoint::new(width - 4.0 - (2.0 - k) * THUMB_WIDTH, y),
                    NSSize::new(THUMB_WIDTH, ROW_HEIGHT),
                ));
                list.addSubview(&t);
            }
            // Only a pair's row can be connected; it stands before the thumbs.
            if pair.is_some() {
                let c = connect_button(mtm, target, i);
                c.setFrame(NSRect::new(
                    NSPoint::new(width - 4.0 - 3.0 * THUMB_WIDTH, y),
                    NSSize::new(THUMB_WIDTH, ROW_HEIGHT),
                ));
                list.addSubview(&c);
            }
            row.setToolTip(Some(&NSString::from_str(tr!(
                "Open the letter at fault in the editor"
            ))));
            row.setAccessibilityIdentifier(Some(&NSString::from_str(&ids::join_check_row(i))));
            list.addSubview(&row);
        }
        *self.letters.borrow_mut() = check
            .pairs
            .iter()
            .map(|p| p.at_fault.clone())
            .chain(check.drawing_faults.iter().map(|f| f.glyph.clone()))
            .collect();
        *self.pairs.borrow_mut() = check
            .pairs
            .iter()
            .map(|p| (p.left.clone(), p.right.clone()))
            .collect();
        self.scroll.setDocumentView(Some(&list));
    }

    /// The pair that the row at `index` marks.
    pub fn pair(&self, index: usize) -> Option<(String, String)> {
        self.pairs.borrow().get(index).cloned()
    }

    /// The letter that the row at `index` opens.
    pub fn letter(&self, index: usize) -> Option<String> {
        self.letters.borrow().get(index).cloned()
    }
}
