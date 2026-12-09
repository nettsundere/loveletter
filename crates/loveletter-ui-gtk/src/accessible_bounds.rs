//! Where GTK tells assistive technology that each control sits: the box
//! that the control is drawn in.
//!
//! GTK tells a screen reader (and anything else reading AT-SPI) where a
//! control is as an offset from its parent, and adds the offsets up the
//! tree. GTK 4.14.5, the GTK of Ubuntu 24.04, gives the offset of where the
//! control's content starts but the size of its whole box, so every control
//! with padding (an entry, a button, a check box) is reported shifted right
//! and down by its own padding, over the start of its neighbour. Later GTK
//! gives the box's own offset but still measures it from where the parent's
//! content starts, so a control inside a padded one is reported shifted
//! back by that padding. This module measures each control's offset from its
//! parent's box to its own box. The offsets then add up to the box that the
//! control is drawn in, on every GTK. GTK reports a control without padding,
//! inside parents without padding, exactly where it did before.

use std::ffi::c_int;

use gtk4 as gtk;

use gtk::glib;
use gtk::glib::translate::{FromGlibPtrBorrow, IntoGlib};
use gtk::prelude::*;

/// Make GTK tell assistive technology the boxes that the controls are drawn
/// in. Call it once, before the first window is built: a widget class that is
/// set up before this call keeps GTK's own bounds.
pub fn report_drawn_boxes() {
    // SAFETY: `g_type_class_ref` on GtkWidget's registered type returns its
    // class, kept alive by the reference taken here and never released.
    // GtkWidget implements GtkAccessible, so `g_type_interface_peek` returns
    // its interface table, a `GtkAccessibleInterface` whose `get_bounds`
    // slot every widget class that does not replace it shares. GTK calls
    // that slot only on the main thread, the one this runs on.
    unsafe {
        let class = glib::gobject_ffi::g_type_class_ref(gtk::Widget::static_type().into_glib());
        let table = glib::gobject_ffi::g_type_interface_peek(
            class,
            gtk::Accessible::static_type().into_glib(),
        )
        .cast::<gtk::ffi::GtkAccessibleInterface>();
        if let Some(table) = table.as_mut() {
            table.get_bounds = Some(drawn_box);
        }
    }
}

/// `widget`'s box as an offset from its parent's box, and its size, in
/// whole pixels; the offset rounded down and the size up, as GTK does.
fn offset_from_parent(widget: &gtk::Widget) -> (i32, i32, i32, i32) {
    let parent = widget.parent();
    let relative_to = parent.as_ref().unwrap_or(widget);
    let Some(own) = widget.compute_bounds(relative_to) else {
        return (0, 0, 0, 0);
    };
    // The parent's own box in its own coordinates starts before its
    // content by its border and padding. A window has no parent, so it is
    // measured from where its content starts, as GTK measures it.
    let (from_x, from_y) = parent
        .as_ref()
        .and_then(|p| p.compute_bounds(p))
        .map_or((0.0, 0.0), |b| (b.x(), b.y()));
    let x = (own.x() - from_x).floor();
    let y = (own.y() - from_y).floor();
    let right = (own.x() - from_x + own.width()).ceil();
    let bottom = (own.y() - from_y + own.height()).ceil();
    (x as i32, y as i32, (right - x) as i32, (bottom - y) as i32)
}

/// GtkAccessible's `get_bounds` for every widget.
unsafe extern "C" fn drawn_box(
    accessible: *mut gtk::ffi::GtkAccessible,
    x: *mut c_int,
    y: *mut c_int,
    width: *mut c_int,
    height: *mut c_int,
) -> glib::ffi::gboolean {
    // SAFETY: GTK calls this slot of GtkWidget's interface table only for
    // a live widget, with four places to write to.
    let widget = unsafe { gtk::Widget::from_glib_borrow(accessible.cast::<gtk::ffi::GtkWidget>()) };
    if !widget.is_realized() {
        return glib::ffi::GFALSE;
    }
    let (bx, by, bw, bh) = offset_from_parent(&widget);
    // SAFETY: as above, the four pointers are GTK's own places to write to.
    unsafe {
        *x = bx;
        *y = by;
        *width = bw;
        *height = bh;
    }
    glib::ffi::GTRUE
}
