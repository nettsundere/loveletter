//! The interpolation sliders: one per axis, beside the preview. Dragging a
//! slider calls the callback handed to `new`, so the shell can re-layout the
//! preview at the new location; `location` reads the sliders back.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

use gtk4 as gtk;
use gtk4::prelude::*;
use loveletter_font::Axis;
use loveletter_ui_ids as ids;

use crate::identifier::{identify, identify_named};

/// One slider per axis, in a vertical box that fits into the preview strip.
/// A change to any slider calls `on_change`; `location` reads the values.
pub struct AxisSliders {
    container: gtk::Box,
    rows: RefCell<Vec<(String, gtk::Scale)>>,
    /// The widget name of one axis's slider, made from the axis name. The
    /// preview strip and the editor each name their own sliders.
    axis_id: fn(&str) -> String,
    on_change: Rc<dyn Fn(&AxisSliders)>,
    /// True once the person has dragged a slider. Until then, the sliders
    /// only show the axes and must not override the master picker.
    touched: Rc<Cell<bool>>,
}

// The callback is a closure, which is not `Debug`, so the derive would fail.
impl std::fmt::Debug for AxisSliders {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AxisSliders")
            .field("container", &self.container)
            .field("rows", &self.rows)
            .finish_non_exhaustive()
    }
}

// `app::build_ui`, which owns the window layout, wires these into the
// preview strip. Until then, the compiler sees the shell-side entry points
// as unused.
#[allow(dead_code)]
impl AxisSliders {
    /// The preview strip's sliders: an empty strip, ready for `rebuild`.
    /// `on_change` runs whenever a slider moves.
    pub fn new<F: Fn() + 'static>(on_change: F) -> Rc<Self> {
        Self::new_named(ids::PREVIEW_AXES, ids::preview_axis, move |_| on_change())
    }

    /// The same strip under another name: `container_id` for the strip and
    /// `axis_id` for each slider, so that the editor's sliders can be told
    /// apart from the preview's.
    pub fn new_named<F: Fn(&AxisSliders) + 'static>(
        container_id: &str,
        axis_id: fn(&str) -> String,
        on_change: F,
    ) -> Rc<Self> {
        let container = gtk::Box::new(gtk::Orientation::Vertical, 4);
        identify(&container, container_id);
        Rc::new(AxisSliders {
            container,
            rows: RefCell::new(Vec::new()),
            axis_id,
            on_change: Rc::new(on_change),
            touched: Rc::new(Cell::new(false)),
        })
    }

    /// Whether the person has dragged a slider.
    pub fn touched(&self) -> bool {
        self.touched.get()
    }

    /// The box to add to the preview strip.
    pub fn widget(&self) -> gtk::Box {
        self.container.clone()
    }

    /// One slider per axis, replacing whatever is there. An axis that is
    /// still there keeps its value; a new axis starts at its default.
    pub fn rebuild(self: &Rc<Self>, axes: &[Axis]) {
        let mut rows = self.rows.borrow_mut();
        let kept: BTreeMap<String, f64> = rows
            .iter()
            .map(|(name, scale)| (name.clone(), scale.value()))
            .collect();
        // Each scale sits in a row box of its own; clear the rows themselves.
        while let Some(row) = self.container.first_child() {
            self.container.remove(&row);
        }
        rows.clear();
        for axis in axes {
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            let label = gtk::Label::new(Some(&axis.name));
            label.set_xalign(0.0);
            label.set_width_chars(9);
            let scale = gtk::Scale::with_range(
                gtk::Orientation::Horizontal,
                axis.minimum,
                axis.maximum,
                1.0,
            );
            scale.set_hexpand(true);
            scale.set_value(kept.get(&axis.name).copied().unwrap_or(axis.default));
            // The slider is named by its axis, as the label beside it says.
            identify_named(&scale, &(self.axis_id)(&axis.name), &axis.name);
            let on_change = self.on_change.clone();
            let touched = self.touched.clone();
            let strip = Rc::downgrade(self);
            scale.connect_value_changed(move |_| {
                touched.set(true);
                if let Some(strip) = strip.upgrade() {
                    on_change(&strip);
                }
            });
            row.append(&label);
            row.append(&scale);
            self.container.append(&row);
            rows.push((axis.name.clone(), scale));
        }
    }

    /// The location that the sliders show, axis by axis.
    pub fn location(&self) -> BTreeMap<String, f64> {
        self.rows
            .borrow()
            .iter()
            .map(|(name, scale)| (name.clone(), scale.value()))
            .collect()
    }
}
