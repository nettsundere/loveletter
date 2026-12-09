//! Crate integration test: every command in the CLI's table runs from the
//! apps, and the apps show its reply. A command that only the macOS app
//! runs yet, or that the Windows app does not run yet, is listed as such,
//! and the test checks that the lists tell the truth. It reads three things
//! side by side: the CLI's command table, the table of controls in this
//! crate (`COMMAND_CONTROLS`), and the sources of the apps.
#![allow(clippy::expect_used, clippy::unwrap_used)]

// Why not the CLI or the UI: the binary knows nothing of the apps, and one
// blackbox run sees the controls of one platform only. This check reads the
// command table and the code of every app at once.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use loveletter_ui_ids::command_controls::{
    COMMAND_CONTROLS, COMMANDS_ON_MACOS_AND_LINUX_ONLY, COMMANDS_ON_MACOS_ONLY,
    COMMANDS_WITHOUT_A_CONTROL, FLAG_CONTROLS,
};

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The name of a command: the words before its arguments, as the README
/// test reads them. `font join check --top <n>` is `font join check`. A word
/// of choices (`font join on|off`) counts by its first choice, `font join on`.
fn command_path(row: &str) -> String {
    let mut words = Vec::new();
    for word in row.split_whitespace() {
        if word.starts_with(['<', '-', '[', '|']) {
            break;
        }
        if let Some((first, _)) = word.split_once('|') {
            words.push(first);
            break;
        }
        words.push(word);
    }
    words.join(" ")
}

/// The commands of the CLI's table, the `commands!` table in the CLI's
/// `commands.rs` that `schema` prints, in its order.
fn cli_commands() -> Vec<String> {
    let path = workspace().join("crates/loveletter-cli/src/commands.rs");
    let source = std::fs::read_to_string(&path).unwrap();
    let start = source
        .find("\ncommands! {")
        .expect("the CLI's commands.rs holds the `commands!` table");
    let table = &source[start + 1..];
    let end = table.find("\n}").expect("the `commands!` table ends");
    let mut commands = Vec::new();
    for line in table[..end].lines() {
        // Each row starts with the command's name as a string.
        let Some(row) = line.trim_start().strip_prefix('"') else {
            continue;
        };
        let Some((name, _)) = row.split_once('"') else {
            continue;
        };
        let name = command_path(name);
        if !commands.contains(&name) {
            commands.push(name);
        }
    }
    commands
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

/// The constants of this crate that an app's code names (`ids::MENU_UNDO`),
/// outside comments. The apps name an identifier where they set it on a
/// control, so a constant that the code never names is a control that the
/// app does not have.
fn identifiers_in(app: &str) -> BTreeSet<String> {
    let mut named = BTreeSet::new();
    let mut folders = vec![workspace().join("crates").join(app).join("src")];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
                continue;
            }
            if path.extension().is_none_or(|e| e != "rs") {
                continue;
            }
            let source = std::fs::read_to_string(&path).unwrap();
            for line in source.lines() {
                let mut rest = without_comment(line);
                while let Some(at) = rest.find("ids::") {
                    rest = &rest[at + "ids::".len()..];
                    let name: String = rest
                        .chars()
                        .take_while(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || *c == '_')
                        .collect();
                    if !name.is_empty() {
                        named.insert(name);
                    }
                }
            }
        }
    }
    named
}

/// A flag that has a control of its own has it in the three apps, and its
/// command has a control too.
#[test]
fn every_flag_control_is_set_by_every_app() {
    let apps = [
        ("the macOS app", identifiers_in("loveletter-ui-macos")),
        ("the Linux app", identifiers_in("loveletter-ui-gtk")),
        ("the Windows app", identifiers_in("loveletter-ui-windows")),
    ];
    for row in FLAG_CONTROLS {
        assert!(
            COMMAND_CONTROLS.iter().any(|c| c.command == row.command),
            "`{}` has a control for {} and none for the command itself",
            row.command,
            row.flag
        );
        for (app, named) in &apps {
            assert!(
                named.contains(row.control_constant),
                "{app} does not set `{}` ({}), the control of `{} {}`",
                row.control,
                row.control_constant,
                row.command,
                row.flag
            );
        }
    }
}

#[test]
fn every_command_runs_from_both_apps() {
    let commands = cli_commands();
    assert!(
        commands.len() > 100,
        "the command table shrank to {} commands: has the `commands!` table in the CLI's commands.rs moved?",
        commands.len()
    );
    let apps = [
        ("the macOS app", identifiers_in("loveletter-ui-macos")),
        ("the Linux app", identifiers_in("loveletter-ui-gtk")),
    ];
    for (app, named) in &apps {
        assert!(
            named.len() > 100,
            "{app} names only {} identifiers: has its source moved?",
            named.len()
        );
    }
    // The Windows app is young: it runs the commands that are not on
    // COMMANDS_ON_MACOS_AND_LINUX_ONLY, and gains the rest view by view.
    let windows = identifiers_in("loveletter-ui-windows");
    assert!(
        windows.len() > 20,
        "the Windows app names only {} identifiers: has its source moved?",
        windows.len()
    );
    let waiting_for_windows: BTreeSet<&str> =
        COMMANDS_ON_MACOS_AND_LINUX_ONLY.iter().copied().collect();
    // The list only shrinks: a new command lands with its control in every
    // app. When a view reaches the Windows app and its commands leave the
    // list, this number goes down with it. It reached 0 on 2026-11-16, and
    // the check stays so that the list cannot grow again.
    const WAITING_FOR_WINDOWS_AT_MOST: usize = 0;
    let over = COMMANDS_ON_MACOS_AND_LINUX_ONLY
        .len()
        .saturating_sub(WAITING_FOR_WINDOWS_AT_MOST);
    assert!(
        over == 0,
        "COMMANDS_ON_MACOS_AND_LINUX_ONLY holds {} commands, {over} more than the \
         {WAITING_FOR_WINDOWS_AT_MOST} it held: a new command needs its control in the Windows app too",
        COMMANDS_ON_MACOS_AND_LINUX_ONLY.len()
    );
    let mut problems = Vec::new();

    let mut with_control = BTreeSet::new();
    for row in COMMAND_CONTROLS {
        if !commands.iter().any(|c| c == row.command) {
            problems.push(format!(
                "`{}` has a row in COMMAND_CONTROLS, but the CLI's command table has no such command. \
                 Rename the row after the command, or remove the row.",
                row.command
            ));
        }
        if !with_control.insert(row.command) {
            problems.push(format!(
                "`{}` has two rows in COMMAND_CONTROLS. Keep the control that a person finds first.",
                row.command
            ));
        }
        for (app, named) in &apps {
            for constant in [row.control_constant, row.output_constant] {
                if !named.contains(constant) {
                    problems.push(format!(
                        "`{}`: {app} sets no control `{constant}`. Give its control that identifier, \
                         or name in COMMAND_CONTROLS the control that runs the command there.",
                        row.command
                    ));
                }
            }
        }
        if waiting_for_windows.contains(row.command) {
            if windows.contains(row.control_constant) && windows.contains(row.output_constant) {
                problems.push(format!(
                    "`{}`: the Windows app sets `{}` and `{}` now, so the command runs from every app. \
                     Take it off COMMANDS_ON_MACOS_AND_LINUX_ONLY.",
                    row.command, row.control_constant, row.output_constant
                ));
            }
        } else {
            for constant in [row.control_constant, row.output_constant] {
                if !windows.contains(constant) {
                    problems.push(format!(
                        "`{}`: the Windows app sets no control `{constant}`. Give its control that \
                         identifier, or put the command on COMMANDS_ON_MACOS_AND_LINUX_ONLY while the \
                         Windows app waits for its view.",
                        row.command
                    ));
                }
            }
        }
    }
    let mut waiting = BTreeSet::new();
    for command in COMMANDS_ON_MACOS_AND_LINUX_ONLY {
        if !with_control.contains(command) {
            problems.push(format!(
                "`{command}` is on COMMANDS_ON_MACOS_AND_LINUX_ONLY, but COMMAND_CONTROLS has no row for it. \
                 Take it off the list."
            ));
        }
        if !waiting.insert(*command) {
            problems.push(format!(
                "`{command}` is on COMMANDS_ON_MACOS_AND_LINUX_ONLY twice. Take one off."
            ));
        }
    }

    // A command that the macOS app runs while the Linux app waits for its
    // control. The macOS app sets both identifiers. The Linux app does not
    // set the control yet: once it does, the command runs from both apps and
    // its row belongs in COMMAND_CONTROLS.
    let (macos, linux) = (&apps[0].1, &apps[1].1);
    let mut on_macos = BTreeSet::new();
    for row in COMMANDS_ON_MACOS_ONLY {
        if !commands.iter().any(|c| c == row.command) {
            problems.push(format!(
                "`{}` is on COMMANDS_ON_MACOS_ONLY, but the CLI's command table has no such command. \
                 Take it off the list.",
                row.command
            ));
        }
        if with_control.contains(row.command) {
            problems.push(format!(
                "`{}` is in COMMAND_CONTROLS and on COMMANDS_ON_MACOS_ONLY. Keep the row in \
                 COMMAND_CONTROLS.",
                row.command
            ));
        }
        if !on_macos.insert(row.command) {
            problems.push(format!(
                "`{}` is on COMMANDS_ON_MACOS_ONLY twice. Take one off.",
                row.command
            ));
        }
        for constant in [row.control_constant, row.output_constant] {
            if !macos.contains(constant) {
                problems.push(format!(
                    "`{}`: the macOS app sets no control `{constant}`. Give its control that \
                     identifier, or name in COMMANDS_ON_MACOS_ONLY the control that runs the \
                     command there.",
                    row.command
                ));
            }
        }
        if linux.contains(row.control_constant) {
            problems.push(format!(
                "`{}`: the Linux app sets `{}` now, so the command runs from both apps. Move its \
                 row from COMMANDS_ON_MACOS_ONLY to COMMAND_CONTROLS.",
                row.command, row.control_constant
            ));
        }
    }

    let mut listed = BTreeSet::new();
    for row in COMMANDS_WITHOUT_A_CONTROL {
        if !commands.iter().any(|c| c == row.command) {
            problems.push(format!(
                "`{}` is on COMMANDS_WITHOUT_A_CONTROL, but the CLI's command table has no such command. \
                 Take it off the list.",
                row.command
            ));
        }
        if with_control.contains(row.command) || on_macos.contains(row.command) {
            problems.push(format!(
                "`{}` has a control now. Take it off COMMANDS_WITHOUT_A_CONTROL.",
                row.command
            ));
        }
        if !listed.insert(row.command) {
            problems.push(format!(
                "`{}` is on COMMANDS_WITHOUT_A_CONTROL twice. Take one off.",
                row.command
            ));
        }
    }

    for command in &commands {
        if !with_control.contains(command.as_str())
            && !on_macos.contains(command.as_str())
            && !listed.contains(command.as_str())
        {
            problems.push(format!(
                "`{command}` runs from neither app. Give it a control in both apps and a row in \
                 COMMAND_CONTROLS (crates/loveletter-ui-ids/src/command_controls.rs). \
                 A new command never goes on COMMANDS_WITHOUT_A_CONTROL."
            ));
        }
    }

    assert!(
        problems.is_empty(),
        "{} problem(s) between the CLI's commands and the apps' controls:\n  {}",
        problems.len(),
        problems.join("\n  ")
    );
}
