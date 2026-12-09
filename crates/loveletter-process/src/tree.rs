//! Start a command so that one call stops the command and everything that
//! it started, at any depth.
//!
//! On Unix, the command leads a process group of its own, so one signal to
//! the group reaches the whole tree. A process that left the group on
//! purpose (a daemon, through `setsid`) stays.
//!
//! On Windows, the command runs in a job object of its own, so ending the
//! job ends every process in it. Windows also ends the job when its last
//! handle closes. That happens when the [`Tree`] is dropped, and when
//! loveletter itself ends, however it ends. A process that broke away from
//! the job on purpose (`CREATE_BREAKAWAY_FROM_JOB`) stays.

use std::io;
use std::process::{Child, Command};

/// A command that [`spawn`] started, with everything that it starts.
#[derive(Debug)]
pub struct Tree {
    child: Child,
    #[cfg(windows)]
    job: windows::Job,
}

/// Start `command` as the root of a tree that [`Tree::stop`] stops whole.
///
/// On Windows this sets the command's creation flags, so it replaces any
/// flags that the caller set.
pub fn spawn(command: &mut Command) -> io::Result<Tree> {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let child = command.process_group(0).spawn()?;
        Ok(Tree { child })
    }
    #[cfg(windows)]
    {
        let (child, job) = windows::spawn(command)?;
        Ok(Tree { child, job })
    }
}

impl Tree {
    /// The command's own process: its pipes and its exit status.
    pub fn child(&mut self) -> &mut Child {
        &mut self.child
    }

    /// Stop the command and everything that it started, then wait for the
    /// command to end.
    pub fn stop(&mut self) {
        #[cfg(unix)]
        {
            use rustix::process::{Pid, Signal, kill_process_group};
            let _ = kill_process_group(Pid::from_child(&self.child), Signal::KILL);
        }
        #[cfg(windows)]
        self.job.end();
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(windows)]
mod windows {
    use std::io;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::os::windows::process::CommandExt;
    use std::process::{Child, Command};

    use windows_sys::Win32::Foundation::{FALSE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
    };
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_BREAKAWAY_OK,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JobObjectExtendedLimitInformation, SetInformationJobObject, TerminateJobObject,
    };
    use windows_sys::Win32::System::Threading::{
        CREATE_NEW_PROCESS_GROUP, CREATE_SUSPENDED, OpenThread, ResumeThread, THREAD_SUSPEND_RESUME,
    };

    /// A job object that ends every process in it when its last handle
    /// closes.
    #[derive(Debug)]
    pub(super) struct Job(OwnedHandle);

    /// Start `command` suspended, put it in a job of its own, and only then
    /// let it run. So the command cannot start a process before it is in
    /// the job. A process group of its own keeps the console's Ctrl-C from
    /// reaching it: loveletter decides when its commands stop.
    pub(super) fn spawn(command: &mut Command) -> io::Result<(Child, Job)> {
        let job = Job::new()?;
        command.creation_flags(
            CREATE_SUSPENDED | CREATE_NEW_PROCESS_GROUP | crate::window::CREATE_NO_WINDOW,
        );
        let mut child = command.spawn()?;
        if let Err(e) = job.take(&child).and_then(|()| resume(child.id())) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(e);
        }
        Ok((child, job))
    }

    impl Job {
        fn new() -> io::Result<Job> {
            // SAFETY: both arguments may be null: the job gets the default
            // security and no name.
            let raw = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
            if raw.is_null() {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: `raw` is the open handle that CreateJobObjectW just
            // returned, and nothing else owns it.
            let job = Job(unsafe { OwnedHandle::from_raw_handle(raw) });
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags =
                JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_BREAKAWAY_OK;
            let length = u32::try_from(size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>())
                .map_err(io::Error::other)?;
            // SAFETY: the job's handle is open, and the pointer and the
            // length describe `limits`, which lives through the call.
            let set = unsafe {
                SetInformationJobObject(
                    job.0.as_raw_handle(),
                    JobObjectExtendedLimitInformation,
                    (&raw const limits).cast(),
                    length,
                )
            };
            if set == FALSE {
                return Err(io::Error::last_os_error());
            }
            Ok(job)
        }

        /// Put `child` in the job.
        fn take(&self, child: &Child) -> io::Result<()> {
            // SAFETY: both handles are open: `self` owns the job's, and
            // `child`, which outlives the call, owns the process's.
            let taken =
                unsafe { AssignProcessToJobObject(self.0.as_raw_handle(), child.as_raw_handle()) };
            if taken == FALSE {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        }

        /// End every process in the job.
        pub(super) fn end(&self) {
            // SAFETY: the job's handle is open. Ending a job that holds no
            // process does nothing.
            unsafe { TerminateJobObject(self.0.as_raw_handle(), 1) };
        }
    }

    /// Resume the threads of the suspended process `pid`. A process that
    /// starts suspended has one thread, and the system's list of threads
    /// finds it.
    fn resume(pid: u32) -> io::Result<()> {
        // SAFETY: the flag asks for a list of every thread in the system;
        // the process id is not read for that list.
        let raw = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
        if raw == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `raw` is the open handle that CreateToolhelp32Snapshot
        // just returned, and nothing else owns it.
        let list = unsafe { OwnedHandle::from_raw_handle(raw) };
        let mut entry = THREADENTRY32 {
            dwSize: u32::try_from(size_of::<THREADENTRY32>()).map_err(io::Error::other)?,
            ..THREADENTRY32::default()
        };
        let mut resumed = 0;
        // SAFETY: the list's handle is open, and `entry` is a THREADENTRY32
        // whose size field is set, as the call requires.
        let mut more = unsafe { Thread32First(list.as_raw_handle(), &raw mut entry) } != FALSE;
        while more {
            if entry.th32OwnerProcessID == pid {
                // SAFETY: OpenThread accepts any thread id, and returns null
                // when the thread is gone or may not be opened.
                let thread =
                    unsafe { OpenThread(THREAD_SUSPEND_RESUME, FALSE, entry.th32ThreadID) };
                if !thread.is_null() {
                    // SAFETY: `thread` is the open handle that OpenThread
                    // just returned, and nothing else owns it.
                    let thread = unsafe { OwnedHandle::from_raw_handle(thread) };
                    // SAFETY: the thread's handle is open with the right to
                    // resume it.
                    if unsafe { ResumeThread(thread.as_raw_handle()) } != u32::MAX {
                        resumed += 1;
                    }
                }
            }
            // SAFETY: as for Thread32First.
            more = unsafe { Thread32Next(list.as_raw_handle(), &raw mut entry) } != FALSE;
        }
        if resumed == 0 {
            return Err(io::Error::other(
                "the command was started, but Windows did not let it run",
            ));
        }
        Ok(())
    }
}

// Why not the CLI or the UI: the CLI reaches this module only through a
// reader that it stops, and its reply cannot say whether the reader's own
// child lived on. Here the test asks the system directly.
#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]
    use super::*;
    use std::time::{Duration, Instant};

    /// Whether a process with this id still runs.
    #[cfg(unix)]
    fn running(pid: u32) -> bool {
        let Some(pid) = rustix::process::Pid::from_raw(pid as i32) else {
            return false;
        };
        rustix::process::test_kill_process(pid).is_ok()
    }

    #[cfg(windows)]
    fn running(pid: u32) -> bool {
        let out = Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"])
            .output()
            .expect("tasklist runs");
        String::from_utf8_lossy(&out.stdout).contains(&format!("\"{pid}\""))
    }

    /// A command line that starts a grandchild that sleeps, prints the
    /// grandchild's process id, and then sleeps itself.
    fn parent_of_a_sleeper() -> Command {
        #[cfg(unix)]
        {
            let mut command = Command::new("sh");
            command.args(["-c", "sleep 60 & echo $!; sleep 60"]);
            command
        }
        #[cfg(windows)]
        {
            // .NET starts the grandchild with CreateProcess, so it is born
            // in the job, as a reader's own children are.
            let mut command = Command::new("powershell");
            command.args([
                "-NoProfile",
                "-Command",
                "$i = New-Object System.Diagnostics.ProcessStartInfo 'powershell.exe', '-NoProfile -Command Start-Sleep 60'; $i.UseShellExecute = $false; $p = [System.Diagnostics.Process]::Start($i); $p.Id; Start-Sleep 60",
            ]);
            command
        }
    }

    #[test]
    fn stop_ends_the_command_and_what_it_started() {
        use std::io::{BufRead, BufReader};
        let mut command = parent_of_a_sleeper();
        command.stdout(std::process::Stdio::piped());
        let mut tree = spawn(&mut command).expect("the command starts");
        let mut line = String::new();
        let stdout = tree.child().stdout.take().expect("the output is piped");
        BufReader::new(stdout)
            .read_line(&mut line)
            .expect("the command prints the grandchild's id");
        let grandchild: u32 = line.trim().parse().expect("a process id");
        assert!(running(grandchild), "the grandchild {grandchild} runs");
        tree.stop();
        let waited = Instant::now();
        while running(grandchild) && waited.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(
            !running(grandchild),
            "the grandchild {grandchild} still runs"
        );
    }
}
