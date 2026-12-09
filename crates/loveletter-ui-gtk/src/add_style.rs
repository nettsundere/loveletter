//! The "Add Style" dialog. It asks for a name, the style's place on the
//! family's axes, the style that it starts from, and whether it is drawn at
//! its weight. These are the same inputs that `loveletter font add-style`
//! takes. When the place is empty, the dialog works it out from the name, as
//! the CLI does. An unticked check box means `--weight keep`.

use loveletter_font::{BackgroundTask, Polled};
use loveletter_ui_text::{tr, trf};
use std::cell::RefCell;
use std::rc::Rc;

use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;
use loveletter_ui_ids as ids;

use crate::app::{Shell, plain_error};
use crate::identifier::{identify, identify_named};

pub fn show(shell: Rc<Shell>) {
    let Some((path, styles, current)) = shell.family_now() else {
        shell.set_status(tr!("Open or create a font to add a style to it."));
        return;
    };
    let form = gtk::Grid::builder()
        .row_spacing(12)
        .column_spacing(8)
        .margin_start(20)
        .margin_end(20)
        .margin_top(20)
        .margin_bottom(20)
        .build();
    let name = entry(&form, 0, tr!("Name:"), ids::ADD_STYLE_NAME, "Bold");
    let location = entry(
        &form,
        1,
        tr!("Place:"),
        ids::ADD_STYLE_LOCATION,
        tr!("Weight=700, Italic=1 — empty reads it off the name"),
    );
    let caption = gtk::Label::builder()
        .label(tr!("Start from:"))
        .xalign(1.0)
        .build();
    let refs: Vec<&str> = styles.iter().map(String::as_str).collect();
    let from = gtk::DropDown::from_strings(&refs);
    if let Some(index) = styles.iter().position(|s| *s == current) {
        from.set_selected(index as u32);
    }
    identify(&from, ids::ADD_STYLE_FROM);
    form.attach(&caption, 0, 2, 1, 1);
    form.attach(&from, 1, 2, 2, 1);

    let at_weight = gtk::CheckButton::builder()
        .label(tr!("Draw at its weight"))
        .active(true)
        .tooltip_text(tr!(
            "Draws the new style at the weight its place says (Bold is 700): a wider pen, narrow letters keep their counters open, outlines no pen draws grow, and every glyph is spaced again. One undo step in the new style. Off: the drawing is copied as it is."
        ))
        .build();
    identify(&at_weight, ids::ADD_STYLE_AT_WEIGHT);
    form.attach(&at_weight, 1, 3, 2, 1);

    let error = gtk::Label::builder()
        .label("")
        .wrap(true)
        .xalign(0.0)
        .css_classes(vec!["error"])
        .build();
    identify(&error, ids::ADD_STYLE_ERROR);
    form.attach(&error, 1, 4, 2, 1);

    let cancel = button(tr!("Cancel"), ids::ADD_STYLE_CANCEL);
    let add = button(tr!("Add"), ids::ADD_STYLE_APPLY);
    add.add_css_class("suggested-action");
    let buttons = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .halign(gtk::Align::End)
        .build();
    buttons.append(&cancel);
    buttons.append(&add);
    form.attach(&buttons, 0, 5, 3, 1);

    let dialog = adw::Dialog::builder()
        // Always floating: a dialog shown as a bottom sheet loses its
        // accessible name, and a screen reader then announces an unnamed
        // dialog.
        .presentation_mode(adw::DialogPresentationMode::Floating)
        .title(tr!("Add Style"))
        .content_width(460)
        .build();
    identify(&dialog, ids::ADD_STYLE_SHEET);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&form));
    dialog.set_child(Some(&toolbar));
    dialog.set_default_widget(Some(&add));
    dialog.set_focus(Some(&name));

    // The style is added (and drawn at its weight) off the main thread. The
    // dialog says so, Add waits, and Cancel stops the work. A timer tick
    // collects the result.
    type Task = BackgroundTask<loveletter_font::Result<Option<loveletter_format::AddedStyle>>>;
    let task: Rc<RefCell<Option<Task>>> = Rc::new(RefCell::new(None));

    let dialog_for_cancel = dialog.clone();
    let task_for_cancel = task.clone();
    let error_for_cancel = error.clone();
    let add_for_cancel = add.clone();
    cancel.connect_clicked(move |_| {
        if let Some(running) = task_for_cancel.borrow_mut().take() {
            running.cancel();
            say(
                &error_for_cancel,
                tr!("Adding the style was cancelled"),
                false,
            );
            add_for_cancel.set_sensitive(true);
            return;
        }
        dialog_for_cancel.close();
    });

    let dialog_for_add = dialog.clone();
    let shell_for_add = shell.clone();
    add.connect_clicked(move |button| {
        if task.borrow().is_some() {
            return;
        }
        let style = name.text().trim().to_owned();
        let place = location.text().to_string();
        let located = if place.trim().is_empty() {
            Ok(loveletter_format::suggested_style_location(&style))
        } else {
            loveletter_format::parse_style_location(&place)
        };
        let located = match located {
            Ok(located) => located,
            Err(e) => {
                say(
                    &error,
                    &plain_error(tr!("Could not add the style"), &e),
                    true,
                );
                return;
            }
        };
        let start = styles.get(from.selected() as usize).cloned();
        let weight = if at_weight.is_active() {
            loveletter_format::StyleWeight::FromPlace
        } else {
            loveletter_format::StyleWeight::Keep
        };
        let progress = match weight {
            loveletter_format::StyleWeight::Keep => {
                trf!("Adding the style {}\u{2026}", style)
            }
            _ => trf!("Drawing the style {} at its weight\u{2026}", style),
        };
        let family = path.clone();
        *task.borrow_mut() = Some(BackgroundTask::start(move |cancelled| {
            loveletter_format::add_style_at_weight(
                &family,
                &style,
                &located,
                start.as_deref(),
                weight,
                crate::app::ACTOR,
                cancelled,
            )
        }));
        say(&error, &progress, false);
        button.set_sensitive(false);
        let (task, error, button) = (task.clone(), error.clone(), button.clone());
        let (dialog, shell, path) = (dialog_for_add.clone(), shell_for_add.clone(), path.clone());
        gtk::glib::timeout_add_local(std::time::Duration::from_millis(50), move || {
            let polled = match task.borrow().as_ref() {
                Some(running) => running.poll(),
                // Cancelled: the Cancel button has already said so.
                None => return gtk::glib::ControlFlow::Break,
            };
            let outcome = match polled {
                Polled::Running => return gtk::glib::ControlFlow::Continue,
                Polled::Done(outcome) => outcome,
                Polled::Stopped => Ok(None),
            };
            task.borrow_mut().take();
            button.set_sensitive(true);
            match outcome {
                Ok(Some(added)) => {
                    dialog.close();
                    shell.show_added_style(&path, &added.added.name, added.weight.map(|w| w.to));
                }
                Ok(None) => say(&error, tr!("Adding the style was cancelled"), false),
                Err(e) => say(
                    &error,
                    &plain_error(tr!("Could not add the style"), &e),
                    true,
                ),
            }
            gtk::glib::ControlFlow::Break
        });
    });

    crate::app::present_named(&dialog, &shell.window);
}

/// A labelled, empty entry on one row of the form, with a placeholder.
fn entry(form: &gtk::Grid, index: i32, label: &str, id: &str, placeholder: &str) -> gtk::Entry {
    let caption = gtk::Label::builder().label(label).xalign(1.0).build();
    let entry = gtk::Entry::builder()
        .placeholder_text(placeholder)
        .hexpand(true)
        .activates_default(true)
        .build();
    identify_named(&entry, id, label);
    form.attach(&caption, 0, index, 1, 1);
    form.attach(&entry, 1, index, 2, 1);
    entry
}

fn button(title: &str, id: &str) -> gtk::Button {
    let button = gtk::Button::builder().label(title).build();
    identify(&button, id);
    button
}

/// Say what the dialog is doing, or why Add was refused, under the form.
fn say(label: &gtk::Label, text: &str, error: bool) {
    if error {
        label.add_css_class("error");
    } else {
        label.remove_css_class("error");
    }
    label.set_label(text);
}
