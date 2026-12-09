//! Font › Compose Han…: the sheet runs one of two commands as one undo
//! step. `font compose --han <n>` composes the most frequent ideographs
//! that the font lacks, on the list that it is scored on. `font compose
//! --han --missing [--block <range>] [--placeholders]` composes every
//! character of a block that the font lacks. The sheet also sets the
//! frequency list that the font is scored on (`font coverage
//! --save-frequency <file>`, `font coverage --clear-frequency`), each as its
//! own undo step.
//!
//! Compose is grey while the form cannot succeed, and the line under the
//! form explains why. Compose closes the form, since Windows shows one
//! dialog at a time, and the work runs off the main thread under a dialog
//! of its own, whose Cancel can stop it until the font is being written.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use loveletter_font::Op;
use loveletter_font::han_frequency::{SavedFrequencyList, read_frequency_file};
use loveletter_font::han_missing::{Block, HanRequest};
use loveletter_ui_ids as ids;
use loveletter_ui_text::{tr, trf};
use windows_core::*;

use crate::bindings::*;
use crate::identify::{identify, identify_named};
use crate::long_work::{End, Kind, Work};
use crate::shell::{Shell, plain_error};

thread_local! {
    /// The form while it is up.
    static OPEN: RefCell<Option<Rc<Form>>> = const { RefCell::new(None) };
    /// What Compose asked for: the work starts once the form has closed.
    static ASKED: RefCell<Option<HanRequest>> = const { RefCell::new(None) };
}

struct Form {
    dialog: ContentDialog,
    what: ComboBox,
    count: TextBox,
    block: TextBox,
    placeholders: CheckBox,
    frequency: TextBlock,
    file: TextBox,
    save: Button,
    clear: Button,
    reason: TextBlock,
    apply: Button,
}

fn text_of(field: &TextBox) -> String {
    field.Text().map(|t| t.to_string()).unwrap_or_default()
}

fn enable<E: Interface>(control: &E, on: bool) {
    let _ = control.cast::<IControl>().and_then(|c| c.SetIsEnabled(on));
}

impl Form {
    fn missing_chosen(&self) -> bool {
        self.what
            .cast::<ISelector>()
            .and_then(|s| s.SelectedIndex())
            .is_ok_and(|i| i == 1)
    }

    /// What the form asks for, or why it cannot be composed.
    fn request(&self) -> std::result::Result<HanRequest, String> {
        if self.missing_chosen() {
            let block = Block::parse(&text_of(&self.block))
                .map_err(|_| ids::compose_han_invalid_block_line())?;
            Ok(HanRequest::Missing {
                block,
                placeholders: self
                    .placeholders
                    .cast::<IToggleButton>()
                    .and_then(|t| t.IsChecked())
                    .unwrap_or(false),
            })
        } else {
            match text_of(&self.count).trim().parse::<usize>() {
                Ok(n) if n > 0 => Ok(HanRequest::Frequent(n)),
                _ => Err(ids::compose_han_invalid_count_line()),
            }
        }
    }

    /// The form changed. The fields that belong to the other choice turn
    /// grey. Compose stays grey, with the reason under the form, while the
    /// form cannot succeed.
    fn follow_form(&self) {
        let missing = self.missing_chosen();
        enable(&self.count, !missing);
        enable(&self.block, missing);
        enable(&self.placeholders, missing);
        enable(&self.save, !text_of(&self.file).trim().is_empty());
        let reason = self.request().err().unwrap_or_default();
        let _ = self.reason.SetText(&reason);
        enable(&self.apply, reason.is_empty());
    }

    /// Show which list the font is scored on. Use Built-in is grey when
    /// that is already the built-in lists.
    fn follow_list(&self, shell: &Shell) {
        let saved = shell
            .of_font(|f| {
                f.frequency_list
                    .as_ref()
                    .map(|l| (l.name.clone(), l.characters.chars().count()))
            })
            .flatten();
        let line = ids::compose_han_frequency_line(saved.as_ref().map(|(n, c)| (n.as_str(), *c)));
        let _ = self.frequency.SetText(&line);
        enable(&self.clear, saved.is_some());
    }

    /// Save with Font: save the typed list with the font, as `font coverage
    /// --save-frequency <file>` saves it, in one undo step.
    fn save_list(&self, shell: &Shell) {
        let typed = text_of(&self.file).trim().to_owned();
        if typed.is_empty() {
            return;
        }
        let failed = tr!("Could not save the frequency list");
        let list = match read_frequency_file(Path::new(&typed)) {
            Ok(list) => list,
            Err(e) => return shell.set_status(&plain_error(failed, &e)),
        };
        let saved = SavedFrequencyList::from_list(&list);
        let name = saved.name.clone();
        match shell.op_execute(Op::SetFrequencyList { list: Some(saved) }, failed) {
            Ok(()) => shell.set_status(&trf!("Saved the frequency list {} with the font", name)),
            Err(text) => shell.set_status(&text),
        }
        self.follow_list(shell);
    }

    /// Use Built-in: forget the saved list, as `font coverage
    /// --clear-frequency` forgets it, in one undo step.
    fn clear_list(&self, shell: &Shell) {
        let op = Op::SetFrequencyList { list: None };
        match shell.op_execute(op, tr!("Could not save the frequency list")) {
            Ok(()) => shell.set_status(tr!("The font is judged on the built-in lists again")),
            Err(text) => shell.set_status(&text),
        }
        self.follow_list(shell);
    }

    /// Compose: the form closes, and the work starts once it has.
    fn compose(&self) {
        let Ok(request) = self.request() else {
            return;
        };
        ASKED.with(|a| *a.borrow_mut() = Some(request));
        let _ = self.dialog.Hide();
    }
}

/// The font changed, here or in another process: the list line follows.
pub fn refresh(shell: &Shell) {
    if let Some(form) = OPEN.with(|o| o.borrow().clone()) {
        form.follow_list(shell);
    }
}

/// Compose the characters off the main thread, as `font compose --han`
/// does, under a dialog with a progress line and Cancel.
fn start(shell: &Rc<Shell>, request: HanRequest) {
    if shell.job_runs(ids::COMPOSE_HAN_SHEET) {
        return;
    }
    let Some(place) = shell.place() else {
        shell.set_status(tr!("Open or create a font first."));
        return;
    };
    let kind = Kind {
        title: || tr!("Compose Han Characters"),
        sheet: ids::COMPOSE_HAN_SHEET,
        progress: ids::COMPOSE_HAN_PROGRESS,
        cancel: ids::COMPOSE_HAN_CANCEL,
        progress_line: |_, _| ids::compose_han_progress_line(false),
        cancelled_line: ids::compose_han_cancelled_line,
    };
    Work::start(
        shell,
        kind,
        place.path().to_path_buf(),
        move |commit, _told| {
            place.open()?.execute_worked_out_or_nothing(
                |font| loveletter_font::han_missing::compose_requested(font, &request),
                commit,
            )
        },
        |shell, end| match end {
            End::Written(worked) => {
                shell.record_carry(worked.carry, worked.only);
                shell.set_last_change(&ids::composed_han_line(&worked.extra));
            }
            End::Unchanged(_) => shell.set_status(&ids::compose_han_nothing_line()),
            End::Failed(e) => {
                shell.set_status(&plain_error(tr!("Could not compose the characters"), &e))
            }
            End::Elsewhere(font) => shell.set_status(&ids::written_elsewhere_line(
                &crate::long_work::font_label(&font),
            )),
            End::Stopped => shell.set_status(&ids::compose_han_cancelled_line()),
        },
    );
}

/// Font › Compose Han…
pub fn show() {
    let Some(shell) = Shell::current() else {
        return;
    };
    if OPEN.with(|o| o.borrow().is_some()) || shell.job_runs(ids::COMPOSE_HAN_SHEET) {
        return;
    }
    if !shell.has_font() {
        shell.set_status(tr!("Open or create a font first."));
        return;
    }
    if let Err(e) = build(&shell) {
        crate::log::line(&format!("the Compose Han sheet could not be shown: {e}"));
    }
}

fn build(shell: &Rc<Shell>) -> Result<()> {
    let panel: StackPanel = crate::markup::load(&format!(
        r#"<StackPanel {namespaces} Spacing="10" MinWidth="460">
  <TextBlock x:Name="Intro" TextWrapping="Wrap"/>
  <TextBlock x:Name="WhatCaption"/>
  <ComboBox x:Name="What" HorizontalAlignment="Stretch"/>
  <TextBlock x:Name="CountCaption"/>
  <TextBox x:Name="Count" InputScope="Number"/>
  <TextBlock x:Name="BlockCaption"/>
  <TextBox x:Name="Block" IsEnabled="False"/>
  <CheckBox x:Name="Placeholders" IsEnabled="False"/>
  <TextBlock x:Name="FrequencyCaption"/>
  <TextBlock x:Name="Frequency" TextWrapping="Wrap"/>
  <Grid ColumnSpacing="8">
    <Grid.ColumnDefinitions><ColumnDefinition Width="*"/><ColumnDefinition Width="Auto"/></Grid.ColumnDefinitions>
    <TextBox x:Name="File"/>
    <Button x:Name="Choose" Grid.Column="1"/>
  </Grid>
  <StackPanel Orientation="Horizontal" Spacing="8">
    <Button x:Name="Save" IsEnabled="False"/>
    <Button x:Name="Clear"/>
  </StackPanel>
  <TextBlock x:Name="Reason" TextWrapping="Wrap" Opacity="0.7"/>
  <StackPanel Orientation="Horizontal" Spacing="8" HorizontalAlignment="Right">
    <Button x:Name="Apply" Style="{{ThemeResource AccentButtonStyle}}"/>
    <Button x:Name="Cancel"/>
  </StackPanel>
</StackPanel>"#,
        namespaces = crate::markup::NAMESPACES
    ))?;
    let title = ids::compose_han_title();
    let dialog = crate::markup::dialog()?;
    identify(&dialog, ids::COMPOSE_HAN_SHEET)?;
    AutomationProperties::SetName(&dialog, &title)?;
    dialog.SetTitle(&PropertyValue::CreateString(&title)?)?;
    dialog.cast::<IContentControl>()?.SetContent(&panel)?;

    for (name, words) in [
        (
            "Intro",
            tr!(
                "Composes the characters from their structures (Henry Chan's, MIT): the parts first, as one undo step."
            ),
        ),
        ("WhatCaption", tr!("Compose:")),
        ("CountCaption", tr!("How many:")),
        ("BlockCaption", tr!("Block:")),
        ("FrequencyCaption", tr!("Frequency list:")),
    ] {
        crate::markup::find::<_, TextBlock>(&panel, name)?.SetText(words)?;
    }
    let what: ComboBox = crate::markup::find(&panel, "What")?;
    identify_named(&what, ids::COMPOSE_HAN_WHAT, tr!("Compose:"))?;
    let entries = what.cast::<IItemsControl>()?.Items()?;
    for title in [
        ids::compose_han_what_frequent(),
        ids::compose_han_what_missing(),
    ] {
        entries.Append(&PropertyValue::CreateString(&title)?)?;
    }
    what.cast::<ISelector>()?.SetSelectedIndex(0)?;
    let field = |name: &str, id: &str, words: &str| -> Result<TextBox> {
        let field: TextBox = crate::markup::find(&panel, name)?;
        identify_named(&field, id, words)?;
        Ok(field)
    };
    let count = field("Count", ids::COMPOSE_HAN_COUNT, tr!("How many:"))?;
    count.SetText("100")?;
    let block = field("Block", ids::COMPOSE_HAN_BLOCK, tr!("Block:"))?;
    block.SetText(ids::COMPOSE_HAN_DEFAULT_BLOCK)?;
    let placeholders: CheckBox = crate::markup::find(&panel, "Placeholders")?;
    let placeholders_words = tr!("Add a placeholder cross for each part nothing drawn looks like");
    identify_named(
        &placeholders,
        ids::COMPOSE_HAN_PLACEHOLDERS,
        placeholders_words,
    )?;
    placeholders
        .cast::<IContentControl>()?
        .SetContent(&PropertyValue::CreateString(placeholders_words)?)?;
    let frequency: TextBlock = crate::markup::find(&panel, "Frequency")?;
    identify(&frequency, ids::COMPOSE_HAN_FREQUENCY)?;
    let file = field(
        "File",
        ids::COMPOSE_HAN_FREQUENCY_FILE,
        tr!("Frequency list:"),
    )?;
    file.SetPlaceholderText(tr!("A file of one character per line, most frequent first"))?;
    let button = |name: &str, id: &str, caption: &str| -> Result<Button> {
        let button: Button = crate::markup::find(&panel, name)?;
        identify_named(&button, id, caption)?;
        button
            .cast::<IContentControl>()?
            .SetContent(&PropertyValue::CreateString(caption)?)?;
        Ok(button)
    };
    let choose = button(
        "Choose",
        ids::COMPOSE_HAN_FREQUENCY_CHOOSE,
        tr!("Choose\u{2026}"),
    )?;
    let save = button(
        "Save",
        ids::COMPOSE_HAN_FREQUENCY_SAVE,
        tr!("Save with Font"),
    )?;
    let clear = button(
        "Clear",
        ids::COMPOSE_HAN_FREQUENCY_CLEAR,
        tr!("Use Built-in"),
    )?;
    let apply = button("Apply", ids::COMPOSE_HAN_APPLY, tr!("Compose"))?;
    let cancel = button("Cancel", ids::COMPOSE_HAN_CANCEL, tr!("Cancel"))?;
    let reason: TextBlock = crate::markup::find(&panel, "Reason")?;
    identify(&reason, ids::COMPOSE_HAN_PROGRESS)?;

    let form = Rc::new(Form {
        dialog: dialog.clone(),
        what: what.clone(),
        count: count.clone(),
        block: block.clone(),
        placeholders,
        frequency,
        file: file.clone(),
        save: save.clone(),
        clear: clear.clone(),
        reason,
        apply: apply.clone(),
    });
    OPEN.with(|o| *o.borrow_mut() = Some(form.clone()));
    form.follow_list(shell);
    form.follow_form();

    let on = |act: fn(&Form)| {
        move || {
            if let Some(form) = OPEN.with(|o| o.borrow().clone()) {
                act(&form);
            }
        }
    };
    let with_shell = |act: fn(&Form, &Shell)| {
        move || {
            if let (Some(form), Some(shell)) = (OPEN.with(|o| o.borrow().clone()), Shell::current())
            {
                act(&form, &shell);
            }
        }
    };
    let chose = on(Form::follow_form);
    what.cast::<ISelector>()?
        .SelectionChanged(move |_, _| chose())?
        .forget();
    for field in [&count, &block, &file] {
        let typed = on(Form::follow_form);
        field.TextChanged(move |_, _| typed())?.forget();
    }
    // Return in a number field composes, as the default button would.
    for field in [&count, &block] {
        let entered = on(Form::compose);
        field
            .cast::<IUIElement>()?
            .KeyDown(move |_, args| {
                if let Some(args) = args.as_ref()
                    && args.Key().ok() == Some(VirtualKey::Enter)
                {
                    let _ = args.SetHandled(true);
                    entered();
                }
            })?
            .forget();
    }
    let placed = on(Form::follow_form);
    form.placeholders
        .cast::<IButtonBase>()?
        .Click(move |_, _| placed())?
        .forget();
    let target = file.clone();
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
    let saved = with_shell(Form::save_list);
    save.cast::<IButtonBase>()?
        .Click(move |_, _| saved())?
        .forget();
    let cleared = with_shell(Form::clear_list);
    clear
        .cast::<IButtonBase>()?
        .Click(move |_, _| cleared())?
        .forget();
    let composed = on(Form::compose);
    apply
        .cast::<IButtonBase>()?
        .Click(move |_, _| composed())?
        .forget();
    // Cancel before Compose: the sheet closes and nothing has changed.
    let closing = dialog.clone();
    cancel
        .cast::<IButtonBase>()?
        .Click(move |_, _| {
            let _ = closing.Hide();
        })?
        .forget();
    dialog
        .Closed(|_, _| {
            OPEN.with(|o| o.borrow_mut().take());
            if let Some(request) = ASKED.with(|a| a.borrow_mut().take())
                && let Some(shell) = Shell::current()
            {
                start(&shell, request);
            }
        })?
        .forget();
    let first = what.clone();
    // The focus stays in the sheet when a closing menu takes it back.
    crate::form::focus_first(&dialog, &first.cast::<UIElement>()?)?;
    dialog
        .cast::<IUIElement>()?
        .SetXamlRoot(&shell.xaml_root()?)?;
    let _shown = dialog.ShowAsync()?;
    Ok(())
}
