//! The Blind Reading sheet: sheets of characters for a reader who reads by
//! eye (a person or a language model), and the score of that reader's
//! answers. These are the inputs that `loveletter font reading sheets`,
//! `font reading read` and `font reading score` take. Write Sheets writes
//! the sheets and the key, says where they are and gives the brief to pass
//! on to the reader. Read Sheets hands each sheet to the reader command
//! named, saves its answers and scores them. Score reads the answer files,
//! or the answers saved, against the key; with other reads named, it scores
//! every read together. Nothing in the font changes.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use loveletter_font::{BackgroundTask, Polled};
use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;
use windows_core::*;

use crate::bindings::*;
use crate::identify::{identify, identify_named};
use crate::shell::{Shell, plain_error};

thread_local! {
    /// The sheet while it is up.
    static OPEN: RefCell<Option<Rc<View>>> = const { RefCell::new(None) };
    /// The folder that the sheets went into last.
    static LAST_FOLDER: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

/// What a run of the sheet came to.
enum Done {
    Written(loveletter_format::ReadingSheetsRun, PathBuf),
    Scored(loveletter_format::ReadingScoreRun),
    Read(loveletter_format::ReadingReadRun, PathBuf),
    Stopped,
}

/// What a button of the sheet does.
type Action = fn(&Rc<View>, &Shell);

/// What a run does, for the line that a failure writes.
#[derive(Clone, Copy)]
enum Runs {
    Writing,
    Scoring,
    Reading,
}

struct View {
    what: ComboBox,
    what_value: TextBox,
    what_choose: Button,
    sample: TextBox,
    beside: ComboBox,
    /// Whether the Beside menu leaves out Changes ago, as it does while the
    /// Read menu names a change.
    beside_change: Cell<bool>,
    beside_value: TextBox,
    beside_choose: Button,
    style: TextBox,
    reference_only: CheckBox,
    size: TextBox,
    seed: TextBox,
    folder: TextBox,
    write: Button,
    written: TextBlock,
    show_folder: Button,
    brief: TextBlock,
    reader: TextBox,
    read: Button,
    score_folder: TextBox,
    other_reads: TextBox,
    font_answers: TextBox,
    reference_answers: TextBox,
    score: Button,
    result: TextBlock,
    ring: ProgressRing,
    progress: ProgressBar,
    status: TextBlock,
    shown: RefCell<Option<PathBuf>>,
    /// The run under way, if any; a read also counts its sheets.
    busy: Cell<bool>,
    reading: RefCell<Option<(PathBuf, usize)>>,
    stop: RefCell<Option<Rc<BackgroundTask<loveletter_font::Result<Done>>>>>,
}

fn text_of(field: &TextBox) -> String {
    field.Text().map(|t| t.to_string()).unwrap_or_default()
}

fn enable<E: Interface>(control: &E, on: bool) {
    let _ = control.cast::<IControl>().and_then(|c| c.SetIsEnabled(on));
}

fn show_if<E: Interface>(element: &E, shown: bool) {
    let _ = element.cast::<IUIElement>().and_then(|e| {
        e.SetVisibility(if shown {
            Visibility::Visible
        } else {
            Visibility::Collapsed
        })
    });
}

fn chosen(menu: &ComboBox) -> usize {
    menu.cast::<ISelector>()
        .and_then(|s| s.SelectedIndex())
        .ok()
        .and_then(|i| usize::try_from(i).ok())
        .unwrap_or(0)
}

impl View {
    fn follow(&self) {
        let what = chosen(&self.what);
        let change = ids::reading_what_is_change(what);
        let tip = ids::reading_what_tip(what);
        let _ = self.what_value.SetPlaceholderText(tip);
        let _ = AutomationProperties::SetHelpText(&self.what_value, tip);
        if let Some(item) = ids::reading_what_items().get(what) {
            let _ = AutomationProperties::SetName(&self.what_value, item);
        }
        enable(&self.what_choose, what == ids::READING_WHAT_FILE_ITEM);
        enable(&self.sample, change);
        if change != self.beside_change.get() {
            self.beside_change.set(change);
            // A change sets its own reference, the font before it, so the
            // Beside menu leaves Changes ago out while it is named.
            let keep = chosen(&self.beside);
            let _ = self.fill_beside(change, keep);
        }
        let beside = chosen(&self.beside);
        let font = beside == ids::READING_BESIDE_FONT_ITEM;
        enable(&self.beside_value, beside != 0);
        enable(&self.beside_choose, font);
        enable(&self.style, font);
        enable(&self.reference_only, beside != 0);
        let tip = ids::reading_beside_tip(beside, change);
        let title = tip
            .or_else(|| ids::reading_beside_items().get(beside).copied())
            .unwrap_or_default();
        let _ = self.beside_value.SetPlaceholderText(title);
        let _ = AutomationProperties::SetHelpText(&self.beside_value, tip.unwrap_or_default());
        if beside == ids::READING_BESIDE_BEFORE_ITEM
            && text_of(&self.beside_value).trim().parse::<usize>().is_err()
        {
            let _ = self.beside_value.SetText("1");
        }
    }

    /// The Beside menu's items, without Changes ago for a change, with
    /// `keep` chosen where it is still offered.
    fn fill_beside(&self, change: bool, keep: usize) -> Result<()> {
        let items = self.beside.cast::<IItemsControl>()?.Items()?;
        items.Clear()?;
        let offered: Vec<&str> = ids::reading_beside_items()
            .into_iter()
            .enumerate()
            .filter(|(i, _)| !(change && *i == ids::READING_BESIDE_BEFORE_ITEM))
            .map(|(_, item)| item)
            .collect();
        for item in &offered {
            items.Append(&PropertyValue::CreateString(item)?)?;
        }
        let keep = if keep < offered.len() { keep } else { 0 };
        self.beside
            .cast::<ISelector>()?
            .SetSelectedIndex(i32::try_from(keep).unwrap_or(0))
    }

    fn fields(&self) -> ids::ReadingFields {
        ids::ReadingFields {
            what: chosen(&self.what),
            what_value: text_of(&self.what_value),
            sample: text_of(&self.sample),
            beside: chosen(&self.beside),
            beside_value: text_of(&self.beside_value),
            style: text_of(&self.style),
            reference_only: self
                .reference_only
                .cast::<IToggleButton>()
                .and_then(|t| t.IsChecked())
                .unwrap_or(false),
            size: text_of(&self.size),
            seed: text_of(&self.seed),
            folder: text_of(&self.folder),
            reader: text_of(&self.reader),
            score_folder: text_of(&self.score_folder),
            other_reads: text_of(&self.other_reads),
            font_answers: text_of(&self.font_answers),
            reference_answers: text_of(&self.reference_answers),
        }
    }

    fn set_status(&self, text: &str) {
        let _ = self.status.SetText(text);
    }

    fn set_busy(&self, busy: bool) {
        self.busy.set(busy);
        for button in [&self.write, &self.read, &self.score] {
            enable(button, !busy);
        }
        show_if(&self.ring, busy);
        let _ = self.ring.SetIsActive(busy);
        if !busy {
            show_if(&self.progress, false);
        }
        self.set_status(if busy { ids::reading_busy() } else { "" });
    }

    fn show_reading(&self, done: usize, of: usize) {
        let line = ids::reading_read_progress(done, of);
        show_if(&self.ring, false);
        show_if(&self.progress, true);
        let fraction = if of == 0 {
            0.0
        } else {
            (done as f64 / of as f64).clamp(0.0, 1.0)
        };
        let _ = self
            .progress
            .cast::<IRangeBase>()
            .and_then(|r| r.SetValue(100.0 * fraction));
        let showing = self
            .status
            .Text()
            .map(|t| t.to_string())
            .unwrap_or_default();
        if showing != line {
            let _ = AutomationProperties::SetName(&self.progress, &line);
            self.set_status(&line);
        }
    }

    fn show_written(&self, run: &loveletter_format::ReadingSheetsRun, out: &Path) {
        let sets: Vec<(&str, usize)> = run
            .sets
            .iter()
            .map(|s| (s.folder.as_str(), s.sheets.len()))
            .collect();
        let mut line = ids::reading_written_line(
            run.characters,
            &out.display().to_string(),
            &sets,
            &run.not_drawn,
            &run.no_reference,
        );
        if let Some(change) = &run.change {
            line.push('\n');
            line.push_str(&ids::reading_change_line(change));
        }
        let _ = self.written.SetText(&line);
        let _ = self
            .written
            .cast::<IUIElement>()
            .and_then(|e| e.SetOpacity(1.0));
        let _ = self.brief.SetText(&run.reader_brief);
        let _ = self.score_folder.SetText(&out.display().to_string());
        *self.shown.borrow_mut() = Some(out.to_path_buf());
        enable(&self.show_folder, true);
    }

    fn show_result(&self, lines: &[String]) {
        let _ = self.result.SetText(&lines.join("\n"));
    }
}

/// The run under way, followed by the window's tick.
struct Running {
    task: Rc<BackgroundTask<loveletter_font::Result<Done>>>,
    runs: Runs,
}

impl crate::long_work::Job for Running {
    fn poll(&mut self, _shell: &Shell) -> bool {
        let Some(view) = OPEN.with(|o| o.borrow().clone()) else {
            // The sheet closed: its run is over for the window.
            self.task.cancel();
            return true;
        };
        let end = match self.task.poll() {
            Polled::Running => {
                if let Some((folder, sheets)) = view.reading.borrow().as_ref() {
                    view.show_reading(ids::reading_sheets_answered(folder), *sheets);
                }
                return false;
            }
            Polled::Done(end) => Some(end),
            Polled::Stopped => None,
        };
        view.stop.borrow_mut().take();
        view.reading.borrow_mut().take();
        view.set_busy(false);
        match end {
            Some(Ok(Done::Written(run, out))) => view.show_written(&run, &out),
            Some(Ok(Done::Scored(run))) => view.show_result(&ids::reading_score_lines(&run)),
            Some(Ok(Done::Read(run, folder))) => {
                view.show_result(&ids::reading_read_lines(&run));
                let _ = view.score_folder.SetText(&folder.display().to_string());
            }
            Some(Ok(Done::Stopped)) | None => view.set_status(ids::reading_read_stopped()),
            Some(Err(e)) => {
                let failed = match self.runs {
                    Runs::Reading => tr!("Could not read the sheets"),
                    Runs::Scoring => tr!("Could not score the answers"),
                    Runs::Writing => tr!("Could not write the sheets"),
                };
                view.set_status(&plain_error(failed, &e));
            }
        }
        true
    }

    fn cancel(&mut self, _shell: &Shell) -> bool {
        self.task.cancel();
        true
    }

    fn sheet(&self) -> &'static str {
        ids::READING_SHEET
    }
}

/// Start `work` off the main thread, as the loveletter command runs it for
/// an agent. Nothing in the font changes.
fn start(
    view: &Rc<View>,
    shell: &Shell,
    runs: Runs,
    work: impl FnOnce(
        loveletter_format::SessionPlace,
        &std::sync::atomic::AtomicBool,
    ) -> loveletter_font::Result<Done>
    + Send
    + 'static,
) {
    let Some(place) = shell.place() else {
        return;
    };
    view.set_busy(true);
    let task = Rc::new(BackgroundTask::start(move |stop| work(place, stop)));
    *view.stop.borrow_mut() = Some(task.clone());
    shell.follow_job(Box::new(Running { task, runs }));
}

/// Write Sheets: `font reading sheets`.
fn write(view: &Rc<View>, shell: &Shell) {
    if view.busy.get() {
        return;
    }
    let ask = match view.fields().sheets_ask() {
        Ok(ask) => ask,
        Err(why) => return view.set_status(why),
    };
    let out = ask.out.clone();
    LAST_FOLDER.with(|l| *l.borrow_mut() = Some(out.clone()));
    start(view, shell, Runs::Writing, move |place, _| {
        place
            .reading_sheets(&ask)
            .map(|run| Done::Written(run, out))
    });
}

/// Score: `font reading score`. It reads the key and the answer files,
/// not the font.
fn score(view: &Rc<View>, shell: &Shell) {
    if view.busy.get() {
        return;
    }
    let (dirs, font, reference) = match view.fields().score_ask() {
        Ok(asked) => asked,
        Err(why) => return view.set_status(why),
    };
    start(view, shell, Runs::Scoring, move |place, _| {
        place
            .reading_score(&dirs, &font, &reference)
            .map(Done::Scored)
    });
}

/// Read Sheets: `font reading read` on the folder of the sheets, with the
/// reader named, which the settings keep for next time. It saves the
/// answers beside the sheets as they come. Closing the sheet stops it.
fn read(view: &Rc<View>, shell: &Shell) {
    if view.busy.get() {
        return;
    }
    let (folder, reader) = match view.fields().read_ask() {
        Ok(asked) => asked,
        Err(why) => return view.set_status(why),
    };
    // The reader typed is kept, as `settings set reader` keeps it. The
    // settings are a convenience: a failure to save them stops nothing.
    if loveletter_font::Settings::load().reader.as_deref() != Some(reader.as_str()) {
        let _ = loveletter_font::Settings::update(|s| s.reader = Some(reader.clone()));
    }
    let sheets = ids::reading_sheet_count(&folder);
    let answered = ids::reading_sheets_answered(&folder);
    *view.reading.borrow_mut() = Some((folder.clone(), sheets));
    start(view, shell, Runs::Reading, move |place, stop| {
        Ok(match place.reading_read(&folder, &reader, stop)? {
            Some(run) => Done::Read(run, folder),
            None => Done::Stopped,
        })
    });
    view.show_reading(answered, sheets);
}

/// Font › Blind Reading…
pub fn show() {
    let Some(shell) = Shell::current() else {
        return;
    };
    if !shell.has_font() {
        shell.set_status(tr!("Open or create a font first."));
        return;
    }
    if OPEN.with(|o| o.borrow().is_some()) {
        return;
    }
    if let Err(e) = build(&shell) {
        crate::log::line(&format!("the Blind Reading sheet could not be shown: {e}"));
    }
}

/// A caption without its colon, as the title over a field.
fn title(caption: &str) -> &str {
    caption.trim_end_matches([':', '\u{ff1a}'])
}

fn build(shell: &Rc<Shell>) -> Result<()> {
    // Each field has its caption above it; a Choose… sits at the end of the
    // field that it fills. The order of the controls is the Tab order.
    let field_row = |name: &str, choose: bool| -> String {
        if choose {
            format!(
                r#"<TextBlock x:Name="{name}Caption"/>
  <Grid ColumnSpacing="8">
    <Grid.ColumnDefinitions><ColumnDefinition Width="*"/><ColumnDefinition Width="Auto"/></Grid.ColumnDefinitions>
    <TextBox x:Name="{name}"/>
    <Button x:Name="{name}Choose" Grid.Column="1"/>
  </Grid>"#
            )
        } else {
            format!(
                r#"<TextBlock x:Name="{name}Caption"/>
  <TextBox x:Name="{name}"/>"#
            )
        }
    };
    let panel: StackPanel = crate::markup::load(&format!(
        r#"<StackPanel {namespaces} Spacing="6">
  <TextBlock x:Name="WhatCaption"/>
  <ComboBox x:Name="What" HorizontalAlignment="Stretch"/>
  {what_value}
  {sample}
  <TextBlock x:Name="BesideCaption" Margin="0,8,0,0"/>
  <ComboBox x:Name="Beside" HorizontalAlignment="Stretch"/>
  {beside_value}
  {style}
  <CheckBox x:Name="ReferenceOnly"/>
  {size}
  {seed}
  {folder}
  <Grid ColumnSpacing="8" Margin="0,8,0,0">
    <Grid.ColumnDefinitions><ColumnDefinition Width="*"/><ColumnDefinition Width="Auto"/><ColumnDefinition Width="Auto"/></Grid.ColumnDefinitions>
    <TextBlock x:Name="Written" TextWrapping="Wrap" Opacity="0.7" IsTextSelectionEnabled="True" VerticalAlignment="Center"/>
    <Button x:Name="ShowFolder" Grid.Column="1" IsEnabled="False"/>
    <Button x:Name="Write" Grid.Column="2" Style="{{ThemeResource AccentButtonStyle}}"/>
  </Grid>
  <TextBlock x:Name="BriefHeading" Style="{{ThemeResource BodyStrongTextBlockStyle}}"/>
  <TextBlock x:Name="Brief" TextWrapping="Wrap" IsTextSelectionEnabled="True" Style="{{ThemeResource CaptionTextBlockStyle}}"/>
  {reader}
  <Button x:Name="Read"/>
  <TextBlock x:Name="ScoreHeading" Style="{{ThemeResource BodyStrongTextBlockStyle}}" Margin="0,8,0,0"/>
  {score_folder}
  {other_reads}
  {font_answers}
  {reference_answers}
  <Button x:Name="Score" Style="{{ThemeResource AccentButtonStyle}}"/>
  <TextBlock x:Name="Result" TextWrapping="Wrap" IsTextSelectionEnabled="True"/>
</StackPanel>"#,
        namespaces = crate::markup::NAMESPACES,
        what_value = field_row("WhatValue", true),
        sample = field_row("Sample", false),
        beside_value = field_row("BesideValue", true),
        style = field_row("Style", false),
        size = field_row("Size", false),
        seed = field_row("Seed", false),
        folder = field_row("Folder", true),
        reader = field_row("Reader", false),
        score_folder = field_row("ScoreFolder", true),
        other_reads = field_row("OtherReads", true),
        font_answers = field_row("FontAnswers", true),
        reference_answers = field_row("ReferenceAnswers", true),
    ))?;
    let outer: Grid = crate::markup::load(&format!(
        r#"<Grid {namespaces} RowSpacing="8" MaxWidth="720">
  <Grid.RowDefinitions><RowDefinition Height="*"/><RowDefinition Height="Auto"/></Grid.RowDefinitions>
  <ScrollViewer x:Name="Scroller" MaxHeight="560" VerticalScrollBarVisibility="Auto" Padding="0,0,12,0"/>
  <Grid Grid.Row="1" ColumnSpacing="8">
    <Grid.ColumnDefinitions><ColumnDefinition Width="Auto"/><ColumnDefinition Width="Auto"/><ColumnDefinition Width="*"/><ColumnDefinition Width="Auto"/></Grid.ColumnDefinitions>
    <ProgressRing x:Name="Ring" Width="20" Height="20" IsActive="False" Visibility="Collapsed"/>
    <ProgressBar x:Name="Progress" Grid.Column="1" Width="120" Maximum="100" Visibility="Collapsed" VerticalAlignment="Center"/>
    <TextBlock x:Name="Status" Grid.Column="2" TextWrapping="Wrap" Opacity="0.7" VerticalAlignment="Center"/>
    <Button x:Name="Close" Grid.Column="3"/>
  </Grid>
</Grid>"#,
        namespaces = crate::markup::NAMESPACES
    ))?;
    crate::markup::find::<_, ScrollViewer>(&outer, "Scroller")?
        .cast::<IContentControl>()?
        .SetContent(&panel)?;
    let dialog = crate::markup::dialog()?;
    let sheet_title = tr!("Blind Reading");
    identify(&dialog, ids::READING_SHEET)?;
    AutomationProperties::SetName(&dialog, sheet_title)?;
    dialog.SetTitle(&PropertyValue::CreateString(sheet_title)?)?;
    dialog.cast::<IContentControl>()?.SetContent(&outer)?;

    let caption = |name: &str, words: &str| -> Result<()> {
        crate::markup::find::<_, TextBlock>(&panel, &format!("{name}Caption"))?
            .SetText(title(words))
    };
    let field = |name: &str, id: &str, words: &str, help: &str| -> Result<TextBox> {
        caption(name, words)?;
        let field: TextBox = crate::markup::find(&panel, name)?;
        identify_named(&field, id, title(words))?;
        if !help.is_empty() {
            AutomationProperties::SetHelpText(&field, help)?;
        }
        Ok(field)
    };
    let button = |root: &dyn Fn(&str) -> Result<Button>,
                  name: &str,
                  id: &str,
                  words: &str,
                  help: &str|
     -> Result<Button> {
        let button = root(name)?;
        identify_named(&button, id, words)?;
        button
            .cast::<IContentControl>()?
            .SetContent(&PropertyValue::CreateString(words)?)?;
        if !help.is_empty() {
            AutomationProperties::SetHelpText(&button, help)?;
        }
        Ok(button)
    };
    let in_panel = |name: &str| crate::markup::find::<_, Button>(&panel, name);
    let in_outer = |name: &str| crate::markup::find::<_, Button>(&outer, name);
    let choose = |name: &str, id: &str, help: &str| {
        button(
            &in_panel,
            &format!("{name}Choose"),
            id,
            tr!("Choose\u{2026}"),
            help,
        )
    };
    let menu = |name: &str, id: &str, words: &str, items: &[&str]| -> Result<ComboBox> {
        crate::markup::find::<_, TextBlock>(&panel, &format!("{name}Caption"))?
            .SetText(title(words))?;
        let menu: ComboBox = crate::markup::find(&panel, name)?;
        identify_named(&menu, id, title(words))?;
        let entries = menu.cast::<IItemsControl>()?.Items()?;
        for item in items {
            entries.Append(&PropertyValue::CreateString(item)?)?;
        }
        menu.cast::<ISelector>()?.SetSelectedIndex(0)?;
        Ok(menu)
    };

    let what = menu(
        "What",
        ids::READING_WHAT,
        tr!("Read:"),
        &ids::reading_what_items(),
    )?;
    let what_value = field("WhatValue", ids::READING_WHAT_VALUE, tr!("Read:"), "")?;
    let what_choose = choose(
        "WhatValue",
        ids::READING_WHAT_CHOOSE,
        tr!("Choose a file of characters"),
    )?;
    let sample = field(
        "Sample",
        ids::READING_SAMPLE,
        tr!("Sample:"),
        tr!("How many of the characters built on what the change wrote to read"),
    )?;
    sample.SetText(&ids::READING_DEFAULT_SAMPLE.to_string())?;
    let beside_items: Vec<&str> = ids::reading_beside_items().to_vec();
    let beside = menu("Beside", ids::READING_BESIDE, tr!("Beside:"), &beside_items)?;
    let beside_value = field("BesideValue", ids::READING_BESIDE_VALUE, tr!("Beside:"), "")?;
    let beside_choose = choose(
        "BesideValue",
        ids::READING_BESIDE_CHOOSE,
        tr!(
            "Choose a reference font: a .designspace, a .ufo, or a built font (.ttf, .otf or .ttc)"
        ),
    )?;
    let style = field(
        "Style",
        ids::READING_BESIDE_STYLE,
        tr!("Style:"),
        tr!("The style of a loveletter font to read; empty for the style of the same name"),
    )?;
    let reference_only: CheckBox = crate::markup::find(&panel, "ReferenceOnly")?;
    identify_named(
        &reference_only,
        ids::READING_REFERENCE_ONLY,
        tr!("Only the reference's set"),
    )?;
    reference_only
        .cast::<IContentControl>()?
        .SetContent(&PropertyValue::CreateString(tr!(
            "Only the reference's set"
        ))?)?;
    let size = field(
        "Size",
        ids::READING_SIZE,
        tr!("Size:"),
        tr!("Pixels per em"),
    )?;
    size.SetText(&ids::READING_DEFAULT_SIZE.to_string())?;
    let seed = field("Seed", ids::READING_SEED, tr!("Seed:"), "")?;
    seed.SetText(&ids::READING_DEFAULT_SEED.to_string())?;
    let folder = field("Folder", ids::READING_FOLDER, tr!("Folder:"), "")?;
    let folder_choose = choose(
        "Folder",
        ids::READING_FOLDER_CHOOSE,
        tr!("Choose the folder for the sheets"),
    )?;
    let written: TextBlock = crate::markup::find(&panel, "Written")?;
    identify(&written, ids::READING_WRITTEN)?;
    written.SetText(tr!(
        "Write the sheets, then pass them and the brief to the reader."
    ))?;
    let show_folder = button(
        &in_panel,
        "ShowFolder",
        ids::READING_SHOW_FOLDER,
        tr!("Show Folder"),
        "",
    )?;
    let write_button = button(
        &in_panel,
        "Write",
        ids::READING_WRITE,
        tr!("Write Sheets"),
        "",
    )?;
    crate::markup::find::<_, TextBlock>(&panel, "BriefHeading")?
        .SetText(title(tr!("Brief for the reader:")))?;
    let brief: TextBlock = crate::markup::find(&panel, "Brief")?;
    identify(&brief, ids::READING_BRIEF)?;
    let reader = field(
        "Reader",
        ids::READING_READER,
        tr!("Reader:"),
        tr!(
            "A command that reads one sheet: it gets the brief and the sheet's path on its input and in LOVELETTER_SHEET, and prints one line per row"
        ),
    )?;
    if let Some(saved) = loveletter_font::Settings::load().reader {
        reader.SetText(&saved)?;
    }
    let read_button = button(&in_panel, "Read", ids::READING_READ, tr!("Read Sheets"), "")?;
    crate::markup::find::<_, TextBlock>(&panel, "ScoreHeading")?
        .SetText(tr!("Score the answers"))?;
    let score_folder = field(
        "ScoreFolder",
        ids::READING_SCORE_FOLDER,
        tr!("Sheets folder:"),
        "",
    )?;
    let score_folder_choose = choose(
        "ScoreFolder",
        ids::READING_SCORE_FOLDER_CHOOSE,
        tr!("Choose the folder of the sheets to score."),
    )?;
    let other_reads = field(
        "OtherReads",
        ids::READING_CONTROL_FOLDER,
        tr!("Other reads:"),
        tr!("Optional: the folders of other reads of the same characters, separated by semicolons"),
    )?;
    let other_reads_choose = choose(
        "OtherReads",
        ids::READING_CONTROL_FOLDER_CHOOSE,
        tr!("Choose the folder of the sheets to score."),
    )?;
    let font_answers = field(
        "FontAnswers",
        ids::READING_FONT_ANSWERS,
        tr!("Font's answers:"),
        tr!("One or more answer files, separated by semicolons"),
    )?;
    let font_answers_choose = choose(
        "FontAnswers",
        ids::READING_FONT_ANSWERS_CHOOSE,
        tr!("Choose the answer files"),
    )?;
    let reference_answers = field(
        "ReferenceAnswers",
        ids::READING_REFERENCE_ANSWERS,
        tr!("Reference's answers:"),
        tr!("One or more answer files, separated by semicolons"),
    )?;
    let reference_answers_choose = choose(
        "ReferenceAnswers",
        ids::READING_REFERENCE_ANSWERS_CHOOSE,
        tr!("Choose the answer files"),
    )?;
    let score_button = button(&in_panel, "Score", ids::READING_SCORE, tr!("Score"), "")?;
    let result: TextBlock = crate::markup::find(&panel, "Result")?;
    identify(&result, ids::READING_SCORE_RESULT)?;
    let ring: ProgressRing = crate::markup::find(&outer, "Ring")?;
    AutomationProperties::SetName(&ring, ids::reading_busy())?;
    let progress: ProgressBar = crate::markup::find(&outer, "Progress")?;
    let status: TextBlock = crate::markup::find(&outer, "Status")?;
    identify(&status, ids::READING_STATUS)?;
    let close = button(&in_outer, "Close", ids::READING_CLOSE, tr!("Close"), "")?;

    if let Some(last) = LAST_FOLDER.with(|l| l.borrow().clone()) {
        folder.SetText(&last.display().to_string())?;
        score_folder.SetText(&last.display().to_string())?;
    }

    let view = Rc::new(View {
        what: what.clone(),
        what_value: what_value.clone(),
        what_choose: what_choose.clone(),
        sample,
        beside: beside.clone(),
        beside_change: Cell::new(false),
        beside_value: beside_value.clone(),
        beside_choose: beside_choose.clone(),
        style,
        reference_only,
        size,
        seed,
        folder: folder.clone(),
        write: write_button.clone(),
        written,
        show_folder: show_folder.clone(),
        brief,
        reader: reader.clone(),
        read: read_button.clone(),
        score_folder: score_folder.clone(),
        other_reads: other_reads.clone(),
        font_answers: font_answers.clone(),
        reference_answers: reference_answers.clone(),
        score: score_button.clone(),
        result,
        ring,
        progress,
        status,
        shown: RefCell::new(None),
        busy: Cell::new(false),
        reading: RefCell::new(None),
        stop: RefCell::new(None),
    });
    OPEN.with(|o| *o.borrow_mut() = Some(view.clone()));
    view.follow();

    for menu in [&what, &beside] {
        menu.cast::<ISelector>()?
            .SelectionChanged(|_, _| {
                if let Some(view) = OPEN.with(|o| o.borrow().clone()) {
                    view.follow();
                }
            })?
            .forget();
    }
    // Each Choose… fills the field at its left: a file, or a folder.
    for (chooser, target, folders, several) in [
        (&what_choose, what_value.clone(), false, false),
        (&beside_choose, beside_value.clone(), false, false),
        (&folder_choose, folder.clone(), true, false),
        (&score_folder_choose, score_folder.clone(), true, false),
        (&other_reads_choose, other_reads.clone(), true, true),
        (&font_answers_choose, font_answers.clone(), false, true),
        (
            &reference_answers_choose,
            reference_answers.clone(),
            false,
            true,
        ),
    ] {
        chooser
            .cast::<IButtonBase>()?
            .Click(move |_, _| {
                let Some(shell) = Shell::current() else {
                    return;
                };
                let target = target.clone();
                // A field that takes several adds the one chosen to those
                // that it holds, separated by a semicolon.
                let fill = move |path: PathBuf| {
                    let chosen = path.display().to_string();
                    let held = text_of(&target);
                    let text = if several && !held.trim().is_empty() {
                        format!("{}; {chosen}", held.trim())
                    } else {
                        chosen
                    };
                    let _ = target.SetText(&text);
                };
                if folders {
                    shell.pick_folder(fill);
                } else {
                    shell.pick_file(fill);
                }
            })?
            .forget();
    }
    let act = |f: fn(&Rc<View>, &Shell)| {
        move || {
            if let (Some(view), Some(shell)) = (OPEN.with(|o| o.borrow().clone()), Shell::current())
            {
                f(&view, &shell);
            }
        }
    };
    // Return in a field runs the button of its group.
    let groups: [(&[&TextBox], &Button, Action); 3] = [
        (&[&what_value, &beside_value, &folder], &write_button, write),
        (&[&reader], &read_button, read),
        (
            &[
                &score_folder,
                &other_reads,
                &font_answers,
                &reference_answers,
            ],
            &score_button,
            score,
        ),
    ];
    for (fields, button, f) in groups {
        let pressed = act(f);
        button
            .cast::<IButtonBase>()?
            .Click(move |_, _| pressed())?
            .forget();
        for field in fields {
            let entered = act(f);
            field
                .cast::<IUIElement>()?
                .KeyDown(move |_, args| {
                    if let Some(args) = args.as_ref()
                        && args.Key().ok() == Some(VirtualKey::Enter)
                    {
                        let _ = args.SetHandled(true);
                        entered();
                    }
                })?
                .forget();
        }
    }
    show_folder
        .cast::<IButtonBase>()?
        .Click(|_, _| {
            let shown = OPEN.with(|o| o.borrow().as_ref().and_then(|v| v.shown.borrow().clone()));
            if let Some(folder) = shown {
                let _ = std::process::Command::new("explorer.exe")
                    .arg(folder)
                    .spawn();
            }
        })?
        .forget();
    let closing = dialog.clone();
    close
        .cast::<IButtonBase>()?
        .Click(move |_, _| {
            let _ = closing.Hide();
        })?
        .forget();
    // A read under way stops when the sheet closes; the answers that it
    // saved stay, and the next Read Sheets reads only the other sheets.
    dialog
        .Closed(|_, _| {
            let Some(view) = OPEN.with(|o| o.borrow_mut().take()) else {
                return;
            };
            let reading = view.reading.borrow_mut().take().is_some();
            if let Some(task) = view.stop.borrow_mut().take() {
                task.cancel();
                if reading && let Some(shell) = Shell::current() {
                    shell.set_status(ids::reading_read_stopped());
                }
            }
        })?
        .forget();
    // The focus starts in the field of what to read.
    crate::form::focus_first(&dialog, &what_value.cast()?)?;
    dialog
        .cast::<IUIElement>()?
        .SetXamlRoot(&shell.xaml_root()?)?;
    let _shown = dialog.ShowAsync()?;
    Ok(())
}
