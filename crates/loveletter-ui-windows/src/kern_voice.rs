//! The Kerning Voice sheet. For each kind of pair, it shows how much of the
//! measured kerning that kind gets in this font, and where those numbers
//! come from. It offers a fit from a reference font, and a reset. Below
//! them, it shows who kerned the hand pairs that the voice learns from.
//! Teach the Voice takes the pairs that an agent kerned, which wait for the
//! person. The sheet does what `loveletter kern voice show|set|fit|reset`
//! and `kern marks [--teach]` do.

use std::cell::RefCell;
use std::rc::Rc;

use loveletter_font::{Op, Voice};
use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;

use crate::panel::{Action, Open, Panel, Part};
use crate::shell::{ACTOR, Shell, plain_error};

/// The rows of the sheet, in their order: five numbers, then the lines.
const SOURCE: usize = 5;
const MARKS: usize = 7;

/// The buttons, in the Windows order: Set first.
const SET: usize = 0;
const FIT: usize = 1;
const RESET: usize = 2;
const TEACH: usize = 3;

fn number(v: f64) -> String {
    format!("{v}")
}

/// The voice that the font's kerning uses, and where it comes from.
fn voice_now(shell: &Shell) -> Option<(Voice, String)> {
    shell.of_font(|font| {
        let (voice, source) = loveletter_font::effective_voice(font).unwrap_or((
            font.voice.unwrap_or_default(),
            loveletter_font::VoiceSource::Plain,
        ));
        (voice, ids::voice_line(source))
    })
}

/// Who kerned the hand pairs, as `kern marks` lists them, and whether a
/// pair that an agent kerned waits for the person.
fn marks_now(shell: &Shell) -> (String, bool) {
    shell
        .of_font(|font| {
            let marks = loveletter_font::kern_marks::kern_marks(font);
            (ids::voice_marks_line(&marks), marks.kept_apart > 0)
        })
        .unwrap_or_default()
}

/// What the sheet shows and remembers between presses.
struct Shown {
    /// The numbers as the fields showed them last, from the font. Set is
    /// offered once a field differs, so that opening the sheet and
    /// pressing Set never stores a fitted voice in the font.
    numbers: RefCell<Vec<String>>,
    /// Set while a fit runs.
    fitting: std::cell::Cell<bool>,
}

/// Show the font's voice in the fields and lines.
fn fill(shell: &Shell, open: &Open, shown: &Shown) {
    if let Some((voice, source)) = voice_now(shell) {
        let numbers: Vec<String> = voice
            .numbers()
            .into_iter()
            .map(|(_, value)| number(value))
            .collect();
        for (i, text) in numbers.iter().enumerate() {
            open.set_field(i, text);
        }
        *shown.numbers.borrow_mut() = numbers;
        open.set_text(SOURCE, &source);
    }
    let (marks, can_teach) = marks_now(shell);
    open.set_text(MARKS, &marks);
    open.offer(TEACH, can_teach);
    open.offer(SET, false);
}

fn read(open: &Open) -> Result<Voice, String> {
    let get = |part: usize| -> Result<f64, String> {
        open.text(part)
            .trim()
            .parse::<f64>()
            .map_err(|_| tr!("A number must be between 0 and 4.").to_owned())
    };
    Ok(Voice {
        capitals: get(0)?,
        capital_lower: get(1)?,
        lowercase: get(2)?,
        lower_capital: get(3)?,
        punctuation: get(4)?,
    })
}

/// `kern voice set` or, with `None`, `kern voice reset`.
pub fn set_voice(shell: &Shell, voice: Option<Voice>) -> Result<(), String> {
    let failed = tr!("Could not set the voice");
    if let Some(v) = &voice {
        v.validate().map_err(|e| plain_error(failed, &e))?;
    }
    shell.op_execute(Op::SetVoice { voice }, failed)
}

/// Fit From Font…: choose a font file, fit the voice from its kerning off
/// the main thread, and set it.
fn fit(shell: &Shell, open: &Rc<Open>, shown: &Rc<Shown>) {
    if shown.fitting.get() {
        return;
    }
    let (open, shown) = (open.clone(), shown.clone());
    shell.pick_file(move |path| {
        let Some(shell) = Shell::current() else {
            return;
        };
        let Some(font) = shell.of_font(Clone::clone) else {
            return open.say(tr!("Open or create a font first."));
        };
        shown.fitting.set(true);
        open.offer(FIT, false);
        open.say(tr!("Fitting the voice\u{2026}"));
        crate::long_work::off_main(
            &shell,
            move || loveletter_compile::voice_like_file(&path, 0, &font),
            move |shell, outcome| {
                shown.fitting.set(false);
                // Cancel closed the sheet while the fit ran: the fit is
                // dropped, as Cancel stops it in the other apps.
                if !open.is_open() {
                    return;
                }
                open.offer(FIT, true);
                let fitted = outcome
                    .map_err(|e| plain_error(tr!("Could not fit the voice"), &e))
                    .and_then(|fit| set_voice(shell, Some(fit.voice)));
                match fitted {
                    Ok(()) => {
                        fill(shell, &open, &shown);
                        open.say("");
                    }
                    Err(words) => open.say(&words),
                }
            },
        );
    });
}

/// Font › Kerning Voice…
pub fn show() {
    let Some(shell) = Shell::current() else {
        return;
    };
    if !shell.has_font() {
        return;
    }
    let number_field = |caption: &str, id: &'static str| Part::Field {
        caption: caption.to_owned(),
        id,
        start: String::new(),
        placeholder: String::new(),
        help: String::new(),
    };
    let action = |id: &'static str, caption: &str, help: &str| Action {
        id,
        caption: caption.to_owned(),
        help: help.to_owned(),
    };
    let panel = Panel {
        sheet_id: ids::VOICE_SHEET,
        title: tr!("Kerning Voice").to_owned(),
        parts: vec![
            number_field(tr!("Capital pairs"), ids::VOICE_CAPITALS),
            number_field(tr!("Capital, then lowercase"), ids::VOICE_CAPITAL_LOWER),
            number_field(tr!("Lowercase pairs"), ids::VOICE_LOWERCASE),
            number_field(tr!("Lowercase, then capital"), ids::VOICE_LOWER_CAPITAL),
            number_field(tr!("With punctuation"), ids::VOICE_PUNCTUATION),
            Part::Text {
                caption: String::new(),
                id: ids::VOICE_SOURCE,
            },
            Part::Text {
                caption: tr!(
                    "Each number says how much of the measure's own kerning that kind of pair gets: 1 is the measure's own, 1.3 a third tighter, 0.7 a third looser, 0 none."
                )
                .to_owned(),
                id: "",
            },
            Part::Text {
                caption: String::new(),
                id: ids::VOICE_MARKS,
            },
        ],
        error_id: ids::VOICE_ERROR,
        actions: vec![
            action(ids::VOICE_APPLY, tr!("Set"), ""),
            action(ids::VOICE_FIT, tr!("Fit From Font\u{2026}"), ""),
            action(ids::VOICE_RESET, tr!("Reset"), ""),
            action(
                ids::VOICE_TEACH,
                tr!("Teach the Voice"),
                tr!("Mark the pairs an agent kerned as yours, so the voice learns from them as from your own"),
            ),
        ],
        close_id: ids::VOICE_CANCEL,
        close_caption: tr!("Cancel").to_owned(),
    };
    let shown = Rc::new(Shown {
        numbers: RefCell::new(Vec::new()),
        fitting: std::cell::Cell::new(false),
    });
    let (at_start, on_change, on_press) = (shown.clone(), shown.clone(), shown);
    let made = crate::panel::show(
        &shell,
        panel,
        move |shell, open| fill(shell, open, &at_start),
        // Set is offered once a number differs from what the font uses.
        move |_, open, part| {
            if part < SOURCE {
                let differs = on_change
                    .numbers
                    .borrow()
                    .iter()
                    .enumerate()
                    .any(|(i, shown)| open.text(i).trim() != shown.as_str());
                open.offer(SET, differs);
            }
        },
        move |shell, open, pressed| match pressed {
            SET => match read(open).and_then(|voice| set_voice(shell, Some(voice))) {
                Ok(()) => open.close(),
                Err(words) => open.say(&words),
            },
            RESET => match set_voice(shell, None) {
                Ok(()) => open.close(),
                Err(words) => open.say(&words),
            },
            TEACH => {
                let failed = tr!("Could not teach the voice");
                let taught = match shell
                    .of_font(|font| loveletter_font::kern_marks::teach_all_op(font, ACTOR))
                {
                    Some(Ok(Some(op))) => shell.op_execute(op, failed),
                    Some(Ok(None)) | None => Ok(()),
                    Some(Err(e)) => Err(plain_error(failed, &e)),
                };
                match taught {
                    // The voice learns from the pairs, and the sheet shows
                    // the numbers that it learned.
                    Ok(()) => {
                        fill(shell, open, &on_press);
                        open.say("");
                    }
                    Err(words) => open.say(&words),
                }
            }
            FIT => fit(shell, open, &on_press),
            _ => {}
        },
    );
    if let Err(e) = made {
        crate::log::line(&format!("the Kerning Voice sheet could not be shown: {e}"));
    }
}
