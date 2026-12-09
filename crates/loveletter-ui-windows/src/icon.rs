//! The app's icon: the sealed envelope, in the window's title bar, on the
//! taskbar and in the task switcher.
//!
//! The program file carries the icon as a resource when it was built with a
//! resource compiler at hand (`build.rs`), and File Explorer shows that one.
//! A window takes its icon from a file, so the app keeps the same picture
//! inside the program, writes it to `%LOCALAPPDATA%\Loveletter` at start,
//! and names that file to the window. So the window has the envelope
//! whatever built the program.

use std::path::PathBuf;

use windows_core::*;

use crate::bindings::*;

/// The envelope in six sizes, 16 to 256 pixels (`assets/Loveletter.ico`).
static ICON: &[u8] = include_bytes!("../../../assets/Loveletter.ico");

/// The file that the window reads its icon from. `None` when the system
/// names no folder for the app's own files.
fn file() -> Option<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA")?;
    Some(
        PathBuf::from(local)
            .join("Loveletter")
            .join("Loveletter.ico"),
    )
}

/// Give `window` the envelope as its icon. A window without it works as
/// well, so a failure is written to the log and the start goes on.
pub fn set(window: &Window) {
    let Some(file) = file() else {
        crate::log::line("the window keeps the system's icon: LOCALAPPDATA is not set");
        return;
    };
    // The file is written again only when it differs: a second window of
    // the app may be reading it.
    if std::fs::read(&file).ok().as_deref() != Some(ICON) {
        if let Some(folder) = file.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        if let Err(e) = std::fs::write(&file, ICON) {
            crate::log::line(&format!(
                "the window keeps the system's icon: {} could not be written: {e}",
                file.display()
            ));
            return;
        }
    }
    let named = window
        .cast::<IWindow2>()
        .and_then(|window| window.AppWindow())
        .and_then(|app_window| app_window.SetIcon(&file.display().to_string()));
    if let Err(e) = named {
        crate::log::line(&format!("the window keeps the system's icon: {e}"));
    }
}
