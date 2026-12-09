//! CLI e2e: the README names every command that the binary answers to and
//! every template that it ships, so that a person or an agent who reads it
//! learns the whole tool. `the_readme_commands_run` (in `cli`) proves that
//! the commands in the README still work; this test proves that none is
//! missing. It reads the command table of the binary (`schema`) and
//! `template list`, never the source of the CLI. The blackbox UI layer cannot
//! own this test, because the README is not on screen.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use assert_cmd::Command;
use serde_json::Value;

fn result(args: &[&str]) -> Value {
    let out = Command::cargo_bin("loveletter")
        .expect("binary built by cargo test")
        .args(args)
        .assert()
        .success();
    let reply: Value = serde_json::from_slice(&out.get_output().stdout).unwrap();
    assert_eq!(reply["ok"], true, "{args:?}: {reply}");
    reply["result"].clone()
}

/// The path of a command: the words that name it before its arguments.
/// `font join check --top <n>` is `font join check`. A word of choices
/// (`font join on|off`) counts by its first choice, `font join on`.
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

/// One section of the README: its heading and the code that it shows, which is
/// every `sh` line and every code span. Line breaks inside a span are read as
/// spaces, because a span may wrap: `font\nadd-template`.
struct Section {
    heading: String,
    code: Vec<String>,
}

fn sections(readme: &str) -> Vec<Section> {
    let mut sections = vec![Section {
        heading: "the introduction".to_owned(),
        code: Vec::new(),
    }];
    let mut prose = String::new();
    let mut in_block = false;
    let flush = |prose: &mut String, section: &mut Section| {
        let mut spans = prose.split('`');
        spans.next();
        // Every other piece between backticks is a code span.
        while let Some(span) = spans.next() {
            section
                .code
                .push(span.split_whitespace().collect::<Vec<_>>().join(" "));
            spans.next();
        }
        prose.clear();
    };
    for line in readme.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            in_block = !in_block;
            continue;
        }
        let section = sections.last_mut().unwrap();
        if in_block {
            section
                .code
                .push(line.split_whitespace().collect::<Vec<_>>().join(" "));
        } else if trimmed.starts_with('#') {
            flush(&mut prose, section);
            sections.push(Section {
                heading: trimmed.to_owned(),
                code: Vec::new(),
            });
        } else {
            prose.push_str(line);
            prose.push('\n');
        }
    }
    flush(&mut prose, sections.last_mut().unwrap());
    sections
}

/// Whether a piece of code names the words as a whole. `font join mark` is not
/// named by `font join marks`, nor is `check` named by `--check`.
fn names(code: &str, words: &str) -> bool {
    code.match_indices(words).any(|(at, _)| {
        let before = code[..at].chars().next_back();
        let after = code[at + words.len()..].chars().next();
        before.is_none_or(char::is_whitespace)
            && after.is_none_or(|c| !(c.is_alphanumeric() || c == '-' || c == '_'))
    })
}

fn named_in<'a>(sections: &'a [Section], words: &str) -> Vec<&'a str> {
    sections
        .iter()
        .filter(|s| s.code.iter().any(|code| names(code, words)))
        .map(|s| s.heading.as_str())
        .collect()
}

#[test]
fn every_command_is_in_the_readme() {
    let readme =
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../README.md"))
            .unwrap();
    let sections = sections(&readme);

    let schema = crate::schema();
    let mut commands: Vec<(String, String)> = Vec::new();
    for row in schema["commands"]
        .as_array()
        .expect("schema lists commands")
    {
        let path = command_path(row["name"].as_str().unwrap());
        if !commands.iter().any(|(p, _)| *p == path) {
            let description = row["description"].as_str().unwrap_or_default();
            let first = description.split(". ").next().unwrap_or_default();
            commands.push((path, first.trim_end_matches('.').to_owned()));
        }
    }
    assert!(
        commands.len() > 100,
        "the command table shrank to {}",
        commands.len()
    );
    let templates: Vec<String> = result(&["template", "list"])["templates"]
        .as_array()
        .expect("template list lists templates")
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_owned())
        .collect();

    // The section that names most of the commands is the list of commands in
    // the README. Every command belongs there, whatever the list is called.
    let list = sections
        .iter()
        .map(|s| {
            let named = commands
                .iter()
                .filter(|(path, _)| s.code.iter().any(|code| names(code, path)))
                .count();
            (named, s.heading.as_str())
        })
        .max_by_key(|(named, _)| *named)
        .filter(|(named, _)| named * 2 > commands.len())
        .map(|(_, heading)| heading);
    let add_to = list.map_or_else(
        || "a section listing every command by what it is for".to_owned(),
        |heading| heading.to_owned(),
    );

    let mut missing = Vec::new();
    for (path, description) in &commands {
        if !named_in(&sections, path).is_empty() {
            continue;
        }
        let mut belongs = format!("\n      add it to {add_to}");
        // Also check the place where the related commands are taught: the
        // sections that name the most commands that share the first two words
        // or more (`font join frob` beside `font join check`).
        let words: Vec<&str> = path.split(' ').collect();
        for k in (2..words.len()).rev() {
            let prefix = format!("{} ", words[..k].join(" "));
            let mut counts: Vec<(usize, &str)> = Vec::new();
            for (other, _) in commands.iter().filter(|(o, _)| o.starts_with(&prefix)) {
                for heading in named_in(&sections, other) {
                    if Some(heading) == list {
                        continue;
                    }
                    match counts.iter_mut().find(|(_, h)| *h == heading) {
                        Some((n, _)) => *n += 1,
                        None => counts.push((1, heading)),
                    }
                }
            }
            if !counts.is_empty() {
                counts.sort_by_key(|(n, _)| std::cmp::Reverse(*n));
                let taught: Vec<&str> = counts.iter().take(2).map(|(_, h)| *h).collect();
                belongs.push_str(&format!(
                    ", and teach it beside the other `{}…` commands, under {}",
                    prefix,
                    taught.join(" or ")
                ));
                break;
            }
        }
        missing.push(format!("  - `{path}`: {description}{belongs}"));
    }
    for template in &templates {
        if named_in(&sections, template).is_empty() {
            let headings = templates
                .iter()
                .flat_map(|t| named_in(&sections, t))
                .collect::<std::collections::BTreeSet<_>>();
            missing.push(format!(
                "  - template `{template}`\n      add it beside the other templates, under {}",
                headings.into_iter().collect::<Vec<_>>().join(" or ")
            ));
        }
    }
    assert!(
        missing.is_empty(),
        "README.md does not name {} of what the binary offers (`loveletter schema`'s \
         command table and `loveletter template list`). Name each in a code span or a \
         `sh` line, where a reader looking for it would look:\n{}",
        missing.len(),
        missing.join("\n")
    );
}
