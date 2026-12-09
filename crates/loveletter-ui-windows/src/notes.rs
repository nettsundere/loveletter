//! The Notes sheet, where a person steers an agent. A person can:
//! - write a note about the glyph that the field names, a region of it
//!   typed in font units, or the preview's text, a selected part of it or
//!   one of its words;
//! - see every note, open and resolved, oldest first;
//! - choose one to put its glyph in the field, reopen or delete it, or undo
//!   exactly the change that resolved it.
//!
//! The sheet shows the same notes that `loveletter note list` shows, and
//! offers the same ops. It follows the font while it is up, whoever
//! changed it.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use loveletter_font::model::{NoteStatus, NoteTarget};
use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;
use windows_core::*;

use crate::bindings::*;
use crate::identify::{identify, identify_named};
use crate::shell::{ACTOR, Shell, plain_error};

/// One note as the list shows it, with what its buttons need.
#[derive(Debug, Clone)]
struct NoteRow {
    id: u64,
    line: String,
    /// The glyph that the note is about, if any.
    glyph: Option<String>,
    /// The change that resolved the note; `None` while it is open.
    resolved_by: Option<u64>,
}

/// The sheet's controls while it is up.
#[derive(Debug)]
pub struct NotesView {
    target: ComboBox,
    targets: RefCell<Vec<NoteTarget>>,
    text: TextBox,
    region: [TextBox; 4],
    /// The region that Mark Region marked, on the glyph that the field
    /// named then.
    marked: RefCell<Option<NoteTarget>>,
    /// The part of the preview's text that was selected when the sheet
    /// opened.
    selection: Option<String>,
    open_only: CheckBox,
    list: ListView,
    /// What the rows say, as the list's value.
    value: Rc<RefCell<String>>,
    error: TextBlock,
    delete: Button,
    reopen: Button,
    undo_change: Button,
    resolve: Button,
    rows: RefCell<Vec<NoteRow>>,
    selected: Cell<Option<u64>>,
    /// Set while the code fills a list, so that the fill does not look like
    /// a person's choice.
    filling: Cell<bool>,
    /// The name of each change that resolved a note, once read from the
    /// history; `None` for a change that is no longer in it.
    summaries: RefCell<BTreeMap<u64, Option<String>>>,
    /// The changes whose names are being read now.
    asked: RefCell<BTreeSet<u64>>,
}

impl NotesView {
    fn say(&self, words: &str) {
        let _ = self.error.SetText(words);
    }

    fn chosen_target(&self) -> Option<NoteTarget> {
        let index = self
            .target
            .cast::<ISelector>()
            .and_then(|s| s.SelectedIndex())
            .ok()?;
        self.targets
            .borrow()
            .get(usize::try_from(index).ok()?)
            .cloned()
    }

    fn select_target(&self, target: &NoteTarget) {
        let at = self.targets.borrow().iter().position(|t| t == target);
        if let Some(i) = at {
            self.filling.set(true);
            let _ = self
                .target
                .cast::<ISelector>()
                .and_then(|s| s.SetSelectedIndex(i32::try_from(i).unwrap_or(0)));
            self.filling.set(false);
        }
    }

    /// Offer these targets for a new note, keeping the chosen one when it
    /// is still offered.
    fn set_targets(&self, choices: &[(String, NoteTarget)]) {
        let wanted: Vec<NoteTarget> = choices.iter().map(|(_, t)| t.clone()).collect();
        if *self.targets.borrow() == wanted {
            return;
        }
        let chosen = self.chosen_target();
        self.filling.set(true);
        let _ = (|| -> Result<()> {
            let items = self.target.cast::<IItemsControl>()?.Items()?;
            items.Clear()?;
            for (title, _) in choices {
                items.Append(&PropertyValue::CreateString(title)?)?;
            }
            Ok(())
        })();
        *self.targets.borrow_mut() = wanted;
        let at = chosen
            .and_then(|c| self.targets.borrow().iter().position(|t| *t == c))
            .unwrap_or(0);
        let _ = self
            .target
            .cast::<ISelector>()
            .and_then(|s| s.SetSelectedIndex(i32::try_from(at).unwrap_or(0)));
        let _ = self
            .target
            .cast::<IControl>()
            .and_then(|c| c.SetIsEnabled(!choices.is_empty()));
        self.filling.set(false);
    }

    /// Show `rows`, one item each, and the whole list as the list's value.
    /// The chosen note stays chosen while it is listed.
    fn set_rows(&self, rows: Vec<NoteRow>) {
        let lines: Vec<String> = rows.iter().map(|r| r.line.clone()).collect();
        *self.value.borrow_mut() = ids::notes_value(&lines);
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
                        r#"<ListViewItem {namespaces}/>"#,
                        namespaces = crate::markup::NAMESPACES
                    ))?;
                    identify_named(&item, &ids::notes_row(i), &row.line)?;
                    item.cast::<IContentControl>()?
                        .SetContent(&PropertyValue::CreateString(&row.line)?)?;
                    if row.glyph.is_some() {
                        AutomationProperties::SetHelpText(
                            &item,
                            tr!("Open this note's glyph in the editor"),
                        )?;
                    }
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

    fn chosen(&self) -> Option<NoteRow> {
        let id = self.selected.get()?;
        self.rows.borrow().iter().find(|r| r.id == id).cloned()
    }

    /// Reopen and Undo That Change apply to a resolved note, Delete to any.
    fn enable_buttons(&self) {
        let chosen = self.chosen();
        let resolved = chosen.as_ref().is_some_and(|r| r.resolved_by.is_some());
        for (button, on) in [
            (&self.delete, chosen.is_some()),
            (&self.reopen, resolved),
            (&self.undo_change, resolved),
            (&self.resolve, chosen.is_some() && !resolved),
        ] {
            let _ = button.cast::<IControl>().and_then(|c| c.SetIsEnabled(on));
        }
    }

    /// The typed region, when all four fields hold numbers and the region
    /// has an area.
    fn region(&self) -> Option<(f64, f64, f64, f64)> {
        let mut v = [0.0; 4];
        for (slot, field) in v.iter_mut().zip(self.region.iter()) {
            *slot = field.Text().ok()?.to_string().trim().parse::<f64>().ok()?;
        }
        let [x, y, width, height] = v;
        (v.iter().all(|n| n.is_finite()) && width > 0.0 && height > 0.0)
            .then_some((x, y, width, height))
    }
}

fn target_label(target: &NoteTarget) -> String {
    match target {
        NoteTarget::Glyph { glyph } => ids::note_target_glyph(glyph),
        NoteTarget::Handle { glyph, handle } => ids::note_target_handle(handle, glyph),
        NoteTarget::Region {
            glyph,
            x,
            y,
            width,
            height,
        } => ids::note_target_region(*x, *y, *width, *height, glyph),
        NoteTarget::TextRun { text, .. } => ids::note_target_text(text),
    }
}

/// What a new note may be about: the glyph that the field names, the
/// region marked on it, and the preview's text, the part of it that was
/// selected and each of its words.
fn targets(shell: &Shell, view: &NotesView) -> Vec<(String, NoteTarget)> {
    let field = shell.field_text();
    let text = shell.preview_text();
    shell
        .of_font(|font| {
            let mut out = Vec::new();
            if font.glyph(&field).is_ok() {
                out.push((
                    ids::note_target_glyph(&field),
                    NoteTarget::Glyph {
                        glyph: field.clone(),
                    },
                ));
                if let Some(region) = view
                    .marked
                    .borrow()
                    .clone()
                    .filter(|r| r.glyph() == Some(field.as_str()))
                {
                    out.push((target_label(&region), region));
                }
            }
            if !text.trim().is_empty() {
                out.push((
                    ids::note_target_text(&text),
                    loveletter_font::notes::text_run(font, &text),
                ));
                if let Some(selected) = view.selection.as_ref() {
                    out.push((
                        ids::note_target_selection(selected),
                        loveletter_font::notes::text_run(font, selected),
                    ));
                }
                let words = loveletter_font::notes::word_runs(font, &text);
                if words.len() > 1 {
                    for (word, target) in words {
                        if !out.iter().any(|(_, t)| *t == target) {
                            out.push((ids::note_target_word(&word), target));
                        }
                    }
                }
            }
            out
        })
        .unwrap_or_default()
}

/// Every note as the sheet lists it, oldest first. A resolved note names
/// the change that answered it, once the sheet has read that change's name
/// from the history.
fn rows(shell: &Shell, view: &NotesView) -> Vec<NoteRow> {
    let open_only = view
        .open_only
        .cast::<IToggleButton>()
        .and_then(|t| t.IsChecked())
        .unwrap_or(false);
    shell
        .of_font(|font| {
            font.notes
                .iter()
                .filter(|n| !open_only || n.status == NoteStatus::Open)
                .map(|n| {
                    let target = target_label(&n.target);
                    let resolved_by = n.resolved_by.filter(|_| n.status == NoteStatus::Resolved);
                    let line = match resolved_by {
                        Some(by) => ids::note_resolved_line(
                            n.id,
                            by,
                            match view.summaries.borrow().get(&by) {
                                Some(read) => read.clone(),
                                None => Some(ids::note_change_reading().to_owned()),
                            }
                            .as_deref(),
                            &target,
                            &n.text,
                            &n.author,
                            n.resolution.as_deref(),
                        ),
                        None => ids::note_open_line(n.id, &target, &n.text, &n.author),
                    };
                    let glyph = match &n.target {
                        NoteTarget::TextRun { glyphs, .. } => glyphs.first().cloned(),
                        other => other.glyph().map(str::to_owned),
                    };
                    NoteRow {
                        id: n.id,
                        line,
                        glyph,
                        resolved_by,
                    }
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The font changed, or a control moved: make the sheet follow, and read
/// the names of the changes that a resolved note newly names. The history
/// of a long-lived font can reach a gigabyte, so they are read off the
/// main thread.
pub fn refresh(shell: &Shell) {
    let Some(view) = shell.notes_view() else {
        return;
    };
    let wanted = shell
        .of_font(loveletter_font::notes::resolving_changes)
        .unwrap_or_default();
    let unread: BTreeSet<u64> = wanted
        .into_iter()
        .filter(|id| !view.summaries.borrow().contains_key(id))
        .filter(|id| !view.asked.borrow().contains(id))
        .collect();
    if let (false, Some(root)) = (unread.is_empty(), shell.history_root()) {
        view.asked.borrow_mut().extend(unread.iter().copied());
        crate::long_work::off_main(
            shell,
            move || {
                loveletter_font::notes::change_summaries(&root, &unread).map(|read| (unread, read))
            },
            |shell, read| {
                let Some(view) = shell.notes_view() else {
                    return;
                };
                match read {
                    Ok((asked, found)) => {
                        let mut known = view.summaries.borrow_mut();
                        for id in asked {
                            view.asked.borrow_mut().remove(&id);
                            known.insert(id, found.get(&id).cloned());
                        }
                    }
                    Err(e) => {
                        view.asked.borrow_mut().clear();
                        view.say(&plain_error(tr!("Could not read the history"), &e));
                    }
                }
                refresh(shell);
            },
        );
    }
    view.set_targets(&targets(shell, &view));
    view.set_rows(rows(shell, &view));
}

fn add(shell: &Shell) {
    let Some(view) = shell.notes_view() else {
        return;
    };
    let Some(target) = view.chosen_target() else {
        return view.say(tr!(
            "Open a glyph in the editor, or type in the preview, to say what the note is about."
        ));
    };
    let created = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let text = view.text.Text().map(|t| t.to_string()).unwrap_or_default();
    let failed = tr!("Could not add the note");
    let added =
        shell.of_font(|font| loveletter_font::notes::add(font, target, &text, ACTOR, created));
    let (op, id) = match added {
        Some(Ok((op, note))) => (op, note.id),
        Some(Err(e)) => return view.say(&plain_error(failed, &e)),
        None => return,
    };
    match shell.op_execute(op, failed) {
        Ok(()) => {
            view.say("");
            let _ = view.text.SetText("");
            shell.set_last_change(&ids::note_added_line(id));
        }
        Err(words) => view.say(&words),
    }
}

/// Reopen or delete the chosen note: one recorded op each.
fn change(
    shell: &Shell,
    op_for: fn(&loveletter_font::Font, u64) -> loveletter_font::Result<loveletter_font::Op>,
) {
    let Some(view) = shell.notes_view() else {
        return;
    };
    let Some(row) = view.chosen() else {
        return view.say(tr!("Choose a note first."));
    };
    let failed = tr!("Could not change the note");
    match shell.of_font(|font| op_for(font, row.id)) {
        Some(Ok(op)) => match shell.op_execute(op, failed) {
            Ok(()) => view.say(""),
            Err(words) => view.say(&words),
        },
        Some(Err(e)) => view.say(&plain_error(failed, &e)),
        None => {}
    }
}

/// Undo That Change: undo exactly the entry that resolved the chosen note,
/// by its id, as `loveletter undo --id` does. The note's own resolution
/// sits on top of the change; both are undone, and the note opens again.
/// Resolve: `note resolve --by` the newest change in effect that is not a
/// note's own, made since the chosen note was written.
fn resolve(shell: &Shell) {
    let Some(view) = shell.notes_view() else {
        return;
    };
    let Some(id) = view
        .chosen()
        .filter(|r| r.resolved_by.is_none())
        .map(|r| r.id)
    else {
        return view.say(tr!("Choose an open note to resolve it."));
    };
    let by = match shell.of_session(|s| loveletter_font::notes::answering_change_in(s, id)) {
        Some(Ok(Some(by))) => by,
        Some(Ok(None)) => {
            return view.say(tr!(
                "Nothing changed since this note was written: make the change first, then resolve the note."
            ));
        }
        Some(Err(e)) => return view.say(&plain_error(tr!("Could not resolve the note"), &e)),
        None => return,
    };
    crate::long_work::later(
        shell,
        move |session| {
            let op = loveletter_font::notes::resolve(session.font(), id, by, None)?;
            session.execute(op)
        },
        move |shell, outcome| {
            let Some(view) = shell.notes_view() else {
                return;
            };
            match outcome {
                Ok(_) => {
                    view.say("");
                    shell.set_last_change(&ids::note_resolved_by_line(id, by));
                    shell.refresh();
                }
                Err(e) => view.say(&plain_error(tr!("Could not resolve the note"), &e)),
            }
        },
    );
}

fn undo_change(shell: &Shell) {
    let Some(view) = shell.notes_view() else {
        return;
    };
    let Some((id, by)) = view
        .chosen()
        .and_then(|r| r.resolved_by.map(|by| (r.id, by)))
    else {
        return view.say(tr!(
            "Choose a resolved note to undo the change that answered it."
        ));
    };
    crate::long_work::later(
        shell,
        move |session| {
            let ids = loveletter_font::notes::undo_answer_in(session, id, by)?;
            session.undo(&ids)
        },
        move |shell, outcome| {
            let Some(view) = shell.notes_view() else {
                return;
            };
            match outcome {
                Ok(undone) => {
                    view.say("");
                    let summary = undone
                        .iter()
                        .find(|e| e.id == by)
                        .map(|e| e.summary.clone())
                        .unwrap_or_default();
                    shell.set_last_change(&ids::undid_line(by, &summary));
                    shell.refresh();
                }
                Err(e) => view.say(&plain_error(tr!("Could not undo"), &e)),
            }
        },
    );
}

/// Mark Region: the typed region, on the glyph that the field names,
/// becomes a target of its own, offered and chosen.
fn mark_region(shell: &Shell) {
    let Some(view) = shell.notes_view() else {
        return;
    };
    let glyph = shell.field_text();
    if shell.of_font(|font| font.glyph(&glyph).is_ok()) != Some(true) {
        return view.say(tr!(
            "Type a glyph name first, or click a glyph in the grid."
        ));
    }
    let Some((x, y, width, height)) = view.region() else {
        return view.say(tr!(
            "A region needs four numbers: X, Y, width and height greater than 0."
        ));
    };
    view.say("");
    let region = NoteTarget::Region {
        glyph,
        x: x.round(),
        y: y.round(),
        width: width.round(),
        height: height.round(),
    };
    *view.marked.borrow_mut() = Some(region.clone());
    view.set_targets(&targets(shell, &view));
    view.select_target(&region);
}

/// A person chose a row: choose the note, and put its glyph in the field.
fn choose(shell: &Shell) {
    let Some(view) = shell.notes_view() else {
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
    view.selected.set(row.as_ref().map(|r| r.id));
    view.enable_buttons();
    view.say("");
    if let Some(glyph) = row.and_then(|r| r.glyph) {
        shell.name_in_field(&glyph);
        crate::editor::open(shell, &glyph);
    }
}

/// Font › Notes…
pub fn show() {
    let Some(shell) = Shell::current() else {
        return;
    };
    if shell.notes_view().is_some() {
        return;
    }
    if !shell.has_font() {
        shell.set_status(tr!("Open or create a font to write notes on it."));
        return;
    }
    if let Err(e) = build(&shell) {
        crate::log::line(&format!("the Notes sheet could not be shown: {e}"));
    }
}

fn build(shell: &Rc<Shell>) -> Result<()> {
    // The buttons that act on the chosen note stand above the list, as in
    // the Check window: the list can be long.
    let panel: StackPanel = crate::markup::load(&format!(
        r#"<StackPanel {namespaces} Spacing="12" MinWidth="520">
  <StackPanel Spacing="6">
    <TextBlock x:Name="AboutCaption"/>
    <ComboBox x:Name="Target" HorizontalAlignment="Stretch"/>
  </StackPanel>
  <Grid ColumnSpacing="8" RowSpacing="4">
    <Grid.ColumnDefinitions>
      <ColumnDefinition Width="*"/>
      <ColumnDefinition Width="*"/>
      <ColumnDefinition Width="*"/>
      <ColumnDefinition Width="*"/>
      <ColumnDefinition Width="Auto"/>
    </Grid.ColumnDefinitions>
    <Grid.RowDefinitions>
      <RowDefinition Height="Auto"/>
      <RowDefinition Height="Auto"/>
    </Grid.RowDefinitions>
    <TextBlock x:Name="XCaption"/>
    <TextBlock x:Name="YCaption" Grid.Column="1"/>
    <TextBlock x:Name="WidthCaption" Grid.Column="2"/>
    <TextBlock x:Name="HeightCaption" Grid.Column="3"/>
    <TextBox x:Name="X" Grid.Row="1"/>
    <TextBox x:Name="Y" Grid.Row="1" Grid.Column="1"/>
    <TextBox x:Name="Width" Grid.Row="1" Grid.Column="2"/>
    <TextBox x:Name="Height" Grid.Row="1" Grid.Column="3"/>
    <Button x:Name="MarkRegion" Grid.Row="1" Grid.Column="4"/>
  </Grid>
  <StackPanel Spacing="6">
    <TextBlock x:Name="NoteCaption"/>
    <Grid ColumnSpacing="8">
      <Grid.ColumnDefinitions>
        <ColumnDefinition Width="*"/>
        <ColumnDefinition Width="Auto"/>
      </Grid.ColumnDefinitions>
      <TextBox x:Name="Text"/>
      <Button x:Name="Add" Grid.Column="1"/>
    </Grid>
  </StackPanel>
  <CheckBox x:Name="OpenOnly"/>
  <Grid ColumnSpacing="8">
    <Grid.ColumnDefinitions>
      <ColumnDefinition Width="Auto"/>
      <ColumnDefinition Width="Auto"/>
      <ColumnDefinition Width="Auto"/>
      <ColumnDefinition Width="Auto"/>
      <ColumnDefinition Width="*"/>
      <ColumnDefinition Width="Auto"/>
    </Grid.ColumnDefinitions>
    <Button x:Name="Delete"/>
    <Button x:Name="Reopen" Grid.Column="1"/>
    <Button x:Name="UndoChange" Grid.Column="2"/>
    <Button x:Name="Resolve" Grid.Column="3"/>
    <Button x:Name="Close" Grid.Column="5"/>
  </Grid>
  <TextBlock x:Name="Error" TextWrapping="Wrap"/>
  <ContentControl x:Name="ListHost" HorizontalContentAlignment="Stretch" IsTabStop="False"/>
</StackPanel>"#,
        namespaces = crate::markup::NAMESPACES
    ))?;
    let list: ListView = crate::markup::load(&format!(
        r#"<ListView {namespaces} Height="300" SelectionMode="Single"/>"#,
        namespaces = crate::markup::NAMESPACES
    ))?;
    let (table, value) =
        crate::picture::list(ids::NOTES_TABLE, tr!("Notes"), &list.cast::<UIElement>()?)?;
    crate::markup::find::<_, ContentControl>(&panel, "ListHost")?
        .cast::<IContentControl>()?
        .SetContent(&table)?;

    let title = tr!("Notes");
    let dialog = crate::markup::dialog()?;
    identify(&dialog, ids::NOTES_SHEET)?;
    AutomationProperties::SetName(&dialog, title)?;
    dialog.SetTitle(&PropertyValue::CreateString(title)?)?;
    dialog.cast::<IContentControl>()?.SetContent(&panel)?;

    let text_of = |name: &str, words: &str| -> Result<()> {
        crate::markup::find::<_, TextBlock>(&panel, name)?.SetText(words)
    };
    text_of("AboutCaption", tr!("About:"))?;
    text_of("NoteCaption", tr!("Note:"))?;
    let target: ComboBox = crate::markup::find(&panel, "Target")?;
    identify_named(&target, ids::NOTES_TARGET, tr!("About:"))?;
    let mut region = Vec::new();
    for (name, id, words) in [
        ("X", ids::NOTES_REGION_X, tr!("X:")),
        ("Y", ids::NOTES_REGION_Y, tr!("Y:")),
        ("Width", ids::NOTES_REGION_WIDTH, tr!("Width:")),
        ("Height", ids::NOTES_REGION_HEIGHT, tr!("Height:")),
    ] {
        text_of(&format!("{name}Caption"), words)?;
        let field: TextBox = crate::markup::find(&panel, name)?;
        identify_named(&field, id, words)?;
        region.push(field);
    }
    let region: [TextBox; 4] = region.try_into().map_err(|_| Error::from_hresult(E_FAIL))?;
    let text: TextBox = crate::markup::find(&panel, "Text")?;
    identify_named(&text, ids::NOTES_TEXT, tr!("Note:"))?;
    let open_only: CheckBox = crate::markup::find(&panel, "OpenOnly")?;
    identify_named(&open_only, ids::NOTES_OPEN_ONLY, tr!("Open notes only"))?;
    open_only
        .cast::<IContentControl>()?
        .SetContent(&PropertyValue::CreateString(tr!("Open notes only"))?)?;
    let error: TextBlock = crate::markup::find(&panel, "Error")?;
    identify(&error, ids::NOTES_ERROR)?;
    let button = |name: &str, id: &str, caption: &str| -> Result<Button> {
        let button: Button = crate::markup::find(&panel, name)?;
        identify_named(&button, id, caption)?;
        button
            .cast::<IContentControl>()?
            .SetContent(&PropertyValue::CreateString(caption)?)?;
        Ok(button)
    };
    let mark = button("MarkRegion", ids::NOTES_MARK_REGION, tr!("Mark Region"))?;
    let add_button = button("Add", ids::NOTES_ADD, tr!("Add Note"))?;
    let delete = button("Delete", ids::NOTES_DELETE, tr!("Delete Note"))?;
    let reopen = button("Reopen", ids::NOTES_REOPEN, tr!("Reopen"))?;
    let undo = button(
        "UndoChange",
        ids::NOTES_UNDO_CHANGE,
        tr!("Undo That Change"),
    )?;
    let resolve_button = button("Resolve", ids::NOTES_RESOLVE, tr!("Resolve"))?;
    ToolTipService::SetToolTip(
        &resolve_button,
        &PropertyValue::CreateString(tr!(
            "Mark the chosen note answered by the newest change made since it was written"
        ))?,
    )?;
    let close = button("Close", ids::NOTES_CLOSE, tr!("Close"))?;

    let view = Rc::new(NotesView {
        target: target.clone(),
        targets: RefCell::new(Vec::new()),
        text: text.clone(),
        region,
        marked: RefCell::new(None),
        selection: shell.preview_selection(),
        open_only: open_only.clone(),
        list: list.clone(),
        value,
        error,
        delete: delete.clone(),
        reopen: reopen.clone(),
        undo_change: undo.clone(),
        resolve: resolve_button.clone(),
        rows: RefCell::new(Vec::new()),
        selected: Cell::new(None),
        filling: Cell::new(false),
        summaries: RefCell::new(BTreeMap::new()),
        asked: RefCell::new(BTreeSet::new()),
    });
    shell.set_notes_view(Some(view.clone()));
    refresh(shell);
    // A part of the preview that the person selected is most likely what
    // the note is about.
    if let Some(selected) = view.selection.clone()
        && let Some(target) =
            shell.of_font(|font| loveletter_font::notes::text_run(font, &selected))
    {
        view.select_target(&target);
    }

    let on = |act: fn(&Shell)| {
        move |_: Ref<IInspectable>, _: Ref<RoutedEventArgs>| {
            if let Some(shell) = Shell::current() {
                act(&shell);
            }
        }
    };
    mark.cast::<IButtonBase>()?.Click(on(mark_region))?.forget();
    add_button.cast::<IButtonBase>()?.Click(on(add))?.forget();
    delete
        .cast::<IButtonBase>()?
        .Click(on(|shell| change(shell, loveletter_font::notes::delete)))?
        .forget();
    reopen
        .cast::<IButtonBase>()?
        .Click(on(|shell| change(shell, loveletter_font::notes::reopen)))?
        .forget();
    undo.cast::<IButtonBase>()?.Click(on(undo_change))?.forget();
    resolve_button
        .cast::<IButtonBase>()?
        .Click(on(resolve))?
        .forget();
    open_only
        .cast::<IButtonBase>()?
        .Click(on(refresh))?
        .forget();
    // Return in the note's field adds the note.
    text.cast::<IUIElement>()?
        .KeyDown(|_, args| {
            if let Some(args) = args.as_ref()
                && matches!(args.Key(), Ok(VirtualKey::Enter))
            {
                let _ = args.SetHandled(true);
                if let Some(shell) = Shell::current() {
                    add(&shell);
                }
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
                shell.set_notes_view(None);
            }
        })?
        .forget();
    // The focus stays in the sheet when a closing menu takes it back.
    crate::form::focus_first(&dialog, &text.cast::<UIElement>()?)?;
    dialog
        .cast::<IUIElement>()?
        .SetXamlRoot(&shell.xaml_root()?)?;
    let _shown = dialog.ShowAsync()?;
    Ok(())
}
