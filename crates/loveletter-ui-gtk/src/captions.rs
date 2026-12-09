//! Captions that change with the language while the app runs. When a
//! long-lived widget is built, it registers how to set its caption. A change
//! of language runs every registration again, so no code has to track which
//! widgets show text. Short-lived dialogs are built new in the current
//! language and need no registration.

use std::cell::RefCell;

use gtk::glib;
use gtk::prelude::*;
use gtk4 as gtk;

/// Where a widget shows its caption.
#[derive(Debug, Clone, Copy)]
pub enum Place {
    ButtonLabel,
    Placeholder,
    Tooltip,
    /// The name that a screen reader reads, for a control that shows no
    /// text of its own.
    Name,
}

type Entry = (glib::WeakRef<gtk::Widget>, Place, fn() -> &'static str);

thread_local! {
    static CAPTIONED: RefCell<Vec<Entry>> = const { RefCell::new(Vec::new()) };
}

/// Caption `widget` now, and again whenever the language changes.
pub fn caption(widget: &impl IsA<gtk::Widget>, place: Place, text: fn() -> &'static str) {
    let widget = widget.upcast_ref::<gtk::Widget>();
    apply(widget, place, text());
    CAPTIONED.with(|all| all.borrow_mut().push((widget.downgrade(), place, text)));
}

/// Caption every registered widget in the current language, and drop the
/// registrations of widgets that no longer exist.
pub fn recaption_all() {
    CAPTIONED.with(|all| {
        all.borrow_mut()
            .retain(|(weak, place, text)| match weak.upgrade() {
                Some(widget) => {
                    apply(&widget, *place, text());
                    true
                }
                None => false,
            });
    });
}

fn apply(widget: &gtk::Widget, place: Place, text: &str) {
    match place {
        Place::ButtonLabel => {
            if let Some(button) = widget.downcast_ref::<gtk::Button>() {
                button.set_label(text);
            } else if let Some(check) = widget.downcast_ref::<gtk::CheckButton>() {
                check.set_label(Some(text));
            }
        }
        Place::Placeholder => {
            if let Some(entry) = widget.downcast_ref::<gtk::Entry>() {
                entry.set_placeholder_text(Some(text));
            }
        }
        Place::Tooltip => widget.set_tooltip_text(Some(text)),
        Place::Name => widget.update_property(&[gtk::accessible::Property::Label(text)]),
    }
}
