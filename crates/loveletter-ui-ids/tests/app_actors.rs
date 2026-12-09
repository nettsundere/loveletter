//! Crate integration test: every app gives its sessions a name that the font
//! crate counts as the person's. The font crate keeps the marks of a session
//! under any other name apart, as an agent's. Each app takes its name from
//! the constant that the font crate keeps beside that list, and no app
//! writes a name of its own.
#![allow(clippy::expect_used, clippy::unwrap_used)]

// Why not the CLI or the UI: the name is in the apps' code. A mark that an
// app records under a name off the list shows only when a scenario on that
// platform asks whose mark it is (on 2026-11-15, after months, on Windows);
// the sources show it at once.

use std::path::{Path, PathBuf};

use loveletter_font::join_marks::{self, PERSON};

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn every_app_names_its_sessions_from_the_person_list() {
    for (app, constant, name) in [
        ("loveletter-ui-macos", "MACOS_APP", join_marks::MACOS_APP),
        ("loveletter-ui-gtk", "LINUX_APP", join_marks::LINUX_APP),
        (
            "loveletter-ui-windows",
            "WINDOWS_APP",
            join_marks::WINDOWS_APP,
        ),
    ] {
        assert!(PERSON.contains(&name), "{name} is not on the person list");
        let mut files = Vec::new();
        rust_files(
            &workspace().join("crates").join(app).join("src"),
            &mut files,
        );
        let mut uses = 0;
        let mut own_names = Vec::new();
        for file in &files {
            let text = std::fs::read_to_string(file).unwrap();
            uses += text.matches(&format!("join_marks::{constant}")).count();
            for (number, line) in text.lines().enumerate() {
                if line.contains("\"gui-") {
                    own_names.push(format!("{}:{}", file.display(), number + 1));
                }
            }
        }
        assert!(
            own_names.is_empty(),
            "{app} writes an actor name of its own; take it from \
             loveletter_font::join_marks::{constant}, so that the font crate counts \
             the person's marks as theirs: {own_names:?}"
        );
        assert!(
            uses > 0,
            "{app} does not take its actor name from loveletter_font::join_marks::{constant}"
        );
    }
}
