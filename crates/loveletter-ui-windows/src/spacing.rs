//! The Spacing & Kerning sheet: the sidebearings of one glyph and the kern
//! of one pair, with the current values shown. It takes the inputs that
//! `loveletter glyph set-sidebearings`, `kern set` and `kern delete` take.
//! Load fills the kern field and says why the pair is kerned as it is, in
//! the sentences of `kern explain`.

use std::rc::Rc;

use loveletter_font::Op;
use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;
use windows_core::*;

use crate::bindings::*;
use crate::identify::{identify, identify_named};
use crate::shell::{Shell, plain_error};

/// A number written the way the other apps write it: no trailing zeros.
fn tidy(v: f64) -> String {
    ids::tidy_number(v)
}

/// What a button of the sheet does.
type Act = fn(&Sheet, &Shell);

/// The sheet's controls, which its handlers share.
struct Sheet {
    dialog: ContentDialog,
    glyph: TextBox,
    left: TextBox,
    right: TextBox,
    pair_left: TextBox,
    pair_right: TextBox,
    kern: TextBox,
    /// `kern explain`'s three sentences, each shown only while it has text.
    sentences: [TextBlock; 3],
    error: TextBlock,
}

fn text(field: &TextBox) -> String {
    field
        .Text()
        .map(|t| t.to_string().trim().to_owned())
        .unwrap_or_default()
}

/// An optional number: empty keeps the current value, and anything else
/// must be a number. The CLI takes an absent side, not a malformed one.
fn optional_number(text: &str) -> std::result::Result<Option<f64>, ()> {
    if text.is_empty() {
        Ok(None)
    } else {
        text.parse().map(Some).map_err(|_| ())
    }
}

impl Sheet {
    fn say(&self, words: &str) {
        let _ = self.error.SetText(words);
    }

    /// Show `words` on a sentence line in the app's language, or hide it.
    fn sentence(&self, line: usize, words: Option<&str>) {
        let line = &self.sentences[line];
        let (shown, visible) = match words.filter(|t| !t.is_empty()) {
            Some(words) => (loveletter_ui_text::message(words), Visibility::Visible),
            None => (String::new(), Visibility::Collapsed),
        };
        let _ = line.SetText(&shown);
        let _ = line
            .cast::<IUIElement>()
            .and_then(|e| e.SetVisibility(visible));
    }

    fn close(&self) {
        let _ = self.dialog.Hide();
    }

    /// Set: empty sides keep their current value, as the CLI does.
    fn set_sidebearings(&self, shell: &Shell) {
        let name = text(&self.glyph);
        if name.is_empty() {
            return self.say(tr!("Name the glyph to space."));
        }
        let hint = tr!("Write the sidebearings as numbers, or leave a side empty to keep it.");
        let (Ok(left), Ok(right)) = (
            optional_number(&text(&self.left)),
            optional_number(&text(&self.right)),
        ) else {
            return self.say(hint);
        };
        match shell.op_execute(
            Op::SetSidebearings {
                glyph: name,
                left,
                right,
            },
            tr!("Could not set the sidebearings"),
        ) {
            Ok(()) => self.close(),
            Err(words) => self.say(&words),
        }
    }

    /// The pair that the two pair fields name, or why it cannot be read.
    fn pair(&self) -> Option<(String, String)> {
        let (left, right) = (text(&self.pair_left), text(&self.pair_right));
        if left.is_empty() || right.is_empty() {
            self.say(tr!("Name both glyphs of the pair."));
            return None;
        }
        Some((left, right))
    }

    /// Load: fill the kern field with the pair's value in the font as it
    /// is now, and say why the pair is kerned as it is.
    fn load(&self, shell: &Shell) {
        let (left, right) = (text(&self.pair_left), text(&self.pair_right));
        if left.is_empty() || right.is_empty() {
            return;
        }
        let value = shell
            .of_font(|font| loveletter_font::kern_value(font, &left, &right))
            .unwrap_or(0.0);
        let _ = self.kern.SetText(&tidy(value));
        match shell.of_font(|font| loveletter_font::explain_pair(font, &left, &right)) {
            Some(Ok(explained)) => {
                self.say("");
                self.sentence(0, Some(&explained.because));
                self.sentence(1, Some(&explained.in_font));
                self.sentence(2, explained.next.as_deref());
            }
            Some(Err(e)) => {
                for line in 0..3 {
                    self.sentence(line, None);
                }
                self.say(&plain_error(tr!("Could not read the pair"), &e));
            }
            None => {}
        }
    }

    /// Set Kern: one value for the pair, as `kern set` sets it.
    fn set_kern(&self, shell: &Shell) {
        let Some((left, right)) = self.pair() else {
            return;
        };
        let Ok(value) = text(&self.kern).parse::<f64>() else {
            return self.say(tr!("Kern must be a number."));
        };
        match shell.set_hand_pair(&left, &right, value, tr!("Could not set the kern")) {
            Ok(_) => self.close(),
            Err(words) => self.say(&words),
        }
    }

    /// Clear Kern: as `kern delete` does, a pair that the measure kerned is
    /// kept at 0 by hand.
    fn clear_kern(&self, shell: &Shell) {
        let Some((left, right)) = self.pair() else {
            return;
        };
        let Some(op) = shell.of_font(|font| loveletter_font::clear_pair_op(font, &left, &right).0)
        else {
            return;
        };
        match shell.op_execute(op, tr!("Could not clear the kern")) {
            Ok(()) => self.close(),
            Err(words) => self.say(&words),
        }
    }
}

/// Font › Spacing & Kerning…: the sheet starts with the glyph that the
/// field names, for both its parts.
pub fn show() {
    let Some(shell) = Shell::current() else {
        return;
    };
    if !shell.has_font() {
        return;
    }
    if let Err(e) = build(&shell) {
        crate::log::line(&format!(
            "the Spacing & Kerning sheet could not be shown: {e}"
        ));
    }
}

fn build(shell: &Rc<Shell>) -> Result<()> {
    let glyph = shell.field_text();
    // The glyph's sidebearings, rounded to the tenth as `glyph measure`
    // reports them: the raw bounds carry float noise that nobody typed.
    let (left_text, right_text) = shell
        .of_font(|font| {
            font.glyph(&glyph)
                .ok()
                .and_then(|g| loveletter_font::sidebearings_of(font, g).ok().flatten())
        })
        .flatten()
        .map_or((String::new(), String::new()), |(l, r)| {
            (
                tidy((l * 10.0).round() / 10.0),
                tidy((r * 10.0).round() / 10.0),
            )
        });
    let state = shell.of_font(ids::kerning_state_line).unwrap_or_default();
    let panel: StackPanel = crate::markup::load(&format!(
        r#"<StackPanel {namespaces} Spacing="12" MinWidth="480">
  <StackPanel Spacing="6">
    <TextBlock x:Name="GlyphCaption"/>
    <TextBox x:Name="Glyph"/>
  </StackPanel>
  <Grid ColumnSpacing="8" RowSpacing="4">
    <Grid.ColumnDefinitions>
      <ColumnDefinition Width="*"/>
      <ColumnDefinition Width="*"/>
      <ColumnDefinition Width="Auto"/>
    </Grid.ColumnDefinitions>
    <Grid.RowDefinitions>
      <RowDefinition Height="Auto"/>
      <RowDefinition Height="Auto"/>
    </Grid.RowDefinitions>
    <TextBlock x:Name="LeftCaption"/>
    <TextBlock x:Name="RightCaption" Grid.Column="1"/>
    <TextBox x:Name="Left" Grid.Row="1"/>
    <TextBox x:Name="Right" Grid.Row="1" Grid.Column="1"/>
    <Button x:Name="SetSidebearings" Grid.Row="1" Grid.Column="2"/>
  </Grid>
  <Grid ColumnSpacing="8" RowSpacing="4">
    <Grid.ColumnDefinitions>
      <ColumnDefinition Width="*"/>
      <ColumnDefinition Width="*"/>
      <ColumnDefinition Width="*"/>
      <ColumnDefinition Width="Auto"/>
    </Grid.ColumnDefinitions>
    <Grid.RowDefinitions>
      <RowDefinition Height="Auto"/>
      <RowDefinition Height="Auto"/>
    </Grid.RowDefinitions>
    <TextBlock x:Name="PairCaption"/>
    <TextBlock x:Name="PairRightCaption" Grid.Column="1"/>
    <TextBlock x:Name="KernCaption" Grid.Column="2"/>
    <TextBox x:Name="PairLeft" Grid.Row="1"/>
    <TextBox x:Name="PairRight" Grid.Row="1" Grid.Column="1"/>
    <TextBox x:Name="Kern" Grid.Row="1" Grid.Column="2"/>
    <Button x:Name="Load" Grid.Row="1" Grid.Column="3"/>
  </Grid>
  <TextBlock x:Name="Because" TextWrapping="Wrap" Visibility="Collapsed"/>
  <TextBlock x:Name="InFont" TextWrapping="Wrap" Visibility="Collapsed"/>
  <TextBlock x:Name="Next" TextWrapping="Wrap" Visibility="Collapsed"/>
  <TextBlock x:Name="State" TextWrapping="Wrap"/>
  <TextBlock x:Name="Error" TextWrapping="Wrap"/>
  <StackPanel Orientation="Horizontal" Spacing="8" HorizontalAlignment="Right">
    <Button x:Name="SetKern"/>
    <Button x:Name="ClearKern"/>
    <Button x:Name="Close"/>
  </StackPanel>
</StackPanel>"#,
        namespaces = crate::markup::NAMESPACES
    ))?;
    let title = tr!("Spacing & Kerning");
    let dialog = crate::markup::dialog()?;
    identify(&dialog, ids::SPACING_SHEET)?;
    AutomationProperties::SetName(&dialog, title)?;
    dialog.SetTitle(&PropertyValue::CreateString(title)?)?;
    dialog.cast::<IContentControl>()?.SetContent(&panel)?;

    for (name, words) in [
        ("GlyphCaption", tr!("Glyph")),
        ("LeftCaption", tr!("Left")),
        ("RightCaption", tr!("Right")),
        ("PairCaption", tr!("Pair")),
        ("PairRightCaption", tr!("Right")),
        ("KernCaption", tr!("Kern")),
    ] {
        crate::markup::find::<_, TextBlock>(&panel, name)?.SetText(words)?;
    }
    let field = |name: &str, id: &str, words: &str, start: &str| -> Result<TextBox> {
        let entry: TextBox = crate::markup::find(&panel, name)?;
        identify_named(&entry, id, words)?;
        entry.SetText(start)?;
        Ok(entry)
    };
    let glyph_field = field("Glyph", ids::SPACING_GLYPH, tr!("Glyph"), &glyph)?;
    let left = field(
        "Left",
        ids::SPACING_LEFT,
        tr!("Left sidebearing"),
        &left_text,
    )?;
    let right = field(
        "Right",
        ids::SPACING_RIGHT,
        tr!("Right sidebearing"),
        &right_text,
    )?;
    let pair_left = field(
        "PairLeft",
        ids::SPACING_PAIR_LEFT,
        tr!("Left glyph of the pair"),
        &glyph,
    )?;
    let pair_right = field(
        "PairRight",
        ids::SPACING_PAIR_RIGHT,
        tr!("Right glyph of the pair"),
        "",
    )?;
    let kern = field("Kern", ids::SPACING_KERN, tr!("Kern value"), "")?;
    let line = |name: &str, id: &str| -> Result<TextBlock> {
        let line: TextBlock = crate::markup::find(&panel, name)?;
        identify(&line, id)?;
        Ok(line)
    };
    let sentences = [
        line("Because", ids::SPACING_KERN_BECAUSE)?,
        line("InFont", ids::SPACING_KERN_IN_FONT)?,
        line("Next", ids::SPACING_KERN_NEXT)?,
    ];
    // Whether a kern set here moves the rest of the font with it.
    line("State", ids::SPACING_KERNING_STATE)?.SetText(&state)?;
    let error = line("Error", ids::SPACING_ERROR)?;
    let button = |name: &str, id: &str, caption: &str| -> Result<Button> {
        let button: Button = crate::markup::find(&panel, name)?;
        identify_named(&button, id, caption)?;
        button
            .cast::<IContentControl>()?
            .SetContent(&PropertyValue::CreateString(caption)?)?;
        Ok(button)
    };
    let sheet = Rc::new(Sheet {
        dialog: dialog.clone(),
        glyph: glyph_field.clone(),
        left,
        right,
        pair_left,
        pair_right,
        kern,
        sentences,
        error,
    });
    let actions: [(&str, &str, &str, Act); 4] = [
        (
            "SetSidebearings",
            ids::SPACING_SET_SIDEBEARINGS,
            tr!("Set"),
            Sheet::set_sidebearings,
        ),
        ("Load", ids::SPACING_LOAD_KERN, tr!("Load"), Sheet::load),
        (
            "SetKern",
            ids::SPACING_SET_KERN,
            tr!("Set Kern"),
            Sheet::set_kern,
        ),
        (
            "ClearKern",
            ids::SPACING_CLEAR_KERN,
            tr!("Clear Kern"),
            Sheet::clear_kern,
        ),
    ];
    for (name, id, caption, act) in actions {
        let sheet = sheet.clone();
        button(name, id, caption)?
            .cast::<IButtonBase>()?
            .Click(move |_, _| {
                if let Some(shell) = Shell::current() {
                    act(&sheet, &shell);
                }
            })?
            .forget();
    }
    let closing = dialog.clone();
    button("Close", ids::SPACING_CLOSE, tr!("Close"))?
        .cast::<IButtonBase>()?
        .Click(move |_, _| {
            let _ = closing.Hide();
        })?
        .forget();
    // The focus stays in the sheet when a closing menu takes it back.
    crate::form::focus_first(&dialog, &glyph_field.cast::<UIElement>()?)?;
    dialog
        .cast::<IUIElement>()?
        .SetXamlRoot(&shell.xaml_root()?)?;
    let _shown = dialog.ShowAsync()?;
    Ok(())
}
