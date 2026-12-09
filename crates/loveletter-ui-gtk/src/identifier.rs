//! The identifier that the blackbox tests find a control by.
//!
//! AT-SPI keeps a field for it, `AccessibleId`, apart from the name and the
//! description that a screen reader reads aloud. Orca never reads it. GTK
//! fills the field from the widget's buildable id, from GTK 4.22 on.
//!
//! A widget gets a buildable id when a `GtkBuilder` holds it under that id.
//! So the shell gives each control to a builder of its own, and the widget
//! keeps the id after the builder is gone. The widget name holds the same
//! identifier, because the shell finds some of its own widgets by it.
//!
//! The name and the description stay words for people. A button, a check
//! box or a label is named by the text that it shows, and a window by its
//! title. A control that shows no text of its own (an entry, a canvas, a
//! list) is named by its caption, through `identify_named`.

use gtk4 as gtk;

use gtk::accessible::Property;
use gtk::prelude::*;

/// Give `widget` the identifier `id` that the blackbox tests find it by.
pub fn identify(widget: &impl IsA<gtk::Widget>, id: &str) {
    widget.set_widget_name(id);
    gtk::Builder::new().expose_object(id, widget.upcast_ref::<gtk::Widget>());
}

/// Give `widget` the identifier `id`, and `name` as the name that a screen
/// reader reads for it. `name` is a caption for people, in their language:
/// often the caption shown beside the field. That caption ends in a colon,
/// and the name read aloud does not.
pub fn identify_named(widget: &impl IsA<gtk::Widget>, id: &str, name: &str) {
    identify(widget, id);
    widget
        .upcast_ref::<gtk::Widget>()
        .update_property(&[Property::Label(name.trim_end_matches([':', '：']))]);
}

/// Give a scrolling pane the name that a screen reader reads for it. GTK
/// gives the keyboard focus to the pane itself when nothing that it holds
/// takes it (a list with no rows yet, a picture, a text), so that the arrow
/// keys scroll it. The pane is then a stop of the Tab key, and without this
/// it is one that says nothing. A pane's own role takes no name, so the
/// pane becomes a group.
pub fn name_pane(pane: &gtk::ScrolledWindow, name: &str) {
    pane.set_accessible_role(gtk::AccessibleRole::Group);
    pane.update_property(&[Property::Label(name.trim_end_matches([':', '：']))]);
}

/// Give a libadwaita row the identifier `id`, the name and the description
/// that a screen reader reads for it. libadwaita names a row by its title and
/// describes it by its subtitle, which hides the name and the description
/// that the app sets; the row's relations to those labels are cut, so that
/// the words here are the ones a person hears.
pub fn identify_row(widget: &impl IsA<gtk::Widget>, id: &str, name: &str, description: &str) {
    identify(widget, id);
    let row = widget.upcast_ref::<gtk::Widget>();
    row.reset_relation(gtk::AccessibleRelation::LabelledBy);
    row.reset_relation(gtk::AccessibleRelation::DescribedBy);
    row.update_property(&[
        Property::Label(name.trim_end_matches([':', '：'])),
        Property::Description(description),
    ]);
}
