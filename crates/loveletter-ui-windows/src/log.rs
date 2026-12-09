//! A log of what the app does at start and where it fails: a windowed
//! program has no console, so its words go to a file. The file is
//! `%LOCALAPPDATA%\Loveletter\loveletter-windows.log`, or the one that
//! `LOVELETTER_UI_LOG` names; a line is written when either exists. A
//! test run in the VM reads it to tell a crash from a slow start.

use std::io::Write;
use std::path::PathBuf;

fn path() -> Option<PathBuf> {
    if let Some(named) = std::env::var_os("LOVELETTER_UI_LOG") {
        return Some(PathBuf::from(named));
    }
    let local = std::env::var_os("LOCALAPPDATA")?;
    Some(
        PathBuf::from(local)
            .join("Loveletter")
            .join("loveletter-windows.log"),
    )
}

/// Add `text` as a line of the log, with the time since the process
/// started.
pub fn line(text: &str) {
    static STARTED: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    let since = STARTED.get_or_init(std::time::Instant::now).elapsed();
    let Some(path) = path() else {
        return;
    };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        let _ = writeln!(file, "{:8.3}s {text}", since.as_secs_f64());
    }
}
