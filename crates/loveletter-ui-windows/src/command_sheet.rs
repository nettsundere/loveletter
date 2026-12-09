//! Font › More Commands…: the command sheet. It runs the commands that have
//! no control of their own. It is a page of the window, as Settings is: its
//! first view lists the commands, each titled by the first sentence of its
//! description, with the CLI's name for it under the title. A command opens
//! its own view. The fields there are the command's arguments, as
//! `loveletter schema` lists them, each in the WinUI control for its kind
//! (`loveletter_ui_ids::command_sheet`). A field for a glyph starts with the
//! glyph that the window shows. The reply shows under the fields as rows,
//! tables and pictures.
//!
//! The sheet runs the `loveletter` command on the open font, as an agent
//! does. A command that changes the font saves it as one change, so Undo
//! takes it back, and Preview runs it with `--dry-run` first.

use std::cell::RefCell;
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};

use loveletter_format::CommandRun;
use loveletter_ui_ids as ids;
use loveletter_ui_ids::command_sheet::{
    CommandForm, Field, FieldKind, FieldValue, ReplyPart, ReplyView,
};
use loveletter_ui_text::tr;
use windows_core::*;

use crate::bindings::*;
use crate::identify::{identify, identify_named, name};
use crate::shell::Shell;

/// The control of one field, by its kind.
#[derive(Debug, Clone)]
enum Control {
    Text(TextBox),
    Flag(CheckBox),
    Menu(ComboBox),
}

impl Control {
    fn element(&self) -> Result<UIElement> {
        match self {
            Control::Text(c) => c.cast(),
            Control::Flag(c) => c.cast(),
            Control::Menu(c) => c.cast(),
        }
    }

    fn dependency_object(&self) -> Result<DependencyObject> {
        match self {
            Control::Text(c) => c.cast(),
            Control::Flag(c) => c.cast(),
            Control::Menu(c) => c.cast(),
        }
    }

    fn focus(&self) {
        if let Ok(element) = self.element() {
            let _ = element.Focus(FocusState::Programmatic);
        }
    }
}

/// A command that runs off the main thread.
#[derive(Debug)]
struct Running {
    stop: Arc<AtomicBool>,
    done: mpsc::Receiver<loveletter_font::Result<CommandRun>>,
    line: Vec<String>,
    preview: bool,
    changes_font: bool,
    command: String,
    /// The last progress line that the command reported.
    progress: Arc<Mutex<Option<String>>>,
}

/// The view of one command: its fields and its reply.
#[derive(Debug)]
struct CommandView {
    form: CommandForm,
    controls: Vec<Control>,
    /// Where the reply's rows, tables and pictures go.
    reply: StackPanel,
}

/// The sheet: a page over the window's content.
#[derive(Debug)]
pub struct CommandSheet {
    shell: Weak<Shell>,
    /// The layer to put over the window's content.
    pub pane: UserControl,
    title: TextBlock,
    /// What the page shows: the list of commands, or one command's view.
    body: StackPanel,
    error: TextBlock,
    next_step: TextBlock,
    status: TextBlock,
    working: StackPanel,
    ring: ProgressRing,
    progress: TextBlock,
    run: Button,
    preview: Button,
    close: Button,
    forms: RefCell<Vec<CommandForm>>,
    view: RefCell<Option<Rc<CommandView>>>,
    running: RefCell<Option<Running>>,
    /// The glyph that the window shows, which a glyph field starts with.
    glyph: RefCell<String>,
}

fn thickness(left: f64, top: f64, right: f64, bottom: f64) -> Thickness {
    Thickness {
        left,
        top,
        right,
        bottom,
    }
}

fn children(panel: &StackPanel) -> Result<UIElementCollection> {
    panel.cast::<IPanel>()?.Children()
}

fn stack(spacing: f64) -> Result<StackPanel> {
    let panel = StackPanel::new()?;
    panel.SetSpacing(spacing)?;
    Ok(panel)
}

fn row(spacing: f64) -> Result<StackPanel> {
    let panel = stack(spacing)?;
    panel.SetOrientation(Orientation::Horizontal)?;
    Ok(panel)
}

/// A line of text that wraps and that a person can select.
fn line(text: &str) -> Result<TextBlock> {
    let block = TextBlock::new()?;
    block.SetText(text)?;
    block.SetTextWrapping(TextWrapping::Wrap)?;
    block.SetIsTextSelectionEnabled(true)?;
    Ok(block)
}

/// A line of text that is a little lighter than the text beside it.
fn quiet(text: &str) -> Result<TextBlock> {
    let block = line(text)?;
    block.cast::<IUIElement>()?.SetOpacity(0.7)?;
    Ok(block)
}

fn button(caption: &str, id: &str) -> Result<Button> {
    let button = Button::new()?;
    identify_named(&button, id, caption)?;
    button
        .cast::<IContentControl>()?
        .SetContent(&PropertyValue::CreateString(caption)?)?;
    Ok(button)
}

fn show<E: Interface>(element: &E, shown: bool) -> Result<()> {
    element.cast::<IUIElement>()?.SetVisibility(if shown {
        Visibility::Visible
    } else {
        Visibility::Collapsed
    })
}

fn enable<E: Interface>(control: &E, enabled: bool) -> Result<()> {
    control.cast::<IControl>()?.SetIsEnabled(enabled)
}

fn caption_of(button: &Button, caption: &str) -> Result<()> {
    name(button, caption)?;
    button
        .cast::<IContentControl>()?
        .SetContent(&PropertyValue::CreateString(caption)?)
}

impl CommandSheet {
    pub fn new(shell: &Rc<Shell>) -> Result<Rc<CommandSheet>> {
        let layer: Grid = crate::markup::load(&format!(
            r#"<Grid {namespaces}>
  <Grid.RowDefinitions>
    <RowDefinition Height="Auto"/>
    <RowDefinition Height="*"/>
    <RowDefinition Height="Auto"/>
  </Grid.RowDefinitions>
  <!-- The header: Back, and the page's title. -->
  <StackPanel Grid.Row="0" Orientation="Horizontal" Spacing="12" Margin="16,12,16,12">
    <Button x:Name="Back">
      <!-- The Back glyph of Segoe Fluent Icons. -->
      <TextBlock FontFamily="Segoe Fluent Icons" Text="&#xE72B;"/>
    </Button>
    <TextBlock x:Name="Title" FontSize="24" FontWeight="SemiBold" VerticalAlignment="Center"/>
  </StackPanel>
  <!-- The body scrolls: the list of commands, or a command's fields and its reply. -->
  <ScrollViewer Grid.Row="1" VerticalScrollBarVisibility="Auto">
    <StackPanel x:Name="Body" Spacing="8" Margin="16,0,16,8"/>
  </ScrollViewer>
  <!-- The bottom: what went wrong, the next step, what ran, what runs now, and the
       buttons in the Windows order: the action first, Close last. -->
  <StackPanel Grid.Row="2" Spacing="6" Margin="16,8,16,12">
    <TextBlock x:Name="Error" TextWrapping="Wrap" IsTextSelectionEnabled="True"/>
    <TextBlock x:Name="NextStep" TextWrapping="Wrap" IsTextSelectionEnabled="True"/>
    <TextBlock x:Name="Status" TextWrapping="Wrap" IsTextSelectionEnabled="True" Opacity="0.7"/>
    <StackPanel x:Name="Working" Orientation="Horizontal" Spacing="8" Visibility="Collapsed">
      <ProgressRing x:Name="Ring" IsActive="False"/>
      <TextBlock x:Name="Progress" VerticalAlignment="Center" TextTrimming="CharacterEllipsis"/>
    </StackPanel>
    <StackPanel Orientation="Horizontal" Spacing="8" HorizontalAlignment="Right">
      <Button x:Name="Run"/>
      <Button x:Name="Preview"/>
      <Button x:Name="Close"/>
    </StackPanel>
  </StackPanel>
</Grid>"#,
            namespaces = crate::markup::NAMESPACES
        ))?;
        layer
            .cast::<IPanel>()?
            .SetBackground(&crate::settings::page_background(&layer)?)?;
        let pane = crate::picture::pane(ids::COMMAND_SHEET, tr!("More Commands"), &layer.cast()?)?;
        show(&pane, false)?;

        // What the markup cannot know: the identifiers, and the captions in
        // the person's language.
        let back: Button = crate::markup::find(&layer, "Back")?;
        identify_named(&back, ids::COMMAND_SHEET_BACK, tr!("Back"))?;
        let title: TextBlock = crate::markup::find(&layer, "Title")?;
        title.SetText(tr!("More Commands"))?;
        let body: StackPanel = crate::markup::find(&layer, "Body")?;
        let error: TextBlock = crate::markup::find(&layer, "Error")?;
        identify(&error, ids::COMMAND_SHEET_ERROR)?;
        let next_step: TextBlock = crate::markup::find(&layer, "NextStep")?;
        identify(&next_step, ids::COMMAND_SHEET_NEXT_STEP)?;
        let status: TextBlock = crate::markup::find(&layer, "Status")?;
        identify(&status, ids::COMMAND_SHEET_STATUS)?;
        let working: StackPanel = crate::markup::find(&layer, "Working")?;
        let ring: ProgressRing = crate::markup::find(&layer, "Ring")?;
        let progress: TextBlock = crate::markup::find(&layer, "Progress")?;
        identify(&progress, ids::COMMAND_SHEET_PROGRESS)?;
        let captioned = |name: &str, caption: &str, id: &str| -> Result<Button> {
            let button: Button = crate::markup::find(&layer, name)?;
            identify(&button, id)?;
            caption_of(&button, caption)?;
            Ok(button)
        };
        let run = captioned("Run", tr!("Run"), ids::COMMAND_SHEET_RUN)?;
        let preview = captioned("Preview", tr!("Preview"), ids::COMMAND_SHEET_PREVIEW)?;
        ToolTipService::SetToolTip(
            &preview,
            &PropertyValue::CreateString(tr!("Run it without saving, to see what it would do"))?,
        )?;
        let close = captioned("Close", tr!("Close"), ids::COMMAND_SHEET_CLOSE)?;

        let sheet = Rc::new(CommandSheet {
            shell: Rc::downgrade(shell),
            pane,
            title,
            body,
            error,
            next_step,
            status,
            working,
            ring,
            progress,
            run,
            preview,
            close,
            forms: RefCell::new(Vec::new()),
            view: RefCell::new(None),
            running: RefCell::new(None),
            glyph: RefCell::new(String::new()),
        });

        let on = |f: fn(&Rc<CommandSheet>)| {
            let weak = Rc::downgrade(&sheet);
            move |_: Ref<'_, IInspectable>, _: Ref<'_, RoutedEventArgs>| {
                if let Some(sheet) = weak.upgrade() {
                    f(&sheet);
                }
            }
        };
        back.cast::<IButtonBase>()?
            .Click(on(|sheet| sheet.back()))?
            .forget();
        sheet
            .run
            .cast::<IButtonBase>()?
            .Click(on(|sheet| sheet.start(false)))?
            .forget();
        sheet
            .preview
            .cast::<IButtonBase>()?
            .Click(on(|sheet| sheet.start(true)))?
            .forget();
        sheet
            .close
            .cast::<IButtonBase>()?
            .Click(on(|sheet| sheet.close_or_stop()))?
            .forget();
        // Return runs the command, and Esc stops it or closes the sheet.
        let weak = Rc::downgrade(&sheet);
        sheet
            .pane
            .cast::<IUIElement>()?
            .KeyDown(move |_, args| {
                let (Some(sheet), Some(args)) = (weak.upgrade(), args.as_ref()) else {
                    return;
                };
                match args.Key() {
                    Ok(VirtualKey::Enter) if sheet.view.borrow().is_some() => {
                        let _ = args.SetHandled(true);
                        sheet.start(false);
                    }
                    Ok(VirtualKey::Escape) => {
                        let _ = args.SetHandled(true);
                        sheet.close_or_stop();
                    }
                    _ => {}
                }
            })?
            .forget();
        Ok(sheet)
    }

    /// Show the sheet with the list of commands that `forms` describes.
    pub fn open(self: &Rc<Self>, forms: Vec<CommandForm>, glyph: String) -> Result<()> {
        *self.forms.borrow_mut() = forms;
        *self.glyph.borrow_mut() = glyph;
        self.list()?;
        show(&self.pane, true)
    }

    fn hide(&self) {
        let _ = show(&self.pane, false);
        *self.view.borrow_mut() = None;
        if let Some(shell) = self.shell.upgrade() {
            shell.command_sheet_closed();
        }
    }

    /// The first view: every command, as a button that opens its view.
    fn list(self: &Rc<Self>) -> Result<()> {
        *self.view.borrow_mut() = None;
        self.title.SetText(tr!("More Commands"))?;
        self.error.SetText("")?;
        self.next_step.SetText("")?;
        self.status.SetText("")?;
        show(&self.run, false)?;
        show(&self.preview, false)?;
        let into = children(&self.body)?;
        into.Clear()?;
        let rows = stack(4.0)?;
        for form in self.forms.borrow().iter() {
            let open = Button::new()?;
            identify_named(
                &open,
                &ids::command_sheet::command_sheet_command_row(&form.command),
                &form.title,
            )?;
            open.cast::<IFrameworkElement>()?
                .SetHorizontalAlignment(HorizontalAlignment::Stretch)?;
            open.cast::<IControl>()?
                .SetHorizontalContentAlignment(HorizontalAlignment::Left)?;
            let words = stack(2.0)?;
            children(&words)?.Append(&line(&form.title)?)?;
            children(&words)?.Append(&quiet(&format!("loveletter {}", form.command))?)?;
            open.cast::<IContentControl>()?.SetContent(&words)?;
            ToolTipService::SetToolTip(&open, &PropertyValue::CreateString(&form.description)?)?;
            let weak = Rc::downgrade(self);
            let form = form.clone();
            open.cast::<IButtonBase>()?
                .Click(move |_, _| {
                    if let Some(sheet) = weak.upgrade() {
                        let _ = sheet.open_command(form.clone());
                    }
                })?
                .forget();
            children(&rows)?.Append(&open)?;
        }
        // A screen reader names the list in words.
        let list = crate::picture::pane(ids::COMMAND_SHEET_COMMAND, tr!("Command"), &rows.cast()?)?;
        into.Append(&list)?;
        self.close
            .cast::<IUIElement>()?
            .Focus(FocusState::Programmatic)?;
        Ok(())
    }

    /// A command was chosen: its view, with its fields.
    fn open_command(self: &Rc<Self>, form: CommandForm) -> Result<()> {
        if self.running.borrow().is_some() {
            return Ok(());
        }
        let start = form.start_values(Some(&self.glyph.borrow()));
        self.title.SetText(&form.title)?;
        self.error.SetText("")?;
        self.next_step.SetText("")?;
        self.status.SetText("")?;
        let into = children(&self.body)?;
        into.Clear()?;

        // What the command is: its name in the CLI and its description.
        let command_name = quiet(&format!("loveletter {}", form.command))?;
        command_name.SetFontFamily(&FontFamily::CreateInstanceWithName("Consolas")?)?;
        identify_named(&command_name, ids::COMMAND_SHEET_NAME, tr!("Command"))?;
        // The tests read the line as the control's value.
        AutomationProperties::SetName(&command_name, &format!("loveletter {}", form.command))?;
        into.Append(&command_name)?;
        let about = quiet(&form.description)?;
        identify(&about, ids::COMMAND_SHEET_ABOUT)?;
        into.Append(&about)?;

        let mut controls = Vec::new();
        for (i, field) in form.fields.iter().enumerate() {
            let (control, shown) = self.control_for(field, start.get(i))?;
            into.Append(&shown)?;
            controls.push(control);
        }
        let reply = stack(6.0)?;
        let reply_pane =
            crate::picture::pane(ids::COMMAND_SHEET_REPLY, tr!("Reply"), &reply.cast()?)?;
        into.Append(&reply_pane)?;

        show(&self.run, true)?;
        show(&self.preview, form.changes_font)?;
        let view = Rc::new(CommandView {
            form,
            controls,
            reply,
        });
        // Every change to a field greys out the fields that it rules out,
        // and brings back the ones that it no longer does.
        for control in &view.controls {
            let weak = Rc::downgrade(self);
            let follow = move || {
                if let Some(sheet) = weak.upgrade() {
                    sheet.follow_fields();
                }
            };
            match control {
                Control::Text(field) => {
                    field
                        .TextChanged(move |_, _| {
                            follow();
                        })?
                        .forget();
                }
                Control::Flag(check) => {
                    let toggle = check.cast::<IToggleButton>()?;
                    let again = follow.clone();
                    toggle
                        .Checked(move |_, _| {
                            again();
                        })?
                        .forget();
                    toggle
                        .Unchecked(move |_, _| {
                            follow();
                        })?
                        .forget();
                }
                Control::Menu(menu) => {
                    menu.cast::<ISelector>()?
                        .SelectionChanged(move |_, _| {
                            follow();
                        })?
                        .forget();
                }
            }
        }
        *self.view.borrow_mut() = Some(view.clone());
        self.follow_fields();
        // The keyboard starts in the first field, or on Run when the
        // command takes nothing.
        match view.controls.first() {
            Some(control) => control.focus(),
            None => {
                let _ = self
                    .run
                    .cast::<IUIElement>()?
                    .Focus(FocusState::Programmatic);
            }
        }
        Ok(())
    }

    /// The control for one field, filled with its start value, and what
    /// the page shows for it: the control under its caption.
    fn control_for(
        self: &Rc<Self>,
        field: &Field,
        start: Option<&FieldValue>,
    ) -> Result<(Control, UIElement)> {
        let text = match start {
            Some(FieldValue::Text(t)) => t.clone(),
            _ => String::new(),
        };
        let caption = field.caption.trim_end_matches(':');
        let (control, shown): (Control, UIElement) = match field.kind {
            FieldKind::Flag => {
                let check = CheckBox::new()?;
                check
                    .cast::<IContentControl>()?
                    .SetContent(&PropertyValue::CreateString(caption)?)?;
                (Control::Flag(check.clone()), check.cast()?)
            }
            FieldKind::Choice => {
                let menu = ComboBox::new()?;
                let items = menu.cast::<IItemsControl>()?.Items()?;
                for item in field.menu_items() {
                    items.Append(&PropertyValue::CreateString(&item)?)?;
                }
                menu.cast::<ISelector>()?
                    .SetSelectedIndex(i32::try_from(field.menu_start()).unwrap_or(0))?;
                menu.cast::<IFrameworkElement>()?.SetMinWidth(240.0)?;
                let under = stack(4.0)?;
                children(&under)?.Append(&line(caption)?)?;
                children(&under)?.Append(&menu)?;
                (Control::Menu(menu), under.cast()?)
            }
            _ => {
                let entry = TextBox::new()?;
                entry.SetText(&text)?;
                entry.SetPlaceholderText(&field.placeholder())?;
                if field.kind == FieldKind::Json {
                    entry
                        .cast::<IControl>()?
                        .SetFontFamily(&FontFamily::CreateInstanceWithName("Consolas")?)?;
                }
                let under = stack(4.0)?;
                children(&under)?.Append(&line(caption)?)?;
                if field.kind.is_path() {
                    let beside = Grid::new()?;
                    for width in [GridUnitType::Star, GridUnitType::Auto] {
                        let column = ColumnDefinition::new()?;
                        column.SetWidth(GridLength {
                            value: 1.0,
                            grid_unit_type: width,
                        })?;
                        beside.ColumnDefinitions()?.Append(&column)?;
                    }
                    beside.SetColumnSpacing(8.0)?;
                    let choose = self.choose_button(field, &entry)?;
                    Grid::SetColumn(&entry, 0)?;
                    Grid::SetColumn(&choose, 1)?;
                    let beside_children = beside.cast::<IPanel>()?.Children()?;
                    beside_children.Append(&entry)?;
                    beside_children.Append(&choose)?;
                    children(&under)?.Append(&beside)?;
                } else {
                    children(&under)?.Append(&entry)?;
                }
                (Control::Text(entry), under.cast()?)
            }
        };
        let object = control.dependency_object()?;
        identify_named(&object, &field.identifier(), caption)?;
        let tip = field.tooltip();
        if !tip.is_empty() {
            ToolTipService::SetToolTip(&object, &PropertyValue::CreateString(&tip)?)?;
            AutomationProperties::SetHelpText(&object, &tip)?;
        }
        Ok((control, shown))
    }

    /// Choose… beside a path field: the file picker fills the field.
    fn choose_button(&self, field: &Field, entry: &TextBox) -> Result<Button> {
        let asks = match field.kind {
            FieldKind::Folder => tr!("Choose a folder"),
            FieldKind::SavePath => tr!("Choose where to save"),
            _ => tr!("Choose a file"),
        };
        let choose = button(tr!("Choose\u{2026}"), &field.choose_identifier())?;
        ToolTipService::SetToolTip(&choose, &PropertyValue::CreateString(asks)?)?;
        let shell = self.shell.clone();
        let entry = entry.clone();
        let many = field.many;
        choose
            .cast::<IButtonBase>()?
            .Click(move |_, _| {
                let Some(shell) = shell.upgrade() else {
                    return;
                };
                let entry = entry.clone();
                shell.pick_file(move |path| {
                    let path = path.display().to_string();
                    let held = entry.Text().map(|t| t.to_string()).unwrap_or_default();
                    let _ = if many && !held.trim().is_empty() {
                        entry.SetText(&format!("{held}; {path}"))
                    } else {
                        entry.SetText(&path)
                    };
                });
            })?
            .forget();
        Ok(choose)
    }

    /// What the fields hold now, in the order of the form's fields.
    fn values(view: &CommandView) -> Vec<FieldValue> {
        view.controls
            .iter()
            .enumerate()
            .map(|(i, control)| match control {
                Control::Text(entry) => {
                    FieldValue::Text(entry.Text().map(|t| t.to_string()).unwrap_or_default())
                }
                Control::Flag(check) => FieldValue::On(
                    check
                        .cast::<IToggleButton>()
                        .and_then(|t| t.IsChecked())
                        .unwrap_or(false),
                ),
                Control::Menu(menu) => {
                    let index = menu
                        .cast::<ISelector>()
                        .and_then(|s| s.SelectedIndex())
                        .ok()
                        .and_then(|i| usize::try_from(i).ok())
                        .unwrap_or(0);
                    FieldValue::Text(
                        view.form
                            .fields
                            .get(i)
                            .map(|f| f.menu_value(index))
                            .unwrap_or_default(),
                    )
                }
            })
            .collect()
    }

    /// Grey out each field that a filled field rules out, with the reason
    /// first in its tooltip and its help text, so a screen reader says why.
    /// A field that nothing rules out any more comes back.
    fn follow_fields(&self) {
        let Some(view) = self.view.borrow().clone() else {
            return;
        };
        let reasons = view.form.ruled_out(&Self::values(&view));
        for ((field, control), reason) in view.form.fields.iter().zip(&view.controls).zip(reasons) {
            let tip = match &reason {
                Some(reason) if field.tooltip().is_empty() => reason.clone(),
                Some(reason) => format!("{reason}\n{}", field.tooltip()),
                None => field.tooltip(),
            };
            let Ok(object) = control.dependency_object() else {
                continue;
            };
            let _ = enable(&object, reason.is_none());
            let _ = AutomationProperties::SetHelpText(&object, &tip);
            if let Ok(words) = PropertyValue::CreateString(&tip) {
                let _ = ToolTipService::SetToolTip(&object, &words);
            }
        }
    }

    /// Run (or Preview): run the command with the fields as they are, off
    /// the main thread. A field that the command would refuse is named
    /// first, with the keyboard put in it.
    fn start(self: &Rc<Self>, preview: bool) {
        if self.running.borrow().is_some() {
            return;
        }
        let Some(view) = self.view.borrow().clone() else {
            return;
        };
        if preview && !view.form.changes_font {
            return;
        }
        let Some(place) = self.shell.upgrade().and_then(|s| s.place()) else {
            return;
        };
        let line = match view.form.command_line(&Self::values(&view)) {
            Ok(line) => line,
            Err(problem) => {
                let _ = self.error.SetText(&problem.message);
                let _ = name(&self.error, &problem.message);
                if let Some(i) = view
                    .form
                    .fields
                    .iter()
                    .position(|f| f.identifier() == problem.field)
                    && let Some(control) = view.controls.get(i)
                {
                    control.focus();
                }
                return;
            }
        };
        let stop = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(Mutex::new(None));
        let (tx, done) = mpsc::channel();
        {
            let line = line.clone();
            let stop = stop.clone();
            let progress = progress.clone();
            std::thread::spawn(move || {
                let ran = place.run_command(&line, preview, &stop, move |said| {
                    if let Ok(mut last) = progress.lock() {
                        *last = Some(said);
                    }
                });
                let _ = tx.send(ran);
            });
        }
        self.say(&self.error, "");
        self.say(&self.next_step, "");
        self.say(&self.status, "");
        let working = ids::command_sheet::running_line(&view.form.command);
        self.say(&self.progress, &working);
        let _ = show(&self.working, true);
        let _ = self.ring.SetIsActive(true);
        let _ = enable(&self.run, false);
        let _ = enable(&self.preview, false);
        let _ = caption_of(&self.close, tr!("Cancel"));
        *self.running.borrow_mut() = Some(Running {
            stop,
            done,
            line,
            preview,
            changes_font: view.form.changes_font,
            command: view.form.command.clone(),
            progress,
        });
    }

    /// Write `text` on a line, as what the eye reads and as what a screen
    /// reader and the tests read.
    fn say(&self, block: &TextBlock, text: &str) {
        let _ = block.SetText(text);
        let _ = name(block, text);
    }

    /// Close, or Cancel and Esc while a command runs: it stops, unless it
    /// is saving.
    fn close_or_stop(self: &Rc<Self>) {
        if let Some(running) = self.running.borrow().as_ref() {
            running.stop.store(true, Ordering::Relaxed);
            self.say(&self.progress, tr!("Stopping\u{2026}"));
            let _ = enable(&self.close, false);
            return;
        }
        self.hide();
    }

    /// Back: from a command to the list, and from the list to the window.
    fn back(self: &Rc<Self>) {
        if self.running.borrow().is_some() {
            return;
        }
        if self.view.borrow().is_some() {
            let _ = self.list();
        } else {
            self.hide();
        }
    }

    /// Show how far the command got, and its reply once it ends. The
    /// window's tick calls this.
    pub fn poll(self: &Rc<Self>) {
        let ended = {
            let guard = self.running.borrow();
            let Some(running) = guard.as_ref() else {
                return;
            };
            if let Ok(last) = running.progress.lock()
                && let Some(said) = last.as_ref()
                && !running.stop.load(Ordering::Relaxed)
            {
                self.say(&self.progress, said);
            }
            match running.done.try_recv() {
                Ok(ran) => ran,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => Err(loveletter_font::Error::new(
                    loveletter_font::ErrorCode::Internal,
                    "the command stopped answering",
                )),
            }
        };
        let Some(running) = self.running.borrow_mut().take() else {
            return;
        };
        let _ = self.ring.SetIsActive(false);
        let _ = show(&self.working, false);
        let _ = enable(&self.run, true);
        let _ = enable(&self.preview, true);
        let _ = enable(&self.close, true);
        let _ = caption_of(&self.close, tr!("Close"));
        let Some(view) = self.view.borrow().clone() else {
            return;
        };
        match ended {
            Ok(CommandRun::Replied(reply)) if reply["ok"] == true => {
                let shown = ids::command_sheet::reply_view(&reply["result"]);
                if let Err(e) = self.show_reply(&view, &shown) {
                    self.say(&self.error, &e.message());
                }
                self.say(
                    &self.status,
                    &ids::command_sheet::ran_line(&running.line, running.preview),
                );
                if running.changes_font
                    && !running.preview
                    && let Some(shell) = self.shell.upgrade()
                {
                    // The window takes the change in at once, and Undo names it.
                    shell.reload_now();
                }
            }
            Ok(CommandRun::Replied(reply)) => {
                let (message, next_step) = ids::command_sheet::error_view(&reply["error"]);
                self.say(&self.error, &message);
                self.say(&self.next_step, &next_step.unwrap_or_default());
            }
            Ok(CommandRun::Stopped) => {
                self.say(
                    &self.status,
                    &ids::command_sheet::stopped_line(&running.command),
                );
            }
            Err(e) => {
                self.say(
                    &self.error,
                    &crate::shell::plain_error(tr!("Could not run the command"), &e),
                );
            }
        }
    }

    /// Show a reply: its values as rows, each object inside it under a
    /// heading of its own, its lists of records as tables, and its pictures
    /// with words that say what they show.
    fn show_reply(&self, view: &CommandView, shown: &ReplyView) -> Result<()> {
        let into = children(&view.reply)?;
        into.Clear()?;
        let heading = |label: &str| -> Result<TextBlock> {
            let block = line(label)?;
            block.SetFontWeight(FontWeights::SemiBold()?)?;
            block
                .cast::<IFrameworkElement>()?
                .SetMargin(thickness(0.0, 8.0, 0.0, 0.0))?;
            Ok(block)
        };
        into.Append(&heading(tr!("Reply"))?)?;
        for part in &shown.parts {
            match part {
                ReplyPart::Row {
                    identifier,
                    label,
                    value,
                    ..
                } => {
                    let pair = row(12.0)?;
                    let words = quiet(label)?;
                    words.cast::<IFrameworkElement>()?.SetMinWidth(200.0)?;
                    let held = line(value)?;
                    // A screen reader reads the value; the tests read the
                    // same words as the control's value.
                    identify_named(&held, identifier, value)?;
                    AutomationProperties::SetHelpText(&held, label)?;
                    children(&pair)?.Append(&words)?;
                    children(&pair)?.Append(&held)?;
                    into.Append(&pair)?;
                }
                ReplyPart::Heading { label, .. } => {
                    into.Append(&heading(label)?)?;
                }
                ReplyPart::Table {
                    identifier,
                    label,
                    columns,
                    rows,
                } => {
                    into.Append(&heading(label)?)?;
                    into.Append(&table(identifier, label, columns, rows)?)?;
                }
                ReplyPart::Picture {
                    identifier,
                    label,
                    path,
                    alt,
                } => {
                    into.Append(&heading(label)?)?;
                    // The words that say what the picture shows, and where
                    // the picture is kept.
                    let words = stack(2.0)?;
                    children(&words)?.Append(&line(alt)?)?;
                    children(&words)?.Append(&quiet(path)?)?;
                    into.Append(&crate::picture::pane(identifier, alt, &words.cast()?)?)?;
                }
            }
        }
        if shown.left_out > 0 {
            into.Append(&quiet(&ids::command_sheet::left_out_line(shown.left_out))?)?;
        }
        self.say(
            &self.next_step,
            shown.next_step.as_deref().unwrap_or_default(),
        );
        Ok(())
    }
}

/// A list of records as a table: one column for each key, one row each.
fn table(
    identifier: &str,
    label: &str,
    columns: &[String],
    rows: &[Vec<String>],
) -> Result<UserControl> {
    crate::picture::pane(identifier, label, &table_grid(columns, rows)?.cast()?)
}

/// The grid of a table: a header row of `columns`, then one row each.
pub(crate) fn table_grid(columns: &[String], rows: &[Vec<String>]) -> Result<Grid> {
    let grid = Grid::new()?;
    grid.SetColumnSpacing(16.0)?;
    grid.SetRowSpacing(4.0)?;
    for _ in columns {
        let column = ColumnDefinition::new()?;
        column.SetWidth(GridLength {
            value: 1.0,
            grid_unit_type: GridUnitType::Auto,
        })?;
        grid.ColumnDefinitions()?.Append(&column)?;
    }
    for _ in 0..=rows.len() {
        let definition = RowDefinition::new()?;
        definition.SetHeight(GridLength {
            value: 1.0,
            grid_unit_type: GridUnitType::Auto,
        })?;
        grid.RowDefinitions()?.Append(&definition)?;
    }
    let cells = grid.cast::<IPanel>()?.Children()?;
    let put = |text: &str, r: usize, c: usize, head: bool| -> Result<()> {
        let cell = line(text)?;
        if head {
            cell.SetFontWeight(FontWeights::SemiBold()?)?;
        }
        Grid::SetRow(&cell, i32::try_from(r).unwrap_or(i32::MAX))?;
        Grid::SetColumn(&cell, i32::try_from(c).unwrap_or(i32::MAX))?;
        cells.Append(&cell)
    };
    for (c, title) in columns.iter().enumerate() {
        put(title, 0, c, true)?;
    }
    for (r, cells_of_row) in rows.iter().enumerate() {
        for (c, text) in cells_of_row.iter().enumerate().take(columns.len()) {
            put(text, r + 1, c, false)?;
        }
    }
    Ok(grid)
}
