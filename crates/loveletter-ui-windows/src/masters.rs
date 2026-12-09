//! The Masters sheet. It edits the axes and the masters that a variable
//! font is built from, one line each. These are the inputs that
//! `loveletter font set-axes`, `font set-master` and `font remove-master`
//! take. The sheet stays open across changes, and its list shows what the
//! font has after each.

use std::rc::Rc;

use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;
use windows_core::*;

use crate::bindings::*;
use crate::identify::{identify, identify_named};
use crate::shell::Shell;

/// Font › Masters…
pub fn show() {
    let Some(shell) = Shell::current() else {
        return;
    };
    if !shell.has_font() {
        shell.set_status(tr!("Open or create a font to give it masters."));
        return;
    }
    if let Err(e) = build(&shell) {
        crate::log::line(&format!("the Masters sheet could not be shown: {e}"));
    }
}

fn build(shell: &Rc<Shell>) -> Result<()> {
    // The buttons that change the font come first in their rows; Close is
    // last, as the Windows order has it.
    let panel: StackPanel = crate::markup::load(&format!(
        r#"<StackPanel {namespaces} Spacing="12" MinWidth="520">
  <StackPanel Spacing="6">
    <TextBlock x:Name="AxesCaption"/>
    <StackPanel Orientation="Horizontal" Spacing="8">
      <TextBox x:Name="Axes" MinWidth="360" PlaceholderText="Weight wght 400 400 700"/>
      <Button x:Name="SetAxes"/>
    </StackPanel>
  </StackPanel>
  <TextBlock x:Name="List" TextWrapping="Wrap" IsTextSelectionEnabled="True"/>
  <StackPanel Spacing="6">
    <TextBlock x:Name="MasterCaption"/>
    <StackPanel Orientation="Horizontal" Spacing="8">
      <TextBox x:Name="Name" MinWidth="110" PlaceholderText="Bold"/>
      <TextBox x:Name="Location" MinWidth="150" PlaceholderText="Weight 700"/>
      <TextBox x:Name="PenWidth" MinWidth="80" PlaceholderText="130"/>
      <Button x:Name="SetMaster"/>
    </StackPanel>
  </StackPanel>
  <TextBlock x:Name="Error" TextWrapping="Wrap"/>
  <StackPanel Orientation="Horizontal" Spacing="8" HorizontalAlignment="Right">
    <Button x:Name="Remove"/>
    <Button x:Name="Close"/>
  </StackPanel>
</StackPanel>"#,
        namespaces = crate::markup::NAMESPACES
    ))?;
    let title = tr!("Masters");
    let dialog = crate::markup::dialog()?;
    identify(&dialog, ids::MASTERS_SHEET)?;
    AutomationProperties::SetName(&dialog, title)?;
    dialog.SetTitle(&PropertyValue::CreateString(title)?)?;
    dialog.cast::<IContentControl>()?.SetContent(&panel)?;

    let (axes_text, list_text) = shell.masters_lines();
    crate::markup::find::<_, TextBlock>(&panel, "AxesCaption")?.SetText(tr!("Axes"))?;
    crate::markup::find::<_, TextBlock>(&panel, "MasterCaption")?.SetText(tr!("Master"))?;
    let field = |name: &str, id: &str, words: &str| -> Result<TextBox> {
        let entry: TextBox = crate::markup::find(&panel, name)?;
        identify_named(&entry, id, words)?;
        Ok(entry)
    };
    let axes = field("Axes", ids::MASTERS_AXES, tr!("Axes"))?;
    axes.SetText(&axes_text)?;
    let name = field("Name", ids::MASTER_NAME, tr!("Master name"))?;
    let location = field(
        "Location",
        ids::MASTER_LOCATION,
        tr!("Master location, axis and value"),
    )?;
    let pen_width = field("PenWidth", ids::MASTER_PEN_WIDTH, tr!("Master pen width"))?;
    let list: TextBlock = crate::markup::find(&panel, "List")?;
    identify(&list, ids::MASTERS_LIST)?;
    list.SetText(&list_text)?;
    let error: TextBlock = crate::markup::find(&panel, "Error")?;
    identify(&error, ids::MASTERS_ERROR)?;
    let button = |name: &str, id: &str, caption: &str| -> Result<Button> {
        let button: Button = crate::markup::find(&panel, name)?;
        identify_named(&button, id, caption)?;
        button
            .cast::<IContentControl>()?
            .SetContent(&PropertyValue::CreateString(caption)?)?;
        Ok(button)
    };

    // After every change the list shows what the font has now, and the
    // error line says why a change was refused.
    let weak = Rc::downgrade(shell);
    let told = Rc::new(
        move |change: &dyn Fn(&Shell) -> std::result::Result<(), String>| {
            let Some(shell) = weak.upgrade() else {
                return;
            };
            let words = change(&shell).err().unwrap_or_default();
            let _ = error.SetText(&words);
            let _ = list.SetText(&shell.masters_lines().1);
        },
    );

    let (tell, from) = (told.clone(), axes.clone());
    button("SetAxes", ids::MASTERS_SET_AXES, tr!("Set Axes"))?
        .cast::<IButtonBase>()?
        .Click(move |_, _| {
            let text = from.Text().map(|t| t.to_string()).unwrap_or_default();
            tell(&|shell| shell.masters_set_axes(&text));
        })?
        .forget();
    let (tell, named, placed, pen) = (told.clone(), name.clone(), location, pen_width);
    button("SetMaster", ids::MASTER_SET, tr!("Set Master"))?
        .cast::<IButtonBase>()?
        .Click(move |_, _| {
            let read = |field: &TextBox| field.Text().map(|t| t.to_string()).unwrap_or_default();
            let (name, location, width) = (read(&named), read(&placed), read(&pen));
            tell(&|shell| shell.master_set(&name, &location, &width));
        })?
        .forget();
    let (tell, named) = (told, name);
    button("Remove", ids::MASTER_REMOVE, tr!("Remove Master"))?
        .cast::<IButtonBase>()?
        .Click(move |_, _| {
            let name = named.Text().map(|t| t.to_string()).unwrap_or_default();
            tell(&|shell| shell.master_remove(&name));
        })?
        .forget();
    let closing = dialog.clone();
    button("Close", ids::MASTERS_CLOSE, tr!("Close"))?
        .cast::<IButtonBase>()?
        .Click(move |_, _| {
            let _ = closing.Hide();
        })?
        .forget();

    // The keyboard starts in the axes field, once the dialog is up.
    // The focus stays in the sheet when a closing menu takes it back.
    crate::form::focus_first(&dialog, &axes.cast::<UIElement>()?)?;
    dialog
        .cast::<IUIElement>()?
        .SetXamlRoot(&shell.xaml_root()?)?;
    let _shown = dialog.ShowAsync()?;
    Ok(())
}
