//! The Rebuild sheet. It replays the font's recorded changes onto a new
//! base, as `loveletter font rebuild --onto <template|font> --from <id>`
//! does. Onto names a template (the font's own template comes first) or
//! another font; From names the first change to replay. After every
//! choice, the sheet works out the dry run again off the main thread and
//! lists what happens to each change before anything is written. Apply
//! makes the rebuild one undo step in the font that changes, and Cancel
//! leaves everything as it was.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use loveletter_font::rebuild::{self, Outcome, Rebuilt};
use loveletter_font::{BackgroundTask, Error, ErrorCode, FontStore, Polled, Session};
use loveletter_format::{SessionPlace, UfoStore};
use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;
use windows_core::*;

use crate::bindings::*;
use crate::identify::{identify, identify_named};
use crate::shell::{ACTOR, Shell, plain_error};

/// The base that the rebuild replays the changes onto.
#[derive(Debug, Clone)]
enum Onto {
    Template(String),
    Font(PathBuf),
}

/// A dry run that has been worked out: the rebuild, the name of the base
/// that it replays onto, and the font that it changes (`None`: the open
/// font itself).
struct Planned {
    rebuilt: Rebuilt,
    onto: String,
    label: String,
    target: Option<PathBuf>,
}

type Stamp = Option<(Option<u64>, Option<u64>, u64)>;
type Recipe = Vec<(u64, String)>;

struct Sheet {
    place: SessionPlace,
    /// The templates that the Onto list shows, in its order; Another font
    /// comes after them.
    templates: Vec<String>,
    /// The changes that the From list shows after its first entry, oldest
    /// first, once the history is read.
    from_ids: RefCell<Vec<u64>>,
    dialog: ContentDialog,
    onto: ComboBox,
    font: TextBox,
    choose: Button,
    from: ComboBox,
    summary: TextBlock,
    rows: StackPanel,
    value: Rc<RefCell<String>>,
    apply: Button,
    /// Set while the code fills a list, so that the fill does not look
    /// like a person's choice.
    filling: Cell<bool>,
    /// Raised by every choice, so that a dry run of an older choice is
    /// dropped.
    generation: Cell<u64>,
    planned: RefCell<Option<(Planned, Stamp)>>,
    closed: Cell<bool>,
}

fn enable<E: Interface>(control: &E, on: bool) {
    let _ = control.cast::<IControl>().and_then(|c| c.SetIsEnabled(on));
}

fn index_of(list: &ComboBox) -> usize {
    list.cast::<ISelector>()
        .and_then(|s| s.SelectedIndex())
        .ok()
        .and_then(|i| usize::try_from(i).ok())
        .unwrap_or(0)
}

impl Sheet {
    fn onto_font_chosen(&self) -> bool {
        index_of(&self.onto) >= self.templates.len()
    }

    fn say(&self, words: &str) {
        let _ = self.summary.SetText(words);
    }

    fn clear_rows(&self) {
        *self.value.borrow_mut() = String::new();
        if let Ok(children) = self.rows.cast::<IPanel>().and_then(|p| p.Children()) {
            let _ = children.Clear();
        }
    }

    /// A choice changed: say that the dry run is being worked out, and work
    /// it out once the choice settles. A typed path settles when the keys
    /// pause.
    fn changed(self: &Rc<Self>, shell: &Shell) {
        if self.filling.get() {
            return;
        }
        self.generation.set(self.generation.get() + 1);
        self.planned.borrow_mut().take();
        enable(&self.apply, false);
        self.clear_rows();
        let another = self.onto_font_chosen();
        enable(&self.font, another);
        enable(&self.choose, another);
        let onto = if another {
            let path = self
                .font
                .Text()
                .map(|t| t.to_string().trim().to_owned())
                .unwrap_or_default();
            if path.is_empty() {
                // Nothing to work out until a font is named; the field's
                // placeholder says what to enter.
                self.say("");
                return;
            }
            Onto::Font(PathBuf::from(path))
        } else {
            match self.templates.get(index_of(&self.onto)) {
                Some(name) => Onto::Template(name.clone()),
                None => return,
            }
        };
        let from = match index_of(&self.from) {
            0 => None,
            i => self.from_ids.borrow().get(i - 1).copied(),
        };
        self.say(ids::rebuild_working_line());
        shell.follow_job(Box::new(Planning {
            sheet: self.clone(),
            generation: self.generation.get(),
            due: Instant::now() + Duration::from_millis(250),
            onto: Some(onto),
            from,
            task: None,
            stamp: None,
        }));
    }

    /// Show the dry run's counts and its rows, each change with what
    /// happens to it. Apply is offered once there is something to write.
    fn show_planned(&self, planned: Planned, stamp: Stamp) -> Result<()> {
        let rebuilt = &planned.rebuilt;
        self.say(&ids::rebuild_counts_line(
            rebuilt.applied.len(),
            rebuilt.changed.len(),
            rebuilt.skipped.len(),
        ));
        let lines: Vec<String> = rebuilt
            .rows()
            .into_iter()
            .map(|(outcome, entry)| {
                let word = match outcome {
                    Outcome::Applied => "applied",
                    Outcome::Changed => "changed",
                    Outcome::Skipped => "skipped",
                };
                ids::rebuild_row_line(entry.id, &entry.summary, word, entry.how.as_deref())
            })
            .collect();
        *self.value.borrow_mut() = lines.join("\n");
        let children = self.rows.cast::<IPanel>()?.Children()?;
        children.Clear()?;
        for (i, line) in lines.iter().enumerate() {
            let text = TextBlock::new()?;
            text.SetText(line)?;
            text.SetTextWrapping(TextWrapping::Wrap)?;
            identify_named(&text, &ids::rebuild_row(i), line)?;
            children.Append(&text)?;
        }
        enable(&self.apply, rebuilt.op.is_some());
        *self.planned.borrow_mut() = Some((planned, stamp));
        Ok(())
    }

    /// Write the dry run as one undo step, off the main thread in a session
    /// of its own: a rebuild draws every glyph again. If the open font
    /// changed since the dry run, the sheet works it out again instead, so
    /// Apply never writes a plan made for another font.
    fn apply(self: &Rc<Self>, shell: &Shell) {
        let Some((planned, stamp)) = self.planned.borrow_mut().take() else {
            return;
        };
        if planned.target.is_none() && stamp != shell.history_stamp() {
            self.changed(shell);
            return;
        }
        self.say(&ids::writing_font_line());
        enable(&self.apply, false);
        enable(&self.onto, false);
        enable(&self.from, false);
        let sheet = self.clone();
        let (onto, glyphs, own) = (
            planned.onto.clone(),
            planned.rebuilt.glyphs.len(),
            planned.target.is_none(),
        );
        crate::long_work::later(
            shell,
            move |session| {
                match &planned.target {
                    None => rebuild::write(&mut **session, &planned.rebuilt, &planned.label)?,
                    Some(path) => {
                        let mut target = Session::open(UfoStore::open(path)?, ACTOR)?;
                        rebuild::write(&mut target, &planned.rebuilt, &planned.label)?
                    }
                };
                Ok(())
            },
            move |shell, written| match written {
                Ok(()) => {
                    let _ = sheet.dialog.Hide();
                    if own {
                        shell.refresh();
                    }
                    shell.set_last_change(&ids::rebuilt_line(&onto, glyphs));
                }
                Err(e) => {
                    enable(&sheet.onto, true);
                    enable(&sheet.from, true);
                    sheet.say(&plain_error(tr!("Could not rebuild the font"), &e));
                }
            },
        );
    }
}

/// A dry run: it waits for the choice to settle, then runs off the main
/// thread, and its result shows unless a newer choice came meanwhile.
struct Planning {
    sheet: Rc<Sheet>,
    generation: u64,
    due: Instant,
    onto: Option<Onto>,
    from: Option<u64>,
    task: Option<BackgroundTask<loveletter_font::Result<Planned>>>,
    stamp: Stamp,
}

impl crate::long_work::Job for Planning {
    fn poll(&mut self, shell: &Shell) -> bool {
        if self.sheet.closed.get() || self.sheet.generation.get() != self.generation {
            if let Some(task) = &self.task {
                task.cancel();
            }
            return true;
        }
        if self.task.is_none() {
            if Instant::now() < self.due {
                return false;
            }
            let (place, onto, from) = (self.sheet.place.clone(), self.onto.take(), self.from);
            let Some(onto) = onto else {
                return true;
            };
            self.stamp = shell.history_stamp();
            self.task = Some(BackgroundTask::start_apart(move |_| {
                plan(&place, &onto, from)
            }));
            return false;
        }
        let outcome = match self.task.as_ref().map(BackgroundTask::poll) {
            Some(Polled::Running) => {
                // The replay says which change of how many it is on.
                if let Some(p) = loveletter_font::progress::current() {
                    self.sheet.say(&ids::rebuild_progress_line(p.done, p.of));
                }
                return false;
            }
            Some(Polled::Done(outcome)) => outcome,
            Some(Polled::Stopped) | None => return true,
        };
        match outcome {
            Ok(planned) => {
                let _ = self.sheet.show_planned(planned, self.stamp);
            }
            Err(e) => self
                .sheet
                .say(&plain_error(tr!("Could not rebuild the font"), &e)),
        }
        true
    }

    fn cancel(&mut self, _shell: &Shell) -> bool {
        if let Some(task) = &self.task {
            task.cancel();
        }
        true
    }

    fn sheet(&self) -> &'static str {
        ""
    }
}

/// The dry run, worked out as `font rebuild --dry-run` does, in a session
/// of its own on the open style.
fn plan(place: &SessionPlace, onto: &Onto, from: Option<u64>) -> loveletter_font::Result<Planned> {
    let source = place.open()?;
    match onto {
        Onto::Template(name) => Ok(Planned {
            rebuilt: rebuild::onto_template(&source, name, from)?,
            onto: name.clone(),
            label: rebuild::label(name, None),
            target: None,
        }),
        Onto::Font(path) => {
            if !path.exists() {
                return Err(Error::new(
                    ErrorCode::NotFound,
                    format!("no font at `{}`", path.display()),
                )
                .with_hint("Name a .designspace, a .ufo or a folder holding one."));
            }
            let store = UfoStore::open(path)?;
            if same(store.root(), source.store().root()) {
                return Err(Error::new(
                    ErrorCode::Validation,
                    "the font cannot be rebuilt onto itself",
                )
                .with_hint(
                    "To rebuild it on a fresh copy of its template, choose the template under Onto.",
                ));
            }
            let target = Session::open(store, source.actor())?;
            let rebuilt = rebuild::onto_font(&source, &target, from)?;
            let onto = path.display().to_string();
            Ok(Planned {
                label: rebuild::label(&onto, Some(&source.font().info.family)),
                rebuilt,
                onto,
                target: Some(path.clone()),
            })
        }
    }
}

fn same(a: &Path, b: &Path) -> bool {
    a.canonicalize()
        .ok()
        .zip(b.canonicalize().ok())
        .is_some_and(|(a, b)| a == b)
}

/// The history's applied changes, read off the main thread: reading it
/// whole takes seconds on a font of a thousand changes.
struct Reading {
    task: BackgroundTask<loveletter_font::Result<Recipe>>,
    sheet: Rc<Sheet>,
}

impl crate::long_work::Job for Reading {
    fn poll(&mut self, _shell: &Shell) -> bool {
        let recipe = match self.task.poll() {
            Polled::Running => return false,
            Polled::Done(recipe) => recipe.unwrap_or_default(),
            Polled::Stopped => Vec::new(),
        };
        if self.sheet.closed.get() {
            return true;
        }
        self.sheet.filling.set(true);
        let _ = (|| -> Result<()> {
            let items = self.sheet.from.cast::<IItemsControl>()?.Items()?;
            for (id, summary) in &recipe {
                items.Append(&PropertyValue::CreateString(&format!("#{id} {summary}"))?)?;
            }
            Ok(())
        })();
        self.sheet.filling.set(false);
        *self.sheet.from_ids.borrow_mut() = recipe.into_iter().map(|(id, _)| id).collect();
        enable(&self.sheet.from, true);
        true
    }

    fn cancel(&mut self, _shell: &Shell) -> bool {
        true
    }

    fn sheet(&self) -> &'static str {
        ""
    }
}

/// Font › Rebuild…
pub fn show() {
    let Some(shell) = Shell::current() else {
        return;
    };
    let (Some(own), Some(place)) = (shell.own_template(), shell.place()) else {
        shell.set_status(tr!("Open or create a font to rebuild it."));
        return;
    };
    let mut templates: Vec<String> = loveletter_font::template::summaries()
        .map(|all| all.into_iter().map(|t| t.name).collect())
        .unwrap_or_else(|_| {
            loveletter_font::template::NAMES
                .iter()
                .map(|n| (*n).to_owned())
                .collect()
        });
    if let Some(at) = templates.iter().position(|t| *t == own) {
        let own = templates.remove(at);
        templates.insert(0, own);
    }
    if let Err(e) = build(&shell, place, templates) {
        crate::log::line(&format!("the Rebuild sheet could not be shown: {e}"));
    }
}

fn build(shell: &Rc<Shell>, place: SessionPlace, templates: Vec<String>) -> Result<()> {
    let panel: StackPanel = crate::markup::load(&format!(
        r#"<StackPanel {namespaces} Spacing="12" MinWidth="520">
  <StackPanel Spacing="6">
    <TextBlock x:Name="OntoCaption"/>
    <ComboBox x:Name="Onto" HorizontalAlignment="Stretch"/>
    <TextBlock x:Name="FontCaption"/>
    <Grid ColumnSpacing="8">
      <Grid.ColumnDefinitions>
        <ColumnDefinition Width="*"/>
        <ColumnDefinition Width="Auto"/>
      </Grid.ColumnDefinitions>
      <TextBox x:Name="Font" IsEnabled="False"/>
      <Button x:Name="Choose" Grid.Column="1" IsEnabled="False"/>
    </Grid>
    <TextBlock x:Name="FromCaption"/>
    <ComboBox x:Name="From" HorizontalAlignment="Stretch" IsEnabled="False"/>
  </StackPanel>
  <TextBlock x:Name="Summary" TextWrapping="Wrap" IsTextSelectionEnabled="True"/>
  <ContentControl x:Name="RowsHost" HorizontalContentAlignment="Stretch" IsTabStop="False"/>
  <StackPanel Orientation="Horizontal" Spacing="8" HorizontalAlignment="Right">
    <Button x:Name="Apply" IsEnabled="False"/>
    <Button x:Name="Cancel"/>
  </StackPanel>
</StackPanel>"#,
        namespaces = crate::markup::NAMESPACES
    ))?;
    let scroller: UIElement = crate::markup::load(&format!(
        r#"<ScrollViewer {namespaces} Height="220" VerticalScrollBarVisibility="Auto">
  <StackPanel x:Name="Rows" Spacing="6"/>
</ScrollViewer>"#,
        namespaces = crate::markup::NAMESPACES
    ))?;
    let rows: StackPanel = crate::markup::find(&scroller, "Rows")?;
    let (list, value) = crate::picture::list(
        ids::REBUILD_ROWS,
        tr!("What the rebuild would do"),
        &scroller,
    )?;
    crate::markup::find::<_, ContentControl>(&panel, "RowsHost")?
        .cast::<IContentControl>()?
        .SetContent(&list)?;
    let title = tr!("Rebuild");
    let dialog = crate::markup::dialog()?;
    identify(&dialog, ids::REBUILD_SHEET)?;
    AutomationProperties::SetName(&dialog, title)?;
    dialog.SetTitle(&PropertyValue::CreateString(title)?)?;
    dialog.cast::<IContentControl>()?.SetContent(&panel)?;

    for (name, words) in [
        ("OntoCaption", tr!("Onto")),
        ("FontCaption", tr!("Font")),
        ("FromCaption", tr!("From change")),
    ] {
        crate::markup::find::<_, TextBlock>(&panel, name)?.SetText(words)?;
    }
    let onto: ComboBox = crate::markup::find(&panel, "Onto")?;
    identify_named(&onto, ids::REBUILD_ONTO, tr!("Onto"))?;
    let items = onto.cast::<IItemsControl>()?.Items()?;
    for name in &templates {
        items.Append(&PropertyValue::CreateString(name)?)?;
    }
    items.Append(&PropertyValue::CreateString(ids::rebuild_onto_font())?)?;
    onto.cast::<ISelector>()?.SetSelectedIndex(0)?;
    let font: TextBox = crate::markup::find(&panel, "Font")?;
    identify_named(&font, ids::REBUILD_ONTO_FONT, tr!("Font"))?;
    font.SetPlaceholderText(tr!(
        "Path to a .designspace, a .ufo or a folder holding one"
    ))?;
    let from: ComboBox = crate::markup::find(&panel, "From")?;
    identify_named(&from, ids::REBUILD_FROM, tr!("From change"))?;
    from.cast::<IItemsControl>()?
        .Items()?
        .Append(&PropertyValue::CreateString(ids::rebuild_from_first())?)?;
    from.cast::<ISelector>()?.SetSelectedIndex(0)?;
    let summary: TextBlock = crate::markup::find(&panel, "Summary")?;
    identify(&summary, ids::REBUILD_SUMMARY)?;
    let button = |name: &str, id: &str, caption: &str| -> Result<Button> {
        let button: Button = crate::markup::find(&panel, name)?;
        identify_named(&button, id, caption)?;
        button
            .cast::<IContentControl>()?
            .SetContent(&PropertyValue::CreateString(caption)?)?;
        Ok(button)
    };
    let choose = button("Choose", ids::REBUILD_CHOOSE_FONT, tr!("Choose\u{2026}"))?;
    let apply = button("Apply", ids::REBUILD_APPLY, tr!("Apply"))?;
    let cancel = button("Cancel", ids::REBUILD_CANCEL, tr!("Cancel"))?;

    let sheet = Rc::new(Sheet {
        place: place.clone(),
        templates,
        from_ids: RefCell::new(Vec::new()),
        dialog: dialog.clone(),
        onto: onto.clone(),
        font: font.clone(),
        choose: choose.clone(),
        from: from.clone(),
        summary,
        rows,
        value,
        apply: apply.clone(),
        filling: Cell::new(false),
        generation: Cell::new(0),
        planned: RefCell::new(None),
        closed: Cell::new(false),
    });
    let on_change = |sheet: &Rc<Sheet>| {
        let sheet = sheet.clone();
        move || {
            if let Some(shell) = Shell::current() {
                sheet.changed(&shell);
            }
        }
    };
    let changed = on_change(&sheet);
    onto.cast::<ISelector>()?
        .SelectionChanged(move |_, _| changed())?
        .forget();
    let changed = on_change(&sheet);
    from.cast::<ISelector>()?
        .SelectionChanged(move |_, _| changed())?
        .forget();
    let changed = on_change(&sheet);
    font.TextChanged(move |_, _| changed())?.forget();
    let target = font.clone();
    choose
        .cast::<IButtonBase>()?
        .Click(move |_, _| {
            if let Some(shell) = Shell::current() {
                let target = target.clone();
                shell.pick_folder(move |path| {
                    let _ = target.SetText(&path.display().to_string());
                });
            }
        })?
        .forget();
    let applying = sheet.clone();
    apply
        .cast::<IButtonBase>()?
        .Click(move |_, _| {
            if let Some(shell) = Shell::current() {
                applying.apply(&shell);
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
    let gone = sheet.clone();
    dialog.Closed(move |_, _| gone.closed.set(true))?.forget();
    // The focus stays in the sheet when a closing menu takes it back.
    crate::form::focus_first(&dialog, &onto.cast::<UIElement>()?)?;

    // The history is read off the main thread; From fills once it arrives.
    let reading = BackgroundTask::start(move |_| -> loveletter_font::Result<Recipe> {
        let session = place.open()?;
        Ok(rebuild::recipe(&session)?
            .into_iter()
            .map(|e| (e.id, e.summary))
            .collect())
    });
    shell.follow_job(Box::new(Reading {
        task: reading,
        sheet: sheet.clone(),
    }));
    sheet.changed(shell);

    dialog
        .cast::<IUIElement>()?
        .SetXamlRoot(&shell.xaml_root()?)?;
    let _shown = dialog.ShowAsync()?;
    Ok(())
}
