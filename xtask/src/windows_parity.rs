//! `cargo xtask windows-parity`: the list of commands that wait for the
//! Windows app, kept in `crates/loveletter-ui-ids/src/command_controls.rs`,
//! and its ceiling in that crate's test. A command leaves the list once its
//! scenario passed in the Windows VM; this command takes it off and lowers
//! the ceiling to the list's new length, so that the list only shrinks.

use std::path::Path;

use anyhow::{Context, Result, bail};

const LIST_FILE: &str = "crates/loveletter-ui-ids/src/command_controls.rs";
const LIST_START: &str = "pub const COMMANDS_ON_MACOS_AND_LINUX_ONLY: &[&str] = &[";
const CEILING_FILE: &str = "crates/loveletter-ui-ids/tests/command_controls.rs";
const CEILING: &str = "const WAITING_FOR_WINDOWS_AT_MOST: usize = ";

pub fn run(root: &Path, done: &[String]) -> Result<()> {
    let list_path = root.join(LIST_FILE);
    let text = std::fs::read_to_string(&list_path)
        .with_context(|| format!("read {}", list_path.display()))?;
    let start = text
        .find(LIST_START)
        .with_context(|| format!("{LIST_FILE} holds no `{LIST_START}`"))?
        + LIST_START.len();
    let end = start
        + text[start..]
            .find("];")
            .with_context(|| format!("the list in {LIST_FILE} has no end"))?;
    let body = &text[start..end];
    let listed: Vec<&str> = body
        .lines()
        .filter_map(|line| {
            let line = line.trim();
            line.strip_prefix('"')?.strip_suffix("\",")
        })
        .collect();
    if done.is_empty() {
        for command in &listed {
            println!("{command}");
        }
        println!(
            "windows-parity: {} commands wait for the Windows app",
            listed.len()
        );
        return Ok(());
    }
    let unknown: Vec<&String> = done
        .iter()
        .filter(|c| !listed.contains(&c.as_str()))
        .collect();
    if !unknown.is_empty() {
        bail!(
            "these commands are not on the waiting list, so nothing changed: {}. \
             Run `cargo xtask windows-parity` to see the list.",
            unknown
                .iter()
                .map(|c| format!("`{c}`"))
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    let kept: String = body
        .lines()
        .filter(|line| {
            let line = line.trim();
            !done.iter().any(|c| line == format!("\"{c}\",").as_str())
        })
        .map(|line| format!("{line}\n"))
        .collect();
    let left = listed.len() - done.len();
    // rustfmt writes an empty list on one line, `&[];`.
    let kept = if left == 0 {
        String::new()
    } else {
        kept.trim_end_matches('\n').to_owned() + "\n"
    };
    let written = format!("{}{kept}{}", &text[..start], &text[end..]);
    std::fs::write(&list_path, written)
        .with_context(|| format!("write {}", list_path.display()))?;

    let ceiling_path = root.join(CEILING_FILE);
    let tests = std::fs::read_to_string(&ceiling_path)
        .with_context(|| format!("read {}", ceiling_path.display()))?;
    let at = tests
        .find(CEILING)
        .with_context(|| format!("{CEILING_FILE} holds no `{CEILING}`"))?
        + CEILING.len();
    let number_end = at
        + tests[at..]
            .find(';')
            .with_context(|| format!("the ceiling in {CEILING_FILE} has no end"))?;
    let tests = format!("{}{left}{}", &tests[..at], &tests[number_end..]);
    std::fs::write(&ceiling_path, tests)
        .with_context(|| format!("write {}", ceiling_path.display()))?;
    println!(
        "windows-parity: took {} off the list; {left} commands wait for the Windows app",
        done.len()
    );
    Ok(())
}
