//! Edit › History… (Ctrl+H): the font's changes, newest first, as
//! `loveletter history` lists them, with who made each one. A person who
//! watches an agent work sees here what it did, and can take back a change
//! and every change after it (`loveletter undo --id`).
//!
//! Each row ends with the time of its change, in a column of its own at the
//! right edge. A long line is cut short before that column, so the time
//! always shows.
//!
//! Above the list, Since and Until cut it to a stretch of days, as `history
//! --since` and `--until` do. Each is a text box with a button beside it
//! that opens a calendar. The text box takes a day as the person's locale
//! writes one (`14/11/2026`), and as the CLI takes a date (`2026-11-14`).
//! After Enter it shows the day in the locale's form. The text box is the
//! control that a person types into, and that UI Automation sets by value.
//! The button shows a calendar's icon and no text. A day chosen in its
//! calendar is written into the text box, and the calendar opens on the day
//! that the text box holds. An empty text box cuts nothing, and shows
//! today's date as an example.
//!
//! The list shows the newest changes of the stretch. When the stretch holds
//! more, a line over the list says how many, as the line over the list of
//! the Kerning Pairs sheet does. Under a list of 50 rows the line stood
//! below the edge of a small window.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use loveletter_font::date_bound::{Bound, Edge, bound, day_bound};
use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;
use windows_core::*;

use crate::bindings::*;
use crate::identify::{identify, identify_named};
use crate::shell::{Shell, plain_error};

/// How many changes the sheet lists, newest first, as `history` does by
/// default.
const LISTED: usize = 50;

#[derive(Debug, Clone)]
struct HistoryRow {
    id: u64,
    line: String,
    /// When the change was made, in seconds since 1970, as `history` gives
    /// it in `at`.
    at: u64,
    /// Whether the change is in effect; an undone one waits for Redo.
    applied: bool,
}

#[derive(Debug)]
struct DateField {
    text: TextBox,
    /// The calendar, and the flyout of the button that shows it.
    days: CalendarView,
    flyout: FlyoutBase,
    date: Cell<Option<Bound>>,
}

#[derive(Debug)]
pub struct HistoryView {
    list: ListView,
    value: Rc<RefCell<String>>,
    /// How many changes the list leaves out, when it leaves any out.
    count: TextBlock,
    error: TextBlock,
    undo: Button,
    /// The two dates: the text box, the calendar beside it, and the date
    /// as the text box holds it. `None` cuts nothing.
    since: DateField,
    until: DateField,
    rows: RefCell<Vec<HistoryRow>>,
    selected: Cell<Option<u64>>,
    /// The list is being filled, so its selection events are the filling's.
    filling: Cell<bool>,
}

impl HistoryView {
    fn say(&self, words: &str) {
        let _ = self.error.SetText(words);
    }

    /// The stretch of time that the list is cut to, as `history --since`
    /// and `--until` read the two dates: a day is taken whole.
    fn bounds(&self) -> (Option<Bound>, Option<Bound>) {
        (self.since.date.get(), self.until.date.get())
    }

    fn field(&self, edge: Edge) -> &DateField {
        match edge {
            Edge::First => &self.since,
            Edge::Last => &self.until,
        }
    }

    /// Show `rows`, newest first. `cut` says that a date cuts the list, so
    /// an empty list says that the dates left nothing. `in_range` is how
    /// many changes the stretch holds, as `history` says it: when the list
    /// shows fewer, the line over it says so.
    fn set_rows(&self, rows: Vec<HistoryRow>, cut: bool, in_range: usize) {
        let count = ids::history_count_line(rows.len(), in_range, crate::when::count);
        let _ = self.count.SetText(&count);
        let _ = self.count.cast::<IUIElement>().and_then(|line| {
            line.SetVisibility(if count.is_empty() {
                Visibility::Collapsed
            } else {
                Visibility::Visible
            })
        });
        let lines: Vec<String> = rows.iter().map(|r| r.line.clone()).collect();
        *self.value.borrow_mut() = ids::history_value_between(&lines, cut);
        if self
            .selected
            .get()
            .is_some_and(|id| !rows.iter().any(|r| r.id == id))
        {
            self.selected.set(None);
        }
        let same = self.rows.borrow().iter().map(|r| &r.line).eq(lines.iter());
        if !same {
            self.filling.set(true);
            let _ = (|| -> Result<()> {
                let items = self.list.cast::<IItemsControl>()?.Items()?;
                items.Clear()?;
                for (i, row) in rows.iter().enumerate() {
                    let item: ListViewItem = crate::markup::load(&format!(
                        r#"<ListViewItem {namespaces} HorizontalContentAlignment="Stretch">
  <Grid ColumnSpacing="12">
    <Grid.ColumnDefinitions>
      <ColumnDefinition Width="*"/>
      <ColumnDefinition Width="Auto"/>
    </Grid.ColumnDefinitions>
    <TextBlock x:Name="Line" TextTrimming="CharacterEllipsis" TextWrapping="NoWrap" VerticalAlignment="Center"/>
    <TextBlock x:Name="When" Grid.Column="1" VerticalAlignment="Center"
               Style="{{ThemeResource CaptionTextBlockStyle}}"
               Foreground="{{ThemeResource TextFillColorSecondaryBrush}}"/>
  </Grid>
</ListViewItem>"#,
                        namespaces = crate::markup::NAMESPACES
                    ))?;
                    let when = crate::when::short(row.at);
                    // Narrator reads the time with the row, in the words of
                    // the system's formatter.
                    identify_named(
                        &item,
                        &ids::history_row(i),
                        &ids::history_row_heard(&row.line, &when),
                    )?;
                    crate::markup::find::<_, TextBlock>(&item, "Line")?.SetText(&row.line)?;
                    let time: TextBlock = crate::markup::find(&item, "When")?;
                    time.SetText(&when)?;
                    identify(&time, &ids::history_when(i))?;
                    // The tooltip shows a line that was cut short whole,
                    // with the date and the time of day.
                    crate::identify::help(
                        &item,
                        &ids::history_row_heard(&row.line, &crate::when::full(row.at)),
                    )?;
                    items.Append(&item)?;
                }
                let chosen = self
                    .selected
                    .get()
                    .and_then(|id| rows.iter().position(|r| r.id == id))
                    .map_or(-1, |i| i32::try_from(i).unwrap_or(-1));
                self.list.cast::<ISelector>()?.SetSelectedIndex(chosen)
            })();
            self.filling.set(false);
        }
        *self.rows.borrow_mut() = rows;
        self.enable_buttons();
    }

    fn chosen(&self) -> Option<HistoryRow> {
        let id = self.selected.get()?;
        self.rows.borrow().iter().find(|r| r.id == id).cloned()
    }

    /// The changes in effect from the newest down to the chosen one, newest
    /// first: what Undo Back to This Change takes back, as `undo --id` takes
    /// them.
    fn back_to_chosen(&self) -> Vec<u64> {
        let Some(chosen) = self.chosen().filter(|r| r.applied) else {
            return Vec::new();
        };
        self.rows
            .borrow()
            .iter()
            .filter(|r| r.applied && r.id >= chosen.id)
            .map(|r| r.id)
            .collect()
    }

    /// Undo Back to This Change acts on a chosen change that is in effect.
    fn enable_buttons(&self) {
        let on = self.chosen().is_some_and(|r| r.applied);
        let _ = self
            .undo
            .cast::<IControl>()
            .and_then(|c| c.SetIsEnabled(on));
    }
}

/// Read the latest changes again, as `history` lists them.
pub fn refresh(shell: &Shell) {
    let Some(view) = shell.history_view() else {
        return;
    };
    let (since, until) = view.bounds();
    let cut = since.is_some() || until.is_some();
    match shell.of_session(|session| session.history_between(since, until, LISTED)) {
        Some(Ok((heads, in_range, cursor))) => view.set_rows(
            heads
                .iter()
                .rev()
                .map(|h| HistoryRow {
                    id: h.id,
                    line: ids::history_line(h.id, &h.summary, &h.actor, h.id <= cursor),
                    at: h.at,
                    applied: h.id <= cursor,
                })
                .collect(),
            cut,
            in_range,
        ),
        Some(Err(e)) => view.say(&plain_error(tr!("Could not read the history"), &e)),
        None => {}
    }
}

/// The name of a date, as its text box's header shows it.
fn date_name(edge: Edge) -> &'static str {
    match edge {
        Edge::First => tr!("Since"),
        Edge::Last => tr!("Until"),
    }
}

/// What the text of a date's text box names. The CLI's forms are read
/// first (`2026-11-14`, `2026-11-14T18:48`): they are exact, and no locale
/// reads them as another day. Any other text is read as the person's locale
/// writes a day (`14/11/2026`), by Windows. No text names no date.
fn read(text: &str, edge: Edge) -> loveletter_font::Result<Option<Bound>> {
    if text.trim().is_empty() {
        return Ok(None);
    }
    bound(text, date_name(edge), edge)
        .or_else(|unread| {
            crate::when::read_day(text)
                .and_then(|(year, month, day)| day_bound(year, month, day, edge))
                .ok_or(unread)
        })
        .map(Some)
}

/// The whole day that `date` cuts the list at, if it is a whole day: a text
/// with a time of day names less than a day, and the text box keeps it as
/// it was typed.
fn whole_day(date: Bound, edge: Edge) -> Option<crate::when::Day> {
    let (year, month, day) = crate::when::day_at(date.seconds)?;
    (day_bound(year, month, day, edge) == Some(date)).then_some((year, month, day))
}

/// The text of a date changed. The list follows the text: a text that
/// reads as a date cuts the list, and no text, or a text that does not read
/// as a date, cuts nothing. `entered` (Enter) says why a text is no date,
/// and writes a day back as the locale writes one, so the person sees what
/// the text box read.
fn typed(shell: &Shell, edge: Edge, entered: bool) {
    let Some(view) = shell.history_view() else {
        return;
    };
    let field = view.field(edge);
    let text = field.text.Text().unwrap_or_default();
    let read = read(&text, edge);
    let date = read.as_ref().ok().copied().flatten();
    field.date.set(date);
    match (&read, entered) {
        (Err(e), true) => view.say(&format!(
            "{} {}",
            plain_error(tr!("Could not read the date"), e),
            ids::history_date_example(&crate::when::today_text())
        )),
        _ => view.say(""),
    }
    refresh(shell);
    if entered && let Some(day) = date.and_then(|date| whole_day(date, edge)) {
        let shown = crate::when::day_text(day);
        if shown != text {
            let _ = field.text.SetText(&shown);
            // The caret stays at the end, where a person goes on typing.
            let _ = field
                .text
                .Select(i32::try_from(shown.encode_utf16().count()).unwrap_or(0), 0);
        }
    }
}

/// A calendar opens: it shows the day that its text box holds, selected.
fn opening(shell: &Shell, edge: Edge) {
    let Some(view) = shell.history_view() else {
        return;
    };
    let field = view.field(edge);
    // The calendar takes an instant within the day: half a day from its
    // first second, or from its last.
    let half_day = match edge {
        Edge::First => 12 * 3600,
        Edge::Last => -12 * 3600,
    };
    let held = field
        .date
        .get()
        .and_then(|date| crate::when::instant_of(date.seconds + half_day));
    let _ = (|| -> Result<()> {
        let selected = field.days.SelectedDates()?;
        selected.Clear()?;
        if let Some(held) = held {
            selected.Append(held)?;
            field.days.SetDisplayDate(held)?;
        }
        Ok(())
    })();
}

/// The days selected in a calendar changed. A day that the person chose is
/// written into the text box, the list follows the text box, and the
/// calendar closes. The day that the text box holds already is the one that
/// [`opening`] selected, and it changes nothing.
fn picked(shell: &Shell, edge: Edge) {
    let Some(view) = shell.history_view() else {
        return;
    };
    let field = view.field(edge);
    let chosen = field
        .days
        .SelectedDates()
        .and_then(|selected| selected.GetAt(0))
        .ok()
        .and_then(|instant| crate::when::day_at(crate::when::seconds(instant)));
    let held = field
        .date
        .get()
        .and_then(|date| crate::when::day_at(date.seconds));
    if chosen == held {
        return;
    }
    // A click on the selected day takes the selection away, and the date
    // with it.
    let text = chosen.map(crate::when::day_text).unwrap_or_default();
    let _ = field.text.SetText(&text);
    let _ = field.flyout.Hide();
}

fn choose(shell: &Shell) {
    let Some(view) = shell.history_view() else {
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
    view.selected.set(row.map(|r| r.id));
    view.enable_buttons();
    view.say("");
}

/// Undo Back to This Change: `undo --id` on every change in effect from the
/// newest down to the chosen one.
fn undo(shell: &Shell) {
    let Some(view) = shell.history_view() else {
        return;
    };
    let Some(row) = view.chosen() else {
        return view.say(tr!("Choose a change in the list to undo it."));
    };
    if !row.applied {
        return view.say(tr!(
            "This change is undone already. Edit > Redo brings it back."
        ));
    }
    let id = row.id;
    let back = view.back_to_chosen();
    crate::long_work::later(
        shell,
        move |session| session.undo(&back),
        move |shell, outcome| {
            let Some(view) = shell.history_view() else {
                return;
            };
            match outcome {
                Ok(undone) => {
                    view.say("");
                    let summary = undone
                        .iter()
                        .find(|e| e.id == id)
                        .map(|e| e.summary.clone())
                        .unwrap_or_default();
                    shell.set_last_change(&ids::undid_line(id, &summary));
                    shell.refresh();
                }
                Err(e) => view.say(&plain_error(tr!("Could not undo"), &e)),
            }
        },
    );
}

/// Edit › History…
pub fn show() {
    let Some(shell) = Shell::current() else {
        return;
    };
    if shell.history_view().is_some() {
        return;
    }
    if !shell.has_font() {
        shell.set_status(tr!("Open or create a font to see its history."));
        return;
    }
    if let Err(e) = build(&shell) {
        crate::log::line(&format!("the History sheet could not be shown: {e}"));
    }
}

fn build(shell: &Rc<Shell>) -> Result<()> {
    // The button that acts on the chosen change stands above the list, as
    // in Notes: the list can be long. Windows puts the action first and
    // Cancel or Close last.
    let panel: StackPanel = crate::markup::load(&format!(
        r#"<StackPanel {namespaces} Spacing="12" MinWidth="520">
  <Grid ColumnSpacing="8">
    <Grid.ColumnDefinitions>
      <ColumnDefinition Width="Auto"/>
      <ColumnDefinition Width="*"/>
      <ColumnDefinition Width="Auto"/>
    </Grid.ColumnDefinitions>
    <Button x:Name="Undo"/>
    <Button x:Name="Close" Grid.Column="2"/>
  </Grid>
  <TextBlock x:Name="Error" TextWrapping="Wrap"/>
  <StackPanel Orientation="Horizontal" Spacing="24">
    <StackPanel Orientation="Horizontal" Spacing="4">
      <TextBox x:Name="Since" Width="130"/>
      <Button x:Name="SinceCalendar" VerticalAlignment="Bottom" Height="32" Padding="8,0">
        <FontIcon Glyph="&#xE787;" FontSize="16"/>
        <Button.Flyout>
          <Flyout Placement="Bottom">
            <CalendarView SelectionMode="Single"/>
          </Flyout>
        </Button.Flyout>
      </Button>
    </StackPanel>
    <StackPanel Orientation="Horizontal" Spacing="4">
      <TextBox x:Name="Until" Width="130"/>
      <Button x:Name="UntilCalendar" VerticalAlignment="Bottom" Height="32" Padding="8,0">
        <FontIcon Glyph="&#xE787;" FontSize="16"/>
        <Button.Flyout>
          <Flyout Placement="Bottom">
            <CalendarView SelectionMode="Single"/>
          </Flyout>
        </Button.Flyout>
      </Button>
    </StackPanel>
  </StackPanel>
  <TextBlock x:Name="Count" TextWrapping="Wrap" Visibility="Collapsed"
             Style="{{ThemeResource CaptionTextBlockStyle}}"
             Foreground="{{ThemeResource TextFillColorSecondaryBrush}}"/>
  <ContentControl x:Name="ListHost" HorizontalContentAlignment="Stretch" IsTabStop="False"/>
</StackPanel>"#,
        namespaces = crate::markup::NAMESPACES
    ))?;
    // The control that holds the list takes no Tab of its own: a content
    // control is a tab stop unless told otherwise, and the focus then stood
    // on nothing that a person sees or Narrator reads, between the Until
    // calendar and the first row.
    let list: ListView = crate::markup::load(&format!(
        r#"<ListView {namespaces} Height="300" SelectionMode="Single"/>"#,
        namespaces = crate::markup::NAMESPACES
    ))?;
    let (table, value) = crate::picture::list(
        ids::HISTORY_TABLE,
        tr!("History"),
        &list.cast::<UIElement>()?,
    )?;
    crate::markup::find::<_, ContentControl>(&panel, "ListHost")?
        .cast::<IContentControl>()?
        .SetContent(&table)?;

    let title = tr!("History");
    let dialog = crate::markup::dialog()?;
    identify(&dialog, ids::HISTORY_SHEET)?;
    AutomationProperties::SetName(&dialog, title)?;
    dialog.SetTitle(&PropertyValue::CreateString(title)?)?;
    dialog.cast::<IContentControl>()?.SetContent(&panel)?;

    let error: TextBlock = crate::markup::find(&panel, "Error")?;
    identify(&error, ids::HISTORY_ERROR)?;
    let count: TextBlock = crate::markup::find(&panel, "Count")?;
    identify(&count, ids::HISTORY_COUNT)?;
    let button = |name: &str, id: &str, caption: &str| -> Result<Button> {
        let button: Button = crate::markup::find(&panel, name)?;
        identify_named(&button, id, caption)?;
        button
            .cast::<IContentControl>()?
            .SetContent(&PropertyValue::CreateString(caption)?)?;
        Ok(button)
    };
    let undo_button = button("Undo", ids::HISTORY_UNDO, tr!("Undo Back to This Change"))?;
    ToolTipService::SetToolTip(
        &undo_button,
        &PropertyValue::CreateString(tr!("Undo this change and every change after it"))?,
    )?;
    let close = button("Close", ids::HISTORY_CLOSE, tr!("Close"))?;
    let date = |name: &str,
                id: &str,
                calendar_id: &str,
                days_id: &'static str,
                help: &str,
                edge: Edge|
     -> Result<DateField> {
        let text: TextBox = crate::markup::find(&panel, name)?;
        identify_named(&text, id, date_name(edge))?;
        text.SetHeader(&PropertyValue::CreateString(date_name(edge))?)?;
        // The empty text box shows today as the locale writes a day: an
        // example of what to type.
        text.SetPlaceholderText(&crate::when::today_text())?;
        crate::identify::help(&text, help)?;
        text.TextChanged(move |_, _| {
            if let Some(shell) = Shell::current() {
                typed(&shell, edge, false);
            }
        })?
        .forget();
        text.cast::<IUIElement>()?
            .KeyDown(move |_, args| {
                if let Some(args) = args.as_ref()
                    && matches!(args.Key(), Ok(VirtualKey::Enter))
                    && let Some(shell) = Shell::current()
                {
                    let _ = args.SetHandled(true);
                    typed(&shell, edge, true);
                }
            })?
            .forget();
        // The button shows an icon alone, so its name and its tooltip say
        // what it does.
        let open: Button = crate::markup::find(&panel, &format!("{name}Calendar"))?;
        identify_named(&open, calendar_id, tr!("Choose a day in a calendar"))?;
        ToolTipService::SetToolTip(
            &open,
            &PropertyValue::CreateString(tr!("Choose a day in a calendar"))?,
        )?;
        let flyout = open.Flyout()?;
        let days: CalendarView = flyout.cast::<IFlyout>()?.Content()?.cast()?;
        identify_named(&days, days_id, tr!("Choose a day in a calendar"))?;
        // Each day carries the identifier of its date, so that a test
        // finds a day whatever the words that Narrator reads for it.
        days.CalendarViewDayItemChanging(move |_, args| {
            let day = args
                .as_ref()
                .and_then(|args| args.Item().ok())
                .and_then(|item| Some((item.Date().ok()?, item)))
                .and_then(|(date, item)| {
                    let (year, month, day) = crate::when::day_at(crate::when::seconds(date))?;
                    Some((format!("{year:04}-{month:02}-{day:02}"), item))
                });
            if let Some((day, item)) = day {
                let _ = identify(&item, &ids::history_day(days_id, &day));
            }
        })?
        .forget();
        days.SelectedDatesChanged(move |_, _| {
            if let Some(shell) = Shell::current() {
                picked(&shell, edge);
            }
        })?
        .forget();
        flyout
            .Opening(move |_, _| {
                if let Some(shell) = Shell::current() {
                    opening(&shell, edge);
                }
            })?
            .forget();
        Ok(DateField {
            text,
            days,
            flyout,
            date: Cell::new(None),
        })
    };
    let since = date(
        "Since",
        ids::HISTORY_SINCE,
        ids::HISTORY_SINCE_CALENDAR,
        ids::HISTORY_SINCE_DAYS,
        tr!("List only the changes made on this day or later"),
        Edge::First,
    )?;
    let until = date(
        "Until",
        ids::HISTORY_UNTIL,
        ids::HISTORY_UNTIL_CALENDAR,
        ids::HISTORY_UNTIL_DAYS,
        tr!("List only the changes made on this day or earlier"),
        Edge::Last,
    )?;

    let view = Rc::new(HistoryView {
        list: list.clone(),
        value,
        count,
        error,
        undo: undo_button.clone(),
        since,
        until,
        rows: RefCell::new(Vec::new()),
        selected: Cell::new(None),
        filling: Cell::new(false),
    });
    shell.set_history_view(Some(view));
    refresh(shell);

    undo_button
        .cast::<IButtonBase>()?
        .Click(|_, _| {
            if let Some(shell) = Shell::current() {
                undo(&shell);
            }
        })?
        .forget();
    list.cast::<ISelector>()?
        .SelectionChanged(|_, _| {
            if let Some(shell) = Shell::current() {
                choose(&shell);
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
    // When the dialog goes, however it goes, the window stops filling it.
    dialog
        .Closed(|_, _| {
            if let Some(shell) = Shell::current() {
                shell.set_history_view(None);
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
