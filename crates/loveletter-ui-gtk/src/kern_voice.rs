//! The "Kerning Voice" dialog. For each kind of pair, it shows how much of the
//! measured kerning that kind gets in this font, and where those numbers come from.
//! It offers a fit from a reference font, and a reset. Below them, it shows who kerned
//! the hand pairs that the voice learns from. Teach the Voice takes the pairs that an
//! agent kerned, which wait for the person. The dialog does what
//! `loveletter kern voice show|set|fit|reset` and `kern marks [--teach]` do.

use loveletter_font::{BackgroundTask, Polled};
use loveletter_ui_text::tr;
use std::cell::RefCell;
use std::rc::Rc;

use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;
use loveletter_font::Voice;
use loveletter_ui_ids as ids;

use crate::app::Shell;
use crate::identifier::{identify, identify_named};

/// The largest width, in characters, that a wrapping line of the dialog requests.
/// Without this bound, a label requests the width of its whole text, and GTK
/// then measures the dialog shorter than it turns out.
const LINE_CHARS: i32 = 48;

fn number(v: f64) -> String {
    format!("{v}")
}

pub fn show(shell: Rc<Shell>) {
    let Some((voice, source)) = shell.voice_now() else {
        shell.set_status(tr!("Open or create a font first."));
        return;
    };
    let form = gtk::Grid::builder()
        .row_spacing(12)
        .column_spacing(8)
        .margin_start(20)
        .margin_end(20)
        .margin_top(20)
        .margin_bottom(20)
        .build();
    let rows = [
        (tr!("Capital pairs"), voice.capitals, ids::VOICE_CAPITALS),
        (
            tr!("Capital, then lowercase"),
            voice.capital_lower,
            ids::VOICE_CAPITAL_LOWER,
        ),
        (
            tr!("Lowercase pairs"),
            voice.lowercase,
            ids::VOICE_LOWERCASE,
        ),
        (
            tr!("Lowercase, then capital"),
            voice.lower_capital,
            ids::VOICE_LOWER_CAPITAL,
        ),
        (
            tr!("With punctuation"),
            voice.punctuation,
            ids::VOICE_PUNCTUATION,
        ),
    ];
    let mut index = 0;
    let fields = rows.map(|(label, value, id)| {
        let entry = row(&form, index, label, &number(value), id);
        index += 1;
        entry
    });
    let source_label = gtk::Label::builder()
        .label(&source)
        .wrap(true)
        .max_width_chars(LINE_CHARS)
        .xalign(0.0)
        .css_classes(vec!["dim-label"])
        .build();
    identify(&source_label, ids::VOICE_SOURCE);
    form.attach(&source_label, 1, 5, 2, 1);
    let help = gtk::Label::builder()
        .label(tr!(
            "Each number says how much of the measure's own kerning that kind of pair gets: 1 is the measure's own, 1.3 a third tighter, 0.7 a third looser, 0 none."
        ))
        .wrap(true)
        .max_width_chars(LINE_CHARS)
        .xalign(0.0)
        .css_classes(vec!["dim-label"])
        .build();
    form.attach(&help, 1, 6, 2, 1);
    let (marks, can_teach) = shell.voice_marks_now();
    let marks_label = gtk::Label::builder()
        .label(&marks)
        .wrap(true)
        .max_width_chars(LINE_CHARS)
        .xalign(0.0)
        .build();
    identify(&marks_label, ids::VOICE_MARKS);
    form.attach(&marks_label, 1, 7, 2, 1);
    let teach = button(tr!("Teach the Voice"), ids::VOICE_TEACH);
    teach.set_tooltip_text(Some(tr!(
        "Mark the pairs an agent kerned as yours, so the voice learns from them as from your own"
    )));
    teach.set_halign(gtk::Align::Start);
    // Enabled only while a pair that an agent kerned waits, since there is nothing else to teach.
    teach.set_sensitive(can_teach);
    form.attach(&teach, 1, 8, 2, 1);
    let error = gtk::Label::builder()
        .label("")
        .wrap(true)
        .max_width_chars(LINE_CHARS)
        .xalign(0.0)
        .css_classes(vec!["error"])
        .build();
    identify(&error, ids::VOICE_ERROR);
    form.attach(&error, 1, 9, 2, 1);

    let fit = button(tr!("Fit From Font\u{2026}"), ids::VOICE_FIT);
    let reset = button(tr!("Reset"), ids::VOICE_RESET);
    let cancel = button(tr!("Cancel"), ids::VOICE_CANCEL);
    let apply = button(tr!("Set"), ids::VOICE_APPLY);
    apply.add_css_class("suggested-action");
    // The fields show the numbers that the font's kerning uses. Those may be
    // fitted from its hand pairs rather than set on the font. Set is enabled once a
    // number differs from what is shown. So opening the dialog and
    // pressing Return never stores a fitted voice in the font.
    apply.set_sensitive(false);
    let shown: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(
        fields.iter().map(|f| f.text().to_string()).collect(),
    ));
    for field in &fields {
        let (fields, shown, apply) = (fields.clone(), shown.clone(), apply.clone());
        field.connect_changed(move |_| {
            let differs = fields
                .iter()
                .zip(shown.borrow().iter())
                .any(|(field, shown)| field.text().trim() != shown.as_str());
            apply.set_sensitive(differs);
        });
    }
    let buttons = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .halign(gtk::Align::End)
        .build();
    buttons.append(&fit);
    buttons.append(&reset);
    buttons.append(&cancel);
    buttons.append(&apply);
    form.attach(&buttons, 0, 10, 3, 1);

    let dialog = adw::Dialog::builder()
        .presentation_mode(adw::DialogPresentationMode::Floating)
        .title(tr!("Kerning Voice"))
        .content_width(520)
        .build();
    identify(&dialog, ids::VOICE_SHEET);
    // In a window that is too short for the whole form, the dialog scrolls rather
    // than spilling over its edge.
    let scrolled = gtk::ScrolledWindow::builder()
        .child(&form)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .propagate_natural_height(true)
        .build();
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&scrolled));
    dialog.set_child(Some(&toolbar));
    dialog.set_default_widget(Some(&apply));
    dialog.set_focus(Some(&fields[0]));

    let read = {
        let fields = fields.clone();
        move || -> Result<Voice, String> {
            let get = |e: &gtk::Entry| -> Result<f64, String> {
                e.text()
                    .trim()
                    .parse::<f64>()
                    .map_err(|_| tr!("A number must be between 0 and 4.").to_owned())
            };
            Ok(Voice {
                capitals: get(&fields[0])?,
                capital_lower: get(&fields[1])?,
                lowercase: get(&fields[2])?,
                lower_capital: get(&fields[3])?,
                punctuation: get(&fields[4])?,
            })
        }
    };

    let dialog_for_apply = dialog.clone();
    let shell_for_apply = shell.clone();
    let error_for_apply = error.clone();
    let read_for_apply = read.clone();
    apply.connect_clicked(move |_| match read_for_apply() {
        Ok(voice) => match shell_for_apply.set_voice(Some(voice)) {
            Ok(()) => {
                dialog_for_apply.close();
            }
            Err(text) => error_for_apply.set_label(&text),
        },
        Err(text) => error_for_apply.set_label(&text),
    });

    let dialog_for_reset = dialog.clone();
    let shell_for_reset = shell.clone();
    let error_for_reset = error.clone();
    reset.connect_clicked(move |_| match shell_for_reset.set_voice(None) {
        Ok(()) => {
            dialog_for_reset.close();
        }
        Err(text) => error_for_reset.set_label(&text),
    });

    // Teach the Voice: the agent's pairs become the person's pairs. The voice
    // learns from them, and the dialog shows the numbers that it learned.
    {
        let shell = shell.clone();
        let fields = fields.clone();
        let shown = shown.clone();
        let source_label = source_label.clone();
        let error = error.clone();
        teach.connect_clicked(move |button| match shell.teach_voice() {
            Ok(()) => {
                if let Some((voice, source)) = shell.voice_now() {
                    *shown.borrow_mut() = voice
                        .numbers()
                        .into_iter()
                        .map(|(_, value)| number(value))
                        .collect();
                    for (field, (_, value)) in fields.iter().zip(voice.numbers()) {
                        field.set_text(&number(value));
                    }
                    source_label.set_label(&source);
                }
                let (marks, can_teach) = shell.voice_marks_now();
                marks_label.set_label(&marks);
                button.set_sensitive(can_teach);
                say(&error, "", false);
            }
            Err(text) => say(&error, &text, true),
        });
    }

    // The fit runs off the main thread, and the dialog shows that it runs.
    // Fit waits, and Cancel stops the fit. A tick collects the voice and sets it.
    type Task = BackgroundTask<loveletter_font::Result<loveletter_font::VoiceFit>>;
    let task: Rc<RefCell<Option<Task>>> = Rc::new(RefCell::new(None));
    let window = shell.window.clone();
    let shell_for_fit = shell.clone();
    let task_for_fit = task.clone();
    let error_for_fit = error.clone();
    let fields_for_fit = fields.clone();
    let shown_for_fit = shown;
    fit.connect_clicked(move |button| {
        let picker = gtk::FileDialog::builder()
            .title(tr!("Choose a .ttf, .otf or .ttc file"))
            .build();
        let shell = shell_for_fit.clone();
        let fields = fields_for_fit.clone();
        let shown = shown_for_fit.clone();
        let source_label = source_label.clone();
        let error = error_for_fit.clone();
        let task = task_for_fit.clone();
        let button = button.clone();
        picker.open(Some(&window), gtk::gio::Cancellable::NONE, move |result| {
            let Ok(file) = result else { return };
            let Some(p) = file.path() else { return };
            let Some(font) = shell.font_now() else {
                say(&error, tr!("Open or create a font first."), true);
                return;
            };
            *task.borrow_mut() = Some(BackgroundTask::start(move |_| {
                loveletter_compile::voice_like_file(&p, 0, &font)
            }));
            say(&error, tr!("Fitting the voice\u{2026}"), false);
            button.set_sensitive(false);
            gtk::glib::timeout_add_local(std::time::Duration::from_millis(50), move || {
                let polled = match task.borrow().as_ref() {
                    Some(running) => running.poll(),
                    None => return gtk::glib::ControlFlow::Break,
                };
                let outcome = match polled {
                    Polled::Running => return gtk::glib::ControlFlow::Continue,
                    Polled::Done(outcome) => outcome,
                    Polled::Stopped => {
                        task.borrow_mut().take();
                        button.set_sensitive(true);
                        return gtk::glib::ControlFlow::Break;
                    }
                };
                task.borrow_mut().take();
                button.set_sensitive(true);
                let could_not = tr!("Could not fit the voice");
                match outcome
                    .map_err(|e| crate::app::plain_error(could_not, &e))
                    .and_then(|fit| shell.set_voice(Some(fit.voice)).map(|()| fit))
                {
                    Ok(fit) => {
                        // The fitted voice is set, so the fields now show it.
                        *shown.borrow_mut() = fit
                            .voice
                            .numbers()
                            .into_iter()
                            .map(|(_, value)| number(value))
                            .collect();
                        for (field, (_, value)) in fields.iter().zip(fit.voice.numbers()) {
                            field.set_text(&number(value));
                        }
                        if let Some((_, source)) = shell.voice_now() {
                            source_label.set_label(&source);
                        }
                        say(&error, "", false);
                    }
                    Err(text) => say(&error, &text, true),
                }
                gtk::glib::ControlFlow::Break
            });
        });
    });

    let dialog_for_cancel = dialog.clone();
    let error_for_cancel = error.clone();
    let fit_for_cancel = fit.clone();
    cancel.connect_clicked(move |_| {
        if let Some(running) = task.borrow_mut().take() {
            running.cancel();
            say(&error_for_cancel, tr!("Fit cancelled"), false);
            fit_for_cancel.set_sensitive(true);
            return;
        }
        dialog_for_cancel.close();
    });

    crate::app::present_named(&dialog, &shell.window);
}

fn row(form: &gtk::Grid, index: i32, label: &str, value: &str, id: &str) -> gtk::Entry {
    let caption = gtk::Label::builder().label(label).xalign(1.0).build();
    let entry = gtk::Entry::builder()
        .text(value)
        .hexpand(true)
        .activates_default(true)
        .build();
    identify_named(&entry, id, label);
    form.attach(&caption, 0, index, 1, 1);
    form.attach(&entry, 1, index, 2, 1);
    entry
}

fn button(title: &str, id: &str) -> gtk::Button {
    let button = gtk::Button::builder().label(title).build();
    identify(&button, id);
    button
}

/// Show a message in the dialog's message line: a refusal in the error
/// colour, progress in plain text.
fn say(label: &gtk::Label, text: &str, error: bool) {
    if error {
        label.add_css_class("error");
    } else {
        label.remove_css_class("error");
    }
    label.set_label(text);
}
