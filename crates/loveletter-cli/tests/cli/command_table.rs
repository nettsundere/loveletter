//! CLI e2e: the command table that `schema` prints names every command that
//! the binary answers to, and every row of the table names such a command.
//! The table is written by hand, so that each row can tell an agent what the
//! command is for. So it can drift from the commands that the binary parses.
//! The README test and the apps' check both read the table, so neither sees a
//! command that is missing from it. This test asks the binary itself: it
//! walks the `--help` of every command down to the commands that take no
//! subcommand. On the way it checks that `--help` says what each command
//! does.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::process::Command;

fn loveletter() -> Command {
    static DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    let config = DIR.get_or_init(|| tempfile::tempdir().expect("temp config dir"));
    let mut cmd = Command::new(assert_cmd::cargo::cargo_bin("loveletter"));
    cmd.env("LOVELETTER_CONFIG_DIR", config.path())
        .env_remove("LOVELETTER_FONT");
    cmd
}

/// What `<path> --help` says of a command: the subcommands that it lists
/// under `Commands:`, without `help`, and whether the command also runs
/// without one. A command whose usage line shows `[COMMAND]` runs alone too:
/// `font features` lists the features, and `font features add` makes them. A
/// subcommand that the help lists without saying what it does fails the
/// test.
struct Help {
    subcommands: Vec<String>,
    runs_alone: bool,
}

fn help(path: &[String]) -> Help {
    let out = loveletter().args(path).arg("--help").output().unwrap();
    assert!(out.status.success(), "{path:?} --help: {out:?}");
    let text = String::from_utf8(out.stdout).unwrap();
    let Some((_, listed)) = text.split_once("\nCommands:\n") else {
        return Help {
            subcommands: Vec::new(),
            runs_alone: true,
        };
    };
    let mut subcommands = Vec::new();
    for line in listed.lines().take_while(|line| !line.trim().is_empty()) {
        // A line that starts deeper than two spaces carries on the line above.
        if !line.starts_with("  ") || line.starts_with("   ") {
            continue;
        }
        let mut words = line.split_whitespace();
        let Some(name) = words.next().filter(|name| *name != "help") else {
            continue;
        };
        assert!(
            words.next().is_some(),
            "`loveletter {} {name} --help` says nothing about what the command does. \
             Give its variant in crates/loveletter-cli/src/main.rs a doc comment.",
            path.join(" ")
        );
        subcommands.push(name.to_owned());
    }
    let runs_alone = text
        .lines()
        .find(|line| line.starts_with("Usage:"))
        .is_some_and(|usage| usage.contains("[COMMAND]"));
    Help {
        subcommands,
        runs_alone,
    }
}

/// Every command that runs, by its words: `font join on`, and `font
/// features`, which runs alone as well as with `add`. Each command at the
/// top is walked on a thread of its own.
fn commands_the_binary_answers_to() -> Vec<Vec<String>> {
    let tops = help(&[]).subcommands;
    assert!(tops.len() > 10, "`loveletter --help` lists {tops:?}");
    let walked: Vec<Vec<Vec<String>>> = std::thread::scope(|scope| {
        let walks: Vec<_> = tops
            .iter()
            .map(|top| {
                scope.spawn(move || {
                    let mut commands = Vec::new();
                    let mut pending = vec![vec![top.clone()]];
                    while let Some(path) = pending.pop() {
                        let help = help(&path);
                        for sub in &help.subcommands {
                            let mut deeper = path.clone();
                            deeper.push(sub.clone());
                            pending.push(deeper);
                        }
                        if help.runs_alone {
                            commands.push(path);
                        }
                    }
                    commands
                })
            })
            .collect();
        walks.into_iter().map(|w| w.join().unwrap()).collect()
    });
    let mut commands: Vec<Vec<String>> = walked.into_iter().flatten().collect();
    commands.sort();
    commands
}

/// The words of a row's name before its arguments, each with its choices:
/// `font join on|off` is `font`, `join` and one of `on` or `off`.
fn row_words(name: &str) -> Vec<Vec<&str>> {
    name.split_whitespace()
        .take_while(|word| !word.starts_with(['<', '-', '[', '|']))
        .map(|word| word.split('|').collect())
        .collect()
}

/// Whether the row names the command. The command's words must begin the
/// row. A row may go on with a word that the command takes as its argument:
/// `font vertical on|off` names `font vertical`, which takes `on` or `off`.
fn row_names(row: &[Vec<&str>], command: &[String]) -> bool {
    row.len() >= command.len()
        && command
            .iter()
            .zip(row)
            .all(|(word, choices)| choices.contains(&word.as_str()))
}

/// The commands that a row stands for: the longest that it names. The row
/// `font features add` stands for `font features add`, not for `font
/// features`, which runs alone and needs a row of its own. A row of choices
/// stands for each: `font join on|off` for `font join on` and `font join off`.
fn stands_for<'c>(row: &[Vec<&str>], commands: &'c [Vec<String>]) -> Vec<&'c [String]> {
    let named: Vec<&[String]> = commands
        .iter()
        .filter(|command| row_names(row, command))
        .map(Vec::as_slice)
        .collect();
    let longest = named.iter().map(|command| command.len()).max();
    named
        .into_iter()
        .filter(|command| Some(command.len()) == longest)
        .collect()
}

/// `schema` gives a caption for an argument whose parser name reads as code,
/// so that the command sheet of either app shows a word a person uses. The
/// same name can mean different things in different commands, so the caption
/// is given per command.
#[test]
fn the_schema_gives_a_caption_where_the_name_reads_as_code() {
    let schema = crate::schema();
    let label = |command: &str, id: &str| -> Option<String> {
        schema["commands"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| {
                row["name"]
                    .as_str()
                    .is_some_and(|name| name.starts_with(command))
            })
            .and_then(|row| row["arguments"].as_array())
            .and_then(|arguments| arguments.iter().find(|a| a["id"] == id))
            .and_then(|a| a["label"].as_str().map(str::to_owned))
    };
    assert_eq!(
        label("font compose", "ids_file").as_deref(),
        Some("Structure file")
    );
    assert_eq!(
        label("glyph alternate", "of").as_deref(),
        Some("Stands in for")
    );
    assert_eq!(label("glyph set-end", "at").as_deref(), Some("End"));
    // A name that reads as a word already carries no caption.
    assert_eq!(label("glyph set-components", "components"), None);
}

#[test]
fn the_command_table_names_every_command_that_the_binary_answers_to() {
    let schema = crate::schema();
    let table: Vec<&str> = schema["commands"]
        .as_array()
        .expect("schema lists commands")
        .iter()
        .map(|row| row["name"].as_str().unwrap())
        .collect();
    let rows: Vec<Vec<Vec<&str>>> = table.iter().map(|name| row_words(name)).collect();
    let commands = commands_the_binary_answers_to();
    assert!(
        commands.len() > 100,
        "the binary answers to only {} commands: {commands:?}",
        commands.len()
    );

    let with_a_row: Vec<&[String]> = rows
        .iter()
        .flat_map(|row| stands_for(row, &commands))
        .collect();
    let missing: Vec<String> = commands
        .iter()
        .filter(|command| !with_a_row.contains(&command.as_slice()))
        .map(|command| format!("  - `{}`", command.join(" ")))
        .collect();
    assert!(
        missing.is_empty(),
        "the binary answers to {} command(s) that `schema`'s command table leaves out. \
         Give each a row in the `commands!` table in crates/loveletter-cli/src/commands.rs, \
         saying what it is for:\n{}",
        missing.len(),
        missing.join("\n")
    );

    let stale: Vec<String> = table
        .iter()
        .zip(&rows)
        .filter(|(_, row)| stands_for(row, &commands).is_empty())
        .map(|(name, _)| format!("  - `{name}`"))
        .collect();
    assert!(
        stale.is_empty(),
        "`schema`'s command table has {} row(s) for commands that the binary does not answer \
         to. Rename each row after its command, or remove it:\n{}",
        stale.len(),
        stale.join("\n")
    );
}
