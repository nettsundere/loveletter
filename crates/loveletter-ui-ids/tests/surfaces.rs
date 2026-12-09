//! Crate integration test: every window and sheet that the apps can show is
//! walked with the Tab key by the scenarios `tab_walk*`, or is on the list of
//! surfaces that it does not walk yet. A sheet that somebody adds joins the
//! walk through the table of commands, or this check names it.
#![allow(clippy::expect_used, clippy::unwrap_used)]

// Why not the CLI or the UI: the binary knows nothing of the apps' sheets,
// and a blackbox run walks the sheets that its scenario opens: it cannot
// know of a sheet that the scenario leaves out. This check reads the
// identifiers and the scenario side by side.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use loveletter_ui_ids::surfaces::{SURFACES_NOT_WALKED, names_a_surface, opened_by_a_menu};

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The words of `text` that could name a constant.
fn words(text: &str) -> BTreeSet<String> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

/// The text of a Rust file without its `//` comments. No line of the files
/// read here holds `//` inside a string.
fn code(path: &Path) -> String {
    std::fs::read_to_string(path)
        .unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
        .lines()
        .map(|line| line.split("//").next().unwrap_or_default())
        .collect::<Vec<_>>()
        .join("\n")
}

/// The constants of this crate that name a surface.
fn surface_constants() -> BTreeSet<String> {
    let folder = workspace().join("crates/loveletter-ui-ids/src");
    let mut constants = BTreeSet::new();
    for entry in std::fs::read_dir(&folder).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "rs") {
            continue;
        }
        for line in code(&path).lines() {
            if let Some(rest) = line.trim_start().strip_prefix("pub const ")
                && let Some((name, kind)) = rest.split_once(':')
                && kind.trim_start().starts_with("&str")
                && names_a_surface(name)
            {
                constants.insert(name.to_owned());
            }
        }
    }
    constants
}

/// The constants that the scenarios `tab_walk*` name in the code that they
/// share.
fn named_by_the_walk() -> BTreeSet<String> {
    words(&code(
        &workspace().join("tests/ui-blackbox/tests/tab_walk_surfaces/mod.rs"),
    ))
}

#[test]
fn every_surface_is_walked_with_tab() {
    let constants = surface_constants();
    assert!(
        constants.len() > 60 && constants.contains("HISTORY_SHEET"),
        "the check found too few surfaces to be reading the identifiers: {constants:?}"
    );
    let walk = named_by_the_walk();
    let by_menu: BTreeSet<&str> = opened_by_a_menu()
        .iter()
        .map(|surface| surface.surface_constant)
        .collect();
    let not_walked: BTreeSet<&str> = SURFACES_NOT_WALKED
        .iter()
        .map(|surface| surface.constant)
        .collect();
    let left_out: Vec<&String> = constants
        .iter()
        .filter(|name| {
            !(by_menu.contains(name.as_str())
                || walk.contains(name.as_str())
                || not_walked.contains(name.as_str()))
        })
        .collect();
    assert!(
        left_out.is_empty(),
        "no walk with Tab opens these windows or sheets: {left_out:?}. Give each a row in `opened_otherwise` of tests/ui-blackbox/tests/tab_walk_surfaces/mod.rs that says how to open it (a sheet that a menu item opens by itself joins through its row in COMMAND_CONTROLS)"
    );
}

#[test]
fn the_list_of_surfaces_not_walked_only_shrinks() {
    let constants = surface_constants();
    let walk = named_by_the_walk();
    for surface in SURFACES_NOT_WALKED {
        assert!(
            constants.contains(surface.constant),
            "SURFACES_NOT_WALKED names `{}`, which is no surface of this crate; take it off the list",
            surface.constant
        );
        assert!(
            !walk.contains(surface.constant),
            "the walk opens `{}` now; take it off SURFACES_NOT_WALKED",
            surface.constant
        );
        assert!(
            surface.why.split_whitespace().count() >= 4,
            "SURFACES_NOT_WALKED must say why `{}` is not walked",
            surface.constant
        );
    }
    // The list is a ceiling: a new surface is walked, never added here.
    assert!(
        SURFACES_NOT_WALKED.len() <= NOT_WALKED_AT_MOST,
        "SURFACES_NOT_WALKED grew to {}; walk the new surface instead",
        SURFACES_NOT_WALKED.len()
    );
}

/// How many surfaces the walk may leave out. Lower it with the list.
const NOT_WALKED_AT_MOST: usize = 6;
