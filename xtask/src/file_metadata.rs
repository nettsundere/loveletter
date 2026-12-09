//! What xtask asks of a file that Unix and Windows answer in different ways:
//! the room that it takes, its other names, when it last changed, and
//! whether a person can run it. Each function has a Unix body and a Windows
//! body. Rust gives no stable way to read a file's names or blocks on
//! Windows, so there the answers are close, not exact: a prune then reports
//! a little more room than it frees.

use std::fs;
use std::io;
use std::path::Path;
use std::time::SystemTime;

/// The room that a file or a folder takes on the disk: its blocks on Unix,
/// its length on Windows.
pub fn disk_bytes(meta: &fs::Metadata) -> u64 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        meta.blocks() * 512
    }
    #[cfg(not(unix))]
    {
        if meta.is_dir() { 0 } else { meta.len() }
    }
}

/// For a file with more than one name (a hard link), the key that its names
/// share and how many names it has. `None` for a file with one name, and on
/// Windows, where every name counts as a file of its own.
pub fn other_names(meta: &fs::Metadata) -> Option<((u64, u64), u64)> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        (meta.nlink() > 1).then(|| ((meta.dev(), meta.ino()), meta.nlink()))
    }
    #[cfg(not(unix))]
    {
        let _ = meta;
        None
    }
}

/// When the file was last written, linked or unlinked. On Unix this is the
/// change time that the system keeps on the file's inode, which no program
/// can set back. Windows gives Rust no such time, so the last write stands
/// in for it.
pub fn changed(meta: &fs::Metadata) -> SystemTime {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        use std::time::Duration;
        let seconds = u64::try_from(meta.ctime()).unwrap_or(0);
        let nanoseconds = u32::try_from(meta.ctime_nsec()).unwrap_or(0);
        SystemTime::UNIX_EPOCH + Duration::new(seconds, nanoseconds)
    }
    #[cfg(not(unix))]
    {
        meta.modified().unwrap_or(SystemTime::UNIX_EPOCH)
    }
}

/// Whether a person can run the file at `path`: on Unix a file with an
/// execute bit, on Windows a file whose name ends in `.exe`.
pub fn runnable(path: &Path, meta: &fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = path;
        meta.is_file() && meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        meta.is_file()
            && path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
    }
}

/// Let a person run the file at `path`, or not. On Windows the name decides
/// that, so nothing changes there.
pub fn set_runnable(path: &Path, runnable: bool) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = if runnable { 0o755 } else { 0o644 };
        fs::set_permissions(path, fs::Permissions::from_mode(mode))
    }
    #[cfg(not(unix))]
    {
        let _ = (path, runnable);
        Ok(())
    }
}

/// Make `link` a symbolic link to `target`. On Windows that takes the
/// developer mode or an administrator.
pub fn symlink(target: &Path, link: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link)
    }
    #[cfg(windows)]
    {
        std::os::windows::fs::symlink_file(target, link)
    }
}
