//! The Compare Text window: the same text in labelled rows, one per
//! source, as `loveletter render rows` sets them. A source is a style of
//! the font, the font as it stood some changes ago, or another font (a file
//! or an installed font's name). The person types the text, adds and
//! removes rows, and sees the picture that the command drew. The app runs
//! the command off the main thread after every change to the rows, the text
//! or the size, and after every change to the font, whoever made it.
//!
//! The window stays open beside the main window, so that a person can edit
//! and watch the rows follow.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;
use windows_core::*;

use crate::bindings::*;
use crate::identify::{identify, identify_named};
use crate::shell::{Shell, plain_error};

/// What the source menu offers, item by item.
#[derive(Debug, Clone, PartialEq)]
enum SourceItem {
    /// A style of the family, by name.
    Style(String),
    /// The open style some changes ago; the value field says how many.
    ChangesAgo,
    /// Another font; the value field holds a file or an installed name.
    AnotherFont,
}

thread_local! {
    /// The window while it is open.
    static OPEN: RefCell<Option<Rc<View>>> = const { RefCell::new(None) };
}

struct View {
    window: Window,
    text: TextBox,
    size: TextBox,
    source: ComboBox,
    items: Vec<SourceItem>,
    value: TextBox,
    choose: Button,
    /// The next row's own caption; empty for the one that the command
    /// writes.
    caption: TextBox,
    list: StackPanel,
    list_value: Rc<RefCell<String>>,
    image: Image,
    picture_value: Rc<RefCell<String>>,
    status: TextBlock,
    /// The rows, top to bottom, as `render rows --row` names them.
    rows: RefCell<Vec<String>>,
    /// The picture shown now; it is deleted when the next one replaces it.
    shown: RefCell<Option<PathBuf>>,
    /// How many pictures this window has asked for: each goes to a file of
    /// its own, so that a new picture is never read from a cache of the
    /// old.
    pictures: Cell<u32>,
    /// One run at a time: a request while one runs is kept, and the rows
    /// are set again when it ends.
    running: Cell<bool>,
    again: Cell<bool>,
}

fn text_of(field: &TextBox) -> String {
    field.Text().map(|t| t.to_string()).unwrap_or_default()
}

fn enable<E: Interface>(control: &E, on: bool) {
    let _ = control.cast::<IControl>().and_then(|c| c.SetIsEnabled(on));
}

impl View {
    fn say(&self, words: &str) {
        let _ = self.status.SetText(words);
    }

    /// The em of every row, in pixels: what the size field holds, or the
    /// default size while it holds no number from 8 to 512.
    fn em(&self) -> f64 {
        text_of(&self.size)
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|v| (8.0..=512.0).contains(v))
            .unwrap_or(f64::from(ids::COMPARE_TEXT_DEFAULT_SIZE))
    }

    /// A file of its own for the next picture.
    fn next_picture(&self) -> PathBuf {
        let n = self.pictures.get() + 1;
        self.pictures.set(n);
        std::env::temp_dir().join(format!("loveletter-rows-{}-{}.png", std::process::id(), n))
    }

    /// The source chosen in the menu.
    fn chosen(&self) -> Option<SourceItem> {
        let index = self
            .source
            .cast::<ISelector>()
            .and_then(|s| s.SelectedIndex())
            .ok()
            .and_then(|i| usize::try_from(i).ok())?;
        self.items.get(index).cloned()
    }

    /// The value field and Choose… serve only the sources that take a
    /// value.
    fn follow_source(&self) {
        let chosen = self.chosen();
        let takes_value = matches!(
            chosen,
            Some(SourceItem::ChangesAgo | SourceItem::AnotherFont)
        );
        enable(&self.value, takes_value);
        enable(&self.choose, chosen == Some(SourceItem::AnotherFont));
        let value = text_of(&self.value);
        let _ = match chosen {
            Some(SourceItem::ChangesAgo) => {
                if value.trim().parse::<usize>().is_err() {
                    let _ = self.value.SetText("1");
                }
                self.value.SetPlaceholderText("1")
            }
            Some(SourceItem::AnotherFont) => {
                if value.trim().parse::<usize>().is_ok() {
                    let _ = self.value.SetText("");
                }
                self.value
                    .SetPlaceholderText(tr!("A font file or an installed font's name"))
            }
            _ => {
                let _ = self.value.SetText("");
                self.value.SetPlaceholderText("")
            }
        };
    }

    /// Show the rows in the list, one line and a Remove button each.
    fn rebuild_list(&self) -> Result<()> {
        let lines: Vec<String> = self
            .rows
            .borrow()
            .iter()
            .map(|r| ids::compare_text_row_line(r))
            .collect();
        *self.list_value.borrow_mut() = lines.join("\n");
        let children = self.list.cast::<IPanel>()?.Children()?;
        children.Clear()?;
        for (i, line) in lines.iter().enumerate() {
            let row: Grid = crate::markup::load(&format!(
                r#"<Grid {namespaces} ColumnSpacing="8">
  <Grid.ColumnDefinitions><ColumnDefinition Width="*"/><ColumnDefinition Width="Auto"/></Grid.ColumnDefinitions>
  <TextBlock x:Name="Line" VerticalAlignment="Center" TextTrimming="CharacterEllipsis"/>
  <Button x:Name="Remove" Grid.Column="1"/>
</Grid>"#,
                namespaces = crate::markup::NAMESPACES
            ))?;
            crate::markup::find::<_, TextBlock>(&row, "Line")?.SetText(line)?;
            let remove: Button = crate::markup::find(&row, "Remove")?;
            identify_named(
                &remove,
                &ids::compare_text_remove(i),
                &format!("{} {line}", tr!("Remove")),
            )?;
            remove
                .cast::<IContentControl>()?
                .SetContent(&PropertyValue::CreateString(tr!("Remove"))?)?;
            AutomationProperties::SetHelpText(&remove, tr!("Remove this row"))?;
            remove
                .cast::<IButtonBase>()?
                .Click(move |_, _| {
                    if let Some(view) = OPEN.with(|o| o.borrow().clone()) {
                        view.remove_row(i);
                    }
                })?
                .forget();
            children.Append(&row)?;
        }
        Ok(())
    }

    fn remove_row(&self, index: usize) {
        {
            let mut rows = self.rows.borrow_mut();
            if index >= rows.len() {
                return;
            }
            rows.remove(index);
        }
        let _ = self.rebuild_list();
        self.request();
    }

    /// Add Row: the row that the source menu and the value field name, with
    /// the caption typed, at the bottom. A value that names no source says
    /// what to type instead.
    fn add_row(&self) {
        let value = text_of(&self.value).trim().to_owned();
        let caption = text_of(&self.caption).trim().to_owned();
        if caption.contains('=') {
            self.say(tr!("A caption cannot hold \u{201c}=\u{201d}."));
            return;
        }
        let row = match self.chosen() {
            Some(SourceItem::Style(name)) => format!("style:{name}"),
            Some(SourceItem::ChangesAgo) => match value.parse::<usize>() {
                Ok(n) if n > 0 => format!("before:{n}"),
                _ => {
                    self.say(tr!(
                        "Type how many changes ago, a whole number of 1 or more."
                    ));
                    return;
                }
            },
            Some(SourceItem::AnotherFont) => {
                if value.is_empty() {
                    self.say(tr!(
                        "Type a font file or the name of an installed font, or press Choose\u{2026}."
                    ));
                    return;
                }
                format!("font:{value}")
            }
            None => return,
        };
        self.rows
            .borrow_mut()
            .push(ids::compare_text_row_source(&row, &caption));
        let _ = self.caption.SetText("");
        let _ = self.rebuild_list();
        self.request();
    }

    /// Set the rows: `render rows` through the loveletter command off the
    /// main thread, as an agent runs it. Nothing in the font changes.
    fn request(&self) {
        if self.running.get() {
            self.again.set(true);
            return;
        }
        self.again.set(false);
        let text = text_of(&self.text);
        if text.trim().is_empty() {
            self.say(tr!("Type the text to set in every row."));
            return;
        }
        let rows = self.rows.borrow().clone();
        if rows.is_empty() {
            self.say(tr!("Add a row to set the text in."));
            return;
        }
        let Some(shell) = Shell::current() else {
            return;
        };
        let size = self.em();
        let picture = self.next_picture();
        self.say(ids::compare_text_busy());
        self.running.set(true);
        let asked = picture.clone();
        crate::long_work::aside(
            &shell,
            move |place| place.text_rows(&text, &rows, size, &picture),
            move |_, ran| {
                let Some(view) = OPEN.with(|o| o.borrow().clone()) else {
                    // The window closed while the command ran: its picture
                    // goes.
                    let _ = std::fs::remove_file(&asked);
                    return;
                };
                view.running.set(false);
                match ran {
                    Ok(run) => view.show(&run),
                    Err(e) => {
                        view.say(&plain_error(tr!("Could not set the rows"), &e));
                        if view.shown.borrow().as_deref() != Some(asked.as_path()) {
                            let _ = std::fs::remove_file(&asked);
                        }
                    }
                }
                if view.again.get() {
                    view.request();
                }
            },
        );
    }

    /// Show what `render rows` set: its picture, what each row drew, and
    /// how many rows were set with the characters that each source lacks.
    fn show(&self, run: &loveletter_format::TextRowsRun) {
        let path = PathBuf::from(&run.path);
        let _ = (|| -> Result<()> {
            let uri = Uri::CreateUri(&format!(
                "file:///{}",
                path.display().to_string().replace('\\', "/")
            ))?;
            let source = BitmapImage::CreateInstanceWithUriSource(&uri)?;
            self.image
                .cast::<IImage>()?
                .SetSource(&source.cast::<ImageSource>()?)
        })();
        let drawn: Vec<(&str, &str, &str)> = run
            .rows
            .iter()
            .map(|r| (r.source.as_str(), r.label.as_str(), r.layout_sha.as_str()))
            .collect();
        *self.picture_value.borrow_mut() = ids::compare_text_picture_value(&drawn);
        let old = self.shown.replace(Some(path.clone()));
        if let Some(old) = old.filter(|old| *old != path) {
            let _ = std::fs::remove_file(old);
        }
        let lacking: Vec<(&str, &str)> = run
            .rows
            .iter()
            .filter(|r| !r.missing.is_empty())
            .map(|r| (r.source.as_str(), r.missing.as_str()))
            .collect();
        self.say(&ids::compare_text_status(run.rows.len(), &lacking));
    }
}

/// Close the window, when it is open.
pub fn close() {
    if let Some(view) = OPEN.with(|o| o.borrow_mut().take()) {
        let _ = view.window.Close();
    }
}

/// The font changed, here or in another process: the rows follow.
pub fn refresh() {
    if let Some(view) = OPEN.with(|o| o.borrow().clone()) {
        view.request();
    }
}

/// Font › Compare Text…: show the window, or bring it forward when it is
/// already up.
pub fn show() {
    let Some(shell) = Shell::current() else {
        return;
    };
    if let Some(view) = OPEN.with(|o| o.borrow().clone()) {
        let _ = view.window.Activate();
        return;
    }
    let Some((_, mut styles, style)) = shell.family_now() else {
        shell.set_status(tr!("Open or create a font to compare it."));
        return;
    };
    if styles.is_empty() {
        styles.push(style);
    }
    let mut text = shell.preview_text();
    if text.is_empty() {
        text = ids::PREVIEW_DEFAULT_TEXT.to_owned();
    }
    match build(&styles, &text) {
        Ok(view) => {
            OPEN.with(|o| *o.borrow_mut() = Some(view.clone()));
            view.request();
        }
        Err(e) => crate::log::line(&format!("the Compare Text window could not be shown: {e}")),
    }
}

fn build(styles: &[String], text: &str) -> Result<Rc<View>> {
    let root: Grid = crate::markup::load(&format!(
        r#"<Grid {namespaces} Padding="16" RowSpacing="10">
  <Grid.RowDefinitions>
    <RowDefinition Height="Auto"/>
    <RowDefinition Height="Auto"/>
    <RowDefinition Height="Auto"/>
    <RowDefinition Height="Auto"/>
    <RowDefinition Height="Auto"/>
    <RowDefinition Height="*"/>
    <RowDefinition Height="Auto"/>
  </Grid.RowDefinitions>
  <Grid ColumnSpacing="8">
    <Grid.ColumnDefinitions>
      <ColumnDefinition Width="Auto"/><ColumnDefinition Width="*"/><ColumnDefinition Width="Auto"/><ColumnDefinition Width="Auto"/>
    </Grid.ColumnDefinitions>
    <TextBlock x:Name="TextCaption" VerticalAlignment="Center"/>
    <TextBox x:Name="Text" Grid.Column="1"/>
    <TextBlock x:Name="SizeCaption" Grid.Column="2" VerticalAlignment="Center"/>
    <TextBox x:Name="Size" Grid.Column="3" Width="80"/>
  </Grid>
  <Grid Grid.Row="1" ColumnSpacing="8">
    <Grid.ColumnDefinitions>
      <ColumnDefinition Width="Auto"/><ColumnDefinition Width="Auto"/><ColumnDefinition Width="*"/><ColumnDefinition Width="Auto"/><ColumnDefinition Width="Auto"/>
    </Grid.ColumnDefinitions>
    <TextBlock x:Name="AddCaption" VerticalAlignment="Center"/>
    <ComboBox x:Name="Source" Grid.Column="1" MinWidth="180"/>
    <TextBox x:Name="Value" Grid.Column="2"/>
    <Button x:Name="Choose" Grid.Column="3"/>
    <Button x:Name="Add" Grid.Column="4" Style="{{ThemeResource AccentButtonStyle}}"/>
  </Grid>
  <Grid Grid.Row="2" ColumnSpacing="8">
    <Grid.ColumnDefinitions><ColumnDefinition Width="Auto"/><ColumnDefinition Width="*"/></Grid.ColumnDefinitions>
    <TextBlock x:Name="CaptionCaption" VerticalAlignment="Center"/>
    <TextBox x:Name="Caption" Grid.Column="1"/>
  </Grid>
  <TextBlock x:Name="RowsCaption" Grid.Row="3" Style="{{ThemeResource BodyStrongTextBlockStyle}}"/>
  <ContentControl x:Name="RowsHost" Grid.Row="4" MaxHeight="160" HorizontalContentAlignment="Stretch" IsTabStop="False"/>
  <ContentControl x:Name="PictureHost" Grid.Row="5" HorizontalContentAlignment="Stretch" VerticalContentAlignment="Stretch" IsTabStop="False"/>
  <Grid Grid.Row="6" ColumnSpacing="8">
    <Grid.ColumnDefinitions><ColumnDefinition Width="*"/><ColumnDefinition Width="Auto"/></Grid.ColumnDefinitions>
    <TextBlock x:Name="Status" TextWrapping="Wrap" VerticalAlignment="Center" Opacity="0.7"/>
    <Button x:Name="Close" Grid.Column="1"/>
  </Grid>
</Grid>"#,
        namespaces = crate::markup::NAMESPACES
    ))?;
    for (name, words) in [
        ("TextCaption", tr!("Text:")),
        ("SizeCaption", tr!("Size:")),
        ("AddCaption", tr!("Add row:")),
        ("CaptionCaption", tr!("Caption:")),
        ("RowsCaption", tr!("Rows")),
    ] {
        crate::markup::find::<_, TextBlock>(&root, name)?.SetText(words)?;
    }
    let field = |name: &str, id: &str, words: &str| -> Result<TextBox> {
        let field: TextBox = crate::markup::find(&root, name)?;
        identify_named(&field, id, words)?;
        Ok(field)
    };
    let text_field = field("Text", ids::COMPARE_TEXT_TEXT, tr!("Text:"))?;
    text_field.SetText(text)?;
    let size = field("Size", ids::COMPARE_TEXT_SIZE, tr!("Pixels per em"))?;
    size.SetText(&ids::COMPARE_TEXT_DEFAULT_SIZE.to_string())?;
    ToolTipService::SetToolTip(&size, &PropertyValue::CreateString(tr!("Pixels per em"))?)?;
    let mut items: Vec<SourceItem> = styles
        .iter()
        .map(|s| SourceItem::Style(s.clone()))
        .collect();
    items.push(SourceItem::ChangesAgo);
    items.push(SourceItem::AnotherFont);
    let source: ComboBox = crate::markup::find(&root, "Source")?;
    identify_named(
        &source,
        ids::COMPARE_TEXT_SOURCE,
        tr!("Source of the next row"),
    )?;
    let entries = source.cast::<IItemsControl>()?.Items()?;
    for item in &items {
        let title = match item {
            SourceItem::Style(name) => name.as_str(),
            SourceItem::ChangesAgo => ids::compare_text_changes_item(),
            SourceItem::AnotherFont => ids::compare_text_font_item(),
        };
        entries.Append(&PropertyValue::CreateString(title)?)?;
    }
    source.cast::<ISelector>()?.SetSelectedIndex(0)?;
    let value = field(
        "Value",
        ids::COMPARE_TEXT_VALUE,
        tr!("A font file or an installed font's name"),
    )?;
    let caption = field("Caption", ids::COMPARE_TEXT_CAPTION, tr!("Caption:"))?;
    caption.SetPlaceholderText(tr!("Optional: the name over the row"))?;
    AutomationProperties::SetHelpText(
        &caption,
        tr!(
            "A caption of your own for the next row, such as before; left empty, the caption names the source"
        ),
    )?;
    let button = |name: &str, id: &str, words: &str, help: &str| -> Result<Button> {
        let button: Button = crate::markup::find(&root, name)?;
        identify_named(&button, id, words)?;
        button
            .cast::<IContentControl>()?
            .SetContent(&PropertyValue::CreateString(words)?)?;
        if !help.is_empty() {
            AutomationProperties::SetHelpText(&button, help)?;
        }
        Ok(button)
    };
    let choose = button(
        "Choose",
        ids::COMPARE_TEXT_CHOOSE,
        tr!("Choose\u{2026}"),
        tr!(
            "Choose a font to set the row in: a .designspace, a .ufo, or a built font (.ttf, .otf or .ttc)"
        ),
    )?;
    let add = button(
        "Add",
        ids::COMPARE_TEXT_ADD,
        tr!("Add Row"),
        tr!("The same text in a style, the font some changes ago, or another font, one row each"),
    )?;
    let close = button("Close", ids::COMPARE_TEXT_CLOSE, tr!("Close"), "")?;
    let rows_scroller: UIElement = crate::markup::load(&format!(
        r#"<ScrollViewer {namespaces} VerticalScrollBarVisibility="Auto">
  <StackPanel x:Name="Rows" Spacing="4"/>
</ScrollViewer>"#,
        namespaces = crate::markup::NAMESPACES
    ))?;
    let list: StackPanel = crate::markup::find(&rows_scroller, "Rows")?;
    let (rows_list, list_value) =
        crate::picture::list(ids::COMPARE_TEXT_ROWS, tr!("Rows"), &rows_scroller)?;
    crate::markup::find::<_, ContentControl>(&root, "RowsHost")?
        .cast::<IContentControl>()?
        .SetContent(&rows_list)?;
    let picture_scroller: ScrollViewer = crate::markup::load(&format!(
        r#"<ScrollViewer {namespaces} HorizontalScrollBarVisibility="Auto" VerticalScrollBarVisibility="Auto" HorizontalScrollMode="Enabled" MinHeight="240">
  <Image x:Name="Picture" Stretch="None" HorizontalAlignment="Left" VerticalAlignment="Top"/>
</ScrollViewer>"#,
        namespaces = crate::markup::NAMESPACES
    ))?;
    let image: Image = crate::markup::find(&picture_scroller, "Picture")?;
    let (picture, picture_value) = crate::picture::shown_file(
        ids::COMPARE_TEXT_PICTURE,
        tr!("Text rows"),
        &picture_scroller.cast::<UIElement>()?,
    )?;
    *picture_value.borrow_mut() = "-".to_owned();
    crate::markup::find::<_, ContentControl>(&root, "PictureHost")?
        .cast::<IContentControl>()?
        .SetContent(&picture)?;
    let status: TextBlock = crate::markup::find(&root, "Status")?;
    identify(&status, ids::COMPARE_TEXT_STATUS)?;

    // A window of its own beside the main window, not a dialog over it: the
    // person keeps editing while the rows follow. The root of its content
    // carries the window's identifier and its name, as the main window's
    // does.
    let title = tr!("Compare Text");
    let window = Window::new()?;
    window.SetTitle(title)?;
    crate::icon::set(&window);
    window.SetContent(&crate::picture::pane(
        ids::COMPARE_TEXT_WINDOW,
        title,
        &root.cast()?,
    )?)?;

    let view = Rc::new(View {
        window: window.clone(),
        text: text_field.clone(),
        size: size.clone(),
        source: source.clone(),
        items,
        value: value.clone(),
        choose: choose.clone(),
        caption,
        list,
        list_value,
        image,
        picture_value,
        status,
        rows: RefCell::new(styles.iter().map(|s| format!("style:{s}")).collect()),
        shown: RefCell::new(None),
        pictures: Cell::new(0),
        running: Cell::new(false),
        again: Cell::new(false),
    });
    view.rebuild_list()?;
    view.follow_source();

    let on = |act: fn(&View)| {
        move || {
            if let Some(view) = OPEN.with(|o| o.borrow().clone()) {
                act(&view);
            }
        }
    };
    // The rows follow the text and the size as they change.
    let typed = on(View::request);
    text_field.TextChanged(move |_, _| typed())?.forget();
    let sized = on(View::request);
    size.TextChanged(move |_, _| sized())?.forget();
    let chose = on(View::follow_source);
    source
        .cast::<ISelector>()?
        .SelectionChanged(move |_, _| chose())?
        .forget();
    let added = on(View::add_row);
    add.cast::<IButtonBase>()?
        .Click(move |_, _| added())?
        .forget();
    let target = value.clone();
    choose
        .cast::<IButtonBase>()?
        .Click(move |_, _| {
            if let Some(shell) = Shell::current() {
                let target = target.clone();
                shell.pick_file(move |path| {
                    let _ = target.SetText(&path.display().to_string());
                });
            }
        })?
        .forget();
    let closing = window.clone();
    close
        .cast::<IButtonBase>()?
        .Click(move |_, _| {
            let _ = closing.Close();
        })?
        .forget();
    window
        .Closed(|_, _| {
            if let Some(view) = OPEN.with(|o| o.borrow_mut().take())
                && let Some(old) = view.shown.borrow_mut().take()
            {
                let _ = std::fs::remove_file(old);
            }
        })?
        .forget();
    window.Activate()?;
    Ok(view)
}
