//! A build compiles the feature code that this loveletter writes, not the
//! code that an older one left in the source.
//!
//! The feature code (`features.fea`) is generated from the font's data
//! every time the font is saved (`loveletter_format::features_from`), and
//! never written by hand. A font last saved by an older loveletter holds
//! that loveletter's code. A fix to how joins or ligatures are written would
//! then not reach the built font until the font was edited again. So the
//! build reads the source and generates the code from it. When that code
//! differs from the stored file, the build compiles a copy of the source
//! with the current code, in a folder of its own that is removed afterwards.
//! It also refreshes the stored file to that same code, so the UFO on disk
//! always matches what was built. A source that cannot be written still
//! builds from the copy. A source whose code is current is compiled as it is.

use std::path::{Path, PathBuf};

use loveletter_font::session::FontStore;
use loveletter_font::{Error, ErrorCode, Result};
use loveletter_format::UfoStore;

/// What a build reads off the source before it compiles it.
#[derive(Default)]
pub(crate) struct Current {
    /// `None` when the stored feature code is the code that this loveletter
    /// generates from the source. Otherwise, a copy of the source that holds
    /// the current code, with the folder that the copy lives in (removed when
    /// dropped).
    pub(crate) copy: Option<(tempfile::TempDir, PathBuf)>,
    /// The bands that a joined font's entries and exits meet in. The build
    /// groups and snaps the built `curs` by these bands (see
    /// `cursive_by_height`). `None` for a font that this tool does not join.
    pub(crate) bands: Option<loveletter_font::cursive::JoinBands>,
}

/// What to compile for `source` (a `.ufo`; see [`Current`]). A designspace,
/// or a UFO that loveletter cannot read as one of its fonts, is compiled as
/// it is.
pub(crate) fn current(source: &Path) -> Result<Current> {
    if source.extension().and_then(|e| e.to_str()) != Some("ufo") || !source.is_dir() {
        return Ok(Current::default());
    }
    let Ok(font) = UfoStore::open(source).and_then(|store| store.load()) else {
        return Ok(Current::default());
    };
    let bands = loveletter_font::cursive::join_bands(&font);
    let generated = loveletter_format::features_from(&font);
    let stored_path = source.join("features.fea");
    let stored = std::fs::read_to_string(&stored_path).unwrap_or_default();
    if stored == generated {
        return Ok(Current { copy: None, bands });
    }
    // The stored file is stale (an older loveletter's code, or a hand edit).
    // The build compiles the current code from a copy below. It refreshes
    // the stored file to that same code, so that what the UFO holds is what
    // the build ships. A source that cannot be written still builds from the
    // copy, and its stale file is left as it was.
    refresh(&stored_path, &generated);
    let dir = tempfile::Builder::new()
        .prefix("loveletter-build")
        .tempdir()
        .map_err(|e| io_error("create a folder for the build", e))?;
    let name = source
        .file_name()
        .map_or_else(|| "font.ufo".into(), |n| n.to_owned());
    let copy = dir.path().join(name);
    copy_dir(source, &copy)?;
    let fea = copy.join("features.fea");
    if generated.is_empty() {
        if fea.exists() {
            std::fs::remove_file(&fea).map_err(|e| io_error("remove the old feature code", e))?;
        }
    } else {
        std::fs::write(&fea, generated).map_err(|e| io_error("write the feature code", e))?;
    }
    Ok(Current {
        copy: Some((dir, copy)),
        bands,
    })
}

fn copy_dir(from: &Path, to: &Path) -> Result<()> {
    std::fs::create_dir_all(to).map_err(|e| io_error("copy the source", e))?;
    for entry in std::fs::read_dir(from).map_err(|e| io_error("read the source", e))? {
        let entry = entry.map_err(|e| io_error("read the source", e))?;
        let path = entry.path();
        let target = to.join(entry.file_name());
        if path.is_dir() {
            copy_dir(&path, &target)?;
        } else {
            std::fs::copy(&path, &target).map_err(|e| io_error("copy the source", e))?;
        }
    }
    Ok(())
}

fn io_error(what: &str, e: std::io::Error) -> Error {
    Error::new(ErrorCode::Io, format!("could not {what}: {e}"))
}

/// Bring the stored feature code at `path` up to `generated`, removing the
/// file when there is no code to hold. The write is beside the old file and
/// renamed over it, so a reader never sees half a file. A failed write does
/// not fail the build: a source that cannot be written still builds from its
/// copy, and keeps the stale file that it had.
fn refresh(path: &Path, generated: &str) {
    if generated.is_empty() {
        let _ = std::fs::remove_file(path);
        return;
    }
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return;
    };
    let temporary = path.with_file_name(format!(".{name}.writing"));
    let written =
        std::fs::write(&temporary, generated).and_then(|()| std::fs::rename(&temporary, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
}
