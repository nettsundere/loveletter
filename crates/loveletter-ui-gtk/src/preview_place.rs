//! Where the main window's preview stands. While the preview sets a line,
//! it is the strip under the preview's row, above the glyphs. While it sets
//! a column (the Vertical box), it stands in a pane at the window's right
//! edge, as tall as the window, and the rows and the glyphs keep the room on
//! the left. The window's content is a `GtkPaned`, so a person can drag the
//! pane's divider. The app keeps the width that the person leaves the pane
//! at in the settings file. Until the person drags it, the pane is as wide
//! as its column needs.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk::prelude::*;
use gtk4 as gtk;
use loveletter_font::Settings;
use loveletter_render::Scene;
use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;

use crate::identifier::identify;

/// How tall the strip is while the preview sets a line.
pub const LINE_HEIGHT: i32 = 96;
/// The room between the window's edge and the controls in it.
const MARGIN: i32 = 16;
/// The room between two controls.
const GAP: i32 = 8;
/// Room for the caption under the column: two lines of small text and the
/// gap above them.
const CAPTION_ROOM: i32 = 40;

/// Where `show_column` puts the divider: further right than any window is
/// wide. GTK moves the divider back into the window when it lays the window
/// out, so a divider that still stands here has not been laid out.
const PAST_THE_EDGE: i32 = i32::MAX;

/// The pane's width, as the app last knew it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kept {
    /// The app has just placed the pane, and asked GTK for its width as
    /// the pane's smallest. GTK widens the window when the left part and
    /// that width do not both fit. The first look after GTK has laid the
    /// window out lets the pane be narrower again, for a drag.
    Placed,
    /// GTK may not have given the pane its width yet. The next look takes
    /// the width as it is.
    Settling,
    /// The width that the app placed or saved. A different width on a later
    /// look means that the person moved the divider.
    Width(u32),
}

/// The pane and the preview that moves between the two places.
#[derive(Debug)]
pub struct PreviewPlace {
    paned: gtk::Paned,
    /// The left part: the rows, the glyphs and the status line.
    main: gtk::Box,
    /// The rows that the strip follows in the left part.
    rows: gtk::Box,
    /// The pane at the right edge, shown only while the preview sets a column.
    pane: gtk::Box,
    preview: gtk::DrawingArea,
    scene: Rc<RefCell<Option<Scene>>>,
    column: Cell<bool>,
    kept: Cell<Kept>,
}

impl PreviewPlace {
    /// Put `main` on the left of a paned and `caption` into the pane on its
    /// right. `main` holds `rows`, then `preview` as the strip, then the
    /// rest. `scene` is what the preview draws.
    pub fn new(
        main: &gtk::Box,
        rows: &gtk::Box,
        preview: &gtk::DrawingArea,
        caption: &gtk::Label,
        scene: Rc<RefCell<Option<Scene>>>,
    ) -> Self {
        let pane = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(GAP)
            .accessible_role(gtk::AccessibleRole::Group)
            .visible(false)
            .build();
        pane.set_size_request(ids::PREVIEW_PANE_MIN_WIDTH as i32, -1);
        identify(&pane, ids::PREVIEW_PANE);
        crate::captions::caption(&pane, crate::captions::Place::Name, || {
            tr!("Vertical preview")
        });
        // The caption wraps in a narrow pane rather than widen it.
        caption.set_wrap(true);
        caption.set_wrap_mode(gtk::pango::WrapMode::WordChar);
        caption.set_margin_start(GAP);
        caption.set_margin_end(GAP);
        caption.set_margin_bottom(MARGIN);
        if let Some(parent) = caption.parent().and_downcast::<gtk::Box>() {
            parent.remove(caption);
        }
        pane.append(caption);
        let paned = gtk::Paned::builder()
            .orientation(gtk::Orientation::Horizontal)
            .start_child(main)
            .end_child(&pane)
            .resize_start_child(true)
            .resize_end_child(false)
            .shrink_start_child(false)
            .shrink_end_child(false)
            .build();
        let place = Self {
            paned,
            main: main.clone(),
            rows: rows.clone(),
            pane,
            preview: preview.clone(),
            scene,
            column: Cell::new(false),
            kept: Cell::new(Kept::Settling),
        };
        place.fit_line();
        place
    }

    /// The window's content: the left part and the pane.
    pub fn widget(&self) -> &gtk::Paned {
        &self.paned
    }

    /// Show the preview as a column in the pane (`true`) or as a line in the
    /// strip (`false`). Nothing moves when it is already there.
    pub fn show_column(&self, column: bool) {
        if self.column.replace(column) == column {
            return;
        }
        if column {
            self.main.remove(&self.preview);
            self.fit_column();
            self.pane.prepend(&self.preview);
            // The pane asks for its width as its smallest, and the divider
            // goes as far right as that allows. So the pane gets exactly that
            // width, and GTK widens the window when it has to.
            let width = self.pane_width().min(ids::PREVIEW_PANE_MAX_WIDTH as i32);
            self.pane.set_size_request(width, -1);
            self.pane.set_visible(true);
            self.paned.set_position(PAST_THE_EDGE);
            self.kept.set(Kept::Placed);
        } else {
            self.pane.remove(&self.preview);
            self.pane.set_visible(false);
            self.fit_line();
            self.main
                .insert_child_after(&self.preview, Some(&self.rows));
        }
    }

    /// Keep the width that the person moved the pane's divider to. Called
    /// on every tick: a drag sends nothing that says when it ends, and one
    /// write after it is enough.
    pub fn keep_dragged_width(&self) {
        if !self.column.get() || !self.pane.is_mapped() {
            return;
        }
        let width = u32::try_from(self.pane.width()).unwrap_or(0);
        match self.kept.get() {
            // The divider still stands where `show_column` put it, past the
            // window's edge: GTK has not laid the window out yet, and moves
            // the divider into the window when it does. The pane keeps its
            // width as its smallest until then. A tick that came between
            // the tick of the box and the layout used to lower the smallest
            // width first, and GTK then gave the pane only that.
            Kept::Placed if self.paned.position() == PAST_THE_EDGE => {}
            Kept::Placed => {
                self.pane
                    .set_size_request(ids::PREVIEW_PANE_MIN_WIDTH as i32, -1);
                self.kept.set(Kept::Settling);
            }
            Kept::Width(kept) if kept == width => {}
            Kept::Settling => self.kept.set(Kept::Width(width)),
            Kept::Width(_) => {
                self.kept.set(Kept::Width(width));
                // The width is a convenience. A settings file that cannot be
                // written costs only the next session's fit.
                let _ = Settings::update(|s| s.preview_pane_width = Some(width));
            }
        }
    }

    /// A strip as wide as the left part and a line tall.
    fn fit_line(&self) {
        let preview = &self.preview;
        preview.set_content_height(LINE_HEIGHT);
        preview.set_vexpand(false);
        preview.set_hexpand(true);
        preview.set_margin_start(MARGIN);
        preview.set_margin_end(MARGIN);
        preview.set_margin_top(GAP);
    }

    /// As tall as the pane, over the caption.
    fn fit_column(&self) {
        let preview = &self.preview;
        preview.set_content_height(LINE_HEIGHT);
        preview.set_vexpand(true);
        preview.set_hexpand(true);
        preview.set_margin_start(GAP);
        preview.set_margin_end(GAP);
        preview.set_margin_top(MARGIN);
    }

    /// The width that the person left the pane at, or else the width that
    /// draws the column as tall as the pane.
    fn pane_width(&self) -> i32 {
        if let Some(kept) = Settings::load().preview_pane_width {
            return i32::try_from(kept)
                .unwrap_or(i32::MAX)
                .max(ids::PREVIEW_PANE_MIN_WIDTH as i32);
        }
        let height = f64::from(self.paned.height() - MARGIN - CAPTION_ROOM);
        let (ink_width, ink_height) = self
            .scene
            .borrow()
            .as_ref()
            .map(|scene| {
                let ink = loveletter_render::ink_frame(scene);
                (ink.width(), ink.height())
            })
            .unwrap_or((0.0, 0.0));
        let padding = crate::draw::PADDING + f64::from(GAP);
        ids::column_pane_width(ink_width, ink_height, height, padding).round() as i32
    }
}
