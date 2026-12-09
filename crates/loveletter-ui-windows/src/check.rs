//! The Check window lists every problem that `loveletter check` reports,
//! then every finding that `loveletter font review` reports. The worst
//! come first, each with the command that fixes it. The list stays up to
//! date as the font changes, whoever changed it. **Release Check** reads
//! the family as a foundry's gate reads it (`font release-check`) and puts
//! the gate's findings at the top of the list. **Fix** runs the fixes that
//! `font review --fix` runs.

use std::cell::RefCell;
use std::rc::Rc;

use loveletter_font::CheckRow;
use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;
use windows_core::*;

use crate::bindings::*;
use crate::identify::{identify, identify_named};
use crate::shell::Shell;

/// The list while the dialog is up; the window redraws it on every change.
#[derive(Debug)]
pub struct CheckView {
    rows: StackPanel,
    /// What the rows say, as the list's value.
    value: Rc<RefCell<String>>,
    /// "Checking…" while the review runs, "Fixing…" while Fix runs, and
    /// empty once the rows shown match the font as it is now.
    status: TextBlock,
}

impl CheckView {
    pub fn set_checking(&self, checking: bool) {
        self.say(if checking { tr!("Checking…") } else { "" });
    }

    /// Show that the fixes are running.
    pub fn set_fixing(&self, fixing: bool) {
        self.say(if fixing { tr!("Fixing…") } else { "" });
    }

    /// Show that the release check is building every style.
    pub fn set_releasing(&self, releasing: bool) {
        self.say(if releasing {
            tr!("Building every style…")
        } else {
            ""
        });
    }

    fn say(&self, words: &str) {
        let _ = self.status.SetText(words);
    }

    /// Show `rows`, one line each that can be pressed, and the whole list
    /// as the list's value.
    pub fn set_rows(&self, rows: &[CheckRow]) {
        if let Err(e) = self.fill(rows) {
            crate::log::line(&format!("the Check window could not show its rows: {e}"));
        }
    }

    fn fill(&self, rows: &[CheckRow]) -> Result<()> {
        let lines: Vec<String> = rows
            .iter()
            .map(|r| {
                ids::check_line_noted(
                    &ids::check_line(r.kind, &r.glyph, &r.message, &r.fix),
                    &r.notes,
                )
            })
            .collect();
        *self.value.borrow_mut() = ids::check_value(&lines);
        let children = self.rows.cast::<IPanel>()?.Children()?;
        children.Clear()?;
        if lines.is_empty() {
            let nothing = TextBlock::new()?;
            nothing.SetText(ids::review_nothing())?;
            children.Append(&nothing)?;
        }
        for (i, (row, line)) in rows.iter().zip(&lines).enumerate() {
            let button: Button = crate::markup::load(&format!(
                r#"<Button {namespaces} HorizontalAlignment="Stretch" HorizontalContentAlignment="Left"/>"#,
                namespaces = crate::markup::NAMESPACES
            ))?;
            identify_named(&button, &ids::check_row(i), line)?;
            button
                .cast::<IContentControl>()?
                .SetContent(&PropertyValue::CreateString(line)?)?;
            // A release row names a style, not a glyph.
            let glyph = if row.kind == ids::CHECK_RELEASE_KIND {
                String::new()
            } else {
                row.glyph.clone()
            };
            // The row hands its glyph to the field at the top of the
            // window, where the Glyph menu acts on it.
            button
                .cast::<IButtonBase>()?
                .Click(move |_, _| {
                    if let Some(shell) = Shell::current()
                        && !glyph.is_empty()
                    {
                        shell.name_in_field(&glyph);
                        crate::editor::open(&shell, &glyph);
                    }
                })?
                .forget();
            children.Append(&button)?;
        }
        Ok(())
    }
}

/// Font › Check…
pub fn show() {
    let Some(shell) = Shell::current() else {
        return;
    };
    if !shell.has_font() {
        shell.set_status(tr!("Open or create a font to check it."));
        return;
    }
    if let Err(e) = build(&shell) {
        crate::log::line(&format!("the Check window could not be shown: {e}"));
    }
}

fn build(shell: &Rc<Shell>) -> Result<()> {
    // The buttons come before the list, as a command row does on Windows.
    // A font's findings can be hundreds of rows, and a screen reader (or a
    // test) that looks for Close should not have to pass them all first.
    let panel: StackPanel = crate::markup::load(&format!(
        r#"<StackPanel {namespaces} Spacing="12" MinWidth="480">
  <Grid ColumnSpacing="8">
    <Grid.ColumnDefinitions>
      <ColumnDefinition Width="*"/>
      <ColumnDefinition Width="Auto"/>
      <ColumnDefinition Width="Auto"/>
      <ColumnDefinition Width="Auto"/>
    </Grid.ColumnDefinitions>
    <TextBlock x:Name="Status" VerticalAlignment="Center" TextWrapping="Wrap"/>
    <Button x:Name="Release" Grid.Column="1"/>
    <Button x:Name="Fix" Grid.Column="2"/>
    <Button x:Name="Close" Grid.Column="3"/>
  </Grid>
  <ContentControl x:Name="TableHost" HorizontalContentAlignment="Stretch" IsTabStop="False"/>
</StackPanel>"#,
        namespaces = crate::markup::NAMESPACES
    ))?;
    let scroller: UIElement = crate::markup::load(&format!(
        r#"<ScrollViewer {namespaces} Height="380" VerticalScrollBarVisibility="Auto">
  <StackPanel x:Name="Rows" Spacing="2"/>
</ScrollViewer>"#,
        namespaces = crate::markup::NAMESPACES
    ))?;
    let rows: StackPanel = crate::markup::find(&scroller, "Rows")?;
    let (table, value) = crate::picture::list(ids::CHECK_TABLE, tr!("Check results"), &scroller)?;
    crate::markup::find::<_, ContentControl>(&panel, "TableHost")?
        .cast::<IContentControl>()?
        .SetContent(&table)?;

    let title = tr!("Check");
    let dialog = crate::markup::dialog()?;
    identify(&dialog, ids::CHECK_SHEET)?;
    AutomationProperties::SetName(&dialog, title)?;
    dialog.SetTitle(&PropertyValue::CreateString(title)?)?;
    dialog.cast::<IContentControl>()?.SetContent(&panel)?;

    let status: TextBlock = crate::markup::find(&panel, "Status")?;
    identify(&status, ids::CHECK_STATUS)?;
    let button = |name: &str, id: &str, caption: &str, help: &str| -> Result<Button> {
        let button: Button = crate::markup::find(&panel, name)?;
        identify_named(&button, id, caption)?;
        if !help.is_empty() {
            AutomationProperties::SetHelpText(&button, help)?;
        }
        button
            .cast::<IContentControl>()?
            .SetContent(&PropertyValue::CreateString(caption)?)?;
        Ok(button)
    };
    button(
        "Release",
        ids::CHECK_RELEASE,
        tr!("Release Check"),
        tr!("Check the family as a foundry's gate would, as `font release-check` does"),
    )?
    .cast::<IButtonBase>()?
    .Click(|_, _| {
        if let Some(shell) = Shell::current() {
            shell.check_release();
        }
    })?
    .forget();
    button(
        "Fix",
        ids::CHECK_FIX,
        tr!("Fix"),
        tr!("Run the fixes that are complete commands on one glyph, as `font review --fix` does"),
    )?
    .cast::<IButtonBase>()?
    .Click(|_, _| {
        if let Some(shell) = Shell::current() {
            shell.check_fix();
        }
    })?
    .forget();
    let closing = dialog.clone();
    let close = button("Close", ids::CHECK_CLOSE, tr!("Close"), "")?;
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
                shell.set_check_view(None);
            }
        })?
        .forget();
    // The focus stays in the sheet when a closing menu takes it back.
    crate::form::focus_first(&dialog, &close.cast::<UIElement>()?)?;

    shell.set_check_view(Some(CheckView {
        rows,
        value,
        status,
    }));
    shell.request_check();

    dialog
        .cast::<IUIElement>()?
        .SetXamlRoot(&shell.xaml_root()?)?;
    let _shown = dialog.ShowAsync()?;
    Ok(())
}
