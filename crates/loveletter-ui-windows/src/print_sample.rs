//! Print Sample Page… (Ctrl+P) hands the pages that `print sample` sets to
//! Windows' print dialog, so the person prints on any printer that Windows
//! knows. The pages of both settings (lines and columns) are drawn off the
//! main thread for every style of the family, on the paper that Windows'
//! region names. A sheet then chooses the paper, the setting and the
//! styles, and says how many pages the choice prints, as the Sample Page
//! part of the other apps' print dialogs does. Windows' own dialog runs
//! outside the app and takes no part of the app's, so the choice comes
//! first, and Print… opens that dialog with the pages chosen.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

use loveletter_font::{Font, Result as FontResult};
use loveletter_format::UfoStore;
use loveletter_render::{Paper, SampleRequest, SampleStyle, sample_pages};
use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;
use windows_core::*;

use crate::bindings::*;
use crate::identify::{identify, identify_named};
use crate::shell::{Shell, plain_error};

/// The pages of one setting, as PNG files, each with its style, and what
/// `print sample` notes about them.
#[derive(Clone)]
struct Pages {
    pngs: Vec<(String, Vec<u8>)>,
    note: Option<String>,
}

/// The font that the pages show, kept so that the pages can be set again
/// for another paper.
struct Source {
    store: UfoStore,
    font: Font,
}

/// Both settings' pages for one paper.
struct Prepared {
    paper: Paper,
    title: String,
    styles: Vec<String>,
    lines: Pages,
    columns: Pages,
}

impl Prepared {
    fn setting(&self, vertical: bool) -> &Pages {
        if vertical { &self.columns } else { &self.lines }
    }

    /// The pages of a choice, as `print sample --styles` sets them.
    fn pages(&self, vertical: bool, style: Option<usize>) -> Vec<&[u8]> {
        let style = style.and_then(|i| self.styles.get(i));
        self.setting(vertical)
            .pngs
            .iter()
            .filter(|(of, _)| style.is_none_or(|s| s == of))
            .map(|(_, png)| png.as_slice())
            .collect()
    }
}

/// Set every style of the family on `paper`, in lines and in columns, as
/// `print sample` does. Runs off the main thread.
fn prepare(source: &Source, paper: Paper) -> FontResult<Prepared> {
    let family = loveletter_format::proof_family(&source.store, &source.font, false)?;
    let styles: Vec<SampleStyle<'_>> = family
        .styles
        .iter()
        .map(|(name, font)| SampleStyle { name, font })
        .collect();
    let sizes = loveletter_font::sample_page::DEFAULT_SIZES;
    let make = |vertical: bool| -> FontResult<Pages> {
        let set = sample_pages(&SampleRequest {
            family: &source.font.info.family,
            styles: &styles,
            sizes: &sizes,
            paper: &paper,
            vertical,
        })?;
        let pngs = set.pngs()?;
        Ok(Pages {
            pngs: set
                .pages
                .iter()
                .map(|p| p.style.clone())
                .zip(pngs)
                .collect(),
            note: set.styles.iter().find_map(|s| s.phrases.note.clone()),
        })
    };
    Ok(Prepared {
        title: format!("{} sample page", source.font.info.family),
        styles: family.styles.iter().map(|(name, _)| name.clone()).collect(),
        lines: make(false)?,
        columns: make(true)?,
        paper,
    })
}

/// The paper as the sheet names it.
fn paper_name(paper: &Paper) -> String {
    match paper.name.as_str() {
        "a4" => "A4".to_owned(),
        "letter" => "US Letter".to_owned(),
        _ => format!("{:.0} × {:.0} mm", paper.width_mm, paper.height_mm),
    }
}

/// The paper of the person's region, as Windows names it: US Letter in the
/// Americas that use it, A4 elsewhere.
fn region_paper() -> Paper {
    let region = factory::<GeographicRegion, imp::IGenericFactory>()
        .and_then(|f| f.ActivateInstance::<GeographicRegion>())
        .and_then(|r| r.CodeTwoLetter())
        .unwrap_or_default();
    match region.as_str() {
        "US" | "CA" | "MX" | "PH" | "CL" | "CO" | "VE" | "PR" | "CR" | "GT" | "PA" | "SV"
        | "DO" | "NI" | "HN" => Paper::letter(),
        _ => Paper::a4(),
    }
}

thread_local! {
    /// The sheet while it is up, or the pages on their way to it.
    static BUSY: Cell<bool> = const { Cell::new(false) };
    /// What Print… chose: the pages go to Windows' dialog once the sheet
    /// has closed, since Windows shows one dialog at a time.
    static TO_PRINT: RefCell<Option<(String, Vec<Vec<u8>>)>> = const { RefCell::new(None) };
    /// The print that is under way: the document, its pages and the
    /// handler that hands them to Windows, kept until the print ends.
    static PRINTING: RefCell<Option<Printing>> = const { RefCell::new(None) };
}

/// File › Print Sample Page…: draw the pages off the main thread, then
/// show the sheet with them.
pub fn show() {
    let Some(shell) = Shell::current() else {
        return;
    };
    if BUSY.with(Cell::get) {
        return;
    }
    // Never print a font that is older than the one on disk.
    shell.reload_now();
    let Some((store, font)) = shell.store_and_font() else {
        return shell.set_status(tr!("Open or create a font to print its sample page."));
    };
    BUSY.with(|b| b.set(true));
    shell.set_status(tr!("Preparing the sample page\u{2026}"));
    let source = std::sync::Arc::new(Source { store, font });
    let paper = region_paper();
    let kept = source.clone();
    crate::long_work::off_main(
        &shell,
        move || prepare(&kept, paper),
        move |shell, prepared| match prepared {
            Ok(prepared) => {
                shell.set_status("");
                if let Err(e) = sheet(shell, source, prepared) {
                    BUSY.with(|b| b.set(false));
                    crate::log::line(&format!("the Print Sample sheet could not be shown: {e}"));
                }
            }
            Err(e) => {
                BUSY.with(|b| b.set(false));
                shell.set_status(&plain_error(tr!("Could not prepare the sample page"), &e));
            }
        },
    );
}

/// The sheet's controls and the pages that it shows.
struct Sheet {
    source: std::sync::Arc<Source>,
    prepared: RefCell<Rc<Prepared>>,
    /// The paper whose pages are being set, while they are.
    pending: RefCell<Option<Paper>>,
    papers: Vec<Paper>,
    paper: ComboBox,
    setting: ComboBox,
    style: ComboBox,
    summary: TextBlock,
    note: TextBlock,
    print: Button,
    dialog: ContentDialog,
}

fn chosen(menu: &ComboBox) -> usize {
    menu.cast::<ISelector>()
        .and_then(|s| s.SelectedIndex())
        .ok()
        .and_then(|i| usize::try_from(i).ok())
        .unwrap_or(0)
}

impl Sheet {
    fn vertical(&self) -> bool {
        chosen(&self.setting) == 1
    }

    /// The style chosen, by its place among the family's styles, or every
    /// style.
    fn style(&self) -> Option<usize> {
        chosen(&self.style).checked_sub(1)
    }

    /// Say what the choice prints, or that the pages are being set for
    /// another paper.
    fn show_summary(&self) {
        let prepared = self.prepared.borrow().clone();
        let text = match self.pending.borrow().as_ref() {
            Some(paper) => ids::print_sample_preparing(&paper_name(paper)),
            None => ids::print_sample_summary(
                prepared.pages(self.vertical(), self.style()).len(),
                &paper_name(&prepared.paper),
            ),
        };
        let _ = self.summary.SetText(&text);
        let note = prepared
            .setting(self.vertical())
            .note
            .as_deref()
            .map(loveletter_ui_text::message)
            .unwrap_or_default();
        let _ = self.note.SetText(&note);
        let _ = self
            .print
            .cast::<IControl>()
            .and_then(|c| c.SetIsEnabled(self.pending.borrow().is_none()));
    }

    /// Another paper: set the pages for it off the main thread.
    fn follow_paper(self: &Rc<Self>, shell: &Shell) {
        let Some(paper) = self.papers.get(chosen(&self.paper)).cloned() else {
            return;
        };
        if self.prepared.borrow().paper == paper || self.pending.borrow().as_ref() == Some(&paper) {
            return;
        }
        *self.pending.borrow_mut() = Some(paper.clone());
        self.show_summary();
        let source = self.source.clone();
        let sheet = Rc::downgrade(self);
        crate::long_work::off_main(
            shell,
            move || prepare(&source, paper),
            move |_, prepared| {
                let Some(sheet) = sheet.upgrade() else {
                    return;
                };
                // Pages for a paper that the person already left are not
                // wanted.
                let wanted = sheet.papers.get(chosen(&sheet.paper)).cloned();
                match prepared {
                    Ok(prepared) if Some(&prepared.paper) == wanted.as_ref() => {
                        *sheet.prepared.borrow_mut() = Rc::new(prepared);
                        sheet.pending.borrow_mut().take();
                    }
                    Ok(_) => {}
                    Err(e) => {
                        sheet.pending.borrow_mut().take();
                        sheet.show_summary();
                        let _ = sheet
                            .note
                            .SetText(&plain_error(tr!("Could not prepare the sample page"), &e));
                        return;
                    }
                }
                sheet.show_summary();
                if sheet.pending.borrow().is_some() {
                    // The person chose yet another paper meanwhile.
                    if let Some(shell) = Shell::current() {
                        sheet.pending.borrow_mut().take();
                        sheet.follow_paper(&shell);
                    }
                }
            },
        );
    }
}

fn sheet(shell: &Shell, source: std::sync::Arc<Source>, prepared: Prepared) -> Result<()> {
    let panel: StackPanel = crate::markup::load(&format!(
        r#"<StackPanel {namespaces} Spacing="8" MinWidth="400">
  <TextBlock x:Name="PaperCaption"/>
  <ComboBox x:Name="Paper" HorizontalAlignment="Stretch"/>
  <TextBlock x:Name="SettingCaption"/>
  <ComboBox x:Name="Setting" HorizontalAlignment="Stretch"/>
  <TextBlock x:Name="StyleCaption"/>
  <ComboBox x:Name="Style" HorizontalAlignment="Stretch"/>
  <TextBlock x:Name="Summary" Margin="0,8,0,0" Style="{{ThemeResource BodyStrongTextBlockStyle}}"/>
  <TextBlock x:Name="Note" TextWrapping="Wrap" Opacity="0.7"/>
  <StackPanel Orientation="Horizontal" Spacing="8" HorizontalAlignment="Right" Margin="0,8,0,0">
    <Button x:Name="Print" Style="{{ThemeResource AccentButtonStyle}}"/>
    <Button x:Name="Cancel"/>
  </StackPanel>
</StackPanel>"#,
        namespaces = crate::markup::NAMESPACES
    ))?;
    let title = tr!("Sample Page");
    let dialog = crate::markup::dialog()?;
    AutomationProperties::SetName(&dialog, title)?;
    dialog.SetTitle(&PropertyValue::CreateString(title)?)?;
    dialog.cast::<IContentControl>()?.SetContent(&panel)?;
    for (name, words) in [
        ("PaperCaption", tr!("Paper:")),
        ("SettingCaption", tr!("Set phrases in:")),
        ("StyleCaption", tr!("Style:")),
    ] {
        crate::markup::find::<_, TextBlock>(&panel, name)?.SetText(words)?;
    }
    let menu =
        |name: &str, id: &str, words: &str, items: &[String], at: usize| -> Result<ComboBox> {
            let menu: ComboBox = crate::markup::find(&panel, name)?;
            if id.is_empty() {
                AutomationProperties::SetName(&menu, words)?;
            } else {
                identify_named(&menu, id, words)?;
            }
            let entries = menu.cast::<IItemsControl>()?.Items()?;
            for item in items {
                entries.Append(&PropertyValue::CreateString(item)?)?;
            }
            menu.cast::<ISelector>()?
                .SetSelectedIndex(i32::try_from(at).unwrap_or(0))?;
            Ok(menu)
        };
    let papers = vec![Paper::a4(), Paper::letter()];
    let paper_at = papers
        .iter()
        .position(|p| *p == prepared.paper)
        .unwrap_or(0);
    let paper = menu(
        "Paper",
        "",
        tr!("Paper:"),
        &papers.iter().map(paper_name).collect::<Vec<_>>(),
        paper_at,
    )?;
    let setting = menu(
        "Setting",
        ids::PRINT_SAMPLE_SETTING,
        tr!("Set phrases in:"),
        &[
            ids::print_sample_setting(false),
            ids::print_sample_setting(true),
        ],
        0,
    )?;
    let mut style_items = vec![ids::print_sample_every_style(prepared.styles.len())];
    style_items.extend(prepared.styles.iter().cloned());
    let style = menu(
        "Style",
        ids::PRINT_SAMPLE_STYLE,
        tr!("Style:"),
        &style_items,
        0,
    )?;
    // A lone style is shown, not offered.
    style
        .cast::<IControl>()?
        .SetIsEnabled(prepared.styles.len() > 1)?;
    let summary: TextBlock = crate::markup::find(&panel, "Summary")?;
    identify(&summary, ids::PRINT_SAMPLE_SUMMARY)?;
    let note: TextBlock = crate::markup::find(&panel, "Note")?;
    identify(&note, ids::PRINT_SAMPLE_NOTE)?;
    let print: Button = crate::markup::find(&panel, "Print")?;
    AutomationProperties::SetName(&print, tr!("Print\u{2026}"))?;
    print
        .cast::<IContentControl>()?
        .SetContent(&PropertyValue::CreateString(tr!("Print\u{2026}"))?)?;
    let cancel: Button = crate::markup::find(&panel, "Cancel")?;
    AutomationProperties::SetName(&cancel, tr!("Cancel"))?;
    cancel
        .cast::<IContentControl>()?
        .SetContent(&PropertyValue::CreateString(tr!("Cancel"))?)?;

    let sheet = Rc::new(Sheet {
        source,
        prepared: RefCell::new(Rc::new(prepared)),
        pending: RefCell::new(None),
        papers,
        paper: paper.clone(),
        setting: setting.clone(),
        style: style.clone(),
        summary,
        note,
        print: print.clone(),
        dialog: dialog.clone(),
    });
    sheet.show_summary();
    for menu in [&setting, &style] {
        let s = sheet.clone();
        menu.cast::<ISelector>()?
            .SelectionChanged(move |_, _| s.show_summary())?
            .forget();
    }
    let s = sheet.clone();
    paper
        .cast::<ISelector>()?
        .SelectionChanged(move |_, _| {
            if let Some(shell) = Shell::current() {
                s.follow_paper(&shell);
            }
        })?
        .forget();
    let s = sheet.clone();
    print
        .cast::<IButtonBase>()?
        .Click(move |_, _| {
            let prepared = s.prepared.borrow().clone();
            let pages: Vec<Vec<u8>> = prepared
                .pages(s.vertical(), s.style())
                .into_iter()
                .map(<[u8]>::to_vec)
                .collect();
            TO_PRINT.with(|t| *t.borrow_mut() = Some((prepared.title.clone(), pages)));
            let _ = s.dialog.Hide();
        })?
        .forget();
    let closing = dialog.clone();
    cancel
        .cast::<IButtonBase>()?
        .Click(move |_, _| {
            let _ = closing.Hide();
        })?
        .forget();
    // Escape and Cancel close the sheet, and nothing is printed; Print…
    // opens Windows' dialog once the sheet has gone.
    dialog
        .Closed(|_, _| {
            BUSY.with(|b| b.set(false));
            let Some(shell) = Shell::current() else {
                return;
            };
            match TO_PRINT.with(|t| t.borrow_mut().take()) {
                Some((title, pages)) => {
                    if let Err(e) = print_pages(&shell, &title, pages) {
                        shell.set_status(&plain_error(
                            tr!("Could not print the sample page"),
                            &loveletter_font::Error::new(
                                loveletter_font::ErrorCode::Internal,
                                e.message(),
                            ),
                        ));
                    }
                }
                None => shell.set_status(tr!("Printing was cancelled.")),
            }
        })?
        .forget();
    let first = setting.clone();
    // The focus stays in the sheet when a closing menu takes it back.
    crate::form::focus_first(&dialog, &first.cast::<UIElement>()?)?;
    dialog
        .cast::<IUIElement>()?
        .SetXamlRoot(&shell.xaml_root()?)?;
    let _shown = dialog.ShowAsync()?;
    Ok(())
}

/// A print under way: what Windows' dialog asks for while it is up.
struct Printing {
    _document: PrintDocument,
    _requested: EventRevoker,
    /// The pages' pictures, as files, deleted when the print ends.
    files: Vec<PathBuf>,
}

impl Drop for Printing {
    fn drop(&mut self) {
        for file in &self.files {
            let _ = std::fs::remove_file(file);
        }
    }
}

/// Hand `pages` to Windows' print dialog: a print document whose pages are
/// the pictures, each fitted to the paper that the dialog chooses.
fn print_pages(shell: &Shell, title: &str, pages: Vec<Vec<u8>>) -> Result<()> {
    PRINTING.with(|p| p.borrow_mut().take());
    let window = shell
        .window_handle()
        .ok_or_else(|| Error::new(HRESULT(-1), "the window has no handle"))?;
    // The pictures load while the dialog opens, so that the preview and
    // the printer get them drawn.
    let mut files = Vec::new();
    let mut images = Vec::new();
    for (i, png) in pages.iter().enumerate() {
        let file = std::env::temp_dir().join(format!(
            "loveletter-sample-{}-{}.png",
            std::process::id(),
            i + 1
        ));
        std::fs::write(&file, png).map_err(|e| Error::new(HRESULT(-1), e.to_string()))?;
        let image: Image = crate::markup::load(&format!(
            r#"<Image {namespaces} Stretch="Uniform"/>"#,
            namespaces = crate::markup::NAMESPACES
        ))?;
        let uri = Uri::CreateUri(&format!(
            "file:///{}",
            file.display().to_string().replace('\\', "/")
        ))?;
        image
            .cast::<IImage>()?
            .SetSource(&BitmapImage::CreateInstanceWithUriSource(&uri)?.cast::<ImageSource>()?)?;
        files.push(file);
        images.push(image);
    }
    let images = Rc::new(images);
    let document = PrintDocument::new()?;
    let source = document.DocumentSource()?;
    let count = i32::try_from(images.len()).unwrap_or(i32::MAX);
    // Each page is a picture at the paper's size, its margins the page's
    // own.
    let size_all = {
        let images = images.clone();
        move |options: &PrintTaskOptions| {
            if let Ok(page) = options.GetPageDescription(1) {
                for image in images.iter() {
                    if let Ok(frame) = image.cast::<IFrameworkElement>() {
                        let _ = frame.SetWidth(f64::from(page.page_size.width));
                        let _ = frame.SetHeight(f64::from(page.page_size.height));
                    }
                }
            }
        }
    };
    let paginated = document.clone();
    document
        .Paginate(move |_, args| {
            if let Some(args) = args.as_ref()
                && let Ok(options) = args.PrintTaskOptions()
            {
                size_all(&options);
            }
            let _ = paginated.SetPreviewPageCount(count, PreviewPageCountType::Final);
        })?
        .forget();
    let previewed = document.clone();
    let shown = images.clone();
    document
        .GetPreviewPage(move |_, args| {
            if let Some(args) = args.as_ref()
                && let Ok(number) = args.PageNumber()
                && let Some(image) = usize::try_from(number - 1).ok().and_then(|i| shown.get(i))
            {
                let _ = previewed.SetPreviewPage(number, image);
            }
        })?
        .forget();
    let adding = document.clone();
    let added = images.clone();
    document
        .AddPages(move |_, _| {
            for image in added.iter() {
                let _ = adding.AddPage(image);
            }
            let _ = adding.AddPagesComplete();
        })?
        .forget();
    let manager = crate::print_interop::manager_for(window)?;
    // The window's own thread, where the print's answer is taken in.
    let queue = DispatcherQueue::GetForCurrentThread()?;
    let title = title.to_owned();
    let printed = images.len();
    let requested = manager.PrintTaskRequested(move |_, args| {
        let Some(args) = args.as_ref() else {
            return;
        };
        let source = source.clone();
        let queue = queue.clone();
        let task = args.Request().and_then(|request| {
            request.CreatePrintTask(
                &title,
                &PrintTaskSourceRequestedHandler::new(move |args| {
                    if let Some(args) = args.as_ref() {
                        let _ = args.SetSource(&source);
                    }
                }),
            )
        });
        if let Ok(task) = task {
            // The dialog's answer comes on another thread; the window
            // takes it on its own.
            let _ = task.Completed(move |_, args| {
                let completion = args
                    .as_ref()
                    .and_then(|a| a.Completion().ok())
                    .unwrap_or(PrintTaskCompletion::Failed);
                let _ = queue.TryEnqueue(&DispatcherQueueHandler::new(move || {
                    PRINTING.with(|p| p.borrow_mut().take());
                    let Some(shell) = Shell::current() else {
                        return;
                    };
                    match completion {
                        PrintTaskCompletion::Submitted => {
                            shell.set_last_change(&ids::print_sample_line(printed))
                        }
                        PrintTaskCompletion::Canceled => {
                            shell.set_status(tr!("Printing was cancelled."))
                        }
                        _ => shell.set_status(tr!("Could not print the sample page")),
                    }
                }));
            });
        }
    })?;
    PRINTING.with(|p| {
        *p.borrow_mut() = Some(Printing {
            _document: document,
            _requested: requested,
            files,
        })
    });
    crate::print_interop::show_dialog(window)
}
