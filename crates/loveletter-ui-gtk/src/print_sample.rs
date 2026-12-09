//! The printed sample page in the GTK app.
//!
//! Print Sample Page… (Ctrl+P) hands the pages that `print sample` sets to
//! GTK's print dialog, so the person prints on any printer that the system
//! knows. The pages of both settings (lines and columns) are drawn off the
//! main thread before the dialog opens, for every style of the family. The
//! dialog's Sample Page tab then switches between the settings, and between
//! all styles and one, and says how many pages each choice prints. When the
//! person chooses another paper in the dialog, the pages are set again for
//! it off the main thread, as `print sample --paper` sets them, and the
//! summary says so meanwhile.
//!
//! Sample Page Phrases… edits the font's own phrases, one per line, as
//! `print phrases --set` keeps them.

use loveletter_ui_text::tr;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};

use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;
use loveletter_font::{Font, Result};
use loveletter_format::UfoStore;
use loveletter_render::{PRINT_DPI, Paper, SampleRequest, SampleStyle, sample_pages};
use loveletter_ui_ids as ids;

use crate::app::{Shell, plain_error};
use crate::identifier::{identify, identify_named};

/// The pages of one setting, as PNG files, each with its style, and what
/// `print sample` notes about them.
#[derive(Debug, Clone)]
struct Pages {
    pngs: Vec<(String, Vec<u8>)>,
    note: Option<String>,
}

/// The font that the pages show, kept so that the dialog can set them again
/// for another paper.
#[derive(Debug)]
struct Source {
    store: UfoStore,
    font: Font,
}

/// Both settings' pages for one paper.
#[derive(Debug, Clone)]
struct Prepared {
    paper: Paper,
    title: String,
    /// The family's styles, first style first.
    styles: Vec<String>,
    lines: Pages,
    columns: Pages,
}

/// What the Sample Page tab chose: lines or columns, and every style
/// (`None`) or one, by its place among the family's styles.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Choice {
    vertical: bool,
    style: Option<usize>,
}

impl Prepared {
    fn setting(&self, vertical: bool) -> &Pages {
        if vertical { &self.columns } else { &self.lines }
    }

    /// The pages of the choice, as `print sample --styles` sets them.
    fn pages(&self, choice: Choice) -> Vec<&[u8]> {
        let style = choice.style.and_then(|i| self.styles.get(i));
        self.setting(choice.vertical)
            .pngs
            .iter()
            .filter(|(of, _)| style.is_none_or(|s| s == of))
            .map(|(_, png)| png.as_slice())
            .collect()
    }
}

/// Set every style of the family on `paper`, in lines and in columns, as
/// `print sample` does. Runs off the main thread. The tab's style choice
/// then picks a style's pages from these.
fn prepare(source: &Source, paper: Paper) -> Result<Prepared> {
    let (store, font) = (&source.store, &source.font);
    let family = loveletter_format::proof_family(store, font, false)?;
    let styles: Vec<SampleStyle<'_>> = family
        .styles
        .iter()
        .map(|(name, font)| SampleStyle { name, font })
        .collect();
    let sizes = loveletter_font::sample_page::DEFAULT_SIZES;
    let make = |vertical: bool| -> Result<Pages> {
        let set = sample_pages(&SampleRequest {
            family: &font.info.family,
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
        title: format!("{} sample page", font.info.family),
        styles: family.styles.iter().map(|(name, _)| name.clone()).collect(),
        lines: make(false)?,
        columns: make(true)?,
        paper: paper.clone(),
    })
}

/// Set the pages on another thread.
fn prepare_off_main(source: Arc<Source>, paper: Paper) -> Receiver<Result<Prepared>> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(prepare(&source, paper));
    });
    rx
}

/// The paper of a page setup. The pages stand upright, so the paper's own
/// size counts, not its orientation.
fn paper_of(setup: &gtk::PageSetup) -> Paper {
    let size = setup.paper_size();
    Paper::of_points(
        size.width(gtk::Unit::Points),
        size.height(gtk::Unit::Points),
    )
}

/// The paper as the dialog's summary names it.
fn paper_name(paper: &Paper) -> String {
    match paper.name.as_str() {
        "a4" => "A4".to_owned(),
        "letter" => "US Letter".to_owned(),
        _ => format!("{:.0} × {:.0} mm", paper.width_mm, paper.height_mm),
    }
}

/// The paper that GTK's print settings start with, from the system's locale.
fn default_paper() -> (gtk::PaperSize, Paper) {
    let size = gtk::PaperSize::new(Some(&gtk::PaperSize::default()));
    let (w, h) = (
        size.width(gtk::Unit::Points),
        size.height(gtk::Unit::Points),
    );
    (size, Paper::of_points(w, h))
}

/// Print Sample Page…: draw the pages off the main thread, then open the
/// print dialog with them.
pub fn print(shell: Rc<Shell>) {
    if shell.printing.get() {
        return;
    }
    // Never print a font that is older than the one on disk.
    shell.tick();
    let Some(source) = shell.with_session(|s| {
        Arc::new(Source {
            store: s.store().clone(),
            font: s.font().clone(),
        })
    }) else {
        shell.set_status(tr!("Open or create a font to print its sample page."));
        return;
    };
    shell.printing.set(true);
    shell.set_status(tr!("Preparing the sample page\u{2026}"));
    let (setup_paper, paper) = default_paper();
    let rx = prepare_off_main(source.clone(), paper);
    gtk::glib::timeout_add_local(std::time::Duration::from_millis(100), move || {
        match rx.try_recv() {
            Ok(Ok(prepared)) => {
                shell.set_status("");
                run_dialog(&shell, source.clone(), prepared, &setup_paper);
                gtk::glib::ControlFlow::Break
            }
            Ok(Err(e)) => {
                shell.printing.set(false);
                shell.set_status(&plain_error(tr!("Could not prepare the sample page"), &e));
                gtk::glib::ControlFlow::Break
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => gtk::glib::ControlFlow::Continue,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                shell.printing.set(false);
                shell.set_status(tr!("the sample page stopped without a result"));
                gtk::glib::ControlFlow::Break
            }
        }
    });
}

/// The print dialog's state: the pages for the paper that it names, the
/// pages being set for another paper, and the Sample Page tab.
struct Dialog {
    source: Arc<Source>,
    prepared: RefCell<Rc<Prepared>>,
    /// The pages being set for another paper that the person chose.
    pending: RefCell<Option<(Paper, Receiver<Result<Prepared>>)>>,
    /// A paper that the pages could not be set for, so that it is not tried
    /// again and again.
    refused: RefCell<Option<Paper>>,
    tab: RefCell<Option<Tab>>,
    /// What the tab chose when the person pressed Print.
    chosen: Cell<Choice>,
}

impl Dialog {
    fn prepared(&self) -> Rc<Prepared> {
        self.prepared.borrow().clone()
    }

    /// What the tab chooses now.
    fn choice(&self) -> Choice {
        self.tab
            .borrow()
            .as_ref()
            .map(Tab::choice)
            .unwrap_or_default()
    }

    /// Say in the tab what the choice prints, or that the pages are being
    /// set for another paper.
    fn show_summary(&self) {
        let Some(tab) = self.tab.borrow().as_ref().map(Tab::labels) else {
            return;
        };
        let (summary, note) = tab;
        let prepared = self.prepared();
        let choice = self.choice();
        let text = match self.pending.borrow().as_ref() {
            Some((paper, _)) => ids::print_sample_preparing(&paper_name(paper)),
            None => ids::print_sample_summary(
                prepared.pages(choice).len(),
                &paper_name(&prepared.paper),
            ),
        };
        summary.set_label(&text);
        note.set_label(
            &prepared
                .setting(choice.vertical)
                .note
                .as_deref()
                .map(loveletter_ui_text::message)
                .unwrap_or_default(),
        );
    }

    /// Follow the paper that the dialog names: start setting the pages for
    /// a new paper off the main thread.
    fn want(&self, paper: Paper) {
        if self
            .pending
            .borrow()
            .as_ref()
            .is_some_and(|(pending, _)| *pending != paper)
        {
            // Pages for a paper that the person already left are not wanted.
            *self.pending.borrow_mut() = None;
            self.show_summary();
        }
        if self.prepared.borrow().paper == paper
            || self.refused.borrow().as_ref() == Some(&paper)
            || self.pending.borrow().is_some()
        {
            return;
        }
        let rx = prepare_off_main(self.source.clone(), paper.clone());
        *self.pending.borrow_mut() = Some((paper, rx));
        self.show_summary();
    }

    /// Take the pages for the new paper once they are set. Returns whether
    /// pages are still being set.
    fn poll(&self) -> bool {
        let landed = match self.pending.borrow().as_ref() {
            Some((_, rx)) => match rx.try_recv() {
                Ok(result) => Some(result),
                Err(TryRecvError::Empty) => return true,
                Err(TryRecvError::Disconnected) => Some(Err(loveletter_font::Error::new(
                    loveletter_font::ErrorCode::Internal,
                    tr!("the sample page stopped without a result"),
                ))),
            },
            None => return false,
        };
        let Some(landed) = landed else {
            return false;
        };
        let paper = self.pending.borrow_mut().take().map(|(paper, _)| paper);
        match landed {
            Ok(prepared) => {
                *self.prepared.borrow_mut() = Rc::new(prepared);
                self.show_summary();
            }
            Err(e) => {
                *self.refused.borrow_mut() = paper;
                self.show_summary();
                if let Some((_, note)) = self.tab.borrow().as_ref().map(Tab::labels) {
                    note.set_label(&plain_error(tr!("Could not prepare the sample page"), &e));
                }
            }
        }
        false
    }
}

fn run_dialog(shell: &Rc<Shell>, source: Arc<Source>, prepared: Prepared, paper: &gtk::PaperSize) {
    let title = prepared.title.clone();
    let first_count = prepared.pages(Choice::default()).len();
    let dialog = Rc::new(Dialog {
        source,
        prepared: RefCell::new(Rc::new(prepared)),
        pending: RefCell::new(None),
        refused: RefCell::new(None),
        tab: RefCell::new(None),
        chosen: Cell::new(Choice::default()),
    });
    let operation = gtk::PrintOperation::new();
    operation.set_job_name(&title);
    operation.set_unit(gtk::Unit::Points);
    // The pages carry their own margins, drawn on the whole sheet.
    operation.set_use_full_page(true);
    operation.set_allow_async(true);
    let setup = gtk::PageSetup::new();
    setup.set_paper_size(paper);
    operation.set_default_page_setup(Some(&setup));
    operation.set_n_pages(first_count.max(1) as i32);
    operation.set_custom_tab_label(Some(tr!("Sample Page")));

    // The tab lives as long as the operation: GTK does not keep the custom
    // widget that the signal hands it.
    let dialog_for_tab = dialog.clone();
    operation.connect_create_custom_widget(move |_| {
        let tab = sample_tab(&dialog_for_tab);
        let part = tab.tab.clone();
        *dialog_for_tab.tab.borrow_mut() = Some(tab);
        dialog_for_tab.show_summary();
        // The dialog opens on this tab: what is particular to the sample
        // page comes first, and the printers are one tab away. GTK puts the
        // part on its tab once the handler returns.
        let shown_tab = part.clone();
        let watched = dialog_for_tab.clone();
        gtk::glib::idle_add_local_once(move || {
            if let Some(notebook) = shown_tab
                .ancestor(gtk::Notebook::static_type())
                .and_then(|w| w.downcast::<gtk::Notebook>().ok())
            {
                notebook.set_current_page(notebook.page_num(&shown_tab));
            }
            watch_paper(watched, &shown_tab);
        });
        Some(part.upcast())
    });
    let dialog_for_apply = dialog.clone();
    operation.connect_custom_widget_apply(move |_, _| {
        dialog_for_apply.chosen.set(dialog_for_apply.choice());
    });
    // The printer gets pages for the paper that the dialog chose. When they
    // are still being set, the operation waits for them: GTK asks again and
    // again while the main loop keeps running.
    let dialog_for_begin = dialog.clone();
    operation.connect_begin_print(move |_, context| {
        dialog_for_begin.want(paper_of(&context.page_setup()));
    });
    let dialog_for_paginate = dialog.clone();
    operation.connect_paginate(move |operation, _| {
        if dialog_for_paginate.poll() {
            return false;
        }
        let count = dialog_for_paginate
            .prepared()
            .pages(dialog_for_paginate.chosen.get())
            .len();
        operation.set_n_pages(count.max(1) as i32);
        true
    });
    let dialog_for_draw = dialog.clone();
    operation.connect_draw_page(move |_, context, page| {
        let prepared = dialog_for_draw.prepared();
        let pages = prepared.pages(dialog_for_draw.chosen.get());
        if let Some(png) = usize::try_from(page).ok().and_then(|i| pages.get(i)) {
            draw_png(context, png);
        }
    });
    let shell_for_done = shell.clone();
    operation.connect_done(move |operation, result| {
        shell_for_done.printing.set(false);
        match result {
            gtk::PrintOperationResult::Apply => {
                let pages = dialog.prepared().pages(dialog.chosen.get()).len();
                shell_for_done.set_last_change(&ids::print_sample_line(pages));
                if let Some(printer) = operation.print_settings().and_then(|s| s.printer()) {
                    report_printer(&shell_for_done, printer.to_string());
                }
            }
            gtk::PrintOperationResult::Error => {}
            _ => shell_for_done.set_status(tr!("Printing was cancelled.")),
        }
    });
    if let Err(e) = operation.run(gtk::PrintOperationAction::PrintDialog, Some(&shell.window)) {
        shell.printing.set(false);
        shell.set_status(&plain_error(
            tr!("Could not prepare the sample page"),
            &loveletter_font::Error::new(loveletter_font::ErrorCode::Io, e.to_string()),
        ));
    }
}

/// A printer that is out of paper takes the job and waits: ask CUPS off the
/// main thread what the printer reports, as `print sample --printer` does,
/// and say it on the status line.
fn report_printer(shell: &Rc<Shell>, printer: String) {
    let (tx, rx) = std::sync::mpsc::channel();
    let name = printer.clone();
    std::thread::spawn(move || {
        let _ = tx.send(loveletter_render::printer_state(&name));
    });
    let shell = shell.clone();
    gtk::glib::timeout_add_local(std::time::Duration::from_millis(250), move || {
        let state = match rx.try_recv() {
            Ok(state) => state,
            Err(TryRecvError::Empty) => return gtk::glib::ControlFlow::Continue,
            Err(TryRecvError::Disconnected) => None,
        };
        let troubles: Vec<String> = state
            .iter()
            .flat_map(|s| s.troubles())
            .map(loveletter_ui_text::message)
            .collect();
        if !troubles.is_empty() {
            shell.set_status(&ids::print_sample_waits(&printer, &troubles));
        }
        gtk::glib::ControlFlow::Break
    });
}

/// While the dialog is up, follow the paper that its page setup names, and
/// take the pages for a new paper once they are set. GTK's print dialog
/// says nothing when the person chooses another paper, so the tab looks at
/// the dialog's `page-setup` four times a second.
fn watch_paper(dialog: Rc<Dialog>, tab: &gtk::Box) {
    let tab = tab.downgrade();
    gtk::glib::timeout_add_local(std::time::Duration::from_millis(250), move || {
        let Some(root) = tab.upgrade().and_then(|t| t.root()) else {
            // The dialog closed.
            return gtk::glib::ControlFlow::Break;
        };
        if root.has_property("page-setup")
            && let Some(setup) = root.property::<Option<gtk::PageSetup>>("page-setup")
        {
            dialog.want(paper_of(&setup));
        }
        dialog.poll();
        gtk::glib::ControlFlow::Continue
    });
}

/// The Sample Page tab and the widgets that hold its choice.
struct Tab {
    tab: gtk::Box,
    columns: gtk::ToggleButton,
    style: gtk::DropDown,
    /// Whether the drop-down's first item is every style.
    every_style_first: bool,
    summary: gtk::Label,
    note: gtk::Label,
}

impl Tab {
    fn choice(&self) -> Choice {
        let picked = self.style.selected() as usize;
        Choice {
            vertical: self.columns.is_active(),
            style: if self.every_style_first {
                picked.checked_sub(1)
            } else {
                None
            },
        }
    }

    fn labels(&self) -> (gtk::Label, gtk::Label) {
        (self.summary.clone(), self.note.clone())
    }
}

/// The Sample Page tab: Lines or Columns, every style or one, how many
/// pages that prints, and what `print sample` notes about it.
fn sample_tab(dialog: &Rc<Dialog>) -> Tab {
    let prepared = dialog.prepared();
    let tab = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(12)
        .margin_start(20)
        .margin_end(20)
        .margin_top(20)
        .margin_bottom(20)
        .build();
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let caption = gtk::Label::builder()
        .label(tr!("Set phrases in:"))
        .xalign(1.0)
        .build();
    // Two linked buttons, one of them pressed, as GNOME offers a choice
    // of two.
    let lines = gtk::ToggleButton::with_label(&ids::print_sample_setting(false));
    let columns = gtk::ToggleButton::with_label(&ids::print_sample_setting(true));
    columns.set_group(Some(&lines));
    lines.set_active(true);
    identify(&lines, ids::PRINT_SAMPLE_LINES);
    identify(&columns, ids::PRINT_SAMPLE_COLUMNS);
    let setting = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .css_classes(vec!["linked"])
        .build();
    setting.append(&lines);
    setting.append(&columns);
    row.append(&caption);
    row.append(&setting);
    // Which styles: every style of the family, or one. A lone font has one
    // style, which the tab shows but does not offer as a choice.
    let style_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let style_caption = gtk::Label::builder()
        .label(tr!("Style:"))
        .xalign(1.0)
        .build();
    let every_style_first = prepared.styles.len() > 1;
    let mut titles: Vec<String> = Vec::new();
    if every_style_first {
        titles.push(ids::print_sample_every_style(prepared.styles.len()));
    }
    titles.extend(prepared.styles.iter().cloned());
    let title_refs: Vec<&str> = titles.iter().map(String::as_str).collect();
    let style = gtk::DropDown::from_strings(&title_refs);
    style.set_sensitive(every_style_first);
    identify(&style, ids::PRINT_SAMPLE_STYLE);
    style_row.append(&style_caption);
    style_row.append(&style);
    // The captions line up, so the two choices read as one form.
    let captions = gtk::SizeGroup::new(gtk::SizeGroupMode::Horizontal);
    captions.add_widget(&caption);
    captions.add_widget(&style_caption);
    let summary = gtk::Label::builder().xalign(0.0).build();
    identify(&summary, ids::PRINT_SAMPLE_SUMMARY);
    let note = gtk::Label::builder()
        .xalign(0.0)
        .wrap(true)
        .css_classes(vec!["dim-label"])
        .build();
    identify(&note, ids::PRINT_SAMPLE_NOTE);
    tab.append(&row);
    tab.append(&style_row);
    tab.append(&summary);
    tab.append(&note);
    // The tab is part of the dialog, so it holds the dialog weakly.
    let for_setting = Rc::downgrade(dialog);
    columns.connect_toggled(move |_| {
        if let Some(dialog) = for_setting.upgrade() {
            dialog.show_summary();
        }
    });
    let for_style = Rc::downgrade(dialog);
    style.connect_selected_notify(move |_| {
        if let Some(dialog) = for_style.upgrade() {
            dialog.show_summary();
        }
    });
    Tab {
        tab,
        columns,
        style,
        every_style_first,
        summary,
        note,
    }
}

/// Draw one page, a PNG at 300 dpi, over the whole sheet.
fn draw_png(context: &gtk::PrintContext, png: &[u8]) {
    let bytes = gtk::glib::Bytes::from(png);
    let Ok(texture) = gtk::gdk::Texture::from_bytes(&bytes) else {
        return;
    };
    let (width, height) = (texture.width(), texture.height());
    let stride = width as usize * 4;
    let mut data = vec![0u8; stride * height as usize];
    // GDK's default memory format is premultiplied BGRA, which is Cairo's
    // ARGB32 on a little-endian machine.
    texture.download(&mut data, stride);
    let Ok(surface) = gtk::cairo::ImageSurface::create_for_data(
        data,
        gtk::cairo::Format::ARgb32,
        width,
        height,
        stride as i32,
    ) else {
        return;
    };
    let cr = context.cairo_context();
    let scale = 72.0 / f64::from(PRINT_DPI);
    cr.scale(scale, scale);
    if cr.set_source_surface(&surface, 0.0, 0.0).is_ok() {
        let _ = cr.paint();
    }
}

/// Sample Page Phrases…: the font's own phrases, one per line, with the
/// built-in ones that the page sets while the list is empty.
pub fn show_phrases(shell: Rc<Shell>) {
    let Some((own, built_in)) = shell.with_font(|font| {
        let built_in: Vec<String> = loveletter_font::sample_page::built_in_phrases(font, false)
            .0
            .into_iter()
            .map(|p| p.text)
            .collect();
        (font.sample_phrases.clone(), built_in)
    }) else {
        shell.set_status(tr!("Open or create a font to give it phrases."));
        return;
    };
    let form = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(12)
        .margin_start(20)
        .margin_end(20)
        .margin_top(20)
        .margin_bottom(20)
        .build();
    let about = gtk::Label::builder()
        .label(tr!(
            "One phrase per line. Leave the list empty to print the built-in phrase of each script that the font draws."
        ))
        .wrap(true)
        .xalign(0.0)
        .build();
    let text = gtk::TextView::builder()
        .wrap_mode(gtk::WrapMode::WordChar)
        .accepts_tab(false)
        .build();
    text.buffer().set_text(&own.join("\n"));
    identify_named(&text, ids::SAMPLE_PHRASES_TEXT, tr!("Phrases"));
    let scrolled = gtk::ScrolledWindow::builder()
        .min_content_height(160)
        .vexpand(true)
        .child(&text)
        .css_classes(vec!["card"])
        .build();
    let shown = gtk::Label::builder()
        .label(ids::sample_phrases_built_in(&built_in))
        .wrap(true)
        .xalign(0.0)
        .css_classes(vec!["dim-label"])
        .build();
    identify(&shown, ids::SAMPLE_PHRASES_BUILT_IN);
    let error = gtk::Label::builder()
        .label("")
        .wrap(true)
        .xalign(0.0)
        .css_classes(vec!["error"])
        .build();
    identify(&error, ids::SAMPLE_PHRASES_ERROR);
    let cancel = button(tr!("Cancel"), ids::SAMPLE_PHRASES_CANCEL);
    let save = button(tr!("Save"), ids::SAMPLE_PHRASES_SAVE);
    save.add_css_class("suggested-action");
    let buttons = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .halign(gtk::Align::End)
        .build();
    buttons.append(&cancel);
    buttons.append(&save);
    form.append(&about);
    form.append(&scrolled);
    form.append(&shown);
    form.append(&error);
    form.append(&buttons);

    let dialog = adw::Dialog::builder()
        // Always floating: a dialog presented as a bottom sheet loses its
        // accessible name, so a screen reader announces an unnamed dialog.
        .presentation_mode(adw::DialogPresentationMode::Floating)
        .title(tr!("Sample Page Phrases"))
        .content_width(520)
        .build();
    identify(&dialog, ids::SAMPLE_PHRASES_SHEET);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&form));
    dialog.set_child(Some(&toolbar));
    dialog.set_default_widget(Some(&save));
    dialog.set_focus(Some(&text));

    let dialog_for_cancel = dialog.clone();
    cancel.connect_clicked(move |_| {
        dialog_for_cancel.close();
    });
    let dialog_for_save = dialog.clone();
    let shell_for_save = shell.clone();
    save.connect_clicked(move |_| {
        let buffer = text.buffer();
        let typed = buffer.text(&buffer.start_iter(), &buffer.end_iter(), false);
        let phrases: Vec<&str> = typed.lines().collect();
        let op = shell_for_save
            .with_font(|font| loveletter_font::sample_page::set_phrases_op(font, &phrases));
        match op {
            Some(Ok(Some(op))) => {
                match shell_for_save.op_execute(op, tr!("Could not keep the phrases")) {
                    Ok(()) => {
                        dialog_for_save.close();
                    }
                    Err(text) => error.set_label(&text),
                }
            }
            Some(Ok(None)) | None => {
                dialog_for_save.close();
            }
            Some(Err(e)) => error.set_label(&plain_error(tr!("Could not keep the phrases"), &e)),
        }
    });

    crate::app::present_named(&dialog, &shell.window);
}

fn button(title: &str, id: &str) -> gtk::Button {
    let button = gtk::Button::builder().label(title).build();
    identify(&button, id);
    button
}
