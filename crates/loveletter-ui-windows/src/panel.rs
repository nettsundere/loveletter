//! A sheet that stays open: fields, lists to choose from and lines of
//! text, then a row
//! of buttons that each make one change, and a button that closes the
//! sheet. After a change the sheet shows what the font has
//! now, so that a person can make several changes in a row (the parts of a
//! glyph, the marks on it). The layout is markup; the code names the
//! controls and wires the buttons.

use std::rc::Rc;

use windows_core::*;

use crate::bindings::*;
use crate::identify::{identify, identify_named};
use crate::shell::Shell;

/// One row above the buttons.
pub enum Part {
    /// A text field under its caption.
    Field {
        caption: String,
        id: &'static str,
        start: String,
        placeholder: String,
        help: String,
    },
    /// A field that names a file, under its caption, with a button beside
    /// it that shows the file picker and writes the chosen path in.
    Path {
        caption: String,
        id: &'static str,
        button_id: &'static str,
        button_caption: String,
        /// What the button chooses: a file to read, a folder, or a file
        /// to write.
        kind: PathKind,
    },
    /// A list to choose one item from, under its caption.
    Choice { caption: String, id: &'static str },
    /// A check box with its caption beside it.
    Check { caption: String, id: &'static str },
    /// A picture that the sheet draws, `height` pixels high, which a
    /// screen reader reads by `words` and a test by its value.
    Picture {
        id: &'static str,
        words: String,
        height: u32,
    },
    /// A line of text that the sheet writes, under its caption. A line
    /// without an identifier is help that the sheet does not change.
    Text { caption: String, id: &'static str },
}

/// What the button beside a path field chooses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathKind {
    /// A file to read, with the file picker.
    Open,
    /// A folder, with the folder picker.
    Folder,
    /// A file to write, with the save picker.
    Save,
}

/// A text field with nothing in it.
pub fn field(caption: &str, id: &'static str, placeholder: &str) -> Part {
    Part::Field {
        caption: caption.to_owned(),
        id,
        start: String::new(),
        placeholder: placeholder.to_owned(),
        help: String::new(),
    }
}

/// A button that makes one change.
pub struct Action {
    pub id: &'static str,
    pub caption: String,
    pub help: String,
}

/// What the sheet holds.
pub struct Panel {
    pub sheet_id: &'static str,
    pub title: String,
    pub parts: Vec<Part>,
    pub error_id: &'static str,
    pub actions: Vec<Action>,
    pub close_id: &'static str,
    pub close_caption: String,
}

enum Slot {
    Field(TextBox),
    Choice(ComboBox),
    Check(CheckBox),
    Text(TextBlock),
    Picture(Rc<crate::picture::Picture>),
}

/// The sheet while it is up: what its code reads and writes.
pub struct Open {
    slots: Vec<Slot>,
    /// The caption over each part.
    captions: Vec<TextBlock>,
    error: TextBlock,
    buttons: Vec<Button>,
    /// The button that closes the sheet.
    close: std::cell::RefCell<Option<Button>>,
    /// While work that the sheet started runs: what calls it off. The
    /// button that closes the sheet calls the work off instead.
    stop: std::cell::RefCell<Option<Box<dyn Fn()>>>,
    dialog: ContentDialog,
    /// Set while the sheet's own code fills a list, so that the fill does
    /// not look like a person's choice.
    filling: std::cell::Cell<bool>,
    /// Set once the dialog has closed, however it closed.
    closed: std::cell::Cell<bool>,
}

impl Open {
    /// What the field `part` holds.
    pub fn text(&self, part: usize) -> String {
        match self.slots.get(part) {
            Some(Slot::Field(entry)) => entry.Text().map(|t| t.to_string()).unwrap_or_default(),
            _ => String::new(),
        }
    }

    /// Whether the check box `part` is ticked.
    pub fn ticked(&self, part: usize) -> bool {
        match self.slots.get(part) {
            Some(Slot::Check(check)) => check
                .cast::<IToggleButton>()
                .and_then(|t| t.IsChecked())
                .unwrap_or(false),
            _ => false,
        }
    }

    /// Caption the button that closes the sheet anew (Cancel becomes Close
    /// once the sheet has something to say).
    pub fn caption_close(&self, words: &str) {
        if let Some(close) = self.close.borrow().as_ref() {
            let _ = close
                .cast::<IContentControl>()
                .and_then(|c| c.SetContent(&PropertyValue::CreateString(words)?));
            let _ = AutomationProperties::SetName(close, words);
        }
    }

    /// Which item the list `part` shows.
    pub fn chosen(&self, part: usize) -> usize {
        match self.slots.get(part) {
            Some(Slot::Choice(list)) => list
                .cast::<ISelector>()
                .and_then(|s| s.SelectedIndex())
                .ok()
                .and_then(|i| usize::try_from(i).ok())
                .unwrap_or(0),
            _ => 0,
        }
    }

    /// Give the list `part` these items, with the one at `chosen` shown,
    /// and say whether a person can choose from it.
    pub fn set_items(&self, part: usize, items: &[String], chosen: usize, enabled: bool) {
        let Some(Slot::Choice(list)) = self.slots.get(part) else {
            return;
        };
        self.filling.set(true);
        let _ = (|| -> Result<()> {
            let into = list.cast::<IItemsControl>()?.Items()?;
            into.Clear()?;
            for item in items {
                into.Append(&PropertyValue::CreateString(item)?)?;
            }
            list.cast::<ISelector>()?
                .SetSelectedIndex(i32::try_from(chosen).unwrap_or(0))?;
            list.cast::<IControl>()?.SetIsEnabled(enabled)
        })();
        self.filling.set(false);
    }

    /// Show the item at `chosen` in the list `part`.
    pub fn choose(&self, part: usize, chosen: usize) {
        if let Some(Slot::Choice(list)) = self.slots.get(part) {
            self.filling.set(true);
            let _ = list
                .cast::<ISelector>()
                .and_then(|s| s.SetSelectedIndex(i32::try_from(chosen).unwrap_or(0)));
            self.filling.set(false);
        }
    }

    /// Write `text` into the field `part`.
    pub fn set_field(&self, part: usize, text: &str) {
        if let Some(Slot::Field(entry)) = self.slots.get(part) {
            self.filling.set(true);
            let _ = entry.SetText(text);
            self.filling.set(false);
        }
    }

    /// Whether the sheet is still up. Work that ends after a person closed
    /// the sheet drops its result.
    pub fn is_open(&self) -> bool {
        !self.closed.get()
    }

    /// Draw `scene` (or nothing) in the picture `part`, and report `value`
    /// as what it shows.
    pub fn show_picture(
        &self,
        part: usize,
        scene: Option<loveletter_render::Scene>,
        value: String,
    ) {
        if let Some(Slot::Picture(picture)) = self.slots.get(part) {
            let _ = picture.show(scene, value);
        }
    }

    /// Write the line `part`.
    pub fn set_text(&self, part: usize, words: &str) {
        if let Some(Slot::Text(line)) = self.slots.get(part) {
            let _ = line.SetText(words);
        }
    }

    /// Caption the field `part` anew, and say whether it takes a value. The
    /// name that a screen reader reads for the field follows the caption.
    pub fn recaption(&self, part: usize, words: &str, enabled: bool) {
        if let Some(caption) = self.captions.get(part) {
            let _ = caption.SetText(words);
        }
        if let Some(Slot::Field(entry)) = self.slots.get(part) {
            let _ = AutomationProperties::SetName(entry, words.trim_end_matches([':', '：']));
            let _ = entry
                .cast::<IControl>()
                .and_then(|c| c.SetIsEnabled(enabled));
        }
    }

    /// Say whether a person can type in the field, or choose in the list,
    /// `part`.
    pub fn enable(&self, part: usize, on: bool) {
        let control = match self.slots.get(part) {
            Some(Slot::Field(entry)) => entry.cast::<IControl>(),
            Some(Slot::Choice(list)) => list.cast::<IControl>(),
            _ => return,
        };
        let _ = control.and_then(|c| c.SetIsEnabled(on));
    }

    /// Note that work that the sheet started runs, and what calls it off;
    /// `None` once it is over.
    pub fn set_working(&self, stop: Option<Box<dyn Fn()>>) {
        *self.stop.borrow_mut() = stop;
    }

    /// Close the sheet.
    pub fn close(&self) {
        let _ = self.dialog.Hide();
    }

    /// Say why a change was refused, or nothing.
    pub fn say(&self, words: &str) {
        let _ = self.error.SetText(words);
    }

    /// Offer the button `action`, or grey it out.
    pub fn offer(&self, action: usize, offered: bool) {
        if let Some(button) = self.buttons.get(action) {
            let _ = button
                .cast::<IControl>()
                .and_then(|c| c.SetIsEnabled(offered));
        }
    }
}

/// Show `panel` over the window of `shell`. `opened` fills the sheet once;
/// `chose` runs when a person chooses in a list or types in a field, with
/// the index of that part; `act` runs when a person presses the button with that index.
pub fn show(
    shell: &Rc<Shell>,
    panel: Panel,
    opened: impl FnOnce(&Shell, &Open),
    chose: impl Fn(&Shell, &Open, usize) + 'static,
    act: impl Fn(&Shell, &Rc<Open>, usize) + 'static,
) -> Result<()> {
    // The layout: each part under its caption, then the error, then the
    // buttons, with the one that closes the sheet last.
    let mut rows = String::new();
    for (i, part) in panel.parts.iter().enumerate() {
        rows.push_str(&match part {
            Part::Field { .. } => format!(
                "    <TextBlock x:Name=\"Caption{i}\"/>\n    <TextBox x:Name=\"Part{i}\"/>\n"
            ),
            Part::Path { .. } => format!(
                "    <TextBlock x:Name=\"Caption{i}\"/>\n    <Grid ColumnSpacing=\"8\"><Grid.ColumnDefinitions><ColumnDefinition Width=\"*\"/><ColumnDefinition Width=\"Auto\"/></Grid.ColumnDefinitions><TextBox x:Name=\"Part{i}\"/><Button x:Name=\"Browse{i}\" Grid.Column=\"1\"/></Grid>\n"
            ),
            Part::Choice { .. } => format!(
                "    <TextBlock x:Name=\"Caption{i}\"/>\n    <ComboBox x:Name=\"Part{i}\" MinWidth=\"320\" HorizontalAlignment=\"Stretch\"/>\n"
            ),
            Part::Check { .. } => format!(
                "    <TextBlock x:Name=\"Caption{i}\" Visibility=\"Collapsed\"/>\n    <CheckBox x:Name=\"Part{i}\"/>\n"
            ),
            Part::Text { .. } => format!(
                "    <TextBlock x:Name=\"Caption{i}\"/>\n    <TextBlock x:Name=\"Part{i}\" TextWrapping=\"Wrap\" IsTextSelectionEnabled=\"True\"/>\n"
            ),
            Part::Picture { height, .. } => format!(
                "    <TextBlock x:Name=\"Caption{i}\" Visibility=\"Collapsed\"/>\n    <ContentControl x:Name=\"Part{i}\" Height=\"{height}\" HorizontalContentAlignment=\"Stretch\" VerticalContentAlignment=\"Stretch\" IsTabStop=\"False\"/>\n"
            ),
        });
    }
    let mut buttons = String::new();
    for i in 0..panel.actions.len() {
        buttons.push_str(&format!("    <Button x:Name=\"Action{i}\"/>\n"));
    }
    let root: StackPanel = crate::markup::load(&format!(
        r#"<StackPanel {namespaces} Spacing="12" MinWidth="480">
  <StackPanel Spacing="6">
{rows}  </StackPanel>
  <TextBlock x:Name="Error" TextWrapping="Wrap"/>
  <StackPanel Orientation="Horizontal" Spacing="8" HorizontalAlignment="Right">
{buttons}    <Button x:Name="Close"/>
  </StackPanel>
</StackPanel>"#,
        namespaces = crate::markup::NAMESPACES
    ))?;

    let dialog = crate::markup::dialog()?;
    identify(&dialog, panel.sheet_id)?;
    AutomationProperties::SetName(&dialog, &panel.title)?;
    dialog.SetTitle(&PropertyValue::CreateString(&panel.title)?)?;
    dialog.cast::<IContentControl>()?.SetContent(&root)?;

    let mut slots = Vec::new();
    let mut browse: Vec<(usize, Button, PathKind)> = Vec::new();
    let mut captions = Vec::new();
    let mut first: Option<TextBox> = None;
    for (i, part) in panel.parts.iter().enumerate() {
        let named = format!("Part{i}");
        let over: TextBlock = crate::markup::find(&root, &format!("Caption{i}"))?;
        captions.push(over.clone());
        let caption = |words: &str| -> Result<()> { over.SetText(words) };
        match part {
            Part::Field {
                caption: words,
                id,
                start,
                placeholder,
                help,
            } => {
                caption(words)?;
                let entry: TextBox = crate::markup::find(&root, &named)?;
                entry.SetText(start)?;
                entry.SetPlaceholderText(placeholder)?;
                identify_named(&entry, id, words)?;
                if !help.is_empty() {
                    AutomationProperties::SetHelpText(&entry, help)?;
                }
                if first.is_none() {
                    first = Some(entry.clone());
                }
                slots.push(Slot::Field(entry));
            }
            Part::Path {
                caption: words,
                id,
                button_id,
                button_caption,
                kind,
            } => {
                caption(words)?;
                let entry: TextBox = crate::markup::find(&root, &named)?;
                identify_named(&entry, id, words)?;
                let button: Button = crate::markup::find(&root, &format!("Browse{i}"))?;
                identify_named(&button, button_id, button_caption)?;
                button
                    .cast::<IContentControl>()?
                    .SetContent(&PropertyValue::CreateString(button_caption)?)?;
                browse.push((i, button, *kind));
                if first.is_none() {
                    first = Some(entry.clone());
                }
                slots.push(Slot::Field(entry));
            }
            Part::Check { caption: words, id } => {
                let check: CheckBox = crate::markup::find(&root, &named)?;
                identify_named(&check, id, words)?;
                check
                    .cast::<IContentControl>()?
                    .SetContent(&PropertyValue::CreateString(words)?)?;
                slots.push(Slot::Check(check));
            }
            Part::Choice { caption: words, id } => {
                caption(words)?;
                let list: ComboBox = crate::markup::find(&root, &named)?;
                identify_named(&list, id, words)?;
                slots.push(Slot::Choice(list));
            }
            Part::Text { caption: words, id } => {
                caption(words)?;
                let line: TextBlock = crate::markup::find(&root, &named)?;
                if !id.is_empty() {
                    identify(&line, id)?;
                }
                slots.push(Slot::Text(line));
            }
            Part::Picture { id, words, .. } => {
                let host: ContentControl = crate::markup::find(&root, &named)?;
                let picture = crate::picture::Picture::new(id, words)?;
                host.cast::<IContentControl>()?
                    .SetContent(&picture.element)?;
                slots.push(Slot::Picture(picture));
            }
        }
    }
    let error: TextBlock = crate::markup::find(&root, "Error")?;
    identify(&error, panel.error_id)?;
    let button = |name: &str, id: &str, caption: &str, help: &str| -> Result<Button> {
        let button: Button = crate::markup::find(&root, name)?;
        identify_named(&button, id, caption)?;
        if !help.is_empty() {
            AutomationProperties::SetHelpText(&button, help)?;
        }
        button
            .cast::<IContentControl>()?
            .SetContent(&PropertyValue::CreateString(caption)?)?;
        Ok(button)
    };
    let mut made = Vec::new();
    for (i, action) in panel.actions.iter().enumerate() {
        made.push(button(
            &format!("Action{i}"),
            action.id,
            &action.caption,
            &action.help,
        )?);
    }
    let open = Rc::new(Open {
        slots,
        captions,
        error,
        buttons: made,
        close: std::cell::RefCell::new(None),
        stop: std::cell::RefCell::new(None),
        dialog: dialog.clone(),
        filling: std::cell::Cell::new(false),
        closed: std::cell::Cell::new(false),
    });
    let watched = open.clone();
    dialog
        .Closed(move |_, _| watched.closed.set(true))?
        .forget();
    // A choice in a list, or a field typed in, goes to the sheet's code,
    // unless that code made it.
    let chose = Rc::new(chose);
    for (i, slot) in open.slots.iter().enumerate() {
        let (weak, by_person, chose) = (Rc::downgrade(shell), open.clone(), chose.clone());
        let tell = move || {
            if let Some(shell) = weak.upgrade()
                && !by_person.filling.get()
            {
                chose(&shell, &by_person, i);
            }
        };
        match slot {
            Slot::Choice(list) => list
                .cast::<ISelector>()?
                .SelectionChanged(move |_, _| tell())?
                .forget(),
            Slot::Field(entry) => entry.TextChanged(move |_, _| tell())?.forget(),
            Slot::Text(_) | Slot::Picture(_) => {}
            Slot::Check(check) => check
                .cast::<IButtonBase>()?
                .Click(move |_, _| tell())?
                .forget(),
        }
    }
    // A button beside a path field shows the picker and writes the chosen
    // file's path into the field.
    for (i, button, kind) in browse {
        let (weak, open) = (Rc::downgrade(shell), open.clone());
        button
            .cast::<IButtonBase>()?
            .Click(move |_, _| {
                if let Some(shell) = weak.upgrade() {
                    let named = open.text(i);
                    let open = open.clone();
                    let fill = move |path: std::path::PathBuf| {
                        open.set_field(i, &path.display().to_string());
                    };
                    match kind {
                        PathKind::Open => shell.pick_file(fill),
                        PathKind::Folder => shell.pick_folder(fill),
                        PathKind::Save => {
                            let name = std::path::Path::new(named.trim())
                                .file_name()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_default();
                            shell.pick_save(&name, fill);
                        }
                    }
                }
            })?
            .forget();
    }
    let act = Rc::new(act);
    for (i, pressed) in open.buttons.iter().enumerate() {
        let (weak, open, act) = (Rc::downgrade(shell), open.clone(), act.clone());
        pressed
            .cast::<IButtonBase>()?
            .Click(move |_, _| {
                if let Some(shell) = weak.upgrade() {
                    act(&shell, &open, i);
                }
            })?
            .forget();
    }
    let closing = dialog.clone();
    let close = button("Close", panel.close_id, &panel.close_caption, "")?;
    let stopping = open.clone();
    close
        .cast::<IButtonBase>()?
        .Click(move |_, _| {
            // While work runs, the button calls it off and the sheet stays.
            let stop = stopping.stop.borrow_mut().take();
            match stop {
                Some(stop) => stop(),
                None => {
                    let _ = closing.Hide();
                }
            }
        })?
        .forget();
    *open.close.borrow_mut() = Some(close);
    opened(shell, &open);

    // The keyboard starts in the first field, once the dialog is up.
    if let Some(first) = first {
        // The focus stays in the sheet when a closing menu takes it back.
        crate::form::focus_first(&dialog, &first.cast::<UIElement>()?)?;
    }
    dialog
        .cast::<IUIElement>()?
        .SetXamlRoot(&shell.xaml_root()?)?;
    let _shown = dialog.ShowAsync()?;
    Ok(())
}
