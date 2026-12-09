//! Hear when the person, the terminal or the system asks loveletter to
//! stop, so that loveletter can stop what it started and say what it saved.
//! And ask another program to stop in the same way.
//!
//! On Unix the requests are the signals SIGINT (Ctrl-C), SIGTERM and SIGHUP.
//! On Windows they are the console's events: Ctrl-C, Ctrl-Break, and the
//! closing of the console window, which also comes at sign-out and shutdown.
//!
//! [`watch`] notes the first request, and [`requested`] reports it. A second
//! request ends the program at once, in case the stop itself hangs.

use std::process::Child;
use std::sync::Once;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// What asked the program to stop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopRequest {
    /// The person pressed Ctrl-C.
    Interrupt,
    /// Another program asked: SIGTERM on Unix, Ctrl-Break on Windows.
    Terminate,
    /// The terminal closed: SIGHUP on Unix; on Windows the console window
    /// closed, or the person signed out or shut down.
    HangUp,
}

impl StopRequest {
    fn code(self) -> usize {
        match self {
            StopRequest::Interrupt => 1,
            StopRequest::Terminate => 2,
            StopRequest::HangUp => 3,
        }
    }

    fn from_code(code: usize) -> Option<StopRequest> {
        match code {
            1 => Some(StopRequest::Interrupt),
            2 => Some(StopRequest::Terminate),
            3 => Some(StopRequest::HangUp),
            _ => None,
        }
    }
}

/// The first request, as its [`StopRequest::code`]; 0 while none came.
static REQUEST: AtomicUsize = AtomicUsize::new(0);
/// Set by the first request, so that a second one ends the program at once.
static ASKED: AtomicBool = AtomicBool::new(false);
static WATCHING: Once = Once::new();

/// Start to note the requests to stop. A second call does nothing.
pub fn watch() {
    WATCHING.call_once(platform::watch);
}

/// The first request to stop since [`watch`], if one came.
pub fn requested() -> Option<StopRequest> {
    StopRequest::from_code(REQUEST.load(Ordering::SeqCst))
}

/// Ask `child` to stop, as a terminal or a service manager would. Returns
/// `false` where the platform offers no such request. On Windows a program
/// without a console of its own cannot ask another one to stop, so the
/// caller ends it instead: a loveletter that ends also ends the readers
/// that it started (see [`crate::tree`]).
pub fn ask(child: &Child) -> bool {
    platform::ask(child)
}

#[cfg(unix)]
mod platform {
    use super::{ASKED, REQUEST, StopRequest};
    use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
    use std::process::Child;

    pub(super) fn watch() {
        for (signal, request) in [
            (SIGINT, StopRequest::Interrupt),
            (SIGTERM, StopRequest::Terminate),
            (SIGHUP, StopRequest::HangUp),
        ] {
            // The order matters: the exit runs only on a second signal.
            let _ = signal_hook::flag::register_conditional_shutdown(signal, 128 + signal, &ASKED);
            let _ = signal_hook::flag::register_usize(signal, &REQUEST, request.code());
            let _ = signal_hook::flag::register(signal, &ASKED);
        }
    }

    pub(super) fn ask(child: &Child) -> bool {
        use rustix::process::{Pid, Signal, kill_process};
        kill_process(Pid::from_child(child), Signal::TERM).is_ok()
    }
}

#[cfg(windows)]
mod platform {
    use super::{ASKED, REQUEST, StopRequest};
    use std::process::Child;
    use std::sync::atomic::Ordering;
    use windows_sys::Win32::Foundation::{FALSE, TRUE};
    use windows_sys::Win32::System::Console::{
        CTRL_BREAK_EVENT, CTRL_C_EVENT, SetConsoleCtrlHandler,
    };
    use windows_sys::core::BOOL;

    /// Note the console's event. Windows calls this on a thread of its own.
    /// Returning `FALSE` hands the event to the next handler, the system's,
    /// which ends the program: that is what a second request does.
    extern "system" fn heard(event: u32) -> BOOL {
        let request = match event {
            CTRL_C_EVENT => StopRequest::Interrupt,
            CTRL_BREAK_EVENT => StopRequest::Terminate,
            _ => StopRequest::HangUp,
        };
        if ASKED.swap(true, Ordering::SeqCst) {
            return FALSE;
        }
        let _ = REQUEST.compare_exchange(0, request.code(), Ordering::SeqCst, Ordering::SeqCst);
        TRUE
    }

    pub(super) fn watch() {
        let handler: unsafe extern "system" fn(u32) -> BOOL = heard;
        // SAFETY: `heard` has the signature that Windows calls, touches only
        // atomics, and lives as long as the program.
        unsafe { SetConsoleCtrlHandler(Some(handler), TRUE) };
    }

    pub(super) fn ask(_child: &Child) -> bool {
        false
    }
}

// Why not the CLI or the UI: the apps ask the CLI to stop only when the
// CLI outlives its patience, and no reply says how it ended. Here the test
// reads the exit status itself.
#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]
    use super::*;
    use std::process::Command;

    #[test]
    fn a_program_that_is_asked_stops_where_the_platform_can_ask() {
        let mut sleeper = if cfg!(windows) {
            Command::new("powershell")
                .args(["-NoProfile", "-Command", "Start-Sleep 60"])
                .spawn()
        } else {
            Command::new("sleep").arg("60").spawn()
        }
        .expect("the sleeper starts");
        let asked = ask(&sleeper);
        assert_eq!(asked, cfg!(unix));
        if !asked {
            let _ = sleeper.kill();
        }
        let status = sleeper.wait().expect("the sleeper ends");
        assert!(!status.success(), "{status}");
    }
}
