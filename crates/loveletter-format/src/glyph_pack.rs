//! A packed copy of a layer's glyphs as read from their files, kept in the
//! style's `.loveletter` folder (`glyph-pack`). Opening Sea of Love's Bold
//! read its 27,185 glyph files in 0.5 to 0.8 s, most of it in the system's
//! calls to open and read them; the same glyphs read back from one file took
//! about 50 ms (2026-11-23).
//!
//! Each record is the glyph that reading its file gives, with the file's
//! stamp (its time, size and inode). An open stats every file and takes the
//! packed glyph only when the file's stamp is the one recorded, so a file
//! that anything changed, loveletter or another program, is read from the
//! file again; the records of such files are added to the pack. The pack
//! names the build that made it, and a pack of another build is not read.
//! The pack is only a shortcut: a missing, stale or broken one costs the
//! reading of the files, never a different font.
//!
//! `LOVELETTER_NO_GLYPH_PACK` turns the pack off, to measure it and to
//! prove that it changes nothing.

use std::collections::HashMap;
use std::io::Write as _;
use std::path::Path;

use loveletter_font::Glyph;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

/// The file in the style's `.loveletter` folder.
pub(crate) const FILE: &str = "glyph-pack";

/// What a file was when its glyph was read: its time, size and inode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct FileStamp {
    secs: u64,
    nanos: u32,
    len: u64,
    ino: u64,
}

/// The stamp of the file at `path`, or `None` when it cannot be read.
pub(crate) fn stamp_of(path: &Path) -> Option<FileStamp> {
    let meta = std::fs::metadata(path).ok()?;
    let modified = meta
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?;
    #[cfg(unix)]
    let ino = {
        use std::os::unix::fs::MetadataExt;
        meta.ino()
    };
    #[cfg(not(unix))]
    let ino = 0;
    Some(FileStamp {
        secs: modified.as_secs(),
        nanos: modified.subsec_nanos(),
        len: meta.len(),
        ino,
    })
}

/// One glyph as its file gave it, as the pack holds it.
#[derive(Deserialize)]
pub(crate) struct Record {
    pub(crate) file: String,
    pub(crate) stamp: FileStamp,
    pub(crate) glyph: Glyph,
    pub(crate) lists_components: bool,
}

/// A record to write, borrowing the glyph that the font holds, so that
/// writing the pack holds no second copy of the glyphs.
#[derive(Serialize)]
pub(crate) struct ToWrite<'a> {
    pub(crate) file: &'a str,
    pub(crate) stamp: FileStamp,
    pub(crate) glyph: &'a Glyph,
    pub(crate) lists_components: bool,
}

/// The first line of a pack: the builds of the two crates whose code read
/// the glyphs.
fn header() -> String {
    format!(
        "loveletter glyph pack, build {} {}",
        loveletter_font::SOURCES,
        crate::SOURCES
    )
}

/// Whether the pack is turned off.
pub(crate) fn off() -> bool {
    std::env::var_os("LOVELETTER_NO_GLYPH_PACK").is_some()
}

/// The records of the pack at `path`, by file, and how many lines it holds.
/// A later record of a file replaces an earlier one. `None` for a missing
/// pack, one of another build, or a pack that is turned off. A line that
/// cannot be read (a write cut short) is left out.
pub(crate) fn read(path: &Path) -> Option<(HashMap<String, Record>, usize)> {
    if off() {
        return None;
    }
    let text = std::fs::read_to_string(path).ok()?;
    let mut lines = text.lines();
    if lines.next() != Some(header().as_str()) {
        return None;
    }
    let lines: Vec<&str> = lines.collect();
    let count = lines.len();
    let records: Vec<Record> = lines
        .par_iter()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect();
    let mut by_file = HashMap::with_capacity(records.len());
    for record in records {
        by_file.insert(record.file.clone(), record);
    }
    Some((by_file, count))
}

/// One record as a line of the pack.
fn line(record: &ToWrite<'_>) -> Option<String> {
    serde_json::to_string(record).ok().map(|mut l| {
        l.push('\n');
        l
    })
}

/// Write the whole pack at `path` from `records`, in place of what it held.
pub(crate) fn write_whole(path: &Path, records: &[ToWrite<'_>]) {
    if off() {
        return;
    }
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let lines: Vec<String> = records.par_iter().filter_map(line).collect();
    let mut text = String::with_capacity(lines.iter().map(String::len).sum::<usize>() + 64);
    text.push_str(&header());
    text.push('\n');
    for l in &lines {
        text.push_str(l);
    }
    let partial = path.with_extension("writing");
    if std::fs::write(&partial, text).is_ok() {
        let _ = std::fs::rename(&partial, path);
    }
}

/// Add `records` to the end of the pack at `path`.
pub(crate) fn append(path: &Path, records: &[ToWrite<'_>]) {
    if off() || records.is_empty() {
        return;
    }
    let text: String = records.par_iter().filter_map(line).collect();
    if let Ok(mut out) = std::fs::OpenOptions::new().append(true).open(path) {
        let _ = out.write_all(text.as_bytes());
    }
}
