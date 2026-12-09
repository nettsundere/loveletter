//! Whether Docker's engine still lives under a container that has gone
//! quiet.
//!
//! A container may print nothing for an hour, because one test takes that
//! long. A container whose engine is gone prints nothing either, and
//! `docker run` then waits without end. On 2026-11-25 a coverage run stood
//! so for 15 minutes: every call to Docker returned "500 Internal Server
//! Error", and `docker info` printed an empty server version (item 505).
//!
//! So the run asks the engine itself, and only while the container is quiet.
//! An engine that lives answers `docker info` with its version, however long
//! the test takes. The engine counts as lost after two refusals in a row, or
//! after four questions in a row that brought no version.

use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime};

/// How long the engine has for one answer.
pub const ANSWER_LIMIT: Duration = Duration::from_secs(10);

/// How long the run waits after a question without a version before it asks
/// again.
pub const ASK_AGAIN_AFTER: Duration = Duration::from_secs(10);

/// How long a container must be quiet before the run asks the engine.
pub const QUIET_BEFORE_ASKING: Duration = Duration::from_secs(60);

/// What the engine said to one `docker info`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// It printed its version.
    Lives,
    /// The command ended and printed no version: the engine refused.
    Refused,
    /// The command did not end within [`ANSWER_LIMIT`]. A Mac under an
    /// honest load can be that slow, so this weighs less than a refusal.
    Silent,
}

/// Read what `docker info --format '{{.ServerVersion}}'` did. `ended` is
/// whether the command succeeded and what it printed, or `None` when it did
/// not end in time. An engine that is gone prints an empty line where the
/// version belongs, and the error goes to the other stream.
pub fn answer(ended: Option<(bool, &str)>) -> Answer {
    match ended {
        None => Answer::Silent,
        Some((true, printed)) if is_a_version(printed) => Answer::Lives,
        Some(_) => Answer::Refused,
    }
}

/// Whether `printed` holds a version such as `28.5.1`: its first word
/// starts with a digit. An error text that reached this stream does not.
fn is_a_version(printed: &str) -> bool {
    printed
        .split_whitespace()
        .next()
        .is_some_and(|word| word.starts_with(|c: char| c.is_ascii_digit()))
}

/// Whether the engine is lost, from the answers since it last lived, oldest
/// first. Two refusals in a row say so. A question that got no answer in
/// time says less: the Mac may only be busy. So four questions in a row
/// without a version are needed when some of them were silent.
pub fn is_lost(answers: &[Answer]) -> bool {
    let without_a_version = answers
        .iter()
        .rev()
        .take_while(|a| **a != Answer::Lives)
        .count();
    let refused_twice = answers.len() >= 2
        && answers[answers.len() - 2..]
            .iter()
            .all(|a| *a == Answer::Refused);
    refused_twice || without_a_version >= 4
}

/// Ask the engine once.
pub fn ask() -> Answer {
    let mut info = Command::new("docker");
    info.args(["info", "--format", "{{.ServerVersion}}"]);
    let ended = printed_within(&mut info, ANSWER_LIMIT);
    answer(ended.as_ref().map(|(ok, printed)| (*ok, printed.as_str())))
}

/// Run `command` for at most `limit`, and give whether it succeeded and what
/// it printed on its standard output. `None` when it could not start or did
/// not end in time; one that still runs at the limit is stopped. The
/// commands asked this way print a line or two, which the pipe holds until
/// the command has ended.
pub fn printed_within(command: &mut Command, limit: Duration) -> Option<(bool, String)> {
    use std::io::Read;
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let started = Instant::now();
    let status = loop {
        if let Ok(Some(status)) = child.try_wait() {
            break status;
        }
        if started.elapsed() >= limit {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let mut printed = String::new();
    if let Some(mut out) = child.stdout.take() {
        let _ = out.read_to_string(&mut printed);
    }
    Some((status.success(), printed))
}

/// The time of day in hours and minutes, as `date` prints it.
pub fn time_of_day() -> String {
    Command::new("date")
        .arg("+%H:%M")
        .output()
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
        .unwrap_or_default()
}

/// The layers among `chosen` that have no slice from this run: the newest
/// file in a layer's folder of slices is older than the run's start, or the
/// folder holds none. `newest` gives that time for a layer.
pub fn without_a_slice(
    chosen: &[String],
    since: SystemTime,
    newest: impl Fn(&str) -> Option<SystemTime>,
) -> Vec<String> {
    chosen
        .iter()
        .filter(|layer| newest(layer).is_none_or(|at| at < since))
        .cloned()
        .collect()
}

/// The time of the newest file in `dir` and the folders below it.
pub fn newest_file(dir: &std::path::Path) -> Option<SystemTime> {
    let mut newest = None;
    for entry in std::fs::read_dir(dir).ok()?.flatten() {
        let path = entry.path();
        let at = if path.is_dir() {
            newest_file(&path)
        } else {
            entry.metadata().and_then(|m| m.modified()).ok()
        };
        newest = newest.max(at);
    }
    newest
}

/// What the run says when the engine is lost: when, which layers have no
/// slice from this run, and the next step. `without` is `None` for a
/// command of the person's own, which leaves no slices.
pub fn lost_message(at: &str, without: Option<&[String]>, again: &str) -> String {
    let slices = match without {
        None => "the command in the container did not end".to_owned(),
        Some([]) => "the layers that ended kept their slices, and the layer that ran may lack some"
            .to_owned(),
        Some([one]) => format!("the Linux {one} layer has no slice from this run"),
        Some(many) => format!(
            "the Linux {} layers have no slice from this run",
            in_words(many)
        ),
    };
    format!("Docker stopped answering at {at}; {slices}; restart Docker, then `{again}`")
}

/// `cli`, `cli and crate`, `ui, cli and crate`.
fn in_words(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

/// The command that runs `platform`'s part again, from the arguments that
/// this xtask got. A coverage run measures the one platform alone; any
/// other command is the person's own, as they typed it.
pub fn run_again(args: &[String], platform: &str) -> String {
    if args.first().is_some_and(|command| command == "coverage") {
        return format!("cargo xtask coverage --platform {platform}");
    }
    let mut command = "cargo xtask".to_owned();
    for arg in args {
        command.push(' ');
        if arg.contains(char::is_whitespace) {
            command.push_str(&format!("\"{arg}\""));
        } else {
            command.push_str(arg);
        }
    }
    command
}

/// The command that runs `platform`'s part of this run again.
pub fn run_this_again(platform: &str) -> String {
    let args: Vec<String> = std::env::args().skip(1).collect();
    run_again(&args, platform)
}

// Why not the CLI or the UI: no command or window runs xtask, and a test of
// the whole command would need a Docker engine that dies on demand. These
// functions decide from the text that Docker printed.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_engine_that_prints_its_version_lives() {
        assert_eq!(answer(Some((true, "28.5.1\n"))), Answer::Lives);
    }

    #[test]
    fn the_empty_version_of_2026_11_25_is_a_refusal() {
        // `docker info --format '{{.ServerVersion}}'` printed an empty line
        // and failed; the 500 went to the standard error.
        assert_eq!(answer(Some((false, "\n"))), Answer::Refused);
        assert_eq!(answer(Some((false, ""))), Answer::Refused);
        // An older client ends well and still prints no version.
        assert_eq!(answer(Some((true, "\n"))), Answer::Refused);
        // An error text on the standard output is no version.
        let error = "request returned 500 Internal Server Error for API route and version http://%2FUsers%2Fme%2F.docker%2Frun%2Fdocker.sock/v1.51/info, check if the server supports the requested API version\n";
        assert_eq!(answer(Some((true, error))), Answer::Refused);
        assert_eq!(answer(Some((false, error))), Answer::Refused);
    }

    #[test]
    fn a_command_that_did_not_end_in_time_is_silent_not_refused() {
        assert_eq!(answer(None), Answer::Silent);
    }

    #[test]
    fn two_refusals_in_a_row_lose_the_engine_and_one_does_not() {
        use Answer::{Lives, Refused, Silent};
        assert!(!is_lost(&[]));
        assert!(!is_lost(&[Refused]));
        assert!(is_lost(&[Refused, Refused]));
        assert!(!is_lost(&[Refused, Lives]));
        assert!(!is_lost(&[Refused, Lives, Refused]));
        // A slow answer under load is not a refusal: two of them, or one
        // beside a refusal, do not end a layer.
        assert!(!is_lost(&[Silent, Silent]));
        assert!(!is_lost(&[Refused, Silent]));
        assert!(!is_lost(&[Silent, Refused, Silent]));
        // Four questions in a row without a version do.
        assert!(is_lost(&[Silent, Silent, Silent, Silent]));
        assert!(is_lost(&[Silent, Refused, Silent, Silent]));
        assert!(!is_lost(&[Silent, Silent, Lives, Silent, Silent, Silent]));
    }

    #[test]
    fn the_message_names_the_time_the_layer_and_the_next_step() {
        assert_eq!(
            lost_message(
                "03:02",
                Some(&["crate".to_owned()]),
                "cargo xtask coverage --platform linux"
            ),
            "Docker stopped answering at 03:02; the Linux crate layer has no slice from this run; restart Docker, then `cargo xtask coverage --platform linux`"
        );
        let two = lost_message(
            "03:02",
            Some(&["cli".to_owned(), "crate".to_owned()]),
            "cargo xtask linux",
        );
        assert!(
            two.contains("the Linux cli and crate layers have no slice from this run"),
            "{two}"
        );
        let none = lost_message("03:02", Some(&[]), "cargo xtask linux");
        assert!(none.contains("the layer that ran may lack some"), "{none}");
        assert_eq!(
            lost_message("03:02", None, "cargo xtask linux --run \"cargo test\""),
            "Docker stopped answering at 03:02; the command in the container did not end; restart Docker, then `cargo xtask linux --run \"cargo test\"`"
        );
    }

    #[test]
    fn a_layer_has_a_slice_only_when_a_file_is_newer_than_the_run() {
        let start = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000);
        let chosen = ["ui", "cli", "crate"].map(str::to_owned);
        let newest = |layer: &str| match layer {
            "ui" => Some(start + Duration::from_secs(600)),
            "cli" => Some(start - Duration::from_secs(86_400)),
            _ => None,
        };
        assert_eq!(without_a_slice(&chosen, start, newest), ["cli", "crate"]);
    }

    #[test]
    fn a_coverage_run_is_run_again_for_the_one_platform() {
        let args = |words: &[&str]| words.iter().map(|w| (*w).to_owned()).collect::<Vec<_>>();
        assert_eq!(
            run_again(&args(&["coverage"]), "linux"),
            "cargo xtask coverage --platform linux"
        );
        assert_eq!(
            run_again(&args(&["coverage", "--force"]), "windows"),
            "cargo xtask coverage --platform windows"
        );
        assert_eq!(
            run_again(&args(&["linux", "metrics"]), "linux"),
            "cargo xtask linux metrics"
        );
        assert_eq!(
            run_again(&args(&["ui-windows", "--run", "cargo test"]), "windows"),
            "cargo xtask ui-windows --run \"cargo test\""
        );
    }
}
