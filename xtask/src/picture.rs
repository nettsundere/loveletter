//! `cargo xtask picture`: a picture of each app's main window with a font
//! open, and one of the CLI at work, taken the same way every time.
//!
//! Each platform's own runner runs the scenario `window_picture`: the
//! Linux container, the macOS VM and the Windows VM. The scenario's driver
//! takes the picture where the app runs, and the runner brings the file
//! back. So no picture depends on what this Mac's screen shows, or on
//! whether a terminal here may record the screen.
//!
//! The CLI's picture (`cli.svg`) is drawn, not photographed: the run makes
//! a font in a fresh home folder with the CLI of this build, and writes the
//! commands and what they answered as text in an SVG picture of a terminal.
//! So the picture shows what the commands print today, in any size.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use anyhow::{Context, Result, bail};
use xshell::Shell;

/// The scenario that takes the picture.
pub const SCENARIO: &str = "window_picture";

/// The switch that tells the scenario where to keep its picture.
pub const DIR_SWITCH: &str = "LOVELETTER_PICTURE_DIR";

static OUT: OnceLock<PathBuf> = OnceLock::new();

/// The folder that this run collects pictures into, when it is a
/// `cargo xtask picture` run. The runners ask, and bring the picture back
/// when there is one.
pub fn wanted() -> Option<&'static Path> {
    OUT.get().map(PathBuf::as_path)
}

/// One runner's picture came back, or did not: say which.
pub fn fetched(platform: &str, result: Result<()>) {
    match result {
        Ok(()) => {}
        Err(e) => eprintln!("picture: the {platform} picture could not be brought back: {e:#}"),
    }
}

/// Take the picture of each of `platforms` (every one when none is named)
/// and collect `cli.svg`, `linux.png`, `macos.png` and `windows.png` in
/// `out`. The three apps' pictures come from the scenario, each on its own
/// runner.
pub fn take(sh: &Shell, root: &Path, out: &Path, platforms: &[String]) -> Result<()> {
    const ALL: [&str; 4] = ["cli", "linux", "macos", "windows"];
    for name in platforms {
        if !ALL.contains(&name.as_str()) {
            bail!("`{name}` is not a picture; the pictures are cli, linux, macos and windows");
        }
    }
    std::fs::create_dir_all(out).with_context(|| format!("create {}", out.display()))?;
    let out = out
        .canonicalize()
        .with_context(|| format!("find {}", out.display()))?;
    // Set once, before any runner starts; a second call cannot happen in
    // one run of xtask.
    let _ = OUT.set(out.clone());
    let scenario = [SCENARIO.to_owned()];
    let mut missing = Vec::new();
    for platform in ALL {
        if !platforms.is_empty() && !platforms.iter().any(|p| p == platform) {
            continue;
        }
        let file = out.join(if platform == "cli" {
            CLI_PICTURE.to_owned()
        } else {
            format!("{platform}.png")
        });
        // An older picture must not pass for this run's. It is told apart
        // by its time and stays where it is: a run that fails then leaves
        // the folder as it found it. Deleting it first once left a tracked
        // picture missing after a failed run, and a commit took the loss.
        let started = std::time::SystemTime::now();
        let ran = match platform {
            "cli" => cli_picture(sh, &file),
            "linux" => {
                crate::linux_tests(sh, false, false, &[], &["ui".to_owned()], &scenario, None)
            }
            "macos" => crate::macos_vm::ui_macos_vm(sh, root, &scenario, None, false, &[]),
            _ => crate::windows_vm::ui_windows(
                sh,
                root,
                crate::windows_vm::Task::Scenarios {
                    tests: &scenario,
                    from: None,
                    measured: false,
                    x64: false,
                    screens: None,
                },
                &[],
            ),
        };
        if let Err(e) = ran {
            eprintln!("picture: the {platform} run failed: {e:#}");
        }
        if written_since(&file, started) {
            println!("picture: {}", file.display());
        } else {
            missing.push(platform);
        }
    }
    if !missing.is_empty() {
        bail!(
            "no picture came from: {}. The run of each is above; `cargo xtask picture --out {} {}` takes only those again",
            missing.join(", "),
            out.display(),
            missing.join(" ")
        );
    }
    Ok(())
}

/// Whether `file` was written at `since` or later: this run's picture, and
/// not one that an earlier run left. The Linux picture is written by the
/// container, whose clock can stand some seconds off this Mac's after a
/// sleep, so a file up to a minute older still counts; no earlier run is
/// that recent.
fn written_since(file: &Path, since: std::time::SystemTime) -> bool {
    let slack = std::time::Duration::from_secs(60);
    std::fs::metadata(file)
        .and_then(|meta| meta.modified())
        .is_ok_and(|written| written + slack >= since)
}

/// The file that the CLI's picture goes into.
const CLI_PICTURE: &str = "cli.svg";

/// The lines that the CLI's picture shows, as a person types them, each
/// with the number of lines of its answer that the picture keeps. `~` is
/// the fresh home folder of the run. An `export` line sets a variable for
/// the lines after it. Each line takes a moment, so that the picture needs
/// no long work on a font. The sitting shows the three things that the
/// README promises of the CLI: an answer in JSON, a change with its undo,
/// and an error that says what to do next.
const CLI_COMMANDS: [(&str, usize); 5] = [
    ("loveletter font new ~/Fonts/Demo --family Demo", 7),
    ("export LOVELETTER_FONT=~/Fonts/Demo/Demo.designspace", 0),
    ("loveletter glyph set-advance a --width 600", 3),
    ("loveletter undo", 3),
    ("loveletter check", 7),
];

/// How many characters fit on a line of the picture's terminal.
const COLUMNS: usize = 96;

/// One line of the picture's terminal.
#[derive(Debug, PartialEq)]
enum Line {
    /// A command, after the prompt.
    Typed(String),
    /// What the command wrote.
    Answered(String),
    /// The mark that says an answer goes on past what the picture shows.
    More,
}

/// Build the CLI, run `CLI_COMMANDS` with it in a fresh home folder, and
/// write the picture of that sitting to `file`.
fn cli_picture(sh: &Shell, file: &Path) -> Result<()> {
    xshell::cmd!(sh, "cargo build -p loveletter-cli")
        .run()
        .context("build the CLI")?;
    let cli = crate::target_dir_in_use()?
        .join("debug")
        .join(format!("loveletter{}", std::env::consts::EXE_SUFFIX));
    let home = tempfile::tempdir().context("make a home folder for the picture's font")?;
    let home_words = home.path().display().to_string();
    let mut lines = Vec::new();
    let mut exported: Vec<(String, String)> = Vec::new();
    for (command, keep) in CLI_COMMANDS {
        if let Some((name, value)) = command
            .strip_prefix("export ")
            .and_then(|rest| rest.split_once('='))
        {
            exported.push((name.to_owned(), value.replacen('~', &home_words, 1)));
            lines.push(Line::Typed(command.to_owned()));
            continue;
        }
        let args: Vec<String> = command
            .split_whitespace()
            .skip(1)
            .map(|word| word.replacen('~', &home_words, 1))
            .collect();
        let output = std::process::Command::new(&cli)
            .args(&args)
            .current_dir(home.path())
            .env("HOME", home.path())
            .env("LOVELETTER_CONFIG_DIR", home.path().join("config"))
            .env_remove("LOVELETTER_FONT")
            .envs(exported.iter().map(|(name, value)| (name, value)))
            .output()
            .with_context(|| format!("run {}", cli.display()))?;
        // An error's text goes to the second stream; the picture shows both,
        // as a terminal does.
        let said = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
        .replace(&home_words, "~");
        lines.extend(sitting_lines(command, &said, keep));
    }
    std::fs::write(file, terminal_svg(&lines)).with_context(|| format!("write {}", file.display()))
}

/// The lines that one command and its answer take in the terminal: the
/// command, then the answer broken at `COLUMNS` characters, and no more
/// than `keep` lines of it.
fn sitting_lines(command: &str, said: &str, keep: usize) -> Vec<Line> {
    let mut lines = vec![Line::Typed(command.to_owned())];
    let mut answer = Vec::new();
    for line in said.lines() {
        let chars: Vec<char> = line.chars().collect();
        if chars.is_empty() {
            answer.push(String::new());
        }
        for piece in chars.chunks(COLUMNS) {
            answer.push(piece.iter().collect());
        }
    }
    let cut = answer.len() > keep;
    lines.extend(answer.into_iter().take(keep).map(Line::Answered));
    if cut {
        lines.push(Line::More);
    }
    lines
}

/// The picture of a terminal window that shows `lines`, as SVG. The colours
/// are the picture's own, so that it reads the same on a light page and on
/// a dark one. The text is set in the reader's fixed-width font.
fn terminal_svg(lines: &[Line]) -> String {
    const CHAR_WIDTH: f64 = 8.4;
    const LINE_HEIGHT: usize = 20;
    const MARGIN: usize = 18;
    const TITLE_BAR: usize = 34;
    let width = (COLUMNS as f64 * CHAR_WIDTH).ceil() as usize + 2 * MARGIN;
    let height = TITLE_BAR + lines.len() * LINE_HEIGHT + 2 * MARGIN;
    let mut svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}" role="img" aria-label="A terminal in which loveletter makes a font, changes a letter, and answers each command in JSON">
<rect width="{width}" height="{height}" rx="10" fill="#1e1f24"/>
<rect width="{width}" height="{TITLE_BAR}" rx="10" fill="#2b2d33"/>
<rect y="{half}" width="{width}" height="{half}" fill="#2b2d33"/>
<circle cx="20" cy="17" r="6" fill="#ff5f57"/><circle cx="40" cy="17" r="6" fill="#febc2e"/><circle cx="60" cy="17" r="6" fill="#28c840"/>
<g font-family="ui-monospace, SFMono-Regular, Menlo, Consolas, 'Liberation Mono', monospace" font-size="14" xml:space="preserve">
"##,
        half = TITLE_BAR / 2
    );
    for (index, line) in lines.iter().enumerate() {
        let y = TITLE_BAR + MARGIN + index * LINE_HEIGHT + 14;
        let text = match line {
            Line::Typed(command) => format!(
                r##"<tspan fill="#7ee787">$ </tspan><tspan fill="#f0f0f0" font-weight="bold">{}</tspan>"##,
                escaped(command)
            ),
            Line::Answered(said) => format!(r##"<tspan fill="#b9bcc4">{}</tspan>"##, escaped(said)),
            Line::More => r##"<tspan fill="#7d818c">…</tspan>"##.to_owned(),
        };
        svg.push_str(&format!(r#"<text x="{MARGIN}" y="{y}">{text}</text>"#));
        svg.push('\n');
    }
    svg.push_str("</g>\n</svg>\n");
    svg
}

/// `text` as it stands inside an XML element.
fn escaped(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

// Why not the CLI or the UI: the picture of the terminal is drawn by xtask
// for the README; no command of the product draws it.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_of_an_earlier_run_does_not_pass_for_this_runs() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let file = dir.path().join("macos.png");
        let now = std::time::SystemTime::now();
        assert!(!written_since(&file, now), "a missing file counted");
        let old = std::fs::File::create(&file).unwrap_or_else(|e| panic!("{e}"));
        old.set_modified(now - std::time::Duration::from_secs(3600))
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(!written_since(&file, now), "an hour-old picture counted");
        std::fs::write(&file, "new").unwrap_or_else(|e| panic!("{e}"));
        assert!(written_since(&file, now));
    }

    #[test]
    fn a_long_answer_is_broken_at_the_width_and_cut_with_a_mark() {
        let long = "x".repeat(COLUMNS + 3);
        let said = format!("{long}\n{}", "line\n".repeat(9));
        let lines = sitting_lines("loveletter check", &said, 9);
        assert_eq!(lines[0], Line::Typed("loveletter check".to_owned()));
        assert_eq!(lines[1], Line::Answered("x".repeat(COLUMNS)));
        assert_eq!(lines[2], Line::Answered("xxx".to_owned()));
        assert_eq!(lines.len(), 1 + 9 + 1);
        assert_eq!(lines.last(), Some(&Line::More));
        // A short answer has no mark.
        assert_eq!(
            sitting_lines("loveletter version", "{}\n", 9),
            [
                Line::Typed("loveletter version".to_owned()),
                Line::Answered("{}".to_owned())
            ]
        );
    }

    #[test]
    fn the_terminal_picture_holds_every_line_as_text_that_xml_can_carry() {
        let svg = terminal_svg(&[
            Line::Typed("loveletter glyph show a".to_owned()),
            Line::Answered(r#"{"hint": "use <name> & try again"}"#.to_owned()),
            Line::More,
        ]);
        assert!(svg.starts_with("<svg "), "{svg}");
        assert!(svg.contains("loveletter glyph show a"), "{svg}");
        assert!(svg.contains("use &lt;name&gt; &amp; try again"), "{svg}");
        assert_eq!(svg.matches("<text ").count(), 3, "{svg}");
        assert!(svg.contains("aria-label="), "{svg}");
    }
}
