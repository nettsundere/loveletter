//! The Set Kern Pair sheet: two glyphs and the kerning value between them,
//! then Apply. These are the three inputs that `loveletter kern set`
//! takes. Under the fields, the sheet draws the pair at the value being
//! typed, before anything is written (what `kern try` draws for one value).
//! After Apply, the sheet names the pairs that the voice kerned again with
//! the hand pair (`kern set`'s `rekerned_pairs`). Keep Only This Pair takes
//! that back and keeps the pair, as `kern set --no-rekern` does. Tick
//! Vertical to kern a column pair instead, as `kern set --vertical` does:
//! the captions then read Upper and Lower, and the preview draws the
//! column.

use std::cell::RefCell;
use std::rc::Rc;

use loveletter_render::{SceneOptions, column_pair_scene, layout_sha, text_scene};
use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;
use windows_core::*;

use crate::bindings::*;
use crate::identify::{identify, identify_named};
use crate::picture::Picture;
use crate::shell::Shell;

/// What Apply set, kept for Keep Only This Pair: the pair, its value, the
/// history entry of the change and how many pairs it kerned again.
#[derive(Debug, Clone)]
struct Applied {
    left: String,
    right: String,
    value: f64,
    id: u64,
    rekerned: usize,
}

/// The sheet's controls, which its handlers share.
struct Sheet {
    dialog: ContentDialog,
    vertical: CheckBox,
    left: TextBox,
    right: TextBox,
    value: TextBox,
    left_caption: TextBlock,
    right_caption: TextBlock,
    preview: Rc<Picture>,
    rekerned: TextBlock,
    error: TextBlock,
    keep_only: Button,
    cancel: Button,
    applied: RefCell<Option<Applied>>,
}

fn text(field: &TextBox) -> String {
    field
        .Text()
        .map(|t| t.to_string().trim().to_owned())
        .unwrap_or_default()
}

impl Sheet {
    fn is_vertical(&self) -> bool {
        self.vertical
            .cast::<IToggleButton>()
            .and_then(|t| t.IsChecked())
            .unwrap_or(false)
    }

    /// The captions read Upper and Lower while Vertical is ticked, and the
    /// names that a screen reader reads follow them.
    fn relabel(&self) {
        let (l, r) = if self.is_vertical() {
            (tr!("Upper"), tr!("Lower"))
        } else {
            (tr!("Left"), tr!("Right"))
        };
        let _ = self.left_caption.SetText(l);
        let _ = self.right_caption.SetText(r);
        let _ = AutomationProperties::SetName(&self.left, l);
        let _ = AutomationProperties::SetName(&self.right, r);
    }

    /// Draw the pair with the kern typed between them, writing nothing.
    /// In Vertical mode, the column that the two glyphs form.
    fn redraw(&self, shell: &Shell) {
        let (l, r) = (text(&self.left), text(&self.right));
        let kern = text(&self.value).parse::<f64>().unwrap_or(0.0);
        let vertical = self.is_vertical();
        let drawn = shell
            .of_font(|font| {
                if vertical {
                    return column_pair_scene(font, &l, &r, kern);
                }
                if !(font.glyphs.contains_key(&l) && font.glyphs.contains_key(&r)) {
                    return None;
                }
                let layout = loveletter_font::layout_pair(font, &l, &r, kern);
                let scene = text_scene(font, &layout, &SceneOptions::SHAPE).ok()?;
                Some((scene, layout_sha(font, &layout)))
            })
            .flatten();
        // Nothing drawn is a layout of nothing (`layout:-`), as in the
        // other two apps, so a scenario reads one value everywhere.
        let sha = drawn
            .as_ref()
            .map_or("-".to_owned(), |(_, sha)| sha.clone());
        let value = if vertical {
            ids::preview_column_value(&sha)
        } else {
            ids::preview_value(&sha)
        };
        let _ = self.preview.show(drawn.map(|(scene, _)| scene), value);
    }

    fn say(&self, words: &str) {
        let _ = self.error.SetText(words);
    }

    fn apply(&self, shell: &Shell) {
        let failed = tr!("Could not set the pair");
        let (left, right) = (text(&self.left), text(&self.right));
        if left.is_empty() || right.is_empty() {
            return self.say(tr!("Name both glyphs of the pair."));
        }
        let Ok(value) = text(&self.value).parse::<f64>() else {
            return self.say(tr!("Write the kern value as a number, like -40."));
        };
        // Vertical: `kern set --vertical`, one undo step with nothing
        // kerned again, so the sheet closes once the pair is set.
        if self.is_vertical() {
            let op = shell.of_font(|font| {
                loveletter_font::vertical_kerning::hand_set_op(font, &left, &right, value)
            });
            let done = match op {
                Some(Ok((op, ..))) => shell.op_execute(op, failed),
                Some(Err(e)) => Err(crate::shell::plain_error(failed, &e)),
                None => return,
            };
            return match done {
                Ok(()) => {
                    let _ = self.dialog.Hide();
                }
                Err(words) => self.say(&words),
            };
        }
        match shell.set_hand_pair(&left, &right, value, failed) {
            // Other pairs moved with the hand pair: the sheet stays open,
            // names them, and offers to keep only the hand pair.
            Ok((moved, Some(id))) if !moved.is_empty() => {
                let _ = self.rekerned.SetText(&ids::kern_set_rekerned_line(&moved));
                self.say("");
                let _ = self
                    .keep_only
                    .cast::<IUIElement>()
                    .and_then(|e| e.SetVisibility(Visibility::Visible));
                let _ = self
                    .cancel
                    .cast::<IContentControl>()
                    .and_then(|c| c.SetContent(&PropertyValue::CreateString(tr!("Done"))?));
                *self.applied.borrow_mut() = Some(Applied {
                    left,
                    right,
                    value,
                    id,
                    rekerned: moved.len(),
                });
            }
            Ok(_) => {
                let _ = self.dialog.Hide();
            }
            Err(words) => self.say(&words),
        }
    }

    fn keep_only(&self, shell: &Shell) {
        let Some(applied) = self.applied.borrow_mut().take() else {
            return;
        };
        match shell.keep_only_hand_pair(
            &applied.left,
            &applied.right,
            applied.value,
            applied.id,
            tr!("Could not set the pair"),
        ) {
            Ok(()) => {
                let _ = self.rekerned.SetText(&ids::kern_set_kept_only_line(
                    &applied.left,
                    &applied.right,
                    applied.rekerned,
                ));
                let _ = self
                    .keep_only
                    .cast::<IUIElement>()
                    .and_then(|e| e.SetVisibility(Visibility::Collapsed));
            }
            Err(words) => self.say(&words),
        }
    }
}

/// Font › Set Kern Pair…
pub fn show() {
    let Some(shell) = Shell::current() else {
        return;
    };
    if !shell.has_font() {
        shell.set_status(tr!("Open or create a font to kern it."));
        return;
    }
    if let Err(e) = build(&shell) {
        crate::log::line(&format!("the Set Kern Pair sheet could not be shown: {e}"));
    }
}

fn build(shell: &Rc<Shell>) -> Result<()> {
    let panel: StackPanel = crate::markup::load(&format!(
        r#"<StackPanel {namespaces} Spacing="12" MinWidth="400">
  <CheckBox x:Name="Vertical"/>
  <StackPanel Spacing="6">
    <TextBlock x:Name="LeftCaption"/>
    <TextBox x:Name="Left"/>
    <TextBlock x:Name="RightCaption"/>
    <TextBox x:Name="Right"/>
    <TextBlock x:Name="ValueCaption"/>
    <TextBox x:Name="Value"/>
  </StackPanel>
  <ContentControl x:Name="PreviewHost" Height="96" HorizontalContentAlignment="Stretch" VerticalContentAlignment="Stretch" IsTabStop="False"/>
  <TextBlock x:Name="Rekerned" TextWrapping="Wrap"/>
  <TextBlock x:Name="Error" TextWrapping="Wrap"/>
  <StackPanel Orientation="Horizontal" Spacing="8" HorizontalAlignment="Right">
    <Button x:Name="Apply"/>
    <Button x:Name="KeepOnly" Visibility="Collapsed"/>
    <Button x:Name="Cancel"/>
  </StackPanel>
</StackPanel>"#,
        namespaces = crate::markup::NAMESPACES
    ))?;
    let title = tr!("Set Kern Pair");
    let dialog = crate::markup::dialog()?;
    identify(&dialog, ids::KERN_SET_SHEET)?;
    AutomationProperties::SetName(&dialog, title)?;
    dialog.SetTitle(&PropertyValue::CreateString(title)?)?;
    dialog.cast::<IContentControl>()?.SetContent(&panel)?;

    let vertical: CheckBox = crate::markup::find(&panel, "Vertical")?;
    identify_named(&vertical, ids::KERN_SET_VERTICAL, tr!("Vertical"))?;
    vertical
        .cast::<IContentControl>()?
        .SetContent(&PropertyValue::CreateString(tr!("Vertical"))?)?;
    let field = |name: &str, id: &str| -> Result<TextBox> {
        let entry: TextBox = crate::markup::find(&panel, name)?;
        identify(&entry, id)?;
        Ok(entry)
    };
    let left = field("Left", ids::KERN_SET_LEFT)?;
    let right = field("Right", ids::KERN_SET_RIGHT)?;
    let value = field("Value", ids::KERN_SET_VALUE)?;
    AutomationProperties::SetName(&value, tr!("Value"))?;
    crate::markup::find::<_, TextBlock>(&panel, "ValueCaption")?.SetText(tr!("Value"))?;
    let preview = Picture::new(ids::KERN_SET_PREVIEW, tr!("Preview"))?;
    crate::markup::find::<_, ContentControl>(&panel, "PreviewHost")?
        .cast::<IContentControl>()?
        .SetContent(&preview.element)?;
    let rekerned: TextBlock = crate::markup::find(&panel, "Rekerned")?;
    identify(&rekerned, ids::KERN_SET_REKERNED)?;
    let error: TextBlock = crate::markup::find(&panel, "Error")?;
    identify(&error, ids::KERN_SET_ERROR)?;
    let button = |name: &str, id: &str, caption: &str| -> Result<Button> {
        let button: Button = crate::markup::find(&panel, name)?;
        identify_named(&button, id, caption)?;
        button
            .cast::<IContentControl>()?
            .SetContent(&PropertyValue::CreateString(caption)?)?;
        Ok(button)
    };
    let apply = button("Apply", ids::KERN_SET_APPLY, tr!("Apply"))?;
    let keep_only = button(
        "KeepOnly",
        ids::KERN_SET_KEEP_ONLY,
        tr!("Keep Only This Pair"),
    )?;
    let cancel = button("Cancel", ids::KERN_SET_CANCEL, tr!("Cancel"))?;

    let sheet = Rc::new(Sheet {
        dialog: dialog.clone(),
        vertical: vertical.clone(),
        left: left.clone(),
        right: right.clone(),
        value: value.clone(),
        left_caption: crate::markup::find(&panel, "LeftCaption")?,
        right_caption: crate::markup::find(&panel, "RightCaption")?,
        preview,
        rekerned,
        error,
        keep_only: keep_only.clone(),
        cancel: cancel.clone(),
        applied: RefCell::new(None),
    });
    sheet.relabel();
    sheet.redraw(shell);

    // The pair is drawn again as it is typed.
    for entry in [&left, &right, &value] {
        let drawing = sheet.clone();
        entry
            .TextChanged(move |_, _| {
                if let Some(shell) = Shell::current() {
                    drawing.redraw(&shell);
                }
            })?
            .forget();
        // Return in a field presses Apply.
        let sheet = sheet.clone();
        entry
            .cast::<IUIElement>()?
            .KeyDown(move |_, args| {
                if let Some(args) = args.as_ref()
                    && matches!(args.Key(), Ok(VirtualKey::Enter))
                {
                    let _ = args.SetHandled(true);
                    if let Some(shell) = Shell::current() {
                        sheet.apply(&shell);
                    }
                }
            })?
            .forget();
    }
    // Ticking Vertical relabels the sides and draws the column at once.
    let toggled = sheet.clone();
    vertical
        .cast::<IButtonBase>()?
        .Click(move |_, _| {
            toggled.relabel();
            if let Some(shell) = Shell::current() {
                toggled.redraw(&shell);
            }
        })?
        .forget();
    let applying = sheet.clone();
    apply
        .cast::<IButtonBase>()?
        .Click(move |_, _| {
            if let Some(shell) = Shell::current() {
                applying.apply(&shell);
            }
        })?
        .forget();
    let keeping = sheet.clone();
    keep_only
        .cast::<IButtonBase>()?
        .Click(move |_, _| {
            if let Some(shell) = Shell::current() {
                keeping.keep_only(&shell);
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
    // The focus stays in the sheet when a closing menu takes it back.
    crate::form::focus_first(&dialog, &left.cast::<UIElement>()?)?;
    dialog
        .cast::<IUIElement>()?
        .SetXamlRoot(&shell.xaml_root()?)?;
    let _shown = dialog.ShowAsync()?;
    Ok(())
}
