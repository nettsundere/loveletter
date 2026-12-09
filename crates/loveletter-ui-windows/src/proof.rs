//! The Proof sheet shows the latest proof that `loveletter font proof`
//! draws: every page of every style, and what moved since the previous
//! proof. Each changed item is a row that shows the item on its page.
//! While the sheet is up, the app proofs again after every change, whoever
//! made it; an open sheet is the request.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use loveletter_render::{ProofPage, ProofShown};
use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;
use windows_core::*;

use crate::bindings::*;
use crate::identify::{identify, identify_named};
use crate::shell::{Shell, plain_error};

/// Where a changed item shows: its page at the large size, and the top
/// left corner of its cell there.
type ItemCell = (String, (u32, u32));

/// The sheet's parts while it is up; the window fills them on every proof.
pub struct ProofView {
    status: TextBlock,
    against: TextBox,
    rows: StackPanel,
    list_value: Rc<RefCell<String>>,
    pages: ComboBox,
    image: Image,
    scroller: ScrollViewer,
    picture_value: Rc<RefCell<String>>,
    run: Button,
    /// What the sheet shows: the pages, the pictures of what moved, and
    /// for each row its page and the corner of its cell.
    shown_pages: RefCell<Vec<ProofPage>>,
    diffs: RefCell<Vec<String>>,
    cells: RefCell<Vec<Option<ItemCell>>>,
    filling: Cell<bool>,
    job: RefCell<loveletter_render::ProofJob>,
}

impl ProofView {
    fn say(&self, words: &str) {
        let _ = self.status.SetText(words);
    }

    /// The built font to proof against, when the field names one.
    fn against_path(&self) -> Option<PathBuf> {
        let text = self
            .against
            .Text()
            .map(|t| t.to_string())
            .unwrap_or_default();
        let text = text.trim();
        (!text.is_empty()).then(|| PathBuf::from(text))
    }

    /// Proof the family as it is now, off the main thread, as `font proof`
    /// does, or `font proof --against` while the field names a built font.
    pub fn request(&self, shell: &Shell) {
        let Some((store, font)) = shell.store_and_font() else {
            return;
        };
        let against = self
            .against_path()
            .map(|path| loveletter_render::AgainstRequest {
                style: loveletter_compile::built_style_name(&path).ok().flatten(),
                path,
                set: loveletter_compile::reference_setting,
            });
        match loveletter_format::proof_family(&store, &font, false) {
            Ok(family) => {
                self.job
                    .borrow_mut()
                    .request(loveletter_render::ProofRequest {
                        root: family.root,
                        styles: family.styles,
                        against,
                    });
                self.say(ids::proof_busy());
                let _ = self
                    .run
                    .cast::<IControl>()
                    .and_then(|c| c.SetIsEnabled(false));
            }
            Err(e) => self.say(&plain_error(tr!("Could not proof the font"), &e)),
        }
    }

    /// The tick: show the proof once it is ready.
    pub fn poll(&self) {
        let Some(shown) = self.job.borrow_mut().poll() else {
            return;
        };
        let _ = self
            .run
            .cast::<IControl>()
            .and_then(|c| c.SetIsEnabled(true));
        match shown {
            Ok(shown) => {
                let _ = self.show(&shown);
            }
            Err(e) => self.say(&plain_error(tr!("Could not proof the font"), &e)),
        }
    }

    /// Show a proof: the line, the changed items, the pages, and the first
    /// picture of what moved (else the first page).
    fn show(&self, shown: &ProofShown) -> Result<()> {
        let report = &shown.report;
        // Against a built font, how many items differ, ranked; otherwise
        // what moved since the last proof.
        let status = match &report.against {
            Some(against) => ids::proof_against_status_line(
                against.changed_count,
                against.items,
                against.missing.len(),
                &against.labels[1],
            ),
            None => ids::proof_status_line(
                report.first,
                report.changed.len(),
                report.pages.len(),
                shown.nothing_new,
            ),
        };
        self.say(&status);
        *self.shown_pages.borrow_mut() = report.pages.clone();
        *self.diffs.borrow_mut() = report.diffs.clone();
        *self.cells.borrow_mut() = report
            .changed
            .iter()
            .take(ids::PROOF_ROWS)
            .map(|c| {
                c.cells
                    .iter()
                    .max_by_key(|cell| cell.size)
                    .map(|cell| (cell.page.clone(), (cell.x, cell.y)))
            })
            .collect();
        let lines: Vec<String> = report
            .changed
            .iter()
            .take(ids::PROOF_ROWS)
            .map(|c| match (&report.against, c.share) {
                (Some(_), Some(share)) => ids::proof_against_row_line(&c.text, &c.section, share),
                _ => ids::proof_row_line(&c.text, &c.section, &c.style),
            })
            .collect();
        *self.list_value.borrow_mut() = lines.join("\n");
        let children = self.rows.cast::<IPanel>()?.Children()?;
        children.Clear()?;
        for (i, line) in lines.iter().enumerate() {
            let button: Button = crate::markup::load(&format!(
                r#"<Button {namespaces} HorizontalAlignment="Stretch" HorizontalContentAlignment="Left"/>"#,
                namespaces = crate::markup::NAMESPACES
            ))?;
            identify_named(&button, &ids::proof_row(i), line)?;
            button
                .cast::<IContentControl>()?
                .SetContent(&PropertyValue::CreateString(line)?)?;
            AutomationProperties::SetHelpText(&button, tr!("Show this item on its page"))?;
            button
                .cast::<IButtonBase>()?
                .Click(move |_, _| {
                    if let Some(shell) = Shell::current()
                        && let Some(view) = shell.proof_view()
                    {
                        view.open_row(i);
                    }
                })?
                .forget();
            children.Append(&button)?;
        }
        self.filling.set(true);
        let items = self.pages.cast::<IItemsControl>()?.Items()?;
        items.Clear()?;
        for p in &report.pages {
            items.Append(&PropertyValue::CreateString(&ids::proof_page_line(
                &p.style, &p.section, p.size,
            ))?)?;
        }
        self.filling.set(false);
        let first = report
            .diffs
            .first()
            .and_then(|d| {
                let name = Path::new(d).file_name()?;
                report
                    .pages
                    .iter()
                    .position(|p| Path::new(&p.path).file_name() == Some(name))
            })
            .unwrap_or(0);
        if !report.pages.is_empty() {
            self.show_page(first);
        }
        Ok(())
    }

    /// Show page `index`, or its picture of what moved when it has one.
    fn show_page(&self, index: usize) {
        let path = {
            let pages = self.shown_pages.borrow();
            let Some(page) = pages.get(index) else {
                return;
            };
            let name = Path::new(&page.path).file_name();
            self.diffs
                .borrow()
                .iter()
                .find(|d| Path::new(d).file_name() == name)
                .cloned()
                .unwrap_or_else(|| page.path.clone())
        };
        self.filling.set(true);
        let _ = self
            .pages
            .cast::<ISelector>()
            .and_then(|s| s.SetSelectedIndex(i32::try_from(index).unwrap_or(0)));
        self.filling.set(false);
        let _ = (|| -> Result<()> {
            let uri = Uri::CreateUri(&format!("file:///{}", path.replace('\\', "/")))?;
            let source = BitmapImage::CreateInstanceWithUriSource(&uri)?;
            self.image
                .cast::<IImage>()?
                .SetSource(&source.cast::<ImageSource>()?)
        })();
        *self.picture_value.borrow_mut() = path;
        let _ = self.scroller.ChangeView(Some(0.0), Some(0.0), None);
    }

    /// A pressed row: show its page at the large size, scrolled to its cell.
    fn open_row(&self, index: usize) {
        let row = self.cells.borrow().get(index).cloned().flatten();
        let Some((page, (x, y))) = row else {
            return;
        };
        // The cell names the picture that a person opens: the page, or
        // (against a built font) its picture of what differs, which has the
        // same file name.
        let name = Path::new(&page).file_name().map(ToOwned::to_owned);
        let at = self
            .shown_pages
            .borrow()
            .iter()
            .position(|p| Path::new(&p.path).file_name().map(ToOwned::to_owned) == name);
        if let Some(at) = at {
            self.show_page(at);
            let _ = self
                .scroller
                .ChangeView(Some(f64::from(x)), Some(f64::from(y)), None);
        }
    }
}

/// Font › Proof…
pub fn show() {
    let Some(shell) = Shell::current() else {
        return;
    };
    if !shell.has_font() {
        shell.set_status(tr!("Open or create a font to proof it."));
        return;
    }
    if shell.proof_view().is_some() {
        return;
    }
    if let Err(e) = build(&shell) {
        crate::log::line(&format!("the Proof sheet could not be shown: {e}"));
    }
}

fn build(shell: &Rc<Shell>) -> Result<()> {
    let panel: StackPanel = crate::markup::load(&format!(
        r#"<StackPanel {namespaces} Spacing="12" MaxWidth="860">
  <Grid ColumnSpacing="8">
    <Grid.ColumnDefinitions>
      <ColumnDefinition Width="*"/>
      <ColumnDefinition Width="Auto"/>
    </Grid.ColumnDefinitions>
    <TextBlock x:Name="Status" VerticalAlignment="Center" TextWrapping="Wrap"/>
    <ComboBox x:Name="Pages" Grid.Column="1" MinWidth="240"/>
  </Grid>
  <Grid ColumnSpacing="8">
    <Grid.ColumnDefinitions>
      <ColumnDefinition Width="Auto"/>
      <ColumnDefinition Width="*"/>
      <ColumnDefinition Width="Auto"/>
    </Grid.ColumnDefinitions>
    <TextBlock x:Name="AgainstCaption" VerticalAlignment="Center"/>
    <TextBox x:Name="Against" Grid.Column="1" PlaceholderText="release/Family-Regular.ttf"/>
    <Button x:Name="Choose" Grid.Column="2"/>
  </Grid>
  <StackPanel Orientation="Horizontal" Spacing="8" HorizontalAlignment="Right">
    <Button x:Name="Run"/>
    <Button x:Name="Close"/>
  </StackPanel>
  <Grid ColumnSpacing="12" Height="460">
    <Grid.ColumnDefinitions>
      <ColumnDefinition Width="280"/>
      <ColumnDefinition Width="*"/>
    </Grid.ColumnDefinitions>
    <ContentControl x:Name="ListHost" HorizontalContentAlignment="Stretch" VerticalContentAlignment="Stretch" IsTabStop="False"/>
    <ContentControl x:Name="PictureHost" Grid.Column="1" HorizontalContentAlignment="Stretch" VerticalContentAlignment="Stretch" IsTabStop="False"/>
  </Grid>
</StackPanel>"#,
        namespaces = crate::markup::NAMESPACES
    ))?;
    let list_scroller: UIElement = crate::markup::load(&format!(
        r#"<ScrollViewer {namespaces} VerticalScrollBarVisibility="Auto">
  <StackPanel x:Name="Rows" Spacing="2"/>
</ScrollViewer>"#,
        namespaces = crate::markup::NAMESPACES
    ))?;
    let rows: StackPanel = crate::markup::find(&list_scroller, "Rows")?;
    let (list, list_value) =
        crate::picture::list(ids::PROOF_LIST, tr!("Changed items"), &list_scroller)?;
    crate::markup::find::<_, ContentControl>(&panel, "ListHost")?
        .cast::<IContentControl>()?
        .SetContent(&list)?;
    let scroller: ScrollViewer = crate::markup::load(&format!(
        r#"<ScrollViewer {namespaces} HorizontalScrollBarVisibility="Auto" VerticalScrollBarVisibility="Auto" HorizontalScrollMode="Enabled">
  <Image x:Name="Page" Stretch="None" HorizontalAlignment="Left" VerticalAlignment="Top"/>
</ScrollViewer>"#,
        namespaces = crate::markup::NAMESPACES
    ))?;
    let image: Image = crate::markup::find(&scroller, "Page")?;
    let (picture, picture_value) = crate::picture::shown_file(
        ids::PROOF_PICTURE,
        tr!("Proof page"),
        &scroller.cast::<UIElement>()?,
    )?;
    crate::markup::find::<_, ContentControl>(&panel, "PictureHost")?
        .cast::<IContentControl>()?
        .SetContent(&picture)?;

    let title = tr!("Proof");
    let dialog = crate::markup::dialog()?;
    identify(&dialog, ids::PROOF_SHEET)?;
    AutomationProperties::SetName(&dialog, title)?;
    dialog.SetTitle(&PropertyValue::CreateString(title)?)?;
    dialog.cast::<IContentControl>()?.SetContent(&panel)?;

    let status: TextBlock = crate::markup::find(&panel, "Status")?;
    identify(&status, ids::PROOF_STATUS)?;
    status.SetText(ids::proof_busy())?;
    let pages: ComboBox = crate::markup::find(&panel, "Pages")?;
    identify_named(&pages, ids::PROOF_PAGE, tr!("Proof page"))?;
    crate::markup::find::<_, TextBlock>(&panel, "AgainstCaption")?.SetText(tr!("Built font:"))?;
    let against: TextBox = crate::markup::find(&panel, "Against")?;
    identify_named(&against, ids::PROOF_AGAINST_PATH, tr!("Built font:"))?;
    AutomationProperties::SetHelpText(
        &against,
        tr!("A built font (.ttf, .otf or .ttc) to proof against instead of the last proof"),
    )?;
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
    let choose = button(
        "Choose",
        ids::PROOF_AGAINST_CHOOSE,
        tr!("Choose\u{2026}"),
        tr!("Choose a built font (.ttf, .otf or .ttc) to proof against"),
    )?;
    let run = button(
        "Run",
        ids::PROOF_RUN,
        tr!("Proof Again"),
        tr!("Proof every pair, capital and punctuation mark again now"),
    )?;
    let close = button("Close", ids::PROOF_CLOSE, tr!("Close"), "")?;

    shell.set_proof_view(Some(Rc::new(ProofView {
        status,
        against: against.clone(),
        rows,
        list_value,
        pages: pages.clone(),
        image,
        scroller,
        picture_value,
        run: run.clone(),
        shown_pages: RefCell::new(Vec::new()),
        diffs: RefCell::new(Vec::new()),
        cells: RefCell::new(Vec::new()),
        filling: Cell::new(false),
        job: RefCell::new(loveletter_render::ProofJob::default()),
    })));
    if let Some(view) = shell.proof_view() {
        view.request(shell);
    }

    pages
        .cast::<ISelector>()?
        .SelectionChanged(|_, _| {
            if let Some(shell) = Shell::current()
                && let Some(view) = shell.proof_view()
                && !view.filling.get()
            {
                let index = view
                    .pages
                    .cast::<ISelector>()
                    .and_then(|s| s.SelectedIndex())
                    .ok()
                    .and_then(|i| usize::try_from(i).ok());
                if let Some(index) = index {
                    view.show_page(index);
                }
            }
        })?
        .forget();
    run.cast::<IButtonBase>()?
        .Click(|_, _| {
            if let Some(shell) = Shell::current()
                && let Some(view) = shell.proof_view()
            {
                view.request(&shell);
            }
        })?
        .forget();
    // Choose…: the file picker fills the field, and the app proofs
    // against that font at once.
    choose
        .cast::<IButtonBase>()?
        .Click(move |_, _| {
            if let Some(shell) = Shell::current() {
                let target = against.clone();
                shell.pick_file(move |path| {
                    let _ = target.SetText(&path.display().to_string());
                    if let Some(shell) = Shell::current()
                        && let Some(view) = shell.proof_view()
                    {
                        view.request(&shell);
                    }
                });
            }
        })?
        .forget();
    let closing = dialog.clone();
    close
        .cast::<IButtonBase>()?
        .Click(move |_, _| {
            let _ = closing.Hide();
        })?
        .forget();
    dialog
        .Closed(|_, _| {
            if let Some(shell) = Shell::current() {
                shell.set_proof_view(None);
            }
        })?
        .forget();
    dialog
        .cast::<IUIElement>()?
        .SetXamlRoot(&shell.xaml_root()?)?;
    let _shown = dialog.ShowAsync()?;
    Ok(())
}

impl std::fmt::Debug for ProofView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProofView").finish_non_exhaustive()
    }
}
