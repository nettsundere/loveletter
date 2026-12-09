//! The Compare Characters sheet: every character beside the same
//! character in installed fonts, most different first, as `loveletter
//! font compare` lists them. The fonts field names the fonts in the order
//! to try them; the list of sets picks the characters (all, or a
//! template's). The picture shows the first pairs side by side, and a row
//! puts its glyph in the field at the top of the window.

use std::cell::RefCell;
use std::rc::Rc;

use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;
use windows_core::*;

use crate::bindings::*;
use crate::identify::{identify, identify_named};
use crate::shell::{Shell, plain_error};

/// How many characters the sheet lists, as in the other two apps.
const ROWS: usize = 48;

/// The sheet's controls, which its handlers share.
struct Sheet {
    fonts: TextBox,
    set: ComboBox,
    /// The sets that the list offers, by item: `None` for all characters.
    sets: Vec<Option<String>>,
    picture: Image,
    rows: StackPanel,
    /// What the rows say, as the list's value.
    value: Rc<RefCell<String>>,
    status: TextBlock,
    run: Button,
}

impl Sheet {
    fn fonts(&self) -> Vec<String> {
        self.fonts
            .Text()
            .map(|t| t.to_string())
            .unwrap_or_default()
            .split(',')
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .collect()
    }

    fn set(&self) -> Option<String> {
        let index = self
            .set
            .cast::<ISelector>()
            .and_then(|s| s.SelectedIndex())
            .ok()
            .and_then(|i| usize::try_from(i).ok())
            .unwrap_or(0);
        self.sets.get(index).cloned().flatten()
    }

    fn say(&self, words: &str) {
        let _ = self.status.SetText(words);
    }

    /// Show the picture that `font compare --sheet` wrote at `path`.
    fn show_picture(&self, path: &std::path::Path) -> Result<()> {
        let uri = Uri::CreateUri(&format!(
            "file:///{}",
            path.display().to_string().replace('\\', "/")
        ))?;
        let source = BitmapImage::CreateInstanceWithUriSource(&uri)?;
        self.picture
            .cast::<IImage>()?
            .SetSource(&source.cast::<ImageSource>()?)
    }

    /// Show `rows`, one line each that can be pressed, and the whole list
    /// as the list's value.
    fn show_rows(&self, rows: &[loveletter_format::CompareRow]) -> Result<()> {
        let lines: Vec<String> = rows
            .iter()
            .map(|r| ids::compare_chars_line(&r.ch, &r.glyph, &r.reference, r.difference))
            .collect();
        *self.value.borrow_mut() = lines.join("\n");
        let children = self.rows.cast::<IPanel>()?.Children()?;
        children.Clear()?;
        for (i, (row, line)) in rows.iter().zip(&lines).enumerate() {
            let button: Button = crate::markup::load(&format!(
                r#"<Button {namespaces} HorizontalAlignment="Stretch" HorizontalContentAlignment="Left"/>"#,
                namespaces = crate::markup::NAMESPACES
            ))?;
            identify_named(&button, &ids::compare_chars_row(i), line)?;
            button
                .cast::<IContentControl>()?
                .SetContent(&PropertyValue::CreateString(line)?)?;
            AutomationProperties::SetHelpText(&button, tr!("Open this glyph in the editor"))?;
            let glyph = row.glyph.clone();
            button
                .cast::<IButtonBase>()?
                .Click(move |_, _| {
                    if let Some(shell) = Shell::current() {
                        shell.name_in_field(&glyph);
                        crate::editor::open(&shell, &glyph);
                    }
                })?
                .forget();
            children.Append(&button)?;
        }
        Ok(())
    }

    /// Compare: run `font compare` off the main thread, as an agent runs
    /// it, and show its rows and its picture.
    fn compare(self: &Rc<Self>, shell: &Shell) {
        let (fonts, set) = (self.fonts(), self.set());
        let picture =
            std::env::temp_dir().join(format!("loveletter-compare-{}.png", std::process::id()));
        self.say(tr!("Comparing\u{2026}"));
        let _ = self
            .run
            .cast::<IControl>()
            .and_then(|c| c.SetIsEnabled(false));
        let sheet = self.clone();
        crate::long_work::aside(
            shell,
            move |place| place.compare_characters(&fonts, set.as_deref(), ROWS, &picture),
            move |_, run| {
                let _ = sheet
                    .run
                    .cast::<IControl>()
                    .and_then(|c| c.SetIsEnabled(true));
                match run {
                    Ok(run) => {
                        let used = run.fonts.iter().filter(|f| f.characters > 0).count();
                        sheet.say(&ids::compare_chars_status(run.compared, used));
                        let _ = sheet.show_rows(&run.rows);
                        if let Some(file) = &run.sheet {
                            let _ = sheet.show_picture(std::path::Path::new(&file.path));
                        }
                    }
                    Err(e) => sheet.say(&plain_error(tr!("Could not compare the characters"), &e)),
                }
            },
        );
    }
}

/// Font › Compare Characters…
pub fn show() {
    let Some(shell) = Shell::current() else {
        return;
    };
    if !shell.has_font() {
        shell.set_status(tr!("Open or create a font to compare it."));
        return;
    }
    if let Err(e) = build(&shell) {
        crate::log::line(&format!(
            "the Compare Characters sheet could not be shown: {e}"
        ));
    }
}

fn build(shell: &Rc<Shell>) -> Result<()> {
    let panel: StackPanel = crate::markup::load(&format!(
        r#"<StackPanel {namespaces} Spacing="12" MinWidth="560">
  <StackPanel Spacing="6">
    <TextBlock x:Name="FontsCaption"/>
    <TextBox x:Name="Fonts"/>
    <TextBlock x:Name="SetCaption"/>
    <Grid ColumnSpacing="8">
      <Grid.ColumnDefinitions>
        <ColumnDefinition Width="*"/>
        <ColumnDefinition Width="Auto"/>
      </Grid.ColumnDefinitions>
      <ComboBox x:Name="Set" HorizontalAlignment="Stretch"/>
      <Button x:Name="Run" Grid.Column="1"/>
    </Grid>
  </StackPanel>
  <Grid ColumnSpacing="8">
    <Grid.ColumnDefinitions>
      <ColumnDefinition Width="*"/>
      <ColumnDefinition Width="Auto"/>
    </Grid.ColumnDefinitions>
    <TextBlock x:Name="Status" VerticalAlignment="Center" TextWrapping="Wrap"/>
    <Button x:Name="Close" Grid.Column="1"/>
  </Grid>
  <Image x:Name="Picture" Height="220" Stretch="Uniform"/>
  <ContentControl x:Name="TableHost" HorizontalContentAlignment="Stretch" IsTabStop="False"/>
</StackPanel>"#,
        namespaces = crate::markup::NAMESPACES
    ))?;
    let scroller: UIElement = crate::markup::load(&format!(
        r#"<ScrollViewer {namespaces} Height="200" VerticalScrollBarVisibility="Auto">
  <StackPanel x:Name="Rows" Spacing="2"/>
</ScrollViewer>"#,
        namespaces = crate::markup::NAMESPACES
    ))?;
    let rows: StackPanel = crate::markup::find(&scroller, "Rows")?;
    let (table, value) = crate::picture::list(
        ids::COMPARE_CHARS_TABLE,
        tr!("Compared characters"),
        &scroller,
    )?;
    crate::markup::find::<_, ContentControl>(&panel, "TableHost")?
        .cast::<IContentControl>()?
        .SetContent(&table)?;

    let title = tr!("Compare Characters\u{2026}");
    let dialog = crate::markup::dialog()?;
    identify(&dialog, ids::COMPARE_CHARS_SHEET)?;
    AutomationProperties::SetName(&dialog, title)?;
    dialog.SetTitle(&PropertyValue::CreateString(title)?)?;
    dialog.cast::<IContentControl>()?.SetContent(&panel)?;

    crate::markup::find::<_, TextBlock>(&panel, "FontsCaption")?.SetText(tr!("Fonts:"))?;
    crate::markup::find::<_, TextBlock>(&panel, "SetCaption")?.SetText(tr!("Characters:"))?;
    let fonts: TextBox = crate::markup::find(&panel, "Fonts")?;
    identify_named(&fonts, ids::COMPARE_CHARS_FONTS, tr!("Fonts:"))?;
    fonts.SetText(&loveletter_compile::installed_copies::COMPARE_FONTS.join(", "))?;
    AutomationProperties::SetHelpText(
        &fonts,
        tr!(
            "The fonts to compare with, tried in this order for each character: installed names or font files, separated by commas"
        ),
    )?;
    let set: ComboBox = crate::markup::find(&panel, "Set")?;
    identify_named(&set, ids::COMPARE_CHARS_SET, tr!("Characters:"))?;
    let mut sets: Vec<Option<String>> = vec![None];
    let items = set.cast::<IItemsControl>()?.Items()?;
    items.Append(&PropertyValue::CreateString(tr!("All characters"))?)?;
    for t in loveletter_font::template::summaries().unwrap_or_default() {
        items.Append(&PropertyValue::CreateString(&t.name)?)?;
        sets.push(Some(t.name));
    }
    set.cast::<ISelector>()?.SetSelectedIndex(0)?;
    let picture: Image = crate::markup::find(&panel, "Picture")?;
    identify_named(
        &picture,
        ids::COMPARE_CHARS_PICTURE,
        tr!("Comparison sheet"),
    )?;
    let status: TextBlock = crate::markup::find(&panel, "Status")?;
    identify(&status, ids::COMPARE_CHARS_STATUS)?;
    let button = |name: &str, id: &str, caption: &str| -> Result<Button> {
        let button: Button = crate::markup::find(&panel, name)?;
        identify_named(&button, id, caption)?;
        button
            .cast::<IContentControl>()?
            .SetContent(&PropertyValue::CreateString(caption)?)?;
        Ok(button)
    };
    let run = button("Run", ids::COMPARE_CHARS_RUN, tr!("Compare"))?;
    let close = button("Close", ids::COMPARE_CHARS_CLOSE, tr!("Close"))?;
    let sheet = Rc::new(Sheet {
        fonts,
        set,
        sets,
        picture,
        rows,
        value,
        status,
        run: run.clone(),
    });
    run.cast::<IButtonBase>()?
        .Click(move |_, _| {
            if let Some(shell) = Shell::current() {
                sheet.compare(&shell);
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
    dialog
        .cast::<IUIElement>()?
        .SetXamlRoot(&shell.xaml_root()?)?;
    let _shown = dialog.ShowAsync()?;
    Ok(())
}
