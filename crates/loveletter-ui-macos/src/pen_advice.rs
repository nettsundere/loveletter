//! The Pen Advice… sheet. It shows the pen read off the font's own loops and
//! joins, and the pens that would draw them better, as `loveletter font pen
//! advice` gives them.
//!
//! Reading takes seconds, so it runs off the main thread while the sheet
//! shows that it is reading. Then the sheet lists the problems that the
//! current pen has, and the better pens, best first, one radio row each. The
//! command of the chosen row shows under the list. Apply sets that pen as one
//! change, exactly as the command does. The change is written off the main
//! thread (a new pen draws every letter again), while the sheet shows that it
//! is writing. Closing the sheet while it reads cancels the reading.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use loveletter_font::pen_advice::{PenAdvice, PenCandidate};
use loveletter_font::{BackgroundTask, Font, Polled};
use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityListRole, NSAutoresizingMaskOptions, NSBackingStoreType,
    NSButton, NSColor, NSControlSize, NSControlStateValueOff, NSControlStateValueOn, NSFont,
    NSProgressIndicator, NSProgressIndicatorStyle, NSScrollView, NSTextField, NSView, NSWindow,
    NSWindowStyleMask,
};
use objc2_foundation::{MainThreadMarker, NSPoint, NSRect, NSSize, NSString, ns_string};

const WIDTH: f64 = 640.0;
const HEIGHT: f64 = 420.0;
const MARGIN: f64 = 20.0;
const ROW_HEIGHT: f64 = 22.0;
const BUTTON_WIDTH: f64 = 90.0;
const BUTTON_HEIGHT: f64 = 32.0;
/// Room for the findings: the line of problems and one line per kind.
const PROBLEMS_HEIGHT: f64 = 88.0;
/// Room for the command: two lines of small monospaced text.
const COMMAND_HEIGHT: f64 = 34.0;
const SPINNER: f64 = 16.0;

type Reading = BackgroundTask<loveletter_font::Result<PenAdvice>>;

/// The sheet window, what it shows, and the reading in progress.
#[derive(Debug, Clone)]
pub struct PenAdviceSheet {
    pub window: Retained<NSWindow>,
    problems: Retained<NSTextField>,
    spinner: Retained<NSProgressIndicator>,
    scroll: Retained<NSScrollView>,
    command: Retained<NSTextField>,
    apply: Retained<NSButton>,
    close: Retained<NSButton>,
    reading: Rc<RefCell<Option<Reading>>>,
    candidates: Rc<RefCell<Vec<PenCandidate>>>,
    rows: Rc<RefCell<Vec<Retained<NSButton>>>>,
    chosen: Rc<Cell<usize>>,
}

impl PenAdviceSheet {
    /// Build the sheet without reading anything yet ([`PenAdviceSheet::read`]).
    /// Buttons send their actions to `target`, which must respond to
    /// `penAdviceChoose:`, `penAdviceApply:` and `penAdviceClose:`.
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
        window.setTitle(&NSString::from_str(tr!("Pen Advice")));
        window.setAccessibilityIdentifier(Some(&NSString::from_str(ids::PEN_ADVICE_SHEET)));

        let inner = WIDTH - 2.0 * MARGIN;
        let problems_bottom = HEIGHT - MARGIN - PROBLEMS_HEIGHT;
        let problems = NSTextField::wrappingLabelWithString(
            &NSString::from_str(ids::pen_advice_reading_line()),
            mtm,
        );
        problems.setFrame(NSRect::new(
            NSPoint::new(MARGIN, problems_bottom),
            NSSize::new(inner - SPINNER - 8.0, PROBLEMS_HEIGHT),
        ));
        problems.setSelectable(true);
        problems.setAccessibilityIdentifier(Some(&NSString::from_str(ids::PEN_ADVICE_PROBLEMS)));

        let spinner = NSProgressIndicator::initWithFrame(
            NSProgressIndicator::alloc(mtm),
            NSRect::new(
                NSPoint::new(WIDTH - MARGIN - SPINNER, HEIGHT - MARGIN - SPINNER),
                NSSize::new(SPINNER, SPINNER),
            ),
        );
        spinner.setStyle(NSProgressIndicatorStyle::Spinning);
        spinner.setIndeterminate(true);
        spinner.setControlSize(NSControlSize::Small);
        spinner.setDisplayedWhenStopped(false);
        spinner.setAccessibilityLabel(Some(&NSString::from_str(ids::pen_advice_reading_line())));

        let caption_bottom = problems_bottom - 8.0 - ROW_HEIGHT;
        let caption =
            NSTextField::labelWithString(&NSString::from_str(tr!("Pens to try, best first")), mtm);
        caption.setFrame(NSRect::new(
            NSPoint::new(MARGIN, caption_bottom),
            NSSize::new(inner, ROW_HEIGHT - 4.0),
        ));
        caption.setFont(Some(&NSFont::boldSystemFontOfSize(13.0)));

        let command_bottom = MARGIN + BUTTON_HEIGHT + 8.0;
        let list_bottom = command_bottom + COMMAND_HEIGHT + 8.0;
        let scroll = NSScrollView::initWithFrame(
            NSScrollView::alloc(mtm),
            NSRect::new(
                NSPoint::new(MARGIN, list_bottom),
                NSSize::new(inner, caption_bottom - 4.0 - list_bottom),
            ),
        );
        scroll.setHasVerticalScroller(true);
        scroll.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );

        let command = NSTextField::wrappingLabelWithString(ns_string!(""), mtm);
        command.setFrame(NSRect::new(
            NSPoint::new(MARGIN, command_bottom),
            NSSize::new(inner, COMMAND_HEIGHT),
        ));
        // Weight 0.0 is the regular weight.
        command.setFont(Some(&NSFont::monospacedSystemFontOfSize_weight(11.0, 0.0)));
        command.setTextColor(Some(&NSColor::secondaryLabelColor()));
        command.setSelectable(true);
        command.setToolTip(Some(&NSString::from_str(tr!(
            "The command that sets the chosen pen"
        ))));
        command.setAccessibilityIdentifier(Some(&NSString::from_str(ids::PEN_ADVICE_COMMAND)));

        // SAFETY: the selectors are implemented by `target`, which outlives the sheet.
        let apply = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Apply")),
                Some(target),
                Some(sel!(penAdviceApply:)),
                mtm,
            )
        };
        apply.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - BUTTON_WIDTH, MARGIN - 6.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        apply.setKeyEquivalent(ns_string!("\r"));
        apply.setEnabled(false);
        apply.setToolTip(Some(&NSString::from_str(tr!(
            "Set the chosen pen as one change; Undo takes it back"
        ))));
        apply.setAccessibilityIdentifier(Some(&NSString::from_str(ids::PEN_ADVICE_APPLY)));
        // SAFETY: as for `apply`.
        let close = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Close")),
                Some(target),
                Some(sel!(penAdviceClose:)),
                mtm,
            )
        };
        close.setFrame(NSRect::new(
            NSPoint::new(WIDTH - MARGIN - 2.0 * BUTTON_WIDTH - 8.0, MARGIN - 6.0),
            NSSize::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        close.setKeyEquivalent(ns_string!("\u{1b}"));
        close.setAccessibilityIdentifier(Some(&NSString::from_str(ids::PEN_ADVICE_CLOSE)));

        if let Some(content) = window.contentView() {
            content.addSubview(&problems);
            content.addSubview(&spinner);
            content.addSubview(&caption);
            content.addSubview(&scroll);
            content.addSubview(&command);
            content.addSubview(&close);
            content.addSubview(&apply);
        }
        let sheet = PenAdviceSheet {
            window,
            problems,
            spinner,
            scroll,
            command,
            apply,
            close,
            reading: Default::default(),
            candidates: Default::default(),
            rows: Default::default(),
            chosen: Default::default(),
        };
        sheet.set_list(mtm, target, &[], "");
        sheet
    }

    /// Read the pen of `font` off the main thread. The sheet shows that it is
    /// reading until [`PenAdviceSheet::poll`] finds the advice.
    pub fn read(&self, mtm: MainThreadMarker, target: &AnyObject, font: Font) {
        self.cancel();
        // Closing the sheet cancels the reading, so that it stops at once
        // instead of reading on for nobody.
        *self.reading.borrow_mut() = Some(BackgroundTask::start_apart(move |cancelled| {
            loveletter_font::pen_advice::advise_until(&font, &|| {
                cancelled.load(std::sync::atomic::Ordering::Relaxed)
            })
        }));
        self.problems
            .setStringValue(&NSString::from_str(ids::pen_advice_reading_line()));
        self.problems.setTextColor(Some(&NSColor::labelColor()));
        self.set_list(mtm, target, &[], "");
        // SAFETY: plain message to a progress indicator we own.
        unsafe { self.spinner.startAnimation(None) };
    }

    /// Cancel the reading in progress, because the sheet closes or the app quits.
    pub fn cancel(&self) {
        if let Some(reading) = self.reading.borrow_mut().take() {
            reading.cancel();
        }
    }

    /// On each tick, a finished reading fills the findings and the candidates,
    /// or the sheet explains in plain words why there is no advice.
    pub fn poll(&self, mtm: MainThreadMarker, target: &AnyObject) {
        let polled = match self.reading.borrow().as_ref() {
            Some(reading) => reading.poll(),
            None => return,
        };
        let advice = match polled {
            Polled::Running => return,
            Polled::Done(advice) => Some(advice),
            Polled::Stopped => None,
        };
        self.reading.borrow_mut().take();
        // SAFETY: plain message to a progress indicator we own.
        unsafe { self.spinner.stopAnimation(None) };
        let Some(advice) = advice else {
            return;
        };
        match advice {
            Ok(advice) => {
                let mut text = ids::pen_advice_problems_line(advice.problems);
                for found in &advice.found {
                    text.push('\n');
                    text.push_str(&found.message);
                }
                self.problems.setStringValue(&NSString::from_str(&text));
                let empty = if advice.problems == 0 {
                    ids::pen_advice_problems_line(0)
                } else {
                    ids::pen_advice_none_better_line().to_owned()
                };
                self.set_list(mtm, target, &advice.candidates, &empty);
            }
            Err(e) => {
                self.problems
                    .setStringValue(&NSString::from_str(&crate::app::plain_error(
                        tr!("Could not read the pen"),
                        &e,
                    )));
                self.problems.setTextColor(Some(&NSColor::systemRedColor()));
            }
        }
    }

    /// Show the candidates, one radio row each, with the first one chosen; or
    /// show the line that explains why there are none (`empty`).
    fn set_list(
        &self,
        mtm: MainThreadMarker,
        target: &AnyObject,
        candidates: &[PenCandidate],
        empty: &str,
    ) {
        let width = self.scroll.contentSize().width;
        let lines: Vec<String> = candidates
            .iter()
            .map(|c| {
                ids::pen_candidate_line(
                    &c.change,
                    c.problems,
                    c.closed_loops,
                    c.hairline_joins,
                    c.faint_hairlines,
                )
            })
            .collect();
        let height = (lines.len().max(1) as f64 * ROW_HEIGHT).max(self.scroll.contentSize().height);
        let list = NSView::initWithFrame(
            NSView::alloc(mtm),
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, height)),
        );
        list.setAccessibilityElement(true);
        // SAFETY: constant role string exported by AppKit.
        list.setAccessibilityRole(Some(unsafe { NSAccessibilityListRole }));
        list.setAccessibilityIdentifier(Some(&NSString::from_str(ids::PEN_ADVICE_CANDIDATES)));
        list.setAccessibilityLabel(Some(&NSString::from_str(tr!("Pens to try, best first"))));
        let value = NSString::from_str(&if lines.is_empty() {
            empty.to_owned()
        } else {
            lines.join("\n")
        });
        // SAFETY: an NSString is a valid accessibility value.
        unsafe { list.setAccessibilityValue(Some(&value)) };
        let mut rows = Vec::with_capacity(lines.len());
        if lines.is_empty() {
            let none = NSTextField::labelWithString(&NSString::from_str(empty), mtm);
            none.setTextColor(Some(&NSColor::secondaryLabelColor()));
            none.setFrame(NSRect::new(
                NSPoint::new(6.0, height - ROW_HEIGHT - 2.0),
                NSSize::new(width - 12.0, ROW_HEIGHT),
            ));
            list.addSubview(&none);
        }
        for (i, line) in lines.iter().enumerate() {
            // SAFETY: `penAdviceChoose:` is implemented by `target`, which
            // outlives the sheet. Radio buttons that share a superview and an
            // action form one group.
            let radio = unsafe {
                NSButton::radioButtonWithTitle_target_action(
                    &NSString::from_str(line),
                    Some(target),
                    Some(sel!(penAdviceChoose:)),
                    mtm,
                )
            };
            radio.setFrame(NSRect::new(
                NSPoint::new(6.0, height - (i as f64 + 1.0) * ROW_HEIGHT),
                NSSize::new(width - 12.0, ROW_HEIGHT),
            ));
            radio.setTag(i as isize);
            radio.setState(if i == 0 {
                NSControlStateValueOn
            } else {
                NSControlStateValueOff
            });
            radio.setAccessibilityIdentifier(Some(&NSString::from_str(
                &ids::pen_advice_candidate(i),
            )));
            list.addSubview(&radio);
            rows.push(radio);
        }
        self.scroll.setDocumentView(Some(&list));
        if let Some(first) = rows.first() {
            self.window.makeFirstResponder(Some(first));
        }
        *self.rows.borrow_mut() = rows;
        *self.candidates.borrow_mut() = candidates.to_vec();
        self.choose(0);
    }

    /// Choose the candidate at `index`: turn its row on and show its command.
    pub fn choose(&self, index: usize) {
        let candidates = self.candidates.borrow();
        let Some(candidate) = candidates.get(index) else {
            self.command.setStringValue(ns_string!(""));
            self.apply.setEnabled(false);
            return;
        };
        self.chosen.set(index);
        for (i, row) in self.rows.borrow().iter().enumerate() {
            row.setState(if i == index {
                NSControlStateValueOn
            } else {
                NSControlStateValueOff
            });
        }
        self.command
            .setStringValue(&NSString::from_str(&candidate.command));
        self.apply.setEnabled(true);
    }

    /// The candidate that is chosen now, if the advice has any.
    pub fn chosen(&self) -> Option<PenCandidate> {
        self.candidates.borrow().get(self.chosen.get()).cloned()
    }

    /// Explain why Apply did not succeed, in the place where the findings are,
    /// and offer the sheet again.
    pub fn show_error(&self, text: &str) {
        // SAFETY: plain message to a progress indicator we own.
        unsafe { self.spinner.stopAnimation(None) };
        self.problems.setStringValue(&NSString::from_str(text));
        self.problems.setTextColor(Some(&NSColor::systemRedColor()));
        self.set_enabled(true);
    }

    /// Apply is writing the chosen pen off the main thread. The sheet shows
    /// this with a spinner, and nothing in it responds until the write is done
    /// (a write is never cancelled halfway). Then the sheet closes.
    pub fn show_writing(&self) {
        self.problems
            .setStringValue(&NSString::from_str(&ids::writing_font_line()));
        self.problems.setTextColor(Some(&NSColor::labelColor()));
        self.spinner
            .setAccessibilityLabel(Some(&NSString::from_str(&ids::writing_font_line())));
        // SAFETY: plain message to a progress indicator we own.
        unsafe { self.spinner.startAnimation(None) };
        self.set_enabled(false);
    }

    fn set_enabled(&self, enabled: bool) {
        self.apply.setEnabled(enabled && self.chosen().is_some());
        self.close.setEnabled(enabled);
        for row in self.rows.borrow().iter() {
            row.setEnabled(enabled);
        }
    }
}
