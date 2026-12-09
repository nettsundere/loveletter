//! The Compose Han… sheet: what `loveletter font compose --han` does, from
//! the Font menu. Compose takes either the most frequent ideographs that the
//! font lacks (`--han <n>`, from the frequency list that loveletter measures
//! the font against), or every character of a block that the font lacks
//! (`--han --missing --block <range>`, with `--placeholders` behind the check
//! box). The sheet shows that frequency list. Here the person can save a list
//! of their own with the font, or drop it again
//! (`font coverage --save-frequency` / `--clear-frequency`). Compose works
//! off the main thread under this sheet, and a moving bar shows that it is
//! working. Cancel stops it until the font is being written, and the result
//! is one undo step.

use std::cell::Cell;
use std::rc::Rc;

use loveletter_font::han_missing::{Block, HanRequest};
use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSBackingStoreType, NSButton, NSControlStateValueOn, NSPopUpButton,
    NSProgressIndicator, NSProgressIndicatorStyle, NSTextAlignment, NSTextField, NSWindow,
    NSWindowStyleMask,
};
use objc2_foundation::{MainThreadMarker, NSPoint, NSRect, NSSize, NSString, ns_string};

const WIDTH: f64 = 580.0;
const HEIGHT: f64 = 420.0;
const MARGIN: f64 = 20.0;
const ROW_HEIGHT: f64 = 22.0;
const ROW_GAP: f64 = 12.0;
const INTRO_HEIGHT: f64 = 34.0;
const CHOOSE_WIDTH: f64 = 100.0;
const BUTTON_WIDTH: f64 = 100.0;
const WIDE_BUTTON: f64 = 150.0;
const BUTTON_HEIGHT: f64 = 32.0;
const BAR_HEIGHT: f64 = 20.0;

/// The words of a caption without the colon that ends a row caption. A
/// screen reader uses them as the name of the control beside it.
fn spoken(caption: &str) -> String {
    caption.trim_end_matches([':', '：']).to_owned()
}

/// The sheet window and its controls.
#[derive(Debug, Clone)]
pub struct ComposeHanSheet {
    pub window: Retained<NSWindow>,
    what: Retained<NSPopUpButton>,
    count: Retained<NSTextField>,
    block: Retained<NSTextField>,
    placeholders: Retained<NSButton>,
    frequency: Retained<NSTextField>,
    frequency_file: Retained<NSTextField>,
    choose: Retained<NSButton>,
    save: Retained<NSButton>,
    clear: Retained<NSButton>,
    progress: Retained<NSTextField>,
    bar: Retained<NSProgressIndicator>,
    cancel: Retained<NSButton>,
    apply: Retained<NSButton>,
    /// Compose was pressed: the form no longer accepts input.
    busy: Rc<Cell<bool>>,
}

impl ComposeHanSheet {
    /// Build the sheet. `saved` is the list saved with the font, if any: its
    /// name and how many characters it holds. Controls send their
    /// actions to `target`, which must respond to `composeHanWhat:`,
    /// `composeHanChooseFrequency:`, `composeHanSaveFrequency:`,
    /// `composeHanClearFrequency:`, `composeHanApply:` and
    /// `composeHanCancel:`.
    pub fn new(mtm: MainThreadMarker, target: &AnyObject, saved: Option<(&str, usize)>) -> Self {
        // The caption column follows the captions in the current language.
        let label_width = crate::form::caption_column(
            mtm,
            &[
                tr!("Block:"),
                tr!("Compose:"),
                tr!("Frequency list:"),
                tr!("How many:"),
            ],
            120.0,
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
        window.setTitle(&NSString::from_str(&ids::compose_han_title()));
        window.setAccessibilityIdentifier(Some(&NSString::from_str(ids::COMPOSE_HAN_SHEET)));

        let inner = WIDTH - 2.0 * MARGIN;
        let control_x = MARGIN + label_width + 8.0;
        let control_width = inner - label_width - 8.0;
        let caption = |title: &str, y: f64| {
            crate::form::caption(mtm, title, MARGIN, y, label_width, NSTextAlignment::Right)
        };
        let field = |text: &str, y: f64, width: f64, label: &str, id: &str| {
            let f = NSTextField::textFieldWithString(&NSString::from_str(text), mtm);
            f.setFrame(NSRect::new(
                NSPoint::new(control_x, y),
                NSSize::new(width, ROW_HEIGHT),
            ));
            f.setAccessibilityLabel(Some(&NSString::from_str(label)));
            f.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
            f
        };
        let button = |title: &str, action, x: f64, y: f64, width: f64, id: &str| {
            // SAFETY: every action is implemented by `target`, which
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
                NSPoint::new(x, y),
                NSSize::new(width, BUTTON_HEIGHT),
            ));
            b.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
            b
        };

        let mut y = HEIGHT - MARGIN - INTRO_HEIGHT;
        let intro = NSTextField::wrappingLabelWithString(
            &NSString::from_str(tr!(
                "Composes the characters from their structures (Henry Chan's, MIT): the parts first, as one undo step."
            )),
            mtm,
        );
        intro.setFrame(NSRect::new(
            NSPoint::new(MARGIN, y),
            NSSize::new(inner, INTRO_HEIGHT),
        ));

        // What to compose.
        y -= ROW_HEIGHT + ROW_GAP;
        let what_caption = caption(tr!("Compose:"), y);
        let what = NSPopUpButton::initWithFrame_pullsDown(
            NSPopUpButton::alloc(mtm),
            NSRect::new(
                NSPoint::new(control_x - 3.0, y - 3.0),
                NSSize::new(control_width.min(320.0), 26.0),
            ),
            false,
        );
        what.addItemWithTitle(&NSString::from_str(&ids::compose_han_what_frequent()));
        what.addItemWithTitle(&NSString::from_str(&ids::compose_han_what_missing()));
        // SAFETY: the selector is implemented by `target`, which outlives the sheet.
        unsafe {
            what.setTarget(Some(target));
            what.setAction(Some(sel!(composeHanWhat:)));
        }
        what.setAccessibilityLabel(Some(&NSString::from_str(&spoken(tr!("Compose:")))));
        what.setAccessibilityIdentifier(Some(&NSString::from_str(ids::COMPOSE_HAN_WHAT)));

        // How many of the most frequent.
        y -= ROW_HEIGHT + ROW_GAP;
        let count_caption = caption(tr!("How many:"), y);
        let count = field(
            "100",
            y,
            80.0,
            &spoken(tr!("How many:")),
            ids::COMPOSE_HAN_COUNT,
        );

        // The block, and the crosses for parts that no drawn glyph resembles.
        y -= ROW_HEIGHT + ROW_GAP;
        let block_caption = caption(tr!("Block:"), y);
        let block = field(
            ids::COMPOSE_HAN_DEFAULT_BLOCK,
            y,
            200.0,
            &spoken(tr!("Block:")),
            ids::COMPOSE_HAN_BLOCK,
        );
        y -= ROW_HEIGHT + ROW_GAP / 2.0;
        // SAFETY: the check box has no target; its state is read on Compose.
        let placeholders = unsafe {
            NSButton::checkboxWithTitle_target_action(
                &NSString::from_str(tr!(
                    "Add a placeholder cross for each part nothing drawn looks like"
                )),
                None,
                None,
                mtm,
            )
        };
        placeholders.setFrame(NSRect::new(
            NSPoint::new(control_x, y),
            NSSize::new(control_width, ROW_HEIGHT),
        ));
        placeholders
            .setAccessibilityIdentifier(Some(&NSString::from_str(ids::COMPOSE_HAN_PLACEHOLDERS)));

        // The frequency list that loveletter measures the font against, and a
        // list to save.
        y -= ROW_HEIGHT + ROW_GAP + 4.0;
        let frequency_caption = caption(tr!("Frequency list:"), y);
        let frequency = NSTextField::labelWithString(
            &NSString::from_str(&ids::compose_han_frequency_line(saved)),
            mtm,
        );
        frequency.setFrame(NSRect::new(
            NSPoint::new(control_x, y + 3.0),
            NSSize::new(control_width, 17.0),
        ));
        frequency.setAccessibilityIdentifier(Some(&NSString::from_str(ids::COMPOSE_HAN_FREQUENCY)));
        y -= ROW_HEIGHT + ROW_GAP / 2.0;
        let frequency_file = field(
            "",
            y,
            control_width - CHOOSE_WIDTH - 8.0,
            &spoken(tr!("Frequency list:")),
            ids::COMPOSE_HAN_FREQUENCY_FILE,
        );
        let choose = button(
            tr!("Choose\u{2026}"),
            sel!(composeHanChooseFrequency:),
            WIDTH - MARGIN - CHOOSE_WIDTH,
            y - 6.0,
            CHOOSE_WIDTH,
            ids::COMPOSE_HAN_FREQUENCY_CHOOSE,
        );
        y -= BUTTON_HEIGHT + 2.0;
        let save = button(
            tr!("Save with Font"),
            sel!(composeHanSaveFrequency:),
            control_x - 6.0,
            y - 4.0,
            WIDE_BUTTON,
            ids::COMPOSE_HAN_FREQUENCY_SAVE,
        );
        let clear = button(
            tr!("Use Built-in"),
            sel!(composeHanClearFrequency:),
            control_x + WIDE_BUTTON,
            y - 4.0,
            WIDE_BUTTON,
            ids::COMPOSE_HAN_FREQUENCY_CLEAR,
        );

        // What the work is doing, or why Compose is disabled.
        y -= ROW_HEIGHT + ROW_GAP;
        let progress = NSTextField::wrappingLabelWithString(ns_string!(""), mtm);
        progress.setFrame(NSRect::new(
            NSPoint::new(MARGIN, y),
            NSSize::new(inner, ROW_HEIGHT),
        ));
        progress.setAccessibilityIdentifier(Some(&NSString::from_str(ids::COMPOSE_HAN_PROGRESS)));
        let bar = NSProgressIndicator::initWithFrame(
            NSProgressIndicator::alloc(mtm),
            NSRect::new(
                NSPoint::new(MARGIN, y - BAR_HEIGHT - 4.0),
                NSSize::new(inner, BAR_HEIGHT),
            ),
        );
        bar.setStyle(NSProgressIndicatorStyle::Bar);
        bar.setIndeterminate(true);
        // Shown only while the work is under way. The bar shows that the app
        // has not hung, not how far the work got, because the work cannot
        // report its progress.
        bar.setDisplayedWhenStopped(false);
        bar.setAccessibilityLabel(Some(&NSString::from_str(&ids::compose_han_title())));

        let apply = button(
            tr!("Compose"),
            sel!(composeHanApply:),
            WIDTH - MARGIN - BUTTON_WIDTH,
            MARGIN - 6.0,
            BUTTON_WIDTH,
            ids::COMPOSE_HAN_APPLY,
        );
        apply.setKeyEquivalent(ns_string!("\r"));
        let cancel = button(
            tr!("Cancel"),
            sel!(composeHanCancel:),
            WIDTH - MARGIN - 2.0 * BUTTON_WIDTH - 8.0,
            MARGIN - 6.0,
            BUTTON_WIDTH,
            ids::COMPOSE_HAN_CANCEL,
        );
        cancel.setKeyEquivalent(ns_string!("\u{1b}"));

        if let Some(content) = window.contentView() {
            for view in [
                &intro,
                &what_caption,
                &count_caption,
                &block_caption,
                &frequency_caption,
                &frequency,
                &progress,
            ] {
                content.addSubview(view);
            }
            content.addSubview(&what);
            content.addSubview(&count);
            content.addSubview(&block);
            content.addSubview(&placeholders);
            content.addSubview(&frequency_file);
            content.addSubview(&choose);
            content.addSubview(&save);
            content.addSubview(&clear);
            content.addSubview(&bar);
            content.addSubview(&cancel);
            content.addSubview(&apply);
        }
        window.setInitialFirstResponder(Some(&what));
        let sheet = ComposeHanSheet {
            window,
            what,
            count,
            block,
            placeholders,
            frequency,
            frequency_file,
            choose,
            save,
            clear,
            progress,
            bar,
            cancel,
            apply,
            busy: Rc::default(),
        };
        sheet.show_frequency(saved);
        sheet.follow();
        sheet
    }

    /// Whether the popup asks for every missing character of a block.
    fn missing_chosen(&self) -> bool {
        self.what.indexOfSelectedItem() == 1
    }

    /// What Compose would ask for, or why it cannot yet. The fields are read
    /// the way `font compose` reads its flags.
    pub fn request(&self) -> Result<HanRequest, String> {
        if self.missing_chosen() {
            let typed = self.block.stringValue().to_string();
            let block = Block::parse(&typed).map_err(|_| ids::compose_han_invalid_block_line())?;
            Ok(HanRequest::Missing {
                block,
                placeholders: self.placeholders.state() == NSControlStateValueOn,
            })
        } else {
            match self.count.stringValue().to_string().trim().parse::<usize>() {
                Ok(n) if n > 0 => Ok(HanRequest::Frequent(n)),
                _ => Err(ids::compose_han_invalid_count_line()),
            }
        }
    }

    /// Whether the work is under way: the form no longer accepts input.
    fn working(&self) -> bool {
        self.busy.get()
    }

    /// Enable the fields that the choice needs, and disable Compose with the
    /// reason while the fields cannot be read. This runs on every change and
    /// every tick, so the sheet also follows a value set from outside (by an
    /// agent's driver).
    pub fn follow(&self) {
        if self.working() {
            return;
        }
        let missing = self.missing_chosen();
        set_enabled(&self.count, !missing);
        set_enabled(&self.block, missing);
        if self.placeholders.isEnabled() != missing {
            self.placeholders.setEnabled(missing);
        }
        let reason = self.request().err().unwrap_or_default();
        if self.progress.stringValue().to_string() != reason {
            self.progress.setStringValue(&NSString::from_str(&reason));
        }
        let ready = reason.is_empty();
        if self.apply.isEnabled() != ready {
            self.apply.setEnabled(ready);
        }
    }

    /// Show the frequency list that loveletter now measures the font against.
    /// Use Built-in is enabled only while the font has a list of its own saved.
    pub fn show_frequency(&self, saved: Option<(&str, usize)>) {
        let line = ids::compose_han_frequency_line(saved);
        if self.frequency.stringValue().to_string() != line {
            self.frequency.setStringValue(&NSString::from_str(&line));
        }
        if !self.working() {
            self.clear.setEnabled(saved.is_some());
        }
    }

    /// The frequency file as typed or chosen.
    pub fn frequency_path(&self) -> String {
        self.frequency_file
            .stringValue()
            .to_string()
            .trim()
            .to_owned()
    }

    pub fn set_frequency_path(&self, path: &std::path::Path) {
        self.frequency_file
            .setStringValue(&NSString::from_str(&path.to_string_lossy()));
    }

    /// Compose was pressed: disable the form and start the bar.
    pub fn start_working(&self) {
        self.busy.set(true);
        self.what.setEnabled(false);
        self.count.setEnabled(false);
        self.block.setEnabled(false);
        self.placeholders.setEnabled(false);
        self.frequency_file.setEnabled(false);
        self.choose.setEnabled(false);
        self.save.setEnabled(false);
        self.clear.setEnabled(false);
        self.apply.setEnabled(false);
        // SAFETY: plain message to a progress indicator we own.
        unsafe { self.bar.startAnimation(None) };
        self.show_progress(false);
    }

    /// Show what the work is doing. Once the work writes, Cancel can no longer
    /// stop it, so Cancel is disabled rather than promise what it cannot do.
    pub fn show_progress(&self, writing: bool) {
        let line = ids::compose_han_progress_line(writing);
        if self.progress.stringValue().to_string() != line {
            self.progress.setStringValue(&NSString::from_str(&line));
        }
        if writing && self.cancel.isEnabled() {
            self.cancel.setEnabled(false);
        }
    }
}

fn set_enabled(field: &NSTextField, on: bool) {
    if field.isEnabled() != on {
        field.setEnabled(on);
    }
}
