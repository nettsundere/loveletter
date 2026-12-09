//! The processes that run on this Mac, as the kernel lists them. The kernel
//! answers at once and starts no program. `ps` is a program, and under heavy
//! load it can fail to start or print nothing, which looks like a list with
//! no process in it. So the watchdog asks the kernel instead.
//!
//! The kernel gives the list and each process's name to any user. It keeps
//! the CPU time of another user's process to itself: only `ps`, which runs
//! as root, reads it. Apple's model compiler runs as root, so the watchdog
//! asks only whether it runs.

use std::ffi::c_int;

/// The ids of the processes whose name is `name`, or `None` when the kernel
/// gave no clear answer: it did not list the processes, or it refused the
/// name of one that still runs. The kernel's short record keeps the first
/// 15 bytes of a program's name (`ANECompilerService` is `ANECompilerServ`),
/// so only those bytes are compared. A process that has ended and waits for
/// its parent (a zombie) runs no more and is left out.
pub(crate) fn named(name: &str) -> Option<Vec<i32>> {
    // The record's 16 bytes end with a zero.
    let wanted = &name.as_bytes()[..name.len().min(libc::MAXCOMLEN - 1)];
    let mut found = Vec::new();
    for pid in all()? {
        let info = short_info(pid)?;
        let Some(info) = info else {
            continue;
        };
        let comm: Vec<u8> = info
            .pbsi_comm
            .iter()
            .take_while(|&&c| c != 0)
            .map(|&c| c.cast_unsigned())
            .collect();
        if comm == wanted && info.pbsi_status != libc::SZOMB {
            found.push(pid);
        }
    }
    Some(found)
}

/// Every process id on this Mac, or `None` when the kernel did not list
/// them all.
fn all() -> Option<Vec<i32>> {
    // SAFETY: an empty buffer asks only how many processes there are; the
    // kernel writes nothing.
    let count = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
    let count = usize::try_from(count).ok().filter(|&n| n > 0)?;
    // Room for the processes that start between the two questions.
    let mut pids: Vec<libc::pid_t> = vec![0; count + 64];
    let bytes = c_int::try_from(std::mem::size_of_val(pids.as_slice())).ok()?;
    // SAFETY: `pids` holds `bytes` bytes, and the kernel writes at most that
    // many, as whole process ids.
    let listed = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), bytes) };
    let listed = usize::try_from(listed).ok().filter(|&n| n > 0)?;
    // A full buffer may have left processes out.
    if listed >= pids.len() {
        return None;
    }
    pids.truncate(listed);
    pids.retain(|&pid| pid > 0);
    Some(pids)
}

/// The kernel's short record of the process `pid`: `Some(None)` when the
/// process has ended, and `None` when the kernel refused to say.
fn short_info(pid: i32) -> Option<Option<libc::proc_bsdshortinfo>> {
    // SAFETY: the record holds only numbers and arrays of bytes, for which
    // all zeros is a valid value.
    let mut info: libc::proc_bsdshortinfo = unsafe { std::mem::zeroed() };
    let size = c_int::try_from(std::mem::size_of_val(&info)).ok()?;
    // SAFETY: the kernel writes at most `size` bytes into `info`, a record
    // of exactly that size.
    let written = unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDT_SHORTBSDINFO,
            0,
            (&raw mut info).cast(),
            size,
        )
    };
    if written == size {
        return Some(Some(info));
    }
    match std::io::Error::last_os_error().raw_os_error() {
        Some(libc::ESRCH) => Some(None),
        _ => None,
    }
}

// Why not the CLI or the UI: Apple's model compiler runs only while Vision
// compiles its text model, which takes minutes and must not be cut short, so
// no CLI test can make it run on demand. These tests point the same kernel
// question at processes that the test itself starts and knows.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// The name that the kernel keeps for this test's own program.
    fn own_name() -> String {
        let exe = std::env::current_exe().unwrap();
        exe.file_name().unwrap().to_string_lossy().into_owned()
    }

    #[test]
    fn the_kernel_lists_this_process_by_its_name() {
        let found = named(&own_name()).unwrap();
        let me = i32::try_from(std::process::id()).unwrap();
        assert!(found.contains(&me), "{found:?} lacks {me}");
    }

    #[test]
    fn a_name_that_no_process_has_finds_none() {
        assert_eq!(named("no-such-program-here"), Some(Vec::new()));
    }

    #[test]
    fn a_process_that_ended_is_not_listed() {
        let mut child = std::process::Command::new("/bin/sleep")
            .arg("30")
            .spawn()
            .unwrap();
        let pid = i32::try_from(child.id()).unwrap();
        assert!(named("sleep").unwrap().contains(&pid));
        child.kill().unwrap();
        // Not reaped yet, the process stays a zombie, which runs no more.
        let start = std::time::Instant::now();
        while named("sleep").unwrap().contains(&pid) {
            assert!(
                start.elapsed() < std::time::Duration::from_secs(10),
                "the zombie {pid} is still listed"
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        child.wait().unwrap();
        assert!(!named("sleep").unwrap().contains(&pid));
    }
}
