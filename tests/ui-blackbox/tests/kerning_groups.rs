//! Blackbox UI test: Font > Kerning Groups… lists the groups that `group
//! list` lists, shows the chosen one's members, and Set writes a group as
//! `group set` does: a new group, or one with no members, which deletes it.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::{Value, json};

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

fn open() -> [Step; 3] {
    [
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(ids::MENU_KERNING_GROUPS),
        Step::ExpectPresent(ids::GROUPS_SHEET),
    ]
}

#[test]
fn kerning_groups_are_listed_set_and_deleted_as_the_cli_does() {
    let dir = tempfile::tempdir().unwrap();
    cli_ok(
        None,
        &[
            "font",
            "new",
            dir.path().to_str().unwrap(),
            "--family",
            "Demo",
        ],
    );
    let ds = dir.path().join("Demo.designspace");
    // An agent's group, which the sheet must show.
    cli_ok(Some(&ds), &["group", "set", "public.kern1.O", "O", "Q"]);
    let members = |m: &[&str]| m.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();

    let mut steps = Vec::new();
    steps.extend(open());
    steps.extend([
        Step::ExpectValue(ids::GROUPS_NAME, "public.kern1.O".into()),
        Step::ExpectValue(ids::GROUPS_MEMBERS, "O Q".into()),
        // A new group.
        Step::Set(ids::GROUPS_GROUP, ids_new_group()),
        Step::Set(ids::GROUPS_NAME, "public.kern2.H".into()),
        Step::Set(ids::GROUPS_MEMBERS, "H I".into()),
        Step::Press(ids::GROUPS_SET),
        Step::ExpectGone(ids::GROUPS_SHEET),
        Step::ExpectValue(
            ids::LAST_CHANGE_LABEL,
            ids::group_set_line("public.kern2.H", &members(&["H", "I"])),
        ),
        Step::ExpectCli(
            &["group", "list"],
            "/groups/public.kern2.H",
            json!(["H", "I"]),
        ),
    ]);
    // No members deletes a group.
    steps.extend(open());
    steps.extend([
        Step::Set(ids::GROUPS_GROUP, "public.kern1.O".into()),
        Step::ExpectValue(ids::GROUPS_MEMBERS, "O Q".into()),
        Step::Set(ids::GROUPS_MEMBERS, String::new()),
        Step::Press(ids::GROUPS_SET),
        Step::ExpectGone(ids::GROUPS_SHEET),
        Step::ExpectValue(
            ids::LAST_CHANGE_LABEL,
            ids::group_set_line("public.kern1.O", &[]),
        ),
        Step::ExpectCli(&["group", "list"], "/groups/public.kern1.O", Value::Null),
    ]);
    // Cancel writes nothing: a group typed and cancelled is not made.
    steps.extend(open());
    steps.extend([
        Step::Set(ids::GROUPS_NAME, "public.kern2.X".into()),
        Step::Set(ids::GROUPS_MEMBERS, "X".into()),
        Step::Press(ids::GROUPS_CANCEL),
        Step::ExpectGone(ids::GROUPS_SHEET),
        Step::ExpectCli(&["group", "list"], "/groups/public.kern2.X", Value::Null),
    ]);
    let scenario = Scenario {
        name: "kerning_groups",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));
}

/// The first item of the Group list, in the app's language.
fn ids_new_group() -> String {
    loveletter_ui_text::tr!("New group").into()
}
