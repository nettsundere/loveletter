//! `loveletter`: every operation as a subcommand, JSON in and out.
//!
//! Output envelope on stdout, always JSON:
//! `{"ok":true,"result":{..}}` or `{"ok":false,"error":{"code","message","hint","details"}}`.
//! Exit codes: 0 ok, 2 usage, 3 validation, 4 io/format, 5 internal, 6 locked,
//! 7 conflict, 8 newer format (the font needs a newer build).

mod alternates;
mod arguments;
mod batch_commands;
mod boxes;
mod commands;
mod compare;
mod coverage;
mod glyph_diff;
mod glyph_show;
mod han_compose;
mod hinting;
mod home_paths;
mod kern_trial;
mod legibility;
mod locale_forms;
mod marks;
mod outline_overrides;
mod part_measure;
mod parts;
mod pen_advice;
mod print;
mod proof;
mod reading_sheets;
mod rebuild;
mod redraw;
mod release;
mod render_text;
mod review_fix;
mod run_reader;
mod skeleton_fit;
mod specimen;
mod text_rows;
mod vertical;
mod when;

use std::path::PathBuf;

use crate::arguments::{FolderPath, GlyphName, JsonText, WrittenPath};
use clap::{Args, Parser, Subcommand};
use loveletter_font::{Error, ErrorCode};
use serde::Serialize;

#[derive(Debug, Parser)]
#[command(
    name = "loveletter",
    about = "Font design for humans and AI harnesses",
    disable_version_flag = true
)]
pub struct Cli {
    /// Pretty-print the JSON reply for humans.
    #[arg(long, global = true)]
    pretty: bool,
    /// Leave kerning as it is after this change. A font's kerning can follow
    /// its shapes (`kern auto` turns that on, and `kern list` reports it).
    /// In such a font, when a change moves ink or the kerning policy,
    /// loveletter kerns what the change affects again in the same undo step.
    /// It reports the pairs that moved as `rekerned`.
    #[arg(long, global = true)]
    no_rekern: bool,

    /// The font to work on: a .designspace, a .ufo, or a directory holding one.
    #[arg(long, global = true, env = "LOVELETTER_FONT")]
    font: Option<PathBuf>,

    /// Apply the change and report the result without saving or recording it.
    #[arg(long, global = true)]
    dry_run: bool,

    /// Who is making the change, as `history` records it: name each agent,
    /// so the person and other agents can tell whose change is whose.
    #[arg(long, global = true, env = "LOVELETTER_ACTOR", default_value = loveletter_font::join_marks::CLI)]
    actor: String,

    /// The style of the family to work on (a designspace source such as
    /// Bold or Italic); the family's first style when left out. `font
    /// styles` lists them. An edit to a glyph's skeleton, anchors, code
    /// points or ligature also goes to every other style in which the glyph
    /// is still drawn the same way. Edits to its pen, spacing and kerning
    /// stay in this style.
    #[arg(long = "in-style", global = true)]
    in_style: Option<String>,

    /// Keep the edit in this style only: nothing is carried to the family's
    /// other styles, so this style's glyph gets a drawing of its own.
    #[arg(long, global = true)]
    only: bool,

    /// When another process holds the font (the app reloading a large font,
    /// another agent's long batch), wait up to this many seconds for it
    /// instead of the usual two.
    #[arg(long, global = true, value_name = "SECONDS")]
    wait: Option<f64>,

    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Report the tool version.
    Version,
    /// Emit the JSON Schema of every operation, reply and error, plus the command table.
    Schema,
    /// Font-level commands.
    #[command(subcommand)]
    Font(FontCommand),
    /// Glyph commands.
    #[command(subcommand)]
    Glyph(GlyphCommand),
    /// Kerning pairs.
    #[command(subcommand)]
    Kern(KernCommand),
    /// Kerning groups.
    #[command(subcommand)]
    Group(GroupCommand),
    /// Notes that people and agents pin to the font to steer the next change: read the open ones first, resolve each with the change that answered it.
    #[command(subcommand)]
    Note(NoteCommand),
    /// Render glyphs or text to images.
    #[command(subcommand)]
    Render(RenderCommand),
    /// Lay a line of text out: glyph positions, kerning and missing characters, no pixels.
    Layout {
        /// The text to lay out.
        text: String,
        /// Lay out with a master's style instead of the font's own.
        #[arg(long)]
        master: Option<String>,
        /// Switch these features' alternates on (comma separated: salt,
        /// ss01…ss20, swsh, init, fina, case, smcp, frac…), as `font
        /// features` lists them.
        #[arg(long, value_delimiter = ',')]
        features: Vec<String>,
        /// The OpenType language of the text (BGR, SRB, TRK…): its own
        /// forms (`locl`) apply.
        #[arg(long)]
        language: Option<String>,
        /// Lay a column out, top to bottom: the vertical forms are on, each
        /// glyph sits one em below the one before, and vertical kerning
        /// applies between them.
        #[arg(long)]
        vertical: bool,
    },
    /// Built-in skeleton sets a new font can start from.
    #[command(subcommand)]
    Template(TemplateCommand),
    /// Correct the letters that a picture holds before tracing them, in the
    /// boxes file that `font import-glyphs --annotate` writes and
    /// `--annotations` reads.
    /// Boxes are numbered from 1 in the file's order.
    #[command(subcommand)]
    Boxes(BoxesCommand),
    /// Recently opened fonts, shared with the apps' Open Recent menus.
    #[command(subcommand)]
    Recent(RecentCommand),
    /// The person's settings, shared with the apps: the language that the apps use.
    #[command(subcommand)]
    Settings(SettingsCommand),
    /// The font's sample page on paper: its phrases at a ladder of sizes,
    /// drawn at 300 dpi and sent to a printer through CUPS.
    #[command(subcommand)]
    Print(PrintCommand),
    /// Apply several ops, or several commands, as one change: all or none, one undo step.
    #[command(group(clap::ArgGroup::new("changes").required(true).args(["ops", "commands"])))]
    Batch {
        /// The ops as a JSON array (`schema` lists every op): inline,
        /// `@path/to/ops.json` to read a file, or `-` (also `@-`) to read
        /// stdin. A file or stdin has no length limit; inline JSON is
        /// limited by the shell's argument size.
        #[arg(long, allow_hyphen_values = true)]
        ops: Option<JsonText>,
        /// Commands as you would type them after `loveletter`, run in one
        /// session: a JSON array of argument lists
        /// (`[["glyph","set-skeleton","a","--strokes","[…]"]]`), or one
        /// command a line (`#` starts a comment). Inline, `@file`, or `-`
        /// for stdin. Each command is worked out from the font as the
        /// commands before it left it, and each style saves once. Only
        /// commands that edit glyphs run here, and `batch --ops`; a command
        /// may name its own `--in-style` and `--only`.
        #[arg(long, allow_hyphen_values = true)]
        commands: Option<JsonText>,
        /// The label that `history` shows for the change.
        #[arg(long)]
        label: Option<String>,
        /// Add or keep: an add for a glyph the font already has, with the
        /// same code points, is skipped and reported under `kept` instead of
        /// failing the batch, so a batch can be sent again.
        #[arg(long)]
        keep_existing: bool,
    },
    /// Report changes other processes make to the font, as JSON lines, until stopped.
    Watch {
        /// Return after the first change instead of running on.
        #[arg(long)]
        once: bool,
        /// Stop after this many seconds; 0 means never.
        #[arg(long, default_value_t = 0)]
        timeout: u64,
    },
    /// Print the briefing an agent should read before editing this font.
    Prompt,
    /// Build the font and shape a line with it: kerning, ligatures and marks as a text engine sees them.
    Shape {
        /// The line of text to shape.
        text: String,
        /// Switch these OpenType features on over the line (comma
        /// separated, e.g. ss01,swsh).
        #[arg(long, value_delimiter = ',')]
        features: Vec<String>,
        /// The OpenType language of the text (BGR, SRB, TRK…).
        #[arg(long)]
        language: Option<String>,
        /// Shape a column, top to bottom: the font's vertical forms and
        /// advances apply, as a text engine sets vertical text.
        #[arg(long)]
        vertical: bool,
    },
    /// Lint the font: report problems that will cause trouble later.
    Check,
    /// Undo the changes named by id (read `history` first): they must be the
    /// latest applied ones, so nobody takes back more than they meant.
    Undo {
        /// A change to undo, by its `history` id; repeat for several.
        #[arg(long = "id")]
        ids: Vec<u64>,
        /// Undo the latest change, when this actor (--actor) made it. A
        /// change by another actor is refused and named, so no agent takes
        /// back another's work by accident.
        #[arg(long, conflicts_with = "ids")]
        latest: bool,
    },
    /// Redo the undone changes named by id: they must be the next to redo.
    Redo {
        /// A change to redo, by its `history` id; repeat for several.
        #[arg(long = "id")]
        ids: Vec<u64>,
    },
    /// List recorded changes, newest first, each with its time; --since and --until list the changes of a day or of a stretch of time; --id shows what one change recorded; --compact packs every change now (same changes, same undo)
    History {
        /// Show what the change with this `history` id recorded: the kind,
        /// the size and the glyphs of its op, of the inverse that undo
        /// applies, and of the record that redo puts back.
        #[arg(long, conflicts_with_all = ["limit", "compact"])]
        id: Option<u64>,
        /// With --id, add the whole record as the history holds it. A
        /// change of a long run takes megabytes.
        #[arg(long, requires = "id")]
        full: bool,
        /// How many changes to list, newest first. With --since or --until,
        /// the newest of the changes that they leave.
        #[arg(long, default_value_t = 50)]
        limit: usize,
        /// List only the changes made at this time or later: a date
        /// (2026-11-14, from the start of that day in this machine's time
        /// zone) or a date and time (2026-11-14T18:48, or with seconds and
        /// an offset: 2026-11-14T18:48:05+03:00).
        #[arg(long, value_name = "DATE", conflicts_with_all = ["id", "compact"])]
        since: Option<String>,
        /// List only the changes made at this time or earlier: a date (to
        /// the end of that day) or a date and time, as --since reads them.
        #[arg(long, value_name = "DATE", conflicts_with_all = ["id", "compact"])]
        until: Option<String>,
        /// Pack every change now: compress each one into a packed file
        /// beside the history, and merge the packed files into one. A long
        /// history packs its older changes by itself. Every change keeps
        /// its number, actor and summary, and undoing it has the same
        /// effect.
        #[arg(long)]
        compact: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum BoxesCommand {
    /// Every box of a boxes file, numbered, with its letter and place, and
    /// which are still unnamed.
    List {
        /// The boxes file to read.
        file: PathBuf,
    },
    /// Rename, move or reshape one box.
    Set {
        /// The boxes file to change.
        file: PathBuf,
        /// The box, numbered from 1 as `boxes list` shows it.
        number: usize,
        /// The box's letter. An empty value ("") leaves the box unnamed.
        #[arg(long)]
        ch: Option<String>,
        /// The box's place and size: x,y,w,h in the picture's pixels from
        /// the top left.
        #[arg(long = "box")]
        box_at: Option<String>,
        /// How far to move the box: dx,dy in pixels, right and down positive,
        /// such as --move=-3,2.
        #[arg(long = "move", allow_hyphen_values = true)]
        move_by: Option<String>,
        /// The row that its letter stands on, in pixels from the top. A
        /// negative value clears it, and loveletter then reads the row from
        /// the letters around it.
        #[arg(long, allow_negative_numbers = true)]
        baseline: Option<f64>,
    },
    /// Add a box round a letter the reader missed.
    Add {
        /// The boxes file to add the box to.
        file: PathBuf,
        /// The box's place and size: x,y,w,h in the picture's pixels from
        /// the top left.
        #[arg(long = "box")]
        box_at: String,
        /// The box's letter. Leave it out to name the box later.
        #[arg(long)]
        ch: Option<String>,
        /// The box's place in the reading order, from 1; the end by default.
        #[arg(long)]
        at: Option<usize>,
    },
    /// Remove boxes that hold no letter: a speck, a stain, a rule.
    Remove {
        /// The boxes file to remove the boxes from.
        file: PathBuf,
        /// The boxes, numbered from 1.
        #[arg(required = true)]
        numbers: Vec<usize>,
    },
    /// Join two boxes that are one letter (a detached stroke): the box round
    /// both, at the earlier place, keeping the first's letter.
    Merge {
        /// The boxes file that holds the two boxes.
        file: PathBuf,
        /// The first box, numbered from 1 as `boxes list` shows it.
        first: usize,
        /// The second box, numbered the same way.
        second: usize,
    },
    /// Write a picture's ink in the form that the tracer uses, with its
    /// paper, stains and uneven light removed, to check before tracing.
    Ink {
        /// The picture of letters whose ink to write.
        picture: PathBuf,
        /// The PNG file to write.
        #[arg(long)]
        out: WrittenPath,
    },
}

#[derive(Debug, Subcommand)]
pub enum RecentCommand {
    /// List recent fonts, most recent first.
    List,
    /// Put a font at the top of the list.
    Add {
        /// The font to put at the top: a .designspace, a .ufo, or a folder
        /// that holds one.
        path: PathBuf,
    },
    /// Forget every recent font.
    Clear,
}

#[derive(Debug, Subcommand)]
pub enum PrintCommand {
    /// The printers that CUPS knows (`lpstat`), with the default one marked.
    Printers,
    /// The font's own phrases for the sample page, and the phrases that the
    /// page sets in lines and in columns.
    Phrases {
        /// Keep these phrases with the font, one argument each, as one undo
        /// step. The page then sets them instead of the built-in ones.
        #[arg(long, num_args = 1.., value_name = "PHRASE", conflicts_with = "clear")]
        set: Vec<String>,
        /// Forget the font's own phrases, so that the page sets the built-in
        /// phrase of each script that the font draws again.
        #[arg(long)]
        clear: bool,
    },
    /// Set the sample page of every style of the family (--styles or
    /// --in-style: only those): the font's name as a heading, then each
    /// phrase at each size, captioned with the size. The pages are PNG
    /// files at 300 dpi, the size of the paper, written to the font's
    /// `.loveletter/sample/` unless --out names a file or folder.
    Sample {
        /// Only these styles of the family, in any case (default: every
        /// style).
        #[arg(long, value_delimiter = ',', value_name = "NAME")]
        styles: Vec<String>,
        /// Only these pages of each style, counted from 1 within the style:
        /// `1`, `1-3` or `1,4`.
        #[arg(long, value_name = "PAGES")]
        pages: Option<String>,
        /// The sizes in points, largest first (default
        /// 72,48,36,24,18,14,12,10,9).
        #[arg(long, value_delimiter = ',', value_name = "PT")]
        sizes: Vec<f64>,
        /// The paper: a4 or letter.
        #[arg(long, default_value = "a4")]
        paper: String,
        /// Set the phrases in columns, top to bottom and right to left, with
        /// the font's vertical forms on.
        #[arg(long)]
        vertical: bool,
        /// Where the pages go: a .png file (numbered when there are several
        /// pages) or a folder.
        #[arg(long, value_name = "FILE.png|FOLDER")]
        out: Option<WrittenPath>,
        /// Send the pages to this printer (`print printers` lists them), or
        /// to the default printer when no name follows. --dry-run sends
        /// nothing.
        #[arg(long, num_args = 0..=1, default_missing_value = "", value_name = "NAME")]
        printer: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum SettingsCommand {
    /// Show the settings and the language that the apps use now, and why.
    Show,
    /// Change one setting: `settings set language ru`.
    Set {
        #[command(subcommand)]
        setting: Setting,
    },
    /// Forget every setting: the apps follow the system again.
    Reset,
}

#[derive(Debug, Subcommand)]
pub enum Setting {
    /// The language that the apps use: en, ru or zh-Hans; `system` follows
    /// the system's preferred languages. The CLI always answers in English.
    Language {
        /// The language: en, ru or zh-Hans, or `system` to follow the
        /// system.
        tag: String,
    },
    /// The command that reads one sheet of a blind read, for `font reading
    /// read` when --reader is left out; `none` forgets it.
    Reader {
        /// The reader command, as a shell command line, or `none` to
        /// forget the one saved.
        command: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum TemplateCommand {
    /// List the built-in templates.
    List,
    /// Show one template in full: its frame and every glyph's strokes.
    Show {
        /// The template, by name, as `template list` lists it.
        name: String,
    },
}

/// TrueType hints, for `font hint`.
#[derive(Debug, Subcommand)]
pub enum HintCommand {
    /// Build the font, hint it from the skeleton, and report for each glyph
    /// which zones and stems came from the skeleton and which were hinted.
    Check {
        /// Only these glyphs (by name); every glyph when left out.
        #[arg(long, value_delimiter = ',')]
        glyphs: Option<Vec<GlyphName>>,
    },
    /// Build and hint the font, and draw one glyph's pixels at 11, 12, 13
    /// and 16 px, unhinted above and hinted below, into a PNG.
    Preview {
        /// The glyph to draw.
        glyph: GlyphName,
        /// Where to write the PNG.
        #[arg(long)]
        out: WrittenPath,
    },
}

/// Blind reading, for `font reading`: sheets for a reader who reads by eye,
/// and the score of that reader's answers.
#[derive(Debug, Subcommand)]
pub enum ReadingCommand {
    /// Write numbered sheets of characters in a shuffled order, for a reader
    /// who reads by eye (a person or a language model, not a text
    /// recogniser). With --against, the same characters are set in a
    /// reference font in another order; with --before, in the font as it
    /// stood some changes ago. A key beside the sheets says which character
    /// stands where. Changes nothing in the font.
    #[command(
        group = clap::ArgGroup::new("which").required(true).multiple(true).args(["characters", "characters_file", "set", "change", "since"]),
        group = clap::ArgGroup::new("asked").args(["characters", "characters_file", "set"]),
        group = clap::ArgGroup::new("changes").args(["change", "since"]),
        group = clap::ArgGroup::new("reference").args(["against", "before"])
    )]
    Sheets {
        /// The characters to read (`茶菜著薄`), each once.
        characters: Option<String>,
        /// A text file that holds the characters to read.
        #[arg(long)]
        characters_file: Option<std::path::PathBuf>,
        /// The characters of this set that the font draws: a template
        /// (`cjk-basic`) or a script (`han`).
        #[arg(long)]
        set: Option<String>,
        /// A reference font: a font file (.ttf, .otf, .ttc), a loveletter
        /// font (a .designspace, a .ufo, or a folder that holds one, such as
        /// a copy of this font before a change), or an installed font's name
        /// (`Hiragino Sans GB`). Repeat it to name several, in the order to
        /// try them.
        #[arg(long)]
        against: Vec<String>,
        /// The style to read a loveletter font of --against in. Without it,
        /// the style of the same name as the font's, else its first style.
        #[arg(long, requires = "against")]
        against_style: Option<String>,
        /// Set the reference in this font as it stood this many changes ago,
        /// read from its history: a read before and after those changes.
        #[arg(long, value_name = "N", conflicts_with_all = ["change", "since"])]
        before: Option<usize>,
        /// Read what a change wrote: the characters of the glyphs that the
        /// change with this `history` id wrote, and a sample of the
        /// characters built on those glyphs, the most common first. The
        /// reference is the font as it stood before the change (or the
        /// fonts that --against names), and the font's set shows it right
        /// after the change. With characters named too, those are read
        /// before and after the change instead.
        #[arg(long, value_name = "ID")]
        change: Option<u64>,
        /// As --change, for this change and every later one: the font's set
        /// shows the font as it stands now.
        #[arg(long, value_name = "ID")]
        since: Option<u64>,
        /// With --change or --since: how many of the characters built on
        /// what the changes wrote to set, the most common first.
        #[arg(long, value_name = "N", default_value_t = 60)]
        sample: usize,
        /// The folder to write the sheets and the key into.
        #[arg(long)]
        out: FolderPath,
        /// The seed of the shuffled order. Another seed gives another order.
        #[arg(long, default_value_t = 1)]
        seed: u64,
        /// The size to draw the characters at, in pixels per em.
        #[arg(long, default_value_t = 64.0)]
        size: f64,
        /// Write only the reference's set (folder `b`), for a control read
        /// of the characters that a first read of the font got wrong. Score
        /// it together with the first read's folder.
        #[arg(long, requires = "reference")]
        reference_only: bool,
    },
    /// Score a reader's answers against the key of the sheets: each
    /// character read right or wrong, and with both sets the faults (read
    /// right in the reference, wrong in the font). Without answer files,
    /// the answers saved in each folder are scored (`font reading read`
    /// saves them), and several reads of the same characters, each in its
    /// own folder, are scored together: the faults that every read
    /// confirms, and the reader's noise. Changes nothing.
    #[command(
        group = clap::ArgGroup::new("answers").multiple(true).args(["font_answers", "reference_answers"]),
        override_usage = "loveletter font reading score <DIR>... [--font-answers <FILE>...] [--reference-answers <FILE>...]"
    )]
    Score {
        /// The folder that `font reading sheets --out` wrote. Name a second
        /// folder for a control read: each set is scored against the folder
        /// that holds it. Without answer files, name every read's folder to
        /// score the reads together. Name the folders before the answers,
        /// or after `--`.
        #[arg(required = true, value_name = "DIR")]
        dirs: Vec<FolderPath>,
        /// The reader's answers to the font's sheets (folder `a`): one line
        /// per row, its number, then its characters. Name several files
        /// after the flag, or repeat the flag.
        #[arg(long, num_args = 1.., value_name = "FILE")]
        font_answers: Vec<std::path::PathBuf>,
        /// The reader's answers to the reference's sheets (folder `b`).
        #[arg(long, num_args = 1.., value_name = "FILE")]
        reference_answers: Vec<std::path::PathBuf>,
    },
    /// Read the sheets with a reader command that you name, save its
    /// answers beside the sheets, and score them. loveletter runs the
    /// command through `sh -c` (on Windows `cmd /C`) once per sheet. The
    /// command gets the brief and the sheet's path on its standard input,
    /// and in its environment (LOVELETTER_SHEET, LOVELETTER_BRIEF,
    /// LOVELETTER_ROWS), and prints one line per row. Changes nothing in
    /// the font.
    Read {
        /// The folder that `font reading sheets --out` wrote.
        #[arg(value_name = "DIR")]
        dir: FolderPath,
        /// The command that reads one sheet, as a shell command line, such
        /// as `my-reader "$LOVELETTER_SHEET"` (on Windows
        /// `my-reader "%LOVELETTER_SHEET%"`). Without it, the reader saved
        /// with `settings set reader`.
        #[arg(long, value_name = "COMMAND")]
        reader: Option<String>,
        /// How many sheets to read at once.
        #[arg(long, value_name = "N", default_value_t = 4)]
        parallel: usize,
        /// How many seconds the reader may take over one sheet before it is
        /// stopped and tried once more.
        #[arg(long, value_name = "SECONDS", default_value_t = 600.0)]
        timeout: f64,
        /// Read every sheet again, replacing the answers saved by an earlier
        /// run. Without it, a sheet that has answers is not read again.
        #[arg(long)]
        again: bool,
        /// Stop the read, and every reader that it started, when the
        /// standard input closes. The apps pass it and hold the input open
        /// while they read, so a read ends with the app that started it,
        /// whether the app closes the window, quits or crashes.
        #[arg(long)]
        stop_when_input_closes: bool,
    },
}

/// Joined (cursive) letters, for `font join`.
#[derive(Debug, Subcommand)]
pub enum JoinCommand {
    /// Join the letters as in handwriting: every lowercase letter gets its
    /// joined forms, normalised to the join style and tuned against every
    /// other letter. The command is idempotent and safe to run again. On a
    /// font that it has already joined, it changes nothing. After an edit to
    /// a letter, it tunes every letter again and draws only the forms that
    /// would come out differently. The font then ends as a whole run would
    /// leave it. A font whose letters are not drawn to join (a print hand,
    /// with serifs and stems) is refused, with the next step, unless --force
    /// asks for the joins anyway.
    On {
        /// Keep each letter's first way to the interface, untuned: what
        /// tuning is measured against.
        #[arg(long)]
        untuned: bool,
        /// Skip reading the joined capitals in words (the text recogniser
        /// takes seconds the first time). Capitals then join by ink contact
        /// and join score alone.
        #[arg(long)]
        no_legibility: bool,
        /// Regenerate only this letter's joined forms, tuned against the
        /// other letters' forms as they stand, instead of the whole font.
        /// This is narrower than a run over the font: the other letters are
        /// not tuned against this one. The next `font join on` draws its
        /// forms again, tuned with the whole font. The letter must be one
        /// that joins (e.g. "s"); `font join readiness` and `glyph list`
        /// name them.
        #[arg(long)]
        glyph: Option<GlyphName>,
        /// Draw the forms you edited by hand again too: without it they
        /// are kept as they are (`kept_by_hand`) while their letter is
        /// drawn as it was when you edited them.
        #[arg(long)]
        redraw: bool,
        /// Join letters that are not drawn to join. Without it, a font in
        /// which fewer than half of the letter ends plug into a join is
        /// refused before anything is drawn (`font join readiness` reports
        /// that number): joins added to print letters run through them.
        #[arg(long)]
        force: bool,
    },
    /// Set the letters apart again: the joined forms leave the font.
    Off,
    /// Score the font before joining. It reports how many letter ends
    /// already fit a join (near a join height at the edge, and running in
    /// the join's direction), which ends do not and why, and what joining
    /// would produce. Changes nothing.
    Readiness,
    /// Redraw the lowercase letters from the cursive skeletons, fitted to
    /// this font's lines, widths, pen and slant, as one undo step: letters
    /// drawn by hand stay unless --redraw.
    Convert {
        /// Redraw the letters drawn by hand too.
        #[arg(long)]
        redraw: bool,
    },
    /// Score how every pair of joined letters joins, worst first.
    Check {
        /// Keep only this many pairs, the worst, and every pair carrying
        /// a mark (`font join marks`) besides.
        #[arg(long)]
        top: Option<usize>,
        /// Leave out how the joined words read (the text recogniser takes a
        /// few seconds): the geometry alone, for quick runs.
        #[arg(long)]
        no_legibility: bool,
    },
    /// Connect a pair of joined letters: lengthen the left letter's exit
    /// stroke so its ink overlaps the next letter's bowl, and round a
    /// flat-cut exit terminal so the pointed pen's upstroke keeps its ink.
    /// loveletter then scores the pair again to confirm. One undo step.
    Connect {
        /// The leaving letter: a glyph name or its character.
        left: GlyphName,
        /// The entered letter.
        right: GlyphName,
    },
    /// Mark a pair of joined letters good or bad by eye, so that
    /// `font join learn` can fit the join measure to it; `clear` takes the
    /// mark away.
    Mark {
        /// The leaving letter: a glyph name or its character.
        left: GlyphName,
        /// The entered letter.
        right: GlyphName,
        /// Your verdict by eye.
        #[arg(value_enum)]
        verdict: JoinMarkVerdict,
        /// What you see, in your words ("reads as an underline").
        #[arg(long)]
        note: Option<String>,
    },
    /// List the pairs marked by eye, each with whether a letter was
    /// redrawn since (stale); --clear takes every mark away.
    Marks {
        /// Take every mark away.
        #[arg(long)]
        clear: bool,
    },
    /// Fit the join measure to the marks: every pair marked bad then scores
    /// worse than every pair marked good. --forget goes back to the
    /// measure's own weights.
    Learn {
        /// Go back to the measure's own weights.
        #[arg(long)]
        forget: bool,
    },
    /// Show the interface that the joins meet at, or set any part of it.
    /// loveletter then draws the forms again to fit it.
    Style {
        /// Height of the low interface above the baseline.
        #[arg(long)]
        low: Option<f64>,
        /// Height of the high interface above the baseline.
        #[arg(long)]
        high: Option<f64>,
        /// Height of the middle interface above the baseline (0 keeps none).
        #[arg(long)]
        mid: Option<f64>,
        /// Angle at which a join crosses the low interface, in degrees from level.
        #[arg(long)]
        low_angle: Option<f64>,
        /// Angle at which a join crosses the high interface, in degrees from level.
        #[arg(long)]
        high_angle: Option<f64>,
        /// Angle at which a join crosses the middle interface, in degrees from level.
        #[arg(long)]
        mid_angle: Option<f64>,
        /// How far each side runs past the edge into its neighbour.
        #[arg(long)]
        overlap: Option<f64>,
        /// Read the style from the font again instead of keeping the one that was set.
        #[arg(long, conflicts_with_all = ["low", "high", "mid", "low_angle", "high_angle", "mid_angle", "overlap"])]
        reset: bool,
    },
}

/// Whether the font is set vertically too, for `font vertical`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum VerticalState {
    /// Derive the vertical forms and carry vertical metrics.
    On,
    /// Take the derived forms and the metrics away.
    Off,
}

/// What the font aims at in the weight of its ideographs, for `font
/// weight-policy`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum WeightPolicyChoice {
    /// Draw every ideograph with the style's pen, and remove the pen scales
    /// that the ideographs store. The review then reports no dark or light
    /// spot, and `font even` refuses to run.
    OnePen,
    /// Give each ideograph the pen scale that brings its ink to the set's
    /// median (`font even`), as a font that never chose does.
    EvenColour,
}

/// How a glyph's apexes are drawn, for `glyph set-apex`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum ApexChoice {
    /// Rounded over: a disc as wide as the strokes.
    Round,
    /// Cut level at the point.
    Flat,
    /// Drawn out to a point.
    Pointed,
    /// As the pen draws it, whatever the style's rule sets.
    Pen,
    /// Follow the style's `apex` rule again.
    Style,
}

/// Outline overrides of a glyph, for `glyph override`. An override moves one
/// point of the drawn outline (or one of its handles). It is anchored to the
/// stroke that draws the point and measured in pen widths, so every later
/// drawing, in every style, moves the same point.
#[derive(Subcommand, Debug)]
pub enum OverrideCommand {
    /// Move one point of the drawn outline, or one of its handles, and keep
    /// the move on top of the drawing. A point that an override already
    /// moves takes the new move on top. One undo step; the family's other
    /// styles take it in their pen.
    Add {
        /// The glyph whose outline to change.
        name: GlyphName,
        /// The point: x,y as `glyph show` lists the outline (an on-curve
        /// point), or a place on a stroke as <stroke>@<t>:<side>, where t
        /// runs from 0 at the stroke's start to 1 at its end and the side is
        /// left or right (`stem@0.5:left`), or <stroke>@start and
        /// <stroke>@end for the tips of its ends.
        #[arg(long, allow_hyphen_values = true)]
        at: Option<String>,
        /// The move in units, dx,dy (`8,0` moves the point 8 units right).
        #[arg(long, allow_hyphen_values = true)]
        by: Option<String>,
        /// Move only one handle of the point: `in` (of the curve that
        /// arrives at it) or `out` (of the curve that leaves it).
        #[arg(long, value_enum)]
        handle: Option<HandleChoice>,
        /// Change this override: --at anchors it at another point, --by
        /// adds to its move.
        #[arg(long)]
        id: Option<u32>,
    },
    /// The glyph's overrides: each one's anchor, its move in units in this
    /// style, the point that it moves now, and whether it is stale.
    List {
        /// The glyph whose overrides to list.
        name: GlyphName,
        /// Also list every on-curve point of the drawn outline, with its
        /// handles, the anchor that an override of it takes, and the
        /// overrides that move it, as the editor shows them.
        #[arg(long)]
        points: bool,
    },
    /// Take overrides away: those named by --id (comma separated), or all.
    /// One undo step.
    Clear {
        /// The glyph whose overrides to take away.
        name: GlyphName,
        /// The overrides to take away, by id, comma separated; every one
        /// when left out.
        #[arg(long, value_delimiter = ',')]
        id: Option<Vec<u32>>,
    },
    /// Move the skeleton near each override, so that the strokes alone draw
    /// what the overrides draw, and keep as overrides only what the skeleton
    /// cannot draw. The drawing stays within --tolerance units of what it
    /// was. One undo step; each of the family's other styles takes the new
    /// skeleton and keeps its own look with its own overrides.
    Absorb {
        /// The glyph whose overrides to take into its skeleton.
        name: GlyphName,
        /// How far in units the drawing may move from what the overrides
        /// draw now.
        #[arg(long, default_value_t = loveletter_font::skeleton_fit::TOLERANCE)]
        tolerance: f64,
    },
}

/// Which handle of an outline point an override moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum HandleChoice {
    /// The handle of the curve that arrives at the point.
    In,
    /// The handle of the curve that leaves it.
    Out,
}

/// Whether a letter joins, for `glyph join`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum JoinChoice {
    /// Join the next letter.
    On,
    /// Stand apart.
    Off,
    /// Decide from the shape.
    Auto,
}

/// Your verdict by eye on a joined pair, for `font join mark`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum JoinMarkVerdict {
    Good,
    Bad,
    /// Take the mark away.
    Clear,
}

/// The licence `font release --license` sets on the fonts it builds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum ReleaseLicense {
    /// The SIL Open Font License 1.1: use, study, modify and redistribute
    /// freely, bundled, embedded or with software, as long as the fonts are
    /// not sold by themselves and any derivative keeps this licence.
    Ofl,
}

/// The pen, for `font pen`.
#[derive(Debug, Subcommand)]
pub enum PenCommand {
    /// Report what the font's loops and joins show about its pen: loops that
    /// close up, joins drawn edge-on (a broad nib travelling along its own
    /// thick axis), and hairlines against stems. Then list pens that read
    /// better, best first. loveletter tries each pen on a copy, measures it
    /// and gives the command that sets it. Changes nothing.
    Advice,
}

/// Natural variation, for `font variants`.
#[derive(Debug, Subcommand)]
pub enum VariantsCommand {
    /// Vary the letters as in handwriting: every lowercase letter gets
    /// variants drawn from its own skeleton. `calt` rotates through them, so
    /// a letter never repeats its form twice in a row or twice in a word.
    On {
        /// How many forms of each letter the rotation cycles through, the
        /// letter as drawn among them: 2 or 3.
        #[arg(long)]
        count: Option<u8>,
        /// How far the variants depart from the letter, 0 to 1.
        #[arg(long)]
        amount: Option<f64>,
        /// Vary only a letter directly after itself (a doubled letter, `ll`,
        /// `бб`): every other letter keeps its one form.
        #[arg(long)]
        repeat_only: bool,
    },
    /// Every letter keeps its one form again: the variants leave the font.
    Off,
}

#[derive(Debug, Subcommand)]
pub enum FeaturesCommand {
    /// Make standard features from the font's own glyphs, as one undo
    /// step: zero, frac, numr, dnom, sups, subs, ordn, tnum, pnum, smcp,
    /// c2sc, locl. Adding a feature again draws its forms again.
    Add {
        /// The features to make, comma separated, such as frac,smcp.
        #[arg(required = true, value_delimiter = ',')]
        features: Vec<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum FontCommand {
    /// Create a new font: <dir>/<Family>.designspace and <dir>/<Family>-<Style>.ufo.
    New {
        /// The folder to make the font in.
        dir: FolderPath,
        /// The family name, such as Demo.
        #[arg(long)]
        family: String,
        /// The name of the first style.
        #[arg(long, default_value = "Regular")]
        style: String,
        /// Units per em: the size of the em in font units.
        #[arg(long, default_value_t = 1000)]
        upm: u16,
        /// Skeleton set to start from, one per script: latin-basic,
        /// latin-cursive, cyrillic-basic, cyrillic-cursive, greek-basic,
        /// cjk-basic (Han ideographs, each a full em wide), kana-basic
        /// (Japanese kana, the same em), hangul-basic (Korean jamo; `font
        /// compose --hangul` builds the syllables), arabic-basic,
        /// devanagari-basic, bengali-basic, gurmukhi-basic, gujarati-basic,
        /// tamil-basic, telugu-basic, kannada-basic, malayalam-basic,
        /// thai-basic, lao-basic, emoji-basic; or `none`.
        /// `template list` shows each with its script and number of glyphs;
        /// `font add-template` adds another script later.
        #[arg(long, default_value = "latin-basic")]
        template: String,
        /// Make it monospace: every glyph shares this advance.
        #[arg(long)]
        monospace: Option<f64>,
        /// The lines the letters are drawn to: `template` (the template's
        /// own) or `script` (a small x-height, about 0.35 of the em, under
        /// tall ascenders and capitals, as a script face has).
        #[arg(long, default_value = "template")]
        proportions: String,
    },
    /// Names, metrics, style, classification, brief and glyph counts.
    Info,
    /// The features that carry the font's alternates (salt, ss01…ss20, swsh,
    /// init, fina, case, smcp, frac…), each with its name and the
    /// alternates that it switches in. `font features add` makes the
    /// standard ones from the font's own glyphs.
    Features {
        #[command(subcommand)]
        action: Option<FeaturesCommand>,
    },
    /// Set the font vertically as well, or stop. `on` derives the vertical
    /// forms of its brackets and punctuation (「 turned, 。 at the top
    /// right) as parts of the glyphs that they stand for. The built font
    /// then carries vertical metrics (each glyph one em further down the
    /// column). `off` takes the derived forms and the metrics away. One
    /// undo step; running the same command again changes nothing.
    Vertical {
        /// Whether the font is set vertically too: on or off.
        #[arg(value_enum)]
        state: VerticalState,
    },
    /// Give every kana and punctuation mark that sits on the em grid a
    /// proportional advance, or take these advances away. `on` derives each
    /// advance from the glyph's ink by the style's sidebearing rule, on a
    /// line and turned a quarter down a column. The built font carries them
    /// as `palt` and, for vertical text, `vpal`; the grid stays the default.
    /// One undo step; running the same command again changes nothing.
    Proportional {
        /// Whether the kana and punctuation take proportional advances: on
        /// or off.
        #[arg(value_enum)]
        state: VerticalState,
    },
    /// The locales that the font has regional forms for (how many glyphs
    /// have a Japanese, Traditional Chinese… form), and every locale that a
    /// form can be for.
    Locales,
    /// Add a style to the family: a copy of an existing style (--from, else
    /// the first) under a new name, in a folder of its own with its own
    /// history, listed in the designspace at --location. One undo step in
    /// the family's history (the first style's).
    AddStyle {
        /// The new style's name, such as Bold.
        name: String,
        /// Where the style sits: `Weight=700, Italic=1`, or a JSON object
        /// such as {"Weight":700}. Without it, loveletter reads the place
        /// from the name (Bold is Weight=700, Italic is Italic=1). Every
        /// other axis stays at its default. When another style already sits
        /// at that place, loveletter adds an axis named after the style.
        #[arg(long)]
        location: Option<JsonText>,
        /// The style to copy; the family's first style when left out.
        #[arg(long)]
        from: Option<String>,
        /// The weight to draw it at: a number from 1 to 1000 or a word
        /// (light, bold, black…); `keep` copies the drawing as it is.
        /// Without it, the weight that its place gives (Bold is 700). Without
        /// --location it also places the style at that weight.
        #[arg(long)]
        weight: Option<String>,
    },
    /// Take a style out of the family, as one undo step in the family's
    /// history (the first style's). Its source and instance leave the
    /// designspace, together with each axis on which no other style sits
    /// off the default. Its folder stays in `.loveletter/removed-styles/`
    /// until the step can no longer be undone. `undo` puts all of it back.
    RemoveStyle {
        /// The style to take out, by name.
        name: String,
    },
    /// Rename a style everywhere it is named: the font's style name, the
    /// designspace source and instance, and its UFO and folder. Renaming a
    /// style to its own name only mends a UFO named after another style.
    RenameStyle {
        /// The style's name now.
        old: String,
        /// The name to give it.
        new: String,
    },
    /// The family's styles (its designspace sources and its masters): which
    /// is the first, where each sits on the axes, and which glyphs a style
    /// draws its own way.
    Styles,
    /// Measure every glyph: the spread of stems and sidebearings (mean,
    /// stddev, median and p10/p90, with the count), and the outliers.
    /// With --against, the report puts the same numbers beside a shipping
    /// font's vertical metrics, stems, sidebearings, set width, measured
    /// overshoot, kerning and the ink's mass-centre, each with its
    /// percentiles. Values that a built font does not store (the overshoot
    /// rule, terminals, pen angle, join thinning) are left out. A .ttc is
    /// read at its first face.
    Measure {
        /// A built font to compare our numbers with (.ttf, .otf or .ttc).
        #[arg(long)]
        against: Option<std::path::PathBuf>,
    },
    /// Ten numbers that express the font's qualities, for comparing fonts:
    /// each measured quality as mean, stddev, median and p10/p90, plus the
    /// ink's mass-centre. --detailed adds every percentile from
    /// p5/10/25/50/75/90/95.
    Qualities {
        /// Report every percentile from p5/10/25/50/75/90/95 beside the
        /// headline median and p10/p90.
        #[arg(long)]
        detailed: bool,
    },
    /// How far the font is from a reference, per quality and in total, with
    /// the command that moves each axis.
    Distance {
        /// The built font to measure against (.ttf, .otf or .ttc).
        #[arg(long)]
        against: PathBuf,
        /// How much each axis counts (JSON object, axis name to weight, or
        /// @file, @-); axes left out weigh 1. `font suggest` proposes one.
        #[arg(long)]
        weights: Option<JsonText>,
        /// The size the font is cut for: `text` gives aperture, spacing and
        /// x-height more weight and contrast less; `display` does the
        /// reverse. Read from the brief when omitted.
        #[arg(long)]
        size: Option<String>,
    },
    /// Say what "done" means for this font. Omitted values keep their
    /// current setting; --clear forgets the target.
    SetTarget {
        /// The largest weighted distance to the reference that still counts as done.
        #[arg(long)]
        distance: Option<f64>,
        /// The built font the distance is measured against.
        #[arg(long)]
        against: Option<PathBuf>,
        /// How much each distance axis counts (JSON object, @file, @-).
        #[arg(long)]
        weights: Option<JsonText>,
        /// The worst review remark still allowed: none, low, medium or high.
        #[arg(long)]
        review: Option<String>,
        /// The lowest evenness that a rendered specimen word may have, 0 to 1.
        #[arg(long)]
        rhythm: Option<f64>,
        /// The scripts the font must cover, e.g. latin,cyrillic.
        #[arg(long, value_delimiter = ',')]
        scripts: Option<Vec<String>>,
        /// Forget the target.
        #[arg(long)]
        clear: bool,
    },
    /// Is the font done? Reports lints, review, shaping proofs, coverage and
    /// the distance to the reference, then the first thing that blocks it.
    Score {
        /// Measure the distance against this built font instead of the target's.
        #[arg(long)]
        against: Option<PathBuf>,
        /// The distance weights to use instead of the target's: a JSON
        /// object, @file or @-.
        #[arg(long)]
        weights: Option<JsonText>,
        /// Measure Han coverage against your own frequency list (one character
        /// per line, most frequent first) instead of the built-in order.
        #[arg(long)]
        frequency_file: Option<PathBuf>,
    },
    /// How much of each target script the font draws. For Han, it reports
    /// how many of the 500, 1000 and 2500 most frequent characters it draws,
    /// and how many of each level of the 通用规范汉字表 (for a Japanese font
    /// the kana, 常用漢字 and 人名用漢字; for a Korean one the Hangul
    /// syllables and 교육용 기초 한자). The missing ones follow band by
    /// band, most frequent first.
    Coverage {
        /// Your own frequency list (one character per line, most frequent
        /// first; a count may follow after a tab) instead of the built-in
        /// order, for this command only.
        #[arg(long, conflicts_with_all = ["save_frequency", "clear_frequency"])]
        frequency_file: Option<PathBuf>,
        /// Save this frequency list with the font: `font score`, `font
        /// coverage` and the briefing use it from now on. One undo step.
        #[arg(long, conflicts_with = "clear_frequency")]
        save_frequency: Option<PathBuf>,
        /// Forget the list saved with the font and go back to the built-in
        /// lists. One undo step.
        #[arg(long)]
        clear_frequency: bool,
        /// How many missing characters each band lists.
        #[arg(long, default_value_t = 100)]
        limit: usize,
    },
    /// Measure a word as a reader sees it: colour, spacing and counter
    /// evenness of the rendered line, without writing a picture.
    Rhythm {
        /// The word to measure.
        text: String,
        /// Measure a master's style instead of the font's own.
        #[arg(long)]
        master: Option<String>,
        /// Height of the raster the word is measured on, in pixels.
        #[arg(long, default_value_t = 256)]
        height: u32,
    },
    /// Whether a reader can tell the letters apart. loveletter sets test
    /// words rich in confusable letters, and every letter of the font alone,
    /// at a size in pixels. The platform's text recogniser reads them back,
    /// and the score is the fraction read as written.
    Legibility {
        /// More words to test, beside the built-in Latin, Cyrillic and Han ones.
        #[arg(long, num_args = 1..)]
        words: Vec<String>,
        /// The size to draw the text at, in pixels per em (default 24; below
        /// 24 each line of characters is read at three pixel phases).
        #[arg(long)]
        size: Option<u32>,
        /// The languages to read in, as BCP 47 tags (zh-Hans,en-US); by
        /// default each word in its script's own.
        #[arg(long, value_delimiter = ',')]
        languages: Vec<String>,
        /// A built font (.ttf, .otf, .ttc) to read the same way, for comparison.
        #[arg(long)]
        against: Option<std::path::PathBuf>,
        /// Set the text with these features' alternates on (comma
        /// separated: ss01, salt, swsh…, as `font features` lists them),
        /// in this font and the one --against names, so a stylistic set is
        /// read in place of the default forms.
        #[arg(long, value_delimiter = ',')]
        features: Vec<String>,
        /// Read every character the font draws alone, not a sample of 1,200
        /// (about 45 minutes for 21,000 characters on a Mac).
        #[arg(long)]
        all_characters: bool,
        /// Scripts to leave out, words and characters both (comma separated:
        /// cyrillic, han, latin…).
        #[arg(long, value_delimiter = ',')]
        skip_scripts: Vec<String>,
        /// Read only these characters alone, every one of them (`茶菜著`).
        #[arg(long, conflicts_with = "set")]
        characters: Option<String>,
        /// Read only the characters of this set alone, every one of them: a
        /// template (`cjk-basic`) or a script (`han`).
        #[arg(long)]
        set: Option<String>,
        /// Read every character this many times, on lines in a new order each
        /// time, and count it misread only when most readings are wrong. A
        /// reader takes a character partly by its neighbours; 3 rounds keep
        /// only what the character shows itself.
        #[arg(long, default_value_t = 1)]
        rounds: usize,
    },
    /// How alike every character is to the same character in a built font,
    /// worst first. loveletter draws each character small, crops it to its
    /// ink, blurs it until the weight of its strokes no longer counts, and
    /// compares the two. A character built from the wrong parts, or with a
    /// part squeezed to a speck, comes out unlike the other. This check
    /// covers the rare ideographs that a text recogniser does not know.
    /// Changes nothing.
    Likeness {
        /// A built font (.ttf, .otf, .ttc) drawing the same characters.
        #[arg(long)]
        against: std::path::PathBuf,
        /// Which face of a .ttc, first is 0.
        #[arg(long, default_value_t = 0)]
        face: u32,
        /// Only the characters of this script (han, latin, cyrillic, greek,
        /// kana, hangul …), as `font coverage` names them.
        #[arg(long)]
        script: Option<String>,
        /// How many of the least alike to list.
        #[arg(long, default_value_t = 50)]
        top: usize,
    },
    /// Every character beside the same character in other fonts, most
    /// different first. Each character takes the first of the fonts named
    /// that draws it. Four measures say how different two drawings are:
    /// shape, weight, proportion and size. Changes nothing.
    Compare {
        /// A font to compare with: a font file (.ttf, .otf, .ttc) or an
        /// installed font's name (`Hiragino Sans GB`). Repeat it to name
        /// several, in the order to try them. Left out, the platform's own
        /// text faces are tried.
        #[arg(long)]
        against: Vec<String>,
        /// Only the characters of this set: a template (`cjk-basic`,
        /// `arabic-basic` …) or a script (`han`, `arabic` …).
        #[arg(long)]
        set: Option<String>,
        /// How many characters to list.
        #[arg(long, default_value_t = 50)]
        top: usize,
        /// List the least different first.
        #[arg(long)]
        least_first: bool,
        /// Write the listed characters as a PNG: each beside its reference,
        /// with a bar under the pair as long as their difference.
        #[arg(long)]
        sheet: Option<WrittenPath>,
    },
    /// Draw every glyph again with this build's drawing engine, as one undo
    /// step. This updates a font that an older engine drew (`outlines_stale`
    /// in the review) without replaying its history. Only the glyphs that
    /// come out different are written. A baked glyph (one whose outline is
    /// its whole source) keeps its outline. The reply says how far each
    /// glyph moved; with --dry-run nothing is written.
    Redraw {
        /// Write a PNG of the glyphs that moved by a unit or more: each as
        /// the font stores it, as the engine draws it now, and both in one
        /// place, the one that moved furthest first. The sheet is cut into
        /// pages of eight rows; the pages after the first go to files named
        /// after this one (`-2`, `-3`).
        #[arg(long)]
        sheet: Option<WrittenPath>,
    },
    /// What a designer would say about every glyph, worst first, each remark with its fix.
    Review {
        /// Run the fixes that are complete commands on one glyph (`glyph
        /// set-sidebearings o --left 28 --right 28`), each as its own undo
        /// step, worst first. A fix that leaves its numbers to the designer,
        /// or that changes the whole font, is reported and left.
        #[arg(long)]
        fix: bool,
    },
    /// Level the colour across the Han set, as one undo step. Every
    /// ideograph gets the pen scale that brings its ink to the set's median.
    /// The scale stays within the range in which a stroke survives text
    /// size (0.8 to 1.25). A second run changes nothing. With
    /// `--follow-structure`, loveletter removes the stored scales instead.
    /// Each character's pen is then derived from its own drawing every time
    /// it is drawn. A redrawn part then rebalances the character by itself,
    /// and nothing goes stale.
    Even {
        /// Remove every stored pen scale, so each character's pen follows its
        /// own structure (see `expand`).
        #[arg(long)]
        follow_structure: bool,
        /// Level the colour of the letters instead of the ideographs: each
        /// letter of a set (a script and a kind: lowercase letters, capitals)
        /// takes the pen scale that brings its grey to the set's median,
        /// within 0.8 to 1.25. A letter that would crack at its new scale
        /// keeps the one it has.
        #[arg(long)]
        letters: bool,
        /// With --letters: level only the letters of these scripts, comma
        /// separated (`latin,cyrillic`). Every script when left out.
        #[arg(long, value_name = "TAGS", requires = "letters", value_delimiter = ',')]
        script: Vec<String>,
    },
    /// Show or choose what the font aims at in the weight of its
    /// ideographs. `one-pen` draws every ideograph with the style's pen, so
    /// a dense character sets a darker grey on purpose: the review then
    /// reports no `too_dense` or `too_light`, and `font even` refuses to
    /// undo the choice. `even-colour` aims at an even colour, as a font that
    /// never chose does. Choosing one pen also removes the pen scales that
    /// the ideographs store, in every style. It keeps a share set with
    /// `glyph set-pen-scale --at-most` and a pen of a glyph's own, and lists
    /// both with their commands (`off_the_pen`). Choosing is one undo step
    /// and reaches every style of the family. Without a choice, the command
    /// shows the policy.
    WeightPolicy {
        /// The policy to choose. Without it, the command shows the policy
        /// in use.
        #[arg(value_enum)]
        policy: Option<WeightPolicyChoice>,
    },
    /// Set each Han character in its em cell as a shipping face does, as one
    /// undo step. The character's face is centred, then pulled a quarter of
    /// the way against its centre of gravity (at most 3% of the em), inside
    /// the 92% band. Where `face_off` reports the face as off, it is scaled
    /// to the set's face, and a boxy face is drawn slightly smaller whatever
    /// its size now. A crowded centre (中宫) gets more space between its
    /// parts. A second run changes nothing.
    Balance {
        /// Only these characters (海) or glyphs (uni6D77); default is every
        /// drawn ideograph.
        glyphs: Vec<GlyphName>,
    },
    /// Seed another template's glyphs into this font (names it already has are left alone).
    /// `terminal` generates box drawing, blocks, braille and Powerline
    /// symbols for the font's own cell and pen. In a monospace font each
    /// glyph that is added is fitted to the cell.
    AddTemplate {
        /// The template to add, by name, as `template list` lists it.
        name: String,
    },
    /// Link every look-alike drawn like its Latin letter (Cyrillic `о` and
    /// `o`, Greek `Α` and `A`). The look-alike takes the letter as a part, so
    /// redrawing the letter also redraws it. Look-alikes drawn in their own
    /// way are listed and left alone. One undo step.
    LinkLookalikes,
    /// Add ligatures from a JSON array (or @file, @-): each a name, the
    /// glyphs it replaces, a kind (liga|calt) and its skeletons.
    AddLigatures {
        /// The ligatures, as a JSON array; @file, or @- for stdin.
        #[arg(long, conflicts_with_all = ["preset", "compose"])]
        ligatures: Option<JsonText>,
        /// A built-in set: `code`, deprecated: it is `font add-code-ligatures`.
        #[arg(long, conflicts_with = "compose")]
        preset: Option<String>,
        /// Compose this letter's ligatures from the font's own letters: its
        /// doubled ligature (itself after itself, `b_b`, `l_l`, `б_б`), and
        /// for `f` also fi fl ff ffi ffl ft fb fh fk fj. They are composed
        /// again whenever one of those letters changes.
        #[arg(long)]
        compose: Option<String>,
    },
    /// Add the standard coding ligatures (arrows, equality, comparison,
    /// pipes, comments) and the runs of `-` and `=` of any length, drawn from
    /// the font's own strokes and kept on the monospace grid. One undo step.
    AddCodeLigatures,
    /// Compose Han characters from their structures. With --han, loveletter
    /// uses the structures that the tool ships (Henry Chan's, MIT). With
    /// --ids-file, it reads a file with one line per character,
    /// `U+6D77<TAB>海<TAB>⿰氵每`. Each character is laid out from its parts
    /// for the font's pen and em, and placed as live parts. A character not
    /// in the font is added. One undo step; a second run changes nothing.
    /// With --hangul, the Hangul syllables are composed from their jamo
    /// instead, by Unicode's own rule.
    Compose {
        /// The structure file (`U+6D77<TAB>海<TAB>⿰氵每` per line; `#` and
        /// `;` start a comment).
        #[arg(
            long,
            required_unless_present_any = ["hangul", "han"],
            conflicts_with_all = ["hangul", "han"]
        )]
        ids_file: Option<PathBuf>,
        /// Compose from the structures that the tool ships. The value is
        /// these characters (`海品林`); or a number, for that many of the
        /// characters that the font lacks, in the order of the list that
        /// `font coverage` measures it against; or no value (or `all`), for
        /// every character that the shipped structures decompose, with parts
        /// before the characters that use them. Parts that are composed in
        /// turn come first.
        #[arg(
            long,
            conflicts_with = "hangul",
            value_name = "CHARS|N|all",
            num_args = 0..=1,
            default_missing_value = "all"
        )]
        han: Option<String>,
        /// With --han and no characters: compose every character of the
        /// block (--block) that the font lacks, parts before the characters
        /// built on them. For each character left out, the reply gives the
        /// reason (the structures leave it whole, or a part is missing). A
        /// part that the font lacks is drawn from a similar part that the font
        /// draws (戶 from 户, 氺 from 水).
        #[arg(long, requires = "han", conflicts_with = "hangul")]
        missing: bool,
        /// The code points --missing composes: `U+4E00..U+9FFF` (the CJK
        /// Unified Ideographs, the default), `U+3400-U+4DBF`, or one.
        #[arg(long, requires = "missing", value_name = "RANGE")]
        block: Option<String>,
        /// With --missing: add each part that nothing in the font resembles
        /// as a placeholder cross. The characters built on it then compose
        /// too, and follow it once it is drawn. Without it they are listed.
        #[arg(long, requires = "missing")]
        placeholders: bool,
        /// Compose Hangul syllables from their jamo: `common` (the 2,350 of
        /// KS X 1001 that Korean text uses, the default), `all` (11,172) or `old`
        /// (the old-Hangul blocks of the Extended-A leading consonants and
        /// Extended-B vowels, named for their jamo).
        #[arg(long, num_args = 0..=1, default_missing_value = "common", value_name = "SET")]
        hangul: Option<String>,
        /// Compose characters drawn by hand too (their drawing is replaced;
        /// undo brings it back). Without it they are listed and left alone.
        #[arg(long)]
        redraw: bool,
    },
    /// Propose a style from the brief and classification, with reasons; --apply sets it.
    Suggest {
        /// Set the proposed style on the font.
        #[arg(long)]
        apply: bool,
        /// Print the brief words that the engine recognises, each with its move and reason; needs no font.
        #[arg(long, conflicts_with = "apply")]
        vocabulary: bool,
    },
    /// Space glyphs from their shapes: one rule, every sidebearing, one undo
    /// step. Placeholders keep the spacing that the template gave them.
    Space {
        /// Sidebearing of a straight stem as a fraction of the pen width:
        /// by default the tightness at which the whole font was last spaced
        /// (`spacing` in `font info`), else 0.6.
        #[arg(long)]
        tightness: Option<f64>,
        /// Only these glyphs; default is every glyph with an outline.
        glyphs: Vec<GlyphName>,
        /// Set the sidebearings from the words that people read instead.
        /// Each glyph's sides move by the amount that leaves the least
        /// kerning to do over the pairs that it often appears in
        /// (--tightness is not used).
        #[arg(long)]
        from_words: bool,
        /// A text of your own whose words are added to the lists (or replace
        /// them, for a script without a list); implies --from-words.
        #[arg(long, value_name = "PATH")]
        words_file: Option<PathBuf>,
    },
    /// Rename the family and style, and set what the built font records
    /// about who made it and how it is shared. Omitted values keep their
    /// current setting, and an empty value clears a statement or a link.
    SetInfo {
        /// The new family name.
        #[arg(long)]
        family: Option<String>,
        /// The new style name.
        #[arg(long)]
        style: Option<String>,
        /// The copyright line (name ID 0).
        #[arg(long)]
        copyright: Option<String>,
        /// The licence as a person reads it (name ID 13).
        #[arg(long)]
        license: Option<String>,
        /// The address of the licence text (name ID 14): a web address that
        /// starts with https:// or http://.
        #[arg(long)]
        license_url: Option<String>,
        /// The version, as `major.minor` (name ID 5). It is stored as a
        /// person reads a number: `1.1` and `1.10` are 1.100, and three
        /// digits are exact (`1.001`). The version belongs to the family:
        /// it goes to every style that has another version, unless --only
        /// keeps it to this style.
        #[arg(long)]
        version: Option<String>,
        /// Who designed the font (name ID 9), as a person reads it.
        #[arg(long)]
        designer: Option<String>,
        /// The designer's page on the web (name ID 12): a web address that
        /// starts with https:// or http://.
        #[arg(long)]
        designer_url: Option<String>,
        /// Who makes or publishes the font (name ID 8): a foundry, a studio
        /// or a person.
        #[arg(long)]
        manufacturer: Option<String>,
        /// The manufacturer's page on the web (name ID 11): a web address
        /// that starts with https:// or http://.
        #[arg(long)]
        manufacturer_url: Option<String>,
        /// In a family, rename the style everywhere it is named too: the
        /// designspace source and instance, its UFO and folder (as `font
        /// rename-style`). Files are outside history, so to undo them, rename
        /// the style back. Without it only the font's own names change, in
        /// one undo step.
        #[arg(long)]
        files: bool,
    },
    /// Set vertical metrics. Omitted values keep their current setting;
    /// --remap moves the glyphs onto the new lines too.
    SetMetrics(MetricsArgs),
    /// Set the font-wide pen and stroke rules (JSON, or @file, or @- for stdin).
    SetStyle {
        /// The pen, as JSON; @file, or @- for stdin.
        #[arg(long)]
        pen: Option<JsonText>,
        /// The stroke rules, as JSON; @file, or @- for stdin.
        #[arg(long)]
        rules: Option<JsonText>,
    },
    /// Give one script (cyrillic, latin, …) its own pen and stroke rules;
    /// its glyphs without a pen of their own follow them. Omitted values
    /// start from the script's current style, else the font style.
    SetScriptStyle {
        /// The script, such as cyrillic or latin.
        script: String,
        /// The script's pen, as JSON; @file, or @- for stdin.
        #[arg(long)]
        pen: Option<JsonText>,
        /// The script's stroke rules, as JSON; @file, or @- for stdin.
        #[arg(long)]
        rules: Option<JsonText>,
    },
    /// Hand a script back to the font style.
    ClearScriptStyle {
        /// The script to hand back, such as cyrillic.
        script: String,
    },
    /// The pen as loveletter reads it from the font's own loops and joins:
    /// loops that close up, joins drawn edge-on, hairlines against stems,
    /// and better pens, each tried on a copy and measured.
    #[command(subcommand)]
    Pen(PenCommand),
    /// Replay the font's recorded changes onto a new base: a template as
    /// this build ships it (the font itself is rebuilt on it), or another
    /// font (the changes are made there). Whole-font runs (`font join on`,
    /// `kern auto`) run again on the new base instead of being copied.
    /// Changes that no longer apply are skipped, each with the reason. One
    /// undo step in the font that changes; --dry-run lists everything and
    /// changes nothing.
    Rebuild {
        /// A template name (`template list`) or a font (.designspace, .ufo
        /// or a folder holding one).
        #[arg(long)]
        onto: String,
        /// Replay from this history entry on (`history` lists them); from
        /// the first when left out.
        #[arg(long)]
        from: Option<u64>,
    },
    /// Set category, Vox class and tags.
    SetClassification {
        /// The kind of face: serif, sans_serif, slab, script, display or
        /// monospace.
        #[arg(long)]
        category: Option<String>,
        /// The Vox-ATypI class, such as humanist or geometric.
        #[arg(long)]
        class: Option<String>,
        /// Words that describe the face, comma separated.
        #[arg(long, value_delimiter = ',')]
        tags: Option<Vec<String>>,
    },
    /// Set the free-text brief that steers suggestions.
    SetBrief {
        /// What the font is for and how it should feel, in a few words.
        brief: String,
    },
    /// Build a TrueType font file from the source, or a web font (WOFF2,
    /// WOFF) made from it.
    Build {
        /// Where to write: a `.ttf` file, a `.woff2` or `.woff` web font
        /// (made from the TrueType), or a folder (any path without a font
        /// extension) that gets one TrueType file per style. In a family of
        /// several styles, a file path is a stem: each style builds to it
        /// with the style's name added before the extension (`out.ttf` →
        /// `out-Bold.ttf`), in the family's order.
        #[arg(long)]
        out: WrittenPath,
        /// Read the file back and refuse if any glyph or code point is
        /// missing, or if another drawing engine drew the outlines (`font
        /// redraw` draws them again).
        #[arg(long)]
        check: bool,
        /// A variable font from every master, along the font's axes.
        #[arg(long)]
        variable: bool,
        /// Leave the font unhinted. Hints are written from the skeleton by
        /// default (a static font only); this is for comparing the two.
        #[arg(long)]
        no_hint: bool,
        /// The largest size that the built file may have before the build
        /// warns and names the feature that made it so large: `500KB` unless
        /// set (a text face for the web), `2MB`, `150000` (bytes). Nothing is
        /// stored.
        #[arg(long, value_name = "SIZE")]
        budget: Option<String>,
    },
    /// Check the family as a foundry's gate would before it ships: every
    /// style is built, and the built files are read for what the stores
    /// refuse. Each finding names its style, what is wrong and the command
    /// that answers it: a family name or version that differs between the
    /// styles, style bits that say something other than the style name, a
    /// weight class off the style's place on the Weight axis, line heights
    /// that differ between the tables or the styles, `.notdef` not first, a
    /// glyph name that is no name, a mark that `GDEF` does not class as one,
    /// a kern wider than a quarter of the em, a licence or copyright or
    /// version not stated, and axes that no `STAT` table names. Nothing is
    /// written.
    ReleaseCheck,
    /// Build the family for distribution. Every style's TrueType goes into a
    /// folder. Each gets the licence, copyright and version that the style
    /// does not yet state (with --license ofl, the SIL Open Font License
    /// 1.1), and installable embedding (fsType 0, which every build already
    /// writes). Each style's TTF is zipped with the OFL's OFL.txt, beside its
    /// WOFF2 and WOFF. The whole family is zipped once, named after it
    /// (lords-connected.zip). Each style's row counts its characters and
    /// glyphs. Setting the licence is one undo step per style.
    Release {
        /// The folder to write into (made if missing).
        #[arg(long)]
        out: FolderPath,
        /// Set the licence where a style does not state one: the SIL Open
        /// Font License 1.1, its URL, the version `1.000`, and a copyright
        /// taken from the font's designer (or its family). When omitted,
        /// nothing is set and the files build from what the font already
        /// states.
        #[arg(long, value_enum)]
        license: Option<ReleaseLicense>,
    },
    /// Build the family for a website. Each style is built and hinted as
    /// `font release` builds it, then cut down to the characters that the
    /// chosen languages and a site's own pages need. The cut keeps every
    /// glyph that those characters reach through the font's features, with
    /// the kerning, mark positions, names, licence and line metrics. Each
    /// style is written as WOFF2 beside a stylesheet with an @font-face rule
    /// for each file (`sea-of-love.css`). A character that a style does not
    /// draw is listed as missing. Changes nothing in the font.
    ReleaseWeb {
        /// The folder to write the WOFF2 files and the stylesheet into (made
        /// if missing).
        #[arg(long)]
        out: FolderPath,
        /// The languages whose characters to keep, comma separated: en
        /// (English), ru (Russian), zh-Hans (Simplified Chinese: the 3,500
        /// characters of level 1 of the 通用规范汉字表, with CJK punctuation,
        /// full-width and vertical forms).
        #[arg(long, value_delimiter = ',', value_name = "TAGS")]
        languages: Vec<String>,
        /// More characters to keep, typed as text.
        #[arg(long, value_name = "TEXT")]
        characters: Option<String>,
        /// A file or folder whose text says which characters to keep: the
        /// text of HTML pages and the attributes that a reader sees,
        /// Markdown and text files, and what CSS writes with `content:`. A
        /// folder is read whole, except for hidden folders and
        /// node_modules. Repeat the flag to name several.
        #[arg(long, value_name = "PATH", value_hint = clap::ValueHint::AnyPath)]
        characters_from: Vec<PathBuf>,
        /// Split the Han characters into files of 200, most frequent first,
        /// each with its own unicode-range, so that a page downloads only the
        /// files that hold its characters. Every other character stays in one
        /// base file.
        #[arg(long)]
        slices: bool,
        /// Also write the characters that the cut leaves out, as one file
        /// per style under this tag, in a face of its own: `--the-rest rest`
        /// writes `SeaofLove-Regular-rest.woff2` in the face "Sea of Love
        /// Regular Rest". A page that shows the whole font links that face;
        /// the site's own pages never download it.
        #[arg(long, value_name = "TAG")]
        the_rest: Option<String>,
    },
    /// Proof every style of the family. For each script that the font
    /// covers, the proof sets every lowercase pair (in a joined font, every
    /// join), every capital before every lowercase letter, and punctuation
    /// between words (Han: its most frequent characters and pairs). It writes
    /// PNG pages at a reading size and a large size to the font's
    /// `.loveletter/proof/`. Compared with the last proof, the report names
    /// the items and glyphs that changed, with a picture of each changed
    /// page. Unchanged cells are reused, not drawn again. With --against,
    /// the same items are set in a built font (the family's last release,
    /// for example) and ranked by how much of their ink differs.
    Proof {
        /// Print the last proof's report, drawing nothing.
        #[arg(long, conflicts_with = "against")]
        last: bool,
        /// A built font (.ttf, .otf or .ttc) to set the same items in,
        /// beside one style (the one that --in-style names, else the family's
        /// first). Every item is ranked by the fraction of its ink that
        /// differs at the large size (`changed`, top first). A picture of
        /// each page that differs goes to `.loveletter/proof/against/`.
        /// Items that the built font cannot set are listed, not refused.
        #[arg(long, value_name = "FONT")]
        against: Option<PathBuf>,
        /// Keep only the items that differ most, this many.
        #[arg(long, requires = "against", value_name = "N")]
        top: Option<usize>,
    },
    /// A web specimen: a folder with the built font (WOFF2, WOFF and
    /// TrueType), the CSS that a browser needs to set it (joined letters
    /// unspaced, the font's features on), and a page of samples that runs
    /// its own checks. In a family, the folder holds every style, an
    /// @font-face rule for each, and a page that sets them together. With
    /// --check, the command reports instead what in a site's stylesheet
    /// would space joined letters apart.
    #[command(group = clap::ArgGroup::new("specimen").required(true).args(["web", "check"]))]
    Specimen {
        /// The folder to write the specimen into (made if missing).
        #[arg(long)]
        web: Option<FolderPath>,
        /// One style of the family only (its name, any case); every style
        /// when not given.
        // The parser drops a requirement when the argument that it requires
        // conflicts with one that is given. Without the conflict, it would
        // take `--style` with `--check` and the command would ignore it.
        #[arg(long, requires = "web", conflicts_with = "check")]
        style: Option<String>,
        /// A stylesheet or page (.css, .html) to search for rules that would
        /// open the joins: letter-spacing, ligatures or `calt` turned off,
        /// justification between characters.
        #[arg(long)]
        check: Option<PathBuf>,
    },
    /// TrueType hints, written from the skeleton: see what was found.
    #[command(subcommand)]
    Hint(HintCommand),
    /// Set the axes of variation (JSON array of {name, tag, minimum, default, maximum}).
    SetAxes {
        /// The axes, as a JSON array of {name, tag, minimum, default,
        /// maximum}; @file, or @- for stdin.
        #[arg(long)]
        axes: JsonText,
    },
    /// Add or replace a master: a name, a location on the axes, and the style it is drawn with.
    SetMaster {
        /// The master's name.
        #[arg(long)]
        name: String,
        /// The master's place on the axes: a JSON object of axis names to
        /// values, such as {"Weight":700}.
        #[arg(long)]
        location: JsonText,
        /// The master's style, as JSON {pen, rules}. A part left out takes
        /// the font's style.
        #[arg(long)]
        style: Option<JsonText>,
        /// The master's pen alone, as JSON. The rules then come from the
        /// font's style.
        #[arg(long, conflicts_with = "style")]
        pen: Option<JsonText>,
    },
    /// Remove a master.
    RemoveMaster {
        /// The master to remove, by name.
        name: String,
    },
    /// List the axes and masters.
    Masters,
    /// Marks: named shapes the font owns (a drop, a flame) placed in glyphs
    /// by reference, so changing a mark changes every glyph that places it.
    #[command(subcommand)]
    Mark(MarkCommand),
    /// Joined (cursive) letters: turn joining on or off, check how every
    /// pair joins, or show and set the join style.
    #[command(subcommand)]
    Join(JoinCommand),
    /// Blind reading: sheets of characters for a reader who reads by eye,
    /// and the score of the reader's answers beside a reference font.
    #[command(subcommand)]
    Reading(ReadingCommand),
    /// Natural variation: each lowercase letter carries variants drawn from
    /// its own skeleton, rotated by position. On or off.
    #[command(subcommand)]
    Variants(VariantsCommand),
    /// Make the font monospace (every glyph shares one advance) or proportional again.
    /// A glyph that already stands on the cell stays exactly as it is.
    SetMonospace {
        /// The advance every glyph will share. A glyph with another advance
        /// is recentred, and ink wider than the cell is narrowed.
        #[arg(long, conflicts_with = "off")]
        advance: Option<f64>,
        /// Let advances vary again; they keep their current values.
        #[arg(long)]
        off: bool,
    },
    /// Draw text with another font's own outlines as a foreground SVG to trace
    /// or hold beside loveletter's letters.
    Foreground {
        /// The text to draw.
        text: String,
        /// The built font whose outlines to draw.
        #[arg(long)]
        against: PathBuf,
        /// Where to write the SVG.
        #[arg(long)]
        out: WrittenPath,
        /// Fill the shapes (a solid reference) instead of stroking the
        /// outline (a line to trace, the default).
        #[arg(long)]
        fill: bool,
    },
    /// Bake another font's outlines into this font: each character in `text`
    /// becomes that glyph's outline, scaled to this font's upm, as one undo
    /// step. The starting point for a font built on a reference.
    Import {
        /// The built font to draw from.
        #[arg(long)]
        against: PathBuf,
        /// The characters to import, e.g. "абвгдежз".
        #[arg(long)]
        text: String,
    },
    /// Read another font's GPOS kerning pairs and write them into this font's
    /// kerning, mapping its glyphs to ours by code point, as one undo step.
    ImportKerning {
        /// The built font whose `kern` feature to read.
        #[arg(long)]
        against: PathBuf,
    },
    /// Read a shipping font (.ttf, .otf, .ttc) in as a new font of its own:
    /// outlines baked, metrics, code points and glyph names kept, and its
    /// kerning brought in as pairs set by hand. The tool only shows and
    /// measures the outlines; the font's licence governs what may be done
    /// with them. Needs no --font.
    ImportTtf {
        /// The font file to read.
        path: PathBuf,
        /// The folder for the new font's designspace and UFO.
        #[arg(long)]
        out: FolderPath,
        /// The family name to give the new font; the font file's own when
        /// left out.
        #[arg(long)]
        family: Option<String>,
        /// The style name to give the new font; the font file's own when
        /// left out.
        #[arg(long)]
        style: Option<String>,
        /// Which face of a .ttc, first is 0.
        #[arg(long, default_value_t = 0)]
        face: u32,
    },
    /// Read the letters that a picture contains and import them as glyphs:
    /// every letter that the platform's text recogniser finds, or only those
    /// in `letters`.
    /// On Linux, `font scan --letters` names the letters instead.
    ImportGlyphs {
        /// A picture of letters (PNG or JPEG): dark ink on a light page.
        #[arg(long)]
        file: Option<PathBuf>,
        /// Only import these characters, e.g. "дбё". Without it, every letter
        /// that the picture holds is imported.
        #[arg(long)]
        letters: Option<String>,
        /// Advance width for the imported glyphs.
        #[arg(long, default_value_t = 600.0)]
        advance: f64,
        /// Languages to read the picture with, e.g. "ru-RU,en-US".
        #[arg(long)]
        languages: Option<String>,
        /// A boxes file that gives each letter's place on the picture,
        /// written by hand or by `--annotate`. loveletter imports exactly
        /// what the file lists, and the file names the picture itself. Not
        /// with `--file`, which reads the picture instead.
        #[arg(long)]
        annotations: Option<PathBuf>,
        /// Write what the text recogniser found to this file as a boxes file,
        /// for a person to correct before importing. Imports nothing. Needs `--file`.
        #[arg(long)]
        annotate: Option<WrittenPath>,
    },
    /// Scan a sheet for letters, trace each, and import them as glyphs. The
    /// letters are assigned in reading order (left to right, top to bottom)
    /// to the characters in `letters`.
    Scan {
        /// A scanned alphabet sheet (PNG or JPEG): dark ink on a light page.
        #[arg(long)]
        file: PathBuf,
        /// The letters, in the sheet's order, e.g. "абвгдежз". Needed to
        /// import; with `--annotate` it may be left out, and every box is
        /// written unnamed.
        #[arg(long, default_value = "")]
        letters: String,
        /// Advance width for the imported glyphs.
        #[arg(long, default_value_t = 600.0)]
        advance: f64,
        /// Write the sheet's shapes as a boxes file instead of importing.
        /// The file has one box per shape in the ink. The boxes carry the
        /// given letters in order where the counts agree, and stay blank
        /// where they do not. A person then names or removes the odd ones and
        /// imports with `font import-glyphs --annotations`. Needs no text
        /// recogniser.
        #[arg(long)]
        annotate: Option<WrittenPath>,
    },
}

#[derive(Debug, Args)]
pub struct MetricsArgs {
    /// Units per em: the size of the em in font units.
    #[arg(long)]
    pub upm: Option<u16>,
    /// The height of the ascender line above the baseline, in font units.
    #[arg(long)]
    pub ascender: Option<f64>,
    /// The depth of the descender line, in font units: negative, below the
    /// baseline.
    #[arg(long, allow_negative_numbers = true)]
    pub descender: Option<f64>,
    /// The height of the lowercase letters, in font units.
    #[arg(long)]
    pub x_height: Option<f64>,
    /// The height of the capitals, in font units.
    #[arg(long)]
    pub cap_height: Option<f64>,
    /// The slant in degrees from upright; a negative angle leans to the
    /// right.
    #[arg(long, allow_negative_numbers = true)]
    pub italic_angle: Option<f64>,
    /// Move every glyph onto the new lines, zone by zone (a lowercase top to
    /// the new x-height, a capital's to the new cap height, a ligature's
    /// parts each to their own), with the metrics in one undo step.
    #[arg(long)]
    pub remap: bool,
}

#[derive(Debug, Subcommand)]
pub enum GlyphCommand {
    /// List glyphs with status and advance, and how many strokes, parts and
    /// outline contours each has.
    List {
        /// Only the glyphs of this status: placeholder, derived or designed.
        #[arg(long)]
        status: Option<String>,
        /// Only the baked glyphs: those whose outline is their whole
        /// source.
        #[arg(long)]
        baked: bool,
    },
    /// Show glyphs in full: one by name, several, or --all. Every setting
    /// that an op can store on a glyph is in the reply, unset ones as null,
    /// [] or false.
    Show {
        /// The glyphs, by name; one gives `{glyph, ...}`, several give
        /// `{glyphs: [{glyph, ...}, ...]}` in the order named.
        #[arg(required_unless_present = "all", conflicts_with = "all")]
        names: Vec<GlyphName>,
        /// Every glyph, in the font's order.
        #[arg(long)]
        all: bool,
        /// Keep only these fields of each glyph (comma separated, e.g.
        /// pen_scale,advance,effective_pen); its name is always kept, and
        /// `terminals` keeps the stroke ends beside it.
        #[arg(long, value_delimiter = ',')]
        fields: Option<Vec<String>>,
    },
    /// Draw the glyph the family's way again in this style (`--in-style`): the
    /// first style's skeleton and anchors, this style's own pen. One undo step.
    MatchFamily {
        /// The glyph to draw again.
        name: GlyphName,
    },
    /// Measure glyphs: stems, counters, sidebearings, overshoot, contrast, in
    /// numbers. One by name, several, or --all (a table of the whole font,
    /// for example to find the glyphs whose ink sits on their advance). A
    /// glyph named also gives each stroke's narrowest width against its pen
    /// (`strokes`). One built from parts also gives each part's ink box
    /// (`parts`), so an agent sees how much room each part of a composed
    /// character gets; the --all table leaves both out.
    Measure {
        /// The glyphs, by name; one gives `{glyph, ...}`, several give
        /// `{glyphs: [{glyph, ...}, ...]}` in the order named.
        #[arg(required_unless_present = "all", conflicts_with = "all")]
        names: Vec<GlyphName>,
        /// Every glyph, in the font's order.
        #[arg(long)]
        all: bool,
        /// Measure the same character in another face too, as `render rows`
        /// finds faces: `font:<path or name>` (a built font file, an
        /// installed font such as `font:Hiragino Sans GB`, or another
        /// loveletter font). Its outline is split into the glyph's parts
        /// contour by contour, and each part gives its box there
        /// (`parts[].against`).
        #[arg(long, conflicts_with = "all", value_name = "font:<path or name>")]
        against: Option<String>,
        /// Also report the ink that a level line at this height crosses,
        /// left to right: where each run starts and how wide it is
        /// (`across`). Give it again for more heights: `--across 100
        /// --across 440` tells whether the legs of `n` keep a stem's width
        /// below its arch.
        #[arg(
            long,
            conflicts_with = "all",
            value_name = "Y",
            allow_negative_numbers = true
        )]
        across: Vec<f64>,
    },
    /// What moved in the glyph since an earlier change, as numbers: the
    /// skeleton points that moved and by how much, strokes and parts added
    /// or taken away, anchors and the advance. For an agent that reads
    /// numbers, not pictures.
    Diff {
        /// The glyph to compare.
        name: GlyphName,
        /// How many changes back to compare with (1: the last change).
        #[arg(long, default_value_t = 1)]
        steps: usize,
    },
    /// What a designer would say about the glyph, from measurement, each remark with its fix.
    /// A part is also drawn as the glyphs with the lightest and the heaviest
    /// pen draw it, and what shows there is reported with that glyph and pen.
    Review {
        /// The glyphs, by name; one gives `{glyph, findings, legibility}`,
        /// several give `{glyphs: [...]}` in the order named.
        #[arg(required = true)]
        names: Vec<GlyphName>,
        /// Run these glyphs' fixes that are complete commands, each as its
        /// own undo step (see `font review --fix`).
        #[arg(long)]
        fix: bool,
    },
    /// Add an empty glyph.
    New {
        /// The glyph's name; a code ligature may leave it out
        /// (`hyphen_greater.code`).
        name: Option<GlyphName>,
        /// The code points that the glyph stands for, comma separated: each
        /// a number such as U+0061, or the character itself.
        #[arg(long, value_delimiter = ',')]
        unicode: Option<Vec<String>>,
        /// The advance width, in font units: 500 for a plain glyph when left
        /// out, and a ligature is as wide as its parts.
        #[arg(long)]
        advance: Option<f64>,
        /// Make it a ligature of these glyphs, in order (comma separated).
        /// It starts as the glyphs drawn side by side, with every stroke,
        /// shape and mark of each. Adding the glyph, making the ligature and
        /// setting the width are one undo step.
        #[arg(long = "ligature-of", value_delimiter = ',')]
        ligature_of: Option<Vec<GlyphName>>,
        /// The ligature replaces its letters only where they stand as a word.
        #[arg(long, requires = "ligature_of", conflicts_with = "calt")]
        whole_word: bool,
        /// Ship the ligature in `calt` instead of `liga`.
        #[arg(long, requires = "ligature_of")]
        calt: bool,
        /// Make it a coding ligature of these glyphs (comma separated, in
        /// order) that keeps the monospace grid: drawn across their cells
        /// from the font's own strokes, shipped as one glyph per cell.
        #[arg(
            long = "code-ligature-of",
            value_delimiter = ',',
            conflicts_with_all = ["ligature_of", "advance", "unicode"]
        )]
        code_ligature_of: Option<Vec<GlyphName>>,
    },
    /// Delete a glyph (undo restores it whole). loveletter refuses while
    /// other glyphs are built on it (a part, a ligature, an alternate, a
    /// form, a composed character) and names them; then say what becomes of
    /// them. Its kerning, joined forms and natural variants go with it. A
    /// glyph that is already gone but that others still name is repaired
    /// the same way.
    Delete {
        /// The glyph to delete.
        name: GlyphName,
        /// Delete the glyphs built on it too (and those built on them).
        #[arg(long, conflicts_with = "detach")]
        with_dependents: bool,
        /// Keep the glyphs built on it, each drawn as it stands. A part's
        /// strokes are copied in (a mark or baked part is kept as a baked
        /// outline). The link that made it a ligature, alternate, form or
        /// structure is dropped.
        #[arg(long)]
        detach: bool,
        /// Lay out again from its structure each glyph built on it that was
        /// composed, in every style, and keep the others as --detach keeps
        /// them. A deleted position form so gives its place back to the part
        /// it stood for.
        #[arg(long, conflicts_with_all = ["detach", "with_dependents"])]
        recompose: bool,
    },
    /// Accept a placeholder: it keeps its skeleton and follows the font style.
    Derive {
        /// The glyphs to accept: one, or several as one undo step.
        names: Vec<GlyphName>,
        /// Every placeholder that has strokes, as one undo step.
        #[arg(long, conflicts_with = "names")]
        all: bool,
    },
    /// Replace the skeleton strokes (JSON array, or @file, or @- for stdin).
    SetSkeleton {
        /// The glyph whose skeleton to replace.
        name: GlyphName,
        /// The strokes, as a JSON array; @file, or @- for stdin.
        #[arg(long)]
        strokes: JsonText,
    },
    /// Give the glyph a pen of its own (JSON, @file, @-); the family's other
    /// styles that follow this one's pen take it scaled to their weight.
    SetPen {
        /// The glyph to give the pen to.
        name: GlyphName,
        /// The pen, as JSON; @file, or @- for stdin.
        #[arg(long)]
        pen: JsonText,
    },
    /// Clear the local pen so the glyph follows the font style again.
    ClearPen {
        /// The glyph whose own pen to clear.
        name: GlyphName,
    },
    /// The scale of its style's pen that the glyph is drawn with (0.8 draws
    /// it lighter, 1.2 heavier); 1 is the whole pen. `font even` sets it for
    /// a whole Han set.
    SetPenScale {
        /// The glyph whose pen scale to set.
        name: GlyphName,
        /// The scale of the style's pen, such as 0.9 or 1.2.
        #[arg(long)]
        scale: f64,
        /// The scale is the most that the glyph may be drawn at: `font even`
        /// may lower it but never raises it, and `font review` does not ask
        /// for more. Without the flag, the scale may move either way again.
        #[arg(long)]
        at_most: bool,
    },
    /// How this glyph's apexes are drawn (where a stroke turns back sharply,
    /// as in A, V and M, or where two strokes' ends meet at a point),
    /// whatever the style's `apex` rule sets. Round, flat and pointed keep
    /// the legs at full weight up to the apex. Pen draws it as the pen draws
    /// it, and style follows the style's rule again. Kept in this style. One
    /// undo step
    SetApex {
        /// The glyph whose apexes to set.
        name: GlyphName,
        /// How to draw the apexes.
        #[arg(long, value_enum)]
        kind: ApexChoice,
    },
    /// Whether a letter joins the next one in a joined font. On joins it
    /// whenever its last stroke can reach the join, off sets it apart, and
    /// auto decides from its shape (a capital joins when its exit stroke
    /// meets the next letter cleanly). In a joined font the joins are drawn
    /// again in the same undo step.
    Join {
        /// The letter to set.
        name: GlyphName,
        /// Whether it joins the next letter: on, off, or auto to decide from
        /// its shape.
        choice: JoinChoice,
    },
    /// Set how one stroke end is drawn: a kind from the list (`plain` leaves it to the font's serif rule or default, and `bare` keeps it without a serif whatever the rule gives), or a full terminal as JSON. One undo step
    SetEnd {
        /// The glyph whose stroke end to set.
        name: GlyphName,
        /// The stroke's id, as `glyph show` lists it.
        #[arg(long)]
        stroke: String,
        /// Which end: start or end.
        #[arg(long)]
        at: String,
        /// The kind of end, with standard settings: plain, bare, butt,
        /// round, square, flat, ball, serif, bracketed-serif, wedge-serif,
        /// beak or flare.
        #[arg(long, conflicts_with = "terminal")]
        kind: Option<String>,
        /// A terminal as JSON (e.g. {"kind":"beak","reach":0.5,"depth":0.25,"side":"down"}), @file or @-.
        #[arg(long)]
        terminal: Option<JsonText>,
    },
    /// Say what one stroke is: a Latin role (stem, bowl, arm, hairline, crossbar, or join: a stroke that only joins the letter to its neighbours, left out where a word starts or ends), or a Han kind (heng 横, shu 竖, pie 撇, na 捺, dian 点, ti 提, zhe 折, gou 钩). A Han kind also gives the stroke the kind's shape, relative to the pen. The stroke's own width and ends stay. One undo step
    SetRole {
        /// The glyph that holds the stroke.
        name: GlyphName,
        /// The stroke's id, as `glyph show` lists it.
        #[arg(long)]
        stroke: String,
        /// The role's name (`pie`) or a Han kind's character (`撇`); `loveletter schema` describes each.
        #[arg(long)]
        role: String,
    },
    /// Set the width of one stroke: uniform, keyframes along the stroke, or a
    /// pipeline, whose steps make one drawing right in every weight (a
    /// constant, a function measured from text faces such as `bowl`, a
    /// function of the style's weight, slant or contrast that the font
    /// states as points, or a bound). `loveletter schema` describes each.
    SetWidth {
        /// The glyph that holds the stroke.
        name: GlyphName,
        /// The stroke's id, as `glyph show` lists it.
        #[arg(long)]
        stroke: String,
        /// The width as JSON (e.g. {"kind":"pipeline","keys":[[0,0.85],[1,0.85]],"steps":[{"rule":"bowl"}]}), @file or @-.
        #[arg(long)]
        width: JsonText,
    },
    /// Set the glyph's advance width, in font units.
    SetAdvance {
        /// The glyph whose advance to set.
        name: GlyphName,
        /// The advance width, in font units: the word that `glyph new
        /// --advance` uses. `--width` still works, for a while.
        #[arg(long, alias = "width")]
        advance: f64,
    },
    /// Scale a glyph's drawing across (--scale-x) and up (--scale-y): its
    /// strokes, its parts, its anchors, and the places of its shapes and
    /// marks, which keep their size. Both sidebearings stay, so the advance
    /// changes by as much as the ink's width. In a family, each style that
    /// draws the glyph from the same skeleton scales its own drawing and
    /// keeps its own sidebearings.
    Transform {
        /// The glyph to scale.
        name: GlyphName,
        /// The factor across: 0.9 makes the glyph a tenth narrower.
        #[arg(long)]
        scale_x: Option<f64>,
        /// The factor up: 1.1 makes the glyph a tenth taller.
        #[arg(long)]
        scale_y: Option<f64>,
        /// The point to scale about: the left edge of the ink on the
        /// baseline, or the middle of the ink.
        #[arg(long, value_enum, default_value_t = TransformAbout::Left)]
        about: TransformAbout,
    },
    /// Give glyphs a flourish, sized from each glyph's own skeleton and the
    /// font's lines, or take it off again (--remove). A canopy is a new
    /// stroke that curls at the left of a capital and sweeps over the
    /// letters after it. An under-sweep widens the turn of a descender (g,
    /// j, y) into a loop under the letter before. A longer bar makes a
    /// crossbar with free ends (t) reach a little past the letters beside
    /// it. Without --kind each glyph takes the kind that fits it. In a
    /// joined font the letter joins as it did. One undo step for the whole
    /// run; a second run with the same arguments changes nothing.
    Flourish {
        /// The glyphs to flourish.
        names: Vec<GlyphName>,
        /// Every capital that is drawn with strokes of its own, besides the
        /// glyphs named.
        #[arg(long)]
        all_capitals: bool,
        /// The kind of flourish. Left out, each glyph takes the kind that
        /// fits it: a capital a canopy, a letter with a turn under the
        /// baseline an under-sweep, a letter with a free crossbar a longer
        /// bar.
        #[arg(long, value_enum)]
        kind: Option<FlourishKindArgument>,
        /// How far the flourish reaches, as a factor of its usual size,
        /// from 0.25 to 2: 0.5 reaches half as far.
        #[arg(long, default_value_t = 1.0)]
        reach: f64,
        /// Take the flourish off: every kind, or the one that --kind names.
        #[arg(long)]
        remove: bool,
    },
    /// Set the white space beside the ink; the drawing moves sideways and the
    /// advance changes to match.
    SetSidebearings {
        /// The glyph whose sidebearings to set.
        name: GlyphName,
        /// The white space at the left of the ink, in font units.
        #[arg(long, allow_negative_numbers = true)]
        left: Option<f64>,
        /// The white space at the right of the ink, in font units.
        #[arg(long, allow_negative_numbers = true)]
        right: Option<f64>,
        /// Move the left sidebearing by this many units from where it is
        /// (negative tightens), instead of setting it.
        #[arg(long, allow_negative_numbers = true, conflicts_with = "left")]
        left_by: Option<f64>,
        /// Move the right sidebearing by this many units from where it is.
        #[arg(long, allow_negative_numbers = true, conflicts_with = "right")]
        right_by: Option<f64>,
    },
    /// Set the code points that the glyph stands for: each a character or its
    /// number, separated by commas (--unicode U+0041,À).
    SetUnicodes {
        /// The glyph whose code points to set.
        name: GlyphName,
        /// The code points, comma separated: each a character or its number
        /// (U+0041,À).
        #[arg(long, value_delimiter = ',')]
        unicode: Vec<String>,
    },
    /// Set anchors (JSON array of {name,x,y}, @file, @-).
    SetAnchors {
        /// The glyph whose anchors to set.
        name: GlyphName,
        /// The anchors, as a JSON array of {name, x, y}; @file, or @- for
        /// stdin.
        #[arg(long)]
        anchors: JsonText,
    },
    /// Make the glyph an alternate of another under a feature (salt,
    /// ss01…ss20, swsh, init, fina, case); accented letters built on the
    /// base get matching alternates. One undo step.
    Alternate {
        /// The glyph to make an alternate.
        name: GlyphName,
        /// The glyph it stands in for.
        #[arg(long, required_unless_present = "remove")]
        of: Option<GlyphName>,
        /// The feature that switches it in: salt, ss01…ss20, swsh, init
        /// (word start), fina (word end) or case.
        #[arg(long, required_unless_present = "remove")]
        feature: Option<String>,
        /// The name that apps show for a stylistic set in their menus ("Swash capitals").
        #[arg(long = "name")]
        set_name: Option<String>,
        /// For --feature locl: the OpenType language whose text uses it
        /// (BGR, SRB, MKD, TRK…).
        #[arg(long)]
        language: Option<String>,
        /// Make it an ordinary glyph again; the accented alternates made
        /// with it go too.
        #[arg(long, conflicts_with_all = ["of", "feature", "set_name", "language"])]
        remove: bool,
    },
    /// Make the glyph a locale's form of another (the Japanese 直 beside
    /// the Simplified one): text tagged with that locale uses it, under
    /// `locl`. One undo step.
    SetLocaleForm {
        /// The glyph to make a locale's form.
        name: GlyphName,
        /// The glyph it is a form of: the one that the text contains.
        #[arg(long, required_unless_present = "remove")]
        of: Option<GlyphName>,
        /// The locale, as BCP 47 (ja, zh-Hant, zh-HK, ko, zh-Hans, bg, tr…)
        /// or its OpenType tag (JAN, ZHT…); `font locales` lists them.
        #[arg(long, required_unless_present = "remove")]
        locale: Option<String>,
        /// Make it an ordinary glyph again.
        #[arg(long, conflicts_with_all = ["of", "locale"])]
        remove: bool,
    },
    /// Make the glyph a ligature of these glyphs (comma separated, in order); none clears it.
    SetLigature {
        /// The glyph to make a ligature.
        name: GlyphName,
        /// The glyphs that it replaces, in order, comma separated; none
        /// clears it.
        #[arg(long, value_delimiter = ',')]
        of: Vec<GlyphName>,
        /// Ship it in `calt` (contextual) instead of `liga`.
        #[arg(long, conflicts_with = "whole_word")]
        calt: bool,
        /// Substitute only where the glyphs stand as a word by themselves
        /// (`газ` alone, never inside `газета`).
        #[arg(long)]
        whole_word: bool,
    },
    /// Draw the glyph as another glyph placed whole (a look-alike, `о` from
    /// `o`): the placed glyph replaces its own strokes, and its code point,
    /// advance and kerning stay. One undo step.
    Link {
        /// The glyph to draw as another.
        name: GlyphName,
        /// The glyph it is drawn from.
        #[arg(long)]
        to: GlyphName,
    },
    /// Copy the glyph's parts into it as its own strokes, so it is drawn its
    /// own way and no longer follows them. Marks stay placed. One undo step.
    Detach {
        /// The glyph whose parts to copy in.
        name: GlyphName,
        /// Detach only this part.
        #[arg(long)]
        part: Option<GlyphName>,
    },
    /// Place another glyph in this one as a part, beside its own strokes:
    /// its origin at --at x,y (0,0 unless given), scaled and turned about
    /// it. Scaled or turned, its skeleton is drawn with the glyph's pen, so
    /// its strokes keep the font's weight. A change to the part also changes
    /// the glyph. One undo step.
    AddPart {
        /// The glyph to place the part in.
        name: GlyphName,
        /// The glyph to place as a part.
        part: GlyphName,
        /// Where the part's origin goes: x,y in font units.
        #[arg(long, allow_hyphen_values = true)]
        at: Option<String>,
        /// How much to scale the part: 1 keeps its size.
        #[arg(long, default_value_t = 1.0)]
        scale: f64,
        /// How far to turn the part, in degrees counter-clockwise.
        #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
        rotate: f64,
    },
    /// Take a part out of the glyph, every placement of it. One undo step.
    RemovePart {
        /// The glyph to take the part out of.
        name: GlyphName,
        /// The part to take out, by its glyph's name.
        part: GlyphName,
    },
    /// Build the glyph from other glyphs, each placed by a transform (JSON
    /// array of {base, transform}, @file, @-); none clears it. A part
    /// squeezed, turned or mirrored is drawn from its skeleton with the
    /// glyph's pen, at the font's weight.
    SetComponents {
        /// The glyph to build from parts.
        name: GlyphName,
        /// The parts, as a JSON array of {base, transform}; @file reads it
        /// from a file and @- from stdin; none clears them.
        #[arg(long)]
        components: JsonText,
    },
    /// Compose a Han character from its structure, an ideographic
    /// description sequence (`⿰氵每` for 海, nested as `⿱口⿰口口`). The
    /// parts are laid out for the glyph's pen and em (a position form where
    /// the font has one, else the base squeezed) and placed as live parts.
    /// The structure is kept, so the character follows every change to a
    /// part. A glyph not in the font is added. One undo step; composing
    /// again from the same structure changes nothing.
    ///
    /// Without --ids, each named character is laid out again from the
    /// structure that it keeps, and --all, --stale or --operator choose
    /// the characters instead of names. Glyphs drawn by hand keep no
    /// structure and are never touched. One undo step for all of them.
    Compose {
        /// The glyphs to compose. With --ids, exactly one.
        names: Vec<GlyphName>,
        /// The structure: an operator (⿰ ⿱ ⿲ ⿳ ⿴ ⿵ ⿶ ⿷ ⿸ ⿹ ⿺ ⿻) and
        /// its parts, each a character or another structure.
        #[arg(long, conflicts_with_all = ["all", "stale", "operator"])]
        ids: Option<String>,
        /// Compose even if the glyph is drawn by hand (its drawing is
        /// replaced; undo brings it back).
        #[arg(long, requires = "ids")]
        redraw: bool,
        /// Lay out every composed character again from its structure.
        #[arg(long, conflicts_with = "names")]
        all: bool,
        /// Only the characters that an older layout rule laid out (every
        /// composed one when no names are given).
        #[arg(long)]
        stale: bool,
        /// Only the characters whose structure uses one of these operators,
        /// at any depth: symbols (`⿱⿳`) or names
        /// (`above_to_below,above_to_middle_and_below`).
        #[arg(long)]
        operator: Option<String>,
    },
    /// Build a glyph from another letter's own strokes with mechanical
    /// tweaks, instead of tracing a drawing: mirror (b → d), open a bowl
    /// (o → c), close a bowl (c → o), add a bar (l → t), lengthen a tail
    /// (p's descender). The strokes are copied from `--from` and tweaked in
    /// that order. A glyph not in the font is added with the source's
    /// advance; an existing glyph keeps its code points and advance. One
    /// undo step; a glyph drawn by hand is left alone unless --redraw.
    ComposeFromLetter {
        /// The glyph to build.
        name: GlyphName,
        /// The letter whose strokes are reused, by name or character.
        #[arg(long)]
        from: GlyphName,
        /// Reflect every stroke left-right about the advance's middle.
        #[arg(long)]
        mirror: bool,
        /// Open each closed bowl stroke: drop the closing segment (o → c).
        #[arg(long, conflicts_with = "close_bowl")]
        open_bowl: bool,
        /// Close each open bowl stroke with a straight line back to its
        /// start (c → o).
        #[arg(long, conflicts_with = "open_bowl")]
        close_bowl: bool,
        /// Add a crossbar across the ink's width at the x-height (or
        /// --bar-at).
        #[arg(long)]
        add_bar: bool,
        /// The crossbar's height; the x-height when omitted.
        #[arg(long, requires = "add_bar", allow_hyphen_values = true)]
        bar_at: Option<f64>,
        /// Extend the deepest open end of the strokes straight downward by
        /// this many units.
        #[arg(long, allow_hyphen_values = true)]
        lengthen_tail: Option<f64>,
        /// Compose even if the glyph is drawn by hand (its drawing is
        /// replaced; undo brings it back).
        #[arg(long)]
        redraw: bool,
    },
    /// Draw a ligature again from its letters as they are now, the way it
    /// was first drawn (side by side, as `glyph new --ligature-of` draws it,
    /// or with the hook run in, as `font add-ligatures --compose` draws it).
    /// It then follows its letters. One undo step; for a ligature that is
    /// already drawn that way, nothing changes.
    RedrawLigature {
        /// The ligature, by name.
        #[arg(required_unless_present = "all", conflicts_with = "all")]
        name: Option<GlyphName>,
        /// Every ligature of letters in the font, as one undo step.
        #[arg(long)]
        all: bool,
    },
    /// Say which position form of another glyph this one is (氵 is the
    /// `left` form of 水): composition uses it in that slot instead of
    /// squeezing the base. The forms Unicode encodes (氵 亻 扌 忄 艹 辶 …)
    /// are known already; this adds the font's own. One undo step.
    PositionForm {
        /// The glyph that is the form.
        name: GlyphName,
        /// The glyph this one is a form of.
        #[arg(long, requires = "position", conflicts_with = "clear")]
        of: Option<GlyphName>,
        /// Where it stands: left, right, top, bottom, middle, outer, inner.
        #[arg(long, requires = "of", conflicts_with = "clear")]
        position: Option<String>,
        /// Make it no glyph's form again.
        #[arg(long)]
        clear: bool,
    },
    /// Draw the left form of each part from its own strokes, the way a Han
    /// face reduces a part on the left of a character (言 → the 言 of 語).
    /// The form is narrowed by the number of its stems and set to the full
    /// height of the face. A free bottom bar becomes a rising tick (the floor
    /// of a box, as in 目, stays a bar), and its right-falling stroke a dot. It becomes the part's form for the left,
    /// and every character composed with the part there is composed again.
    /// One undo step.
    DrawLeftForm {
        /// The parts: glyph names, or the characters themselves.
        #[arg(required = true)]
        parts: Vec<GlyphName>,
    },
    /// Draw the wide form of each part from its own strokes, for the top and
    /// the bottom of a stacked character (大 in 奈, 目 in 督).
    /// The form is set across the full width of the face and flattened to a
    /// band as tall as its bars need. It becomes the part's form for the top
    /// (the bottom takes it by its name, `<part>.wide`), and every character
    /// composed with the part in a stack is composed again.
    /// One undo step.
    DrawWideForm {
        /// The parts: glyph names, or the characters themselves.
        #[arg(required = true)]
        parts: Vec<GlyphName>,
    },
    /// Place a mark (see `font mark`) in the glyph: its origin at --at x,y,
    /// scaled and turned about it. One undo step.
    PlaceMark {
        /// The glyph to place the mark in.
        name: GlyphName,
        /// The mark to place, by name, as `font mark list` lists it.
        mark: String,
        /// Where the mark's origin goes: x,y in font units.
        #[arg(long, allow_hyphen_values = true)]
        at: String,
        /// How much to scale the mark: 1 keeps its size.
        #[arg(long, default_value_t = 1.0)]
        scale: f64,
        /// How far to turn the mark, in degrees counter-clockwise.
        #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
        rotate: f64,
    },
    /// Take a mark out of the glyph: every placement of it, or with --at
    /// only the one placed nearest that point. One undo step.
    RemoveMark {
        /// The glyph to take the mark out of.
        name: GlyphName,
        /// The mark to take out, by name.
        mark: String,
        /// Take out only the placement nearest this point: x,y in font
        /// units.
        #[arg(long, allow_hyphen_values = true)]
        at: Option<String>,
    },
    /// Add a shape drawn exactly from its numbers (JSON: circle, ellipse,
    /// arc, drop, flame, rectangle, polygon; @file, @-). One undo step.
    AddShape {
        /// The glyph to add the shape to.
        name: GlyphName,
        /// The shape and its numbers, as JSON: a circle, ellipse, arc, drop,
        /// flame, rectangle or polygon; @file or @-.
        #[arg(long)]
        shape: JsonText,
    },
    /// Replace the glyph's shapes (JSON array, @file, @-); `[]` clears them.
    SetShapes {
        /// The glyph whose shapes to replace.
        name: GlyphName,
        /// The shapes, as a JSON array; @file or @-; [] clears them.
        #[arg(long)]
        shapes: JsonText,
    },
    /// Say which of the four contextual forms of a joining letter the glyph
    /// is (JSON {join_left, join_right}, @file, @-); --none clears it.
    SetShaping {
        /// The glyph to describe.
        name: GlyphName,
        /// The form, as JSON {join_left, join_right}; @file, or @- for
        /// stdin.
        #[arg(long, required_unless_present = "none", conflicts_with = "none")]
        shaping: Option<JsonText>,
        /// Clear the descriptor, so the glyph stops joining.
        #[arg(long)]
        none: bool,
    },
    /// Say which form of a reordered cluster the glyph is (JSON with one of
    /// `conjunct_of`, `half_form`, `reph`; @file, @-); --none clears it.
    SetReordering {
        /// The glyph to describe.
        name: GlyphName,
        /// The form, as JSON with one of conjunct_of, half_form or reph;
        /// @file, or @- for stdin.
        #[arg(long, required_unless_present = "none", conflicts_with = "none")]
        reordering: Option<JsonText>,
        /// Clear the descriptor, so the glyph takes no part in reordering.
        #[arg(long)]
        none: bool,
    },
    /// Borrow a whole glyph from another loveletter font (strokes, shapes,
    /// anchors, parts and marks), fitted to this font's lines and drawn
    /// with this font's pen. A part that this font lacks is copied too.
    Copy {
        /// The glyph to borrow, by its name in the other font.
        name: GlyphName,
        /// The font to borrow from (.designspace or .ufo).
        #[arg(long)]
        from: std::path::PathBuf,
        /// The name it takes here; default is its own.
        #[arg(long = "as")]
        as_name: Option<String>,
    },
    /// Outline overrides: moves of single points of the drawn outline that
    /// loveletter keeps on top of the drawing. The glyph still follows its
    /// pen, its weight and its family; `bake` freezes it instead.
    #[command(subcommand)]
    Override(OverrideCommand),
    /// Freeze the outline as the glyph's source; the strokes no longer drive it.
    Bake {
        /// The glyph whose outline to freeze.
        name: GlyphName,
    },
    /// Let strokes drive the outline again.
    Unbake {
        /// The glyph whose strokes take over again.
        name: GlyphName,
    },
    /// Recover strokes from the baked outline and let them drive it again,
    /// so the pen can redraw what was imported or traced.
    ExtractStrokes {
        /// The baked glyph to recover strokes from.
        name: Option<GlyphName>,
        /// Every baked glyph, as one undo step; the reply lists each glyph's
        /// fidelity and which glyphs were skipped and why.
        #[arg(long, conflicts_with = "name")]
        all: bool,
        /// Keep the baked outline as the glyph's foreground reference, drawn
        /// under the re-derived outline so that you can compare the two by eye.
        #[arg(long)]
        keep_reference: bool,
    },
    /// Find the skeleton whose drawing comes closest to a baked or imported
    /// outline, and draw the glyph from it again, with the fewest overrides
    /// that bring the drawing within --tolerance units of the outline. It
    /// starts from the skeleton that the glyph kept, or from the outline's
    /// medial axis, and refuses when no skeleton comes that close. One undo
    /// step.
    FitSkeleton {
        /// The baked or imported glyph to fit a skeleton to.
        name: GlyphName,
        /// How far in units the drawing may lie from the outline.
        #[arg(long, default_value_t = loveletter_font::skeleton_fit::TOLERANCE)]
        tolerance: f64,
    },
    /// Replace the outline of a baked glyph (JSON array of {path}, @file, @-).
    SetOutline {
        /// The baked glyph whose outline to replace.
        name: GlyphName,
        /// The outline, as a JSON array of {path}; @file, or @- for stdin.
        #[arg(long)]
        outline: JsonText,
    },
    /// Replace the colour layers (JSON array of {color, outline}, @file, @-).
    SetLayers {
        /// The glyph whose colour layers to replace.
        name: GlyphName,
        /// The colour layers, as a JSON array of {color, outline}; @file or
        /// @-.
        #[arg(long)]
        layers: JsonText,
    },
    /// Import an SVG's paths and fills as colour layers (flat fills only).
    ImportSvg {
        /// The glyph to put the layers in. A glyph that the font lacks is
        /// added.
        name: GlyphName,
        /// The SVG to import.
        file: std::path::PathBuf,
        /// The code points of a glyph that the font lacks, comma separated,
        /// such as U+1F600.
        #[arg(long, value_delimiter = ',')]
        unicode: Option<Vec<String>>,
        /// The advance width of a glyph that the font does not have yet.
        #[arg(long, default_value_t = 1000.0)]
        advance: f64,
    },
    /// Trace a raster image into a vector outline (a traced letter to clean up).
    Autotrace {
        /// The glyph to put the outline in. A glyph that the font lacks is
        /// added.
        name: GlyphName,
        /// The picture of the letter to trace.
        file: std::path::PathBuf,
        /// The code points of a glyph that the font lacks, comma separated,
        /// such as U+0061.
        #[arg(long, value_delimiter = ',')]
        unicode: Option<Vec<String>>,
        /// The advance width of a glyph that the font does not have yet.
        #[arg(long, default_value_t = 500.0)]
        advance: f64,
    },
    /// Set the reference image shown behind the glyph for tracing; none clears it.
    SetBackground {
        /// The glyph to show the picture behind.
        name: GlyphName,
        /// The picture to show behind the glyph; leave it out to clear it.
        file: Option<std::path::PathBuf>,
    },
    /// Add a stroke to the glyph's skeleton. Without `--skeleton` it is a
    /// vertical line at the advance's centre from the baseline to the
    /// x-height — a stem to drag into shape. One undo step.
    AddStroke {
        /// The glyph to add the stroke to.
        name: GlyphName,
        /// The new stroke's id; must not be one that the glyph already has.
        #[arg(long)]
        id: String,
        /// The stroke's role: stem, bowl, arm, hairline or crossbar.
        #[arg(long, default_value = "stem")]
        role: String,
        /// The centreline as an SVG path, e.g. "M 90 500 L 90 0".
        #[arg(long)]
        skeleton: Option<String>,
    },
    /// Remove one stroke from the glyph's skeleton; the outline is derived
    /// again without it. One undo step.
    DeleteStroke {
        /// The glyph to remove the stroke from.
        name: GlyphName,
        /// The stroke's id, as `glyph show` lists it (e.g. "stem").
        #[arg(long)]
        stroke: String,
    },
    /// Crop one letter out of a sheet and use it as the glyph's tracing hint:
    /// the crop becomes the glyph's background image.
    Hint {
        /// The glyph that takes the crop as its background.
        name: Option<GlyphName>,
        /// Every letter of `--alphabet` that the font has a glyph for: one crop
        /// each, in the sheet's reading order, as one undo step.
        #[arg(long, conflicts_with_all = ["name", "letter", "box_at"], requires = "alphabet")]
        all: bool,
        /// The sheet image (a page of letters).
        #[arg(long)]
        file: std::path::PathBuf,
        /// The letter to take, e.g. "д". Not with `--box`.
        #[arg(long)]
        letter: Option<char>,
        /// The letters in the sheet's reading order, so the tool knows which
        /// crop is which, e.g. "абвгдежз". Not with `--box`.
        #[arg(long)]
        alphabet: Option<String>,
        /// A box to take instead of a letter in an alphabet: `x,y,w,h` in
        /// pixels, as a boxes file gives them.
        #[arg(long = "box", value_name = "x,y,w,h")]
        box_at: Option<String>,
    },
    /// Set the reference outline (an SVG from another font) drawn under the
    /// glyph's own drawing for tracing; none clears it.
    SetForeground {
        /// The glyph to draw the reference under.
        name: GlyphName,
        /// The SVG to draw under the glyph; leave it out to clear it.
        file: Option<std::path::PathBuf>,
    },
    /// Turn the segment ending at a handle into a curve; --line flattens it back.
    Curve {
        /// The glyph that holds the handle.
        name: GlyphName,
        /// The handle id (see `glyph show` handles), e.g. handle-stem-1.
        #[arg(long)]
        handle: String,
        /// Flatten a curve back into a line.
        #[arg(long)]
        line: bool,
    },
    /// Move a point of the skeleton (or of a baked outline) by a distance.
    /// An on-curve point carries the control points beside it; --alone
    /// moves only the named point. The editors use this for a drag.
    MoveHandle {
        /// The glyph that holds the point.
        name: GlyphName,
        /// The handle id, e.g. handle-stem-1: on-curve and control points alike.
        #[arg(long)]
        handle: String,
        /// How far to move the point right, in font units; a negative value
        /// moves it left.
        #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
        dx: f64,
        /// How far to move the point up, in font units; a negative value
        /// moves it down.
        #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
        dy: f64,
        /// Leave the control points beside an on-curve point where they are.
        #[arg(long)]
        alone: bool,
    },
    /// Split the segment ending at an on-curve handle at its middle: a line
    /// gets a new point halfway, a curve is subdivided so its shape does not
    /// change. The reply names the new handle. One undo step.
    AddPoint {
        /// The glyph that holds the segment.
        name: GlyphName,
        /// The on-curve handle that the segment ends at, e.g. handle-stem-1.
        #[arg(long)]
        handle: String,
    },
    /// Remove an on-curve point; its neighbours are joined by a line and the
    /// controls of the curves beside it go with it. A closed ring keeps at
    /// least three points, an open stroke two. One undo step.
    DeletePoint {
        /// The glyph that holds the point.
        name: GlyphName,
        /// The on-curve handle to remove, e.g. handle-stem-1.
        #[arg(long)]
        handle: String,
    },
    /// Open or close the mouth of open letters (c, e, a, s…): their
    /// terminals are cut back along their curve, or extended along it,
    /// until the measured aperture has changed by --by x-heights. Several
    /// glyphs are one undo step.
    Aperture {
        /// The glyphs to change, e.g. c e a s.
        #[arg(required = true)]
        names: Vec<GlyphName>,
        /// The change in x-heights: positive opens, negative closes.
        #[arg(long, allow_hyphen_values = true)]
        by: f64,
    },
    /// Put a whole glyph (JSON, @file, @-) into the font, replacing any glyph of that name. Takes what `glyph show` prints, for one glyph or several (`--all`): several are one undo step.
    Restore {
        /// The glyph as `glyph show` prints it: JSON, @file, or @- for
        /// stdin.
        #[arg(long)]
        glyph: JsonText,
    },
    /// The glyph set between context letters, as the editor shows it while
    /// the glyph is drawn: the font's own layout, with joined forms where its
    /// letters join, so that the joins on both sides are visible.
    Context {
        /// The glyph to set between the letters.
        name: GlyphName,
        /// The letters around the glyph, `_` standing for it, e.g. o_e.
        /// Without it, the context that the editor remembers for the font, else
        /// n_n (Latin lowercase), о_о (Cyrillic), H_H or О_О (capitals).
        #[arg(long = "with")]
        with: Option<String>,
        /// Also draw the line to this PNG file: the neighbours lighter.
        #[arg(long)]
        out: Option<WrittenPath>,
        /// Image height in pixels; width follows the line's length.
        #[arg(long, default_value_t = 256)]
        height: u32,
        /// How to draw the glyph itself: outline, skeleton, guides, handles.
        #[arg(long, value_delimiter = ',', default_value = "outline")]
        show: Vec<String>,
        /// Transparent background instead of white.
        #[arg(long)]
        transparent: bool,
    },
    /// Where a letter of a joined font plugs into its neighbours: the join
    /// style's heights at its left and right edges, with their angles, and
    /// which of its ends sits on one.
    Plugs {
        /// The letter whose plugs to show.
        name: GlyphName,
    },
    /// Put one end of a letter (its first stroke's start or its last
    /// stroke's end) on a plug, the control beside it turned to the plug's
    /// angle. The editors' snap and jump use this. One undo step.
    Plug {
        /// The letter whose end to put on a plug.
        name: GlyphName,
        /// The end's handle, as `glyph plugs` names it.
        #[arg(long)]
        handle: String,
        /// The plug to use: low or high. The nearer plug when left out.
        #[arg(long)]
        height: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum RenderCommand {
    /// Render one glyph to a PNG file.
    Glyph {
        /// The glyph to draw.
        name: GlyphName,
        /// Where to write the PNG; needed unless --ascii.
        #[arg(long)]
        out: Option<WrittenPath>,
        /// Draw with a master's style instead of the font's own.
        #[arg(long)]
        master: Option<String>,
        /// Image height in pixels; width follows the glyph's advance.
        #[arg(long, default_value_t = 512)]
        height: u32,
        /// What to draw: outline, skeleton, guides, handles (comma separated).
        #[arg(long, value_delimiter = ',', default_value = "outline")]
        show: Vec<String>,
        /// Transparent background instead of white.
        #[arg(long)]
        transparent: bool,
        /// Draw the glyph as text instead of a PNG: an ASCII grid of the ink
        /// with the metric lines, plus its counters (holes) and stem widths.
        /// No --out is needed; --cols sets the grid width (default 64).
        #[arg(long)]
        ascii: bool,
        /// Grid width for --ascii.
        #[arg(long, default_value_t = 64, requires = "ascii")]
        cols: usize,
    },
    /// Render text, kerned, to a PNG file: one line, or several where the
    /// text has newlines or --width wraps it.
    Text {
        /// The text; a newline starts a new line.
        text: String,
        /// Where the picture goes (not needed with --ascii).
        #[arg(long)]
        out: Option<WrittenPath>,
        /// Draw with a master's style instead of the font's own.
        #[arg(long, conflicts_with = "location")]
        master: Option<String>,
        /// Draw at a point on the font's axes, between its masters, as the
        /// apps' axis sliders draw the preview: `{"Weight":550}`. An axis
        /// left out stays at its default.
        #[arg(long, value_name = "JSON")]
        location: Option<JsonText>,
        /// Image height in pixels (256 when neither this nor --size is
        /// given); the text scales to fit and the width follows.
        #[arg(long, conflicts_with = "size")]
        height: Option<u32>,
        /// Text size in pixels: the em is this many pixels, as a text engine
        /// sets the font at that size; the picture is as big as the text.
        #[arg(long, value_name = "PX")]
        size: Option<f64>,
        /// Wrap the lines at this many pixels (needs --size): Han and kana
        /// wrap between any two characters, scripts written with spaces at
        /// the spaces; a word wider than the line is cut between letters.
        #[arg(long, value_name = "PX", requires = "size")]
        width: Option<f64>,
        /// Baseline to baseline, in ems (1.5 is roomy Han text); the built
        /// font's own line when left out: ascender to descender, at least 1.2.
        #[arg(long, value_name = "EM")]
        line_height: Option<f64>,
        /// What to draw: outline, skeleton, guides, handles (comma separated).
        #[arg(long, value_delimiter = ',', default_value = "outline")]
        show: Vec<String>,
        /// Transparent background instead of white.
        #[arg(long)]
        transparent: bool,
        /// Also measure the word's rhythm: colour, spacing and counter
        /// evenness, the same numbers `font rhythm` gives.
        #[arg(long)]
        measure: bool,
        /// A built font (.ttf, .otf or .ttc) to set the same text in, on a
        /// second line under this font's, at the same size, each captioned.
        #[arg(long)]
        against: Option<PathBuf>,
        /// Set the same text as the font stood this many changes ago, on a
        /// second line under this font's, each captioned, so a change can be
        /// judged beside what it replaced. The font is not changed.
        #[arg(long)]
        before: Option<usize>,
        /// Switch these features' alternates on (comma separated: salt,
        /// ss01…ss20, swsh, init, fina, case, smcp, frac…), as `font
        /// features` lists them.
        #[arg(long, value_delimiter = ',')]
        features: Vec<String>,
        /// The OpenType language of the text (BGR, SRB, TRK…): its own
        /// forms (`locl`) apply.
        #[arg(long)]
        language: Option<String>,
        /// Set the text vertically: a column from top to bottom, each glyph
        /// one em below the one before, the font's vertical forms (`vert`)
        /// on. A newline starts the next column to the left, and --width is
        /// the columns' length.
        #[arg(long)]
        vertical: bool,
        /// Kerns to try in this picture and nothing more: `"T o=-30,A
        /// V=-60"`, each pair as two glyph names or characters and a value,
        /// applied to the layout in place of whatever the font holds for the pair.
        /// Nothing is written.
        #[arg(long, value_name = "PAIRS")]
        kern: Option<String>,
        /// Print the line as text instead of a PNG: an ink grid with the
        /// baseline marked. No --out is needed; --cols sets the grid width.
        #[arg(long)]
        ascii: bool,
        /// Grid width for --ascii.
        #[arg(long, default_value_t = 120, requires = "ascii")]
        cols: usize,
    },
    /// Set the same text in labelled rows, one per source, to a PNG file:
    /// a style of the font, the font as it stood some changes ago, another
    /// loveletter font, or a built or installed font. Every row is set at
    /// the same size, under a caption that names its source.
    Rows {
        /// The text; a newline starts a new line in every row.
        text: String,
        /// One row's source, once per row, top to bottom: `style:Bold` (a
        /// style of the font; `style` alone is the open style), `before:3`
        /// (the open style as it stood 3 changes ago), or `font:<path or
        /// name>` (a loveletter font, `font:copy.designspace#Bold` for its
        /// style; a built font file; or an installed font,
        /// `font:Hiragino Sans GB`). Every style of the family when left out.
        /// `=` and a caption after any source name the row:
        /// `font:copy/Demo.designspace=before`. Without one, a copy of a
        /// font is named by its folder.
        #[arg(long = "row", value_name = "SOURCE")]
        rows: Vec<String>,
        /// Where the picture goes.
        #[arg(long)]
        out: WrittenPath,
        /// Text size in pixels: the em of every row.
        #[arg(long, value_name = "PX", default_value_t = 48.0)]
        size: f64,
        /// Wrap each row's lines at this many pixels: Han and kana wrap
        /// between any two characters, scripts written with spaces at the
        /// spaces.
        #[arg(long, value_name = "PX")]
        width: Option<f64>,
        /// Baseline to baseline within a row, in ems; each font's own line
        /// when left out.
        #[arg(long, value_name = "EM")]
        line_height: Option<f64>,
        /// Switch these features' alternates on in every row (comma
        /// separated: salt, ss01…ss20, swsh, init, fina, case, smcp, frac…).
        #[arg(long, value_delimiter = ',')]
        features: Vec<String>,
        /// The OpenType language of the text (BGR, SRB, TRK…): its own forms
        /// (`locl`) apply in every row.
        #[arg(long)]
        language: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum MarkCommand {
    /// Define a mark, or change it everywhere it is placed: one shape as a
    /// JSON object or several as an array (kinds: circle, ellipse, arc, drop,
    /// flame, rectangle, polygon), @file or @-. One undo step.
    Set {
        /// The mark's name.
        name: String,
        /// The mark's shapes: one as a JSON object, or several as an array;
        /// @file, or @- for stdin.
        #[arg(long)]
        shape: JsonText,
    },
    /// Every mark, its shapes, and the glyphs that place it.
    List,
    /// Delete a mark that no glyph places any more.
    Delete {
        /// The mark to delete, by name.
        name: String,
    },
}

#[derive(Subcommand, Debug)]
pub enum KernCommand {
    /// Kern pairs from their shapes: loveletter compares the white space
    /// that each pair shows with the white space between two of the font's
    /// own stems. Pairs set by hand are kept. One undo step. After a run
    /// over the whole font (no --pairs), kerning follows the shapes. When a
    /// later change moves ink (an edit, `font space`, a new pen) or kerning
    /// policy (a pair set by hand, the voice), loveletter kerns what the
    /// change affects again the same way, in that change's undo step. The
    /// table therefore never goes stale. `kern list` reports whether
    /// kerning follows the shapes; `kern auto --off` stops it.
    Auto {
        /// Measure against flat stems this many pen widths apart (each side)
        /// instead of the font's own stems.
        #[arg(long)]
        tightness: Option<f64>,
        /// Only the pairs that occur in this text; default is every pair of
        /// glyphs that the policy kerns (letters and punctuation marks, and
        /// the ligatures and alternates without a code point that stand for
        /// them). The kerning policy applies here as in the whole-font run.
        /// A pair that it never kerns (a figure, a symbol, two punctuation
        /// marks) gets no kern. The reply names that pair in `left_alone`
        /// with the rule, as `kern explain` states it.
        #[arg(long)]
        pairs: Option<String>,
        /// Keep only the pairs that occur in the words people read (the
        /// crate's frequency lists for the font's scripts), so the table
        /// keeps the true exceptions. Punctuation and pairs set by hand
        /// always stay. The sidebearings are the job of `font space --from-words`.
        #[arg(long)]
        words: bool,
        /// A text of your own whose words are added to the lists (or replace
        /// them, for a script without a list); implies --words.
        #[arg(long, value_name = "PATH")]
        words_file: Option<PathBuf>,
        /// Kern in the voice of this reference font. loveletter fits a voice
        /// so that the measure reproduces the reference's own kerning from
        /// the reference's shapes, and keeps that voice on the font for
        /// later runs.
        #[arg(long, value_name = "TTF")]
        like: Option<PathBuf>,
        /// Which face of a .ttc reference, first is 0.
        #[arg(long, default_value_t = 0)]
        face: u32,
        /// Stop kerning from following the shapes: the table stays as it is,
        /// and later changes leave it alone until the next `kern auto`.
        #[arg(long)]
        off: bool,
        /// Kern a column instead of a line: every pair of kana (and a kana
        /// beside a punctuation mark) that a column sets, top to bottom. The
        /// same measure applies, turned a quarter, in the cells that
        /// proportional setting gives them. Built as `vkrn`. Needs `font
        /// vertical on`.
        #[arg(long)]
        vertical: bool,
    },
    /// The kerning voice: a few numbers that scale the measure to suit one
    /// font, fitted or set by hand.
    Voice {
        #[command(subcommand)]
        command: VoiceCommand,
    },
    /// The default voice from the reference fonts installed on the machine.
    /// loveletter reads them and keeps the text faces whose kerning shows
    /// that the script was spaced by hand. It then takes the median of their
    /// voices for each kind of pair. `kern reference` alone shows them;
    /// `kern reference mark` lets the owner mark which are good or bad.
    Reference {
        #[command(subcommand)]
        command: Option<ReferenceCommand>,
    },
    /// Set a pair by hand. With --vertical, a column pair: `left` is the
    /// glyph above and `right` the one below (a glyph name or a character;
    /// the column's vertical form is used in its place), kerned down the column and
    /// kept by `kern auto --vertical`.
    Set {
        /// The glyph on the left (above, with --vertical): a name or a
        /// character.
        left: GlyphName,
        /// The glyph on the right (below, with --vertical).
        right: GlyphName,
        /// The kern, in font units: negative brings the pair closer.
        #[arg(allow_negative_numbers = true)]
        value: f64,
        /// Kern a column pair (built as `vkrn`) instead of a line's.
        #[arg(long)]
        vertical: bool,
    },
    /// A pair's own kern (`value`), whether it was set by hand, and the kern
    /// that text set in the font gets for it, through its classes too
    /// (`effective`).
    Get {
        /// The glyph on the left: a name or a character.
        left: GlyphName,
        /// The glyph on the right.
        right: GlyphName,
        /// Read a column pair: `left` above, `right` below.
        #[arg(long)]
        vertical: bool,
    },
    /// Why a pair is kerned as it is. The reply lists every step that the
    /// measure took for the pair (its slack, the kern that the white space
    /// calls for, the pull, the share, the clearance, the smallest kern
    /// kept). It also gives the rule that decided its kern, the value that
    /// the font holds for it, and whether the two agree, with a sentence for
    /// each. A side is a glyph name or a kerning class name. Changes
    /// nothing.
    Explain {
        /// The left side: a glyph name or a kerning class name.
        left: GlyphName,
        /// The right side: a glyph name or a kerning class name.
        right: GlyphName,
    },
    /// Try kerns on a pair before setting one: the pair drawn at each
    /// candidate value side by side in one picture
    /// (`.loveletter/kern-try/<left>-<right>.png`), each with the measure's
    /// readings at that value (the near point against its floor, the open
    /// part against the stems' white, the depth-limited area, and whether
    /// ink crowds or touches). Nothing is written to the font.
    Try {
        /// The glyph on the left: a name or a character.
        left: GlyphName,
        /// The glyph on the right.
        right: GlyphName,
        /// The values to try, comma separated (`-30,-20,-10,0`); when left
        /// out, five steps of 10 around the kern that text now gets for the pair.
        #[arg(long, value_delimiter = ',', allow_hyphen_values = true)]
        values: Vec<f64>,
        /// The text size the pair is drawn at, in pixels.
        #[arg(long, default_value_t = 96.0)]
        size: f64,
        /// Where to write the picture instead of the font's own folder.
        #[arg(long)]
        out: Option<WrittenPath>,
    },
    /// Compare the pairs of a text with reference fonts, the way the owner
    /// compares them. For each pair, the reply gives its white at the 10th,
    /// 25th, 50th and 75th percentile over the height. Each value is
    /// relative to the white between two of the font's own stems (Н·Н,
    /// n·n), in this font and at the references' median. The reply also
    /// gives the kern that brings this font's pair to that median without
    /// its near point closing past the floor. The references are filtered
    /// as `kern reference` filters them: at most `--max` vote, the most
    /// alike first. A font is left unread when it cannot draw the pairs'
    /// scripts, when it is a colour or CJK face, or when its name rules it
    /// out. Changes nothing.
    Compare {
        /// The text whose pairs are compared: `"ГР РП РА"`.
        #[arg(long)]
        pairs: String,
        /// Reference font files or folders to read.
        #[arg(long, value_name = "PATH", num_args = 1..)]
        with: Option<Vec<PathBuf>>,
        /// Read the fonts installed on the machine, as `kern reference` does.
        #[arg(long)]
        system: bool,
        /// The largest number of references that vote, the most alike first.
        /// Once this many fully alike references are found, the rest are not
        /// read.
        #[arg(long, default_value_t = loveletter_compile::kern_reference::PAIR_REFERENCES)]
        max: usize,
    },
    /// The Kerning Check: the pairs worth a look, the most important first.
    /// They are ranked by how often text sets them (the word lists of the
    /// font's scripts) and by how hard the measure pulls at them. Each pair
    /// comes with its kern in text now, the measure's kern, words that
    /// contain it, and the sides that an answer is set on. An answer is
    /// `kern set <left side> <right side> <value>`. A value equal to the
    /// kern shown confirms it, and any other value corrects it. Either way,
    /// the pair then counts as set by hand. Every pair on the same sides
    /// (glyphs whose sides look alike) follows it. The voice learns from it
    /// from the first answer on, and the next `kern check` no longer asks
    /// about it. Changes nothing.
    Check {
        /// How many pairs to show.
        #[arg(long, default_value_t = 20)]
        top: usize,
    },
    /// List the kerning pairs, with whether each was kerned by hand.
    /// `total` counts every pair and `by_hand` the hand pairs; `--search`
    /// and `--by-hand` narrow `pairs`, as the apps' Kerning Pairs sheet does.
    List {
        /// List the column pairs (`vkrn`) instead of the line's.
        #[arg(long)]
        vertical: bool,
        /// List only the pairs of these glyphs: one glyph's name or
        /// character for its pairs on either side, or two for one pair
        /// (`AV` or `A V`).
        #[arg(long, value_name = "TEXT")]
        search: Option<String>,
        /// List only the pairs set by hand.
        #[arg(long)]
        by_hand: bool,
    },
    /// Clear a pair. A pair set by hand loses its value and goes back to
    /// the measure. A pair that the measure kerned is set to 0 by hand
    /// instead. That is a vote against the kern, which `kern auto` keeps and
    /// `kern voice fit` reads. Clearing it again takes the vote back.
    Delete {
        /// The glyph on the left of the pair to clear.
        #[arg(required_unless_present = "colliding")]
        left: Option<GlyphName>,
        /// The glyph on the right of the pair to clear.
        #[arg(required_unless_present = "colliding")]
        right: Option<GlyphName>,
        /// Instead of one pair: every pair set by hand whose kern is
        /// tighter than this style's ink allows (a style copied from
        /// another keeps its pairs set by hand; `kern check` lists them as
        /// `collisions`), handed back to the measure in one undo step.
        #[arg(long, conflicts_with_all = ["left", "right", "vertical"])]
        colliding: bool,
        /// Clear a column pair. A pair set by hand goes back to the measure
        /// (the value from `kern auto --vertical`). A pair that the measure
        /// kerned is set to 0 by hand, and the measure keeps that value.
        #[arg(long)]
        vertical: bool,
    },
    /// Every pair kerned by hand, with who kerned it (the session's actor:
    /// a person's surface or an agent's name), its value before, and
    /// whether the voice learns from it. The person's own pairs teach the
    /// voice; an agent's pairs are kept apart until the person marks them
    /// good. --teach marks every agent's pair good in one undo step (the
    /// person only).
    Marks {
        /// Mark every agent's pair good, in one undo step.
        #[arg(long)]
        teach: bool,
    },
    /// Mark a pair's kern good: it is right as it stands and is the person's
    /// own, so the voice learns from it. An agent's pair is kept apart until
    /// then, and a pair that the measure kerned is kept at its value by
    /// hand. `clear` takes back a good mark on an agent's pair. Only the
    /// person can do this: an agent cannot decide which pairs teach. Sides
    /// as `kern marks` names them.
    Mark {
        /// The left side, as `kern marks` names it.
        left: GlyphName,
        /// The right side, as `kern marks` names it.
        right: GlyphName,
        /// The verdict: good, or clear to take a good mark back.
        #[arg(value_enum)]
        verdict: KernMarkVerdict,
    },
}

/// The kind of flourish that `glyph flourish` draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum FlourishKindArgument {
    /// A stroke that curls at the left of a capital and sweeps over the
    /// letters after it.
    Canopy,
    /// The turn of a descender made into a wide loop under the letter
    /// before.
    Undersweep,
    /// A crossbar with free ends made longer.
    Bar,
}

/// The point that `glyph transform` scales a glyph about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum TransformAbout {
    /// The left edge of the ink, on the baseline: a letter stays on the line.
    Left,
    /// The middle of the ink: a sign stays centred on its line.
    Centre,
}

/// The person's verdict on a pair's kern, for `kern mark`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum KernMarkVerdict {
    /// Right as it stands, and the person's own: it teaches the voice.
    Good,
    /// Take a good mark on an agent's pair back.
    Clear,
}

#[derive(Subcommand, Debug)]
pub enum VoiceCommand {
    /// The voice that `kern auto` kerns in, and where it comes from. For
    /// each kind of pair, it gives the share of the pull that such a pair is
    /// kerned by under that voice. It also lists the votes waiting to be
    /// read: the automatic kerns that were taken back when a `kern auto`
    /// was undone right before this.
    Show,
    /// Set the voice by hand, kind of pair by kind of pair; a number left
    /// out keeps the value that `kern voice show` prints, fitted or set. 1 is
    /// the measure's own; 1.3 kerns that kind a third tighter, 0.7 a third
    /// looser, 0 leaves it alone.
    Set {
        /// A capital beside a capital.
        #[arg(long)]
        capitals: Option<f64>,
        /// A capital before a lowercase letter.
        #[arg(long)]
        capital_lower: Option<f64>,
        /// Two lowercase letters.
        #[arg(long)]
        lowercase: Option<f64>,
        /// A lowercase letter before a capital.
        #[arg(long)]
        lower_capital: Option<f64>,
        /// A letter beside a punctuation mark.
        #[arg(long)]
        punctuation: Option<f64>,
    },
    /// Fit the voice to the font's own pairs set by hand, or to a reference
    /// font's kerning on its own shapes. The automatic kerns that were taken
    /// back when a `kern auto` was undone right before this also count, as
    /// one vote however many pairs there are. `residual` reports how far
    /// the fitted voice stays from them, in font units.
    Fit {
        /// A reference font (.ttf, .otf or .ttc) to fit the voice to. The
        /// font's own pairs set by hand when left out.
        #[arg(long, value_name = "TTF")]
        like: Option<PathBuf>,
        /// Which face of a .ttc reference, first is 0.
        #[arg(long, default_value_t = 0)]
        face: u32,
    },
    /// Go back to the measure's own voice.
    Reset,
}

#[derive(Debug, Subcommand)]
pub enum ReferenceCommand {
    /// Read the installed reference fonts, fit each one's voice, and show
    /// which ones vote and the median voice that they make for each kind of
    /// pair. --set keeps that voice on the font. Changes nothing unless --set.
    Show {
        /// Keep the median voice on the font (one undo step), so `kern auto`
        /// kerns in it from now on.
        #[arg(long)]
        set: bool,
        /// Read these font files or folders instead of the system's fonts.
        #[arg(long, value_name = "PATH", num_args = 1..)]
        fonts: Option<Vec<PathBuf>>,
    },
    /// Mark a reference good or bad by eye. A bad mark keeps it from voting
    /// on the default voice. A good mark lets it vote even where the filter
    /// would have left it out. `clear` takes the mark away. The mark names
    /// the reference by its font file, as `kern reference` does.
    Mark {
        /// The reference's font file, as `kern reference` names it.
        #[arg(value_name = "font")]
        file: String,
        /// The verdict: good, bad, or clear to take the mark away.
        #[arg(value_enum)]
        verdict: ReferenceMarkVerdict,
        /// What you see, in your words.
        #[arg(long)]
        note: Option<String>,
    },
    /// The references the owner marked good or bad; --clear takes every
    /// mark away as one undo step.
    Marks {
        /// Take every mark away, in one undo step.
        #[arg(long)]
        clear: bool,
    },
}

/// The owner's verdict on a reference, for `kern reference mark`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum ReferenceMarkVerdict {
    Good,
    Bad,
    /// Take the mark away.
    Clear,
}

#[derive(Debug, Subcommand)]
pub enum NoteCommand {
    /// Pin a note to a glyph (optionally a region or a handle of it), or to a run of text.
    Add {
        /// The glyph the note is about.
        #[arg(long, conflicts_with = "text_run")]
        glyph: Option<GlyphName>,
        /// A rectangle on the glyph, in font units: x,y,width,height.
        #[arg(long, requires = "glyph", conflicts_with = "handle")]
        region: Option<String>,
        /// A point of the glyph's drawing, e.g. handle-stem-1.
        #[arg(long, requires = "glyph")]
        handle: Option<String>,
        /// A run of text as the preview sets it, e.g. "дом".
        #[arg(long)]
        text_run: Option<String>,
        /// What should change.
        #[arg(long)]
        text: String,
    },
    /// List notes, oldest first.
    List {
        /// Only the notes still waiting for a change.
        #[arg(long)]
        open: bool,
        /// Only the notes that concern this glyph.
        #[arg(long)]
        glyph: Option<GlyphName>,
    },
    /// Show one note.
    Show {
        /// The note's id, as `note list` shows it.
        id: u64,
    },
    /// Mark a note resolved by the history entry that addressed it.
    Resolve {
        /// The note's id, as `note list` shows it.
        id: u64,
        /// The history id of the change that answered the note.
        #[arg(long = "by")]
        by: u64,
        /// What was done, in a sentence.
        #[arg(long)]
        text: Option<String>,
    },
    /// Open a resolved note again.
    Reopen {
        /// The note's id, as `note list` shows it.
        id: u64,
    },
    /// Delete a note.
    Delete {
        /// The note's id, as `note list` shows it.
        id: u64,
    },
}

#[derive(Debug, Subcommand)]
pub enum GroupCommand {
    /// Set a group's members. No members deletes the group.
    Set {
        /// The group's name, such as public.kern1.O.
        name: String,
        /// The glyphs in the group. No glyphs deletes the group.
        members: Vec<GlyphName>,
    },
    /// List the kerning groups and their members.
    List,
}

#[derive(Debug, Serialize)]
#[serde(untagged)]
enum Envelope<T: Serialize> {
    Ok { ok: bool, result: T },
    Err { ok: bool, error: Error },
}

/// The exit status for one of the tool's codes (see `ErrorCode::exit_code`:
/// each is under ten).
fn status(code: i32) -> std::process::ExitCode {
    std::process::ExitCode::from(u8::try_from(code).unwrap_or(1))
}

/// The tool ends by returning from `main`, with its exit status. On Windows
/// `std::process::exit` ends the process at once (`ExitProcess`), and what
/// the program registered to run at its end is skipped. The coverage profile
/// is written by such a step, so a command that failed would have counted
/// nothing there.
fn main() -> std::process::ExitCode {
    let cli = match Cli::try_parse_from(home_paths::expanded(std::env::args_os())) {
        Ok(cli) => cli,
        Err(e) => {
            use clap::error::ErrorKind;
            if matches!(e.kind(), ErrorKind::DisplayHelp | ErrorKind::DisplayVersion) {
                let _ = e.print();
                return std::process::ExitCode::SUCCESS;
            }
            let err = usage_error(&e);
            emit(
                &Envelope::<()>::Err {
                    ok: false,
                    error: err,
                },
                false,
            );
            return status(ErrorCode::Usage.exit_code());
        }
    };

    let pretty = cli.pretty;
    let waited = cli.wait.is_some();
    // A long change reports its progress on stderr, one line per step, so
    // that a person or an agent waiting for the reply can see it advance.
    // The reply itself is the one JSON document on stdout.
    loveletter_font::progress::observe(|p| {
        eprintln!("{}: {} of {} \u{2014} {}", p.what, p.done, p.of, p.detail);
    });
    if let Some(seconds) = cli.wait {
        if !(seconds.is_finite() && seconds >= 0.0) {
            let err = Error::new(
                ErrorCode::Usage,
                "--wait takes a number of seconds, 0 or more",
            )
            .with_hint("Pass, for example, `--wait 30`.");
            emit(
                &Envelope::<()>::Err {
                    ok: false,
                    error: err,
                },
                pretty,
            );
            return status(ErrorCode::Usage.exit_code());
        }
        loveletter_font::session::set_edit_wait(std::time::Duration::from_secs_f64(seconds));
    }
    let began = std::time::Instant::now();
    let ran = commands::run(cli);
    loveletter_font::expand::report_drawing();
    log_the_time(began.elapsed());
    match ran {
        Ok(result) => {
            emit(&Envelope::Ok { ok: true, result }, pretty);
            std::process::ExitCode::SUCCESS
        }
        Err(mut error) => {
            // The app or another agent held the font: hint at how to wait longer.
            if error.code == ErrorCode::Locked && !waited {
                error = error
                    .with_hint("Wait for it to finish, or pass `--wait <seconds>` to wait longer.");
            }
            let code = error.code.exit_code();
            emit(&Envelope::<()>::Err { ok: false, error }, pretty);
            status(code)
        }
    }
}

/// With `LOVELETTER_TIMING_LOG=<file>`, add one line to that file: how long
/// this command took and its arguments. A test runs the CLI dozens of times
/// and keeps nothing of its stderr, so `LOVELETTER_TIMING` could not say
/// which command of a slow test took the time. A command that takes its
/// font from `LOVELETTER_FONT` names that font in a third column: without
/// it, the commands of the README test could not be told apart by font. A
/// line that cannot be written is only lost.
fn log_the_time(took: std::time::Duration) {
    use std::io::Write as _;
    let Some(path) = std::env::var_os("LOVELETTER_TIMING_LOG") else {
        return;
    };
    let args: Vec<String> = std::env::args().skip(1).collect();
    let from_env = std::env::var("LOVELETTER_FONT")
        .ok()
        .filter(|_| {
            !args
                .iter()
                .any(|a| a == "--font" || a.starts_with("--font="))
        })
        .map(|font| format!("\tLOVELETTER_FONT={font}"))
        .unwrap_or_default();
    let line = format!("{:.3}\t{}{from_env}\n", took.as_secs_f64(), args.join(" "));
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = file.write_all(line.as_bytes());
    }
}

/// Turns a usage error from the argument parser into the envelope's form.
/// When a flag's value is missing or wrong, the hint gives what the flag
/// takes: its listed values or its own help. Nobody then has to run
/// `--help` to learn the words that the flag accepts.
fn usage_error(e: &clap::Error) -> Error {
    use clap::error::{ContextKind, ContextValue};
    let mut err = Error::new(ErrorCode::Usage, e.to_string().trim().to_owned());
    let values: Vec<String> = match e.get(ContextKind::ValidValue) {
        Some(ContextValue::Strings(v)) => v.clone(),
        _ => Vec::new(),
    };
    let flag = match e.get(ContextKind::InvalidArg) {
        Some(ContextValue::String(arg)) => arg.split_whitespace().next().map(str::to_owned),
        _ => None,
    };
    let help = flag.as_deref().and_then(flag_help);
    if let Some(flag) = &flag {
        err = err.with_detail("flag", flag.as_str());
    }
    if !values.is_empty() {
        err = err.with_detail("possible_values", values.clone());
        let flag = flag.as_deref().unwrap_or("it");
        return err.with_hint(format!("Pass {flag} one of: {}.", values.join(", ")));
    }
    // The lint is a top-level command, and `font check` is what a person
    // reaches for first.
    let asked_font_check = std::env::args().skip(1).take(2).collect::<Vec<_>>()
        == ["font", "check"]
        || (std::env::args().any(|a| a == "font")
            && e.to_string().contains("unrecognized subcommand 'check'"));
    if asked_font_check {
        return err.with_hint(
            "The lint is the top-level command: run `loveletter check` (with --font as usual).",
        );
    }
    match (flag, help) {
        (Some(flag), Some(help)) if flag.starts_with('-') => err
            .with_detail("takes", help.as_str())
            .with_hint(format!("{flag}: {help}")),
        _ => err.with_hint("Run `loveletter --help` or `loveletter schema` to see every command."),
    }
}

/// The help text of a flag (`--show`) of the subcommand that this process
/// was asked to run. The function finds the subcommand by walking the
/// command line the same way the parser did.
fn flag_help(flag: &str) -> Option<String> {
    use clap::CommandFactory;
    let long = flag.strip_prefix("--")?;
    let root = Cli::command();
    let mut path = vec![root.clone()];
    for word in std::env::args().skip(1) {
        let here = path.last()?;
        if let Some(sub) = here.find_subcommand(&word) {
            let sub = sub.clone();
            path.push(sub);
        }
    }
    path.iter().rev().find_map(|cmd| {
        let arg = cmd.get_arguments().find(|a| a.get_long() == Some(long))?;
        let help = arg.get_long_help().or(arg.get_help())?.to_string();
        Some(help.split_whitespace().collect::<Vec<_>>().join(" "))
    })
}

fn emit<T: Serialize>(envelope: &Envelope<T>, pretty: bool) {
    let text = if pretty {
        serde_json::to_string_pretty(envelope)
    } else {
        serde_json::to_string(envelope)
    };
    match text {
        // A reader that closes the pipe early (`head`) is not an error of
        // the reply: the write stops, and the exit code stays the reply's.
        Ok(t) => {
            use std::io::Write;
            let mut out = std::io::stdout().lock();
            if let Err(e) = writeln!(out, "{t}")
                && e.kind() != std::io::ErrorKind::BrokenPipe
            {
                eprintln!("cannot write the reply: {e}");
            }
        }
        Err(e) => {
            println!(
                "{{\"ok\":false,\"error\":{{\"code\":\"internal\",\"message\":{}}}}}",
                serde_json::Value::String(e.to_string())
            );
            std::process::exit(ErrorCode::Internal.exit_code());
        }
    }
}
