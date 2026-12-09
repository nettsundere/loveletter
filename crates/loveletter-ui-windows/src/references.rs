//! Font › Reference Fonts…: the fonts installed on the computer that
//! loveletter reads for a default kerning voice, as `kern reference show`
//! reads them. Each line says whether the reference votes or why it is left
//! out. A person marks a reference good or bad by eye (`kern reference
//! mark`), and Use Their Voice keeps the median voice on the font (`kern
//! reference show --set`).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use loveletter_compile::kern_reference::ReferenceSet;
use loveletter_font::FontStore;
use loveletter_font::kern_reference::ReferenceVerdict;
use loveletter_ui_ids::{self as ids, ReferenceRow};
use loveletter_ui_text::tr;
use windows_core::*;

use crate::bindings::*;
use crate::identify::{identify, identify_named};
use crate::shell::{Shell, plain_error};

thread_local! {
    /// The sheet while it is open.
    static OPEN: RefCell<Option<Rc<View>>> = const { RefCell::new(None) };
}

#[derive(Debug)]
struct View {
    dialog: ContentDialog,
    reading: ProgressRing,
    summary: TextBlock,
    list: ListView,
    value: Rc<RefCell<String>>,
    marks: TextBlock,
    error: TextBlock,
    good: Button,
    bad: Button,
    clear: Button,
    set: Button,
    rows: RefCell<Vec<ReferenceRow>>,
    selected: RefCell<Option<String>>,
    voice: Cell<Option<loveletter_font::Voice>>,
    voting: Cell<usize>,
    busy: Cell<bool>,
    /// Set when the sheet closes: it stops the reading that runs for it.
    stop: RefCell<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    /// The list is being filled, so its selection events are the filling's.
    filling: Cell<bool>,
}

fn open() -> Option<Rc<View>> {
    OPEN.with(|o| o.borrow().clone())
}

impl View {
    fn say(&self, words: &str) {
        let _ = self.error.SetText(words);
    }

    /// Show that the references are being read, or that the reading ended.
    /// The ring is in the sheet only while the reading runs.
    fn set_reading(&self, reading: bool) {
        self.busy.set(reading);
        let _ = (|| -> Result<()> {
            self.reading.SetIsActive(reading)?;
            self.reading
                .cast::<UIElement>()?
                .SetVisibility(if reading {
                    Visibility::Visible
                } else {
                    Visibility::Collapsed
                })?;
            if reading && self.rows.borrow().is_empty() {
                self.summary
                    .SetText(tr!("Reading the reference fonts\u{2026}"))?;
            }
            Ok(())
        })();
        self.enable_buttons();
    }

    fn show(&self, shell: &Shell, set: &ReferenceSet) {
        let Some((rows, marks)) = shell.of_session(|session| {
            let font = session.font();
            let rows: Vec<ReferenceRow> = set
                .references
                .iter()
                .map(|r| {
                    ReferenceRow::new(
                        font,
                        &r.file,
                        &r.family,
                        &r.style,
                        r.votes,
                        r.excluded.as_deref(),
                    )
                })
                .collect();
            (rows, ids::reference_marks_line(font))
        }) else {
            return;
        };
        let _ = self
            .summary
            .SetText(&ids::references_summary(set.voting, set.references.len()));
        let _ = self.marks.SetText(&marks);
        self.voice.set(set.voice);
        self.voting.set(set.voting);
        self.set_rows(rows);
    }

    fn set_rows(&self, rows: Vec<ReferenceRow>) {
        let lines: Vec<String> = rows.iter().map(|r| r.line.clone()).collect();
        *self.value.borrow_mut() = ids::references_value(&lines);
        if self
            .selected
            .borrow()
            .as_ref()
            .is_some_and(|file| !rows.iter().any(|r| &r.file == file))
        {
            *self.selected.borrow_mut() = None;
        }
        let same = self.rows.borrow().iter().map(|r| &r.line).eq(lines.iter());
        if !same {
            self.filling.set(true);
            let _ = (|| -> Result<()> {
                let items = self.list.cast::<IItemsControl>()?.Items()?;
                items.Clear()?;
                for (i, row) in rows.iter().enumerate() {
                    let item: ListViewItem = crate::markup::load(&format!(
                        r#"<ListViewItem {namespaces}/>"#,
                        namespaces = crate::markup::NAMESPACES
                    ))?;
                    identify_named(&item, &ids::reference_row(i), &row.line)?;
                    item.cast::<IContentControl>()?
                        .SetContent(&PropertyValue::CreateString(&row.line)?)?;
                    ToolTipService::SetToolTip(&item, &PropertyValue::CreateString(&row.file)?)?;
                    items.Append(&item)?;
                }
                let chosen = self
                    .selected
                    .borrow()
                    .as_ref()
                    .and_then(|file| rows.iter().position(|r| &r.file == file))
                    .map_or(-1, |i| i32::try_from(i).unwrap_or(-1));
                self.list.cast::<ISelector>()?.SetSelectedIndex(chosen)
            })();
            self.filling.set(false);
        }
        *self.rows.borrow_mut() = rows;
        self.enable_buttons();
    }

    fn chosen(&self) -> Option<ReferenceRow> {
        let file = self.selected.borrow().clone()?;
        self.rows.borrow().iter().find(|r| r.file == file).cloned()
    }

    /// A mark button acts while a chosen reference would change by it; Use
    /// Their Voice while a reference votes. None acts while the reading runs.
    fn enable_buttons(&self) {
        let idle = !self.busy.get();
        let chosen = self.chosen();
        let would = |verdict| idle && chosen.as_ref().is_some_and(|r| r.would_change(verdict));
        let enable = |button: &Button, on: bool| {
            let _ = button.cast::<IControl>().and_then(|c| c.SetIsEnabled(on));
        };
        enable(&self.good, would(Some(ReferenceVerdict::Good)));
        enable(&self.bad, would(Some(ReferenceVerdict::Bad)));
        enable(&self.clear, would(None));
        enable(&self.set, idle && self.voice.get().is_some());
    }
}

/// Read the references off the main thread, and show them when they are
/// in. The readings are kept, so only a first reading takes long.
fn read(shell: &Shell) {
    let Some(view) = open() else {
        return;
    };
    let Some((font, root)) =
        shell.of_session(|session| (session.font().clone(), session.store().root().to_path_buf()))
    else {
        return;
    };
    view.set_reading(true);
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    *view.stop.borrow_mut() = stop.clone();
    crate::long_work::off_main(
        shell,
        move || loveletter_compile::kern_reference::installed_references(&font, &root, &stop),
        |shell, read| {
            let Some(view) = open() else {
                return;
            };
            view.set_reading(false);
            match read {
                Ok(set) => view.show(shell, &set),
                Err(e) => view.say(&plain_error(tr!("Could not read the reference fonts"), &e)),
            }
        },
    );
}

fn choose() {
    let Some(view) = open() else {
        return;
    };
    if view.filling.get() {
        return;
    }
    let index = view
        .list
        .cast::<ISelector>()
        .and_then(|s| s.SelectedIndex())
        .ok()
        .and_then(|i| usize::try_from(i).ok());
    let row = index.and_then(|i| view.rows.borrow().get(i).cloned());
    *view.selected.borrow_mut() = row.map(|r| r.file);
    view.enable_buttons();
    view.say("");
}

/// Mark Good, Mark Bad or Clear Mark: the op that `kern reference mark`
/// makes on the chosen reference, in one undo step. Who votes changes, so
/// the references are read again.
fn mark(verdict: Option<ReferenceVerdict>) {
    let (Some(shell), Some(view)) = (Shell::current(), open()) else {
        return;
    };
    let Some(row) = view.chosen() else {
        return view.say(tr!("Choose a reference in the list to mark it."));
    };
    let content = loveletter_compile::kern_reference::content_of(std::path::Path::new(&row.file));
    let op = shell.of_session(|session| {
        loveletter_font::kern_reference::mark_op(
            session.font(),
            &row.file,
            verdict,
            "",
            session.actor(),
            content.as_deref(),
        )
    });
    let op = match op {
        Some(Ok(op)) => op,
        Some(Err(e)) => return view.say(&plain_error(tr!("Could not mark the reference"), &e)),
        None => return,
    };
    match shell.op_execute(op, tr!("Could not mark the reference")) {
        Ok(()) => {
            view.say("");
            read(&shell);
        }
        Err(words) => view.say(&words),
    }
}

/// Use Their Voice: keep the median voice of the references that vote, as
/// `kern reference show --set` does.
fn use_their_voice() {
    let (Some(shell), Some(view)) = (Shell::current(), open()) else {
        return;
    };
    let Some(voice) = view.voice.get() else {
        return view.say(tr!(
            "No reference votes, so there is no voice to use. Mark one good to let it vote."
        ));
    };
    match crate::kern_voice::set_voice(&shell, Some(voice)) {
        Ok(()) => {
            shell.set_last_change(&ids::references_voice_line(view.voting.get()));
            let _ = view.dialog.Hide();
        }
        Err(words) => view.say(&words),
    }
}

/// Font › Reference Fonts…
pub fn show() {
    let Some(shell) = Shell::current() else {
        return;
    };
    if open().is_some() {
        return;
    }
    if !shell.has_font() {
        shell.set_status(tr!("Open or create a font to see its reference fonts."));
        return;
    }
    if let Err(e) = build(&shell) {
        crate::log::line(&format!(
            "the Reference Fonts sheet could not be shown: {e}"
        ));
    }
}

fn build(shell: &Rc<Shell>) -> Result<()> {
    // The buttons that act on the chosen reference stand above the list, as
    // in History: the list can be long. Windows puts the action first and
    // Close last.
    let panel: StackPanel = crate::markup::load(&format!(
        r#"<StackPanel {namespaces} Spacing="12" MinWidth="560">
  <StackPanel Orientation="Horizontal" Spacing="8">
    <ProgressRing x:Name="Reading" IsActive="True" Width="16" Height="16"/>
    <TextBlock x:Name="Summary" VerticalAlignment="Center"/>
  </StackPanel>
  <Grid ColumnSpacing="8">
    <Grid.ColumnDefinitions>
      <ColumnDefinition Width="Auto"/>
      <ColumnDefinition Width="Auto"/>
      <ColumnDefinition Width="Auto"/>
      <ColumnDefinition Width="*"/>
      <ColumnDefinition Width="Auto"/>
      <ColumnDefinition Width="Auto"/>
    </Grid.ColumnDefinitions>
    <Button x:Name="Good"/>
    <Button x:Name="Bad" Grid.Column="1"/>
    <Button x:Name="Clear" Grid.Column="2"/>
    <Button x:Name="Set" Grid.Column="4" Style="{{StaticResource AccentButtonStyle}}"/>
    <Button x:Name="Close" Grid.Column="5"/>
  </Grid>
  <TextBlock x:Name="Error" TextWrapping="Wrap"/>
  <ContentControl x:Name="ListHost" HorizontalContentAlignment="Stretch" IsTabStop="False"/>
  <TextBlock x:Name="Marks" Opacity="0.7"/>
</StackPanel>"#,
        namespaces = crate::markup::NAMESPACES
    ))?;
    let list: ListView = crate::markup::load(&format!(
        r#"<ListView {namespaces} Height="300" SelectionMode="Single"/>"#,
        namespaces = crate::markup::NAMESPACES
    ))?;
    let (table, value) = crate::picture::list(
        ids::REFERENCES_TABLE,
        tr!("Reference Fonts"),
        &list.cast::<UIElement>()?,
    )?;
    crate::markup::find::<_, ContentControl>(&panel, "ListHost")?
        .cast::<IContentControl>()?
        .SetContent(&table)?;

    let title = tr!("Reference Fonts");
    let dialog = crate::markup::dialog()?;
    identify(&dialog, ids::REFERENCES_SHEET)?;
    AutomationProperties::SetName(&dialog, title)?;
    dialog.SetTitle(&PropertyValue::CreateString(title)?)?;
    dialog.cast::<IContentControl>()?.SetContent(&panel)?;

    let reading: ProgressRing = crate::markup::find(&panel, "Reading")?;
    identify_named(
        &reading,
        ids::REFERENCES_READING,
        tr!("Reading the reference fonts\u{2026}"),
    )?;
    let summary: TextBlock = crate::markup::find(&panel, "Summary")?;
    identify(&summary, ids::REFERENCES_SUMMARY)?;
    let marks: TextBlock = crate::markup::find(&panel, "Marks")?;
    identify(&marks, ids::REFERENCES_MARKS)?;
    let error: TextBlock = crate::markup::find(&panel, "Error")?;
    identify(&error, ids::REFERENCES_ERROR)?;
    let button = |name: &str, id: &str, caption: &str| -> Result<Button> {
        let button: Button = crate::markup::find(&panel, name)?;
        identify_named(&button, id, caption)?;
        button
            .cast::<IContentControl>()?
            .SetContent(&PropertyValue::CreateString(caption)?)?;
        Ok(button)
    };
    let good = button("Good", ids::REFERENCES_GOOD, tr!("Mark Good"))?;
    ToolTipService::SetToolTip(
        &good,
        &PropertyValue::CreateString(tr!(
            "A good mark lets the reference vote even where the filter left it out"
        ))?,
    )?;
    let bad = button("Bad", ids::REFERENCES_BAD, tr!("Mark Bad"))?;
    ToolTipService::SetToolTip(
        &bad,
        &PropertyValue::CreateString(tr!("A bad mark keeps the reference from voting"))?,
    )?;
    let clear = button("Clear", ids::REFERENCES_CLEAR, tr!("Clear Mark"))?;
    let set = button("Set", ids::REFERENCES_SET, tr!("Use Their Voice"))?;
    ToolTipService::SetToolTip(
        &set,
        &PropertyValue::CreateString(tr!(
            "Keep the median voice of the references that vote on the font"
        ))?,
    )?;
    let close = button("Close", ids::REFERENCES_CLOSE, tr!("Close"))?;

    let view = Rc::new(View {
        dialog: dialog.clone(),
        reading,
        summary,
        list: list.clone(),
        value,
        marks,
        error,
        good: good.clone(),
        bad: bad.clone(),
        clear: clear.clone(),
        set: set.clone(),
        rows: RefCell::new(Vec::new()),
        selected: RefCell::new(None),
        voice: Cell::new(None),
        voting: Cell::new(0),
        busy: Cell::new(false),
        stop: RefCell::default(),
        filling: Cell::new(false),
    });
    OPEN.with(|o| *o.borrow_mut() = Some(view));
    read(shell);

    for (button, verdict) in [
        (&good, Some(ReferenceVerdict::Good)),
        (&bad, Some(ReferenceVerdict::Bad)),
        (&clear, None),
    ] {
        button
            .cast::<IButtonBase>()?
            .Click(move |_, _| mark(verdict))?
            .forget();
    }
    set.cast::<IButtonBase>()?
        .Click(|_, _| use_their_voice())?
        .forget();
    list.cast::<ISelector>()?
        .SelectionChanged(|_, _| choose())?
        .forget();
    let closing = dialog.clone();
    close
        .cast::<IButtonBase>()?
        .Click(move |_, _| {
            let _ = closing.Hide();
        })?
        .forget();
    // When the dialog goes, however it goes, the reading stops, and its
    // result has nowhere to go.
    dialog
        .Closed(|_, _| {
            if let Some(view) = OPEN.with(|o| o.borrow_mut().take()) {
                view.stop
                    .borrow()
                    .store(true, std::sync::atomic::Ordering::Relaxed);
            }
        })?
        .forget();
    // The focus stays in the sheet when a closing menu takes it back.
    crate::form::focus_first(&dialog, &list.cast::<UIElement>()?)?;
    dialog
        .cast::<IUIElement>()?
        .SetXamlRoot(&shell.xaml_root()?)?;
    let _shown = dialog.ShowAsync()?;
    Ok(())
}
