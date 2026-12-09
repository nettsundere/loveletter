//! A question in a dialog: what happened, what the choice is, and a button
//! for each answer, in the Windows order: the answer that Return gives
//! first, Cancel last. Esc closes the dialog without an answer.

use std::rc::Rc;

use windows_core::*;

use crate::bindings::*;
use crate::identify::{identify, identify_named};
use crate::shell::Shell;

/// What an answer does.
pub type Act = Box<dyn Fn(&Shell)>;

/// One answer: the identifier of its button, its caption, and what it does.
/// An answer that does nothing only closes the dialog (Cancel).
pub struct Answer {
    pub id: &'static str,
    pub caption: String,
    pub act: Option<Act>,
}

/// Ask `title` and `detail` over the window of `shell`, with a button for
/// each of `answers`. The first answer is the one that Return gives.
pub fn show(
    shell: &Rc<Shell>,
    id: &'static str,
    title: &str,
    detail: &str,
    answers: Vec<Answer>,
) -> Result<()> {
    let mut buttons = String::new();
    for i in 0..answers.len() {
        buttons.push_str(&format!("    <Button x:Name=\"Answer{i}\"/>\n"));
    }
    let panel: StackPanel = crate::markup::load(&format!(
        r#"<StackPanel {namespaces} Spacing="12" MinWidth="360">
  <TextBlock x:Name="Detail" TextWrapping="Wrap"/>
  <StackPanel Orientation="Horizontal" Spacing="8" HorizontalAlignment="Right">
{buttons}  </StackPanel>
</StackPanel>"#,
        namespaces = crate::markup::NAMESPACES
    ))?;
    crate::markup::find::<_, TextBlock>(&panel, "Detail")?.SetText(detail)?;
    let dialog = crate::markup::dialog()?;
    identify(&dialog, id)?;
    AutomationProperties::SetName(&dialog, title)?;
    dialog.SetTitle(&PropertyValue::CreateString(title)?)?;
    dialog.cast::<IContentControl>()?.SetContent(&panel)?;
    // An answer acts once the dialog has closed: Windows shows one dialog
    // at a time, and an answer may open another (the work that it starts).
    let chosen: Rc<std::cell::RefCell<Option<Act>>> = Rc::new(std::cell::RefCell::new(None));
    let weak = Rc::downgrade(shell);
    let acting = chosen.clone();
    dialog
        .Closed(move |_, _| {
            let act = acting.borrow_mut().take();
            if let (Some(act), Some(shell)) = (act, weak.upgrade()) {
                act(&shell);
            }
        })?
        .forget();
    let mut first: Option<Button> = None;
    for (i, answer) in answers.into_iter().enumerate() {
        let button: Button = crate::markup::find(&panel, &format!("Answer{i}"))?;
        identify_named(&button, answer.id, &answer.caption)?;
        button
            .cast::<IContentControl>()?
            .SetContent(&PropertyValue::CreateString(&answer.caption)?)?;
        let closing = dialog.clone();
        let picked = chosen.clone();
        let act = std::cell::RefCell::new(answer.act);
        button
            .cast::<IButtonBase>()?
            .Click(move |_, _| {
                *picked.borrow_mut() = act.borrow_mut().take();
                let _ = closing.Hide();
            })?
            .forget();
        if first.is_none() {
            first = Some(button);
        }
    }
    // The keyboard starts on the first answer, so that Return gives it.
    if let Some(first) = first {
        crate::form::focus_first(&dialog, &first.cast::<UIElement>()?)?;
    }
    dialog
        .cast::<IUIElement>()?
        .SetXamlRoot(&shell.xaml_root()?)?;
    let _shown = dialog.ShowAsync()?;
    Ok(())
}
