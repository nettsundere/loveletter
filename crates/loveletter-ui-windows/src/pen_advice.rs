//! The Pen Advice sheet. It shows the pen that loveletter reads off the
//! font's own loops and joins, what is wrong with that pen, and better
//! pens ranked best first, as `loveletter font pen advice` reports them.
//! The reading takes seconds, so it runs off the main thread while the
//! sheet says that it reads, and Close calls it off. Apply sets the chosen
//! pen as one undo step. The write runs off the main thread too, because a
//! new pen draws every letter again; the sheet says that it writes, and
//! nothing in it responds until the write is done.

use std::cell::RefCell;
use std::rc::Rc;

use loveletter_font::pen_advice::PenAdvice;
use loveletter_font::{BackgroundTask, CommittingTask, Polled};
use loveletter_format::Worked;
use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;
use windows_core::*;

use crate::bindings::*;
use crate::identify::{identify, identify_named};
use crate::shell::{Shell, plain_error};

/// The sheet's controls and what the reading found.
struct Sheet {
    dialog: ContentDialog,
    problems: TextBlock,
    ring: ProgressRing,
    list: ListView,
    /// What the rows say, as the list's value.
    value: Rc<RefCell<String>>,
    command: TextBlock,
    error: TextBlock,
    close: Button,
    apply: Button,
    advice: RefCell<Option<PenAdvice>>,
    /// The findings, shown again when a write fails.
    findings: RefCell<String>,
    /// Set once the dialog has closed: work that ends later is dropped.
    closed: std::cell::Cell<bool>,
}

fn enable<E: Interface>(control: &E, on: bool) {
    let _ = control.cast::<IControl>().and_then(|c| c.SetIsEnabled(on));
}

impl Sheet {
    fn working(&self, on: bool) {
        let _ = self.ring.cast::<IUIElement>().and_then(|e| {
            e.SetVisibility(if on {
                Visibility::Visible
            } else {
                Visibility::Collapsed
            })
        });
    }

    fn chosen(&self) -> Option<usize> {
        self.list
            .cast::<ISelector>()
            .and_then(|s| s.SelectedIndex())
            .ok()
            .and_then(|i| usize::try_from(i).ok())
    }

    /// The chosen row's command under the list; Apply is offered for it.
    fn follow_choice(&self) {
        let command = self.chosen().and_then(|i| {
            self.advice
                .borrow()
                .as_ref()?
                .candidates
                .get(i)
                .map(|c| c.command.clone())
        });
        enable(&self.apply, command.is_some());
        let _ = self.command.SetText(command.as_deref().unwrap_or(""));
    }

    /// Show what the reading found, one line each, and the better pens as
    /// rows, the best chosen. When there are none, the list says so.
    fn show_advice(&self, advice: PenAdvice) -> Result<()> {
        let mut lines = vec![ids::pen_advice_problems_line(advice.problems)];
        lines.extend(advice.found.iter().map(|p| p.message.clone()));
        let findings = lines.join("\n");
        self.problems.SetText(&findings)?;
        *self.findings.borrow_mut() = findings;
        let rows: Vec<String> = advice
            .candidates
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
        *self.value.borrow_mut() = if rows.is_empty() {
            if advice.problems == 0 {
                ids::pen_advice_problems_line(0)
            } else {
                ids::pen_advice_none_better_line().to_owned()
            }
        } else {
            rows.join("\n")
        };
        *self.advice.borrow_mut() = Some(advice);
        let items = self.list.cast::<IItemsControl>()?.Items()?;
        items.Clear()?;
        for (i, line) in rows.iter().enumerate() {
            let item: ListViewItem = crate::markup::load(&format!(
                r#"<ListViewItem {namespaces}/>"#,
                namespaces = crate::markup::NAMESPACES
            ))?;
            identify_named(&item, &ids::pen_advice_candidate(i), line)?;
            let text = TextBlock::new()?;
            text.SetText(line)?;
            text.SetTextWrapping(TextWrapping::Wrap)?;
            item.cast::<IContentControl>()?.SetContent(&text)?;
            items.Append(&item)?;
        }
        if !rows.is_empty() {
            self.list.cast::<ISelector>()?.SetSelectedIndex(0)?;
        }
        self.follow_choice();
        Ok(())
    }

    /// While the pen is written, the sheet says so and nothing responds.
    fn set_writing(&self, writing: bool) {
        for control in [&self.close, &self.apply] {
            enable(control, !writing);
        }
        enable(&self.list, !writing);
        self.working(writing);
    }
}

/// The reading, followed by the window's tick.
struct Reading {
    task: BackgroundTask<loveletter_font::Result<PenAdvice>>,
    sheet: Rc<Sheet>,
}

impl crate::long_work::Job for Reading {
    fn poll(&mut self, _shell: &Shell) -> bool {
        if self.sheet.closed.get() {
            self.task.cancel();
            return true;
        }
        let outcome = match self.task.poll() {
            Polled::Running => return false,
            Polled::Done(outcome) => outcome,
            Polled::Stopped => return true,
        };
        self.sheet.working(false);
        match outcome {
            Ok(advice) => {
                let _ = self.sheet.show_advice(advice);
            }
            Err(e) => {
                let _ = self
                    .sheet
                    .problems
                    .SetText(&plain_error(tr!("Could not read the pen"), &e));
            }
        }
        true
    }

    fn cancel(&mut self, _shell: &Shell) -> bool {
        self.task.cancel();
        true
    }

    fn sheet(&self) -> &'static str {
        ""
    }
}

/// The write of the chosen pen, followed by the window's tick.
struct Writing {
    task: CommittingTask<loveletter_font::Result<Option<Worked<loveletter_format::Rekerned>>>>,
    sheet: Rc<Sheet>,
    /// The write, once it is done, while the window takes it in.
    written: Option<loveletter_format::WorkedOut<loveletter_format::Rekerned>>,
    waited: u8,
}

impl crate::long_work::Job for Writing {
    fn poll(&mut self, shell: &Shell) -> bool {
        if self.written.is_none() {
            match self.task.poll() {
                Polled::Running => return false,
                Polled::Done(Ok(Some(Worked::Written(worked)))) => self.written = Some(worked),
                Polled::Done(Err(e)) => {
                    self.sheet.set_writing(false);
                    let _ = self.sheet.problems.SetText(&self.sheet.findings.borrow());
                    let _ = self
                        .sheet
                        .error
                        .SetText(&plain_error(tr!("Could not set the pen"), &e));
                    return true;
                }
                Polled::Done(Ok(_)) | Polled::Stopped => {
                    let _ = self.sheet.dialog.Hide();
                    return true;
                }
            }
        }
        // The window takes the write in first, so the line under it names
        // the change.
        shell.reload_now();
        let reached = self
            .written
            .as_ref()
            .is_some_and(|w| shell.cursor().is_some_and(|c| c >= w.cursor));
        self.waited = self.waited.saturating_add(1);
        if !reached && self.waited <= 20 {
            return false;
        }
        let _ = self.sheet.dialog.Hide();
        if let Some(worked) = self.written.take() {
            shell.record_carry(worked.carry, worked.only);
            shell.show_rekerned(worked.extra.pairs, worked.extra.waited);
        }
        // A pen that differs from the template's: name the review to run,
        // as the CLI does beside the change.
        if let Some(line) = shell.of_font(ids::pen_off_template_line).flatten() {
            shell.set_status(&line);
        }
        true
    }

    fn cancel(&mut self, _shell: &Shell) -> bool {
        // A write is never stopped halfway.
        false
    }

    fn sheet(&self) -> &'static str {
        ""
    }
}

/// Font › Pen Advice…
pub fn show() {
    let Some(shell) = Shell::current() else {
        return;
    };
    let Some(font) = shell.of_font(Clone::clone) else {
        shell.set_status(tr!("Open or create a font to ask about its pen."));
        return;
    };
    if let Err(e) = build(&shell, font) {
        crate::log::line(&format!("the Pen Advice sheet could not be shown: {e}"));
    }
}

fn build(shell: &Rc<Shell>, font: loveletter_font::Font) -> Result<()> {
    let panel: StackPanel = crate::markup::load(&format!(
        r#"<StackPanel {namespaces} Spacing="12" MinWidth="520">
  <Grid ColumnSpacing="8">
    <Grid.ColumnDefinitions>
      <ColumnDefinition Width="*"/>
      <ColumnDefinition Width="Auto"/>
    </Grid.ColumnDefinitions>
    <TextBlock x:Name="Problems" TextWrapping="Wrap" IsTextSelectionEnabled="True"/>
    <ProgressRing x:Name="Ring" Grid.Column="1" IsActive="True" Width="16" Height="16"/>
  </Grid>
  <ContentControl x:Name="ListHost" HorizontalContentAlignment="Stretch" IsTabStop="False"/>
  <TextBlock x:Name="Command" TextWrapping="Wrap" IsTextSelectionEnabled="True" FontFamily="Consolas"/>
  <TextBlock x:Name="Error" TextWrapping="Wrap"/>
  <StackPanel Orientation="Horizontal" Spacing="8" HorizontalAlignment="Right">
    <Button x:Name="Apply"/>
    <Button x:Name="Close"/>
  </StackPanel>
</StackPanel>"#,
        namespaces = crate::markup::NAMESPACES
    ))?;
    let list: ListView = crate::markup::load(&format!(
        r#"<ListView {namespaces} Height="220" SelectionMode="Single"/>"#,
        namespaces = crate::markup::NAMESPACES
    ))?;
    let (table, value) = crate::picture::list(
        ids::PEN_ADVICE_CANDIDATES,
        tr!("Better pens"),
        &list.cast::<UIElement>()?,
    )?;
    crate::markup::find::<_, ContentControl>(&panel, "ListHost")?
        .cast::<IContentControl>()?
        .SetContent(&table)?;
    let title = tr!("Pen Advice");
    let dialog = crate::markup::dialog()?;
    identify(&dialog, ids::PEN_ADVICE_SHEET)?;
    AutomationProperties::SetName(&dialog, title)?;
    dialog.SetTitle(&PropertyValue::CreateString(title)?)?;
    dialog.cast::<IContentControl>()?.SetContent(&panel)?;

    let problems: TextBlock = crate::markup::find(&panel, "Problems")?;
    identify(&problems, ids::PEN_ADVICE_PROBLEMS)?;
    problems.SetText(ids::pen_advice_reading_line())?;
    let ring: ProgressRing = crate::markup::find(&panel, "Ring")?;
    identify_named(&ring, "", ids::pen_advice_reading_line())?;
    let command: TextBlock = crate::markup::find(&panel, "Command")?;
    identify(&command, ids::PEN_ADVICE_COMMAND)?;
    let error: TextBlock = crate::markup::find(&panel, "Error")?;
    let button = |name: &str, id: &str, caption: &str| -> Result<Button> {
        let button: Button = crate::markup::find(&panel, name)?;
        identify_named(&button, id, caption)?;
        button
            .cast::<IContentControl>()?
            .SetContent(&PropertyValue::CreateString(caption)?)?;
        Ok(button)
    };
    let apply = button("Apply", ids::PEN_ADVICE_APPLY, tr!("Apply"))?;
    let close = button("Close", ids::PEN_ADVICE_CLOSE, tr!("Close"))?;
    enable(&apply, false);
    let sheet = Rc::new(Sheet {
        dialog: dialog.clone(),
        problems,
        ring,
        list: list.clone(),
        value,
        command,
        error,
        close: close.clone(),
        apply: apply.clone(),
        advice: RefCell::new(None),
        findings: RefCell::new(String::new()),
        closed: std::cell::Cell::new(false),
    });
    // The reading runs off the main thread; closing the sheet calls it off.
    let reading = BackgroundTask::start_apart(move |cancelled| {
        loveletter_font::pen_advice::advise_until(&font, &|| {
            cancelled.load(std::sync::atomic::Ordering::Relaxed)
        })
    });
    shell.follow_job(Box::new(Reading {
        task: reading,
        sheet: sheet.clone(),
    }));

    let choosing = sheet.clone();
    list.cast::<ISelector>()?
        .SelectionChanged(move |_, _| choosing.follow_choice())?
        .forget();
    let applying = sheet.clone();
    apply
        .cast::<IButtonBase>()?
        .Click(move |_, _| {
            let Some(shell) = Shell::current() else {
                return;
            };
            let op = applying.chosen().and_then(|i| {
                applying
                    .advice
                    .borrow()
                    .as_ref()?
                    .candidates
                    .get(i)
                    .map(|c| c.op.clone())
            });
            let (Some(op), Some(place)) = (op, shell.place()) else {
                return;
            };
            let _ = applying.error.SetText("");
            let _ = applying.problems.SetText(&ids::writing_font_line());
            applying.set_writing(true);
            let task = CommittingTask::start(move |commit| place.execute(op, commit));
            shell.follow_job(Box::new(Writing {
                task,
                sheet: applying.clone(),
                written: None,
                waited: 0,
            }));
        })?
        .forget();
    let closing = dialog.clone();
    close
        .cast::<IButtonBase>()?
        .Click(move |_, _| {
            let _ = closing.Hide();
        })?
        .forget();
    let gone = sheet.clone();
    dialog.Closed(move |_, _| gone.closed.set(true))?.forget();
    // The focus stays in the sheet when a closing menu takes it back.
    crate::form::focus_first(&dialog, &close.cast::<UIElement>()?)?;
    dialog
        .cast::<IUIElement>()?
        .SetXamlRoot(&shell.xaml_root()?)?;
    let _shown = dialog.ShowAsync()?;
    Ok(())
}
