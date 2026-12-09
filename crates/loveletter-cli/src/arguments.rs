//! Each command's arguments, as `schema` lists them beside the command
//! table. They are read from the parser's own definitions, so they cannot
//! drift from what the command line accepts. An app draws a form for any
//! command from them, and an agent learns every flag without `--help`.
//!
//! An argument's kind comes from the type that it parses to. A field of the
//! parser holds a [`GlyphName`], a [`JsonText`], a [`WrittenPath`] or a
//! [`FolderPath`] when its value is one, and `schema` reads that type back.
//! So the kind is stated once, where the argument is defined, and the
//! compiler keeps it with the value.

use std::any::TypeId;
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use clap::error::{ContextKind, ContextValue, ErrorKind};
use clap::{Arg, ArgAction, CommandFactory, ValueHint};

/// The name of a glyph of the font, such as `a` or `uni4E00`. Some commands
/// also take the character itself. `schema` lists an argument of this type
/// as a `glyph`, so a form offers the font's glyph names for it.
#[derive(Clone, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct GlyphName(pub String);

/// JSON text, or `@file` to read it from a file, or `@-` (some commands
/// also take `-`) to read it from the standard input. `schema` lists an
/// argument of this type as `json`.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct JsonText(pub String);

/// A file that the command writes. `schema` lists an argument of this type
/// as a `save_path`, so a form offers the save panel for it.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct WrittenPath(pub PathBuf);

/// A folder, which the command reads or writes into. `schema` lists an
/// argument of this type as a `folder`, so a form offers the open panel for
/// folders.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct FolderPath(pub PathBuf);

/// The text that an argument of these types holds reads as the `str` that
/// it wraps, so a command passes it on as it passed the plain text.
macro_rules! text_argument {
    ($name:ident) => {
        impl From<String> for $name {
            fn from(text: String) -> Self {
                $name(text)
            }
        }
        impl From<$name> for String {
            fn from(value: $name) -> Self {
                value.0
            }
        }
        impl $name {
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }
        impl std::ops::Deref for $name {
            type Target = str;
            fn deref(&self) -> &str {
                &self.0
            }
        }
        impl AsRef<str> for $name {
            fn as_ref(&self) -> &str {
                &self.0
            }
        }
        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                std::fmt::Display::fmt(&self.0, f)
            }
        }
        // Written as the value alone, so a message that shows the value
        // reads as it did when the argument was plain text.
        impl std::fmt::Debug for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                std::fmt::Debug::fmt(&self.0, f)
            }
        }
        impl serde::Serialize for $name {
            fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                self.0.serialize(s)
            }
        }
        impl PartialEq<str> for $name {
            fn eq(&self, other: &str) -> bool {
                self.0 == other
            }
        }
        impl PartialEq<&str> for $name {
            fn eq(&self, other: &&str) -> bool {
                self.0 == *other
            }
        }
        impl PartialEq<String> for $name {
            fn eq(&self, other: &String) -> bool {
                self.0 == *other
            }
        }
        impl PartialEq<$name> for String {
            fn eq(&self, other: &$name) -> bool {
                *self == other.0
            }
        }
    };
}

/// The path that an argument of these types holds reads as the `Path` that
/// it wraps.
macro_rules! path_argument {
    ($name:ident) => {
        impl From<OsString> for $name {
            fn from(path: OsString) -> Self {
                $name(PathBuf::from(path))
            }
        }
        impl From<$name> for PathBuf {
            fn from(value: $name) -> Self {
                value.0
            }
        }
        impl std::ops::Deref for $name {
            type Target = Path;
            fn deref(&self) -> &Path {
                &self.0
            }
        }
        impl AsRef<Path> for $name {
            fn as_ref(&self) -> &Path {
                &self.0
            }
        }
        // Written as the value alone, so a message that shows the value
        // reads as it did when the argument was plain text.
        impl std::fmt::Debug for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                std::fmt::Debug::fmt(&self.0, f)
            }
        }
        impl serde::Serialize for $name {
            fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                self.0.serialize(s)
            }
        }
    };
}

text_argument!(GlyphName);
text_argument!(JsonText);
path_argument!(WrittenPath);
path_argument!(FolderPath);

/// The plain values of a list of arguments, such as the glyph names that a
/// command passes on as strings.
pub fn plain<T: Into<U>, U>(values: Vec<T>) -> Vec<U> {
    values.into_iter().map(Into::into).collect()
}

/// What an argument holds, so that a form can offer the control that fits
/// it: a field that completes glyph names, an open or a save panel, a menu
/// of choices, a check box, a number field, a text field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ArgumentKind {
    /// The name of a glyph in the font, such as `a` or `uni4E00`.
    Glyph,
    /// A file that the command reads.
    OpenPath,
    /// A file that the command writes.
    SavePath,
    /// A folder.
    Folder,
    /// One of the values listed in `choices`.
    Choice,
    /// A switch: given or not, with no value.
    Flag,
    /// A number.
    Number,
    /// JSON text, or `@file` to read it from a file.
    Json,
    /// Any other text.
    Text,
}

/// One argument of a command.
#[derive(Debug, Clone, serde::Serialize, schemars::JsonSchema)]
pub struct Argument {
    /// The parser's name for the argument, such as `components`.
    pub id: String,
    /// The flag that passes it, such as `--components`. `null` for an
    /// argument that is given by its place on the line.
    pub flag: Option<String>,
    /// For an argument given by its place: its place among those, from 1.
    pub position: Option<usize>,
    pub kind: ArgumentKind,
    /// What the argument does, as `--help` says it.
    pub help: String,
    /// The caption that a person reads for it, where the parser's name reads
    /// as code (`ids_file`, `of`, `box_at`). `null` when the name reads as a
    /// word already; the command sheet then makes the caption from the name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// The word that `--help` shows for its value, such as `SECONDS`.
    pub value_name: Option<String>,
    /// Whether the command needs it always. An argument that the command
    /// needs only without another says `false` and names the others in
    /// `required_unless`.
    pub required: bool,
    /// The value that the command takes when the argument is left out.
    pub default: Option<String>,
    /// The values that it takes, for a `choice`.
    pub choices: Vec<String>,
    /// Whether it takes more than one value.
    pub many: bool,
    /// The character that separates several values in one, such as `,`.
    pub delimiter: Option<char>,
    /// The arguments that the command refuses together with this one, each
    /// by its `id`. The list goes both ways: when one argument rules out
    /// another, each lists the other. The arguments of a group that takes
    /// one at most are listed in the row's `groups`.
    pub conflicts_with: Vec<String>,
    /// What the command needs as well when this argument is given, each by
    /// its `id`: an argument, or a group of the row's `groups`, which any one
    /// of its arguments satisfies.
    pub requires: Vec<String>,
    /// When this argument is left out, the command needs one of these
    /// instead, each by its `id`.
    pub required_unless: Vec<String>,
}

/// A group of a command's arguments that the parser treats together.
#[derive(Debug, Clone, serde::Serialize, schemars::JsonSchema)]
pub struct Group {
    /// The parser's name for the group, as an argument's `requires` names
    /// it.
    pub id: String,
    /// Its arguments, each by its `id`.
    pub arguments: Vec<String>,
    /// Whether the command needs at least one of them.
    pub required: bool,
    /// Whether several of them may be given together. When not, the
    /// command takes one of them at most.
    pub multiple: bool,
}

/// A command's arguments and groups, as `schema` lists them in its row.
#[derive(Debug, Clone, Default)]
pub struct CommandArguments {
    pub arguments: Vec<Argument>,
    pub groups: Vec<Group>,
}

/// The parser's tree of commands, built so that every argument carries the
/// settings that the parser gives it while parsing (the number of values,
/// the global flags copied down).
fn built() -> clap::Command {
    let mut root = crate::Cli::command();
    root.build();
    root
}

/// The flags that every command takes (`--font`, `--in-style`, `--dry-run`…).
pub fn global_arguments() -> Vec<Argument> {
    let root = built();
    let positions = positions(&root);
    root.get_arguments()
        .filter(|a| shown(a))
        .map(|a| describe(a, &positions))
        .collect()
}

/// The arguments and groups of the command that a row of the command table
/// names, such as `glyph set-components <name> --components <json>`, or
/// `None` when the parser has no such command. A word of choices (`font join
/// on|off`) names the command by its first choice. The flags that every
/// command takes are left out; [`global_arguments`] lists them.
pub fn arguments_of(row: &str) -> Option<CommandArguments> {
    let root = built();
    let mut command = &root;
    let path = command_path(row);
    for (at, word) in path.iter().enumerate() {
        command = match command.find_subcommand(word) {
            Some(sub) => sub,
            // A word of choices names a value of the command's own argument
            // when no command of that name follows: `font vertical on|off`.
            None if at + 1 == path.len() && choice_word(row) == Some(word.as_str()) => break,
            None => return None,
        };
    }
    let positions = positions(command);
    let own: Vec<&Arg> = command
        .get_arguments()
        .filter(|a| shown(a) && !a.is_global_set())
        .collect();
    let mut arguments: Vec<Argument> = own.iter().map(|a| describe(a, &positions)).collect();
    let command_name = path.join(" ");
    for argument in &mut arguments {
        argument.label = caption_label(&command_name, &argument.id).map(str::to_owned);
    }

    // The parser lists what an argument rules out on that argument only, and
    // refuses the pair whichever side names the other.
    let ids: Vec<String> = own.iter().map(|a| a.get_id().to_string()).collect();
    for (at, arg) in own.iter().enumerate() {
        for other in command.get_arg_conflicts_with(arg) {
            let other = other.get_id().to_string();
            if let Some(there) = ids.iter().position(|id| *id == other) {
                add(&mut arguments[at].conflicts_with, &other);
                add(&mut arguments[there].conflicts_with, &ids[at]);
            }
        }
    }

    let needs = needs(command, &own);
    for argument in &mut arguments {
        if let Some(requires) = needs.requires.get(&argument.id) {
            argument.requires.clone_from(requires);
        }
        if let Some(unless) = needs.required_unless.get(&argument.id) {
            argument.required_unless.clone_from(unless);
        }
    }

    let required_groups: Vec<&String> = arguments.iter().flat_map(|a| &a.requires).collect();
    let groups = command
        .get_groups()
        .map(|group| {
            let mut group = group.clone();
            Group {
                id: group.get_id().to_string(),
                arguments: group.get_args().map(ToString::to_string).collect(),
                required: group.is_required_set(),
                multiple: group.is_multiple(),
            }
        })
        // A group that neither asks for one of its arguments nor limits them
        // to one, and that no argument needs, changes nothing in what the
        // command takes: the parser gives one to every set of arguments.
        .filter(|g| g.required || !g.multiple || required_groups.contains(&&g.id))
        .collect();
    Some(CommandArguments { arguments, groups })
}

fn add(list: &mut Vec<String>, id: &str) {
    if !list.iter().any(|i| i == id) {
        list.push(id.to_owned());
    }
}

/// The words of a row that name its command: those before its arguments.
/// `font join check --top <n>` is `font join check`; a word of choices
/// (`font join on|off`) counts by its first choice.
pub fn command_path(row: &str) -> Vec<String> {
    let mut words = Vec::new();
    for word in row.split_whitespace() {
        if word.starts_with(['<', '-', '[', '|']) {
            break;
        }
        if let Some((first, _)) = word.split_once('|') {
            words.push(first.to_owned());
            break;
        }
        words.push(word.to_owned());
    }
    words
}

/// The first choice of the word of choices that ends a row's command words,
/// as in `font vertical on|off`, if the row has one.
fn choice_word(row: &str) -> Option<&str> {
    row.split_whitespace()
        .take_while(|w| !w.starts_with(['<', '-', '[', '|']))
        .find_map(|w| w.split_once('|').map(|(first, _)| first))
}

/// Whether a form shows the argument: not `--help`, and not one that the
/// parser hides.
fn shown(arg: &Arg) -> bool {
    arg.get_id() != "help" && !arg.is_hide_set()
}

/// The ids of the arguments given by their place, in order.
fn positions(command: &clap::Command) -> Vec<String> {
    command
        .get_positionals()
        .map(|a| a.get_id().to_string())
        .collect()
}

fn describe(arg: &Arg, positions: &[String]) -> Argument {
    let id = arg.get_id().to_string();
    let takes_values = arg.get_action().takes_values();
    let help = arg
        .get_long_help()
        .or(arg.get_help())
        .map(|h| {
            h.to_string()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        })
        .unwrap_or_default();
    let choices: Vec<String> = if takes_values {
        arg.get_possible_values()
            .iter()
            .filter(|v| !v.is_hide_set())
            .map(|v| v.get_name().to_owned())
            .collect()
    } else {
        Vec::new()
    };
    let default = if takes_values && !arg.get_default_values().is_empty() {
        let separator = arg
            .get_value_delimiter()
            .map(String::from)
            .unwrap_or_else(|| " ".to_owned());
        Some(
            arg.get_default_values()
                .iter()
                .map(|v| v.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join(&separator),
        )
    } else {
        None
    };
    let many = takes_values
        && (matches!(arg.get_action(), ArgAction::Append)
            || arg.get_num_args().is_some_and(|n| n.max_values() > 1));
    Argument {
        flag: arg.get_long().map(|l| format!("--{l}")),
        position: positions.iter().position(|p| *p == id).map(|i| i + 1),
        kind: kind(arg, !choices.is_empty()),
        help,
        label: None,
        value_name: arg
            .get_value_names()
            .and_then(|names| names.first())
            .map(|n| n.to_string()),
        required: arg.is_required_set(),
        default,
        choices,
        many,
        delimiter: arg.get_value_delimiter(),
        conflicts_with: Vec::new(),
        requires: Vec::new(),
        required_unless: Vec::new(),
        id,
    }
}

/// The caption that a person reads for an argument of a command, where the
/// parser's name for it reads as code. The key is the command's path and the
/// argument's name; a name that means different things in different commands
/// (`of`, `at`, `by`) takes a caption in each.
fn caption_label(command: &str, id: &str) -> Option<&'static str> {
    Some(match (command, id) {
        (_, "ids_file") => "Structure file",
        ("boxes add" | "boxes set" | "glyph hint", "box_at") => "Box",
        ("boxes add" | "boxes set", "at") => "Reading order",
        ("glyph alternate", "of") => "Stands in for",
        ("glyph set-locale-form" | "glyph position-form", "of") => "Base",
        ("glyph set-ligature", "of") => "Replaces",
        ("glyph place-mark" | "glyph add-part" | "glyph override add", "at") => "Place",
        ("glyph set-end", "at") => "End",
        ("glyph aperture", "by") => "Change",
        ("glyph override add", "by") => "Move",
        ("note resolve", "by") => "Answered by",
        _ => return None,
    })
}

/// The kind of an argument, from what the parser knows of it: whether it
/// takes a value, the values it lists, and the type it parses to.
fn kind(arg: &Arg, has_choices: bool) -> ArgumentKind {
    if !arg.get_action().takes_values() {
        return ArgumentKind::Flag;
    }
    if has_choices {
        return ArgumentKind::Choice;
    }
    let parses_to = arg.get_value_parser().type_id();
    let kinds = [
        (TypeId::of::<GlyphName>(), ArgumentKind::Glyph),
        (TypeId::of::<JsonText>(), ArgumentKind::Json),
        (TypeId::of::<WrittenPath>(), ArgumentKind::SavePath),
        (TypeId::of::<FolderPath>(), ArgumentKind::Folder),
    ];
    if let Some((_, kind)) = kinds.iter().find(|(t, _)| parses_to == *t) {
        return *kind;
    }
    if parses_to == TypeId::of::<PathBuf>() {
        return if arg.get_value_hint() == ValueHint::DirPath {
            ArgumentKind::Folder
        } else {
            ArgumentKind::OpenPath
        };
    }
    let numbers = [
        TypeId::of::<f64>(),
        TypeId::of::<f32>(),
        TypeId::of::<u8>(),
        TypeId::of::<u16>(),
        TypeId::of::<u32>(),
        TypeId::of::<u64>(),
        TypeId::of::<usize>(),
        TypeId::of::<i8>(),
        TypeId::of::<i16>(),
        TypeId::of::<i32>(),
        TypeId::of::<i64>(),
        TypeId::of::<isize>(),
    ];
    if numbers.iter().any(|n| parses_to == *n) {
        return ArgumentKind::Number;
    }
    ArgumentKind::Text
}

/// What each argument of a command needs beside it, by the ids of the
/// arguments and groups.
#[derive(Debug, Default)]
struct Needs {
    /// The arguments and groups that an argument needs when it is given.
    requires: BTreeMap<String, Vec<String>>,
    /// The arguments that each stand in for an argument left out.
    required_unless: BTreeMap<String, Vec<String>>,
}

/// What the parser asks of each argument of `command`. The parser keeps
/// `requires` and `required_unless_present` to itself, so `schema` asks it.
/// It parses a line with nothing on it, then a line with each argument
/// alone, and compares the arguments that each line misses. An argument
/// that a line misses only when another is given is one that the other
/// requires. An argument that the empty line misses and another's line does
/// not is one that the other stands in for.
fn needs(command: &clap::Command, own: &[&Arg]) -> Needs {
    let mut parser = command.clone();
    let names = missing_names(command);
    let named = |words: &str| names.iter().find(|n| n.words == words);
    let mut needs = Needs::default();
    let Some(bare) = missing(&mut parser, Vec::new()) else {
        return needs;
    };
    let positionals: Vec<&Arg> = command.get_positionals().collect();
    for arg in own {
        let id = arg.get_id().to_string();
        // An argument given by its place needs those before it on the line.
        let given: Vec<&Arg> = match positionals.iter().position(|p| p.get_id() == arg.get_id()) {
            Some(place) => positionals[..=place].to_vec(),
            None => vec![arg],
        };
        let line = given.iter().flat_map(|a| sample(a)).collect();
        let Some(misses) = missing(&mut parser, line) else {
            continue;
        };
        for words in misses.iter().filter(|w| !bare.contains(w)) {
            if let Some(name) = named(words) {
                add(needs.requires.entry(id.clone()).or_default(), &name.id);
            }
        }
        for words in bare.iter().filter(|w| !misses.contains(w)) {
            if let Some(name) = named(words)
                && !name.group
                && !given.iter().any(|g| g.get_id() == name.id.as_str())
            {
                add(
                    needs.required_unless.entry(name.id.clone()).or_default(),
                    &id,
                );
            }
        }
    }
    needs
}

/// An argument or a group, by the words that the parser names it with
/// when a line misses it.
struct MissingName {
    words: String,
    id: String,
    group: bool,
}

/// The words that the parser names each argument and group of `command`
/// with when a line misses it: `--against <AGAINST>`, `<NAMES>...`, or a
/// group as `<--ops <OPS>|--commands <COMMANDS>>`.
fn missing_names(command: &clap::Command) -> Vec<MissingName> {
    let mut names: Vec<MissingName> = command
        .get_arguments()
        .map(|a| MissingName {
            words: needed(&a.to_string()),
            id: a.get_id().to_string(),
            group: false,
        })
        .collect();
    for group in command.get_groups() {
        let members: Vec<String> = group
            .get_args()
            .filter_map(|id| command.get_arguments().find(|a| a.get_id() == id))
            .map(|a| {
                if a.is_positional() {
                    bare_name(a)
                } else {
                    a.to_string()
                }
            })
            .collect();
        names.push(MissingName {
            words: needed(&format!("<{}>", members.join("|"))),
            id: group.get_id().to_string(),
            group: true,
        });
    }
    names
}

/// The parser writes an argument that a line may leave out in square
/// brackets, and one that it needs in angle brackets. A missing argument is
/// always one that the line needs, so the words compare with angle brackets
/// alone.
fn needed(words: &str) -> String {
    words.replace('[', "<").replace(']', ">")
}

/// The name of an argument given by its place, as a group lists it: its
/// value name, without brackets.
fn bare_name(arg: &Arg) -> String {
    match arg.get_value_names() {
        Some([name]) => name.to_string(),
        Some(names) if !names.is_empty() => names
            .iter()
            .map(|n| format!("<{n}>"))
            .collect::<Vec<_>>()
            .join(" "),
        _ => arg.get_id().to_string(),
    }
}

/// The words that give `arg` a value that its parser takes: its flag, then
/// its first choice, `1` for a number, or `x`, as many times as it needs
/// values.
fn sample(arg: &Arg) -> Vec<String> {
    let mut words = Vec::new();
    if let Some(long) = arg.get_long() {
        words.push(format!("--{long}"));
    } else if let Some(short) = arg.get_short() {
        words.push(format!("-{short}"));
    }
    if arg.get_action().takes_values() {
        let value = match arg.get_possible_values().first() {
            Some(choice) => choice.get_name().to_owned(),
            None if kind(arg, false) == ArgumentKind::Number => "1".to_owned(),
            None => "x".to_owned(),
        };
        let count = arg.get_num_args().map_or(1, |n| n.min_values().max(1));
        words.extend(std::iter::repeat_n(value, count));
    }
    words
}

/// The arguments and groups that the parser says a line of `words` misses,
/// each as the parser names it (see [`needed`]). An empty list when the
/// parser takes the line, and `None` when it refuses the line for another
/// reason.
fn missing(parser: &mut clap::Command, words: Vec<String>) -> Option<Vec<String>> {
    let line = std::iter::once(parser.get_name().to_owned()).chain(words);
    match parser.try_get_matches_from_mut(line) {
        Ok(_) => Some(Vec::new()),
        Err(e) if e.kind() == ErrorKind::MissingRequiredArgument => {
            match e.get(ContextKind::InvalidArg) {
                Some(ContextValue::Strings(names)) => {
                    Some(names.iter().map(|n| needed(n)).collect())
                }
                Some(ContextValue::String(name)) => Some(vec![needed(name)]),
                _ => None,
            }
        }
        Err(_) => None,
    }
}
