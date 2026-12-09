//! Font › Join Letters: what `font join on` or `font join off` does, as one
//! undo step. Computing the forms takes seconds (and as long again in each
//! other style of the family), so a session of its own does it off the
//! main thread, while a dialog says what it does and offers Cancel. The
//! window follows the write, and Undo takes it back.
//!
//! Before the letters join, a dialog says how ready they are (`font join
//! readiness`) and offers Convert to Cursive (`font join convert`). On a
//! font whose joined forms an older Loveletter drew, or that has forms a
//! person drew by hand, unticking would set the letters apart where the
//! person most likely wants them drawn again, so the app asks which.

use std::cell::RefCell;
use std::rc::Rc;

use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;
use windows_core::*;

use crate::ask::Answer;
use crate::bindings::*;
use crate::identify::{identify, identify_named};
use crate::long_work::{End, Kind, Work};
use crate::shell::{Shell, plain_error};

thread_local! {
    /// The readiness dialog while it is up.
    static READINESS: RefCell<Option<Readiness>> = const { RefCell::new(None) };
    /// Set by Join: the letters join once the readiness dialog has closed,
    /// since Windows shows one dialog at a time.
    static JOIN_ONCE_CLOSED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The readiness dialog's parts that change.
struct Readiness {
    dialog: ContentDialog,
    score: TextBlock,
    prediction: TextBlock,
    letters: TextBlock,
    convert: Button,
}

impl Readiness {
    /// Show how many ends plug in, what joining would come to, and the ends
    /// that do not plug in. Convert is offered while any end does not.
    fn show(&self, readiness: &loveletter_font::join_readiness::Readiness) {
        let _ = self.score.SetText(&ids::readiness_line(
            readiness.ends_ready,
            readiness.ends,
            readiness.score,
        ));
        let quality = serde_json::to_value(readiness.prediction.quality)
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_default();
        let _ = self
            .prediction
            .SetText(&ids::readiness_prediction_line(&quality));
        let ends: Vec<(String, String)> = readiness
            .not_ready
            .iter()
            .map(|n| (n.letter.clone(), n.reason.clone()))
            .collect();
        let _ = self.letters.SetText(&ids::not_ready_lines(&ends, 8));
        let _ = self
            .convert
            .cast::<IControl>()
            .and_then(|c| c.SetIsEnabled(!readiness.not_ready.is_empty()));
    }
}

/// Font › Join Letters, ticked (`on`) or unticked.
pub fn set_joining(on: bool) {
    let Some(shell) = Shell::current() else {
        return;
    };
    let busy = shell.job_runs(ids::JOIN_LETTERS_SHEET) || READINESS.with(|r| r.borrow().is_some());
    if busy || shell.of_font(loveletter_font::cursive::is_joined) != Some(!on) {
        // The item follows the font again.
        shell.refresh();
        return;
    }
    if !on {
        let Some((stale, by_hand)) = shell.of_font(|f| {
            (
                loveletter_font::JoinState::of(f).stale(),
                loveletter_font::cursive::forms_kept_by_hand(f).len(),
            )
        }) else {
            return;
        };
        if stale {
            ask_about_stale_joins(&shell, by_hand);
        } else if by_hand > 0 {
            ask_about_hand_forms(&shell, by_hand);
        } else {
            start_joining(&shell, false, false);
        }
        return;
    }
    // The font as it is on disk, so that an agent's change a moment ago
    // counts.
    shell.reload_now();
    let Some(readiness) = shell.of_font(loveletter_font::join_readiness::readiness) else {
        return;
    };
    if let Err(e) = show_readiness(&shell, &readiness) {
        crate::log::line(&format!(
            "the Join Letters readiness could not be shown: {e}"
        ));
    }
}

fn show_readiness(
    shell: &Rc<Shell>,
    readiness: &loveletter_font::join_readiness::Readiness,
) -> Result<()> {
    let panel: StackPanel = crate::markup::load(&format!(
        r#"<StackPanel {namespaces} Spacing="12" MinWidth="440">
  <TextBlock x:Name="Score" TextWrapping="Wrap" FontWeight="SemiBold"/>
  <TextBlock x:Name="Prediction" TextWrapping="Wrap"/>
  <ScrollViewer MaxHeight="200" VerticalScrollBarVisibility="Auto">
    <TextBlock x:Name="Letters" TextWrapping="Wrap" IsTextSelectionEnabled="True"/>
  </ScrollViewer>
  <StackPanel Orientation="Horizontal" Spacing="8" HorizontalAlignment="Right">
    <Button x:Name="Join"/>
    <Button x:Name="Convert"/>
    <Button x:Name="Cancel"/>
  </StackPanel>
</StackPanel>"#,
        namespaces = crate::markup::NAMESPACES
    ))?;
    let title = tr!("Join Letters");
    let dialog = crate::markup::dialog()?;
    identify(&dialog, ids::JOIN_READINESS_SHEET)?;
    AutomationProperties::SetName(&dialog, title)?;
    dialog.SetTitle(&PropertyValue::CreateString(title)?)?;
    dialog.cast::<IContentControl>()?.SetContent(&panel)?;
    let line = |name: &str, id: &str| -> Result<TextBlock> {
        let line: TextBlock = crate::markup::find(&panel, name)?;
        identify(&line, id)?;
        Ok(line)
    };
    let score = line("Score", ids::JOIN_READINESS_SCORE)?;
    let prediction = line("Prediction", ids::JOIN_READINESS_PREDICTION)?;
    let letters = line("Letters", ids::JOIN_READINESS_LETTERS)?;
    AutomationProperties::SetHelpText(&letters, tr!("Letters that do not plug in"))?;
    let button = |name: &str, id: &str, caption: &str| -> Result<Button> {
        let button: Button = crate::markup::find(&panel, name)?;
        identify_named(&button, id, caption)?;
        button
            .cast::<IContentControl>()?
            .SetContent(&PropertyValue::CreateString(caption)?)?;
        Ok(button)
    };
    let join = button("Join", ids::JOIN_READINESS_JOIN, tr!("Join"))?;
    let convert = button(
        "Convert",
        ids::JOIN_READINESS_CONVERT,
        tr!("Convert to Cursive"),
    )?;
    let cancel = button("Cancel", ids::JOIN_READINESS_CANCEL, tr!("Cancel"))?;
    let shown = Readiness {
        dialog: dialog.clone(),
        score,
        prediction,
        letters,
        convert: convert.clone(),
    };
    shown.show(readiness);
    READINESS.with(|r| *r.borrow_mut() = Some(shown));

    join.cast::<IButtonBase>()?
        .Click(|_, _| {
            let dialog = READINESS.with(|r| r.borrow_mut().take().map(|r| r.dialog));
            JOIN_ONCE_CLOSED.with(|j| j.set(true));
            if let Some(dialog) = dialog {
                let _ = dialog.Hide();
            }
        })?
        .forget();
    convert
        .cast::<IButtonBase>()?
        .Click(|_, _| {
            if let Some(shell) = Shell::current() {
                convert_to_cursive(&shell);
            }
        })?
        .forget();
    let closing = dialog.clone();
    cancel
        .cast::<IButtonBase>()?
        .Click(move |_, _| {
            let _ = closing.Hide();
        })?
        .forget();
    // Cancel, Escape and closing all leave the font as it is; the item
    // follows the font again. (Join takes the dialog first.)
    dialog
        .Closed(|_, _| {
            let Some(shell) = Shell::current() else {
                return;
            };
            if JOIN_ONCE_CLOSED.with(|j| j.replace(false)) {
                start_joining(&shell, true, false);
            } else if READINESS.with(|r| r.borrow_mut().take().is_some()) {
                shell.refresh();
            }
        })?
        .forget();
    // The focus stays in the sheet when a closing menu takes it back.
    crate::form::focus_first(&dialog, &join.cast::<UIElement>()?)?;
    dialog
        .cast::<IUIElement>()?
        .SetXamlRoot(&shell.xaml_root()?)?;
    let _shown = dialog.ShowAsync()?;
    Ok(())
}

/// Convert to Cursive: what `font join convert` does, as one undo step.
/// The dialog then says how ready the font is now.
fn convert_to_cursive(shell: &Shell) {
    let failed = tr!("Could not convert the letters");
    let converted = match shell.of_font(|f| loveletter_font::join_readiness::convert(f, false)) {
        Some(Ok(c)) => c,
        Some(Err(e)) => return shell.set_status(&plain_error(failed, &e)),
        None => return,
    };
    if let Some(op) = converted.op.clone()
        && let Err(words) = shell.op_execute(op, failed)
    {
        return shell.set_status(&words);
    }
    READINESS.with(|r| {
        if let Some(shown) = r.borrow().as_ref() {
            shown.show(&converted.after);
        }
    });
    shell.set_last_change(&ids::converted_line(
        converted.redrawn.len(),
        converted.before.score,
        converted.after.score,
    ));
}

/// The question on a font whose joined forms are stale: draw them again,
/// set the letters apart, or leave the font as it is. With forms drawn by
/// hand, it also offers Draw Yours Too, so the app never asks twice.
fn ask_about_stale_joins(shell: &Rc<Shell>, kept_by_hand: usize) {
    let mut answers = vec![Answer {
        id: ids::JOIN_STALE_DRAW_AGAIN,
        caption: tr!("Draw Again").to_owned(),
        act: Some(Box::new(|_| {
            if let Some(shell) = Shell::current() {
                start_joining(&shell, true, false);
            }
        })),
    }];
    if kept_by_hand > 0 {
        answers.push(Answer {
            id: ids::JOIN_STALE_DRAW_HAND_TOO,
            caption: tr!("Draw Yours Too").to_owned(),
            act: Some(Box::new(|_| {
                if let Some(shell) = Shell::current() {
                    start_joining(&shell, true, true);
                }
            })),
        });
    }
    answers.push(Answer {
        id: ids::JOIN_STALE_SET_APART,
        caption: tr!("Set Apart").to_owned(),
        act: Some(Box::new(|_| {
            if let Some(shell) = Shell::current() {
                start_joining(&shell, false, false);
            }
        })),
    });
    // Cancel leaves the font as it is; the item follows it again.
    answers.push(Answer {
        id: ids::JOIN_STALE_CANCEL,
        caption: tr!("Cancel").to_owned(),
        act: Some(Box::new(|shell| shell.refresh())),
    });
    let asked = crate::ask::show(
        shell,
        ids::JOIN_STALE_ALERT,
        &ids::joins_stale_alert_title(),
        &ids::joins_stale_alert_detail(kept_by_hand),
        answers,
    );
    if let Err(e) = asked {
        crate::log::line(&format!(
            "the question about stale joins could not be shown: {e}"
        ));
    }
}

/// The question on a joined font with forms that a person drew by hand,
/// where unticking would set the letters apart.
fn ask_about_hand_forms(shell: &Rc<Shell>, kept_by_hand: usize) {
    let asked = crate::ask::show(
        shell,
        ids::JOIN_HAND_ALERT,
        &ids::join_hand_alert_title(kept_by_hand),
        &ids::join_hand_alert_detail(),
        vec![
            Answer {
                id: ids::JOIN_HAND_DRAW_AGAIN,
                caption: tr!("Draw Again").to_owned(),
                act: Some(Box::new(|_| {
                    if let Some(shell) = Shell::current() {
                        start_joining(&shell, true, true);
                    }
                })),
            },
            Answer {
                id: ids::JOIN_HAND_SET_APART,
                caption: tr!("Set Apart").to_owned(),
                act: Some(Box::new(|_| {
                    if let Some(shell) = Shell::current() {
                        start_joining(&shell, false, false);
                    }
                })),
            },
            Answer {
                id: ids::JOIN_HAND_CANCEL,
                caption: tr!("Cancel").to_owned(),
                act: Some(Box::new(|shell| shell.refresh())),
            },
        ],
    );
    if let Err(e) = asked {
        crate::log::line(&format!(
            "the question about hand forms could not be shown: {e}"
        ));
    }
}

/// Join (or set apart) the letters off the main thread, reading the
/// capitals in words as `font join on` does. Like that command it keeps
/// the forms that a person drew by hand, unless `redraw` asks for them to
/// be drawn again too (`font join on --redraw`).
fn start_joining(shell: &Rc<Shell>, on: bool, redraw: bool) {
    if shell.job_runs(ids::JOIN_LETTERS_SHEET) {
        return;
    }
    let Some(place) = shell.place() else {
        return;
    };
    let kind = Kind {
        title: || tr!("Join Letters"),
        sheet: ids::JOIN_LETTERS_SHEET,
        progress: ids::JOIN_LETTERS_PROGRESS,
        cancel: ids::JOIN_LETTERS_CANCEL,
        progress_line: if on {
            |_, _| ids::joining_progress_line(true, false, &[])
        } else {
            |_, _| ids::joining_progress_line(false, false, &[])
        },
        cancelled_line: ids::joining_cancelled_line,
    };
    Work::start(
        shell,
        kind,
        place.path().to_path_buf(),
        move |commit, _told| {
            place
                .join_letters_with(on, commit, &|font, stop| {
                    // The app joins as `font join on --force` does. Before letters that
                    // stand apart join, the readiness dialog shows how many of their
                    // ends plug in and offers Convert to Cursive. So a person who
                    // presses Join there has seen what the CLI's refusal says.
                    loveletter_compile::joined_capitals::join_on_read(
                        font, true, redraw, true, stop,
                    )
                    .map(|(joining, reading)| {
                        let apart = loveletter_compile::joined_capitals::apart_by_reading(
                            &joining, &reading,
                        );
                        (joining, apart)
                    })
                })
                .map(|worked| worked.map(loveletter_format::Worked::Written))
        },
        move |shell, end| match end {
            End::Written(worked) => {
                shell.record_carry(worked.carry, worked.only);
                let (letters, apart, kept_by_hand) = &worked.extra;
                let apart: Vec<(String, String)> = apart
                    .iter()
                    .map(|s| (s.glyph.clone(), s.reason.clone()))
                    .collect();
                shell.set_last_change(&ids::joined_apart_line(on, *letters, &apart, *kept_by_hand));
            }
            End::Unchanged(_) | End::Stopped => {
                shell.refresh();
                shell.set_status(&ids::joining_cancelled_line());
            }
            End::Failed(e) => {
                shell.refresh();
                shell.set_status(&plain_error(tr!("Could not join the letters"), &e));
            }
            End::Elsewhere(font) => {
                shell.set_status(&ids::written_elsewhere_line(&crate::long_work::font_label(
                    &font,
                )));
            }
        },
    );
}
