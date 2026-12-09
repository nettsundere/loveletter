//! CLI blackbox test: `schema` lists every command's arguments beside its
//! row of the command table, each with a kind, its help, its default and its
//! choices, read from the parser itself. The apps draw the command sheet
//! (Font › More Commands…) from these, so an agent and a person see the same
//! flags.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use assert_cmd::Command;
use serde_json::Value;

use crate::schema;

/// The row of the command table whose name starts with `command` and a
/// space or an argument.
fn row<'a>(schema: &'a Value, command: &str) -> &'a Value {
    schema["commands"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| {
            let name = r["name"].as_str().unwrap();
            name == command || name.starts_with(&format!("{command} "))
        })
        .unwrap_or_else(|| panic!("no row for {command}"))
}

fn argument<'a>(schema: &'a Value, command: &str, id: &str) -> &'a Value {
    row(schema, command)["arguments"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["id"] == id)
        .unwrap_or_else(|| panic!("{command} lists no argument {id}"))
}

#[test]
fn every_command_lists_its_arguments() {
    let schema = schema();
    let kinds = [
        "glyph",
        "open_path",
        "save_path",
        "folder",
        "choice",
        "flag",
        "number",
        "json",
        "text",
    ];
    for row in schema["commands"].as_array().unwrap() {
        let arguments = row["arguments"]
            .as_array()
            .unwrap_or_else(|| panic!("{} lists no arguments", row["name"]));
        for a in arguments {
            assert!(
                kinds.contains(&a["kind"].as_str().unwrap()),
                "{}: {a}",
                row["name"]
            );
            // The flags that every command takes are listed once, apart.
            assert_ne!(a["id"], "font", "{}", row["name"]);
            assert_ne!(a["id"], "help", "{}", row["name"]);
        }
    }
}

#[test]
fn each_argument_has_the_kind_that_its_control_needs() {
    let schema = schema();
    let name = argument(&schema, "glyph set-components", "name");
    assert_eq!(name["kind"], "glyph");
    assert_eq!(name["position"], 1);
    assert_eq!(name["flag"], Value::Null);
    assert_eq!(name["required"], true);
    let components = argument(&schema, "glyph set-components", "components");
    assert_eq!(components["kind"], "json");
    assert_eq!(components["flag"], "--components");
    assert!(
        components["help"]
            .as_str()
            .unwrap()
            .starts_with("The parts, as a JSON array"),
        "{components}"
    );
    // The kind comes from the argument's type, not from its name: the
    // `glyph` of `glyph restore` holds a whole glyph as JSON, the `out` of
    // `font release` is a folder, and `--save-frequency` reads a file.
    assert_eq!(argument(&schema, "glyph restore", "glyph")["kind"], "json");
    assert_eq!(argument(&schema, "font release", "out")["kind"], "folder");
    assert_eq!(
        argument(&schema, "font coverage", "save_frequency")["kind"],
        "open_path"
    );
    assert_eq!(
        argument(&schema, "font compare", "sheet")["kind"],
        "save_path"
    );
    assert_eq!(argument(&schema, "font specimen", "web")["kind"], "folder");
    assert_eq!(argument(&schema, "render glyph", "name")["kind"], "glyph");
    assert_eq!(argument(&schema, "glyph link", "to")["kind"], "glyph");
    assert_eq!(
        argument(&schema, "glyph set-skeleton", "strokes")["kind"],
        "json"
    );
    assert_eq!(
        argument(&schema, "font foreground", "out")["kind"],
        "save_path"
    );
    assert_eq!(
        argument(&schema, "font likeness", "against")["kind"],
        "open_path"
    );
    // A command whose own argument is a word of choices lists it.
    let state = argument(&schema, "font vertical", "state");
    assert_eq!(state["kind"], "choice");
    assert_eq!(state["choices"], serde_json::json!(["on", "off"]));
    let face = argument(&schema, "font likeness", "face");
    assert_eq!(face["kind"], "number");
    assert_eq!(face["default"], "0");
    assert_eq!(face["required"], false);
    let license = argument(&schema, "font release", "license");
    assert_eq!(license["kind"], "choice");
    assert_eq!(license["choices"], serde_json::json!(["ofl"]));
    assert_eq!(
        argument(&schema, "font join style", "reset")["kind"],
        "flag"
    );
    let tags = argument(&schema, "font set-classification", "tags");
    assert_eq!(tags["many"], true);
    assert_eq!(tags["delimiter"], ",");
    let left = argument(&schema, "kern set", "left");
    assert_eq!(left["kind"], "glyph");
}

#[test]
fn the_flags_that_every_command_takes_are_listed_once() {
    let schema = schema();
    let global = schema["global_arguments"].as_array().unwrap();
    let find = |flag: &str| {
        global
            .iter()
            .find(|a| a["flag"] == flag)
            .unwrap_or_else(|| panic!("no global {flag}"))
    };
    assert_eq!(find("--font")["kind"], "open_path");
    assert_eq!(find("--dry-run")["kind"], "flag");
    assert_eq!(find("--in-style")["kind"], "text");
    assert_eq!(find("--wait")["kind"], "number");
    assert!(global.iter().all(|a| a["id"] != "help"));
}

/// The arguments that `schema` lists are the ones that the command takes:
/// a command line built from them alone runs.
#[test]
fn a_command_line_built_from_the_schema_runs() {
    let schema = schema();
    let dir = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let font = dir.path().join("f");
    let loveletter = |args: &[&str]| {
        let out = Command::cargo_bin("loveletter")
            .unwrap()
            .env("LOVELETTER_CONFIG_DIR", config.path())
            .args(args)
            .output()
            .unwrap();
        let v: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(v["ok"], true, "{args:?}: {v}");
        v["result"].clone()
    };
    loveletter(&[
        "font",
        "new",
        font.to_str().unwrap(),
        "--family",
        "Demo",
        "--template",
        "latin-basic",
    ]);
    let ds = font.join("Demo.designspace");
    let brief = argument(&schema, "font set-brief", "brief");
    assert_eq!(brief["position"], 1);
    loveletter(&[
        "--font",
        ds.to_str().unwrap(),
        "font",
        "set-brief",
        "A text face for long reading",
    ]);
    let flag = argument(&schema, "font set-classification", "category")["flag"]
        .as_str()
        .unwrap();
    loveletter(&[
        "--font",
        ds.to_str().unwrap(),
        "font",
        "set-classification",
        flag,
        "serif",
    ]);
    let info = loveletter(&["--font", ds.to_str().unwrap(), "font", "info"]);
    assert_eq!(info["brief"], "A text face for long reading");
    assert_eq!(info["classification"]["category"], "serif");
}

/// The arguments of every row, each with the command that takes it, such as
/// `glyph set-components components`.
fn every_argument(schema: &Value) -> Vec<(String, &Value)> {
    let mut all = Vec::new();
    for row in schema["commands"].as_array().unwrap() {
        let command = command_of(row["name"].as_str().unwrap());
        for a in row["arguments"].as_array().unwrap() {
            all.push((format!("{command} {}", a["id"].as_str().unwrap()), a));
        }
    }
    for a in schema["global_arguments"].as_array().unwrap() {
        all.push((format!("--{}", a["id"].as_str().unwrap()), a));
    }
    all.sort_by(|a, b| a.0.cmp(&b.0));
    all.dedup_by(|a, b| a.0 == b.0);
    all
}

/// The words of a row that name its command, as the command sheet names it.
fn command_of(row: &str) -> String {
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

/// `--help` and the command sheet say what every argument is: the sheet
/// shows the help as the field's tooltip, and a screen reader reads its
/// first sentence as the field's name. A new argument lands with its help.
#[test]
fn every_argument_says_what_it_is() {
    let schema = schema();
    let without: Vec<String> = every_argument(&schema)
        .into_iter()
        .filter(|(_, a)| a["help"].as_str().unwrap().trim().is_empty())
        .map(|(name, _)| name)
        .collect();
    assert!(
        without.is_empty(),
        "these arguments have no help. Write a doc comment above each field \
         in crates/loveletter-cli/src/main.rs. Its first sentence says what \
         the argument is, such as `/// The glyph to delete.`:\n{}",
        without.join("\n")
    );
}

/// An argument's kind comes from its type, so a name can no longer guess
/// it wrong. The names that the command line has always used still say what
/// an argument holds, so a name and a type that disagree are a mistake:
/// usually a new argument that kept the plain `String` or `PathBuf`.
#[test]
fn an_argument_named_for_a_glyph_or_a_file_has_the_type_that_says_so() {
    let schema = schema();
    let mut disagree = Vec::new();
    for (name, a) in every_argument(&schema) {
        let mut words = name.split(' ');
        let first = words.next().unwrap_or_default();
        let id = a["id"].as_str().unwrap();
        let kind = a["kind"].as_str().unwrap();
        let help = a["help"].as_str().unwrap();
        let names_a_glyph = matches!(id, "glyph" | "glyphs")
            || (first == "glyph" && matches!(id, "name" | "names" | "part" | "parts" | "base"))
            || (first == "kern" && matches!(id, "left" | "right"));
        if names_a_glyph && !matches!(kind, "glyph" | "json") {
            disagree.push(format!("{name} is {kind}: give it the type GlyphName"));
        }
        if id == "out" && !matches!(kind, "save_path" | "folder") {
            disagree.push(format!(
                "{name} is {kind}: give it the type WrittenPath, or FolderPath for a folder"
            ));
        }
        if matches!(id, "dir" | "dirs" | "folder") && kind != "folder" {
            disagree.push(format!("{name} is {kind}: give it the type FolderPath"));
        }
        if help.contains("JSON") && kind == "text" {
            disagree.push(format!(
                "{name} is {kind}: its help says JSON, so give it the type JsonText"
            ));
        }
    }
    assert!(
        disagree.is_empty(),
        "these arguments have a type that their name or help disagrees with. \
         The types are in crates/loveletter-cli/src/arguments.rs:\n{}",
        disagree.join("\n")
    );
}

/// `schema` lists what the parser asks of a combination of arguments: the
/// arguments that rule each other out, the ones that need another, the
/// ones that another can stand in for, and the groups. The command sheet
/// greys out a field that a filled one rules out, and refuses a missing
/// pair before it runs the command.
#[test]
fn schema_lists_what_each_argument_needs_and_rules_out() {
    let schema = schema();
    // A conflict goes both ways, whichever argument names it.
    let reset = argument(&schema, "font join style", "reset");
    for id in [
        "low",
        "high",
        "mid",
        "low_angle",
        "high_angle",
        "mid_angle",
        "overlap",
    ] {
        assert!(
            reset["conflicts_with"]
                .as_array()
                .unwrap()
                .contains(&Value::from(id)),
            "{reset}"
        );
        let other = argument(&schema, "font join style", id);
        assert_eq!(
            other["conflicts_with"],
            serde_json::json!(["reset"]),
            "{other}"
        );
    }
    // Each of a pair needs the other.
    assert_eq!(
        argument(&schema, "glyph position-form", "of")["requires"],
        serde_json::json!(["position"])
    );
    assert_eq!(
        argument(&schema, "glyph position-form", "position")["requires"],
        serde_json::json!(["of"])
    );
    assert_eq!(
        argument(&schema, "glyph compose-from-letter", "bar_at")["requires"],
        serde_json::json!(["add_bar"])
    );
    // A name left out needs `--all` instead.
    let names = argument(&schema, "glyph show", "names");
    assert_eq!(names["required"], false);
    assert_eq!(names["required_unless"], serde_json::json!(["all"]));
    // An argument that needs a group needs any one of its arguments.
    assert_eq!(
        argument(&schema, "font reading sheets", "reference_only")["requires"],
        serde_json::json!(["reference"])
    );
    let groups = row(&schema, "font reading sheets")["groups"]
        .as_array()
        .unwrap();
    let reference = groups.iter().find(|g| g["id"] == "reference").unwrap();
    assert_eq!(
        reference["arguments"],
        serde_json::json!(["against", "before"])
    );
    assert_eq!(reference["multiple"], false);
    // `batch` needs one of its two kinds of change, and takes one at most.
    let batch = row(&schema, "batch")["groups"].as_array().unwrap();
    assert_eq!(
        batch,
        &vec![serde_json::json!({
            "id": "changes",
            "arguments": ["ops", "commands"],
            "required": true,
            "multiple": false
        })]
    );
    // Every id that a row names is one of its arguments or groups.
    for row in schema["commands"].as_array().unwrap() {
        let arguments = row["arguments"].as_array().unwrap();
        let mut known: Vec<&str> = arguments
            .iter()
            .map(|a| a["id"].as_str().unwrap())
            .collect();
        known.extend(
            row["groups"]
                .as_array()
                .unwrap()
                .iter()
                .map(|g| g["id"].as_str().unwrap()),
        );
        for a in arguments {
            for key in ["conflicts_with", "requires", "required_unless"] {
                for id in a[key].as_array().unwrap() {
                    assert!(
                        known.contains(&id.as_str().unwrap()),
                        "{}: {a}",
                        row["name"]
                    );
                }
            }
        }
    }
}

/// The parser refuses the combinations that `schema` names, so the form's
/// checks before Run agree with the command's own.
#[test]
fn the_parser_refuses_what_schema_says_it_needs() {
    let refused = |args: &[&str]| {
        let out = Command::cargo_bin("loveletter")
            .unwrap()
            .args(args)
            .output()
            .unwrap();
        let v: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(v["ok"], false, "{args:?}: {v}");
        assert_eq!(v["error"]["code"], "usage", "{args:?}: {v}");
    };
    refused(&["glyph", "position-form", "a", "--of", "b"]);
    refused(&["font", "join", "style", "--reset", "--low", "100"]);
    refused(&["glyph", "show"]);
    refused(&["batch"]);
    // `--style` chooses the style of a specimen that `--web` writes, and a
    // site check has none.
    refused(&["font", "specimen", "--check", "site.css", "--style", "Bold"]);
    assert_eq!(
        argument(&schema(), "font specimen", "style")["conflicts_with"],
        serde_json::json!(["check"])
    );
}
