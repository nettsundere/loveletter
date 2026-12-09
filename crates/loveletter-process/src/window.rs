//! Start a console program without a window of its own.
//!
//! On Windows, a windowed program (the app) has no console. A console
//! program that it starts (the CLI, the letter reader) then gets a new
//! console window, which shows and can take the keyboard from the app: on
//! 2026-11-17 the letter reader's window stood in front of the app in the
//! middle of a scenario. Every program that loveletter starts writes to
//! pipes, so none of them needs that window. On Unix there is no such
//! window, and nothing changes.

use std::process::Command;

/// The Windows flag that starts a console program without a console window.
#[cfg(windows)]
pub(crate) const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Let `command` start without a console window of its own. Call it before
/// any other creation flag is set: on Windows the flags are replaced, not
/// added.
pub fn without_a_window(command: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}
