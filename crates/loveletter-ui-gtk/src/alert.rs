//! Native alerts: a message that must not be missed, or a question that
//! needs an answer. Each appears as the platform's own alert dialog, over
//! the window that it is about. Return gives the default answer and Escape
//! the closing one, as in every GNOME alert.

use gtk::accessible::Property;
use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;

use crate::identifier::identify;

/// One answer: its response id, its caption and the identifier of its
/// button.
pub struct Answer<'a> {
    pub id: &'a str,
    pub caption: &'a str,
    /// The identifier that the blackbox driver finds its button by.
    pub name: &'a str,
}

/// The text of an alert and the answers that it offers.
pub struct Alert<'a> {
    /// The identifier that the blackbox driver finds the alert by.
    pub id: &'a str,
    pub title: &'a str,
    pub detail: &'a str,
    pub answers: &'a [Answer<'a>],
    /// The answer that Return picks.
    pub default: &'a str,
    /// The answer that Escape picks.
    pub close: &'a str,
    /// The answer that discards something, drawn as destructive.
    pub destructive: Option<&'a str>,
}

/// Show an alert over `parent` and call `answer` with the id of the answer
/// chosen.
pub fn show(parent: &impl IsA<gtk::Widget>, alert: &Alert<'_>, answer: impl Fn(&str) + 'static) {
    let dialog = adw::AlertDialog::new(Some(alert.title), Some(alert.detail));
    for a in alert.answers {
        dialog.add_response(a.id, a.caption);
    }
    if let Some(d) = alert.destructive {
        dialog.set_response_appearance(d, adw::ResponseAppearance::Destructive);
    }
    dialog.set_default_response(Some(alert.default));
    dialog.set_close_response(alert.close);
    dialog.connect_response(None, move |_, response| answer(response));
    // The alert carries its identifier, and a screen reader names it by its
    // title and its buttons by their captions. An alert builds its response
    // buttons when it is shown, so each button gets its identifier once the
    // alert is on screen. This happens on map, because an alert raised while
    // the window is still opening builds its content later (for example, a
    // font that cannot be opened at launch).
    identify(&dialog, alert.id);
    dialog
        .upcast_ref::<gtk::Widget>()
        .update_property(&[Property::Label(alert.title)]);
    let names: Vec<(String, String)> = alert
        .answers
        .iter()
        .map(|a| (a.caption.to_owned(), a.name.to_owned()))
        .collect();
    dialog.connect_map(move |d| identify_buttons(d.upcast_ref(), &names));
    dialog.present(Some(parent));
}

/// Give each button the identifier of the answer whose caption it shows.
fn identify_buttons(widget: &gtk::Widget, answers: &[(String, String)]) {
    let mut child = widget.first_child();
    while let Some(w) = child {
        if let Some(button) = w.downcast_ref::<gtk::Button>()
            && let Some(text) = caption_of(button)
            && let Some((_, name)) = answers.iter().find(|(caption, _)| *caption == text)
        {
            identify(button, name);
        }
        identify_buttons(&w, answers);
        child = w.next_sibling();
    }
}

/// A button's caption: its label, or the text of the label widget inside it
/// (libadwaita builds its response buttons that way).
fn caption_of(button: &gtk::Button) -> Option<String> {
    if let Some(label) = button.label() {
        return Some(label.to_string());
    }
    let mut child = button.first_child();
    while let Some(w) = child {
        if let Some(label) = w.downcast_ref::<gtk::Label>() {
            return Some(label.label().to_string());
        }
        child = w.first_child().or_else(|| w.next_sibling());
    }
    None
}
