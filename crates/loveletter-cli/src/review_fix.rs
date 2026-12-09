//! `font review --fix` and `glyph review --fix`: the fixes that the findings
//! carry, run as commands.
//!
//! A finding's fix is written for a person or an agent to run. Many fixes
//! are complete commands (`glyph set-sidebearings o --left 28 --right 28`).
//! Others name a command and leave the numbers to the designer (`glyph
//! set-skeleton e with the terminals drawn further apart`), or offer two
//! ways (`font space (the whole font), or glyph set-sidebearings …`). This
//! module runs the complete commands that change one glyph, each as its own
//! change in the history, and reports the rest with the reason that it
//! leaves them.

use std::collections::BTreeSet;
use std::path::Path;

use clap::Parser;
use loveletter_font::{Error, ErrorCode, Finding, Result, Session};
use loveletter_format::UfoStore;
use serde::Serialize;
use serde_json::Value;

/// The commands that `--fix` runs: each changes one glyph, and the finding
/// gives every number. A command that changes the whole font (`font space`,
/// `kern auto`, `font redraw`, `font set-style`) or adds or removes a glyph
/// waits for a word from the person. So does `glyph compose` of one glyph,
/// which moves the glyph's parts: a person looks at the glyph first. So do
/// `font balance <glyph>` and `font space <glyph>`, which work out their
/// own numbers, and `glyph clear-pen`, which takes away a pen that a person
/// chose.
const RUNNABLE: &[&str] = &[
    "glyph set-sidebearings",
    "glyph set-advance",
    "glyph aperture",
    "glyph set-pen-scale",
    "glyph set-pen",
    "glyph set-end",
    "glyph derive",
    "glyph set-skeleton",
    "glyph set-components",
    "glyph set-unicodes",
    "glyph set-anchors",
    "glyph set-apex",
    "glyph set-outline",
    "glyph redraw-ligature",
    "glyph alternate",
    "kern delete",
];

/// A fix that ran.
#[derive(Debug, Clone, Serialize)]
pub struct Applied {
    /// The glyph the finding was about; none for a finding about the font.
    pub glyph: Option<String>,
    pub code: String,
    /// The command that ran, as one line.
    pub command: String,
}

/// A fix that `--fix` left to the person, and why.
#[derive(Debug, Clone, Serialize)]
pub struct Skipped {
    pub glyph: Option<String>,
    pub code: String,
    /// The fix as the finding gives it.
    pub fix: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct Fixes {
    pub applied: Vec<Applied>,
    pub skipped: Vec<Skipped>,
}

/// Why a fix is not run.
#[derive(Debug)]
enum Waits {
    /// No clause of the fix is a complete command: it leaves the numbers to
    /// the designer.
    Hand,
    /// The complete command changes nothing (`glyph review`): it shows the
    /// person where to look. The command table says which commands change
    /// nothing.
    Reads(String),
    /// The complete command lays out the one glyph that it names again
    /// (`glyph compose <name>`), which moves the glyph's parts.
    LaysOut { glyph: String, from: Layout },
    /// The complete command changes only the glyphs that it names, but it
    /// works out the change itself (`font balance <glyph>`, `font space
    /// <glyph>`): the finding gives no numbers.
    Measures {
        command: String,
        glyphs: Vec<String>,
    },
    /// The complete command takes away the pen that a person gave one glyph
    /// (`glyph clear-pen <glyph>`), in the style that it names, if it names
    /// one.
    ClearsPen {
        glyph: String,
        style: Option<String>,
    },
    /// The complete command changes the whole font, or adds or removes a
    /// glyph.
    Whole(String),
}

/// What `glyph compose` lays a glyph out from, and so what it replaces.
#[derive(Debug)]
enum Layout {
    /// The structure that the glyph keeps (no `--ids`): the composer
    /// placed its parts.
    Kept,
    /// A structure given with `--ids`: a person may have placed the parts.
    Given,
    /// A structure given with `--ids --redraw`: the layout replaces the
    /// drawing, which a person may have made by hand.
    InPlaceOfDrawing,
}

impl Waits {
    /// Why the fix waits, in the words that the reply gives.
    fn reason(&self) -> String {
        match self {
            Waits::Hand => "the fix leaves its numbers to the designer; draw it by hand".into(),
            Waits::Reads(command) => format!(
                "`{command}` changes nothing; run it to see the fault, then change the drawing that it names"
            ),
            Waits::LaysOut {
                glyph,
                from: Layout::Kept,
            } => format!(
                "`glyph compose` lays `{glyph}` out again from the structure that it keeps, which moves its parts; look at the glyph, then run the fix yourself"
            ),
            Waits::LaysOut {
                glyph,
                from: Layout::Given,
            } => format!(
                "`glyph compose` lays `{glyph}` out again and moves its parts, which a person may have placed by hand; look at the glyph, then run the fix yourself"
            ),
            Waits::LaysOut {
                glyph,
                from: Layout::InPlaceOfDrawing,
            } => format!(
                "`glyph compose --redraw` lays `{glyph}` out again in place of its drawing, which a person may have made by hand; look at the glyph, then run the fix yourself"
            ),
            Waits::Measures { command, glyphs } => {
                let named = glyphs
                    .iter()
                    .map(|g| format!("`{g}`"))
                    .collect::<Vec<_>>()
                    .join(", ");
                let what = if command == "font balance" {
                    "moves it in its em cell or spaces its parts apart"
                } else {
                    "gives it the sidebearings and the advance of the font's spacing rule"
                };
                format!(
                    "`{command}` changes only {named}, but it works out the change itself: it {what}; look at the glyph, then run the fix yourself"
                )
            }
            Waits::ClearsPen { glyph, style } => {
                let in_style = style
                    .as_ref()
                    .map_or_else(String::new, |s| format!(" in {s}"));
                format!(
                    "`glyph clear-pen` takes away the pen that a person gave `{glyph}`{in_style}, so that the glyph follows its style's pen again; look at the glyph, then run the fix yourself"
                )
            }
            Waits::Whole(command) => format!(
                "`{command}` changes the whole font, or adds or removes a glyph; run it yourself"
            ),
        }
    }
}

/// Why `--fix` leaves the complete command `words`, whose first two words
/// are `command`.
fn waits_for(command: &str, words: &[String]) -> Waits {
    if changes_nothing(command) {
        return Waits::Reads(command.to_owned());
    }
    // The glyphs that the command names: its words before the first flag.
    let named: Vec<&String> = words
        .iter()
        .skip(2)
        .take_while(|w| !w.starts_with("--"))
        .collect();
    match (command, named.as_slice()) {
        ("font balance" | "font space", [_, ..]) => {
            return Waits::Measures {
                command: command.to_owned(),
                glyphs: named.iter().map(|g| (*g).clone()).collect(),
            };
        }
        ("glyph clear-pen", [glyph]) => {
            let style = words
                .iter()
                .position(|w| w == "--in-style")
                .and_then(|i| words.get(i + 1))
                .cloned();
            return Waits::ClearsPen {
                glyph: (*glyph).clone(),
                style,
            };
        }
        _ => {}
    }
    if let ("glyph compose", [glyph]) = (command, named.as_slice()) {
        let flag = |f: &str| words.iter().any(|w| w == f);
        return Waits::LaysOut {
            glyph: (*glyph).clone(),
            from: if flag("--redraw") {
                Layout::InPlaceOfDrawing
            } else if flag("--ids") {
                Layout::Given
            } else {
                Layout::Kept
            },
        };
    }
    Waits::Whole(command.to_owned())
}

/// Whether the command table marks every form of `command` (its words up to
/// the first argument, `glyph review`) as changing nothing.
fn changes_nothing(command: &str) -> bool {
    let mut rows = crate::commands::COMMANDS
        .iter()
        .filter(|row| words_of(row.name) == command)
        .peekable();
    rows.peek().is_some() && rows.all(|row| !row.mutating)
}

/// The words of a command table entry up to its first argument:
/// `glyph review <name>... --fix` is `glyph review`.
fn words_of(entry: &str) -> String {
    entry
        .split_whitespace()
        .take_while(|w| {
            w.starts_with(|c: char| c.is_ascii_lowercase())
                && w.chars().all(|c| c.is_ascii_lowercase() || c == '-')
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The complete command in `fix` that `--fix` runs, as its words. `fix` is
/// read clause by clause (clauses part at `or`, `;` and brackets), and a
/// clause counts as a command when `loveletter` would accept it as typed.
fn runnable_command(font: &Path, fix: &str) -> std::result::Result<Vec<String>, Waits> {
    let mut waits: Option<Waits> = None;
    for clause in clauses(fix) {
        let Some(words) = shlex::split(&clause) else {
            continue;
        };
        if words.len() < 2 || !matches!(words[0].as_str(), "glyph" | "kern" | "font") {
            continue;
        }
        let mut line: Vec<String> = vec!["loveletter".into(), "--font".into()];
        line.push(font.display().to_string());
        line.extend(words.iter().cloned());
        if crate::Cli::try_parse_from(&line).is_err() {
            continue;
        }
        let command = format!("{} {}", words[0], words[1]);
        if RUNNABLE.contains(&command.as_str()) {
            return Ok(words);
        }
        waits.get_or_insert_with(|| waits_for(&command, &words));
    }
    Err(waits.unwrap_or(Waits::Hand))
}

/// The clauses of a fix: the text parted at `or`, `;`, and brackets, each
/// clause trimmed of the commas and spaces around it.
fn clauses(fix: &str) -> Vec<String> {
    fix.split(['(', ')', ';'])
        .flat_map(|part| part.split(" or "))
        .map(|clause| clause.trim().trim_matches(',').trim().to_owned())
        .filter(|clause| !clause.is_empty())
        .collect()
}

/// Run the fixes of `findings` that are complete commands on one glyph (see
/// [`RUNNABLE`]), each as its own command and so its own change in the
/// history, in the order given (the review gives the worst first). A fix
/// that two findings share runs once. The commands run in the style that
/// the session has open, as the actor that this command runs as, and with
/// `--dry-run` they report what they would do and change nothing.
pub fn apply(
    session: &Session<UfoStore>,
    findings: &[(Option<&str>, &Finding)],
    actor: &str,
    only: bool,
    dry_run: bool,
) -> Result<Fixes> {
    let exe = std::env::current_exe().map_err(|e| {
        Error::new(
            ErrorCode::Io,
            format!("cannot find the loveletter binary to run the fixes: {e}"),
        )
    })?;
    let font = session.store().build_path().to_path_buf();
    let style = session.font().info.style_name.clone();
    let mut fixes = Fixes::default();
    let mut ran: BTreeSet<String> = BTreeSet::new();
    for (glyph, finding) in findings {
        let glyph = glyph.map(str::to_owned);
        let words = match runnable_command(&font, &finding.fix) {
            Ok(words) => words,
            Err(waits) => {
                fixes.skipped.push(Skipped {
                    glyph,
                    code: finding.code.clone(),
                    fix: finding.fix.clone(),
                    reason: waits.reason(),
                });
                continue;
            }
        };
        let command = shlex::try_join(words.iter().map(String::as_str)).unwrap_or_default();
        if !ran.insert(command.clone()) {
            continue;
        }
        let mut process = std::process::Command::new(&exe);
        process
            .arg("--font")
            .arg(&font)
            .arg("--in-style")
            .arg(&style)
            .arg("--actor")
            .arg(actor);
        if only {
            process.arg("--only");
        }
        if dry_run {
            process.arg("--dry-run");
        }
        process.args(&words);
        let out = process
            .output()
            .map_err(|e| Error::new(ErrorCode::Io, format!("cannot run `{command}`: {e}")))?;
        let reply: Value = serde_json::from_slice(&out.stdout).unwrap_or(Value::Null);
        if reply["ok"] == true {
            fixes.applied.push(Applied {
                glyph,
                code: finding.code.clone(),
                command,
            });
        } else {
            let why = reply["error"]["message"].as_str().map_or_else(
                || String::from_utf8_lossy(&out.stderr).trim().to_owned(),
                str::to_owned,
            );
            fixes.skipped.push(Skipped {
                glyph,
                code: finding.code.clone(),
                fix: finding.fix.clone(),
                reason: format!("`{command}` was refused: {why}"),
            });
        }
    }
    Ok(fixes)
}

// Why not the CLI or the UI: these tests write the fix sentences by hand, one for each way that a
// fix can wait. A CLI test can run only the fixes that a review of a real font writes.
#[cfg(test)]
mod tests {
    use super::*;

    /// [`super::runnable_command`] on a thread with the stack of a main
    /// thread. In a debug build, the parser of every command needs more than
    /// the two megabytes that a test thread has.
    #[allow(clippy::expect_used)]
    fn runnable_command(font: &Path, fix: &str) -> std::result::Result<Vec<String>, Waits> {
        let (font, fix) = (font.to_path_buf(), fix.to_owned());
        std::thread::Builder::new()
            .stack_size(16 << 20)
            .spawn(move || super::runnable_command(&font, &fix))
            .expect("a thread for the parser")
            .join()
            .expect("the parser returns")
    }

    #[test]
    fn a_fix_with_a_whole_font_way_and_a_glyph_way_runs_the_glyph_way() {
        let fix = "font space (the whole font), or glyph set-sidebearings o --left 28 --right 28";
        let Ok(words) = runnable_command(Path::new("Demo.designspace"), fix) else {
            panic!("the glyph way is a complete command");
        };
        assert_eq!(
            words,
            [
                "glyph",
                "set-sidebearings",
                "o",
                "--left",
                "28",
                "--right",
                "28"
            ]
        );
    }

    #[test]
    fn a_fix_that_leaves_the_numbers_to_the_designer_waits() {
        let fix = "glyph set-skeleton e with the terminals drawn further apart";
        assert!(matches!(
            runnable_command(Path::new("Demo.designspace"), fix),
            Err(Waits::Hand)
        ));
    }

    #[test]
    fn a_fix_that_changes_the_whole_font_waits_and_is_named() {
        let fix = "kern auto";
        assert!(matches!(
            runnable_command(Path::new("Demo.designspace"), fix),
            Err(Waits::Whole(c)) if c == "kern auto"
        ));
    }

    #[test]
    fn a_compose_of_one_glyph_waits_because_it_moves_its_parts() {
        let fix = "glyph compose uni5C06 --ids ⿰丬⿱夕寸 --redraw";
        let waits = runnable_command(Path::new("Demo.designspace"), fix);
        assert!(
            matches!(
                &waits,
                Err(Waits::LaysOut { glyph, from: Layout::InPlaceOfDrawing }) if glyph == "uni5C06"
            ),
            "{waits:?}"
        );
        // A character that keeps its structure is laid out from it.
        let waits = runnable_command(Path::new("Demo.designspace"), "glyph compose uni9E02");
        assert!(
            matches!(
                &waits,
                Err(Waits::LaysOut { glyph, from: Layout::Kept }) if glyph == "uni9E02"
            ),
            "{waits:?}"
        );
        // Laying out every stale character changes the whole font.
        assert!(matches!(
            runnable_command(Path::new("Demo.designspace"), "glyph compose --stale"),
            Err(Waits::Whole(c)) if c == "glyph compose"
        ));
    }

    #[test]
    fn a_fix_that_only_names_glyphs_to_review_changes_nothing() {
        let fix = "glyph review uni96E8.top, glyph review uni4EE4";
        let waits = runnable_command(Path::new("Demo.designspace"), fix);
        assert!(
            matches!(&waits, Err(Waits::Reads(c)) if c == "glyph review"),
            "{waits:?}"
        );
    }

    // Unit: only the family findings give a `glyph clear-pen` fix, and
    // `--fix` runs on the review's own findings, so the CLI never meets one.
    #[test]
    fn a_clear_pen_fix_waits_because_a_person_chose_the_pen() {
        let fix = "glyph clear-pen a --in-style Bold";
        let waits = runnable_command(Path::new("Demo.designspace"), fix);
        let Err(waits) = waits else {
            panic!("{waits:?}");
        };
        assert!(
            matches!(&waits, Waits::ClearsPen { glyph, style } if glyph == "a" && style.as_deref() == Some("Bold")),
            "{waits:?}"
        );
        let reason = waits.reason();
        assert!(
            reason.contains("the pen that a person gave `a` in Bold")
                && !reason.contains("whole font"),
            "{reason}"
        );
    }
}
