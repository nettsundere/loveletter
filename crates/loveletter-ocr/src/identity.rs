//! The reader's code-signing identifier, which Apple Vision keys its
//! compiled text model on.
//!
//! Vision compiles its text model for this Mac's Neural Engine once for
//! every code-signing identifier that it has not seen. The compile takes
//! half a minute on an idle Mac and minutes on a busy one. The linker gives
//! a program the identifier of its file name, and cargo names the reader's
//! file `loveletter_ocr-<hash>`, where the hash follows the dependencies,
//! the profile and the flags of the build. So every new build of the reader
//! (a branch with another Cargo.lock, an instrumented test build, a new
//! toolchain) made Vision compile the model again: about 50 compiles in 40
//! minutes under parallel workers on 2026-11-08.
//!
//! So the reader gives itself one fixed identifier, [`IDENTIFIER`], the
//! first time a build of it runs: it signs its own file again with
//! `codesign` and starts itself over from the signed file. Cargo's name for
//! the file stays, so builds still stand apart on disk; only the name that
//! Vision keys on is fixed. The reader does this itself, not whoever built
//! or started it, because every reader passes through here whoever started
//! it: the CLI, the apps, xtask, a test, a person at the terminal.
//!
//! `codesign` writes the signed file beside the old one and renames it into
//! place. So a reader that is running keeps the file that it started from,
//! and a reader that starts meanwhile gets the old file or the new one,
//! never a half-written one. Cargo links `target/debug/loveletter-ocr` again
//! from its copy in `deps/` at every build, with cargo's identifier, so the
//! first reader after a build signs it again (about 70 ms).
//!
//! A reader inside an app leaves its file alone: the app's seal covers it,
//! and `cargo xtask bundle-macos` gives it the identifier before sealing.

use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::Command;

/// The identifier that every build of the reader carries.
pub(crate) const IDENTIFIER: &str = "loveletter-ocr";

/// Set on the reader that was started over from the signed file, so that a
/// signing that did not take leads to no second attempt.
const STARTED_OVER: &str = "LOVELETTER_OCR_SIGNED";

/// Give this reader's file the fixed identifier when it carries another
/// one, and start the reader over from the signed file. Returns only when
/// the reader goes on as it is: it carries the identifier already, it is
/// inside an app, `codesign` could not tell or could not sign (said on
/// stderr), or it was started over already.
pub(crate) fn take_fixed_identifier() {
    if std::env::var_os(STARTED_OVER).is_some() {
        return;
    }
    if objc2_foundation::NSBundle::mainBundle()
        .bundleIdentifier()
        .is_some()
    {
        return;
    }
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    if identifier_of(&exe).is_none_or(|id| id == IDENTIFIER) {
        return;
    }
    // One signing of a file at a time: a second reader of the same build
    // that starts meanwhile waits here, then finds the file signed.
    let file = std::fs::File::open(&exe).ok();
    if let Some(file) = &file {
        let _ = file.lock();
    }
    if identifier_of(&exe) != Some(IDENTIFIER.to_owned())
        && let Err(why) = sign(&exe)
    {
        eprintln!(
            "the reader could not take its fixed signing identifier ({why}), so Apple Vision may \
             prepare its text model again for this build of it"
        );
        return;
    }
    drop(file);
    let error = Command::new(&exe)
        .args(std::env::args_os().skip(1))
        .env(STARTED_OVER, "1")
        .exec();
    eprintln!(
        "the reader could not start over from its signed file ({error}), so Apple Vision may \
         prepare its text model again for this build of it"
    );
}

/// The code-signing identifier of the program at `exe`, as `codesign`
/// reports it, or `None` when it cannot say.
fn identifier_of(exe: &Path) -> Option<String> {
    let out = Command::new("codesign")
        .args(["--display", "--verbose=1"])
        .arg(exe)
        .output()
        .ok()?;
    identifier_in(&String::from_utf8_lossy(&out.stderr))
}

/// The `Identifier=` line of what `codesign --display --verbose` prints.
fn identifier_in(report: &str) -> Option<String> {
    report
        .lines()
        .find_map(|line| line.strip_prefix("Identifier="))
        .map(str::to_owned)
}

/// Sign the program at `exe` again, ad hoc, with [`IDENTIFIER`].
fn sign(exe: &Path) -> Result<(), String> {
    let out = Command::new("codesign")
        .args(["--force", "--sign", "-", "--identifier", IDENTIFIER])
        .arg(exe)
        .output()
        .map_err(|e| format!("codesign could not run: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_owned())
    }
}

// Why not the CLI or the UI: the identifier is on the reader's own file, which the CLI and the
// apps never look at. The reader's test file checks the file; this checks the one line read off
// `codesign`, whose output a test cannot shape.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_identifier_line_is_read_and_the_team_line_is_not() {
        let report = "Executable=/tmp/loveletter-ocr\nIdentifier=loveletter_ocr-7abeec87207224f0\n\
                      Format=Mach-O thin (arm64)\nSignature=adhoc\nTeamIdentifier=not set\n";
        assert_eq!(
            identifier_in(report).as_deref(),
            Some("loveletter_ocr-7abeec87207224f0")
        );
        assert_eq!(identifier_in("TeamIdentifier=not set\n"), None);
        assert_eq!(identifier_in(""), None);
    }
}
