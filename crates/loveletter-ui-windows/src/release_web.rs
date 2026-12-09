//! The Release for the Web sheet. It takes the inputs that `loveletter
//! font release-web` takes: the languages as check boxes, more characters,
//! a site's pages, the folder and Slices. It runs the same release off the
//! main thread, with a progress bar and Cancel, and shows the reply as a
//! table with a row for each style. The folder that it writes matches the
//! CLI's, file for file.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use loveletter_compile::web_release::{self, LANGUAGES, Request, WebRelease};
use loveletter_font::{BackgroundTask, ErrorCode, Polled};
use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;
use windows_core::*;

use crate::bindings::*;
use crate::identify::{identify, identify_named};
use crate::shell::{Shell, plain_error};

/// The sheet's controls.
struct Sheet {
    dialog: ContentDialog,
    languages: Vec<(&'static str, CheckBox)>,
    characters: TextBox,
    pages: TextBox,
    path: TextBox,
    slices: CheckBox,
    the_rest: TextBox,
    progress: ProgressBar,
    status: TextBlock,
    table: Rc<RefCell<String>>,
    table_host: ContentControl,
    run: Button,
    cancel: Button,
    running: std::cell::Cell<bool>,
    stop: RefCell<Option<Rc<BackgroundTask<loveletter_font::Result<WebRelease>>>>>,
}

fn text(field: &TextBox) -> String {
    field.Text().map(|t| t.to_string()).unwrap_or_default()
}

fn ticked(check: &CheckBox) -> bool {
    check
        .cast::<IToggleButton>()
        .and_then(|t| t.IsChecked())
        .unwrap_or(false)
}

fn enable<E: Interface>(control: &E, on: bool) {
    let _ = control.cast::<IControl>().and_then(|c| c.SetIsEnabled(on));
}

impl Sheet {
    /// What the sheet asks for, as `font release-web` takes it.
    fn request(&self) -> Request {
        let pages = text(&self.pages).trim().to_owned();
        Request {
            languages: self
                .languages
                .iter()
                .filter(|(_, check)| ticked(check))
                .map(|(tag, _)| (*tag).to_owned())
                .collect(),
            characters: text(&self.characters),
            characters_from: if pages.is_empty() {
                Vec::new()
            } else {
                vec![PathBuf::from(pages)]
            },
            slices: ticked(&self.slices),
            // A word in the field asks for the rest face, as `--the-rest`
            // does; an empty field asks for none.
            the_rest: Some(text(&self.the_rest).trim().to_owned()).filter(|tag| !tag.is_empty()),
        }
    }

    fn out(&self) -> PathBuf {
        PathBuf::from(text(&self.path).trim())
    }

    fn say(&self, words: &str) {
        let _ = self.status.SetText(words);
    }

    /// Release is offered only when the sheet asks for some character and
    /// names a folder, and no release runs; the status line says what is
    /// missing.
    fn follow_inputs(&self) {
        if self.running.get() {
            return;
        }
        let request = self.request();
        let asked = !request.languages.is_empty()
            || !request.characters.trim().is_empty()
            || !request.characters_from.is_empty();
        let folder = !self.out().as_os_str().is_empty();
        enable(&self.run, asked && folder);
        let hint = if !asked {
            ids::web_release::nothing_asked_line()
        } else if !folder {
            ids::web_release::no_folder_line()
        } else {
            ""
        };
        let showing = self
            .status
            .Text()
            .map(|t| t.to_string())
            .unwrap_or_default();
        if !hint.is_empty()
            || showing == ids::web_release::nothing_asked_line()
            || showing == ids::web_release::no_folder_line()
        {
            self.say(hint);
        }
    }

    /// While the release runs, the inputs and Release wait, the progress
    /// bar shows, and Cancel stops the release.
    fn set_busy(&self, busy: bool) {
        self.running.set(busy);
        enable(&self.run, !busy);
        enable(&self.cancel, true);
        let _ = self
            .progress
            .cast::<IRangeBase>()
            .and_then(|r| r.SetValue(0.0));
        let _ = self.progress.cast::<IUIElement>().and_then(|e| {
            e.SetVisibility(if busy {
                Visibility::Visible
            } else {
                Visibility::Collapsed
            })
        });
        for (_, check) in &self.languages {
            enable(check, !busy);
        }
        for field in [&self.characters, &self.pages, &self.path, &self.the_rest] {
            enable(field, !busy);
        }
        enable(&self.slices, !busy);
        let caption = if busy { tr!("Cancel") } else { tr!("Done") };
        if busy || self.table.borrow().is_empty() {
            let _ = self
                .cancel
                .cast::<IContentControl>()
                .and_then(|c| c.SetContent(&PropertyValue::CreateString(tr!("Cancel"))?));
        } else {
            let _ = self
                .cancel
                .cast::<IContentControl>()
                .and_then(|c| c.SetContent(&PropertyValue::CreateString(caption)?));
        }
        if !busy {
            self.follow_inputs();
        }
    }

    /// Fill the table with the reply, and say where the files went.
    fn show_reply(&self, shell: &Shell, reply: &WebRelease) {
        let value = serde_json::to_value(reply).unwrap_or_default();
        let _ = self.show_table(Some(&value));
        self.say(&ids::web_release::done_line(reply.styles.len(), &reply.dir));
        let name = Path::new(&reply.dir)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        shell.set_last_change(&ids::web_release::last_change_line(&name));
    }

    /// The table of a reply, or an empty one before the first release.
    fn show_table(&self, reply: Option<&serde_json::Value>) -> Result<()> {
        let columns: Vec<String> = ids::web_release::columns()
            .iter()
            .map(|c| (*c).to_owned())
            .collect();
        let (rows, value) = match reply {
            Some(reply) => (
                ids::web_release::rows(reply)
                    .into_iter()
                    .map(|r| r.to_vec())
                    .collect::<Vec<_>>(),
                ids::web_release::table_value(reply),
            ),
            None => (Vec::new(), String::new()),
        };
        let grid = crate::command_sheet::table_grid(&columns, &rows)?;
        let (list, cell) = crate::picture::list(
            ids::RELEASE_WEB_TABLE,
            tr!("Each style for the web"),
            &grid.cast()?,
        )?;
        *cell.borrow_mut() = value.clone();
        *self.table.borrow_mut() = value;
        self.table_host.cast::<IContentControl>()?.SetContent(&list)
    }
}

/// The release, followed by the window's tick.
struct Releasing {
    task: Rc<BackgroundTask<loveletter_font::Result<WebRelease>>>,
    sheet: Rc<Sheet>,
}

impl crate::long_work::Job for Releasing {
    fn poll(&mut self, shell: &Shell) -> bool {
        match self.task.poll() {
            Polled::Running => {
                if let Some(p) =
                    loveletter_font::progress::current().filter(|p| p.what == web_release::PROGRESS)
                {
                    let _ = self
                        .sheet
                        .progress
                        .cast::<IRangeBase>()
                        .and_then(|r| r.SetValue(100.0 * p.done as f64 / p.of.max(1) as f64));
                    self.sheet
                        .say(&ids::web_release::progress_line(p.done, p.of, &p.detail));
                }
                false
            }
            Polled::Done(result) => {
                self.sheet.stop.borrow_mut().take();
                match result {
                    Ok(reply) => {
                        self.sheet.show_reply(shell, &reply);
                        self.sheet.set_busy(false);
                        // Cancel now reads Done.
                        let _ =
                            self.sheet.cancel.cast::<IContentControl>().and_then(|c| {
                                c.SetContent(&PropertyValue::CreateString(tr!("Done"))?)
                            });
                        let _ = AutomationProperties::SetName(&self.sheet.cancel, tr!("Done"));
                    }
                    Err(e) if e.code == ErrorCode::Stopped => {
                        self.sheet.set_busy(false);
                        self.sheet.say(ids::web_release::stopped_line());
                    }
                    Err(e) => {
                        self.sheet.set_busy(false);
                        self.sheet.say(&plain_error(
                            tr!("Could not release the family for the web"),
                            &e,
                        ));
                    }
                }
                true
            }
            Polled::Stopped => {
                self.sheet.stop.borrow_mut().take();
                self.sheet.set_busy(false);
                self.sheet.say(ids::web_release::stopped_line());
                true
            }
        }
    }

    fn cancel(&mut self, _shell: &Shell) -> bool {
        self.task.cancel();
        true
    }

    fn sheet(&self) -> &'static str {
        ""
    }
}

/// Release: what `loveletter font release-web` does, off the main thread.
fn start(sheet: &Rc<Sheet>, shell: &Shell) {
    if sheet.running.get() {
        return;
    }
    let Some((store, font)) = shell.store_and_font() else {
        return;
    };
    let (request, out) = (sheet.request(), sheet.out());
    // The release keeps every core busy for minutes, so it runs on a pool
    // of its own: the window's own work never waits behind it.
    let task = Rc::new(BackgroundTask::start_answering(move |cancelled| {
        loveletter_font::background::apart(|| {
            web_release::release_web(&store, &font, &request, &out, cancelled)
        })
    }));
    *sheet.stop.borrow_mut() = Some(task.clone());
    sheet.set_busy(true);
    sheet.say(ids::web_release::starting_line());
    shell.follow_job(Box::new(Releasing {
        task,
        sheet: sheet.clone(),
    }));
}

/// Where the web release goes unless the person says otherwise: a folder
/// beside the source, named after the family (`sea-of-love-web`).
fn proposed_folder(root: &Path, family: &str) -> PathBuf {
    let words: Vec<String> = family
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect();
    let name = if words.is_empty() {
        "family".to_owned()
    } else {
        words.join("-")
    };
    root.join(format!("{name}-web"))
}

/// File › Release for the Web…
pub fn show() {
    let Some(shell) = Shell::current() else {
        return;
    };
    let (Some(font), Some(root)) = (shell.of_font(Clone::clone), shell.history_root()) else {
        shell.set_status(tr!("Open or create a font to export it."));
        return;
    };
    let proposed = proposed_folder(&root, &font.info.family);
    if let Err(e) = build(&shell, &font, &proposed) {
        crate::log::line(&format!(
            "the Release for the Web sheet could not be shown: {e}"
        ));
    }
}

fn build(shell: &Rc<Shell>, font: &loveletter_font::Font, proposed: &Path) -> Result<()> {
    let mut boxes = String::new();
    let shown: Vec<_> = LANGUAGES
        .iter()
        .filter_map(|language| {
            ids::web_release::LANGUAGE_BOXES
                .iter()
                .find(|(tag, _)| *tag == language.tag)
                .map(|(_, id)| (language, *id))
        })
        .collect();
    for i in 0..shown.len() {
        boxes.push_str(&format!("      <CheckBox x:Name=\"Language{i}\"/>\n"));
    }
    let panel: StackPanel = crate::markup::load(&format!(
        r#"<StackPanel {namespaces} Spacing="10" MinWidth="500">
  <TextBlock x:Name="LanguagesCaption"/>
  <StackPanel Orientation="Horizontal" Spacing="16">
{boxes}  </StackPanel>
  <TextBlock x:Name="CharactersCaption"/>
  <TextBox x:Name="Characters"/>
  <TextBlock x:Name="PagesCaption"/>
  <Grid ColumnSpacing="8">
    <Grid.ColumnDefinitions><ColumnDefinition Width="*"/><ColumnDefinition Width="Auto"/></Grid.ColumnDefinitions>
    <TextBox x:Name="Pages"/>
    <Button x:Name="ChoosePages" Grid.Column="1"/>
  </Grid>
  <TextBlock x:Name="PathCaption"/>
  <Grid ColumnSpacing="8">
    <Grid.ColumnDefinitions><ColumnDefinition Width="*"/><ColumnDefinition Width="Auto"/></Grid.ColumnDefinitions>
    <TextBox x:Name="Path"/>
    <Button x:Name="ChoosePath" Grid.Column="1"/>
  </Grid>
  <TextBlock x:Name="RestCaption"/>
  <TextBox x:Name="TheRest"/>
  <TextBlock x:Name="RestAbout" TextWrapping="Wrap" Opacity="0.7"/>
  <CheckBox x:Name="Slices"/>
  <TextBlock x:Name="SlicesAbout" TextWrapping="Wrap" Opacity="0.7"/>
  <TextBlock x:Name="About" TextWrapping="Wrap" Opacity="0.7"/>
  <ContentControl x:Name="TableHost" HorizontalContentAlignment="Stretch" IsTabStop="False"/>
  <ProgressBar x:Name="Progress" Maximum="100" Visibility="Collapsed"/>
  <TextBlock x:Name="Status" TextWrapping="Wrap"/>
  <StackPanel Orientation="Horizontal" Spacing="8" HorizontalAlignment="Right">
    <Button x:Name="Run"/>
    <Button x:Name="Cancel"/>
  </StackPanel>
</StackPanel>"#,
        namespaces = crate::markup::NAMESPACES
    ))?;
    let title = tr!("Release for the Web");
    let dialog = crate::markup::dialog()?;
    identify(&dialog, ids::RELEASE_WEB_SHEET)?;
    AutomationProperties::SetName(&dialog, title)?;
    dialog.SetTitle(&PropertyValue::CreateString(title)?)?;
    dialog.cast::<IContentControl>()?.SetContent(&panel)?;

    for (name, words) in [
        ("LanguagesCaption", tr!("Languages:")),
        ("CharactersCaption", tr!("Characters:")),
        ("PagesCaption", tr!("Pages:")),
        ("PathCaption", tr!("Folder:")),
        ("RestCaption", tr!("Other characters:")),
        ("RestAbout", ids::web_release::the_rest_about()),
        ("SlicesAbout", ids::web_release::slices_about()),
        ("About", ids::web_release::about()),
    ] {
        crate::markup::find::<_, TextBlock>(&panel, name)?.SetText(words)?;
    }
    let mut languages = Vec::new();
    for (i, (language, id)) in shown.iter().enumerate() {
        let check: CheckBox = crate::markup::find(&panel, &format!("Language{i}"))?;
        let caption = ids::web_release::language_caption(language.tag);
        identify_named(&check, id, caption)?;
        check
            .cast::<IContentControl>()?
            .SetContent(&PropertyValue::CreateString(caption)?)?;
        // Ticked at first where the font draws the language.
        check
            .cast::<IToggleButton>()?
            .SetIsChecked(Some(web_release::covers(font, language)))?;
        languages.push((language.tag, check));
    }
    let field = |name: &str, id: &str, words: &str, placeholder: &str| -> Result<TextBox> {
        let field: TextBox = crate::markup::find(&panel, name)?;
        identify_named(&field, id, words)?;
        if !placeholder.is_empty() {
            field.SetPlaceholderText(placeholder)?;
        }
        Ok(field)
    };
    let characters = field(
        "Characters",
        ids::RELEASE_WEB_CHARACTERS,
        tr!("Characters to keep"),
        tr!("More characters, such as \u{2192} \u{22ef} \u{2116}"),
    )?;
    let pages = field(
        "Pages",
        ids::RELEASE_WEB_PAGES,
        tr!("A site's pages to read characters from"),
        tr!("A site's folder or pages (optional)"),
    )?;
    let path = field("Path", ids::RELEASE_WEB_PATH, tr!("Folder"), "")?;
    path.SetText(&proposed.display().to_string())?;
    let the_rest = field(
        "TheRest",
        ids::RELEASE_WEB_THE_REST,
        tr!("The word for the face of the other characters"),
        tr!("A word such as rest (optional)"),
    )?;
    let slices: CheckBox = crate::markup::find(&panel, "Slices")?;
    identify_named(
        &slices,
        ids::RELEASE_WEB_SLICES,
        tr!("Split Han characters into slices"),
    )?;
    slices
        .cast::<IContentControl>()?
        .SetContent(&PropertyValue::CreateString(tr!(
            "Split Han characters into slices"
        ))?)?;
    let progress: ProgressBar = crate::markup::find(&panel, "Progress")?;
    identify_named(
        &progress,
        ids::RELEASE_WEB_PROGRESS,
        tr!("Release for the Web"),
    )?;
    let status: TextBlock = crate::markup::find(&panel, "Status")?;
    identify(&status, ids::RELEASE_WEB_STATUS)?;
    let button = |name: &str, id: &str, caption: &str| -> Result<Button> {
        let button: Button = crate::markup::find(&panel, name)?;
        identify_named(&button, id, caption)?;
        button
            .cast::<IContentControl>()?
            .SetContent(&PropertyValue::CreateString(caption)?)?;
        Ok(button)
    };
    let choose_pages = button(
        "ChoosePages",
        ids::RELEASE_WEB_PAGES_CHOOSE,
        tr!("Choose\u{2026}"),
    )?;
    let choose_path = button("ChoosePath", ids::RELEASE_WEB_CHOOSE, tr!("Choose\u{2026}"))?;
    let run = button("Run", ids::RELEASE_WEB_RUN, tr!("Release"))?;
    let cancel = button("Cancel", ids::RELEASE_WEB_CANCEL, tr!("Cancel"))?;
    let sheet = Rc::new(Sheet {
        dialog: dialog.clone(),
        languages,
        characters: characters.clone(),
        pages: pages.clone(),
        path: path.clone(),
        slices,
        the_rest,
        progress,
        status,
        table: Rc::new(RefCell::new(String::new())),
        table_host: crate::markup::find(&panel, "TableHost")?,
        run: run.clone(),
        cancel: cancel.clone(),
        running: std::cell::Cell::new(false),
        stop: RefCell::new(None),
    });
    sheet.show_table(None)?;
    sheet.follow_inputs();
    for (_, check) in &sheet.languages {
        let s = sheet.clone();
        check
            .cast::<IButtonBase>()?
            .Click(move |_, _| s.follow_inputs())?
            .forget();
    }
    for field in [&characters, &pages, &path] {
        let s = sheet.clone();
        field.TextChanged(move |_, _| s.follow_inputs())?.forget();
    }
    for (chooser, target) in [(&choose_pages, pages.clone()), (&choose_path, path.clone())] {
        chooser
            .cast::<IButtonBase>()?
            .Click(move |_, _| {
                if let Some(shell) = Shell::current() {
                    let target = target.clone();
                    shell.pick_folder(move |p| {
                        let _ = target.SetText(&p.display().to_string());
                    });
                }
            })?
            .forget();
    }
    let s = sheet.clone();
    run.cast::<IButtonBase>()?
        .Click(move |_, _| {
            if let Some(shell) = Shell::current() {
                start(&s, &shell);
            }
        })?
        .forget();
    // Cancel stops a running release; with none running it closes the sheet.
    let s = sheet.clone();
    cancel
        .cast::<IButtonBase>()?
        .Click(move |_, _| {
            let running = s.stop.borrow().clone();
            match running {
                Some(task) => {
                    task.cancel();
                    enable(&s.cancel, false);
                }
                None => {
                    let _ = s.dialog.Hide();
                }
            }
        })?
        .forget();
    // Closing the sheet while a release runs stops the release.
    let s = sheet.clone();
    dialog
        .Closed(move |_, _| {
            if let Some(task) = s.stop.borrow().as_ref() {
                task.cancel();
            }
        })?
        .forget();
    // The focus stays in the sheet when a closing menu takes it back.
    crate::form::focus_first(&dialog, &characters.cast::<UIElement>()?)?;
    dialog
        .cast::<IUIElement>()?
        .SetXamlRoot(&shell.xaml_root()?)?;
    let _shown = dialog.ShowAsync()?;
    Ok(())
}
