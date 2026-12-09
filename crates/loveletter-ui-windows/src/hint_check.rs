//! The Hinting Check sheet. A background task builds the font and hints it
//! from its skeleton, as `loveletter font hint check` does. While it runs,
//! the line above the list says how far it got. Then the sheet lists one
//! row per glyph, the glyphs that could not be hinted first, each with a
//! coloured mark beside its line, which also says the state in words.
//! Pressing a row shows that glyph's pixels at 11, 12, 13 and 16 px,
//! unhinted above and hinted below, and puts it in the field at the top of
//! the window. Closing the sheet calls the check off. The list builds only
//! the rows in view (`row_list`): a font's hundreds of glyphs cost a
//! screenful of rows, in the window and in the accessibility tree.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use loveletter_compile::hinting::{GlyphHintState, GlyphHinting, HintCheck};
use loveletter_font::{BackgroundTask, Polled};
use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;
use windows_core::*;

use crate::bindings::*;
use crate::identify::{identify, identify_named};
use crate::row_list::RowList;
use crate::shell::{Shell, plain_error};

type Run = BackgroundTask<loveletter_font::Result<Option<HintCheck>>>;

/// One row as the sheet shows it.
fn line(row: &GlyphHinting) -> String {
    let zones = row.zones.len();
    let stems = row.stems.len();
    let zones_hinted = row.zones.iter().filter(|z| z.hinted).count();
    let stems_hinted = row.stems.iter().filter(|s| s.hinted).count();
    match row.state {
        GlyphHintState::Unhinted => ids::hint_check_unhinted_line(&row.glyph, row.note.as_deref()),
        GlyphHintState::Partly => {
            ids::hint_check_partly_line(&row.glyph, zones_hinted, zones, stems_hinted, stems)
        }
        GlyphHintState::Hinted => ids::hint_check_hinted_line(&row.glyph, zones, stems),
        GlyphHintState::Parts => ids::hint_check_parts_line(&row.glyph),
        GlyphHintState::Empty => ids::hint_check_empty_line(&row.glyph),
    }
}

/// The layout of one row: four marks, of which the row shows one, and the
/// line that shows the glyph. The list item is the row's stop of Tab, and
/// Enter on it shows the glyph as the line does, so the line is no stop.
const ROW: &str = r#"<Grid ColumnSpacing="6">
  <Grid.ColumnDefinitions>
    <ColumnDefinition Width="Auto"/>
    <ColumnDefinition Width="*"/>
  </Grid.ColumnDefinitions>
  <FontIcon Glyph="&#xF136;" FontSize="10" VerticalAlignment="Center" Foreground="{ThemeResource SystemFillColorCriticalBrush}"/>
  <FontIcon Glyph="&#xF136;" FontSize="10" VerticalAlignment="Center" Foreground="{ThemeResource SystemFillColorCautionBrush}" Visibility="Collapsed"/>
  <FontIcon Glyph="&#xF136;" FontSize="10" VerticalAlignment="Center" Foreground="{ThemeResource SystemFillColorSuccessBrush}" Visibility="Collapsed"/>
  <FontIcon Glyph="&#xF136;" FontSize="10" VerticalAlignment="Center" Foreground="{ThemeResource TextFillColorTertiaryBrush}" Visibility="Collapsed"/>
  <Button Grid.Column="1" HorizontalAlignment="Stretch" HorizontalContentAlignment="Left" IsTabStop="False"/>
</Grid>"#;

/// Where the line stands among the children of a row's grid, after the
/// four marks.
const LINE: u32 = 4;

/// Which of the four marks a row shows: red, orange, green or grey.
fn mark_of(state: GlyphHintState) -> u32 {
    match state {
        GlyphHintState::Unhinted => 0,
        GlyphHintState::Partly => 1,
        GlyphHintState::Hinted => 2,
        GlyphHintState::Parts | GlyphHintState::Empty => 3,
    }
}

/// What one row shows: its line, its mark and its glyph.
#[derive(Debug, Clone)]
struct Row {
    line: String,
    mark: u32,
    glyph: String,
}

/// The sheet while it is up.
struct Sheet {
    rows: Rc<RowList>,
    shown: RefCell<Vec<Row>>,
    value: Rc<RefCell<String>>,
    summary: TextBlock,
    preview: Image,
    caption: TextBlock,
    done: RefCell<Option<HintCheck>>,
    closed: std::cell::Cell<bool>,
}

impl Sheet {
    fn set_rows(self: &Rc<Self>, check: &HintCheck) -> Result<()> {
        let rows = check.report.for_review();
        let count = |state: GlyphHintState| rows.iter().filter(|r| r.state == state).count();
        let drawn = rows
            .iter()
            .filter(|r| r.state != GlyphHintState::Empty && r.state != GlyphHintState::Parts)
            .count();
        self.summary.SetText(&ids::hint_check_summary(
            check.report.glyphs_hinted,
            drawn,
            count(GlyphHintState::Unhinted),
            count(GlyphHintState::Partly),
        ))?;
        let shown: Vec<Row> = rows
            .iter()
            .map(|r| Row {
                line: line(r),
                mark: mark_of(r.state),
                glyph: r.glyph.clone(),
            })
            .collect();
        *self.value.borrow_mut() = shown
            .iter()
            .map(|r| r.line.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        let count = shown.len();
        *self.shown.borrow_mut() = shown;
        let began = std::time::Instant::now();
        self.rows.show(count)?;
        crate::log::line(&format!(
            "Hinting Check: {count} rows listed in {:.3} s",
            began.elapsed().as_secs_f64()
        ));
        Ok(())
    }

    /// Fill the row at `place`. A row that the list takes for the first
    /// time gets its handler; one that it takes again keeps it.
    fn fill(self: &Rc<Self>, place: usize, item: &SelectorItem, grid: &Grid) -> Result<()> {
        let Some(row) = self.shown.borrow().get(place).cloned() else {
            return Ok(());
        };
        let children = grid.cast::<IPanel>()?.Children()?;
        for k in 0..LINE {
            children.GetAt(k)?.SetVisibility(if k == row.mark {
                Visibility::Visible
            } else {
                Visibility::Collapsed
            })?;
        }
        // Narrator reads the list item, with its place in the list.
        crate::identify::name(item, &row.line)?;
        AutomationProperties::SetHelpText(
            item,
            tr!("Show the glyph's pixels and open it in the editor"),
        )?;
        let button: Button = children.GetAt(LINE)?.cast()?;
        let frame = button.cast::<IFrameworkElement>()?;
        if frame.Tag().is_err() {
            let sheet = Rc::downgrade(self);
            button
                .cast::<IButtonBase>()?
                .Click(move |sender, _| {
                    let place = sender
                        .as_ref()
                        .and_then(|s| s.cast::<IFrameworkElement>().ok())
                        .and_then(|s| s.Tag().ok())
                        .and_then(|t| t.cast::<IPropertyValue>().ok())
                        .and_then(|t| t.GetInt32().ok())
                        .and_then(|p| usize::try_from(p).ok());
                    if let (Some(sheet), Some(place)) = (sheet.upgrade(), place) {
                        sheet.open(place);
                    }
                })?
                .forget();
            AutomationProperties::SetHelpText(
                &button,
                tr!("Show the glyph's pixels and open it in the editor"),
            )?;
        }
        frame.SetTag(&PropertyValue::CreateInt32(
            i32::try_from(place).unwrap_or(i32::MAX),
        )?)?;
        identify_named(&button, &ids::hint_check_row(place), &row.line)?;
        button
            .cast::<IContentControl>()?
            .SetContent(&PropertyValue::CreateString(&row.line)?)
    }

    /// The row at `place`, opened by its line, by Enter or by a click.
    fn open(&self, place: usize) {
        let glyph = self.shown.borrow().get(place).map(|r| r.glyph.clone());
        if let Some(glyph) = glyph {
            self.select(&glyph);
        }
    }

    /// Show `glyph`'s pixels, and put it in the field.
    fn select(&self, glyph: &str) {
        let png = self
            .done
            .borrow()
            .as_ref()
            .and_then(|c| loveletter_compile::hinting::preview_png(&c.ttf, glyph).ok());
        if let Some(png) = png {
            // A new file for each glyph: a picture read from the same path
            // twice may show the first.
            let path = std::env::temp_dir().join(format!(
                "loveletter-hinting-{}-{}.png",
                std::process::id(),
                glyph
            ));
            if std::fs::write(&path, png).is_ok() {
                let _ = (|| -> Result<()> {
                    let uri = Uri::CreateUri(&format!(
                        "file:///{}",
                        path.display().to_string().replace('\\', "/")
                    ))?;
                    let source = BitmapImage::CreateInstanceWithUriSource(&uri)?;
                    self.preview
                        .cast::<IImage>()?
                        .SetSource(&source.cast::<ImageSource>()?)
                })();
            }
        }
        let caption = ids::hint_check_preview_caption(Some(glyph));
        let _ = self.caption.SetText(&caption);
        let _ = AutomationProperties::SetHelpText(&self.preview, &caption);
        if let Some(shell) = Shell::current() {
            shell.name_in_field(glyph);
            crate::editor::open(&shell, glyph);
        }
    }
}

/// The check, followed by the window's tick.
struct Check {
    task: Run,
    progress: Arc<(AtomicUsize, AtomicUsize)>,
    sheet: Rc<Sheet>,
}

impl crate::long_work::Job for Check {
    fn poll(&mut self, _shell: &Shell) -> bool {
        if self.sheet.closed.get() {
            self.task.cancel();
            return true;
        }
        let result = match self.task.poll() {
            Polled::Running => {
                let total = self.progress.1.load(Ordering::Relaxed);
                let text = if total == 0 {
                    ids::hint_check_building()
                } else {
                    ids::hint_check_progress(self.progress.0.load(Ordering::Relaxed), total)
                };
                let _ = self.sheet.summary.SetText(&text);
                return false;
            }
            Polled::Done(result) => result,
            Polled::Stopped => Ok(None),
        };
        match result {
            Ok(Some(check)) => {
                let _ = self.sheet.set_rows(&check);
                *self.sheet.done.borrow_mut() = Some(check);
            }
            Ok(None) => {}
            Err(e) => {
                let _ = self
                    .sheet
                    .summary
                    .SetText(&plain_error(tr!("Could not check the hinting"), &e));
            }
        }
        true
    }

    fn cancel(&mut self, _shell: &Shell) -> bool {
        self.task.cancel();
        true
    }

    fn sheet(&self) -> &'static str {
        ""
    }
}

/// Font › Hinting Check…
pub fn show() {
    let Some(shell) = Shell::current() else {
        return;
    };
    let Some((font, _, source)) = shell.build_source() else {
        shell.set_status(tr!("Open or create a font to check its hinting."));
        return;
    };
    if let Err(e) = build(&shell, font, source) {
        crate::log::line(&format!("the Hinting Check sheet could not be shown: {e}"));
    }
}

fn build(shell: &Rc<Shell>, font: loveletter_font::Font, source: std::path::PathBuf) -> Result<()> {
    // The summary, Close and the picture stand above the list, which can be
    // long; a Windows dialog is too narrow to hold the picture beside it.
    let panel: StackPanel = crate::markup::load(&format!(
        r#"<StackPanel {namespaces} Spacing="12" MinWidth="480">
  <Grid ColumnSpacing="8">
    <Grid.ColumnDefinitions>
      <ColumnDefinition Width="*"/>
      <ColumnDefinition Width="Auto"/>
    </Grid.ColumnDefinitions>
    <TextBlock x:Name="Summary" VerticalAlignment="Center" TextWrapping="Wrap"/>
    <Button x:Name="Close" Grid.Column="1"/>
  </Grid>
  <Image x:Name="Preview" Height="160" Stretch="Uniform"/>
  <TextBlock x:Name="Caption" TextWrapping="Wrap"/>
  <ContentControl x:Name="TableHost" HorizontalContentAlignment="Stretch" IsTabStop="False"/>
</StackPanel>"#,
        namespaces = crate::markup::NAMESPACES
    ))?;
    // The list asks the sheet for its rows, and the sheet is made after
    // the list: the list finds it through this cell.
    let sheet_of_rows: Rc<RefCell<std::rc::Weak<Sheet>>> = Rc::default();
    let (filling, opening) = (sheet_of_rows.clone(), sheet_of_rows.clone());
    let rows = RowList::new(
        tr!("Glyphs and their hinting"),
        280.0,
        ROW,
        move |place, item, grid| match filling.borrow().upgrade() {
            Some(sheet) => sheet.fill(place, item, grid),
            None => Ok(()),
        },
        move |place| {
            if let Some(sheet) = opening.borrow().upgrade() {
                sheet.open(place);
            }
        },
    )?;
    let (table, value) = crate::picture::list(
        ids::HINT_CHECK_TABLE,
        tr!("Glyphs and their hinting"),
        &rows.list.cast::<UIElement>()?,
    )?;
    crate::markup::find::<_, ContentControl>(&panel, "TableHost")?
        .cast::<IContentControl>()?
        .SetContent(&table)?;
    let title = tr!("Hinting Check");
    let dialog = crate::markup::dialog()?;
    identify(&dialog, ids::HINT_CHECK_SHEET)?;
    AutomationProperties::SetName(&dialog, title)?;
    dialog.SetTitle(&PropertyValue::CreateString(title)?)?;
    dialog.cast::<IContentControl>()?.SetContent(&panel)?;

    let summary: TextBlock = crate::markup::find(&panel, "Summary")?;
    identify(&summary, ids::HINT_CHECK_SUMMARY)?;
    summary.SetText(&ids::hint_check_building())?;
    let preview: Image = crate::markup::find(&panel, "Preview")?;
    identify_named(&preview, ids::HINT_CHECK_PREVIEW, tr!("The glyph's pixels"))?;
    let caption: TextBlock = crate::markup::find(&panel, "Caption")?;
    identify(&caption, ids::HINT_CHECK_PREVIEW_CAPTION)?;
    caption.SetText(&ids::hint_check_preview_caption(None))?;
    let close: Button = crate::markup::find(&panel, "Close")?;
    identify_named(&close, ids::HINT_CHECK_CLOSE, tr!("Close"))?;
    close
        .cast::<IContentControl>()?
        .SetContent(&PropertyValue::CreateString(tr!("Close"))?)?;
    let sheet = Rc::new(Sheet {
        rows,
        shown: RefCell::new(Vec::new()),
        value,
        summary,
        preview,
        caption,
        done: RefCell::new(None),
        closed: std::cell::Cell::new(false),
    });
    *sheet_of_rows.borrow_mut() = Rc::downgrade(&sheet);
    let progress = Arc::new((AtomicUsize::new(0), AtomicUsize::new(0)));
    let told = progress.clone();
    let task = BackgroundTask::start(move |cancelled| {
        loveletter_compile::hinting::check(&font, &source, cancelled, &|done, total| {
            told.0.store(done, Ordering::Relaxed);
            told.1.store(total, Ordering::Relaxed);
        })
    });
    shell.follow_job(Box::new(Check {
        task,
        progress,
        sheet: sheet.clone(),
    }));
    let closing = dialog.clone();
    close
        .cast::<IButtonBase>()?
        .Click(move |_, _| {
            let _ = closing.Hide();
        })?
        .forget();
    // Closing the sheet, however it closes, calls the check off.
    dialog.Closed(move |_, _| sheet.closed.set(true))?.forget();
    dialog
        .cast::<IUIElement>()?
        .SetXamlRoot(&shell.xaml_root()?)?;
    let _shown = dialog.ShowAsync()?;
    Ok(())
}
