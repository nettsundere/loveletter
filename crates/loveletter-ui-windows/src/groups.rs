//! The Kerning Groups sheet (Font › Kerning Groups…): choose a group or start
//! one, and see and edit its members. Set makes the op that `loveletter
//! group set` makes; a group with no members is deleted. The groups listed
//! are the ones that `group list` lists.

use std::rc::Rc;

use loveletter_font::Op;
use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;

use crate::panel::{Action, Open, Panel, Part, field};
use crate::shell::Shell;

/// The rows of the sheet, in their order.
const GROUP: usize = 0;
const NAME: usize = 1;
const MEMBERS: usize = 2;

/// The group that the Group list shows; the first item is a new group.
fn chosen<'a>(open: &Open, names: &'a [String]) -> Option<&'a String> {
    let i = open.chosen(GROUP);
    (i > 0).then(|| names.get(i - 1)).flatten()
}

/// Show the chosen group in the fields, or a new group's empty fields.
fn fill(open: &Open, shell: &Shell, names: &[String]) {
    let name = chosen(open, names).cloned().unwrap_or_default();
    let members = shell
        .of_font(|font| font.groups.get(&name).cloned())
        .flatten()
        .unwrap_or_default();
    open.set_field(NAME, &name);
    open.set_field(MEMBERS, &ids::group_members_text(&members));
    open.say("");
}

/// Set: the op that `group set` makes, in one undo step.
fn set(shell: &Shell, open: &Open) {
    let name = open.text(NAME).trim().to_owned();
    if name.is_empty() {
        return open.say(tr!("Name the group."));
    }
    let members = ids::group_members_of(&open.text(MEMBERS));
    let line = ids::group_set_line(&name, &members);
    match shell.op_execute(
        Op::SetGroup { name, members },
        tr!("Could not set the group"),
    ) {
        Ok(()) => {
            shell.set_last_change(&line);
            open.close();
        }
        Err(words) => open.say(&words),
    }
}

/// Font › Kerning Groups…
pub fn show() {
    let Some(shell) = Shell::current() else {
        return;
    };
    let Some(names) = shell.of_font(|font| font.groups.keys().cloned().collect::<Vec<_>>()) else {
        return;
    };
    let names = Rc::new(names);
    let panel = Panel {
        sheet_id: ids::GROUPS_SHEET,
        title: tr!("Kerning Groups").to_owned(),
        parts: vec![
            Part::Choice {
                caption: tr!("Group:").to_owned(),
                id: ids::GROUPS_GROUP,
            },
            field(tr!("Name:"), ids::GROUPS_NAME, "public.kern1.O"),
            field(tr!("Members:"), ids::GROUPS_MEMBERS, ""),
        ],
        error_id: ids::GROUPS_ERROR,
        actions: vec![Action {
            id: ids::GROUPS_SET,
            caption: tr!("Set").to_owned(),
            help: tr!("The glyphs of the group, separated by spaces; none deletes the group")
                .to_owned(),
        }],
        close_id: ids::GROUPS_CANCEL,
        close_caption: tr!("Cancel").to_owned(),
    };
    let (at_start, on_choice) = (names.clone(), names);
    let made = crate::panel::show(
        &shell,
        panel,
        move |shell, open| {
            let mut choices = vec![tr!("New group").to_owned()];
            choices.extend(at_start.iter().cloned());
            // The first group that the font has is shown; a font without
            // groups starts a new one.
            let first = usize::from(!at_start.is_empty());
            open.set_items(GROUP, &choices, first, true);
            fill(open, shell, &at_start);
        },
        move |shell, open, part| {
            if part == GROUP {
                fill(open, shell, &on_choice);
            }
        },
        |shell, open, _| set(shell, open),
    );
    if let Err(e) = made {
        crate::log::line(&format!("the Kerning Groups sheet could not be shown: {e}"));
    }
}
