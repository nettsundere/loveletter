//! Remembered readings. A text recogniser reads a given picture in a given
//! language the same way every time. So a picture read once on this machine
//! need not be read again. Every reading is kept on disk, keyed by the
//! picture's pixels, its language and the reader that read it. The memory is
//! checked before the reader is asked. A `font legibility` of an unchanged
//! font then reads no picture, and does not wait for the machine's one
//! reading turn. On a Mac the reader is not even started. On Linux and
//! Windows it is started only for `--can-read`, whose answer can change
//! there while the reader stays the same. After a change, only what changed
//! is read again.
//!
//! The store is a directory of small files, one per reading. Each file is
//! named by the key's hash and holds the reader's own reply line. Many
//! processes read and write the store at once without a lock. A reading is
//! written to a file of its own and renamed into place, so a process that
//! reads the store sees a whole reply or none. The store lives in the user's
//! cache directory (`~/Library/Caches/Loveletter/readings`
//! on a Mac, `$XDG_CACHE_HOME/loveletter/readings` or `~/.cache/loveletter/readings`
//! on Linux, `%LOCALAPPDATA%\Loveletter\readings` on Windows).
//! `LOVELETTER_READINGS_DIR` names another place, and an empty value
//! turns the memory off. Readings older than [`KEPT_FOR`] are dropped now and then.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

use sha2::{Digest, Sha256};

/// Names the directory that the readings are kept in; an empty value turns
/// the memory off.
pub const READINGS_DIR_ENV: &str = "LOVELETTER_READINGS_DIR";

/// How long a reading is kept once made: a picture not seen again for this
/// long belongs to a font that has changed since.
const KEPT_FOR: Duration = Duration::from_secs(60 * 24 * 60 * 60);

/// How often the old readings are looked for.
const SWEEP_EVERY: Duration = Duration::from_secs(24 * 60 * 60);

/// The mark that the last sweep left.
const SWEPT_MARK: &str = ".swept";

/// Where the readings are kept, or `None` when the memory is off.
pub fn readings_dir() -> Option<PathBuf> {
    let named = std::env::var_os(READINGS_DIR_ENV);
    if cfg!(windows)
        && named.is_none()
        && let Some(local) = std::env::var_os("LOCALAPPDATA").filter(|dir| !dir.is_empty())
    {
        return Some(PathBuf::from(local).join("Loveletter").join("readings"));
    }
    dir_from(
        named.as_deref(),
        std::env::home_dir(),
        std::env::var_os("XDG_CACHE_HOME").as_deref(),
    )
}

/// [`readings_dir`] from the environment: the directory named there (empty
/// for none), else the user's cache directory.
fn dir_from(
    named: Option<&OsStr>,
    home: Option<PathBuf>,
    xdg_cache: Option<&OsStr>,
) -> Option<PathBuf> {
    match named {
        Some(dir) if dir.is_empty() => None,
        Some(dir) => Some(PathBuf::from(dir)),
        None => {
            let home = home?;
            Some(if cfg!(target_os = "macos") {
                home.join("Library")
                    .join("Caches")
                    .join("Loveletter")
                    .join("readings")
            } else {
                xdg_cache
                    .map(PathBuf::from)
                    .unwrap_or_else(|| home.join(".cache"))
                    .join("loveletter")
                    .join("readings")
            })
        }
    }
}

/// The readings this machine remembers, as one reader made them.
#[derive(Debug)]
pub struct Readings {
    dir: PathBuf,
    /// What tells this reader apart from another: the reader's file and the
    /// recogniser behind it. So a stand-in's readings are never taken for
    /// Apple Vision's, nor one macOS version's readings for the next one's.
    reader: String,
}

impl Readings {
    /// The memory for readings made by `reader`; `None` when it is off.
    pub fn open(reader: &Path) -> Option<Readings> {
        Some(Self::in_dir(readings_dir()?, reader))
    }

    /// The memory kept in `dir`, for readings made by `reader`.
    pub fn in_dir(dir: PathBuf, reader: &Path) -> Readings {
        Readings {
            dir,
            reader: reader_signature(reader),
        }
    }

    /// The reader's reply to `picture` in `language`, if this machine has
    /// read it before.
    pub fn recall(&self, picture: &Path, language: &str) -> Option<String> {
        let key = self.key(picture, language)?;
        let line = std::fs::read_to_string(self.dir.join(key)).ok()?;
        let line = line.trim();
        (!line.is_empty()).then(|| line.to_owned())
    }

    /// The reader's reply to `question`, a question that needs no picture
    /// (`--can-read el-GR`), if this machine has asked it before.
    pub fn recall_answer(&self, question: &str) -> Option<String> {
        let line = std::fs::read_to_string(self.dir.join(self.question_key(question))).ok()?;
        let line = line.trim();
        (!line.is_empty()).then(|| line.to_owned())
    }

    /// Keep the reader's reply to `question`. Like [`Readings::keep`], this
    /// never fails.
    pub fn keep_answer(&self, question: &str, line: &str) {
        self.write(self.question_key(question), line);
    }

    /// Keep the reader's reply to `picture` in `language`. A memory that
    /// cannot be written is no reason to fail a reading, so this never fails.
    pub fn keep(&self, picture: &Path, language: &str, line: &str) {
        let Some(key) = self.key(picture, language) else {
            return;
        };
        self.write(key, line);
    }

    /// Write `line` under `key`.
    fn write(&self, key: String, line: &str) {
        if std::fs::create_dir_all(&self.dir).is_err() {
            return;
        }
        // Written aside and renamed into place: another process reading the
        // store sees the whole reply or nothing.
        let aside = self.dir.join(format!(".{key}.{}", std::process::id()));
        if std::fs::write(&aside, format!("{}\n", line.trim())).is_ok()
            && std::fs::rename(&aside, self.dir.join(key)).is_err()
        {
            let _ = std::fs::remove_file(&aside);
        }
        self.sweep();
    }

    /// The file that the answer to `question` is kept under.
    fn question_key(&self, question: &str) -> String {
        let mut hash = Sha256::new();
        hash.update(self.reader.as_bytes());
        hash.update([1]);
        hash.update(question.as_bytes());
        hex(&hash.finalize())
    }

    /// The file that a reading of `picture` in `language` is kept under.
    fn key(&self, picture: &Path, language: &str) -> Option<String> {
        let pixels = std::fs::read(picture).ok()?;
        let mut hash = Sha256::new();
        hash.update(self.reader.as_bytes());
        hash.update([0]);
        hash.update(language.as_bytes());
        hash.update([0]);
        hash.update(&pixels);
        Some(hex(&hash.finalize()))
    }

    /// Drop the readings older than [`KEPT_FOR`], at most once a day on this
    /// machine and once per process.
    fn sweep(&self) {
        static SWEPT: AtomicBool = AtomicBool::new(false);
        if SWEPT.swap(true, Ordering::Relaxed) {
            return;
        }
        let mark = self.dir.join(SWEPT_MARK);
        let now = SystemTime::now();
        let recently = std::fs::metadata(&mark)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| now.duration_since(t).ok())
            .is_some_and(|since| since < SWEEP_EVERY);
        if recently {
            return;
        }
        if let Ok(entries) = std::fs::read_dir(&self.dir) {
            for entry in entries.flatten() {
                if entry.file_name().to_string_lossy().starts_with('.') {
                    continue;
                }
                let old = entry
                    .metadata()
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| now.duration_since(t).ok())
                    .is_some_and(|age| age > KEPT_FOR);
                if old {
                    let _ = std::fs::remove_file(entry.path());
                }
            }
        }
        let _ = std::fs::write(&mark, "");
    }
}

/// What tells one reader apart from another: its file (where it is, how
/// big, when it changed, since a rebuilt reader may read differently) and
/// the recogniser that it runs (the macOS build, which ships Apple Vision's
/// model; the Tesseract binary on Linux).
fn reader_signature(reader: &Path) -> String {
    let mut parts: Vec<String> = Vec::new();
    let path = std::fs::canonicalize(reader).unwrap_or_else(|_| reader.to_path_buf());
    parts.push(path.display().to_string());
    parts.push(file_stamp(&path));
    if cfg!(target_os = "macos") {
        parts.push(macos_build());
    } else if let Some(tesseract) = std::env::var_os("PATH").and_then(|path| {
        std::env::split_paths(&path)
            .map(|dir| dir.join("tesseract"))
            .find(|candidate| candidate.is_file())
    }) {
        parts.push(tesseract.display().to_string());
        parts.push(file_stamp(&tesseract));
    }
    parts.join("\n")
}

/// A file's size and modification time, as words.
fn file_stamp(path: &Path) -> String {
    let Ok(meta) = std::fs::metadata(path) else {
        return "missing".to_owned();
    };
    let modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    format!("{} {modified}", meta.len())
}

/// The macOS build this Mac runs (`ProductBuildVersion`), read off the
/// system's own version file; "unknown" anywhere else.
fn macos_build() -> String {
    let text = std::fs::read_to_string("/System/Library/CoreServices/SystemVersion.plist")
        .unwrap_or_default();
    text.split_once("<key>ProductBuildVersion</key>")
        .and_then(|(_, rest)| rest.split_once("<string>"))
        .and_then(|(_, rest)| rest.split_once("</string>"))
        .map_or_else(
            || "unknown".to_owned(),
            |(build, _)| build.trim().to_owned(),
        )
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes.iter().fold(String::new(), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}

// Why not the CLI or the UI: in the CLI each case would start the recogniser, which takes
// seconds. These tests check what tells readings apart, and where they are kept, with a fake
// reader. The CLI e2e tests prove that a second reading never starts the reader.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn a_reading_kept_is_recalled_for_the_same_picture_language_and_reader_only() {
        let dir = tempfile::tempdir().unwrap();
        let picture = dir.path().join("a.png");
        std::fs::write(&picture, b"pixels").unwrap();
        let reader = dir.path().join("reader");
        std::fs::write(&reader, "#!/bin/sh\n").unwrap();
        let store = dir.path().join("store");
        let memory = Readings::in_dir(store.clone(), &reader);
        assert_eq!(memory.recall(&picture, "en-US"), None);
        memory.keep(&picture, "en-US", r#"{"lines":[]}"#);
        assert_eq!(
            memory.recall(&picture, "en-US").as_deref(),
            Some(r#"{"lines":[]}"#)
        );
        // Another language, other pixels, another reader: not the same reading.
        assert_eq!(memory.recall(&picture, "ru-RU"), None);
        std::fs::write(&picture, b"other pixels").unwrap();
        assert_eq!(memory.recall(&picture, "en-US"), None);
        std::fs::write(&picture, b"pixels").unwrap();
        let other = dir.path().join("other-reader");
        std::fs::write(&other, "#!/bin/sh\n").unwrap();
        let theirs = Readings::in_dir(store.clone(), &other);
        assert_eq!(theirs.recall(&picture, "en-US"), None);
        // Nothing but the readings and the sweep's mark is left behind.
        let names: Vec<String> = std::fs::read_dir(&store)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n != SWEPT_MARK)
            .collect();
        assert_eq!(names.len(), 1, "{names:?}");
        assert_eq!(names[0].len(), 64, "{names:?}");
    }

    /// Apple Vision's languages come with macOS, so a kept `--can-read`
    /// answer must not outlive the macOS build that gave it.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_reader_on_a_mac_is_told_apart_by_the_macos_build() {
        let dir = tempfile::tempdir().unwrap();
        let reader = dir.path().join("reader");
        std::fs::write(&reader, "#!/bin/sh\n").unwrap();
        let build = macos_build();
        assert_ne!(build, "unknown");
        let signature = reader_signature(&reader);
        assert!(signature.ends_with(&format!("\n{build}")), "{signature}");
    }

    #[test]
    fn the_directory_is_the_one_named_or_the_cache_and_empty_turns_the_memory_off() {
        let home = PathBuf::from("/home/x");
        assert_eq!(
            dir_from(Some(OsStr::new("")), Some(home.clone()), None),
            None
        );
        assert_eq!(
            dir_from(Some(OsStr::new("/tmp/r")), Some(home.clone()), None),
            Some(PathBuf::from("/tmp/r"))
        );
        let usual = dir_from(None, Some(home.clone()), None).unwrap();
        assert!(usual.starts_with(&home), "{}", usual.display());
        assert!(usual.ends_with("readings"), "{}", usual.display());
        if !cfg!(target_os = "macos") {
            assert_eq!(
                dir_from(None, Some(home), Some(OsStr::new("/var/cache/me"))),
                Some(PathBuf::from("/var/cache/me/loveletter/readings"))
            );
        }
    }
}
