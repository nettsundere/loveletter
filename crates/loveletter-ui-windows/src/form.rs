//! A small form in a dialog: a few fields, what went wrong, and Apply and
//! Cancel. The sheets of the menu items that take one or two values are all
//! this form (Glyph › Advance…, Sidebearings…, Transform…), as they are in
//! the other two apps. A sheet states its fields and what Apply does; the
//! layout is markup that this module writes from the fields, and the
//! identifiers are the ones that the other apps give the same controls.

use std::rc::Rc;

use windows_core::*;

use crate::bindings::*;
use crate::identify::{identify, identify_named};
use crate::shell::Shell;

/// What a field holds, and so which control it is.
#[derive(Debug, Clone)]
pub enum FieldKind {
    /// Text: a text box that starts with `start`. Apply gets its text.
    Text { start: String },
    /// A switch: a check box. Apply gets `true` or `false`.
    Check { on: bool },
    /// One of a few values: a list that opens. Apply gets the number of
    /// the chosen item, counted from 0.
    Choice { items: Vec<String>, chosen: usize },
    /// A line that is only read: what the thing is now. Apply gets nothing
    /// for it (an empty text).
    Note { text: String },
}

/// One field of a form: its caption, the identifier of its control, and
/// what it holds.
#[derive(Debug, Clone)]
pub struct FormField {
    pub caption: String,
    pub id: &'static str,
    pub kind: FieldKind,
    /// What an empty text field says that it wants.
    pub placeholder: Option<String>,
}

/// The control of a field, for reading what it holds.
#[derive(Debug, Clone)]
enum Control {
    Note,
    Text(TextBox),
    Check(CheckBox),
    Choice(ComboBox),
}

impl Control {
    fn value(&self) -> String {
        match self {
            Control::Note => String::new(),
            Control::Text(entry) => entry.Text().map(|t| t.to_string()).unwrap_or_default(),
            Control::Check(check) => check
                .cast::<IToggleButton>()
                .and_then(|t| t.IsChecked())
                .unwrap_or(false)
                .to_string(),
            Control::Choice(list) => list
                .cast::<ISelector>()
                .and_then(|s| s.SelectedIndex())
                .unwrap_or(0)
                .max(0)
                .to_string(),
        }
    }
}

/// A form: its title, its fields and the identifiers of its parts.
#[derive(Debug, Clone)]
pub struct Form {
    pub sheet_id: &'static str,
    pub title: String,
    pub fields: Vec<FormField>,
    pub error_id: &'static str,
    pub apply_id: &'static str,
    pub apply_caption: String,
    pub cancel_id: &'static str,
    pub cancel_caption: String,
}

/// What a form is made of, once its markup is loaded and its controls
/// carry their identifiers and captions.
struct Built {
    dialog: ContentDialog,
    controls: Vec<Control>,
    /// The text fields, in which Return presses Apply.
    boxes: Vec<TextBox>,
    error: TextBlock,
    apply: Button,
    other: Button,
    cancel: Button,
}

/// Load the layout of `form` and name its controls.
fn build(form: &Form) -> Result<Built> {
    // The layout: each field under its caption, then the error, then the
    // buttons in the Windows order, the action first and Cancel last.
    let mut fields = String::new();
    for (i, field) in form.fields.iter().enumerate() {
        fields.push_str(&match field.kind {
            FieldKind::Text { .. } => format!(
                "    <TextBlock x:Name=\"Caption{i}\"/>\n    <TextBox x:Name=\"Field{i}\"/>\n"
            ),
            FieldKind::Check { .. } => format!("    <CheckBox x:Name=\"Field{i}\"/>\n"),
            FieldKind::Note { .. } => format!(
                "    <TextBlock x:Name=\"Caption{i}\"/>\n    <TextBlock x:Name=\"Field{i}\" TextWrapping=\"Wrap\" IsTextSelectionEnabled=\"True\"/>\n"
            ),
            FieldKind::Choice { .. } => format!(
                "    <TextBlock x:Name=\"Caption{i}\"/>\n    <ComboBox x:Name=\"Field{i}\" MinWidth=\"200\"/>\n"
            ),
        });
    }
    let panel: StackPanel = crate::markup::load(&format!(
        r#"<StackPanel {namespaces} Spacing="12" MinWidth="360">
  <StackPanel Spacing="6">
{fields}  </StackPanel>
  <TextBlock x:Name="Error" TextWrapping="Wrap"/>
  <StackPanel Orientation="Horizontal" Spacing="8" HorizontalAlignment="Right">
    <Button x:Name="Apply"/>
    <Button x:Name="Other" Visibility="Collapsed"/>
    <Button x:Name="Cancel"/>
  </StackPanel>
</StackPanel>"#,
        namespaces = crate::markup::NAMESPACES
    ))?;

    let dialog = crate::markup::dialog()?;
    identify(&dialog, form.sheet_id)?;
    AutomationProperties::SetName(&dialog, &form.title)?;
    dialog.SetTitle(&PropertyValue::CreateString(&form.title)?)?;
    dialog.cast::<IContentControl>()?.SetContent(&panel)?;

    let mut controls: Vec<Control> = Vec::new();
    let mut boxes: Vec<TextBox> = Vec::new();
    for (i, field) in form.fields.iter().enumerate() {
        let named = format!("Field{i}");
        let caption = |words: &str| -> Result<()> {
            crate::markup::find::<_, TextBlock>(&panel, &format!("Caption{i}"))?.SetText(words)
        };
        match &field.kind {
            FieldKind::Text { start } => {
                caption(&field.caption)?;
                let entry: TextBox = crate::markup::find(&panel, &named)?;
                entry.SetText(start)?;
                if let Some(wanted) = &field.placeholder {
                    entry.SetPlaceholderText(wanted)?;
                }
                identify_named(&entry, field.id, &field.caption)?;
                boxes.push(entry.clone());
                controls.push(Control::Text(entry));
            }
            FieldKind::Note { text } => {
                caption(&field.caption)?;
                let line: TextBlock = crate::markup::find(&panel, &named)?;
                line.SetText(text)?;
                if !field.id.is_empty() {
                    identify(&line, field.id)?;
                }
                controls.push(Control::Note);
            }
            FieldKind::Check { on } => {
                let check: CheckBox = crate::markup::find(&panel, &named)?;
                check
                    .cast::<IContentControl>()?
                    .SetContent(&PropertyValue::CreateString(&field.caption)?)?;
                check.cast::<IToggleButton>()?.SetIsChecked(Some(*on))?;
                identify_named(&check, field.id, &field.caption)?;
                controls.push(Control::Check(check));
            }
            FieldKind::Choice { items, chosen } => {
                caption(&field.caption)?;
                let list: ComboBox = crate::markup::find(&panel, &named)?;
                let into = list.cast::<IItemsControl>()?.Items()?;
                for item in items {
                    into.Append(&PropertyValue::CreateString(item)?)?;
                }
                list.cast::<ISelector>()?
                    .SetSelectedIndex(i32::try_from(*chosen).unwrap_or(0))?;
                identify_named(&list, field.id, &field.caption)?;
                controls.push(Control::Choice(list));
            }
        }
    }
    let error: TextBlock = crate::markup::find(&panel, "Error")?;
    identify(&error, form.error_id)?;
    let button = |name: &str, id: &str, caption: &str| -> Result<Button> {
        let button: Button = crate::markup::find(&panel, name)?;
        identify_named(&button, id, caption)?;
        button
            .cast::<IContentControl>()?
            .SetContent(&PropertyValue::CreateString(caption)?)?;
        Ok(button)
    };
    let apply_button = button("Apply", form.apply_id, &form.apply_caption)?;
    let cancel_button = button("Cancel", form.cancel_id, &form.cancel_caption)?;
    let other_button: Button = crate::markup::find(&panel, "Other")?;
    Ok(Built {
        dialog,
        controls,
        boxes,
        error,
        apply: apply_button,
        other: other_button,
        cancel: cancel_button,
    })
}

/// Show `form` over the window of `shell`. Apply hands what the fields
/// hold to `apply`, in the order of the fields, each as text (see
/// [`FieldKind`]). When `apply` succeeds the dialog
/// closes; when it fails, its words are shown under the fields and the
/// dialog stays, with what the person typed. Return in a field presses
/// Apply, and Esc closes the dialog.
pub fn show(
    shell: &Rc<Shell>,
    form: &Form,
    apply: impl Fn(&Shell, &[String]) -> std::result::Result<(), String> + 'static,
) -> Result<()> {
    show_with(shell, form, apply, None)
}

/// What an action of a form does: it succeeds, or it says in words why not.
pub type Act = Box<dyn Fn(&Shell) -> std::result::Result<(), String>>;

/// A second action of a form, between Apply and Cancel: its identifier,
/// its caption and what it does. Like Apply, it closes the dialog when it
/// succeeds and shows its words when it fails.
pub struct Other {
    pub id: &'static str,
    pub caption: String,
    pub act: Act,
}

/// [`show`], with a second action beside Apply when `other` names one
/// (Monospace has Proportional).
pub fn show_with(
    shell: &Rc<Shell>,
    form: &Form,
    apply: impl Fn(&Shell, &[String]) -> std::result::Result<(), String> + 'static,
    other: Option<Other>,
) -> Result<()> {
    let Built {
        dialog,
        controls,
        boxes,
        error,
        apply: apply_button,
        other: other_button,
        cancel: cancel_button,
    } = build(form)?;

    let closing = dialog.clone();
    cancel_button
        .cast::<IButtonBase>()?
        .Click(move |_, _| {
            let _ = closing.Hide();
        })?
        .forget();

    // Apply: the fields' texts go to the sheet's own code.
    let weak = Rc::downgrade(shell);
    let press = Rc::new({
        let controls = controls.clone();
        let error = error.clone();
        let closing = dialog.clone();
        move || {
            let Some(shell) = weak.upgrade() else {
                return;
            };
            let values: Vec<String> = controls.iter().map(Control::value).collect();
            match apply(&shell, &values) {
                Ok(()) => {
                    let _ = closing.Hide();
                }
                Err(words) => {
                    let _ = error.SetText(&words);
                }
            }
        }
    });
    let pressed = press.clone();
    apply_button
        .cast::<IButtonBase>()?
        .Click(move |_, _| pressed())?
        .forget();
    if let Some(other) = other {
        identify_named(&other_button, other.id, &other.caption)?;
        other_button
            .cast::<IContentControl>()?
            .SetContent(&PropertyValue::CreateString(&other.caption)?)?;
        other_button
            .cast::<IUIElement>()?
            .SetVisibility(Visibility::Visible)?;
        let weak = Rc::downgrade(shell);
        let error = error.clone();
        let closing = dialog.clone();
        other_button
            .cast::<IButtonBase>()?
            .Click(move |_, _| {
                let Some(shell) = weak.upgrade() else {
                    return;
                };
                match (other.act)(&shell) {
                    Ok(()) => {
                        let _ = closing.Hide();
                    }
                    Err(words) => {
                        let _ = error.SetText(&words);
                    }
                }
            })?
            .forget();
    }
    // Return in a field presses Apply.
    for entry in &boxes {
        let pressed = press.clone();
        entry
            .cast::<IUIElement>()?
            .KeyDown(move |_, args| {
                if let Some(args) = args.as_ref()
                    && matches!(args.Key(), Ok(VirtualKey::Enter))
                {
                    let _ = args.SetHandled(true);
                    pressed();
                }
            })?
            .forget();
    }
    // The keyboard starts in the first field, once the dialog is up.
    if let Some(first) = boxes.first().cloned() {
        dialog
            .Opened(move |_, _| {
                if let Ok(element) = first.cast::<IUIElement>() {
                    let _ = element.Focus(FocusState::Programmatic);
                }
            })?
            .forget();
    }
    dialog
        .cast::<IUIElement>()?
        .SetXamlRoot(&shell.xaml_root()?)?;
    let _shown = dialog.ShowAsync()?;
    Ok(())
}

/// Whether work is over: `None` while it runs.
pub type Ended = Option<std::result::Result<(), String>>;

/// Work that Apply started and the dialog waits for: what the dialog says
/// meanwhile, how to ask whether the work is over, and how to call it off.
pub struct Started {
    pub says: String,
    /// `None` while the work runs; then `Ok` (the dialog closes) or the
    /// words that say why it failed (the dialog stays).
    pub poll: Box<dyn FnMut(&Shell) -> Ended>,
    pub cancel: Box<dyn Fn()>,
    /// What the dialog says once Cancel called the work off.
    pub cancelled: String,
}

/// What a waiting form shares between its buttons and the window's tick.
struct Waiting {
    dialog: ContentDialog,
    error: TextBlock,
    apply: Button,
    started: std::cell::RefCell<Option<Started>>,
}

impl crate::long_work::Job for Rc<Waiting> {
    fn poll(&mut self, shell: &Shell) -> bool {
        let ended = match self.started.borrow_mut().as_mut() {
            Some(started) => (started.poll)(shell),
            // Cancelled: Cancel has already said so.
            None => return true,
        };
        let Some(ended) = ended else {
            return false;
        };
        self.started.borrow_mut().take();
        let _ = self
            .apply
            .cast::<IControl>()
            .and_then(|a| a.SetIsEnabled(true));
        match ended {
            Ok(()) => {
                let _ = self.dialog.Hide();
            }
            Err(words) => {
                let _ = self.error.SetText(&words);
            }
        }
        true
    }

    fn cancel(&mut self, _shell: &Shell) -> bool {
        false
    }

    fn sheet(&self) -> &'static str {
        ""
    }
}

/// A form whose Apply starts work that takes a while (Add Style draws a
/// whole style). While the work runs, the dialog says what it does, Apply
/// waits, and Cancel calls the work off and leaves the dialog open. With
/// no work running, Cancel closes the dialog.
pub fn show_waiting(
    shell: &Rc<Shell>,
    form: &Form,
    start: impl Fn(&Shell, &[String]) -> std::result::Result<Started, String> + 'static,
) -> Result<()> {
    let Built {
        dialog,
        controls,
        boxes,
        error,
        apply,
        cancel,
        ..
    } = build(form)?;
    // The keyboard starts in the first field, once the dialog is up.
    if let Some(first) = boxes.first().cloned() {
        dialog
            .Opened(move |_, _| {
                if let Ok(element) = first.cast::<IUIElement>() {
                    let _ = element.Focus(FocusState::Programmatic);
                }
            })?
            .forget();
    }
    let waiting = Rc::new(Waiting {
        dialog: dialog.clone(),
        error,
        apply: apply.clone(),
        started: std::cell::RefCell::new(None),
    });
    let state = waiting.clone();
    cancel
        .cast::<IButtonBase>()?
        .Click(move |_, _| {
            let running = state.started.borrow_mut().take();
            match running {
                Some(started) => {
                    (started.cancel)();
                    let _ = state.error.SetText(&started.cancelled);
                    let _ = state
                        .apply
                        .cast::<IControl>()
                        .and_then(|a| a.SetIsEnabled(true));
                }
                None => {
                    let _ = state.dialog.Hide();
                }
            }
        })?
        .forget();
    let weak = Rc::downgrade(shell);
    let state = waiting.clone();
    apply
        .cast::<IButtonBase>()?
        .Click(move |_, _| {
            let Some(shell) = weak.upgrade() else {
                return;
            };
            if state.started.borrow().is_some() {
                return;
            }
            let values: Vec<String> = controls.iter().map(Control::value).collect();
            match start(&shell, &values) {
                Ok(started) => {
                    let _ = state.error.SetText(&started.says);
                    let _ = state
                        .apply
                        .cast::<IControl>()
                        .and_then(|a| a.SetIsEnabled(false));
                    *state.started.borrow_mut() = Some(started);
                    shell.follow_job(Box::new(state.clone()));
                }
                Err(words) => {
                    let _ = state.error.SetText(&words);
                }
            }
        })?
        .forget();
    dialog
        .cast::<IUIElement>()?
        .SetXamlRoot(&shell.xaml_root()?)?;
    let _shown = dialog.ShowAsync()?;
    Ok(())
}

/// Start the keyboard in `first` when `dialog` opens.
///
/// A dialog moves the focus into itself as it opens, onto the first of its
/// controls that takes the focus. That is not always the first field: Set
/// Kern Pair has its Vertical box above the fields. So when the focus first
/// comes into the dialog, the field takes it, once. A field that cannot
/// take it then (a list that has no rows yet) leaves it where the dialog
/// put it, inside the dialog.
///
/// Every later move stays as it is: Tab, a click, and the app's own moves
/// inside the dialog. Nothing here counts time or waits for a key. The app
/// used to put the focus back on the field for two seconds after the
/// dialog opened. In those two seconds it also took back the person's own
/// Tab onto the dialog's first control, so Shift+Tab from the first field
/// of Set Kern Pair moved nothing (the walk with Tab, 2026-11-28).
///
/// The field does not take the focus while the dialog moves it. A move that
/// is sent elsewhere at that point is lost when the new control cannot take
/// the focus: the Reference Fonts sheet then left the focus on the menu
/// bar, outside the sheet (2026-11-30).
pub fn focus_first(dialog: &ContentDialog, first: &UIElement) -> Result<()> {
    // Whether the focus has come into the dialog since it opened.
    let entered: Rc<std::cell::Cell<bool>> = Rc::default();
    let field = first.clone();
    let inside = dialog.clone();
    let came_in = entered.clone();
    // The window-wide handler lives while the dialog is open.
    let revoker = FocusManager::GotFocus(move |_, _| {
        if came_in.get() {
            return;
        }
        let focused = inside
            .cast::<IUIElement>()
            .and_then(|d| d.XamlRoot())
            .and_then(|root| FocusManager::GetFocusedElementWithRoot(&root))
            .ok();
        if !focused.as_ref().is_some_and(|f| lies_in(f, &inside)) {
            return;
        }
        came_in.set(true);
        let on_the_field = focused
            .and_then(|f| f.cast::<IUnknown>().ok())
            .is_some_and(|f| field.cast::<IUnknown>().is_ok_and(|field| field == f));
        if !on_the_field {
            let _ = field.Focus(FocusState::Programmatic);
        }
    })?;
    let held = std::cell::RefCell::new(Some(revoker));
    dialog
        .Closed(move |_, _| {
            held.borrow_mut().take();
            entered.set(false);
        })?
        .forget();
    Ok(())
}

/// Whether `element` lies in `dialog`: the dialog is among its logical
/// parents.
fn lies_in(element: &IInspectable, dialog: &ContentDialog) -> bool {
    let Ok(dialog) = dialog.cast::<IUnknown>() else {
        return false;
    };
    let mut node = element.cast::<DependencyObject>().ok();
    // A sheet is a few dozen levels deep at most.
    for _ in 0..64 {
        let Some(at) = node else {
            return false;
        };
        if at.cast::<IUnknown>().is_ok_and(|n| n == dialog) {
            return true;
        }
        node = at.cast::<FrameworkElement>().and_then(|e| e.Parent()).ok();
    }
    false
}
