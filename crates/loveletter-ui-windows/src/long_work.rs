//! Work that takes seconds and ends in a write: Even the Colour, Balance
//! the Set. A session of its own works the change out and writes it off the
//! main thread, the way an agent's command would
//! (`loveletter_format::SessionPlace`). The window only follows the write,
//! as it follows any other, so it keeps responding however large the font.
//! Meanwhile a dialog says how far the work got and offers Cancel, which
//! leaves the font as it was until the font is being written.

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use loveletter_font::{Commit, CommittingTask, Polled};
use loveletter_format::{Worked, WorkedOut};
use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;
use windows_core::*;

use crate::bindings::*;
use crate::identify::{identify, identify_named};
use crate::shell::Shell;

/// What the dialog of one kind of long work shows: its title, the
/// identifiers of its parts, and the line that says how far the work got.
#[derive(Debug, Clone, Copy)]
pub struct Kind {
    pub title: fn() -> &'static str,
    pub sheet: &'static str,
    pub progress: &'static str,
    pub cancel: &'static str,
    pub progress_line: fn(usize, usize) -> String,
    pub cancelled_line: fn() -> String,
}

/// What a piece of long work came to, once this window has taken in its
/// write.
pub enum End<T> {
    Written(WorkedOut<T>),
    /// The work found nothing to change; nothing was written.
    Unchanged(T),
    Failed(loveletter_font::Error),
    /// Cancelled, or the work ended without a result.
    Stopped,
    /// The work ended after this window opened another font: what it wrote
    /// went to the font that it started on, named here.
    Elsewhere(PathBuf),
}

/// One piece of long work, as the window's tick follows it.
pub trait Job {
    /// The tick: show how far the work got. `true` once it is over and
    /// reported.
    fn poll(&mut self, shell: &Shell) -> bool;
    /// Cancel (or Esc): stop the work, unless it is writing. `true` when
    /// the work was called off.
    fn cancel(&mut self, shell: &Shell) -> bool;
    /// The identifier of the work's dialog.
    fn sheet(&self) -> &'static str;
}

impl std::fmt::Debug for dyn Job {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "the long work of {}", self.sheet())
    }
}

/// The dialog of a piece of long work.
#[derive(Debug)]
struct Working {
    dialog: ContentDialog,
    progress: TextBlock,
    cancel: Button,
}

impl Working {
    fn show(shell: &Rc<Shell>, kind: Kind) -> Result<Working> {
        let panel: StackPanel = crate::markup::load(&format!(
            r#"<StackPanel {namespaces} Spacing="16" MinWidth="360">
  <TextBlock x:Name="Progress" TextWrapping="Wrap"/>
  <Button x:Name="Cancel" HorizontalAlignment="Right"/>
</StackPanel>"#,
            namespaces = crate::markup::NAMESPACES
        ))?;
        let progress: TextBlock = crate::markup::find(&panel, "Progress")?;
        progress.SetText(&(kind.progress_line)(0, 0))?;
        identify(&progress, kind.progress)?;
        let cancel: Button = crate::markup::find(&panel, "Cancel")?;
        identify_named(&cancel, kind.cancel, tr!("Cancel"))?;
        cancel
            .cast::<IContentControl>()?
            .SetContent(&PropertyValue::CreateString(tr!("Cancel"))?)?;
        let dialog = crate::markup::dialog()?;
        identify(&dialog, kind.sheet)?;
        let title = (kind.title)();
        AutomationProperties::SetName(&dialog, title)?;
        dialog.SetTitle(&PropertyValue::CreateString(title)?)?;
        dialog.cast::<IContentControl>()?.SetContent(&panel)?;
        let weak = Rc::downgrade(shell);
        cancel
            .cast::<IButtonBase>()?
            .Click(move |_, _| {
                if let Some(shell) = weak.upgrade() {
                    shell.cancel_job(kind.sheet);
                }
            })?
            .forget();
        dialog
            .cast::<IUIElement>()?
            .SetXamlRoot(&shell.xaml_root()?)?;
        let _shown = dialog.ShowAsync()?;
        Ok(Working {
            dialog,
            progress,
            cancel,
        })
    }

    /// How many are done out of how many; once the work writes the font,
    /// that instead, and Cancel goes grey, since it can no longer act.
    fn show_progress(&self, line: &str, writing: bool) {
        if self.progress.Text().map(|t| t.to_string()).ok().as_deref() != Some(line) {
            let _ = self.progress.SetText(line);
        }
        if writing && let Ok(control) = self.cancel.cast::<IControl>() {
            let _ = control.SetIsEnabled(false);
        }
    }

    fn close(&self) {
        let _ = self.dialog.Hide();
    }
}

/// What says how a piece of long work ended.
type Report<T> = Box<dyn Fn(&Shell, End<T>)>;

/// Long work of one kind, with what it reports when it is over.
pub struct Work<T> {
    kind: Kind,
    task: CommittingTask<loveletter_font::Result<Option<Worked<T>>>>,
    progress: Arc<(AtomicUsize, AtomicUsize)>,
    written: Option<WorkedOut<T>>,
    waited: u8,
    /// The font that the work writes.
    font: PathBuf,
    dialog: Option<Working>,
    report: Report<T>,
}

impl<T: Send + 'static> Work<T> {
    /// Start `work` off the main thread on the font at `font`, show its
    /// dialog, and hand the window the job to follow. `report` says what
    /// came of it, once the window has taken the write in.
    pub fn start(
        shell: &Rc<Shell>,
        kind: Kind,
        font: PathBuf,
        work: impl FnOnce(&Commit, &dyn Fn(usize, usize)) -> loveletter_font::Result<Option<Worked<T>>>
        + Send
        + 'static,
        report: impl Fn(&Shell, End<T>) + 'static,
    ) {
        let progress = Arc::new((AtomicUsize::new(0), AtomicUsize::new(0)));
        let told = progress.clone();
        let task = CommittingTask::start(move |commit| {
            work(commit, &|done, total| {
                told.0.store(done, Ordering::Relaxed);
                told.1.store(total, Ordering::Relaxed);
            })
        });
        let dialog = match Working::show(shell, kind) {
            Ok(dialog) => Some(dialog),
            Err(e) => {
                crate::log::line(&format!(
                    "the dialog {} could not be shown: {e}",
                    kind.sheet
                ));
                None
            }
        };
        shell.follow_job(Box::new(Work {
            kind,
            task,
            progress,
            written: None,
            waited: 0,
            font,
            dialog,
            report: Box::new(report),
        }));
    }

    /// The tick's check. Nothing while the work runs, or while this window
    /// has not taken its write in yet. (The font may be held for a moment
    /// by whoever else reads it. After ten seconds of that, the tick
    /// reports what it knows anyway.)
    fn end(&mut self, shell: &Shell) -> Option<End<T>> {
        let end = if self.written.is_some() {
            None
        } else {
            match self.task.poll() {
                Polled::Running => return None,
                Polled::Done(Ok(Some(Worked::Written(worked)))) => {
                    self.written = Some(worked);
                    None
                }
                Polled::Done(Ok(Some(Worked::Unchanged(extra)))) => Some(End::Unchanged(extra)),
                Polled::Done(Err(e)) => Some(End::Failed(e)),
                Polled::Done(Ok(None)) | Polled::Stopped => Some(End::Stopped),
            }
        };
        // Work that started on another font lands nowhere here: the window
        // reports where it went and takes nothing in.
        if shell.shown_font().as_deref() != Some(self.font.as_path()) {
            return Some(End::Elsewhere(self.font.clone()));
        }
        // Whatever reached the font is taken in first.
        shell.reload_now();
        if end.is_none() {
            let reached = self
                .written
                .as_ref()
                .is_some_and(|w| shell.cursor().is_some_and(|c| c >= w.cursor));
            self.waited = self.waited.saturating_add(1);
            if !reached && self.waited <= 20 {
                return None;
            }
        }
        Some(
            end.or(self.written.take().map(End::Written))
                .unwrap_or(End::Stopped),
        )
    }
}

impl<T: Send + 'static> Job for Work<T> {
    fn poll(&mut self, shell: &Shell) -> bool {
        if let Some(dialog) = &self.dialog {
            let writing = self.task.committed();
            let line = if writing {
                ids::writing_font_line()
            } else {
                (self.kind.progress_line)(
                    self.progress.0.load(Ordering::Relaxed),
                    self.progress.1.load(Ordering::Relaxed),
                )
            };
            dialog.show_progress(&line, writing);
        }
        let Some(end) = self.end(shell) else {
            return false;
        };
        if let Some(dialog) = self.dialog.take() {
            dialog.close();
        }
        (self.report)(shell, end);
        true
    }

    fn cancel(&mut self, shell: &Shell) -> bool {
        if !self.task.cancel() {
            return false;
        }
        if let Some(dialog) = self.dialog.take() {
            dialog.close();
        }
        // The menu items that are states of the font follow it again (a
        // ticked Join Letters that was called off is unticked).
        shell.refresh();
        shell.set_status(&(self.kind.cancelled_line)());
        true
    }

    fn sheet(&self) -> &'static str {
        self.kind.sheet
    }
}

/// A font as a status line names it: the file's name without its
/// extension, or the whole path when it has none.
pub fn font_label(font: &std::path::Path) -> String {
    font.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| font.display().to_string())
}

/// Font › Even the Colour: what `font even` does, as one undo step.
pub fn even_colour() {
    let Some(shell) = Shell::current() else {
        return;
    };
    if !shell.has_font() || shell.job_runs(ids::EVEN_COLOUR_SHEET) {
        return;
    }
    let Some(place) = shell.place() else {
        return;
    };
    let kind = Kind {
        title: || tr!("Even the Colour"),
        sheet: ids::EVEN_COLOUR_SHEET,
        progress: ids::EVEN_COLOUR_PROGRESS,
        cancel: ids::EVEN_COLOUR_CANCEL,
        progress_line: ids::even_colour_progress_line,
        cancelled_line: ids::even_colour_cancelled_line,
    };
    Work::start(
        &shell,
        kind,
        place.path().to_path_buf(),
        move |commit, told| place.even_colour(commit, told),
        |shell, end| match end {
            End::Written(worked) => {
                shell.record_carry(worked.carry, worked.only);
                let change = worked.extra;
                shell.set_last_change(&ids::evened_line(
                    change.evened.len(),
                    change.held.len(),
                    change.spread_before,
                    change.spread_after,
                ));
            }
            End::Unchanged(_) => shell.set_status(tr!(
                "Nothing to even: every ideograph is at the set's colour"
            )),
            End::Failed(e) => shell.set_status(&crate::shell::plain_error(
                tr!("Could not even the colour"),
                &e,
            )),
            End::Elsewhere(font) => {
                shell.set_status(&ids::written_elsewhere_line(&font_label(&font)));
            }
            End::Stopped => shell.set_status(&ids::even_colour_cancelled_line()),
        },
    );
}

/// Font › Auto Kern (`words` false) and Font › Auto Kern from Words: what
/// `kern auto` and `kern auto --words` do, as one undo step. Both show the
/// same dialog, under the name of the item that opened it.
pub fn auto_kern(words: bool) {
    let Some(shell) = Shell::current() else {
        return;
    };
    if !shell.has_font() || shell.job_runs(ids::AUTO_KERN_SHEET) {
        return;
    }
    let Some(place) = shell.place() else {
        return;
    };
    let kind = Kind {
        title: if words {
            || tr!("Auto Kern from Words")
        } else {
            || tr!("Auto Kern")
        },
        sheet: ids::AUTO_KERN_SHEET,
        progress: ids::AUTO_KERN_PROGRESS,
        cancel: ids::AUTO_KERN_CANCEL,
        // How far the work got is not known while it runs.
        progress_line: |_, _| ids::auto_kern_progress_line(false),
        cancelled_line: ids::auto_kern_cancelled_line,
    };
    Work::start(
        &shell,
        kind,
        place.path().to_path_buf(),
        move |commit, _told| place.kern(words, commit),
        |shell, end| match end {
            End::Written(worked) => {
                shell.record_carry(worked.carry, worked.only);
                shell.set_last_change(&match worked.extra {
                    loveletter_format::Kerned::Shapes(auto) => {
                        ids::kern_line(auto.pairs, auto.kept.len(), auto.full_width.glyphs)
                    }
                    loveletter_format::Kerned::Words(fit) => ids::kern_words_line(
                        fit.kerning.pairs,
                        fit.sidebearings.len(),
                        fit.dropped,
                        fit.kerning.full_width.glyphs,
                    ),
                });
                shell.add_to_last_change(&shell.other_styles_not_kerned());
            }
            End::Unchanged(kerned) => {
                let left_out = match kerned {
                    loveletter_format::Kerned::Shapes(auto) => auto.full_width.glyphs,
                    loveletter_format::Kerned::Words(fit) => fit.kerning.full_width.glyphs,
                };
                let part = shell.other_styles_not_kerned();
                let line = ids::nothing_to_kern_line(left_out);
                shell.set_status(&if part.is_empty() {
                    line
                } else {
                    format!("{line}; {part}")
                });
            }
            End::Failed(e) => {
                shell.set_status(&crate::shell::plain_error(tr!("Could not kern"), &e));
            }
            End::Elsewhere(font) => {
                shell.set_status(&ids::written_elsewhere_line(&font_label(&font)));
            }
            End::Stopped => shell.set_status(&ids::auto_kern_cancelled_line()),
        },
    );
}

/// Font › Auto Kern Vertical: what `kern auto --vertical` does, as one undo
/// step. It kerns the pairs that a column sets, top to bottom, off the main
/// thread, in the Auto Kern dialog with its Cancel.
pub fn auto_kern_vertical() {
    let Some(shell) = Shell::current() else {
        return;
    };
    if !shell.has_font() || shell.job_runs(ids::AUTO_KERN_SHEET) {
        return;
    }
    if !shell.of_font(|f| f.vertical).unwrap_or(false) {
        shell.set_status(&ids::auto_kern_vertical_reason());
        return;
    }
    let Some(place) = shell.place() else {
        return;
    };
    let kind = Kind {
        title: || tr!("Auto Kern Vertical"),
        sheet: ids::AUTO_KERN_SHEET,
        progress: ids::AUTO_KERN_PROGRESS,
        cancel: ids::AUTO_KERN_CANCEL,
        // How far the work got is not known while it runs.
        progress_line: |_, _| ids::auto_kern_progress_line(false),
        cancelled_line: ids::auto_kern_cancelled_line,
    };
    Work::start(
        &shell,
        kind,
        place.path().to_path_buf(),
        move |commit, _told| place.kern_vertical(commit),
        |shell, end| match end {
            End::Written(worked) => {
                shell.record_carry(worked.carry, worked.only);
                shell.set_last_change(&ids::vertical_kern_line(
                    worked.extra.kerned,
                    worked.extra.kept,
                ));
            }
            End::Unchanged(_) => shell.set_status(&ids::nothing_to_kern_vertically_line()),
            End::Failed(e) => {
                shell.set_status(&crate::shell::plain_error(
                    tr!("Could not kern the column"),
                    &e,
                ));
            }
            End::Elsewhere(font) => {
                shell.set_status(&ids::written_elsewhere_line(&font_label(&font)));
            }
            End::Stopped => shell.set_status(&ids::auto_kern_cancelled_line()),
        },
    );
}

/// The line that says what Lay Out Stale Han Characters did, as `glyph
/// compose --stale` counts it.
fn composed_stale_line(again: &loveletter_font::han_compose::ComposedAgain) -> String {
    let left: Vec<(String, &str)> = again
        .left
        .iter()
        .map(|l| {
            (
                l.ch.map_or_else(|| l.glyph.clone(), String::from),
                l.reason.as_str(),
            )
        })
        .collect();
    let left: Vec<(&str, &str)> = left.iter().map(|(c, r)| (c.as_str(), *r)).collect();
    ids::composed_stale_line(again.chosen, again.composed, again.version_updated, &left)
}

/// Font › Lay Out Stale Han Characters: lay out again, from the structures
/// that they keep, the composed characters that an older layout rule laid
/// out, as `glyph compose --stale` does, in one undo step.
pub fn compose_stale() {
    let Some(shell) = Shell::current() else {
        return;
    };
    if !shell.has_font() || shell.job_runs(ids::COMPOSE_STALE_SHEET) {
        return;
    }
    let Some(place) = shell.place() else {
        return;
    };
    let kind = Kind {
        title: || tr!("Lay Out Stale Han Characters"),
        sheet: ids::COMPOSE_STALE_SHEET,
        progress: ids::COMPOSE_STALE_PROGRESS,
        cancel: ids::COMPOSE_STALE_CANCEL,
        progress_line: ids::compose_stale_progress_line,
        cancelled_line: ids::compose_stale_cancelled_line,
    };
    Work::start(
        &shell,
        kind,
        place.path().to_path_buf(),
        move |commit, told| place.compose_stale(commit, told),
        |shell, end| match end {
            End::Written(worked) => {
                shell.record_carry(worked.carry, worked.only);
                shell.set_last_change(&composed_stale_line(&worked.extra));
            }
            End::Unchanged(again) => shell.set_status(&composed_stale_line(&again)),
            End::Failed(e) => shell.set_status(&crate::shell::plain_error(
                tr!("Could not lay out the stale Han characters"),
                &e,
            )),
            End::Elsewhere(font) => {
                shell.set_status(&ids::written_elsewhere_line(&font_label(&font)));
            }
            End::Stopped => shell.set_status(&ids::compose_stale_cancelled_line()),
        },
    );
}

/// Font › Balance the Set: what `font balance` does, as one undo step.
pub fn balance_set() {
    let Some(shell) = Shell::current() else {
        return;
    };
    if !shell.has_font() || shell.job_runs(ids::BALANCE_SHEET) {
        return;
    }
    let Some(place) = shell.place() else {
        return;
    };
    let kind = Kind {
        title: || tr!("Balance the Set"),
        sheet: ids::BALANCE_SHEET,
        progress: ids::BALANCE_PROGRESS,
        cancel: ids::BALANCE_CANCEL,
        progress_line: ids::balance_progress_line,
        cancelled_line: ids::balance_cancelled_line,
    };
    Work::start(
        &shell,
        kind,
        place.path().to_path_buf(),
        move |commit, told| place.balance(commit, told),
        |shell, end| match end {
            End::Written(worked) => {
                shell.record_carry(worked.carry, worked.only);
                let change = worked.extra;
                shell.set_last_change(&ids::balanced_line(
                    change.balanced.len(),
                    change.off_centre_before,
                    change.off_centre_after,
                    change.held.len(),
                ));
            }
            End::Unchanged(_) => {
                shell.set_status(tr!("Nothing to balance: every ideograph sits in its place"))
            }
            End::Failed(e) => shell.set_status(&crate::shell::plain_error(
                tr!("Could not balance the set"),
                &e,
            )),
            End::Elsewhere(font) => {
                shell.set_status(&ids::written_elsewhere_line(&font_label(&font)));
            }
            End::Stopped => shell.set_status(&ids::balance_cancelled_line()),
        },
    );
}

/// What a change made off the main thread came to.
type Came<R> = Box<dyn FnOnce(&Shell, loveletter_font::Result<R>)>;

/// A change that takes seconds and needs no dialog (Redraw All Glyphs,
/// One Pen with pen scales to remove): a session of its own makes it off
/// the main thread, behind whoever holds the font, and the window takes
/// the write in before it reports what came of it.
struct Later<R> {
    done: std::sync::mpsc::Receiver<loveletter_font::Result<(R, u64)>>,
    came: Option<Came<R>>,
    /// The result, while the window has not followed the write yet, with
    /// how many ticks it has waited for that.
    landed: Option<(R, u64)>,
    waited: u8,
}

/// A write that waits its turn off the main thread.
type Write = Box<dyn FnOnce() + Send>;

thread_local! {
    /// How many writes of [`later`] the window has not taken in yet.
    static WRITES_WAITING: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Whether a write of [`later`] waits its turn or is not taken in yet: a
/// change made now must go behind it.
pub fn writes_waiting() -> bool {
    WRITES_WAITING.with(|w| w.get() > 0)
}

/// Hand `write` to the one thread that makes the writes of this window, in
/// the order in which they were made: a change that waits for another
/// process's hold must not be overtaken by the change that the person made
/// after it.
fn in_turn(write: Write) {
    static WRITER: std::sync::OnceLock<std::sync::Mutex<std::sync::mpsc::Sender<Write>>> =
        std::sync::OnceLock::new();
    let sender = WRITER.get_or_init(|| {
        let (send, writes) = std::sync::mpsc::channel::<Write>();
        std::thread::spawn(move || {
            for write in writes {
                write();
            }
        });
        std::sync::Mutex::new(send)
    });
    // A lock that a panic poisoned still holds a working sender.
    let sender = sender
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Err(std::sync::mpsc::SendError(write)) = sender.send(write) {
        // The writer has stopped (a write panicked): this write runs on a
        // thread of its own.
        std::thread::spawn(write);
    }
}

/// Make `work` on a session of its own, off the main thread, after the
/// writes that wait already, and call `came` with its result once the
/// window has taken the write in.
pub fn later<R: Send + 'static>(
    shell: &Shell,
    work: impl FnOnce(&mut loveletter_format::FamilySession) -> loveletter_font::Result<R>
    + Send
    + 'static,
    came: impl FnOnce(&Shell, loveletter_font::Result<R>) + 'static,
) {
    let Some(place) = shell.place() else {
        return;
    };
    let (send, done) = std::sync::mpsc::channel();
    WRITES_WAITING.with(|w| w.set(w.get() + 1));
    in_turn(Box::new(move || {
        // The session waits for a hold to end, however long it lasts: a
        // change that the person made is never refused for having waited.
        let made = place.open_waiting_out_holds().and_then(|mut session| {
            let result = work(&mut session)?;
            Ok((result, session.cursor()))
        });
        let _ = send.send(made);
    }));
    shell.follow_job(Box::new(Later {
        done,
        came: Some(Box::new(came)),
        landed: None,
        waited: 0,
    }));
}

impl<R: Send + 'static> Later<R> {
    /// Take the write in once it has landed, and report what came of it.
    /// `true` once the write is over.
    fn follow(&mut self, shell: &Shell) -> bool {
        if self.landed.is_none() {
            match self.done.try_recv() {
                Ok(Ok(landed)) => self.landed = Some(landed),
                Ok(Err(e)) => {
                    shell.reload_now();
                    if let Some(came) = self.came.take() {
                        came(shell, Err(e));
                    }
                    return true;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => return false,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    if let Some(came) = self.came.take() {
                        came(
                            shell,
                            Err(loveletter_font::Error::new(
                                loveletter_font::ErrorCode::Internal,
                                tr!("the change stopped before it was written"),
                            )
                            .with_hint(tr!("Make the change again."))),
                        );
                    }
                    return true;
                }
            }
        }
        // The window follows the write first, so that what it shows is the
        // font after the change.
        shell.reload_now();
        let reached = self
            .landed
            .as_ref()
            .is_some_and(|(_, at)| shell.cursor().is_some_and(|c| c >= *at));
        self.waited = self.waited.saturating_add(1);
        if !reached && self.waited <= 20 {
            return false;
        }
        if let (Some((result, _)), Some(came)) = (self.landed.take(), self.came.take()) {
            came(shell, Ok(result));
        }
        true
    }
}

impl<R: Send + 'static> Job for Later<R> {
    fn poll(&mut self, shell: &Shell) -> bool {
        let over = self.follow(shell);
        if over {
            WRITES_WAITING.with(|w| w.set(w.get().saturating_sub(1)));
        }
        over
    }

    fn cancel(&mut self, _shell: &Shell) -> bool {
        false
    }

    fn sheet(&self) -> &'static str {
        // It has no dialog, and so no identifier to be found by.
        ""
    }
}

/// Font › Redraw All Glyphs: what `font redraw` does, as one undo step,
/// off the main thread, since drawing a whole font takes seconds.
pub fn redraw_font() {
    let Some(shell) = Shell::current() else {
        return;
    };
    if !shell.has_font() {
        return;
    }
    shell.set_status(&ids::redraw_font_line(None));
    later(
        &shell,
        |session| {
            let redrawn = loveletter_font::redraw::redraw(session.font())?;
            // The glyphs that the whole change leaves different, as `font
            // redraw` counts them.
            let Some(op) = redrawn.op.clone() else {
                return Ok(0);
            };
            let reply = session.execute(op)?;
            Ok(redrawn.followed(session.font(), &reply).changed.len())
        },
        |shell, outcome| match outcome {
            Ok(changed) => {
                if changed > 0 {
                    shell.refresh();
                }
                shell.set_status(&ids::redraw_font_line(Some(changed)));
            }
            Err(e) => shell.set_status(&crate::shell::plain_error(
                tr!("Could not draw the glyphs again"),
                &e,
            )),
        },
    );
}

/// Font › One Pen for Ideographs: what `font weight-policy one-pen` (or
/// `even-colour`) does, as one undo step. Choosing one pen also removes
/// the pen scales that the style stored, and the last-change line says how
/// many, and how many pens that a person set it kept. While the style
/// still keeps pen scales under one pen, choosing the item chooses one pen
/// again, which removes them.
pub fn set_one_pen(_ticked: bool) {
    use loveletter_font::weight_policy::{WeightPolicy, choose, scales_left};
    let Some(shell) = Shell::current() else {
        return;
    };
    if !shell.has_font() {
        return;
    }
    let Some((now, mixed)) = shell.of_font(|font| {
        (
            font.weight_policy,
            !font.weight_policy.is_even_colour() && scales_left(font) > 0,
        )
    }) else {
        return;
    };
    let on = mixed || now.is_even_colour();
    let policy = if on {
        WeightPolicy::OnePen
    } else {
        WeightPolicy::EvenColour
    };
    let Some(choice) = shell.of_font(|font| choose(font, policy)) else {
        return;
    };
    let (cleared, kept) = (choice.cleared.len(), choice.kept.len());
    let Some(op) = choice.op else {
        shell.refresh();
        return;
    };
    let failed = tr!("Could not choose the pen for the ideographs");
    // Removing the stored scales draws each of those ideographs again,
    // which takes seconds in a large font: that runs off the main thread.
    // The record of the choice alone does not.
    if cleared > 0 {
        shell.set_status(&ids::one_pen_working_line(cleared));
        later(
            &shell,
            move |session| session.execute(op).map(|_| ()),
            move |shell, outcome| {
                shell.refresh();
                match outcome {
                    Ok(()) => shell.set_last_change(&ids::one_pen_line(on, cleared, kept)),
                    Err(e) => shell.set_status(&crate::shell::plain_error(failed, &e)),
                }
            },
        );
    } else {
        match shell.op_execute(op, failed) {
            Ok(()) => shell.set_last_change(&ids::one_pen_line(on, cleared, kept)),
            Err(words) => {
                shell.refresh();
                shell.set_status(&words);
            }
        }
    }
}

/// Work beside the window that needs no session of the window's: a
/// command that the place runs (the fixes of the Check window, the
/// release check).
struct Aside<R> {
    done: std::sync::mpsc::Receiver<loveletter_font::Result<R>>,
    came: Option<Came<R>>,
}

/// Run `work` on the open font's place, off the main thread, and call
/// `came` with its result on the main thread.
pub fn aside<R: Send + 'static>(
    shell: &Shell,
    work: impl FnOnce(loveletter_format::SessionPlace) -> loveletter_font::Result<R> + Send + 'static,
    came: impl FnOnce(&Shell, loveletter_font::Result<R>) + 'static,
) {
    let Some(place) = shell.place() else {
        return;
    };
    off_main(shell, move || work(place), came);
}

/// Run `work` off the main thread (a read of the history, which can be
/// large), and call `came` with its result on the main thread.
pub fn off_main<R: Send + 'static>(
    shell: &Shell,
    work: impl FnOnce() -> loveletter_font::Result<R> + Send + 'static,
    came: impl FnOnce(&Shell, loveletter_font::Result<R>) + 'static,
) {
    let (send, done) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = send.send(work());
    });
    shell.follow_job(Box::new(Aside {
        done,
        came: Some(Box::new(came)),
    }));
}

impl<R: Send + 'static> Job for Aside<R> {
    fn poll(&mut self, shell: &Shell) -> bool {
        let result = match self.done.try_recv() {
            Ok(result) => result,
            Err(std::sync::mpsc::TryRecvError::Empty) => return false,
            // The thread ended without an answer. The words are the ones
            // that the check itself uses, which the catalogue translates.
            Err(std::sync::mpsc::TryRecvError::Disconnected) => Err(loveletter_font::Error::new(
                loveletter_font::ErrorCode::Internal,
                "the check stopped before it finished",
            )),
        };
        if let Some(came) = self.came.take() {
            came(shell, result);
        }
        true
    }

    fn cancel(&mut self, _shell: &Shell) -> bool {
        false
    }

    fn sheet(&self) -> &'static str {
        ""
    }
}

/// Font › Natural Variation turned on: every variant is drawn in advance,
/// off the main thread, while the dialog says how many are drawn. Cancel
/// calls the drawing off and leaves the font as it was. Once every variant
/// is drawn, turning variation on is quick, and the window makes it as one
/// undo step.
struct Varying {
    task: loveletter_font::BackgroundTask<bool>,
    progress: Arc<(AtomicUsize, AtomicUsize)>,
    variation: loveletter_font::natural_variation::NaturalVariation,
    dialog: Option<Working>,
}

impl Job for Varying {
    fn poll(&mut self, shell: &Shell) -> bool {
        if let Some(dialog) = &self.dialog {
            dialog.show_progress(
                &ids::variation_progress_line(
                    self.progress.0.load(Ordering::Relaxed),
                    self.progress.1.load(Ordering::Relaxed),
                ),
                false,
            );
        }
        let finished = match self.task.poll() {
            Polled::Running => return false,
            Polled::Done(finished) => finished,
            Polled::Stopped => false,
        };
        if let Some(dialog) = self.dialog.take() {
            dialog.close();
        }
        if finished {
            apply_variation(shell, Some(self.variation));
        } else {
            shell.refresh();
            shell.set_status(&ids::variation_cancelled_line());
        }
        true
    }

    fn cancel(&mut self, shell: &Shell) -> bool {
        self.task.cancel();
        if let Some(dialog) = self.dialog.take() {
            dialog.close();
        }
        // The item goes back to the font's state.
        shell.refresh();
        shell.set_status(&ids::variation_cancelled_line());
        true
    }

    fn sheet(&self) -> &'static str {
        ids::NATURAL_VARIATION_SHEET
    }
}

/// Turn natural variation on (with the variants drawn) or off, as `font
/// variants on|off` does, in one undo step.
fn apply_variation(
    shell: &Shell,
    variation: Option<loveletter_font::natural_variation::NaturalVariation>,
) {
    use loveletter_font::natural_variation::{variants_off, variants_on};
    let failed = tr!("Could not vary the letters");
    let varying = shell.of_font(|font| match variation {
        Some(v) => variants_on(font, v),
        None => Ok(variants_off(font)),
    });
    let outcome = match varying {
        Some(Ok(v)) => {
            let letters = v.letters.len();
            match v.op {
                Some(op) => shell.op_execute(op, failed).map(|()| letters),
                None => Ok(letters),
            }
        }
        Some(Err(e)) => Err(crate::shell::plain_error(failed, &e)),
        None => return,
    };
    match outcome {
        Ok(letters) => shell.set_last_change(&ids::varied_line(variation.is_some(), letters)),
        Err(words) => {
            // The item goes back to the font's state.
            shell.refresh();
            shell.set_status(&words);
        }
    }
}

/// Font › Natural Variation, ticked (`on`) or unticked.
pub fn natural_variation(on: bool) {
    use loveletter_font::natural_variation::{NaturalVariation, draw_ahead, variants_on};
    let Some(shell) = Shell::current() else {
        return;
    };
    if shell.job_runs(ids::NATURAL_VARIATION_SHEET) {
        return;
    }
    // A choice that matches the font's state changes nothing.
    if shell.of_font(|f| f.natural_variation.is_some()) != Some(!on) {
        shell.refresh();
        return;
    }
    if !on {
        apply_variation(&shell, None);
        return;
    }
    let Some(font) = shell.of_font(Clone::clone) else {
        return;
    };
    let variation = NaturalVariation::default();
    // Refused up front, without a dialog, when nothing can vary.
    if let Err(e) = variants_on(&font, variation) {
        shell.refresh();
        shell.set_status(&crate::shell::plain_error(
            tr!("Could not vary the letters"),
            &e,
        ));
        return;
    }
    let progress = Arc::new((AtomicUsize::new(0), AtomicUsize::new(0)));
    let told = progress.clone();
    let task = loveletter_font::BackgroundTask::start(move |cancelled| {
        draw_ahead(font, variation, cancelled, &|drawn, total| {
            told.0.store(drawn, Ordering::Relaxed);
            told.1.store(total, Ordering::Relaxed);
        })
    });
    let kind = Kind {
        title: || tr!("Natural Variation"),
        sheet: ids::NATURAL_VARIATION_SHEET,
        progress: ids::NATURAL_VARIATION_PROGRESS,
        cancel: ids::NATURAL_VARIATION_CANCEL,
        progress_line: ids::variation_progress_line,
        cancelled_line: ids::variation_cancelled_line,
    };
    let dialog = match Working::show(&shell, kind) {
        Ok(dialog) => Some(dialog),
        Err(e) => {
            crate::log::line(&format!(
                "the Natural Variation dialog could not be shown: {e}"
            ));
            None
        }
    };
    shell.follow_job(Box::new(Varying {
        task,
        progress,
        variation,
        dialog,
    }));
}
