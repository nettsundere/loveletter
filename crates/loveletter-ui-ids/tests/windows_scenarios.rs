//! Crate integration test: every control that a scenario for Windows names
//! is one that the Windows app sets. The VM runs every scenario that
//! compiles for Windows; a full run takes hours there. This check finds, on
//! any machine and in a second, the controls that such a scenario would
//! look for in vain: it compares the identifiers that each scenario names,
//! outside its steps for macOS or Linux only, with the identifiers that the
//! code of the Windows app names, directly or through the tables and
//! functions of this crate. It also checks that every menu item of the Linux
//! app is in the Windows app, whatever command the item runs, and that a
//! scenario for Windows uses the control of every command.
#![allow(clippy::expect_used, clippy::unwrap_used)]

// Why not the CLI or the UI: the binary knows nothing of the apps, and a
// blackbox run on Windows takes hours to find what this reads from the
// sources at once.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// A line of Rust without its `//` comment. A `//` inside a string stays.
fn without_comment(line: &str) -> &str {
    let bytes = line.as_bytes();
    let mut in_string = false;
    let mut escaped = false;
    for (i, &b) in bytes.iter().enumerate() {
        if in_string {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_string = false;
            }
        } else if b == b'"' {
            in_string = true;
        } else if b == b'/' && bytes.get(i + 1) == Some(&b'/') {
            return &line[..i];
        }
    }
    line
}

/// The text of a source file without its comments.
fn source_without_comments(path: &Path) -> String {
    let text = std::fs::read_to_string(path).unwrap();
    text.lines()
        .map(without_comment)
        .collect::<Vec<_>>()
        .join("\n")
}

/// The `.rs` files under `folder`, at any depth.
fn rust_files(folder: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut folders = vec![folder.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") {
                files.push(path);
            }
        }
    }
    files.sort();
    files
}

/// The words of `text` that could name a Rust item.
fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .filter(|w| w.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_'))
}

/// Whether a scenario file compiles for Windows, by its `#![cfg(…)]` line,
/// as `cargo xtask ui-windows` chooses the files it runs.
fn compiles_for_windows(text: &str) -> bool {
    let gate = text
        .lines()
        .find(|line| line.trim_start().starts_with("#![cfg("))
        .unwrap_or("");
    if gate.contains("not(target_os = \"windows\")") || gate.contains("not(windows)") {
        return false;
    }
    if gate.contains("windows") {
        return true;
    }
    !(gate.contains("target_os = \"macos\"")
        || gate.contains("target_os = \"linux\"")
        || gate.contains("unix"))
}

/// The end of the call whose `(` stands at `open`: the index just past its
/// matching `)`.
fn call_end(text: &str, open: usize) -> usize {
    let mut depth = 0usize;
    for (i, c) in text[open..].char_indices() {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return open + i + 1;
                }
            }
            _ => {}
        }
    }
    text.len()
}

/// `text` without the calls of `callee` (`Step::OnlyOn`, or a helper of the
/// file) whose arguments start with macOS or Linux.
fn without_calls_for_other_systems(text: &str, callee: &str, any_arguments: bool) -> String {
    let opening = format!("{callee}(");
    let mut kept = String::new();
    let mut rest = text;
    while let Some(at) = rest.find(&opening) {
        // A longer name that ends in this one (`OnlyOn` in `NotOnlyOn`) is
        // another call.
        let before = rest[..at].chars().next_back();
        if before.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_') {
            kept.push_str(&rest[..at + opening.len()]);
            rest = &rest[at + opening.len()..];
            continue;
        }
        let open = at + callee.len();
        let end = call_end(rest, open);
        let arguments = rest[open + 1..end].trim_start();
        let elsewhere = any_arguments
            || arguments.starts_with("Platform::MacOs")
            || arguments.starts_with("Platform::Linux");
        kept.push_str(&rest[..at]);
        if !elsewhere {
            kept.push_str(&rest[at..end]);
        }
        rest = &rest[end..];
    }
    kept.push_str(rest);
    kept
}

/// The helpers of a scenario file that wrap a step for macOS or Linux only,
/// as `fn mac(step: Step) -> Step { Step::OnlyOn(Platform::MacOs, …) }`.
fn helpers_for_other_systems(text: &str) -> Vec<String> {
    let mut helpers = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find("fn ") {
        rest = &rest[at + 3..];
        let name: String = rest
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        let Some(body) = rest.find('{').map(|b| rest[b + 1..].trim_start()) else {
            break;
        };
        if !name.is_empty()
            && (body.starts_with("Step::OnlyOn(Platform::MacOs")
                || body.starts_with("Step::OnlyOn(Platform::Linux"))
        {
            helpers.push(name);
        }
    }
    helpers
}

/// The items of this crate (constants, statics, functions) by name, each
/// with its text, and the names of the constants that are identifiers
/// (`pub const NAME: &str`).
fn crate_items() -> (BTreeMap<String, String>, BTreeSet<String>) {
    let mut items = BTreeMap::new();
    let mut identifiers = BTreeSet::new();
    for path in rust_files(&workspace().join("crates/loveletter-ui-ids/src")) {
        let text = source_without_comments(&path);
        let mut current: Option<(String, String)> = None;
        for line in text.lines() {
            // An item starts at the left margin; the lines up to the next
            // one belong to it.
            let starts = ["pub ", "fn ", "const ", "static ", "impl ", "mod ", "#["]
                .iter()
                .any(|p| line.starts_with(p));
            if starts {
                if let Some((name, body)) = current.take() {
                    items.insert(name, body);
                }
                let header = line
                    .trim_start_matches("pub(crate) ")
                    .trim_start_matches("pub ");
                for kind in ["const ", "static ", "fn "] {
                    if let Some(after) = header.strip_prefix(kind) {
                        let name: String = after
                            .chars()
                            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                            .collect();
                        if kind == "const " && after[name.len()..].starts_with(": &str") {
                            identifiers.insert(name.clone());
                        }
                        current = Some((name, String::new()));
                    }
                }
            }
            if let Some((_, body)) = current.as_mut() {
                body.push_str(line);
                body.push('\n');
            }
        }
        if let Some((name, body)) = current.take() {
            items.insert(name, body);
        }
    }
    (items, identifiers)
}

/// Every item of this crate that the Windows app reaches: those that its
/// code names after `ids::` (or a module path below it), and every item
/// that the text of a reached item names in turn. A constant that is
/// reached is an identifier that the app can set.
fn reached_by_windows(items: &BTreeMap<String, String>) -> BTreeSet<String> {
    let mut reached = BTreeSet::new();
    for path in rust_files(&workspace().join("crates/loveletter-ui-windows/src")) {
        // The generated bindings name none of this crate's items.
        if path.file_name().is_some_and(|f| f == "bindings.rs") {
            continue;
        }
        let text = source_without_comments(&path);
        let mut rest = text.as_str();
        while let Some(at) = rest.find("ids::") {
            rest = &rest[at + "ids::".len()..];
            let path: String = rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == ':')
                .collect();
            if let Some(name) = path.rsplit("::").next()
                && items.contains_key(name)
            {
                reached.insert(name.to_owned());
            }
        }
    }
    let mut todo: Vec<String> = reached.iter().cloned().collect();
    while let Some(name) = todo.pop() {
        let Some(body) = items.get(&name) else {
            continue;
        };
        for word in words(body) {
            if items.contains_key(word) && reached.insert(word.to_owned()) {
                todo.push(word.to_owned());
            }
        }
    }
    reached
}

#[test]
fn every_control_that_a_windows_scenario_names_is_in_the_windows_app() {
    let (items, identifiers) = crate_items();
    let reached = reached_by_windows(&items);
    let mut missing: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut scenarios = 0;
    for path in rust_files(&workspace().join("tests/ui-blackbox/tests")) {
        let raw = std::fs::read_to_string(&path).unwrap();
        if !compiles_for_windows(&raw) {
            continue;
        }
        scenarios += 1;
        let source = source_without_comments(&path);
        let mut text = without_calls_for_other_systems(&source, "Step::OnlyOn", false);
        for helper in helpers_for_other_systems(&source) {
            text = without_calls_for_other_systems(&text, &helper, true);
        }
        let mut rest = text.as_str();
        while let Some(at) = rest.find("ids::") {
            rest = &rest[at + "ids::".len()..];
            let name: String = rest
                .chars()
                .take_while(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || *c == '_')
                .collect();
            if identifiers.contains(&name) && !reached.contains(&name) {
                let file = path.file_stem().unwrap().to_string_lossy().into_owned();
                missing.entry(file).or_default().insert(name);
            }
        }
    }
    assert!(
        scenarios > 100,
        "only {scenarios} scenarios compile for Windows"
    );
    assert!(
        missing.is_empty(),
        "these scenarios compile for Windows, and they name controls that the Windows app \
         does not set. Give the app the control, or put the step in \
         `Step::OnlyOn(Platform::MacOs, …)` (or Linux) when only that system has it:\n{}",
        missing
            .iter()
            .map(|(file, names)| format!(
                "  {file}: {}",
                names.iter().cloned().collect::<Vec<_>>().join(", ")
            ))
            .collect::<Vec<_>>()
            .join("\n")
    );
}

#[test]
fn a_step_for_another_system_is_left_out_and_a_step_for_every_system_stays() {
    let text = "Step::Press(ids::A), Step::OnlyOn(Platform::MacOs, Box::new(Step::Press(ids::B))), \
                Step::OnlyOn(Platform::Windows, Box::new(Step::Press(ids::C))), mac(Step::Press(ids::D))\n\
                fn mac(step: Step) -> Step { Step::OnlyOn(Platform::MacOs, Box::new(step)) }";
    let mut kept = without_calls_for_other_systems(text, "Step::OnlyOn", false);
    for helper in helpers_for_other_systems(text) {
        kept = without_calls_for_other_systems(&kept, &helper, true);
    }
    assert!(kept.contains("ids::A"), "{kept}");
    assert!(!kept.contains("ids::B"), "{kept}");
    assert!(kept.contains("ids::C"), "{kept}");
    assert!(!kept.contains("ids::D"), "{kept}");
}

/// The menu items (`ids::MENU_*`) that the code of an app names.
fn menu_items_of(app: &str) -> BTreeSet<String> {
    let mut named = BTreeSet::new();
    for path in rust_files(&workspace().join("crates").join(app).join("src")) {
        let text = source_without_comments(&path);
        let mut rest = text.as_str();
        while let Some(at) = rest.find("ids::MENU_") {
            rest = &rest[at + "ids::".len()..];
            let name: String = rest
                .chars()
                .take_while(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || *c == '_')
                .collect();
            named.insert(name);
        }
    }
    named
}

/// Menu items of the Linux app that are conventions of GNOME, which the
/// Windows app has in its own way.
const GNOME_ONLY: &[(&str, &str)] = &[
    (
        "MENU_PRIMARY",
        "the header bar's primary menu; the Windows app has a menu bar",
    ),
    (
        "MENU_SHORTCUTS",
        "GNOME's shortcuts window; a Windows menu shows each item's shortcut beside it",
    ),
];

/// The command table counts a command once, so a second item for the same
/// command (Stop Auto Kern beside Auto Kern) could be missing on Windows
/// unnoticed (item 358). Every menu item that the Linux app offers, the
/// Windows app offers too, unless it is a convention of GNOME.
#[test]
fn every_menu_item_of_the_linux_app_is_in_the_windows_app() {
    let linux = menu_items_of("loveletter-ui-gtk");
    let windows = menu_items_of("loveletter-ui-windows");
    assert!(
        linux.len() > 50,
        "only {} menu items in the Linux app",
        linux.len()
    );
    let missing: Vec<&String> = linux
        .iter()
        .filter(|item| !windows.contains(*item))
        .filter(|item| !GNOME_ONLY.iter().any(|(gnome, _)| gnome == item))
        .collect();
    assert!(
        missing.is_empty(),
        "the Linux app offers these menu items and the Windows app does not: {missing:?}. \
         Give the Windows app the item, or name it in GNOME_ONLY with the reason when it is \
         a convention of GNOME"
    );
    for (gnome, _) in GNOME_ONLY {
        assert!(
            linux.contains(*gnome),
            "`{gnome}` is in GNOME_ONLY but the Linux app no longer offers it"
        );
    }
}

/// The commands whose control no scenario for Windows names yet, each with
/// what is missing. Nothing then shows that the control runs its command.
/// This list only shrinks.
const COMMANDS_THAT_NO_SCENARIO_RUNS: &[(&str, &str)] = &[(
    "recent list",
    "open_recent presses the first item of Open Recent, not the submenu",
)];

#[test]
fn every_command_control_is_used_by_a_scenario_for_windows() {
    // The scenarios that compile for Windows, without their steps for other
    // systems. A control that they name is named on Windows, and, since
    // such a scenario runs on every system unless a step says otherwise, on
    // macOS and Linux as well.
    let mut named = BTreeSet::new();
    for path in rust_files(&workspace().join("tests/ui-blackbox/tests")) {
        let raw = std::fs::read_to_string(&path).unwrap();
        if !compiles_for_windows(&raw) {
            continue;
        }
        let source = source_without_comments(&path);
        let mut text = without_calls_for_other_systems(&source, "Step::OnlyOn", false);
        for helper in helpers_for_other_systems(&source) {
            text = without_calls_for_other_systems(&text, &helper, true);
        }
        named.extend(words(&text).map(str::to_owned));
    }
    let unused: BTreeSet<&str> = loveletter_ui_ids::command_controls::COMMAND_CONTROLS
        .iter()
        .filter(|c| !named.contains(c.control_constant))
        .map(|c| c.command)
        .collect();
    let waiting: BTreeSet<&str> = COMMANDS_THAT_NO_SCENARIO_RUNS
        .iter()
        .map(|(command, _)| *command)
        .collect();
    let new: Vec<&str> = unused.difference(&waiting).copied().collect();
    assert!(
        new.is_empty(),
        "no scenario for Windows uses the control of these commands, so nothing shows that \
         the control runs its command. Add a step that uses the control to a scenario that \
         runs on every system: {new:?}"
    );
    let used_now: Vec<&str> = waiting.difference(&unused).copied().collect();
    assert!(
        used_now.is_empty(),
        "a scenario now uses the control of these commands; take them off \
         COMMANDS_THAT_NO_SCENARIO_RUNS: {used_now:?}"
    );
}

/// No sheet of the Windows app puts the focus on a control once, when its
/// dialog opens. The dialog gives the focus to its own first control, and
/// that can come after such a call; on 2026-11-22 the measured run found
/// Release for the Web's focus on its first box. `form::focus_first` sends
/// the dialog's own first focus to the field while it happens, and every
/// sheet calls it.
#[test]
fn no_windows_sheet_focuses_a_control_only_once_when_it_opens() {
    let folder = workspace().join("crates/loveletter-ui-windows/src");
    let mut once = Vec::new();
    for path in rust_files(&folder) {
        // The helper itself, which may focus the field once as a fallback.
        if path.file_name().is_some_and(|n| n == "form.rs") {
            continue;
        }
        let text = source_without_comments(&path);
        let lines: Vec<&str> = text.lines().collect();
        for (i, line) in lines.iter().enumerate() {
            if !line.contains(".Opened(") {
                continue;
            }
            let body = lines[i..(i + 5).min(lines.len())].join("\n");
            if body.contains(".Focus(FocusState::Programmatic)") {
                once.push(format!(
                    "{}:{}",
                    path.strip_prefix(&folder).unwrap().display(),
                    i + 1
                ));
            }
        }
    }
    assert!(
        once.is_empty(),
        "these sheets focus a control once when they open; call \
         `crate::form::focus_first(&dialog, &control)` instead: {}",
        once.join(", ")
    );
}

/// Every control that `COMMAND_CONTROLS` names for a command is set by the
/// Windows app too, as by the other two, so a command runs there from its
/// own control and not only through Font › More Commands…. The other checks
/// count commands and menu items, so a missing button in a sheet or in the
/// editor would pass them (2026-11-22, item 396).
#[test]
fn every_command_control_is_set_by_the_windows_app() {
    let (items, _) = crate_items();
    let reached = reached_by_windows(&items);
    let missing: BTreeSet<String> = loveletter_ui_ids::command_controls::COMMAND_CONTROLS
        .iter()
        .filter(|row| !reached.contains(row.control_constant))
        .map(|row| format!("{} ({})", row.control_constant, row.command))
        .collect();
    assert!(
        missing.is_empty(),
        "the Windows app does not set the control of these commands, which the other apps \
         set: give it the control. On Windows the command would run only through More \
         Commands: {}",
        missing.into_iter().collect::<Vec<_>>().join(", ")
    );
}

/// The ways out of a sheet that no scenario takes yet, each with what
/// stands in the way. This list only shrinks.
const CLOSERS_THAT_NO_SCENARIO_PRESSES: &[(&str, &str)] = &[
    (
        "ABOUT_CLOSE",
        "macOS only: libadwaita's About dialog and the Windows one close by their own button",
    ),
    (
        "COMPOSE_STALE_CANCEL",
        "the sheet shows only while the work runs in the app, and a test font lays out too \
         few characters for a press to come before the end; no stand-in slows the work",
    ),
    (
        "NATURAL_VARIATION_CANCEL",
        "the sheet shows only while the variants are drawn in the app, and a test font has \
         too few letters for a press to come before the end; no stand-in slows the work",
    ),
];

/// Every way out of a sheet or a window (its Close or Cancel) is
/// pressed by a scenario that runs on every system. On 2026-11-22 Close in
/// the macOS picture window left the window on the screen, and nothing
/// found it, because no scenario had pressed it.
#[test]
fn every_close_and_cancel_is_pressed_by_a_scenario() {
    let (_, identifiers) = crate_items();
    let closers: BTreeSet<&str> = identifiers
        .iter()
        .map(String::as_str)
        .filter(|name| ["_CLOSE", "_CANCEL"].iter().any(|end| name.ends_with(end)))
        .collect();
    let mut pressed = BTreeSet::new();
    for path in rust_files(&workspace().join("tests/ui-blackbox/tests")) {
        let raw = std::fs::read_to_string(&path).unwrap();
        if !compiles_for_windows(&raw) {
            continue;
        }
        let source = source_without_comments(&path);
        let mut text = without_calls_for_other_systems(&source, "Step::OnlyOn", false);
        for helper in helpers_for_other_systems(&source) {
            text = without_calls_for_other_systems(&text, &helper, true);
        }
        for (at, _) in text.match_indices("Press(ids::") {
            let name: String = text[at + "Press(ids::".len()..]
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            pressed.insert(name);
        }
    }
    let unpressed: BTreeSet<&str> = closers
        .iter()
        .filter(|c| !pressed.contains(**c))
        .copied()
        .collect();
    let waiting: BTreeSet<&str> = CLOSERS_THAT_NO_SCENARIO_PRESSES
        .iter()
        .map(|(closer, _)| *closer)
        .collect();
    let new: Vec<&str> = unpressed.difference(&waiting).copied().collect();
    assert!(
        new.is_empty(),
        "no scenario that runs on every system presses these ways out of a sheet, so nothing \
         shows that they close it. Press them at the end of the scenario that opens the \
         sheet, and expect the sheet gone: {new:?}"
    );
    let pressed_now: Vec<&str> = waiting.difference(&unpressed).copied().collect();
    assert!(
        pressed_now.is_empty(),
        "a scenario now presses these; take them off CLOSERS_THAT_NO_SCENARIO_PRESSES: \
         {pressed_now:?}"
    );
}
