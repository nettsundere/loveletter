//! The "Hinting Check…" dialog. A background task builds the font and hints
//! it from its skeleton, as `loveletter font hint check` does. While the
//! task runs, the line under the list shows how far it got. Then the dialog
//! lists one row per glyph, with the glyphs that could not be hinted first.
//! Each row shows which zone edges and stems the skeleton gave, and how many
//! were hinted. Pressing a row shows that glyph's pixels at 11, 12, 13 and
//! 16 px, unhinted above and hinted below, and opens it in the editor.
//! Closing the dialog cancels the check.

use std::cell::RefCell;
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use gtk::accessible::Property;
use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;
use loveletter_compile::hinting::{GlyphHintState, GlyphHinting, HintCheck};
use loveletter_font::{BackgroundTask, Polled, Result};
use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;

use crate::app::Shell;
use crate::identifier::{identify, identify_named};

type Run = BackgroundTask<Result<Option<HintCheck>>>;

/// One row as the dialog shows it.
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

/// The style class a row's mark is drawn in.
fn mark_class(state: GlyphHintState) -> &'static str {
    match state {
        GlyphHintState::Unhinted => "error",
        GlyphHintState::Partly => "warning",
        GlyphHintState::Hinted => "success",
        GlyphHintState::Parts | GlyphHintState::Empty => "dim-label",
    }
}

/// What the dialog holds while it is up.
struct View {
    list: gtk::Box,
    summary: gtk::Label,
    preview: gtk::Picture,
    caption: gtk::Label,
    task: RefCell<Option<Run>>,
    progress: Arc<(AtomicUsize, AtomicUsize)>,
    done: RefCell<Option<HintCheck>>,
    shell: Weak<Shell>,
}

impl View {
    /// One tick of the timer: show how far the check got, and list the rows
    /// once it is done. Returns false once there is nothing more to wait for.
    fn poll(self: &Rc<Self>) -> bool {
        let polled = match self.task.borrow().as_ref() {
            Some(task) => task.poll(),
            None => return false,
        };
        let result = match polled {
            Polled::Running => {
                let total = self.progress.1.load(Ordering::Relaxed);
                let text = if total == 0 {
                    ids::hint_check_building()
                } else {
                    ids::hint_check_progress(self.progress.0.load(Ordering::Relaxed), total)
                };
                self.summary.set_label(&text);
                return true;
            }
            Polled::Done(result) => result,
            Polled::Stopped => Ok(None),
        };
        self.task.borrow_mut().take();
        match result {
            Ok(Some(check)) => {
                self.set_rows(&check);
                *self.done.borrow_mut() = Some(check);
            }
            Ok(None) => {}
            Err(e) => self.summary.set_label(&crate::app::plain_error(
                tr!("Could not check the hinting"),
                &e,
            )),
        }
        false
    }

    fn set_rows(self: &Rc<Self>, check: &HintCheck) {
        let rows = check.report.for_review();
        let count = |state: GlyphHintState| rows.iter().filter(|r| r.state == state).count();
        let drawn = rows
            .iter()
            .filter(|r| r.state != GlyphHintState::Empty && r.state != GlyphHintState::Parts)
            .count();
        self.summary.set_label(&ids::hint_check_summary(
            check.report.glyphs_hinted,
            drawn,
            count(GlyphHintState::Unhinted),
            count(GlyphHintState::Partly),
        ));
        let lines: Vec<String> = rows.iter().map(|r| line(r)).collect();
        self.list
            .update_property(&[Property::Description(&lines.join("\n"))]);
        for (i, (row, text)) in rows.iter().zip(&lines).enumerate() {
            let mark = gtk::Label::builder()
                .label("\u{25cf}")
                .css_classes(vec![mark_class(row.state)])
                .build();
            let label = gtk::Label::builder()
                .label(text)
                .xalign(0.0)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .build();
            let inner = gtk::Box::builder()
                .orientation(gtk::Orientation::Horizontal)
                .spacing(6)
                .build();
            inner.append(&mark);
            inner.append(&label);
            let button = gtk::Button::builder()
                .child(&inner)
                .css_classes(vec!["flat"])
                .tooltip_text(tr!("Show the glyph's pixels and open it in the editor"))
                .build();
            // The row shows a coloured mark before the line; its name is the
            // line alone.
            identify(&button, &ids::hint_check_row(i));
            button.update_property(&[Property::Label(text)]);
            let view = Rc::downgrade(self);
            let glyph = row.glyph.clone();
            button.connect_clicked(move |_| {
                if let Some(view) = view.upgrade() {
                    view.select(&glyph);
                }
            });
            self.list.append(&button);
        }
    }

    /// Show `glyph`'s pixels, and open it in the editor.
    fn select(&self, glyph: &str) {
        let png = self
            .done
            .borrow()
            .as_ref()
            .and_then(|c| loveletter_compile::hinting::preview_png(&c.ttf, glyph).ok());
        let texture = png
            .and_then(|png| gtk::gdk::Texture::from_bytes(&gtk::glib::Bytes::from_owned(png)).ok());
        self.preview.set_paintable(texture.as_ref());
        let caption = ids::hint_check_preview_caption(Some(glyph));
        self.caption.set_label(&caption);
        self.preview
            .update_property(&[Property::Description(&caption)]);
        if let Some(shell) = self.shell.upgrade() {
            shell.open_editor(glyph);
        }
    }
}

pub fn show(shell: Rc<Shell>) {
    let Some((font, source)) = shell.build_job() else {
        shell.set_status(tr!("Open or create a font to check its hinting."));
        return;
    };
    let list = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(2)
        .accessible_role(gtk::AccessibleRole::List)
        .build();
    identify_named(
        &list,
        ids::HINT_CHECK_TABLE,
        tr!("Glyphs and their hinting"),
    );
    let scrolled = gtk::ScrolledWindow::builder()
        .child(&list)
        .vexpand(true)
        .hexpand(true)
        .min_content_height(380)
        .min_content_width(420)
        .build();
    // With no row to take the focus, the pane takes it; it then reads as
    // the list that it holds.
    crate::identifier::name_pane(&scrolled, tr!("Glyphs and their hinting"));

    let preview = gtk::Picture::builder()
        .can_shrink(true)
        .content_fit(gtk::ContentFit::ScaleDown)
        .height_request(200)
        .width_request(300)
        .build();
    identify_named(&preview, ids::HINT_CHECK_PREVIEW, tr!("The glyph's pixels"));
    preview.update_property(&[Property::Description(&ids::hint_check_preview_caption(
        None,
    ))]);
    let caption = gtk::Label::builder()
        .xalign(0.0)
        .wrap(true)
        .max_width_chars(36)
        .css_classes(vec!["dim-label", "caption"])
        .build();
    identify(&caption, ids::HINT_CHECK_PREVIEW_CAPTION);
    caption.set_label(&ids::hint_check_preview_caption(None));
    let side = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(8)
        .build();
    side.append(&preview);
    side.append(&caption);
    let body = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(20)
        .build();
    body.append(&scrolled);
    body.append(&side);

    let close = gtk::Button::with_label(tr!("Close"));
    identify(&close, ids::HINT_CHECK_CLOSE);
    let summary = gtk::Label::builder()
        .xalign(0.0)
        .hexpand(true)
        .css_classes(vec!["dim-label"])
        .build();
    identify(&summary, ids::HINT_CHECK_SUMMARY);
    summary.set_label(&ids::hint_check_building());
    let buttons = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .build();
    buttons.append(&summary);
    buttons.append(&close);

    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(12)
        .margin_start(20)
        .margin_end(20)
        .margin_top(20)
        .margin_bottom(20)
        .build();
    content.append(&body);
    content.append(&buttons);

    let dialog = adw::Dialog::builder()
        // Always floating: a dialog presented as a bottom sheet loses its
        // accessible name, so a screen reader announces an unnamed dialog.
        .presentation_mode(adw::DialogPresentationMode::Floating)
        .title(tr!("Hinting Check"))
        .content_width(820)
        .content_height(540)
        .build();
    identify(&dialog, ids::HINT_CHECK_SHEET);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&content));
    dialog.set_child(Some(&toolbar));

    let progress = Arc::new((AtomicUsize::new(0), AtomicUsize::new(0)));
    let told = progress.clone();
    let task = BackgroundTask::start(move |cancelled| {
        loveletter_compile::hinting::check(&font, &source, cancelled, &|done, total| {
            told.0.store(done, Ordering::Relaxed);
            told.1.store(total, Ordering::Relaxed);
        })
    });
    let view = Rc::new(View {
        list,
        summary,
        preview,
        caption,
        task: RefCell::new(Some(task)),
        progress,
        done: RefCell::new(None),
        shell: Rc::downgrade(&shell),
    });
    let polled = Rc::downgrade(&view);
    gtk::glib::timeout_add_local(std::time::Duration::from_millis(100), move || match polled
        .upgrade()
    {
        Some(view) if view.poll() => gtk::glib::ControlFlow::Continue,
        _ => gtk::glib::ControlFlow::Break,
    });

    let dialog_for_close = dialog.clone();
    close.connect_clicked(move |_| {
        dialog_for_close.close();
    });
    // The dialog owns the view; closing the dialog cancels the check.
    let held = RefCell::new(Some(view));
    dialog.connect_closed(move |_| {
        if let Some(view) = held.borrow_mut().take()
            && let Some(task) = view.task.borrow_mut().take()
        {
            task.cancel();
        }
    });

    crate::app::present_named(&dialog, &shell.window);
}
