//! Work that a command keeps beside a font's history (in its `.loveletter`
//! folder), so that the next run can skip it: a rebuild's replay, the pen
//! advice's readings. What is kept is only a shortcut. Each piece is stored
//! under a key that names everything it was made from, this build among
//! them, and a run uses it only when the key matches. A file that cannot be
//! read or written is no reason to fail a command.

use std::path::Path;

/// This build: the program file that runs, by its size and the time that it
/// was last written. A build that changes what a kept piece would hold is a
/// new file. `None` when the file cannot be read.
pub(crate) fn this_build() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    let meta = std::fs::metadata(exe).ok()?;
    let written = meta
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?;
    Some(format!(
        "{} {} {}",
        crate::VERSION,
        meta.len(),
        written.as_nanos()
    ))
}

/// A stamp of `bytes`: their FNV-1a hash, as `Font::content_stamp` makes it.
pub(crate) fn stamp(bytes: &[u8]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    crate::join_marks::fnv(&mut hash, bytes);
    format!("{hash:016x}")
}

/// Write `bytes` to `path`, in place of what it held. They go to a file of
/// their own first, which is then renamed into place. Another process that
/// reads `path` meanwhile sees the old file or the new one, whole.
pub(crate) fn write_whole(path: &Path, bytes: &[u8]) {
    let Some(dir) = path.parent() else {
        return;
    };
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return;
    };
    let aside = dir.join(format!(".{name}.{}", std::process::id()));
    if std::fs::write(&aside, bytes).is_err() || std::fs::rename(&aside, path).is_err() {
        let _ = std::fs::remove_file(&aside);
    }
}
