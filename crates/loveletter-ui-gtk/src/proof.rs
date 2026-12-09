//! The "Proof…" dialog shows the latest proof that `loveletter font proof` draws:
//! every page of every style, and what moved since the previous proof. Each
//! item is a row that shows the item framed on its page. While the dialog is up, the
//! app proofs again after every change, whoever made it. There is no setting for
//! this: an open dialog is the request.

use loveletter_ui_text::tr;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};

use gtk::accessible::Property;
use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;
use loveletter_render::{ProofPage, ProofShown};
use loveletter_ui_ids as ids;

use crate::app::Shell;
use crate::identifier::{identify, identify_named};

/// What the dialog shows, kept so that the dialog can respond when a row or a page is chosen.
#[derive(Debug, Default)]
struct Shown {
    pages: Vec<ProofPage>,
    diffs: Vec<String>,
    /// For each row: the page (large size) and the top left corner of the cell.
    rows: Vec<Option<(String, (u32, u32))>>,
}

/// The dialog's parts while it is up; the shell fills them on every proof.
#[derive(Debug)]
pub struct ProofView {
    status: gtk::Label,
    /// The built font to proof against, while it names one.
    against: gtk::Entry,
    list: gtk::Box,
    pages: gtk::DropDown,
    picture: gtk::Picture,
    scrolled: gtk::ScrolledWindow,
    run: gtk::Button,
    shown: Rc<RefCell<Shown>>,
    /// Set while the page menu is being filled, so that filling it does not show a page.
    filling: Rc<std::cell::Cell<bool>>,
}

impl ProofView {
    /// Show that a proof is running: set the status line, and disable Proof Again.
    pub fn set_busy(&self) {
        self.set_status(ids::proof_busy(), false);
        self.run.set_sensitive(false);
    }

    /// Show why the proof could not be made.
    pub fn show_error(&self, text: &str) {
        self.set_status(text, true);
        self.run.set_sensitive(true);
    }

    /// The built font to proof against, when the field names one.
    pub fn against_path(&self) -> Option<PathBuf> {
        let text = self.against.text();
        let text = text.trim();
        (!text.is_empty()).then(|| PathBuf::from(text))
    }

    fn set_status(&self, text: &str, error: bool) {
        self.status.set_label(text);
        if error {
            self.status.add_css_class("error");
        } else {
            self.status.remove_css_class("error");
        }
    }

    /// Show a proof: the line, the changed items, the pages, and the first
    /// picture of what moved (else the first page).
    pub fn show(&self, shown: &ProofShown) {
        let report = &shown.report;
        // Against a built font, show how many items differ, ranked. Otherwise show what
        // moved since the last proof.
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
        self.set_status(&status, false);
        self.run.set_sensitive(true);
        {
            let mut kept = self.shown.borrow_mut();
            kept.pages = report.pages.clone();
            kept.diffs = report.diffs.clone();
            kept.rows = report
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
        }
        while let Some(child) = self.list.first_child() {
            self.list.remove(&child);
        }
        let lines: Vec<String> = report
            .changed
            .iter()
            .take(ids::PROOF_ROWS)
            .map(|c| match (&report.against, c.share) {
                (Some(_), Some(share)) => ids::proof_against_row_line(&c.text, &c.section, share),
                _ => ids::proof_row_line(&c.text, &c.section, &c.style),
            })
            .collect();
        self.list
            .update_property(&[Property::Description(&lines.join("\n"))]);
        for (i, line) in lines.iter().enumerate() {
            let label = gtk::Label::builder()
                .label(line)
                .xalign(0.0)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .build();
            let button = gtk::Button::builder()
                .child(&label)
                .css_classes(vec!["flat"])
                .tooltip_text(tr!("Show this item on its page"))
                .build();
            identify(&button, &ids::proof_row(i));
            let view = self.handle();
            button.connect_clicked(move |_| view.open_row(i));
            self.list.append(&button);
        }
        let titles: Vec<String> = report
            .pages
            .iter()
            .map(|p| ids::proof_page_line(&p.style, &p.section, p.size))
            .collect();
        let titles: Vec<&str> = titles.iter().map(String::as_str).collect();
        self.filling.set(true);
        self.pages.set_model(Some(&gtk::StringList::new(&titles)));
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
            self.handle().show_page(first);
        }
    }

    /// The parts that the handler of a row or of the menu needs, without the view.
    fn handle(&self) -> Handle {
        Handle {
            pages: self.pages.clone(),
            picture: self.picture.clone(),
            scrolled: self.scrolled.clone(),
            shown: self.shown.clone(),
            filling: self.filling.clone(),
        }
    }
}

/// What showing a page or a row needs.
#[derive(Debug, Clone)]
struct Handle {
    pages: gtk::DropDown,
    picture: gtk::Picture,
    scrolled: gtk::ScrolledWindow,
    shown: Rc<RefCell<Shown>>,
    filling: Rc<std::cell::Cell<bool>>,
}

impl Handle {
    /// Show page `index`, or its picture of what moved when it has one.
    fn show_page(&self, index: usize) {
        let path = {
            let shown = self.shown.borrow();
            let Some(page) = shown.pages.get(index) else {
                return;
            };
            let name = Path::new(&page.path).file_name();
            shown
                .diffs
                .iter()
                .find(|d| Path::new(d).file_name() == name)
                .cloned()
                .unwrap_or_else(|| page.path.clone())
        };
        self.filling.set(true);
        self.pages.set_selected(index as u32);
        self.filling.set(false);
        self.picture.set_filename(Some(&path));
        self.picture
            .update_property(&[Property::Description(&path)]);
        self.scrolled.vadjustment().set_value(0.0);
        self.scrolled.hadjustment().set_value(0.0);
    }

    /// Respond to a pressed row: show its page at the large size, scrolled to its cell.
    fn open_row(&self, index: usize) {
        let row = self.shown.borrow().rows.get(index).cloned().flatten();
        let Some((page, (x, y))) = row else {
            return;
        };
        // The cell names the picture that a person opens. That is the page, or (against
        // a built font) its picture of what differs, which has the same file name.
        let name = Path::new(&page).file_name().map(ToOwned::to_owned);
        let at = self
            .shown
            .borrow()
            .pages
            .iter()
            .position(|p| Path::new(&p.path).file_name().map(ToOwned::to_owned) == name);
        if let Some(at) = at {
            self.show_page(at);
            self.scrolled.hadjustment().set_value(f64::from(x));
            self.scrolled.vadjustment().set_value(f64::from(y));
        }
    }
}

pub fn show(shell: Rc<Shell>) {
    if !shell.has_font() {
        shell.set_status(tr!("Open or create a font to proof it."));
        return;
    }
    let status = gtk::Label::builder()
        .label(ids::proof_busy())
        .xalign(0.0)
        .hexpand(true)
        .wrap(true)
        .css_classes(vec!["dim-label"])
        .build();
    identify(&status, ids::PROOF_STATUS);
    let pages = gtk::DropDown::from_strings(&[]);
    identify(&pages, ids::PROOF_PAGE);
    pages.update_property(&[Property::Description(tr!("Proof page"))]);
    let top = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .build();
    top.append(&status);
    top.append(&pages);

    // The built font to proof against: a path that Choose… fills in or that
    // the person types. When it is empty, the proof is against the last proof.
    let against_caption = gtk::Label::builder()
        .label(tr!("Built font:"))
        .xalign(1.0)
        .build();
    let against = gtk::Entry::builder()
        .placeholder_text("release/Family-Regular.ttf")
        .tooltip_text(tr!(
            "A built font (.ttf, .otf or .ttc) to proof against instead of the last proof"
        ))
        .hexpand(true)
        .build();
    identify_named(&against, ids::PROOF_AGAINST_PATH, tr!("Built font:"));
    let choose = gtk::Button::with_label(tr!("Choose\u{2026}"));
    identify(&choose, ids::PROOF_AGAINST_CHOOSE);
    choose.set_tooltip_text(Some(tr!(
        "Choose a built font (.ttf, .otf or .ttc) to proof against"
    )));
    let against_row = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .build();
    against_row.append(&against_caption);
    against_row.append(&against);
    against_row.append(&choose);

    let list = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(2)
        .accessible_role(gtk::AccessibleRole::List)
        .build();
    identify_named(&list, ids::PROOF_LIST, tr!("Changed items"));
    list.update_property(&[Property::Description("")]);
    let list_scrolled = gtk::ScrolledWindow::builder()
        .child(&list)
        .vexpand(true)
        .min_content_width(260)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .build();
    // With no row to take the focus, the pane takes it; it then reads as
    // the list that it holds.
    crate::identifier::name_pane(&list_scrolled, tr!("Changed items"));
    let picture = gtk::Picture::builder()
        .can_shrink(false)
        .halign(gtk::Align::Start)
        .valign(gtk::Align::Start)
        .alternative_text(tr!("Proof page"))
        .build();
    identify_named(&picture, ids::PROOF_PICTURE, tr!("Proof page"));
    let scrolled = gtk::ScrolledWindow::builder()
        .child(&picture)
        .vexpand(true)
        .hexpand(true)
        .build();
    // The picture takes no focus, so the pane takes it, and the arrow keys
    // scroll the picture. A screen reader reads the pane by what it holds.
    crate::identifier::name_pane(&scrolled, tr!("Proof page"));
    let body = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(12)
        .build();
    body.append(&list_scrolled);
    body.append(&scrolled);

    let run = gtk::Button::with_label(tr!("Proof Again"));
    identify(&run, ids::PROOF_RUN);
    run.set_tooltip_text(Some(tr!(
        "Proof every pair, capital and punctuation mark again now"
    )));
    let close = gtk::Button::with_label(tr!("Close"));
    identify(&close, ids::PROOF_CLOSE);
    let buttons = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .halign(gtk::Align::End)
        .build();
    buttons.append(&run);
    buttons.append(&close);

    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(12)
        .margin_start(20)
        .margin_end(20)
        .margin_top(20)
        .margin_bottom(20)
        .build();
    content.append(&top);
    content.append(&against_row);
    content.append(&body);
    content.append(&buttons);

    let dialog = adw::Dialog::builder()
        // Always floating. A dialog that GTK presents as a bottom sheet loses its
        // accessible name, and a screen reader then announces an unnamed dialog.
        .presentation_mode(adw::DialogPresentationMode::Floating)
        .title(tr!("Proof"))
        .content_width(960)
        .content_height(640)
        .build();
    identify(&dialog, ids::PROOF_SHEET);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&content));
    dialog.set_child(Some(&toolbar));

    let view = ProofView {
        status,
        against: against.clone(),
        list,
        pages: pages.clone(),
        picture,
        scrolled,
        run: run.clone(),
        shown: Rc::default(),
        filling: Rc::default(),
    };
    let handle = view.handle();
    pages.connect_selected_notify(move |dropdown| {
        if !handle.filling.get() {
            handle.show_page(dropdown.selected() as usize);
        }
    });
    shell.set_proof_view(Some(view));
    shell.request_proof();

    let shell_for_run: Weak<Shell> = Rc::downgrade(&shell);
    run.connect_clicked(move |_| {
        if let Some(shell) = shell_for_run.upgrade() {
            shell.request_proof();
        }
    });
    // Choose…: the platform's file dialog fills the field, and the app draws
    // the proof against that font at once.
    let window = shell.window.clone();
    let shell_for_choose: Weak<Shell> = Rc::downgrade(&shell);
    choose.connect_clicked(move |_| {
        let picker = gtk::FileDialog::builder()
            .title(tr!(
                "Choose a built font (.ttf, .otf or .ttc) to proof against"
            ))
            .build();
        let target = against.clone();
        let shell = shell_for_choose.clone();
        picker.open(Some(&window), gtk::gio::Cancellable::NONE, move |result| {
            if let Ok(file) = result
                && let Some(p) = file.path()
            {
                target.set_text(&p.display().to_string());
                if let Some(shell) = shell.upgrade() {
                    shell.request_proof();
                }
            }
        });
    });
    let dialog_for_close = dialog.clone();
    close.connect_clicked(move |_| {
        dialog_for_close.close();
    });
    let shell_for_closed = Rc::downgrade(&shell);
    dialog.connect_closed(move |_| {
        if let Some(shell) = shell_for_closed.upgrade() {
            shell.set_proof_view(None);
        }
    });

    crate::app::present_named(&dialog, &shell.window);
}
