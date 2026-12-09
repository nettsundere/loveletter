//! The "Kerning Voice" sheet. It shows the numbers that scale the kerning
//! measure to this font, as `loveletter kern voice show` prints them. These
//! numbers are the voice that the font is kerned in. When none is set, they
//! are fitted from the font's hand pairs. The sheet also shows where the
//! numbers come from, and offers a fit from a reference font and a reset.
//!
//! Set is offered only once a number differs from what is shown. So opening
//! the sheet and pressing Return never saves a fitted voice as the font's
//! own. Below the numbers, the sheet shows who kerned the hand pairs that
//! the voice learns from. Teach the Voice handles the pairs that an agent
//! kerned, which are waiting for the person.
//!
//! The sheet does what `loveletter kern voice show|set|fit|reset` and
//! `kern marks [--teach]` do.

use std::cell::Cell;
use std::rc::Rc;

use loveletter_font::Voice;
use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSBackingStoreType, NSButton, NSColor, NSTextAlignment, NSTextField, NSWindow,
    NSWindowStyleMask,
};
use objc2_foundation::{MainThreadMarker, NSPoint, NSRect, NSSize, NSString, ns_string};

const WIDTH: f64 = 520.0;
const HEIGHT: f64 = 460.0;
const MARGIN: f64 = 20.0;
const ROW_HEIGHT: f64 = 22.0;
const ROW_GAP: f64 = 10.0;
const BUTTON_WIDTH: f64 = 90.0;
const WIDE_BUTTON_WIDTH: f64 = 140.0;
const BUTTON_HEIGHT: f64 = 32.0;

/// The sheet window and the controls that the app reads back from it.
#[derive(Debug, Clone)]
pub struct VoiceSheet {
    pub window: Retained<NSWindow>,
    fields: [Retained<NSTextField>; 5],
    source: Retained<NSTextField>,
    /// Who kerned the hand pairs, and Teach the Voice.
    marks: Retained<NSTextField>,
    teach: Retained<NSButton>,
    /// A pair that an agent kerned is waiting for the person, so Teach the
    /// Voice is offered.
    can_teach: Rc<Cell<bool>>,
    error: Retained<NSTextField>,
    /// Fit From Font…, Reset and Set: they are disabled while a fit runs.
    actions: [Retained<NSButton>; 3],
    /// The numbers as they were shown. Set is offered only once a field
    /// holds a different number, or no number, so that the refusal can
    /// explain the problem.
    shown: Rc<Cell<[f64; 5]>>,
    /// A fit is running: nothing is offered until it finishes.
    busy: Rc<Cell<bool>>,
}

impl VoiceSheet {
    /// Build the sheet showing `voice` and `source`. Buttons send their
    /// actions to `target`, which must respond to `voiceFit:`,
    /// `voiceReset:`, `voiceApply:`, `voiceTeach:` and `voiceCancel:`.
    /// `marks` tells who kerned the hand pairs. Teach the Voice is offered
    /// while `can_teach` is true, that is, while a pair that an agent
    /// kerned is waiting for the person.
    pub fn new(
        mtm: MainThreadMarker,
        target: &AnyObject,
        voice: &Voice,
        source: &str,
        marks: &str,
        can_teach: bool,
    ) -> Self {
        // The caption column follows the captions in the current language.
        let columns = crate::form::Columns::fit(
            mtm,
            WIDTH,
            MARGIN,
            &[
                tr!("Capital pairs:"),
                tr!("Capital, then lowercase:"),
                tr!("Lowercase pairs:"),
                tr!("Lowercase, then capital:"),
                tr!("With punctuation:"),
            ],
            160.0,
        );
        let crate::form::Columns { field_x, .. } = columns;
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
        window.setTitle(&NSString::from_str(tr!("Kerning Voice")));
        window.setAccessibilityIdentifier(Some(&NSString::from_str(ids::VOICE_SHEET)));

        let mut y = HEIGHT - MARGIN - ROW_HEIGHT;
        let rows = [
            (tr!("Capital pairs:"), voice.capitals, ids::VOICE_CAPITALS),
            (
                tr!("Capital, then lowercase:"),
                voice.capital_lower,
                ids::VOICE_CAPITAL_LOWER,
            ),
            (
                tr!("Lowercase pairs:"),
                voice.lowercase,
                ids::VOICE_LOWERCASE,
            ),
            (
                tr!("Lowercase, then capital:"),
                voice.lower_capital,
                ids::VOICE_LOWER_CAPITAL,
            ),
            (
                tr!("With punctuation:"),
                voice.punctuation,
                ids::VOICE_PUNCTUATION,
            ),
        ];
        let fields = rows.map(|(label, value, id)| {
            let field = Self::row(mtm, columns, &window, y, label, &format!("{value}"), id);
            y -= ROW_HEIGHT + ROW_GAP;
            field
        });

        let source_label = NSTextField::wrappingLabelWithString(&NSString::from_str(source), mtm);
        source_label.setFrame(NSRect::new(
            NSPoint::new(field_x, y - 4.0),
            NSSize::new(WIDTH - field_x - MARGIN, ROW_HEIGHT + 4.0),
        ));
        source_label.setTextColor(Some(&NSColor::secondaryLabelColor()));
        source_label.setAccessibilityIdentifier(Some(&NSString::from_str(ids::VOICE_SOURCE)));
        y -= ROW_HEIGHT + ROW_GAP;
        let help = NSTextField::wrappingLabelWithString(
            &NSString::from_str(tr!(
                "Each number says how much of the measure's own kerning that kind of pair gets: 1 is the measure's own, 1.3 a third tighter, 0.7 a third looser, 0 none."
            )),
            mtm,
        );
        help.setFrame(NSRect::new(
            NSPoint::new(field_x, y - 20.0),
            NSSize::new(WIDTH - field_x - MARGIN, ROW_HEIGHT + 20.0),
        ));
        help.setTextColor(Some(&NSColor::secondaryLabelColor()));
        y -= ROW_HEIGHT + 20.0 + ROW_GAP;
        let marks_label = NSTextField::wrappingLabelWithString(&NSString::from_str(marks), mtm);
        marks_label.setFrame(NSRect::new(
            NSPoint::new(field_x, y - 20.0),
            NSSize::new(WIDTH - field_x - MARGIN, ROW_HEIGHT + 20.0),
        ));
        marks_label.setAccessibilityIdentifier(Some(&NSString::from_str(ids::VOICE_MARKS)));
        y -= ROW_HEIGHT + 20.0 + ROW_GAP;
        // SAFETY: the selector is implemented by `target`, which outlives the sheet.
        let teach = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(tr!("Teach the Voice")),
                Some(target),
                Some(sel!(voiceTeach:)),
                mtm,
            )
        };
        teach.setFrame(NSRect::new(
            NSPoint::new(field_x - 6.0, y - 6.0),
            NSSize::new(WIDE_BUTTON_WIDTH, BUTTON_HEIGHT),
        ));
        teach.setAccessibilityIdentifier(Some(&NSString::from_str(ids::VOICE_TEACH)));
        teach.setToolTip(Some(&NSString::from_str(tr!(
            "Mark the pairs an agent kerned as yours, so the voice learns from them as from your own"
        ))));
        // Offered only while a pair that an agent kerned is waiting. There
        // is nothing else to teach.
        teach.setEnabled(can_teach);
        y -= BUTTON_HEIGHT;

        let buttons_top = MARGIN - 6.0 + BUTTON_HEIGHT;
        let error = NSTextField::wrappingLabelWithString(ns_string!(""), mtm);
        error.setFrame(NSRect::new(
            NSPoint::new(field_x, buttons_top + 4.0),
            NSSize::new(
                WIDTH - field_x - MARGIN,
                (y - ROW_GAP - buttons_top - 4.0).max(ROW_HEIGHT),
            ),
        ));
        error.setTextColor(Some(&NSColor::systemRedColor()));
        error.setAccessibilityIdentifier(Some(&NSString::from_str(ids::VOICE_ERROR)));

        let button = |title: &str, action: objc2::runtime::Sel, id: &str, x: f64, width: f64| {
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
                NSSize::new(width, BUTTON_HEIGHT),
            ));
            b.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
            b
        };
        let apply = button(
            tr!("Set"),
            sel!(voiceApply:),
            ids::VOICE_APPLY,
            WIDTH - MARGIN - BUTTON_WIDTH,
            BUTTON_WIDTH,
        );
        apply.setKeyEquivalent(ns_string!("\r"));
        // Nothing differs from what is shown yet: nothing to set.
        apply.setEnabled(false);
        let cancel = button(
            tr!("Cancel"),
            sel!(voiceCancel:),
            ids::VOICE_CANCEL,
            WIDTH - MARGIN - 2.0 * BUTTON_WIDTH - 8.0,
            BUTTON_WIDTH,
        );
        cancel.setKeyEquivalent(ns_string!("\u{1b}"));
        let reset = button(
            tr!("Reset"),
            sel!(voiceReset:),
            ids::VOICE_RESET,
            MARGIN + WIDE_BUTTON_WIDTH + 8.0,
            BUTTON_WIDTH,
        );
        let fit = button(
            tr!("Fit From Font\u{2026}"),
            sel!(voiceFit:),
            ids::VOICE_FIT,
            MARGIN,
            WIDE_BUTTON_WIDTH,
        );

        if let Some(content) = window.contentView() {
            content.addSubview(&source_label);
            content.addSubview(&help);
            content.addSubview(&marks_label);
            content.addSubview(&teach);
            content.addSubview(&error);
            content.addSubview(&fit);
            content.addSubview(&reset);
            content.addSubview(&cancel);
            content.addSubview(&apply);
        }
        window.setInitialFirstResponder(Some(&fields[0]));

        VoiceSheet {
            window,
            fields,
            source: source_label,
            marks: marks_label,
            teach,
            can_teach: Rc::new(Cell::new(can_teach)),
            error,
            actions: [fit, reset, apply],
            shown: Rc::new(Cell::new(numbers_of(voice))),
            busy: Rc::new(Cell::new(false)),
        }
    }

    /// The five number fields, so the app can listen to what is typed in
    /// them.
    pub fn number_fields(&self) -> &[Retained<NSTextField>; 5] {
        &self.fields
    }

    /// Whether a field holds a number other than the one shown, or no
    /// number at all. In that case Set explains what a number must be.
    pub fn differs(&self) -> bool {
        let shown = self.shown.get();
        self.fields.iter().zip(shown).any(|(field, shown)| {
            field.stringValue().to_string().trim().parse::<f64>().ok() != Some(shown)
        })
    }

    /// Offer Set only while there is something to set. The sheet calls this
    /// when someone types in a field. For a value set from outside the field
    /// editor (accessibility, scripts), the app's tick calls it.
    pub fn follow_fields(&self) {
        self.actions[2].setEnabled(!self.busy.get() && self.differs());
    }

    fn row(
        mtm: MainThreadMarker,
        columns: crate::form::Columns,
        window: &NSWindow,
        y: f64,
        label: &str,
        value: &str,
        id: &str,
    ) -> Retained<NSTextField> {
        let caption = crate::form::caption(
            mtm,
            label,
            MARGIN,
            y,
            columns.label_width,
            NSTextAlignment::Right,
        );
        let field = NSTextField::textFieldWithString(&NSString::from_str(value), mtm);
        field.setFrame(NSRect::new(
            NSPoint::new(columns.field_x, y),
            NSSize::new(columns.field_width, ROW_HEIGHT),
        ));
        field.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
        field.setAccessibilityLabel(Some(&NSString::from_str(label.trim_end_matches(':'))));
        if let Some(content) = window.contentView() {
            content.addSubview(&caption);
            content.addSubview(&field);
        }
        field
    }

    /// The voice that the fields hold, or the reason they do not form one.
    pub fn voice(&self) -> Result<Voice, String> {
        let get = |f: &NSTextField| -> Result<f64, String> {
            f.stringValue()
                .to_string()
                .trim()
                .parse::<f64>()
                .map_err(|_| tr!("A number must be between 0 and 4.").to_owned())
        };
        Ok(Voice {
            capitals: get(&self.fields[0])?,
            capital_lower: get(&self.fields[1])?,
            lowercase: get(&self.fields[2])?,
            lower_capital: get(&self.fields[3])?,
            punctuation: get(&self.fields[4])?,
        })
    }

    /// Show a voice in the fields (after a fit) and where it came from.
    pub fn show_voice(&self, voice: &Voice, source: &str) {
        for (field, (_, value)) in self.fields.iter().zip(voice.numbers()) {
            field.setStringValue(&NSString::from_str(&format!("{value}")));
        }
        self.source.setStringValue(&NSString::from_str(source));
        self.shown.set(numbers_of(voice));
        self.follow_fields();
    }

    /// Show who kerned the hand pairs (after a teach, or after a change by
    /// another process). Offer Teach the Voice while a pair that an agent
    /// kerned is waiting.
    pub fn show_marks(&self, marks: &str, can_teach: bool) {
        self.marks.setStringValue(&NSString::from_str(marks));
        self.can_teach.set(can_teach);
        self.teach.setEnabled(can_teach && !self.busy.get());
    }

    /// Show in plain text what the sheet is doing, or that the work was
    /// called off. The text goes where a refusal would show.
    pub fn show_progress(&self, text: &str) {
        self.error
            .setTextColor(Some(&NSColor::secondaryLabelColor()));
        self.error.setStringValue(&NSString::from_str(text));
    }

    /// While a fit runs, Fit, Reset and Set are disabled, and Cancel calls
    /// the fit off. Afterwards Set is enabled only if a number differs from
    /// what is shown.
    pub fn set_busy(&self, busy: bool) {
        self.busy.set(busy);
        for button in &self.actions[..2] {
            button.setEnabled(!busy);
        }
        self.teach.setEnabled(!busy && self.can_teach.get());
        self.follow_fields();
    }

    /// Show why Set or Fit was refused, in the sheet.
    pub fn show_error(&self, text: &str) {
        self.error.setTextColor(Some(&NSColor::systemRedColor()));
        self.error.setStringValue(&NSString::from_str(text));
    }
}

/// A voice's five numbers in the order of the sheet's fields.
fn numbers_of(voice: &Voice) -> [f64; 5] {
    voice.numbers().map(|(_, value)| value)
}
