//! The "Kerning Check" sheet: the pairs most worth a look, one at a time,
//! most telling first. These are the pairs that `loveletter kern check`
//! lists. The sheet draws the pair, and the words that contain it, in the
//! font with the kern being tried. Accept sets that kern by hand on the
//! sides that the look names, as `loveletter kern set` does, and the next
//! look follows.

use loveletter_font::{CheckPair, TextPairs};
use loveletter_render::Scene;
use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSBackingStoreType, NSButton, NSColor, NSControlStateValueOff,
    NSControlStateValueOn, NSEvent, NSEventModifierFlags, NSResponder, NSTextAlignment,
    NSTextField, NSView, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{MainThreadMarker, NSPoint, NSRect, NSSize, NSString, ns_string};

use crate::preview::PreviewView;

const WIDTH: f64 = 640.0;
const HEIGHT: f64 = 600.0;
const MARGIN: f64 = 20.0;
const TEXT_WIDTH: f64 = WIDTH - 2.0 * MARGIN;
const LINE_HEIGHT: f64 = 17.0;
const ROW_HEIGHT: f64 = 22.0;
const ROW_GAP: f64 = 10.0;
/// The canvases: the pair on the left, and the words that contain it
/// beside it.
const CANVAS_HEIGHT: f64 = 120.0;
const PAIR_WIDTH: f64 = 170.0;
const BUTTON_WIDTH: f64 = 90.0;
const BUTTON_HEIGHT: f64 = 32.0;
/// The Left and Right arrow keys, as the key codes a key-down event carries.
const LEFT_ARROW_KEY: u16 = 123;
const RIGHT_ARROW_KEY: u16 = 124;
/// The virtual key code of Tab.
const TAB_KEY: u16 = 48;

/// What the arrow keys do. The callback receives the step, in font units,
/// by which to move the kern being tried.
pub type OnArrow = Box<dyn Fn(f64)>;

pub struct LookKeysIvars {
    on_arrow: OnArrow,
}

// The callback is a closure, which is not `Debug`, so the derive would fail.
impl std::fmt::Debug for LookKeysIvars {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LookKeysIvars").finish_non_exhaustive()
    }
}

define_class!(
    // SAFETY: NSView has no subclassing requirements beyond calling the
    // designated initialiser, which `new` does; no Drop impl.
    #[unsafe(super = NSView)]
    #[thread_kind = MainThreadOnly]
    #[ivars = LookKeysIvars]
    #[derive(Debug)]
    /// The sheet's content view. It holds the keyboard focus until a control
    /// takes it, and every key that a control passes up comes through it.
    /// Left and Right move the kern being tried, as Tighter and Looser do. A
    /// number being typed keeps its arrows, because the field's editor takes
    /// them for its caret before they get here.
    struct LookKeys;

    impl LookKeys {
        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            true
        }

        // The view starts with the focus, and Tab leaves it for the
        // controls. It is no stop of Tab itself: it is no control, a screen
        // reader has nothing to read for it, and the focus on it showed
        // nowhere.
        #[unsafe(method(canBecomeKeyView))]
        fn can_become_key_view(&self) -> bool {
            false
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            let chord = event.modifierFlags().intersects(
                NSEventModifierFlags::Command
                    | NSEventModifierFlags::Control
                    | NSEventModifierFlags::Option,
            );
            match event.keyCode() {
                LEFT_ARROW_KEY if !chord => (self.ivars().on_arrow)(-ids::KERNING_CHECK_STEP),
                RIGHT_ARROW_KEY if !chord => (self.ivars().on_arrow)(ids::KERNING_CHECK_STEP),
                // The view holds the focus and is no control, so Tab must
                // take the focus from it to the first control, and Shift
                // with Tab to the last: left to the window, the key moved
                // nothing, and the sheet's controls were out of reach of
                // the keyboard.
                TAB_KEY if !chord => {
                    let back = event
                        .modifierFlags()
                        .contains(NSEventModifierFlags::Shift);
                    self.focus_a_control(back);
                }
                _ => {
                    // SAFETY: forwarding an unhandled key to the superclass
                    // is the documented contract; Return and Escape reach
                    // the window's buttons this way.
                    let _: () = unsafe { msg_send![super(self), keyDown: event] };
                }
            }
        }
    }
);

impl LookKeys {
    /// Give the focus to the control that follows this view in the window's
    /// order of key views, or precedes it when `back`. When the window names
    /// none, take the first of this view's own controls that takes the
    /// keyboard, or the last.
    fn focus_a_control(&self, back: bool) {
        let Some(window) = self.window() else {
            return;
        };
        if back {
            window.selectKeyViewPrecedingView(self);
        } else {
            window.selectKeyViewFollowingView(self);
        }
        let this: &NSResponder = self;
        let moved = window
            .firstResponder()
            .is_none_or(|holder| !std::ptr::eq(&raw const *holder, &raw const *this));
        if moved {
            return;
        }
        let controls = self.subviews();
        let mut takers = controls.iter().filter(|view| view.canBecomeKeyView());
        let taker = if back { takers.last() } else { takers.next() };
        if let Some(view) = taker {
            window.makeFirstResponder(Some(&view));
        }
    }

    fn new(mtm: MainThreadMarker, frame: NSRect, on_arrow: OnArrow) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(LookKeysIvars { on_arrow });
        // SAFETY: `initWithFrame:` is NSView's designated initialiser.
        unsafe { msg_send![super(this), initWithFrame: frame] }
    }
}

/// The sheet window and the controls the app reads back from it.
#[derive(Debug, Clone)]
pub struct KerningCheckSheet {
    pub window: Retained<NSWindow>,
    pair: Retained<PreviewView>,
    words: Retained<PreviewView>,
    /// The two glyphs by name: two letters of different scripts can look
    /// alike.
    names: Retained<NSTextField>,
    value: Retained<NSTextField>,
    measured: Retained<NSTextField>,
    alike: Retained<NSTextField>,
    this_pair_only: Retained<NSButton>,
    progress: Retained<NSTextField>,
    voice: Retained<NSTextField>,
    state: Retained<NSTextField>,
    empty: Retained<NSTextField>,
    error: Retained<NSTextField>,
    /// The hand pairs that this style's ink runs together, and the button
    /// that hands them back: hidden while there are none.
    collisions: Retained<NSTextField>,
    hand_back: Retained<NSButton>,
    /// The views that show a look: hidden while there is none.
    look: Vec<Retained<NSView>>,
    /// Tighter, Looser, Accept and Skip: off while there is no look.
    actions: [Retained<NSButton>; 4],
}

impl KerningCheckSheet {
    /// Build the sheet. Buttons send their actions to `target`, which must
    /// respond to `kerningCheckTighter:`, `kerningCheckLooser:`,
    /// `kerningCheckThisPairOnly:`, `kerningCheckAccept:`,
    /// `kerningCheckSkip:`, `kerningCheckHandBack:` and `kerningCheckDone:`.
    /// `on_arrow` is what the Left and Right arrow keys do while no number
    /// is being typed.
    pub fn new(mtm: MainThreadMarker, target: &AnyObject, on_arrow: OnArrow) -> Self {
        // The caption column fits the captions in the current language.
        let columns =
            crate::form::Columns::fit(mtm, WIDTH, MARGIN, &[tr!("Kern:"), tr!("Pair:")], 60.0);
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
        window.setTitle(&NSString::from_str(tr!("Kerning Check")));
        window.setAccessibilityIdentifier(Some(&NSString::from_str(ids::KERNING_CHECK_SHEET)));
        let content = LookKeys::new(
            mtm,
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(WIDTH, HEIGHT)),
            on_arrow,
        );
        window.setContentView(Some(&content));

        // A line of text that the sheet fills in: read as it stands.
        let line = |id: &str, y: f64, lines: f64, secondary: bool| {
            let label = NSTextField::wrappingLabelWithString(ns_string!(""), mtm);
            label.setFrame(NSRect::new(
                NSPoint::new(MARGIN, y),
                NSSize::new(TEXT_WIDTH, lines * LINE_HEIGHT),
            ));
            if secondary {
                label.setTextColor(Some(&NSColor::secondaryLabelColor()));
            }
            label.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
            label
        };
        // SAFETY: every selector is implemented by the target, which outlives the sheet.
        let button =
            |title: &str, id: &str, action: objc2::runtime::Sel, x: f64, y: f64, width: f64| {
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

        // What to do, in one line, before the look itself.
        let hint_y = HEIGHT - MARGIN - 2.0 * LINE_HEIGHT;
        let hint = NSTextField::wrappingLabelWithString(
            &NSString::from_str(ids::kerning_check_hint()),
            mtm,
        );
        hint.setFrame(NSRect::new(
            NSPoint::new(MARGIN, hint_y),
            NSSize::new(TEXT_WIDTH, 2.0 * LINE_HEIGHT),
        ));
        hint.setTextColor(Some(&NSColor::secondaryLabelColor()));

        // The look: the pair, and the words that contain it, in the font.
        let canvas_y = hint_y - ROW_GAP - CANVAS_HEIGHT;
        let pair = PreviewView::named(
            mtm,
            NSRect::new(
                NSPoint::new(MARGIN, canvas_y),
                NSSize::new(PAIR_WIDTH, CANVAS_HEIGHT),
            ),
            ids::KERNING_CHECK_PAIR,
            tr!("Pair:").trim_end_matches([':', '\u{ff1a}']),
        );
        let words = PreviewView::named(
            mtm,
            NSRect::new(
                NSPoint::new(MARGIN + PAIR_WIDTH + 12.0, canvas_y),
                NSSize::new(TEXT_WIDTH - PAIR_WIDTH - 12.0, CANVAS_HEIGHT),
            ),
            ids::KERNING_CHECK_WORDS,
            tr!("Preview"),
        );
        // Shown in place of the look when there is none.
        let empty = line(ids::KERNING_CHECK_EMPTY, canvas_y, 3.0, false);
        empty.setFrame(NSRect::new(
            NSPoint::new(MARGIN, canvas_y + CANVAS_HEIGHT - 3.0 * LINE_HEIGHT),
            NSSize::new(TEXT_WIDTH, 3.0 * LINE_HEIGHT),
        ));
        empty.setHidden(true);

        // The glyphs by name, under the pair that they draw.
        let names_y = canvas_y - 2.0 - LINE_HEIGHT;
        let names = NSTextField::labelWithString(ns_string!(""), mtm);
        names.setFrame(NSRect::new(
            NSPoint::new(MARGIN, names_y),
            NSSize::new(TEXT_WIDTH, LINE_HEIGHT),
        ));
        names.setTextColor(Some(&NSColor::secondaryLabelColor()));

        // The kern being tried, and the two buttons that move it.
        let value_y = names_y - ROW_GAP - ROW_HEIGHT;
        let value_caption = crate::form::caption(
            mtm,
            tr!("Kern:"),
            MARGIN,
            value_y,
            label_width,
            NSTextAlignment::Right,
        );
        let value = NSTextField::textFieldWithString(ns_string!(""), mtm);
        value.setFrame(NSRect::new(
            NSPoint::new(field_x, value_y),
            NSSize::new(field_width, ROW_HEIGHT),
        ));
        value.setAccessibilityIdentifier(Some(&NSString::from_str(ids::KERNING_CHECK_VALUE)));
        value.setAccessibilityLabel(Some(&NSString::from_str(tr!("Kern value"))));
        let tighter = button(
            tr!("Tighter"),
            ids::KERNING_CHECK_TIGHTER,
            sel!(kerningCheckTighter:),
            field_x + field_width + 12.0,
            value_y - 5.0,
            BUTTON_WIDTH,
        );
        let looser = button(
            tr!("Looser"),
            ids::KERNING_CHECK_LOOSER,
            sel!(kerningCheckLooser:),
            field_x + field_width + 12.0 + BUTTON_WIDTH + 8.0,
            value_y - 5.0,
            BUTTON_WIDTH,
        );
        // The arrow keys do the same through the content view's `keyDown:`,
        // not as key equivalents of these two: AppKit may try a key
        // equivalent before the key reaches a field being typed in, and a
        // number being typed must keep its arrows for the caret.

        // What the measure gives, and what else the answer sets.
        let measured_y = value_y - ROW_GAP - LINE_HEIGHT;
        let measured = line(ids::KERNING_CHECK_MEASURED, measured_y, 1.0, false);
        let alike_y = measured_y - 4.0 - 2.0 * LINE_HEIGHT;
        let alike = line(ids::KERNING_CHECK_ALIKE, alike_y, 2.0, false);
        let only_y = alike_y - 6.0 - ROW_HEIGHT;
        // SAFETY: the selector is implemented by `target`, which outlives the sheet.
        let this_pair_only = unsafe {
            NSButton::checkboxWithTitle_target_action(
                &NSString::from_str(tr!("This pair only")),
                Some(target),
                Some(sel!(kerningCheckThisPairOnly:)),
                mtm,
            )
        };
        this_pair_only.setFrame(NSRect::new(
            NSPoint::new(MARGIN, only_y),
            NSSize::new(TEXT_WIDTH, ROW_HEIGHT),
        ));
        this_pair_only.setAccessibilityIdentifier(Some(&NSString::from_str(
            ids::KERNING_CHECK_THIS_PAIR_ONLY,
        )));

        // How far the checking has come, in what voice, and whether the
        // rest of the font moves with an answer.
        let progress_y = only_y - ROW_GAP - 4.0 - LINE_HEIGHT;
        let progress = line(ids::KERNING_CHECK_PROGRESS, progress_y, 1.0, true);
        let voice_y = progress_y - 4.0 - LINE_HEIGHT;
        let voice = line(ids::KERNING_CHECK_VOICE, voice_y, 1.0, true);
        // Three lines: when the table waits, these lines explain why and what
        // to do.
        let state_y = voice_y - 4.0 - 3.0 * LINE_HEIGHT;
        let state = line(ids::KERNING_CHECK_STATE, state_y, 3.0, true);

        // Hand pairs that this style's ink runs together: two lines.
        let collisions_y = state_y - ROW_GAP - 2.0 * LINE_HEIGHT;
        let collisions = line(ids::KERNING_CHECK_COLLISIONS, collisions_y, 2.0, false);
        collisions.setTextColor(Some(&NSColor::systemOrangeColor()));

        // Refusals in plain words, then Done, Hand Back, Skip and Accept.
        let buttons_top = MARGIN - 6.0 + BUTTON_HEIGHT;
        let error = line(ids::KERNING_CHECK_ERROR, buttons_top + 4.0, 1.0, false);
        error.setFrame(NSRect::new(
            NSPoint::new(MARGIN, buttons_top + 4.0),
            NSSize::new(
                TEXT_WIDTH,
                (collisions_y - 4.0 - buttons_top - 4.0).max(LINE_HEIGHT),
            ),
        ));
        error.setTextColor(Some(&NSColor::systemRedColor()));

        let accept = button(
            tr!("Accept"),
            ids::KERNING_CHECK_ACCEPT,
            sel!(kerningCheckAccept:),
            WIDTH - MARGIN - BUTTON_WIDTH,
            MARGIN - 6.0,
            BUTTON_WIDTH,
        );
        accept.setKeyEquivalent(ns_string!("\r"));
        let skip = button(
            tr!("Skip"),
            ids::KERNING_CHECK_SKIP,
            sel!(kerningCheckSkip:),
            WIDTH - MARGIN - 2.0 * BUTTON_WIDTH - 8.0,
            MARGIN - 6.0,
            BUTTON_WIDTH,
        );
        // Done ends the sitting; the answers given are already in the font.
        let done = button(
            tr!("Done"),
            ids::KERNING_CHECK_DONE,
            sel!(kerningCheckDone:),
            MARGIN,
            MARGIN - 6.0,
            BUTTON_WIDTH,
        );
        done.setKeyEquivalent(ns_string!("\u{1b}"));
        let hand_back = button(
            tr!("Hand Back Colliding Pairs"),
            ids::KERNING_CHECK_HAND_BACK,
            sel!(kerningCheckHandBack:),
            MARGIN + BUTTON_WIDTH + 8.0,
            MARGIN - 6.0,
            WIDTH - 2.0 * MARGIN - 4.0 * BUTTON_WIDTH - 3.0 * 8.0 + BUTTON_WIDTH,
        );
        hand_back.setToolTip(Some(&NSString::from_str(tr!(
            "Clear the hand values of these pairs so the measure kerns them, in one undo step"
        ))));
        hand_back.setHidden(true);

        content.addSubview(&hint);
        content.addSubview(&pair);
        content.addSubview(&words);
        content.addSubview(&empty);
        content.addSubview(&names);
        content.addSubview(&value_caption);
        content.addSubview(&value);
        for b in [&tighter, &looser] {
            content.addSubview(b);
        }
        for label in [&measured, &alike] {
            content.addSubview(label);
        }
        content.addSubview(&this_pair_only);
        for label in [&progress, &voice, &state, &collisions, &error] {
            content.addSubview(label);
        }
        for b in [&done, &hand_back, &skip, &accept] {
            content.addSubview(b);
        }

        // Not the number field. With the keyboard focus anywhere else, the
        // arrow keys move the kern: the hand stays on the keys while the eye
        // is on the words. Return still accepts and Escape still closes. Tab
        // goes on to the field and, with full keyboard access, to every
        // control in reading order. Naming a first responder would otherwise
        // leave the window without a key view loop.
        window.setInitialFirstResponder(Some(&content));
        window.recalculateKeyViewLoop();

        let look: Vec<Retained<NSView>> = vec![
            Retained::into_super(pair.clone()),
            Retained::into_super(words.clone()),
            Retained::into_super(Retained::into_super(names.clone())),
            Retained::into_super(Retained::into_super(value_caption)),
            Retained::into_super(Retained::into_super(value.clone())),
            Retained::into_super(Retained::into_super(measured.clone())),
            Retained::into_super(Retained::into_super(alike.clone())),
            Retained::into_super(Retained::into_super(this_pair_only.clone())),
        ];
        KerningCheckSheet {
            window,
            pair,
            words,
            names,
            value,
            measured,
            alike,
            this_pair_only,
            progress,
            voice,
            state,
            empty,
            error,
            collisions,
            hand_back,
            look,
            actions: [tighter, looser, accept, skip],
        }
    }

    /// The number field, so the app can listen to what is typed in it.
    pub fn value_field(&self) -> &NSTextField {
        &self.value
    }

    /// The kern being tried, as typed.
    pub fn value_text(&self) -> String {
        self.value.stringValue().to_string()
    }

    pub fn set_value_text(&self, text: &str) {
        self.value.setStringValue(&NSString::from_str(text));
    }

    /// Whether the answer is set on the two glyphs, not on their sides.
    pub fn this_pair_only(&self) -> bool {
        self.this_pair_only.state() == NSControlStateValueOn
    }

    /// Show a look: its lines, the number field at the kern that text shows
    /// for the pair now, and the check box reset to "every pair that reads
    /// alike", where each look starts. [`KerningCheckSheet::draw`] draws the
    /// canvases.
    pub fn show_look(&self, look: &CheckPair, kerned: bool) {
        self.this_pair_only.setState(NSControlStateValueOff);
        // In a font with no classes yet the sides are the pair itself.
        self.this_pair_only
            .setEnabled(look.answer.left != look.left || look.answer.right != look.right);
        self.names.setStringValue(&NSString::from_str(&format!(
            "{} \u{b7} {}",
            look.left, look.right
        )));
        self.set_value_text(&crate::app::trim_number(look.kern));
        self.measured
            .setStringValue(&NSString::from_str(&ids::kerning_check_measured_line(look)));
        self.show_alike(look, kerned);
        self.empty.setHidden(true);
        for view in &self.look {
            view.setHidden(false);
        }
        for button in &self.actions {
            button.setEnabled(true);
        }
    }

    /// What else the answer sets, according to the check box.
    pub fn show_alike(&self, look: &CheckPair, kerned: bool) {
        let text = if self.this_pair_only() {
            ids::kerning_check_this_pair_line()
        } else {
            ids::kerning_check_alike_line(look, kerned)
        };
        self.alike.setStringValue(&NSString::from_str(&text));
    }

    /// No look to show: `text` stands where the look would, and there is
    /// nothing to move, accept or skip.
    pub fn show_nothing(&self, text: &str) {
        for view in &self.look {
            view.setHidden(true);
        }
        for button in &self.actions {
            button.setEnabled(false);
        }
        self.pair.show(None, "");
        self.words.show(None, "");
        self.empty.setStringValue(&NSString::from_str(text));
        self.empty.setHidden(text.is_empty());
    }

    /// The pair and its words as the font sets them with the kern being
    /// tried. Each canvas's accessible value is its text.
    pub fn draw(&self, look: &CheckPair, pair: Option<Scene>, words: Option<Scene>) {
        self.pair.show(pair, &look.text);
        self.words
            .show(words, &ids::kerning_check_words_value(look));
    }

    /// How far the checking has come, the voice that the answers have taught,
    /// and whether the rest of the font moves with an answer.
    pub fn show_standing(&self, progress: &str, voice: &str, state: &str) {
        self.progress.setStringValue(&NSString::from_str(progress));
        self.voice.setStringValue(&NSString::from_str(voice));
        self.state.setStringValue(&NSString::from_str(state));
    }

    /// The hand pairs that this style's ink runs together, as
    /// [`ids::kerning_check_collisions_line`] words them. Hand Back is shown
    /// only while there are some.
    pub fn show_collisions(&self, text: &str) {
        self.collisions.setStringValue(&NSString::from_str(text));
        self.hand_back.setHidden(text.is_empty());
    }

    /// Show why an answer was refused, in the sheet.
    pub fn show_error(&self, text: &str) {
        self.error.setStringValue(&NSString::from_str(text));
    }
}

/// One sitting of the Kerning Check: the sheet and what it is showing.
#[derive(Debug)]
pub struct KerningCheckSitting {
    pub sheet: KerningCheckSheet,
    /// The word lists as the font sets them, read once when the sheet
    /// opens: they do not change while a font is being checked.
    pub texts: Vec<TextPairs>,
    /// The look on show, and whether the font has automatic kerning yet
    /// (without it an answer reaches its own pair only).
    pub look: Option<CheckPair>,
    pub kerned: bool,
    /// Looks passed over with Skip, by the sides that their answer is set
    /// on. They stay away until the sheet is closed.
    pub skipped: Vec<(String, String)>,
    /// The number field's text as the look was last drawn with it, so a
    /// value set from outside the field editor is noticed and drawn.
    pub drawn: String,
}

impl KerningCheckSitting {
    /// The sides the answer goes on: the look's sides, or its two glyphs
    /// for "This pair only".
    pub fn sides(&self, look: &CheckPair) -> (String, String) {
        if self.sheet.this_pair_only() {
            (look.left.clone(), look.right.clone())
        } else {
            (look.answer.left.clone(), look.answer.right.clone())
        }
    }
}

/// A number as `kern set` takes it.
pub fn kern_number(text: &str) -> Option<f64> {
    text.trim().parse::<f64>().ok().filter(|v| v.is_finite())
}
