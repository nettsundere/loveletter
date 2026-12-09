//! `batch --commands`: commands as a person types them, run as one change.
//!
//! Fixers record their work as commands (`glyph set-skeleton`, `glyph
//! compose --ids`, `glyph set-components`), and many of these have no op that
//! a person could write by hand. Run one by one on a family of 27,000 glyphs,
//! each command opens every style, saves it and lays out again what the edit
//! moved: 10 to 30 seconds a command. Here each style opens once. Each
//! command is parsed as the command line parses it and runs as it would on
//! its own, except that its ops wait in memory (see
//! [`loveletter_font::Session::stage`]). The next command is worked out from
//! the font as they left it. A shared edit reaches the other styles in
//! memory too. In the end each style saves once, and the change is one undo
//! step for the whole family. A command that fails stops the batch, and
//! nothing is saved.

use std::cell::RefCell;
use std::path::Path;
use std::sync::Arc;

use clap::{CommandFactory, FromArgMatches, parser::ValueSource};
use loveletter_font::{Error, ErrorCode, Font, Op, Result, Session};
use loveletter_format::{FontsToBorrowFrom, StagedFamily, UfoStore};
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::{Value, json};

use crate::commands::{to_value, with_styles};
use crate::{Cli, Command};

/// What the batch's own command line asked for.
pub(crate) struct Asked<'a> {
    pub actor: &'a str,
    /// `--only`: no command reaches the family's other styles.
    pub only: bool,
    pub no_rekern: bool,
    /// `--keep-existing`: a `glyph new` for a glyph already there is kept.
    pub keep_existing: bool,
    pub dry_run: bool,
}

/// The commands that run in a batch. Each edits the font through ops that it
/// works out from the font and its own arguments: a glyph, a kerning pair,
/// the voice, a group or a note. Three kern commands edit only with a flag
/// (see [`refused_because`]). A command that only reads, writes files of its
/// own, works from a picture, changes the font as a whole, or steps the
/// history does not run here.
const RUN_IN_A_BATCH: &[&str] = &[
    "batch",
    "glyph new",
    "glyph delete",
    "glyph derive",
    "glyph set-skeleton",
    "glyph set-pen",
    "glyph clear-pen",
    "glyph set-pen-scale",
    "glyph set-apex",
    "glyph join",
    "glyph set-end",
    "glyph set-role",
    "glyph set-width",
    "glyph set-advance",
    "glyph set-sidebearings",
    "glyph set-unicodes",
    "glyph set-anchors",
    "glyph alternate",
    "glyph set-locale-form",
    "glyph set-ligature",
    "glyph link",
    "glyph detach",
    "glyph add-part",
    "glyph remove-part",
    "glyph set-components",
    "glyph compose",
    "glyph compose-from-letter",
    "glyph redraw-ligature",
    "glyph position-form",
    "glyph draw-left-form",
    "glyph draw-wide-form",
    "glyph place-mark",
    "glyph remove-mark",
    "glyph add-shape",
    "glyph set-shapes",
    "glyph set-shaping",
    "glyph set-reordering",
    "glyph copy",
    "glyph bake",
    "glyph unbake",
    "glyph set-outline",
    "glyph fit-skeleton",
    "glyph override add",
    "glyph override clear",
    "glyph override absorb",
    "glyph add-stroke",
    "glyph delete-stroke",
    "glyph curve",
    "glyph move-handle",
    "glyph add-point",
    "glyph delete-point",
    "glyph aperture",
    "glyph restore",
    "glyph transform",
    "glyph flourish",
    "kern set",
    "kern delete",
    "kern auto",
    "kern voice set",
    "kern voice reset",
    "kern voice fit",
    "kern mark",
    "kern reference mark",
    "group set",
    "note add",
    "note resolve",
    "note reopen",
    "note delete",
];

/// Why the command at `path` cannot run in a batch, said of the command
/// (`only reads the font`), or `None` when it can. `leaf` holds the
/// command's own flags.
fn refused_because(path: &str, nested: bool, leaf: &clap::ArgMatches) -> Option<&'static str> {
    let flag = |id: &str| matches!(leaf.try_get_one::<bool>(id), Ok(Some(true)));
    match path {
        _ if nested => {
            return Some(
                "is a batch of commands, which cannot run inside another one (`batch --ops` can)",
            );
        }
        // These edit only with their flag; without it, they only read.
        "kern marks" if flag("teach") => return None,
        "kern reference show" if flag("set") => return None,
        "kern reference marks" if flag("clear") => return None,
        "kern marks" => return Some("only reads the font without --teach"),
        "kern reference show" => return Some("only reads the fonts without --set"),
        "kern reference marks" => return Some("only reads the marks without --clear"),
        "undo" | "redo" => {
            return Some("steps the history, which the batch writes once, when it saves");
        }
        "kern try" => return Some("only reads the font and writes a picture of its own"),
        _ if RUN_IN_A_BATCH.contains(&path) => return None,
        _ => {}
    }
    let entries: Vec<bool> = crate::commands::COMMANDS
        .iter()
        .filter(|c| command_path_of(c.name) == path)
        .map(|c| c.mutating)
        .collect();
    if !entries.iter().any(|mutating| *mutating) {
        return Some("only reads the font or does not touch it");
    }
    if path.starts_with("font ") {
        return Some(
            "changes the font as a whole or writes files of its own, as `font` commands do",
        );
    }
    Some("edits from a file, a picture or the whole family, which a batch does not hold in memory")
}

/// The words of a command table entry up to its first argument:
/// `glyph set-advance <name> --advance` is `glyph set-advance`.
fn command_path_of(name: &str) -> String {
    name.split_whitespace()
        .take_while(|w| {
            w.chars().next().is_some_and(|c| c.is_ascii_lowercase())
                && w.chars().all(|c| c.is_ascii_lowercase() || c == '-')
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// One command of the batch, parsed.
struct Entry {
    named: Named,
    /// The style that it runs in, as its place in the family.
    style: usize,
    only: bool,
    command: Command,
}

/// How the messages name a command.
struct Named {
    /// Where it stands: `command 3` in a JSON array, `line 7` in a text.
    place: String,
    /// Its words up to the first flag: `glyph set-skeleton uni9751`.
    words: String,
}

/// The family whose styles take the commands' ops while the batch runs.
struct Staging {
    family: StagedFamily,
    /// The style of the command that is running.
    style: usize,
    keep_existing: bool,
    /// The glyphs that `--keep-existing` kept.
    kept: Vec<String>,
    /// The fonts that `glyph copy --from` copied from, each read once.
    sources: FontsToBorrowFrom,
}

thread_local! {
    static STAGING: RefCell<Option<Staging>> = const { RefCell::new(None) };
}

/// Whether a batch of commands is running, so that an edit waits in memory.
pub(crate) fn running() -> bool {
    STAGING.with(|s| s.borrow().is_some())
}

/// Stage `op`, an edit of the command that is running, in its style. A shared
/// edit also reaches the family's other styles in memory, unless `only`.
pub(crate) fn stage(session: &mut Session<UfoStore>, op: Op, only: bool) -> Result<Value> {
    STAGING.with(|cell| {
        let mut staging = cell.borrow_mut();
        let Some(staging) = staging.as_mut() else {
            return Err(Error::new(
                ErrorCode::Internal,
                "an edit was staged with no batch running",
            ));
        };
        let op = if staging.keep_existing {
            let (mut ops, kept) = loveletter_font::ops::keep_existing(session.font(), vec![op]);
            staging.kept.extend(kept.iter().cloned());
            match ops.pop() {
                Some(op) => op,
                None => return Ok(json!({ "kept": kept, "reply": "unchanged" })),
            }
        } else {
            op
        };
        // The other styles take their shares first, worked out from this
        // style as it is before the edit.
        let styles = if !only && loveletter_font::family::is_shared(&op) {
            staging
                .family
                .carry_staged(staging.style, &op, session.font())
        } else {
            Vec::new()
        };
        let mut v = to_value(&session.stage(op)?)?;
        with_styles(&mut v, &styles, session.store())?;
        Ok(v)
    })
}

/// The font that `glyph copy --from <path>` copies from. A batch reads each
/// source once and keeps it for the copies that follow, while its files stay
/// as they were (see [`FontsToBorrowFrom`]). A command on its own reads it.
pub(crate) fn font_to_borrow_from(path: &Path) -> Result<Arc<Font>> {
    STAGING.with(|cell| match cell.borrow_mut().as_mut() {
        Some(staging) => staging.sources.open(path),
        None => FontsToBorrowFrom::default().open(path),
    })
}

/// Clears the batch's family when the batch ends, however it ends.
struct Running;

impl Drop for Running {
    fn drop(&mut self) {
        STAGING.with(|s| s.borrow_mut().take());
    }
}

/// Run the commands that `arg` holds on the family around `session`, as one
/// change labelled `label`.
pub(crate) fn run(
    session: Session<UfoStore>,
    arg: &str,
    label: Option<String>,
    asked: &Asked,
) -> Result<Value> {
    let (text, file) = read_commands(arg)?;
    let lines = command_lines(&text)?;
    if lines.is_empty() {
        return Err(
            Error::new(ErrorCode::Validation, "the batch has no commands")
                .with_hint("Write one command a line, or a JSON array of argument lists."),
        );
    }
    let (family, home) = StagedFamily::around(session, asked.actor, !asked.no_rekern)?;
    let entries = parsed(lines, &family, home, asked.only)?;
    let count = entries.len();
    STAGING.with(|s| {
        *s.borrow_mut() = Some(Staging {
            family,
            style: home,
            keep_existing: asked.keep_existing,
            kept: Vec::new(),
            sources: FontsToBorrowFrom::default(),
        })
    });
    let running = Running;
    let mut rows = Vec::with_capacity(count);
    for Entry {
        named,
        style,
        only,
        command,
    } in entries
    {
        let session = with_staging(|s| {
            s.style = style;
            s.family.take(style)
        });
        let mut session = session
            .and_then(|taken| taken)
            .map_err(|e| in_entry(e, &named))?;
        crate::commands::keep_in_style(only);
        let reply = match command {
            Command::Glyph(cmd) => crate::commands::glyph_command(&mut session, cmd, false),
            Command::Kern(cmd) => crate::commands::kern_command(&mut session, cmd, false),
            Command::Group(cmd) => crate::commands::group_command(&mut session, cmd, false),
            Command::Note(cmd) => {
                crate::commands::note_command(&mut session, cmd, asked.actor, false)
            }
            Command::Batch {
                ops: Some(ops),
                label,
                keep_existing,
                ..
            } => crate::commands::batch_of_ops(&mut session, &ops, label, keep_existing, false),
            _ => Err(Error::new(
                ErrorCode::Internal,
                "a command that does not run in a batch was let in",
            )),
        };
        let style = with_staging(|s| {
            s.family.put_back(style, session);
            s.family.style_name(style).to_owned()
        })?;
        let reply = reply.map_err(|e| in_entry(e, &named))?;
        rows.push(CommandReply {
            command: named.words,
            style,
            reply,
        });
    }
    let Some(mut staging) = STAGING.with(|s| s.borrow_mut().take()) else {
        return Err(Error::new(ErrorCode::Internal, "the batch lost its family"));
    };
    drop(running);
    let mut reply = BatchReply {
        commands: rows,
        kept: std::mem::take(&mut staging.kept),
        styles: Vec::new(),
        next_step: None,
        dry_run: asked.dry_run,
    };
    if asked.dry_run {
        reply.styles = staging
            .family
            .staged()
            .iter()
            .map(StyleEntry::from)
            .collect();
        return to_value(&reply);
    }
    let label = label.unwrap_or_else(|| match &file {
        Some(file) => format!("{count} commands from {file}"),
        None => format!("{count} commands"),
    });
    let saved = staging.family.commit(home, Some(label))?;
    reply.next_step = Some(next_step(&saved));
    reply.styles = saved.iter().map(StyleEntry::from).collect();
    to_value(&reply)
}

/// What `batch --commands` replies.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct BatchReply {
    /// Each command, in order.
    commands: Vec<CommandReply>,
    /// The glyphs that `--keep-existing` kept, which a `glyph new` would
    /// have added again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    kept: Vec<String>,
    /// What each style saved, or would save in a dry run, in the family's
    /// order. Only the styles that the commands changed are listed.
    styles: Vec<StyleEntry>,
    /// How to undo the batch, and which styles could not save their part.
    #[serde(skip_serializing_if = "Option::is_none")]
    next_step: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    dry_run: bool,
}

/// One command of the batch: its words, the style that it ran in, and the
/// reply that it gives when it runs on its own.
#[derive(Debug, Serialize, JsonSchema)]
struct CommandReply {
    command: String,
    style: String,
    reply: Value,
}

/// What one style saved, or would save in a dry run.
#[derive(Debug, Serialize, JsonSchema)]
struct StyleEntry {
    style: String,
    /// The style's history entry for its part of the batch.
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<u64>,
    /// How many glyphs the batch changed in the style.
    glyphs: usize,
    /// The style whose entry this part is carried from: undoing that entry
    /// there undoes this part too.
    #[serde(skip_serializing_if = "Option::is_none")]
    carried_from: Option<String>,
    /// How many kerning pairs moved, in a font whose kerning follows its
    /// shapes.
    #[serde(default, skip_serializing_if = "is_zero")]
    rekerned: usize,
    /// Why the style could not save its part.
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

impl From<&loveletter_format::StyleSaved> for StyleEntry {
    fn from(saved: &loveletter_format::StyleSaved) -> Self {
        StyleEntry {
            style: saved.style.clone(),
            id: saved.id,
            glyphs: saved.glyphs,
            carried_from: saved.carried_from.clone(),
            rekerned: saved.rekerned,
            error: saved.error.clone(),
        }
    }
}

/// What to do after the batch saved `saved`: how to undo it, and which
/// styles could not save their part.
fn next_step(saved: &[loveletter_format::StyleSaved]) -> String {
    // The undo step is the entry that the other styles' parts are carried
    // from.
    let first = saved
        .iter()
        .find(|row| row.carried_from.is_none() && row.error.is_none());
    let mut step = match first {
        None => "Nothing changed: the commands left every style as it was.".to_owned(),
        Some(row) => match row.id {
            Some(id) if saved.len() > 1 => format!(
                "Undo the whole batch, in every style, with `loveletter --in-style \"{}\" undo --id {id}`.",
                row.style
            ),
            Some(id) => format!(
                "Undo the batch with `loveletter --in-style \"{}\" undo --id {id}`.",
                row.style
            ),
            None => "The batch was saved, but its history entry could not be read: run `loveletter history` to find it.".to_owned(),
        },
    };
    for row in saved {
        if let Some(error) = &row.error {
            step.push_str(&format!(
                " {} could not save its part ({error}), so it is as it was: run its commands again with `--in-style \"{}\" --only`.",
                row.style, row.style
            ));
        }
    }
    step
}

/// `f` on the family of the batch that is running.
fn with_staging<T>(f: impl FnOnce(&mut Staging) -> T) -> Result<T> {
    STAGING.with(|s| match s.borrow_mut().as_mut() {
        Some(staging) => Ok(f(staging)),
        None => Err(Error::new(ErrorCode::Internal, "the batch lost its family")),
    })
}

/// `e`, which the command `named` met, told as the batch's failure.
fn in_entry(mut e: Error, named: &Named) -> Error {
    e.message = format!(
        "{} (`{}`): {}. Nothing was saved",
        named.place, named.words, e.message
    );
    e.with_detail("command", named.words.clone())
}

/// The text of `--commands`: inline, `@file`, or `-` (also `@-`) for stdin,
/// with the file's name when it came from a file.
fn read_commands(arg: &str) -> Result<(String, Option<String>)> {
    use std::io::Read;
    match arg {
        "-" | "@-" => {
            let mut text = String::new();
            std::io::stdin().read_to_string(&mut text)?;
            Ok((text, None))
        }
        _ => match arg.strip_prefix('@') {
            Some(path) => {
                let text = std::fs::read_to_string(path).map_err(|e| {
                    Error::new(
                        ErrorCode::Io,
                        format!("cannot read the commands from {path}: {e}"),
                    )
                    .with_detail("path", path)
                    .with_hint(
                        "Name a file that exists (@path/to/commands.json), pass the commands inline, or pass - to read them from stdin.",
                    )
                })?;
                let name = std::path::Path::new(path)
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned());
                Ok((text, name))
            }
            None => Ok((arg.to_owned(), None)),
        },
    }
}

/// The commands of `text`, each as its words, with the line that it stands
/// on when the text is one command a line. A JSON array of argument lists
/// is read as JSON. Any other text is one command a line: words are split as
/// a shell splits them, with '…' and "…" quoting, and `#` starts a comment.
fn command_lines(text: &str) -> Result<Vec<(Option<usize>, Vec<String>)>> {
    if text.trim_start().starts_with('[') {
        let lists: Vec<Vec<String>> = serde_json::from_str(text).map_err(|e| {
            Error::new(
                ErrorCode::Validation,
                format!("the commands are not a JSON array of argument lists: {e}"),
            )
            .with_hint(
                "Write each command as the list of its arguments, as in [[\"glyph\",\"set-advance\",\"a\",\"--advance\",\"500\"]], or write one command a line.",
            )
        })?;
        return Ok(lists
            .into_iter()
            .map(|words| (None, without_program(words)))
            .filter(|(_, words)| !words.is_empty())
            .collect());
    }
    let mut lines = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let words = shell_words(line).map_err(|why| {
            Error::new(ErrorCode::Validation, format!("line {}: {why}", i + 1))
                .with_detail("line", i + 1)
                .with_hint("Close each quote on the line that opens it.")
        })?;
        let words = without_program(words);
        if !words.is_empty() {
            lines.push((Some(i + 1), words));
        }
    }
    Ok(lines)
}

/// `words` without a leading `loveletter`, so that a command copied from a
/// shell runs as it stands.
fn without_program(mut words: Vec<String>) -> Vec<String> {
    if words.first().is_some_and(|w| w == "loveletter") {
        words.remove(0);
    }
    words
}

/// The words of `line` as a shell splits them: spaces separate words, '…'
/// keeps everything inside as it is, "…" keeps everything but `\"` and `\\`,
/// a backslash outside quotes keeps the next character, and `#` at the start
/// of a word starts a comment.
fn shell_words(line: &str) -> std::result::Result<Vec<String>, &'static str> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            c if c.is_whitespace() => {
                words.extend(word.take());
            }
            '#' if word.is_none() => break,
            '\'' => {
                let w = word.get_or_insert_with(String::new);
                loop {
                    match chars.next() {
                        Some('\'') => break,
                        Some(c) => w.push(c),
                        None => return Err("a ' quote is not closed"),
                    }
                }
            }
            '"' => {
                let w = word.get_or_insert_with(String::new);
                loop {
                    match chars.next() {
                        Some('"') => break,
                        Some('\\') => match chars.next() {
                            Some(c @ ('"' | '\\')) => w.push(c),
                            Some(c) => {
                                w.push('\\');
                                w.push(c);
                            }
                            None => return Err("a \" quote is not closed"),
                        },
                        Some(c) => w.push(c),
                        None => return Err("a \" quote is not closed"),
                    }
                }
            }
            '\\' => {
                let w = word.get_or_insert_with(String::new);
                if let Some(c) = chars.next() {
                    w.push(c);
                }
            }
            c => word.get_or_insert_with(String::new).push(c),
        }
    }
    words.extend(word);
    Ok(words)
}

/// Parse every command before any runs, so that a command that cannot run
/// in a batch is named before anything changes.
fn parsed(
    lines: Vec<(Option<usize>, Vec<String>)>,
    family: &StagedFamily,
    home: usize,
    only: bool,
) -> Result<Vec<Entry>> {
    let mut parser = Cli::command();
    let mut entries = Vec::with_capacity(lines.len());
    let mut refused: Vec<(String, &'static str)> = Vec::new();
    for (i, (line, words)) in lines.into_iter().enumerate() {
        let place = match line {
            Some(line) => format!("line {line}"),
            None => format!("command {}", i + 1),
        };
        let shown = shown_words(&words);
        let matches = parser
            .try_get_matches_from_mut(std::iter::once("loveletter".to_owned()).chain(words))
            .map_err(|e| {
                let said = e.to_string();
                let first = said.lines().next().unwrap_or_default();
                let first = first.strip_prefix("error: ").unwrap_or(first);
                Error::new(ErrorCode::Usage, format!("{place} (`{shown}`): {first}"))
                    .with_detail("command", shown.clone())
                    .with_hint(format!(
                        "Fix the command as you would on the command line: `loveletter {shown} --help` lists what it takes."
                    ))
            })?;
        // The batch names the font, the actor and the dry run once, for all
        // of its commands.
        for (flag, id) in [
            ("--font", "font"),
            ("--actor", "actor"),
            ("--dry-run", "dry_run"),
            ("--no-rekern", "no_rekern"),
        ] {
            if matches.value_source(id) == Some(ValueSource::CommandLine) {
                return Err(Error::new(
                    ErrorCode::Usage,
                    format!("{place} (`{shown}`) gives {flag}, which only the batch itself takes"),
                )
                .with_detail("command", shown.clone())
                .with_hint(format!(
                    "Drop {flag} from the command, and give it once to `batch --commands`."
                )));
            }
        }
        let path = command_path(&matches);
        let nested = path == "batch"
            && matches
                .subcommand_matches("batch")
                .is_some_and(|m| m.value_source("commands") == Some(ValueSource::CommandLine));
        if let Some(why) = refused_because(&path, nested, leaf_of(&matches)) {
            refused.push((format!("{place} (`{path}`)"), why));
            continue;
        }
        let cli = Cli::from_arg_matches(&matches).map_err(|e| {
            Error::new(ErrorCode::Usage, format!("{place} (`{shown}`): {e}"))
                .with_detail("command", shown.clone())
        })?;
        let style = match cli.in_style.as_deref() {
            Some(name) => family.index_of(name).map_err(|e| {
                let mut e = e.with_detail("command", shown.clone());
                e.message = format!("{place} (`{shown}`): {}", e.message);
                e
            })?,
            None => home,
        };
        entries.push(Entry {
            named: Named {
                place,
                words: shown,
            },
            style,
            only: only || cli.only,
            command: cli.command,
        });
    }
    if !refused.is_empty() {
        let names: Vec<String> = refused.iter().map(|(name, _)| name.clone()).collect();
        let reasons: Vec<Value> = refused
            .iter()
            .map(|(name, why)| json!({ "command": name, "why": why }))
            .collect();
        // One sentence for each command: `Line 2 (`glyph show`) only reads
        // the font.`
        let said: Vec<String> = refused
            .iter()
            .map(|(name, why)| {
                let mut name = name.clone();
                if let Some(first) = name.get_mut(..1) {
                    first.make_ascii_uppercase();
                }
                format!("{name} {why}.")
            })
            .collect();
        let count = match refused.len() {
            1 => "A command".to_owned(),
            n => format!("{n} commands"),
        };
        return Err(Error::new(
            ErrorCode::Usage,
            format!("{count} cannot run in a batch. {}", said.join(" ")),
        )
        .with_detail("refused", names)
        .with_detail("reasons", reasons)
        .with_hint(
            "Run the others on their own, before or after the batch. A batch runs the commands that edit glyphs (`glyph set-skeleton`, `glyph compose`, `glyph transform` and the like), the kerning pairs and the voice (`kern set`, `kern delete`, `kern auto`, `kern voice set`), groups (`group set`), notes (`note add`, `note resolve`) and `batch --ops`.",
        ));
    }
    Ok(entries)
}

/// The words that name a command in a message: its words up to its first
/// flag, after the flags that any command takes (`--in-style Bold glyph
/// set-advance o --advance 640` is `glyph set-advance o`).
fn shown_words(words: &[String]) -> String {
    const WITH_VALUE: [&str; 4] = ["--in-style", "--font", "--actor", "--wait"];
    let mut rest = words.iter();
    let mut shown = Vec::new();
    while let Some(word) = rest.next() {
        if WITH_VALUE.contains(&word.as_str()) {
            rest.next();
        } else if word.starts_with('-') {
            if !shown.is_empty() {
                break;
            }
        } else {
            shown.push(word.as_str());
        }
    }
    shown.join(" ")
}

/// The matches of the innermost subcommand, which hold its own flags.
fn leaf_of(matches: &clap::ArgMatches) -> &clap::ArgMatches {
    let mut at = matches;
    while let Some((_, sub)) = at.subcommand() {
        at = sub;
    }
    at
}

/// The subcommand words of `matches`: `glyph set-skeleton`, `batch`.
fn command_path(matches: &clap::ArgMatches) -> String {
    let mut words = Vec::new();
    let mut at = matches;
    while let Some((name, sub)) = at.subcommand() {
        words.push(name.to_owned());
        at = sub;
    }
    words.join(" ")
}
