//! Run a command line that a person or an agent wrote, through the
//! platform's own shell, so that the line works as it does in that
//! platform's terminal.
//!
//! On Unix the line runs through `sh -c`, and it names a variable as
//! `$NAME`. On Windows it runs through `cmd /D /S /C` (the program that
//! `%ComSpec%` names), and it names a variable as `%NAME%`. `cmd` finds a
//! program by the extensions in `%PATHEXT%`. So a `.cmd` or `.bat` file, as
//! npm installs for a command-line tool, runs as it does at the prompt.

use std::process::Command;

/// How the help names the shell: `sh -c` or `cmd /C`.
pub const NAME: &str = if cfg!(windows) { "cmd /C" } else { "sh -c" };

/// A command that runs `line` through the platform's shell.
pub fn command(line: &str) -> Command {
    #[cfg(unix)]
    {
        let mut command = Command::new("sh");
        command.arg("-c").arg(line);
        command
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let shell = std::env::var_os("ComSpec")
            .filter(|shell| !shell.is_empty())
            .unwrap_or_else(|| "cmd.exe".into());
        let mut command = Command::new(shell);
        // /D skips the AutoRun commands that the registry may hold. /S with
        // quotes around the line hands the line to the shell as written.
        command.raw_arg(format!("/D /S /C \"{line}\""));
        command
    }
}

/// How a command line names the environment variable `name`: `$NAME` on
/// Unix, `%NAME%` on Windows.
pub fn variable(name: &str) -> String {
    if cfg!(windows) {
        format!("%{name}%")
    } else {
        format!("${name}")
    }
}

// Why not the CLI or the UI: the CLI's tests of `font reading read` write
// their readers as Unix shell scripts, so on Windows only this test runs a
// line through the shell.
#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]
    use super::*;

    #[test]
    fn a_line_reads_the_variables_that_it_is_given() {
        let line = format!("echo {} and more", variable("LOVELETTER_SHELL_TEST"));
        let out = command(&line)
            .env("LOVELETTER_SHELL_TEST", "the sheet")
            .output()
            .expect("the shell runs");
        assert!(out.status.success(), "{out:?}");
        let said = String::from_utf8_lossy(&out.stdout);
        assert_eq!(said.trim(), "the sheet and more", "{said}");
    }
}
