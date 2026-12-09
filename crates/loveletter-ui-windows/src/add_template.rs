//! The Add Glyphs from Template sheet. It lists every built-in template,
//! each with the number of glyphs that it would add to the font. Adding
//! one does what `loveletter font add-template <name>` does. A template
//! that the font already has in full is still shown, greyed out, so the
//! list never changes shape.

use std::rc::Rc;

use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;
use windows_core::*;

use crate::bindings::*;
use crate::identify::{identify, identify_named};
use crate::shell::{Shell, plain_error};

/// Font › Add Glyphs from Template…
pub fn show() {
    let Some(shell) = Shell::current() else {
        return;
    };
    if !shell.has_font() {
        return;
    }
    let counts = match shell.of_font(loveletter_font::template::missing_counts) {
        Some(Ok(counts)) => counts,
        Some(Err(e)) => {
            shell.set_status(&plain_error(tr!("Could not add the glyphs"), &e));
            return;
        }
        None => return,
    };
    if let Err(e) = build(&shell, counts) {
        crate::log::line(&format!(
            "the Add Glyphs from Template sheet could not be shown: {e}"
        ));
    }
}

/// Add the template `name`, as `font add-template` does, in one undo step.
fn add(shell: &Shell, name: &str) -> std::result::Result<(), String> {
    let failed = tr!("Could not add the glyphs");
    let addition = shell
        .of_font(|font| loveletter_font::template::addition(font, name))
        .ok_or_else(|| tr!("Open or create a font first.").to_owned())?
        .map_err(|e| plain_error(failed, &e))?;
    let skipped: Vec<char> = addition.skipped.iter().map(|s| s.character).collect();
    let first = addition.added.first().cloned();
    let (added, script) = (addition.added.len(), addition.script.clone());
    shell.op_execute(addition.op, failed)?;
    shell.set_last_change(&ids::add_template_line(added, &script, &skipped));
    // The new glyphs are wherever their script falls in the grid.
    if let Some(first) = first {
        shell.reveal_group_in_grid(&first);
    }
    Ok(())
}

fn build(shell: &Rc<Shell>, counts: Vec<(String, String, usize)>) -> Result<()> {
    let mut radios = String::new();
    for i in 0..counts.len() {
        radios.push_str(&format!(
            "      <RadioButton x:Name=\"Template{i}\" GroupName=\"Templates\"/>\n"
        ));
    }
    // The list grows with every script that loveletter learns; it scrolls
    // once it no longer fits, so the buttons stay in view.
    let panel: StackPanel = crate::markup::load(&format!(
        r#"<StackPanel {namespaces} Spacing="12" MinWidth="420">
  <TextBlock x:Name="Intro" TextWrapping="Wrap"/>
  <ScrollViewer MaxHeight="360" VerticalScrollBarVisibility="Auto">
    <StackPanel Spacing="4">
{radios}    </StackPanel>
  </ScrollViewer>
  <TextBlock x:Name="Error" TextWrapping="Wrap"/>
  <StackPanel Orientation="Horizontal" Spacing="8" HorizontalAlignment="Right">
    <Button x:Name="Add"/>
    <Button x:Name="Cancel"/>
  </StackPanel>
</StackPanel>"#,
        namespaces = crate::markup::NAMESPACES
    ))?;
    let title = tr!("Add Glyphs from Template");
    let dialog = crate::markup::dialog()?;
    identify(&dialog, ids::ADD_TEMPLATE_SHEET)?;
    AutomationProperties::SetName(&dialog, title)?;
    dialog.SetTitle(&PropertyValue::CreateString(title)?)?;
    dialog.cast::<IContentControl>()?.SetContent(&panel)?;
    crate::markup::find::<_, TextBlock>(&panel, "Intro")?.SetText(tr!(
        "Adds a placeholder for each glyph of the template the font does not have yet."
    ))?;
    let error: TextBlock = crate::markup::find(&panel, "Error")?;
    identify(&error, ids::ADD_TEMPLATE_ERROR)?;

    // The first template with something to add is chosen at the start, so
    // Add does something sensible straight away.
    let first = counts.iter().position(|(_, _, missing)| *missing > 0);
    let mut choices = Vec::new();
    for (i, (name, script, missing)) in counts.into_iter().enumerate() {
        // A radio button is a toggle button of a group; the bindings name
        // it by the toggle button that it is.
        let radio: ToggleButton = crate::markup::find(&panel, &format!("Template{i}"))?;
        let caption = ids::add_template_caption(&script, missing);
        identify_named(&radio, &ids::add_template_choice(&name), &caption)?;
        radio
            .cast::<IContentControl>()?
            .SetContent(&PropertyValue::CreateString(&caption)?)?;
        radio.cast::<IControl>()?.SetIsEnabled(missing > 0)?;
        radio
            .cast::<IToggleButton>()?
            .SetIsChecked(Some(Some(i) == first))?;
        // A new choice clears an old refusal.
        let cleared = error.clone();
        radio
            .cast::<IButtonBase>()?
            .Click(move |_, _| {
                let _ = cleared.SetText("");
            })?
            .forget();
        choices.push((name, radio));
    }
    let button = |name: &str, id: &str, caption: &str| -> Result<Button> {
        let button: Button = crate::markup::find(&panel, name)?;
        identify_named(&button, id, caption)?;
        button
            .cast::<IContentControl>()?
            .SetContent(&PropertyValue::CreateString(caption)?)?;
        Ok(button)
    };
    let add_button = button("Add", ids::ADD_TEMPLATE_ADD, tr!("Add"))?;
    add_button
        .cast::<IControl>()?
        .SetIsEnabled(first.is_some())?;
    let cancel = button("Cancel", ids::ADD_TEMPLATE_CANCEL, tr!("Cancel"))?;
    let focus = first.and_then(|i| choices.get(i)).map(|(_, r)| r.clone());
    let closing = dialog.clone();
    let choices = Rc::new(choices);
    add_button
        .cast::<IButtonBase>()?
        .Click(move |_, _| {
            let Some(shell) = Shell::current() else {
                return;
            };
            let chosen = choices.iter().find(|(_, radio)| {
                radio
                    .cast::<IToggleButton>()
                    .and_then(|t| t.IsChecked())
                    .unwrap_or(false)
            });
            let Some((name, _)) = chosen else {
                return;
            };
            match add(&shell, name) {
                Ok(()) => {
                    let _ = closing.Hide();
                }
                Err(words) => {
                    let _ = error.SetText(&words);
                }
            }
        })?
        .forget();
    let closing = dialog.clone();
    cancel
        .cast::<IButtonBase>()?
        .Click(move |_, _| {
            let _ = closing.Hide();
        })?
        .forget();
    if let Some(radio) = focus {
        // The focus stays in the sheet when a closing menu takes it back.
        crate::form::focus_first(&dialog, &radio.cast::<UIElement>()?)?;
    }
    dialog
        .cast::<IUIElement>()?
        .SetXamlRoot(&shell.xaml_root()?)?;
    let _shown = dialog.ShowAsync()?;
    Ok(())
}
