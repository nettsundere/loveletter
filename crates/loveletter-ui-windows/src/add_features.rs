//! The Add Standard Features sheet: small capitals, fractions, figure
//! forms and a language's own forms made from the font's own glyphs, as
//! `loveletter font features add smcp,frac,…` makes them. The sheet shows a
//! check box for each feature that it can make. Add makes the ticked ones
//! in one undo step, and the sheet then says what it made and what is left
//! to draw by hand.

use std::rc::Rc;

use loveletter_font::AlternateFeature;
use loveletter_font::feature_forms::{MADE, add_features_op};
use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;
use windows_core::*;

use crate::bindings::*;
use crate::identify::{identify, identify_named};
use crate::shell::{Shell, plain_error};

/// The sheet's controls, which its handlers share.
struct Sheet {
    checks: Vec<(AlternateFeature, CheckBox)>,
    summary: TextBlock,
    add: Button,
    cancel: Button,
}

impl Sheet {
    fn chosen(&self) -> Vec<AlternateFeature> {
        self.checks
            .iter()
            .filter(|(_, c)| {
                c.cast::<IToggleButton>()
                    .and_then(|t| t.IsChecked())
                    .unwrap_or(false)
            })
            .map(|(f, _)| *f)
            .collect()
    }

    /// Add is offered only while a feature is ticked.
    fn follow(&self) {
        let _ = self
            .add
            .cast::<IControl>()
            .and_then(|c| c.SetIsEnabled(!self.chosen().is_empty()));
    }

    fn add(&self, shell: &Shell) {
        let features = self.chosen();
        if features.is_empty() {
            let _ = self.summary.SetText(tr!("Tick the features to make."));
            return;
        }
        let failed = tr!("Could not add the features");
        let (op, added) = match shell.of_font(|font| add_features_op(font, &features)) {
            Some(Ok(built)) => built,
            Some(Err(e)) => {
                let _ = self.summary.SetText(&plain_error(failed, &e));
                return;
            }
            None => return,
        };
        match shell.op_execute(op, failed) {
            // The sheet stays up and says what it made; Cancel reads Done.
            Ok(()) => {
                let line = ids::features_added_line(&added);
                for (_, check) in &self.checks {
                    let _ = check
                        .cast::<IToggleButton>()
                        .and_then(|t| t.SetIsChecked(Some(false)));
                }
                self.follow();
                let _ = self.summary.SetText(&line);
                let _ = self
                    .cancel
                    .cast::<IContentControl>()
                    .and_then(|c| c.SetContent(&PropertyValue::CreateString(tr!("Done"))?));
                shell.set_status(&line);
            }
            Err(words) => {
                let _ = self.summary.SetText(&words);
            }
        }
    }
}

/// Font › Add Standard Features…
pub fn show() {
    let Some(shell) = Shell::current() else {
        return;
    };
    if !shell.has_font() {
        return;
    }
    if let Err(e) = build(&shell) {
        crate::log::line(&format!(
            "the Add Standard Features sheet could not be shown: {e}"
        ));
    }
}

fn build(shell: &Rc<Shell>) -> Result<()> {
    // The check boxes stand in two columns, filled top to bottom.
    let rows = MADE.len().div_ceil(2);
    let mut boxes = String::new();
    for i in 0..MADE.len() {
        boxes.push_str(&format!(
            "    <CheckBox x:Name=\"Feature{i}\" Grid.Row=\"{}\" Grid.Column=\"{}\"/>\n",
            i % rows,
            i / rows
        ));
    }
    let row_definitions = "      <RowDefinition Height=\"Auto\"/>\n".repeat(rows);
    let panel: StackPanel = crate::markup::load(&format!(
        r#"<StackPanel {namespaces} Spacing="12" MinWidth="460">
  <TextBlock x:Name="Hint" TextWrapping="Wrap"/>
  <Grid ColumnSpacing="16">
    <Grid.ColumnDefinitions>
      <ColumnDefinition Width="*"/>
      <ColumnDefinition Width="*"/>
    </Grid.ColumnDefinitions>
    <Grid.RowDefinitions>
{row_definitions}    </Grid.RowDefinitions>
{boxes}  </Grid>
  <TextBlock x:Name="Summary" TextWrapping="Wrap" IsTextSelectionEnabled="True"/>
  <StackPanel Orientation="Horizontal" Spacing="8" HorizontalAlignment="Right">
    <Button x:Name="Add"/>
    <Button x:Name="Cancel"/>
  </StackPanel>
</StackPanel>"#,
        namespaces = crate::markup::NAMESPACES
    ))?;
    let title = tr!("Add Standard Features");
    let dialog = crate::markup::dialog()?;
    identify(&dialog, ids::ADD_FEATURES_SHEET)?;
    AutomationProperties::SetName(&dialog, title)?;
    dialog.SetTitle(&PropertyValue::CreateString(title)?)?;
    dialog.cast::<IContentControl>()?.SetContent(&panel)?;

    crate::markup::find::<_, TextBlock>(&panel, "Hint")?.SetText(tr!(
        "Made from the font's own glyphs, in one step you can undo."
    ))?;
    let mut checks = Vec::new();
    for (i, feature) in MADE.iter().enumerate() {
        let check: CheckBox = crate::markup::find(&panel, &format!("Feature{i}"))?;
        let caption = ids::alternate_feature_title(*feature);
        identify_named(&check, &ids::add_feature_check(&feature.tag()), &caption)?;
        check
            .cast::<IContentControl>()?
            .SetContent(&PropertyValue::CreateString(&caption)?)?;
        checks.push((*feature, check));
    }
    let summary: TextBlock = crate::markup::find(&panel, "Summary")?;
    identify(&summary, ids::ADD_FEATURES_SUMMARY)?;
    let button = |name: &str, id: &str, caption: &str| -> Result<Button> {
        let button: Button = crate::markup::find(&panel, name)?;
        identify_named(&button, id, caption)?;
        button
            .cast::<IContentControl>()?
            .SetContent(&PropertyValue::CreateString(caption)?)?;
        Ok(button)
    };
    let add = button("Add", ids::ADD_FEATURES_APPLY, tr!("Add"))?;
    let cancel = button("Cancel", ids::ADD_FEATURES_CANCEL, tr!("Cancel"))?;
    let sheet = Rc::new(Sheet {
        checks,
        summary,
        add: add.clone(),
        cancel: cancel.clone(),
    });
    sheet.follow();
    for (_, check) in &sheet.checks {
        let following = sheet.clone();
        check
            .cast::<IButtonBase>()?
            .Click(move |_, _| following.follow())?
            .forget();
    }
    let adding = sheet.clone();
    add.cast::<IButtonBase>()?
        .Click(move |_, _| {
            if let Some(shell) = Shell::current() {
                adding.add(&shell);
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
    dialog
        .cast::<IUIElement>()?
        .SetXamlRoot(&shell.xaml_root()?)?;
    let _shown = dialog.ShowAsync()?;
    Ok(())
}
