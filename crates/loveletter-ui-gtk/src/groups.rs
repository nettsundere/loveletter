//! The "Kerning Groups" dialog (☰ > Kerning Groups…): choose a group or start
//! one, and see and edit its members. Set makes the op that `loveletter
//! group set` makes; a group with no members is deleted. The groups listed
//! are the ones that `group list` lists.

use std::rc::Rc;

use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;
use loveletter_font::Op;
use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;

use crate::app::Shell;
use crate::identifier::{identify, identify_named};

pub fn show(shell: Rc<Shell>) {
    let Some(groups) = shell.with_font(|font| font.groups.clone()) else {
        shell.set_status(tr!("Open or create a font first."));
        return;
    };
    let names: Vec<String> = groups.keys().cloned().collect();
    let grid = gtk::Grid::builder()
        .row_spacing(10)
        .column_spacing(8)
        .margin_start(20)
        .margin_end(20)
        .margin_top(20)
        .margin_bottom(20)
        .build();
    let caption = |text: &str| gtk::Label::builder().label(text).xalign(1.0).build();

    let mut choices = vec![tr!("New group").to_string()];
    choices.extend(names.iter().cloned());
    let choice_refs: Vec<&str> = choices.iter().map(String::as_str).collect();
    let group = gtk::DropDown::from_strings(&choice_refs);
    group.set_hexpand(true);
    identify(&group, ids::GROUPS_GROUP);
    grid.attach(&caption(tr!("Group:")), 0, 0, 1, 1);
    grid.attach(&group, 1, 0, 1, 1);

    let name = gtk::Entry::builder()
        .hexpand(true)
        .placeholder_text("public.kern1.O")
        .build();
    identify_named(&name, ids::GROUPS_NAME, tr!("Name:"));
    grid.attach(&caption(tr!("Name:")), 0, 1, 1, 1);
    grid.attach(&name, 1, 1, 1, 1);

    let members = gtk::Entry::builder()
        .hexpand(true)
        .activates_default(true)
        .tooltip_text(tr!(
            "The glyphs of the group, separated by spaces; none deletes the group"
        ))
        .build();
    identify_named(&members, ids::GROUPS_MEMBERS, tr!("Members:"));
    grid.attach(&caption(tr!("Members:")), 0, 2, 1, 1);
    grid.attach(&members, 1, 2, 1, 1);

    let error = gtk::Label::builder()
        .label("")
        .wrap(true)
        .xalign(0.0)
        .css_classes(vec!["error"])
        .build();
    identify(&error, ids::GROUPS_ERROR);
    grid.attach(&error, 1, 3, 1, 1);

    let cancel = gtk::Button::with_label(tr!("Cancel"));
    identify(&cancel, ids::GROUPS_CANCEL);
    let set = gtk::Button::with_label(tr!("Set"));
    set.add_css_class("suggested-action");
    identify(&set, ids::GROUPS_SET);
    let buttons = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .halign(gtk::Align::End)
        .build();
    buttons.append(&cancel);
    buttons.append(&set);
    grid.attach(&buttons, 0, 4, 2, 1);

    // Show the chosen group, or an empty new one.
    let fill = {
        let (name, members, error) = (name.clone(), members.clone(), error.clone());
        move |chosen: u32| {
            let found = (chosen > 0)
                .then(|| names.get(chosen as usize - 1))
                .flatten()
                .and_then(|n| groups.get(n).map(|m| (n.clone(), m.clone())));
            let (n, m) = found.unwrap_or_default();
            name.set_text(&n);
            members.set_text(&ids::group_members_text(&m));
            error.set_label("");
        }
    };
    if choices.len() > 1 {
        group.set_selected(1);
    }
    fill(group.selected());
    group.connect_selected_notify(move |g| fill(g.selected()));

    let dialog = adw::Dialog::builder()
        // Always floating: a dialog presented as a bottom sheet loses its
        // accessible name.
        .presentation_mode(adw::DialogPresentationMode::Floating)
        .title(tr!("Kerning Groups"))
        .content_width(460)
        .build();
    identify(&dialog, ids::GROUPS_SHEET);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&grid));
    dialog.set_child(Some(&toolbar));
    dialog.set_default_widget(Some(&set));
    dialog.set_focus(Some(&name));

    let dialog_for_cancel = dialog.clone();
    cancel.connect_clicked(move |_| {
        dialog_for_cancel.close();
    });
    let dialog_for_set = dialog.clone();
    let shell_for_set = shell.clone();
    set.connect_clicked(move |_| {
        let group_name = name.text().trim().to_owned();
        if group_name.is_empty() {
            error.set_label(tr!("Name the group."));
            return;
        }
        let group_members = ids::group_members_of(&members.text());
        let line = ids::group_set_line(&group_name, &group_members);
        let op = Op::SetGroup {
            name: group_name,
            members: group_members,
        };
        match shell_for_set.op_execute(op, tr!("Could not set the group")) {
            Ok(()) => {
                shell_for_set.set_last_change(&line);
                dialog_for_set.close();
            }
            Err(text) => error.set_label(&text),
        }
    });

    crate::app::present_named(&dialog, &shell.window);
}
