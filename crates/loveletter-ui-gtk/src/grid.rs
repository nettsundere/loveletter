//! One cell of the specimen grid: the glyph shape drawn from the shared
//! `Scene`, with its name and status underneath.
//!
//! The name label carries the identifier `glyph-cell-<name>` and
//! `<name> <status>` as its text. The shape carries the identifier
//! `glyph-cell-<name>-view` and `outline:<sha>` as its description, so a
//! blackbox test can prove which outline was drawn without looking at
//! pixels.

use gtk::accessible::Property;
use gtk::prelude::*;
use gtk4 as gtk;
use loveletter_render::Scene;
use loveletter_ui_ids as ids;
use loveletter_ui_text::{tr, trf};

use crate::draw::{Palette, draw_scene};
use crate::identifier::{identify, identify_named};

pub const CELL_WIDTH: i32 = 124;
pub const CELL_HEIGHT: i32 = 102;

/// What a cell shows. The grid builds it from the font once per refresh.
#[derive(Debug, Clone)]
pub struct CellContent {
    pub name: String,
    pub text: String,
    pub placeholder: bool,
    pub scene: Scene,
    pub outline_sha: String,
    /// The badge on the cell, when it has one: its identifier, its text
    /// (an alternate's feature tag, a regional form's locale, the locales
    /// a base has forms for) and what a screen reader announces for it, as
    /// `loveletter_ui_ids::glyph_cell_badge` returns them.
    pub badge: Option<(String, String, String)>,
}

/// An empty cell, for the grid to fill with [`fill_cell`] when it shows a
/// glyph there. The grid makes cells only for the rows on screen and reuses
/// them as it scrolls, so a font of twenty thousand glyphs keeps a few dozen
/// cells, not twenty thousand.
pub fn empty_cell() -> gtk::Box {
    let view = gtk::DrawingArea::builder()
        .content_width(CELL_WIDTH)
        .content_height(CELL_HEIGHT)
        .accessible_role(gtk::AccessibleRole::Img)
        .build();
    // An alternate's feature tag, small in the top corner of the shape.
    let badge = gtk::Label::builder()
        .halign(gtk::Align::End)
        .valign(gtk::Align::Start)
        .margin_end(4)
        .margin_top(2)
        .css_classes(vec!["caption", "dim-label"])
        .visible(false)
        .build();
    let shape = gtk::Overlay::new();
    shape.set_child(Some(&view));
    shape.add_overlay(&badge);
    let label = gtk::Label::builder()
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .max_width_chars(18)
        .css_classes(vec!["caption"])
        .build();
    let cell = gtk::Box::new(gtk::Orientation::Vertical, 2);
    cell.set_margin_top(4);
    cell.set_margin_bottom(4);
    cell.set_margin_start(4);
    cell.set_margin_end(4);
    cell.append(&shape);
    cell.append(&label);
    cell
}

/// Show `content` in a cell that [`empty_cell`] made.
pub fn fill_cell(cell: &gtk::Box, content: &CellContent) {
    let Some(shape) = cell.first_child().and_downcast::<gtk::Overlay>() else {
        return;
    };
    let Some(label) = cell.last_child().and_downcast::<gtk::Label>() else {
        return;
    };
    let Some(view) = shape.child().and_downcast::<gtk::DrawingArea>() else {
        return;
    };
    // A cell is reused for another glyph as the grid scrolls, so it takes
    // its identifiers again each time it is filled.
    identify_named(
        &view,
        &ids::glyph_cell_view(&content.name),
        &trf!("Drawing of {}", content.name),
    );
    view.update_property(&[Property::Description(&ids::outline_value(
        &content.outline_sha,
    ))]);
    let scene = content.scene.clone();
    view.set_draw_func(move |area, cr, width, height| {
        let palette = Palette::from_widget(area);
        draw_scene(cr, &scene, f64::from(width), f64::from(height), &palette);
    });
    view.queue_draw();

    label.set_label(&content.text);
    if content.placeholder {
        label.add_css_class("dim-label");
    } else {
        label.remove_css_class("dim-label");
    }
    identify(&label, &ids::glyph_cell(&content.name));

    if let Some(badge) = shape.last_child().and_downcast::<gtk::Label>() {
        match &content.badge {
            Some((badge_id, text, description)) => {
                badge.set_label(text);
                identify(&badge, badge_id);
                badge.update_property(&[Property::Description(description)]);
                badge.set_visible(true);
            }
            None => badge.set_visible(false),
        }
    }
}

/// The name label of a cell that [`empty_cell`] made: its widget name is
/// `glyph-cell-<name>`.
pub fn cell_label(cell: &gtk::Widget) -> Option<gtk::Widget> {
    cell.last_child()
}

/// The right-click menu of the grid. It is one popover for the whole grid,
/// not one per cell: a font of twenty thousand glyphs would carry twenty
/// thousand. Copy Character and Copy Glyph Name are named buttons that the
/// blackbox driver can find. `show` opens the menu over the cell at a point.
/// The handlers copy what `show` last set and then close the menu, as any
/// menu closes after a choice.
#[derive(Debug)]
pub struct CellMenu {
    popover: gtk::Popover,
    /// The character and glyph name of the cell that the menu was opened on.
    target: std::rc::Rc<std::cell::RefCell<Option<(String, String)>>>,
}

impl CellMenu {
    pub fn new(grid: &impl IsA<gtk::Widget>) -> Self {
        let target: std::rc::Rc<std::cell::RefCell<Option<(String, String)>>> = Default::default();
        let popover = gtk::Popover::builder().has_arrow(false).build();
        let list = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let copy_character = copy_item(tr!("Copy Character"), ids::COPY_CHARACTER);
        let copy_name = copy_item(tr!("Copy Glyph Name"), ids::COPY_GLYPH_NAME);
        list.append(&copy_character);
        list.append(&copy_name);
        popover.set_child(Some(&list));
        popover.set_parent(grid);
        // The handlers hold the popover and the target, never the grid or a
        // cell. That way no reference cycle runs through a cell that a
        // refresh drops.
        for (button, which) in [(&copy_character, 0usize), (&copy_name, 1usize)] {
            let popover = popover.clone();
            let target = target.clone();
            button.connect_clicked(move |button| {
                if let Some(pair) = target.borrow().as_ref() {
                    let text = if which == 0 { &pair.0 } else { &pair.1 };
                    button.clipboard().set_text(text);
                }
                popover.popdown();
            });
        }
        Self { popover, target }
    }

    /// Open the menu over `(x, y)` in the grid's coordinates, for the cell
    /// that shows `character` and `name`.
    pub fn show(&self, x: f64, y: f64, character: String, name: String) {
        *self.target.borrow_mut() = Some((character, name));
        self.popover
            .set_pointing_to(Some(&gtk::gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
        self.popover.popup();
    }

    /// Detach the menu from the grid before the grid is destroyed, so that
    /// GTK does not warn about a popover whose parent was finalized under it.
    pub fn unparent(&self) {
        self.popover.unparent();
    }
}

/// A button of the grid's right-click menu, with the identifier that the
/// blackbox driver finds it by.
fn copy_item(title: &str, id: &str) -> gtk::Button {
    let button = gtk::Button::builder().label(title).hexpand(true).build();
    button.add_css_class("flat");
    identify(&button, id);
    button
}
