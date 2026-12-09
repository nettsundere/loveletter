//! A style's compiled font, kept beside the font, so that an unchanged
//! style is compiled once.
//!
//! Many commands compile the style that they work on: `font build`, `font
//! release`, `font release-web`, `font specimen`, `font proof --against`, and
//! every command that shapes text. A person runs several of them in a row on
//! a font that did not change in between, and each compiled it again: eight
//! times in the handwriting walk of the README, 10 to 20 seconds each on a
//! joined font of 5,600 glyphs.
//!
//! The compiled bytes are kept in the font's `.loveletter/built/`, with a
//! stamp of what they were compiled from: every file of the style's UFO (its
//! path, size and the time it was last written) and this build of
//! loveletter. A compile whose stamp equals the kept one reads the kept
//! bytes. Any save to the style moves a file's time, and a new build of
//! loveletter is a new program file, so neither can be given an older
//! compile.
//!
//! Only a UFO that stands in a loveletter font (a folder with `.loveletter`
//! beside the UFO) keeps its compile. A bare UFO compiles as before, and
//! nothing is written beside it. `LOVELETTER_NO_BUILD_CACHE` turns the
//! keeping off for a run, to compile afresh or to time a compile.

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use loveletter_font::session::HISTORY_DIR;

/// The variable that turns the keeping off, when it is set to anything.
pub const NO_CACHE_ENV: &str = "LOVELETTER_NO_BUILD_CACHE";

/// Where one UFO's compile is kept.
pub(crate) struct Kept {
    ufo: PathBuf,
    font: PathBuf,
    stamp: PathBuf,
}

impl Kept {
    /// The place for `source`, or `None` when `source` keeps no compile: it
    /// is not a UFO folder, it stands in no loveletter font, or the keeping
    /// is turned off.
    pub(crate) fn of(source: &Path) -> Option<Kept> {
        if std::env::var_os(NO_CACHE_ENV).is_some() {
            return None;
        }
        let is_ufo = source.extension().is_some_and(|e| e == "ufo") && source.is_dir();
        let history = source.parent()?.join(HISTORY_DIR);
        if !is_ufo || !history.is_dir() {
            return None;
        }
        let name = source.file_name()?.to_string_lossy().into_owned();
        let built = history.join("built");
        Some(Kept {
            ufo: source.to_path_buf(),
            font: built.join(format!("{name}.ttf")),
            stamp: built.join(format!("{name}.ttf.stamp")),
        })
    }

    /// The stamp of what a compile would read now: every file of the UFO
    /// and this build of loveletter. `None` when a file cannot be read or
    /// this build cannot stamp itself; nothing is kept or reused then.
    pub(crate) fn stamp_now(&self) -> Option<String> {
        let mut files = Vec::new();
        list_files(&self.ufo, &mut files)?;
        files.sort();
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        let mut mix = |bytes: &[u8]| {
            for byte in bytes {
                hash ^= u64::from(*byte);
                hash = hash.wrapping_mul(0x0100_0000_01b3);
            }
        };
        for (path, len, nanos) in &files {
            mix(path.as_os_str().as_encoded_bytes());
            mix(&len.to_le_bytes());
            mix(&nanos.to_le_bytes());
        }
        let exe = std::env::current_exe().ok()?;
        let meta = std::fs::metadata(&exe).ok()?;
        let written = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
        Some(format!(
            "{hash:016x} {} files; {} {} {}\n",
            files.len(),
            exe.display(),
            meta.len(),
            written.as_nanos()
        ))
    }

    /// The kept compile, when it was made from what `stamp` describes.
    pub(crate) fn read(&self, stamp: &str) -> Option<Vec<u8>> {
        let kept = std::fs::read_to_string(&self.stamp).ok()?;
        (kept == stamp).then(|| std::fs::read(&self.font).ok())?
    }

    /// Keep `bytes` as the compile of what `stamp` describes. A compile
    /// that cannot be kept is compiled again next time, so a failure here
    /// is not the command's.
    pub(crate) fn keep(&self, stamp: &str, bytes: &[u8]) {
        let Some(folder) = self.font.parent() else {
            return;
        };
        if std::fs::create_dir_all(folder).is_err() {
            return;
        }
        // The stamp goes first, so that no reader pairs the old stamp with
        // the new bytes. Each file is written under a name of this process
        // and renamed, so that a reader sees a whole file or none.
        let _ = std::fs::remove_file(&self.stamp);
        let own = |path: &Path| path.with_extension(format!("tmp{}", std::process::id()));
        let font = own(&self.font);
        let stamp_file = own(&self.stamp);
        if std::fs::write(&font, bytes).is_ok()
            && std::fs::rename(&font, &self.font).is_ok()
            && std::fs::write(&stamp_file, stamp).is_ok()
        {
            let _ = std::fs::rename(&stamp_file, &self.stamp);
        }
        let _ = std::fs::remove_file(&font);
        let _ = std::fs::remove_file(&stamp_file);
    }
}

/// Every file under `folder`, with its size and the time it was last
/// written, in nanoseconds. `None` when the folder or a file cannot be read.
fn list_files(folder: &Path, into: &mut Vec<(PathBuf, u64, u128)>) -> Option<()> {
    for entry in std::fs::read_dir(folder).ok()? {
        let entry = entry.ok()?;
        let meta = entry.metadata().ok()?;
        if meta.is_dir() {
            list_files(&entry.path(), into)?;
        } else {
            let written = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
            into.push((entry.path(), meta.len(), written.as_nanos()));
        }
    }
    Some(())
}
