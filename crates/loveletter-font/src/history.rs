//! The history file beside a font: `.loveletter/history.jsonl`, with one
//! change per line, oldest first. Each kind of change writes the file in its
//! own way:
//!
//! - a change appends its line;
//! - a change after an undo first cuts off the undone lines, then appends;
//! - an undo writes the lines of the changes that it takes back again, each
//!   with the glyphs as the change wrote them (see
//!   [`crate::session::AsWritten`]), and with the marks that the undo folds
//!   into it;
//! - a redo writes those lines again without that record;
//! - a pack writes every line again, with the older changes packed.
//!
//! A line can reach tens of megabytes when a change drew or joined a whole
//! font. The file of a long-lived font can reach a gigabyte. So this module
//! never parses a line that no caller asked for. It reads the file only for
//! its line boundaries, and keeps them between reads. A file that was only
//! appended to keeps every boundary that it had. A file that was written
//! again is told apart by its inode and birth time. A line is parsed when a
//! caller asks for that entry. When the caller only asks who changed what,
//! only the head of the line is parsed.
//!
//! Every write leaves the boundaries beside the file (`history.lines`). So
//! the next process can append to a gigabyte of history without reading it.
//! That process reads the boundaries, checks that they belong to this very
//! file, and scans only what was appended since. Reading never writes the
//! boundaries. A history that nobody wrote to since the boundaries were last
//! left is scanned once.
//!
//! A long history packs its older changes (see [`HistoryFile::pack`]). A
//! packed change keeps its head in its line, so a listing reads it as
//! before. The rest of the line lies compressed in a packed file beside the
//! history (`history.<n>.packed`), and the line says where:
//! `{"id":…,"summary":"…","op":{"op":"packed","file":…,"offset":…,"length":…}}`.
//! Nothing writes to a packed file after it is made. A pack makes a new
//! one, and `history --compact` merges them into one and deletes the rest.
//! So a copy of the font shares their blocks on a file system that clones
//! files, and a cut after an undo copies only short lines. An older build
//! still counts and lists such a history. It refuses to undo a packed
//! change, as a change that a newer build wrote.

use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, BufWriter, ErrorKind, Read, Seek, SeekFrom, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::session::HistoryEntry;
use crate::{Error, ErrorCode, Result};

/// A change as the history records it, without its ops. A listing shows this
/// head, and undo and redo check it before they read the change itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryHead {
    pub id: u64,
    /// Unix seconds.
    pub at: u64,
    /// Which surface made the change: `cli`, `gui-macos`, `gui-gtk`.
    pub actor: String,
    pub summary: String,
    /// The change in another style of the family that this change was
    /// carried from (see [`CarriedFrom`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub carried_from: Option<crate::session::CarriedFrom>,
}

impl From<&HistoryEntry> for HistoryHead {
    fn from(entry: &HistoryEntry) -> Self {
        HistoryHead {
            id: entry.id,
            at: entry.at,
            actor: entry.actor.clone(),
            summary: entry.summary.clone(),
            carried_from: entry.carried_from.clone(),
        }
    }
}

/// The history file, with where each of its entries lies.
#[derive(Debug)]
pub(crate) struct HistoryFile {
    path: PathBuf,
    index: Mutex<Index>,
}

/// Where each entry's line starts and ends (its bytes, without the
/// newline), in file order, and how far the file was read for them.
#[derive(Debug, Default, Clone)]
struct Index {
    /// The file the lines were read from; `None` when there is no file.
    key: Option<FileKey>,
    /// Up to where the file was read: the end of its last whole line.
    scanned: u64,
    lines: Vec<Range<u64>>,
}

/// The number of the file at `path`, whose metadata is `meta`: the inode
/// on Unix, the file index on Windows, 0 where the system gives none. A
/// file that is renamed into place brings its own number, and a file that
/// is appended to keeps it.
fn file_number(path: &Path, meta: &fs::Metadata) -> u64 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let _ = path;
        meta.ino()
    }
    #[cfg(windows)]
    {
        // Rust keeps the file index of its metadata behind an unstable
        // feature, so the index is read through a handle of its own. The
        // handle asks for no access to the content, which is enough to read
        // the index, and it shares the file, so a writer can still rename a
        // new history over it.
        use std::os::windows::fs::OpenOptionsExt;
        let _ = meta;
        fs::OpenOptions::new()
            .access_mode(0)
            .open(path)
            .and_then(|file| winapi_util::file::information(&file))
            .map_or(0, |info| info.file_index())
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (path, meta);
        0
    }
}

/// The key that tells one history file apart from a file written over it. A
/// rewrite writes a new file beside the old one and renames it into place,
/// so the file's number (the inode on Unix, the file index on Windows) and
/// its birth time change. An append keeps both, and keeps every byte before
/// the old end.
///
/// On Windows the number carries the key alone for a while: for 15 seconds
/// after a file goes, Windows gives a file that takes its name the old
/// file's birth time ("tunnelling").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FileKey {
    ino: u64,
    created: Option<SystemTime>,
}

impl FileKey {
    /// The key of the file at `path`, whose metadata is `meta`.
    fn of(path: &Path, meta: &fs::Metadata) -> Self {
        FileKey {
            ino: file_number(path, meta),
            created: meta.created().ok(),
        }
    }

    /// The key as one line of the boundaries file: the inode, and the birth
    /// time in nanoseconds since the epoch (`-` for a file system that does
    /// not record one).
    fn line(&self) -> String {
        let created = self
            .created
            .and_then(|c| c.duration_since(SystemTime::UNIX_EPOCH).ok())
            .map_or("-".to_owned(), |d| d.as_nanos().to_string());
        format!("{} {created}", self.ino)
    }

    /// Whether `other` names this very file. The inode must match; the
    /// birth time must match where both sides have one. A file system that
    /// records no birth time (Linux overlayfs in a container) gives none on
    /// one read and may give one on another, and that is no rewrite.
    fn matches(self, other: FileKey) -> bool {
        self.ino == other.ino
            && match (self.created, other.created) {
                (Some(a), Some(b)) => a == b,
                _ => true,
            }
    }

    fn parse(line: &str) -> Option<FileKey> {
        let (ino, created) = line.split_once(' ')?;
        let created = match created {
            "-" => None,
            nanos => {
                Some(SystemTime::UNIX_EPOCH + std::time::Duration::from_nanos(nanos.parse().ok()?))
            }
        };
        Some(FileKey {
            ino: ino.parse().ok()?,
            created,
        })
    }
}

/// The file beside the history that entries are written to while the
/// history is written again. This file is then renamed over the history.
const WRITING: &str = "history.jsonl.tmp";
/// The file beside the history where a writer leaves the line boundaries. It
/// holds the history's key, how far the history was read, and then the start
/// and end of each line.
const LINES: &str = "history.lines";
const LINES_WRITING: &str = "history.lines.tmp";

/// A history whose file grows past this size packs its older changes after
/// the next change is recorded. Sea of Love grew by 2 to 450 MB a day, so a
/// pack runs every few days, and it compresses each change once.
const PLAIN_LIMIT: u64 = 64 << 20;
/// The newest changes that add up to no more than this size stay plain.
/// Undo reads them without unpacking, and a person can read them in the file.
const PLAIN_KEEP: u64 = 16 << 20;
/// How much of a line a pack reads to tell a packed change from a plain one.
/// A packed line is a head and a short reference, far shorter than this.
const PREFIX: usize = 4096;
/// The brotli quality and window for a packed change. On Sea of Love's
/// largest changes, quality 4 keeps 31% of the bytes at 62 MB/s. Quality 5
/// and 6 keep the same share at a half and a third of that speed.
const PACK_QUALITY: i32 = 4;
const PACK_WINDOW: i32 = 22;
/// The most bytes of plain lines that a pack holds in memory at once.
const PACK_BATCH: u64 = 256 << 20;

/// Where the rest of a packed change lies: `length` bytes from `offset` in
/// the packed file named `file`, beside the history. The packed line holds
/// this in place of the change's ops. This build reads it, and an older
/// build refuses it as an op that it does not know.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Stored {
    Packed {
        file: String,
        offset: u64,
        length: u64,
    },
}

/// The start of what a packed line holds after its head.
const PACKED_START: &[u8] = b",\"op\":{\"op\":\"packed\"";

impl Index {
    /// The boundaries as the file beside the history holds them.
    fn text(&self) -> String {
        let mut out = String::with_capacity(32 + self.lines.len() * 24);
        if let Some(key) = &self.key {
            out.push_str(&key.line());
        }
        out.push('\n');
        out.push_str(&self.scanned.to_string());
        out.push('\n');
        for range in &self.lines {
            out.push_str(&format!("{} {}\n", range.start, range.end));
        }
        out
    }

    /// The boundaries read back from `text`. `None` for a file that no build
    /// wrote, or one that was cut short.
    fn parse(text: &str) -> Option<Index> {
        let mut lines = text.lines();
        let key = FileKey::parse(lines.next()?)?;
        let scanned: u64 = lines.next()?.parse().ok()?;
        let mut ranges = Vec::new();
        let mut at = 0u64;
        for line in lines {
            let (start, end) = line.split_once(' ')?;
            let (start, end): (u64, u64) = (start.parse().ok()?, end.parse().ok()?);
            if start < at || end < start || end >= scanned {
                return None;
            }
            at = end + 1;
            ranges.push(start..end);
        }
        Some(Index {
            key: Some(key),
            scanned,
            lines: ranges,
        })
    }
}

impl HistoryFile {
    pub fn new(path: PathBuf) -> Self {
        HistoryFile {
            path,
            index: Mutex::new(Index::default()),
        }
    }

    /// How many entries the file holds.
    pub fn count(&self) -> Result<usize> {
        Ok(self.refreshed()?.lines.len())
    }

    /// The entry at `index`, oldest first, parsed whole. A packed entry is
    /// unpacked first.
    pub fn entry(&self, index: usize) -> Result<HistoryEntry> {
        let line = self.line(index)?;
        let line = self.unpacked(line, index)?;
        parse_entry(&line, index, &self.path)
    }

    /// The bytes that the history takes on disk: its lines and its packed
    /// files.
    pub fn bytes(&self) -> u64 {
        let lines = fs::metadata(&self.path).map_or(0, |m| m.len());
        let packed: u64 = packed_files(&self.path)
            .iter()
            .filter_map(|(_, name)| fs::metadata(self.path.with_file_name(name)).ok())
            .map(|m| m.len())
            .sum();
        lines + packed
    }

    /// [`Self::pack`] the older changes, once the file has grown past
    /// [`PLAIN_LIMIT`]. A change is recorded this way, so a long history
    /// stays packed without anyone asking.
    pub fn pack_when_large(&self) -> Result<usize> {
        if self.refreshed()?.scanned <= PLAIN_LIMIT {
            return Ok(0);
        }
        self.pack(PLAIN_KEEP, false)
    }

    /// Pack every change but the newest ones whose lines add up to no more
    /// than `keep` bytes. Each change's line is compressed on its own into a
    /// new packed file, and its line keeps only its head and where the rest
    /// lies (see the module). A change that packing would not make smaller
    /// stays plain. With `merge`, the changes that are packed already move
    /// into the new packed file too, and the older packed files are deleted.
    /// So the packed files then hold no change that a cut took off. Returns
    /// how many changes were packed now.
    pub fn pack(&self, keep: u64, merge: bool) -> Result<usize> {
        let mut index = self.refreshed()?;
        let lines = index.lines.clone();
        // A line takes its bytes and its newline.
        let taken = |i: usize| lines[i].end - lines[i].start + 1;
        let mut first_kept = lines.len();
        let mut kept = 0u64;
        while first_kept > 0 && kept + taken(first_kept - 1) <= keep {
            first_kept -= 1;
            kept += taken(first_kept);
        }
        let mut source = File::open(&self.path)?;
        let mut plan = Vec::with_capacity(lines.len());
        for (i, range) in lines.iter().enumerate() {
            plan.push(self.step(&mut source, range, i, i < first_kept, merge)?);
        }
        let to_pack = plan
            .iter()
            .filter(|s| matches!(s, Step::Pack { .. }))
            .count();
        let moved: Vec<&Stored> = plan
            .iter()
            .filter_map(|s| match s {
                Step::Move { stored, .. } => Some(stored),
                _ => None,
            })
            .collect();
        if to_pack == 0 && (moved.is_empty() || self.packed_whole(&moved)) {
            return Ok(0);
        }

        let name = next_packed_name(&self.path);
        let packed_path = self.path.with_file_name(&name);
        let temporary = self.path.with_file_name(WRITING);
        // A pack that fails, or that packs nothing, leaves no file behind.
        let written = match self.write_packed(&plan, &lines, &mut source, &name, &temporary) {
            Ok(w) if w.packed > 0 || !moved.is_empty() => w,
            other => {
                let _ = fs::remove_file(&temporary);
                let _ = fs::remove_file(&packed_path);
                return other.map(|_| 0);
            }
        };
        fs::rename(&temporary, &self.path)?;
        if written.packed_bytes == 0 {
            let _ = fs::remove_file(&packed_path);
        }
        let packed = written.packed;
        *index = Index {
            key: Some(FileKey::of(&self.path, &fs::metadata(&self.path)?)),
            scanned: written.end,
            lines: written.lines,
        };
        self.leave_lines(&index);
        if merge {
            for (_, other) in packed_files(&self.path) {
                if other != name {
                    let _ = fs::remove_file(self.path.with_file_name(other));
                }
            }
        }
        Ok(packed)
    }

    /// Write the lines of a pack to `temporary`, as `plan` says, with the
    /// changes that it packs or moves in the packed file `name`.
    fn write_packed(
        &self,
        plan: &[Step],
        lines: &[Range<u64>],
        source: &mut File,
        name: &str,
        temporary: &Path,
    ) -> Result<Written> {
        use rayon::prelude::*;
        let size = |i: usize| (lines[i].end - lines[i].start) as usize;
        let mut packed_file = BufWriter::new(File::create(self.path.with_file_name(name))?);
        let mut offset = 0u64;
        let mut out = BufWriter::new(File::create(temporary)?);
        let mut written = Vec::with_capacity(lines.len());
        let mut at = 0u64;
        let mut packed = 0;
        let mut write_line = |out: &mut BufWriter<File>, line: &[u8]| -> Result<()> {
            out.write_all(line)?;
            out.write_all(b"\n")?;
            written.push(at..at + line.len() as u64);
            at += line.len() as u64 + 1;
            Ok(())
        };
        let mut i = 0;
        while i < plan.len() {
            match &plan[i] {
                Step::Keep => {
                    let line = read_at(source, lines[i].start, size(i))?;
                    write_line(&mut out, &line)?;
                    i += 1;
                }
                Step::Move { head, line, stored } => {
                    let bytes = self.packed_bytes(stored, i)?;
                    let stub = packed_line(&line[..*head], name, offset, bytes.len())?;
                    packed_file.write_all(&bytes)?;
                    offset += bytes.len() as u64;
                    write_line(&mut out, &stub)?;
                    i += 1;
                }
                Step::Pack { .. } => {
                    // The plain lines from here on, up to the batch size, are
                    // read in turn and compressed side by side.
                    let mut end = i;
                    let mut batch = 0u64;
                    while end < plan.len()
                        && matches!(plan[end], Step::Pack { .. })
                        && (end == i || batch + size(end) as u64 <= PACK_BATCH)
                    {
                        batch += size(end) as u64;
                        end += 1;
                    }
                    let plain = (i..end)
                        .map(|k| read_at(source, lines[k].start, size(k)))
                        .collect::<Result<Vec<_>>>()?;
                    let compressed = plain
                        .par_iter()
                        .map(|line| compress(line))
                        .collect::<Result<Vec<_>>>()?;
                    for (k, (line, bytes)) in (i..end).zip(plain.iter().zip(compressed)) {
                        let Step::Pack { head } = plan[k] else {
                            continue;
                        };
                        let stub = packed_line(&line[..head], name, offset, bytes.len())?;
                        if stub.len() + bytes.len() < line.len() {
                            packed_file.write_all(&bytes)?;
                            offset += bytes.len() as u64;
                            write_line(&mut out, &stub)?;
                            packed += 1;
                        } else {
                            write_line(&mut out, line)?;
                        }
                    }
                    i = end;
                }
            }
        }
        let packed_file = packed_file.into_inner().map_err(|e| e.into_error())?;
        // The lines that point into the packed file replace the history only
        // once the packed file is on the disk.
        packed_file.sync_all()?;
        drop(packed_file);
        drop(out.into_inner().map_err(|e| e.into_error())?);
        Ok(Written {
            lines: written,
            end: at,
            packed,
            packed_bytes: offset,
        })
    }

    /// What a pack does with line `i` at `range`: pack it when it is plain
    /// and `older` than the changes kept plain, move it when it is packed and
    /// the pack merges, and keep it as it is otherwise. A line whose head
    /// does not end where a written line's head ends (by hand, or by another
    /// build) is kept as it is.
    fn step(
        &self,
        source: &mut File,
        range: &Range<u64>,
        i: usize,
        older: bool,
        merge: bool,
    ) -> Result<Step> {
        let len = (range.end - range.start) as usize;
        let prefix = read_at(source, range.start, len.min(PREFIX))?;
        let Some(head) = head_end(&prefix) else {
            return Ok(Step::Keep);
        };
        let prefix = if head + PACKED_START.len() > prefix.len() && prefix.len() < len {
            read_at(source, range.start, len.min(head + PACKED_START.len()))?
        } else {
            prefix
        };
        if !prefix[head..].starts_with(PACKED_START) {
            // A plain line is packed only when its head reads on its own, so
            // that a listing reads the packed line as it read the plain one.
            // A line with its members in another order is kept as it is.
            // A short line, read whole here, is packed only when packing
            // makes it shorter. So a pack never runs for lines that would
            // all stay as they are.
            let packs = older
                && head_reads(&prefix[..head])
                && (prefix.len() < len || packing_shrinks(&prefix, head)?);
            return Ok(if packs {
                Step::Pack { head }
            } else {
                Step::Keep
            });
        }
        if !merge {
            return Ok(Step::Keep);
        }
        let line = if prefix.len() == len {
            prefix
        } else {
            read_at(source, range.start, len)?
        };
        match packed_ref(&line) {
            Ok(Some((head, stored))) => Ok(Step::Move { head, line, stored }),
            Ok(None) => Ok(Step::Keep),
            Err(e) => Err(self.invalid(i, &e)),
        }
    }

    /// Whether the packed changes in `moved` already lie in one packed file
    /// that holds nothing else, so that merging would write it again as it is.
    fn packed_whole(&self, moved: &[&Stored]) -> bool {
        let files = packed_files(&self.path);
        let [(_, only)] = files.as_slice() else {
            return false;
        };
        let held: u64 = moved
            .iter()
            .map(|Stored::Packed { file, length, .. }| (file == only).then_some(*length))
            .sum::<Option<u64>>()
            .unwrap_or(u64::MAX);
        fs::metadata(self.path.with_file_name(only)).is_ok_and(|m| m.len() == held)
    }

    /// The line itself, or for a packed line, the line as it was before it
    /// was packed.
    fn unpacked(&self, line: Vec<u8>, index: usize) -> Result<Vec<u8>> {
        let (head, stored) = match packed_ref(&line) {
            Ok(Some(found)) => found,
            Ok(None) => return Ok(line),
            Err(e) => return Err(self.invalid(index, &e)),
        };
        let packed = self.packed_bytes(&stored, index)?;
        let Stored::Packed { file, .. } = &stored;
        let mut whole = Vec::new();
        let unpacked = brotli::BrotliDecompress(&mut packed.as_slice(), &mut whole);
        if unpacked.is_err() || !whole.starts_with(&line[..head]) {
            return Err(Error::new(
                ErrorCode::Format,
                format!(
                    "history line {} does not match the change packed for it in {file}",
                    index + 1
                ),
            )
            .with_detail("path", self.path.display().to_string())
            .with_hint(PACKED_HINT));
        }
        Ok(whole)
    }

    /// The compressed bytes of the packed change that `stored` names, for
    /// history line `index`.
    fn packed_bytes(&self, stored: &Stored, index: usize) -> Result<Vec<u8>> {
        let Stored::Packed {
            file,
            offset,
            length,
        } = stored;
        let read = || -> std::io::Result<Vec<u8>> {
            if packed_number(file).is_none() {
                return Err(std::io::Error::new(
                    ErrorKind::InvalidData,
                    "that is not the name of a packed file",
                ));
            }
            let mut source = File::open(self.path.with_file_name(file))?;
            source.seek(SeekFrom::Start(*offset))?;
            let mut bytes = vec![0; *length as usize];
            source.read_exact(&mut bytes)?;
            Ok(bytes)
        };
        read().map_err(|e| {
            Error::new(
                ErrorCode::Format,
                format!(
                    "history line {} keeps its change packed in {file}, which cannot be read: {e}",
                    index + 1
                ),
            )
            .with_detail("path", self.path.display().to_string())
            .with_hint(PACKED_HINT)
        })
    }

    /// A line that has the shape of a packed line, but whose reference
    /// cannot be read.
    fn invalid(&self, index: usize, why: &str) -> Error {
        Error::new(
            ErrorCode::Format,
            format!("history line {} is not valid: {why}", index + 1),
        )
        .with_detail("path", self.path.display().to_string())
    }

    /// The entries in `range`, oldest first, parsed whole; a range past the
    /// end gives what there is.
    pub fn entries(&self, range: Range<usize>) -> Result<Vec<HistoryEntry>> {
        let count = self.count()?;
        (range.start.min(count)..range.end.min(count))
            .map(|i| self.entry(i))
            .collect()
    }

    /// Every entry, oldest first, parsed whole. Compaction and a rebuild read
    /// the history this way. A gigabyte of history takes seconds to parse,
    /// so a listing or a poll calls [`Self::head`] instead.
    pub fn all(&self) -> Result<Vec<HistoryEntry>> {
        let count = self.count()?;
        self.entries(0..count)
    }

    /// Who made the change at `index` and what it did, without its ops.
    /// Only the start of the line is read, where the head lies. A line whose
    /// head runs past it is read whole.
    pub fn head(&self, index: usize) -> Result<HistoryHead> {
        let start = self.line_start(index, PREFIX)?;
        if let Some(at) = head_end(&start)
            && let Ok(head) = parse_head(&start[..at + OPS_START.len()], index, &self.path)
        {
            return Ok(head);
        }
        let line = self.line(index)?;
        parse_head(&line, index, &self.path)
    }

    /// The heads of the entries in `range`, oldest first.
    pub fn heads(&self, range: Range<usize>) -> Result<Vec<HistoryHead>> {
        let count = self.count()?;
        (range.start.min(count)..range.end.min(count))
            .map(|i| self.head(i))
            .collect()
    }

    /// Append `entries` as new lines, one write per line, so that a reader
    /// never sees half an entry. A half line that a crashed writer left is
    /// cut off first.
    pub fn append(&self, entries: &[HistoryEntry]) -> Result<()> {
        let mut index = self.refreshed()?;
        // The cut goes through a handle of its own: on Windows a handle
        // opened to append may not change the file's length, and the cut
        // failed with "Access is denied", so no change could be recorded
        // after a crashed writer's half line (2026-11-17).
        if fs::metadata(&self.path).is_ok_and(|meta| meta.len() != index.scanned) {
            OpenOptions::new()
                .write(true)
                .open(&self.path)?
                .set_len(index.scanned)?;
        }
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        for entry in entries {
            let line = line_of(entry)?;
            file.write_all(&line)?;
            let start = index.scanned;
            let end = start + line.len() as u64;
            index.scanned = end;
            index.lines.push(start..end - 1);
        }
        // A file that did not exist got its key when its first line was
        // written.
        if index.key.is_none() {
            index.key = Some(FileKey::of(&self.path, &fs::metadata(&self.path)?));
        }
        self.leave_lines(&index);
        Ok(())
    }

    /// Leave the boundaries beside the history for the next process (see
    /// the module). If this fails, the next process has to scan the file
    /// once, but the change that was just written is never lost.
    fn leave_lines(&self, index: &Index) {
        let temporary = self.path.with_file_name(LINES_WRITING);
        let _ = fs::write(&temporary, index.text())
            .and_then(|()| fs::rename(&temporary, self.path.with_file_name(LINES)));
    }

    /// The boundaries that a writer left beside the history, when they
    /// belong to this very file: same inode and birth time, and every line
    /// still ends where it did. A fresh process starts from these instead of
    /// scanning the whole file. `None` otherwise.
    fn lines_left(&self, meta: &fs::Metadata, key: FileKey) -> Option<Index> {
        let text = fs::read_to_string(self.path.with_file_name(LINES)).ok()?;
        let left = Index::parse(&text)?;
        if !left.key.is_some_and(|k| k.matches(key)) || left.scanned > meta.len() {
            return None;
        }
        // The last line still ends where it did, so the file was not cut
        // below that line and written again under the same key.
        if left.scanned > 0 {
            let mut file = File::open(&self.path).ok()?;
            file.seek(SeekFrom::Start(left.scanned - 1)).ok()?;
            let mut last = [0u8; 1];
            file.read_exact(&mut last).ok()?;
            if last[0] != b'\n' {
                return None;
            }
        }
        Some(left)
    }

    /// Keep the first `keep` entries, then write `entries`. A change after an
    /// undo writes the file this way, without the undone entries. The file
    /// is written again beside itself and renamed into place.
    pub fn cut_and_append(&self, keep: usize, entries: &[HistoryEntry]) -> Result<()> {
        let mut index = self.refreshed()?;
        let keep = keep.min(index.lines.len());
        let prefix = index.lines.get(keep).map_or(index.scanned, |r| r.start);
        let temporary = self.path.with_file_name(WRITING);
        let mut out = File::create(&temporary)?;
        let mut lines = index.lines[..keep].to_vec();
        let mut at = copy_bytes(&self.path, 0..prefix, &mut out)?;
        for entry in entries {
            let line = line_of(entry)?;
            out.write_all(&line)?;
            lines.push(at..at + line.len() as u64 - 1);
            at += line.len() as u64;
        }
        drop(out);
        fs::rename(&temporary, &self.path)?;
        *index = Index {
            key: Some(FileKey::of(&self.path, &fs::metadata(&self.path)?)),
            scanned: at,
            lines,
        };
        self.leave_lines(&index);
        Ok(())
    }

    /// Write the entries from `first` on again as `replaced`, and keep every
    /// other line as it is. An undo writes the changes that it took back
    /// this way, and a redo the changes that it made again.
    pub fn replace(&self, first: usize, replaced: &[HistoryEntry]) -> Result<()> {
        let mut index = self.refreshed()?;
        let count = index.lines.len();
        // The guard also refuses an empty `replaced` at the end of the file:
        // there is no line #first to start from, and nothing to write.
        if first >= count || first + replaced.len() > count {
            return Err(Error::new(
                ErrorCode::Internal,
                format!(
                    "history has {count} entries, not the {} to write again from #{first}",
                    replaced.len()
                ),
            ));
        }
        let prefix = index.lines[first].start;
        let suffix = match first + replaced.len() {
            end if end < count => index.lines[end].start,
            _ => index.scanned,
        };
        let temporary = self.path.with_file_name(WRITING);
        let mut out = File::create(&temporary)?;
        let mut lines = index.lines[..first].to_vec();
        let mut at = copy_bytes(&self.path, 0..prefix, &mut out)?;
        for entry in replaced {
            let line = line_of(entry)?;
            out.write_all(&line)?;
            lines.push(at..at + line.len() as u64 - 1);
            at += line.len() as u64;
        }
        let shift = at as i128 - suffix as i128;
        at += copy_bytes(&self.path, suffix..index.scanned, &mut out)?;
        lines.extend(index.lines[first + replaced.len()..].iter().map(|r| {
            let start = (r.start as i128 + shift) as u64;
            let end = (r.end as i128 + shift) as u64;
            start..end
        }));
        drop(out);
        fs::rename(&temporary, &self.path)?;
        *index = Index {
            key: Some(FileKey::of(&self.path, &fs::metadata(&self.path)?)),
            scanned: at,
            lines,
        };
        self.leave_lines(&index);
        Ok(())
    }

    /// The bytes of line `index`, read now. The file must still be the one
    /// that the index was read from.
    fn line(&self, index: usize) -> Result<Vec<u8>> {
        self.line_start(index, usize::MAX)
    }

    /// The first `most` bytes of line `index`, or all of it when it is
    /// shorter.
    fn line_start(&self, index: usize, most: usize) -> Result<Vec<u8>> {
        let range = {
            let guard = self.refreshed()?;
            guard.lines.get(index).cloned().ok_or_else(|| {
                Error::new(
                    ErrorCode::Internal,
                    format!(
                        "history has {} entries, no entry at {index}",
                        guard.lines.len()
                    ),
                )
            })?
        };
        let mut file = File::open(&self.path)?;
        file.seek(SeekFrom::Start(range.start))?;
        let mut bytes = vec![0; ((range.end - range.start) as usize).min(most)];
        file.read_exact(&mut bytes).map_err(|e| self.moved(e))?;
        Ok(bytes)
    }

    /// A read that ran past the end of the file. Another process wrote the
    /// history again while the reader used it: a cut, a pack or a compaction.
    fn moved(&self, e: std::io::Error) -> Error {
        Error::new(
            ErrorCode::Format,
            format!("the history changed while it was being read: {e}"),
        )
        .with_detail("path", self.path.display().to_string())
        .with_hint("Try again.")
    }

    /// The index, brought up to date with the file. Nothing is read when the
    /// file is as it was. Only the new lines are read when it was appended
    /// to, and every line when it was written again.
    fn refreshed(&self) -> Result<MutexGuard<'_, Index>> {
        let mut index = self.index.lock().unwrap_or_else(|e| e.into_inner());
        let meta = match fs::metadata(&self.path) {
            Ok(meta) => meta,
            Err(e) if e.kind() == ErrorKind::NotFound => {
                *index = Index::default();
                return Ok(index);
            }
            Err(e) => return Err(e.into()),
        };
        let key = FileKey::of(&self.path, &meta);
        if !index.key.is_some_and(|k| k.matches(key)) || meta.len() < index.scanned {
            // A file not read yet, or written again since: start from the
            // boundaries that a writer left for it, or else from its first
            // byte.
            *index = self.lines_left(&meta, key).unwrap_or(Index {
                key: Some(key),
                scanned: 0,
                lines: Vec::new(),
            });
        }
        if meta.len() == index.scanned {
            return Ok(index);
        }
        let mut file = File::open(&self.path)?;
        file.seek(SeekFrom::Start(index.scanned))?;
        let mut reader = BufReader::with_capacity(1 << 20, file);
        let mut line = Vec::new();
        loop {
            line.clear();
            let start = index.scanned;
            let read = reader.read_until(b'\n', &mut line)? as u64;
            // The end, or a line that another process is still writing: read
            // it again next time, from its start.
            if read == 0 || line.last() != Some(&b'\n') {
                break;
            }
            index.scanned = start + read;
            if line.iter().all(u8::is_ascii_whitespace) {
                continue;
            }
            index.lines.push(start..start + read - 1);
        }
        Ok(index)
    }
}

/// An entry as one line of the file, newline included.
fn line_of(entry: &HistoryEntry) -> Result<Vec<u8>> {
    let mut line =
        serde_json::to_vec(entry).map_err(|e| Error::new(ErrorCode::Internal, e.to_string()))?;
    line.push(b'\n');
    Ok(line)
}

/// Copy the bytes of `path` in `range` to `out`, and return how many were
/// copied.
fn copy_bytes(path: &Path, range: Range<u64>, out: &mut File) -> Result<u64> {
    if range.end <= range.start {
        return Ok(0);
    }
    let mut file = File::open(path)?;
    file.seek(SeekFrom::Start(range.start))?;
    let mut part = file.take(range.end - range.start);
    Ok(std::io::copy(&mut part, out)?)
}

/// `{"id":…,"at":…,"actor":"…","summary":"…"` (and where the change was
/// carried from) ends where the ops start. The bytes `,"op":` cannot lie
/// inside a JSON string, because its quotes would be escaped there. So the
/// first occurrence of these bytes ends the head.
const OPS_START: &[u8] = b",\"op\":";

/// Where the head of `line` ends (see [`OPS_START`]), when the line has
/// that shape.
fn head_end(line: &[u8]) -> Option<usize> {
    line.windows(OPS_START.len()).position(|w| w == OPS_START)
}

/// Whether `head`, the start of a line up to where its ops start, reads as
/// a head by itself (see [`parse_head`]).
fn head_reads(head: &[u8]) -> bool {
    let mut head = head.to_vec();
    head.push(b'}');
    serde_json::from_slice::<HistoryHead>(&head).is_ok()
}

/// Whether packing `line`, whose head ends at `head`, makes it shorter,
/// even with the longest reference that a packed line can hold.
fn packing_shrinks(line: &[u8], head: usize) -> Result<bool> {
    let compressed = compress(line)?;
    let longest = format!("history.{}.packed", u64::MAX);
    let packed = packed_line(&line[..head], &longest, u64::MAX, compressed.len())?;
    Ok(packed.len() + compressed.len() < line.len())
}

/// What a pack does with one line of the history.
enum Step {
    /// Write it again as it is.
    Keep,
    /// A plain line whose head ends at `head`: compress it into the new
    /// packed file.
    Pack { head: usize },
    /// A packed line: copy its compressed bytes into the new packed file,
    /// and point the line there.
    Move {
        head: usize,
        line: Vec<u8>,
        stored: Stored,
    },
}

/// What a pack wrote: the new lines and where each lies, where the last one
/// ends, how many changes it packed, and how many bytes it put in the
/// packed file.
struct Written {
    lines: Vec<Range<u64>>,
    end: u64,
    packed: usize,
    packed_bytes: u64,
}

/// The next step for a history whose packed file cannot be read.
const PACKED_HINT: &str = "Copy the font's whole .loveletter folder with the font: its packed files hold the older changes. If another process was compacting the history, try again.";

/// Where the head of a packed line ends, and where the rest of its change
/// lies. `Ok(None)` for a line that holds its change whole. `Err` for a line
/// that starts like a packed line, but whose reference cannot be read.
fn packed_ref(line: &[u8]) -> std::result::Result<Option<(usize, Stored)>, String> {
    let Some(head) = head_end(line).filter(|&at| line[at..].starts_with(PACKED_START)) else {
        return Ok(None);
    };
    let reference = line
        .get(head + OPS_START.len()..line.len() - 1)
        .ok_or("the packed line is cut short")?;
    serde_json::from_slice(reference)
        .map(|stored| Some((head, stored)))
        .map_err(|e| e.to_string())
}

/// The packed line for a change: its `head` as it was, then where the rest
/// of it lies.
fn packed_line(head: &[u8], file: &str, offset: u64, length: usize) -> Result<Vec<u8>> {
    let stored = Stored::Packed {
        file: file.to_owned(),
        offset,
        length: length as u64,
    };
    let mut line = head.to_vec();
    line.extend_from_slice(OPS_START);
    serde_json::to_writer(&mut line, &stored)
        .map_err(|e| Error::new(ErrorCode::Internal, e.to_string()))?;
    line.push(b'}');
    Ok(line)
}

/// `line` compressed on its own, as a packed file holds it.
fn compress(line: &[u8]) -> Result<Vec<u8>> {
    let params = brotli::enc::BrotliEncoderParams {
        quality: PACK_QUALITY,
        lgwin: PACK_WINDOW,
        size_hint: line.len(),
        ..Default::default()
    };
    let mut out = Vec::with_capacity(line.len() / 3);
    brotli::enc::BrotliCompress(&mut &line[..], &mut out, &params)?;
    Ok(out)
}

/// `len` bytes of `file` from `start`.
fn read_at(file: &mut File, start: u64, len: usize) -> Result<Vec<u8>> {
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = vec![0; len];
    file.read_exact(&mut bytes)?;
    Ok(bytes)
}

/// The number in the name of a packed file, `history.<n>.packed`. `None`
/// for any other name, so that a line can never point outside the folder.
fn packed_number(name: &str) -> Option<u64> {
    name.strip_prefix("history.")?
        .strip_suffix(".packed")?
        .parse()
        .ok()
        .filter(|_| !name.contains(['/', '\\']))
}

/// The packed files beside the history at `path`, by number.
fn packed_files(path: &Path) -> Vec<(u64, String)> {
    let Some(dir) = path.parent() else {
        return Vec::new();
    };
    let mut files: Vec<(u64, String)> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            Some((packed_number(&name)?, name))
        })
        .collect();
    files.sort();
    files
}

/// A name for a new packed file: one past the highest number in use.
fn next_packed_name(path: &Path) -> String {
    let next = packed_files(path).last().map_or(1, |(n, _)| n + 1);
    format!("history.{next}.packed")
}

fn parse_head(line: &[u8], index: usize, path: &Path) -> Result<HistoryHead> {
    let cut = head_end(line).map(|at| {
        let mut head = line[..at].to_vec();
        head.push(b'}');
        head
    });
    if let Some(head) = cut
        && let Ok(head) = serde_json::from_slice::<HistoryHead>(&head)
    {
        return Ok(head);
    }
    // A line that was not written in this shape (by hand, or by another
    // build) is read whole.
    parse_entry(line, index, path).map(|e| HistoryHead::from(&e))
}

fn parse_entry(line: &[u8], index: usize, path: &Path) -> Result<HistoryEntry> {
    serde_json::from_slice(line).map_err(|e| {
        // A member that this build does not know (a stroke role, an op)
        // means that a newer build wrote the history. This is reported as a
        // version skew, the same way the font's lib reports one, not as a
        // corrupt file.
        let text = e.to_string();
        match crate::error::unknown_member(&text) {
            Some(member) => Error::new(
                ErrorCode::NewerFormat,
                format!(
                    "the font was likely written by a newer Loveletter: this build does not know the member `{member}` in history line {}",
                    index + 1
                ),
            )
            .with_hint(crate::error::NEWER_FORMAT_HINT)
            .with_detail("serde", text),
            None => Error::new(
                ErrorCode::Format,
                format!("history line {} is not valid: {text}", index + 1),
            ),
        }
        .with_detail("path", path.display().to_string())
    })
}

// Why not the CLI or the UI: these tests append to the history, cut it, write it again and
// leave half a line under a reader, as another process would. No reply or window shows which
// lines the reader parsed; the CLI and the apps show only that the right change is named.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::ops::Op;

    fn entry(id: u64, summary: &str) -> HistoryEntry {
        HistoryEntry {
            id,
            at: 1_000 + id,
            actor: "cli".into(),
            summary: summary.into(),
            carried_from: None,
            op: Op::SetBrief {
                brief: format!("brief {id}"),
            },
            inverse: Op::SetBrief {
                brief: String::new(),
            },
            ink_places: Default::default(),
            redo: None,
        }
    }

    #[test]
    fn heads_are_read_without_parsing_the_ops() {
        let dir = tempfile::tempdir().unwrap();
        let history = HistoryFile::new(dir.path().join("history.jsonl"));
        assert_eq!(history.count().unwrap(), 0);
        history
            .append(&[entry(1, "first"), entry(2, "second")])
            .unwrap();
        assert_eq!(history.count().unwrap(), 2);
        let head = history.head(1).unwrap();
        assert_eq!(head.id, 2);
        assert_eq!(head.summary, "second");
        assert_eq!(head.actor, "cli");
        assert_eq!(history.entry(0).unwrap(), entry(1, "first"));
        // A head whose summary contains the ops' key is still cut at the
        // right place.
        history
            .append(&[entry(3, r#"a summary with ,"op": in it"#)])
            .unwrap();
        assert_eq!(
            history.head(2).unwrap().summary,
            r#"a summary with ,"op": in it"#
        );
        assert_eq!(history.entry(2).unwrap().id, 3);
    }

    #[test]
    fn another_processs_append_cut_and_rewrite_are_followed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.jsonl");
        let writer = HistoryFile::new(path.clone());
        let reader = HistoryFile::new(path.clone());
        writer.append(&[entry(1, "one"), entry(2, "two")]).unwrap();
        assert_eq!(reader.count().unwrap(), 2);
        // Appended to: the new line is read, the old ones are not re-read.
        writer.append(&[entry(3, "three")]).unwrap();
        assert_eq!(reader.count().unwrap(), 3);
        assert_eq!(reader.head(2).unwrap().summary, "three");
        // Cut after an undo and appended to: a new file, which is read
        // again.
        writer.cut_and_append(1, &[entry(2, "two again")]).unwrap();
        assert_eq!(reader.count().unwrap(), 2);
        assert_eq!(reader.head(1).unwrap().summary, "two again");
        assert_eq!(reader.entry(0).unwrap().summary, "one");
        // A cut back to the same length, with other bytes: still told
        // apart.
        writer.cut_and_append(1, &[entry(2, "two AGAIN")]).unwrap();
        assert_eq!(reader.head(1).unwrap().summary, "two AGAIN");
        // Written again whole.
        writer
            .cut_and_append(0, &[entry(1, "uno"), entry(2, "dos"), entry(3, "tres")])
            .unwrap();
        assert_eq!(reader.count().unwrap(), 3);
        assert_eq!(reader.head(0).unwrap().summary, "uno");
        assert_eq!(reader.head(2).unwrap().summary, "tres");
    }

    #[test]
    fn entries_in_the_middle_are_written_again_and_the_rest_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.jsonl");
        let history = HistoryFile::new(path.clone());
        history
            .append(&[entry(1, "a"), entry(2, "b"), entry(3, "c"), entry(4, "d")])
            .unwrap();
        history
            .replace(1, &[entry(2, "b, with marks"), entry(3, "c, with marks")])
            .unwrap();
        let reader = HistoryFile::new(path);
        assert_eq!(
            reader
                .heads(0..9)
                .unwrap()
                .iter()
                .map(|h| h.summary.as_str())
                .collect::<Vec<_>>(),
            ["a", "b, with marks", "c, with marks", "d"]
        );
        // The writer's own index moved with the bytes.
        assert_eq!(history.entry(3).unwrap().summary, "d");
        assert_eq!(history.entry(1).unwrap().summary, "b, with marks");
    }

    #[test]
    fn a_replacement_past_the_last_entry_is_refused_not_written() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.jsonl");
        let history = HistoryFile::new(path.clone());
        history.append(&[entry(1, "a"), entry(2, "b")]).unwrap();
        // Nothing to write from the line after the last: refused, not a
        // read past the end of the index.
        assert!(history.replace(2, &[]).is_err());
        // Two entries from #1 would run past the two the file has.
        assert!(history.replace(1, &[entry(2, "b"), entry(3, "c")]).is_err());
        let reader = HistoryFile::new(path);
        assert_eq!(reader.count().unwrap(), 2);
        assert_eq!(reader.head(1).unwrap().summary, "b");
    }

    #[test]
    fn a_fresh_process_starts_from_the_boundaries_the_writer_left() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.jsonl");
        let writer = HistoryFile::new(path.clone());
        writer.append(&[entry(1, "one"), entry(2, "two")]).unwrap();
        assert!(path.with_file_name(LINES).exists());
        // The first line is written over in place with newlines only, at
        // its old length. A reader that scanned the file would count each
        // newline as a line. A reader that starts from the boundaries left
        // by the writer never reads that line.
        let first = writer.line(0).unwrap();
        let mut file = OpenOptions::new().write(true).open(&path).unwrap();
        file.write_all(&vec![b'\n'; first.len()]).unwrap();
        drop(file);
        let reader = HistoryFile::new(path.clone());
        assert_eq!(reader.count().unwrap(), 2);
        assert_eq!(reader.head(1).unwrap().summary, "two");
        // Another fresh process appends from the boundaries too, and the
        // reader reads only what was appended.
        HistoryFile::new(path.clone())
            .append(&[entry(3, "three")])
            .unwrap();
        assert_eq!(reader.count().unwrap(), 3);
        assert_eq!(reader.head(2).unwrap().summary, "three");
        // A build that leaves no boundaries writes the history again (a new
        // file renamed into place). Readers do not use the old boundaries
        // for that file.
        let temporary = path.with_file_name("history.jsonl.other");
        let mut out = File::create(&temporary).unwrap();
        for e in [
            entry(1, "uno"),
            entry(2, "dos"),
            entry(3, "tres"),
            entry(4, "cuatro"),
        ] {
            out.write_all(&line_of(&e).unwrap()).unwrap();
        }
        drop(out);
        fs::rename(&temporary, &path).unwrap();
        let fresh = HistoryFile::new(path.clone());
        assert_eq!(fresh.count().unwrap(), 4);
        assert_eq!(fresh.head(0).unwrap().summary, "uno");
        assert_eq!(reader.count().unwrap(), 4);
        // Boundaries that were cut short, or that belong to a file longer
        // than this one, are ignored too.
        fs::write(path.with_file_name(LINES), "garbage\n").unwrap();
        assert_eq!(HistoryFile::new(path.clone()).count().unwrap(), 4);
        let mut long = fresh.refreshed().unwrap().clone();
        long.scanned += 100;
        fs::write(path.with_file_name(LINES), long.text()).unwrap();
        assert_eq!(HistoryFile::new(path).count().unwrap(), 4);
    }

    #[test]
    fn a_half_written_last_line_waits_and_blank_lines_are_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.jsonl");
        let history = HistoryFile::new(path.clone());
        history.append(&[entry(1, "whole")]).unwrap();
        let mut file = OpenOptions::new().append(true).open(&path).unwrap();
        file.write_all(b"\n   \n{\"id\":2,\"at\":1002,\"actor\":\"cli\",\"summ")
            .unwrap();
        drop(file);
        let reader = HistoryFile::new(path.clone());
        assert_eq!(reader.count().unwrap(), 1);
        // The rest arrives: now it is an entry.
        let mut file = OpenOptions::new().append(true).open(&path).unwrap();
        file.write_all(b"ary\":\"late\",\"op\":{\"op\":\"set_brief\",\"brief\":\"\"},\"inverse\":{\"op\":\"set_brief\",\"brief\":\"\"}}\n")
            .unwrap();
        drop(file);
        assert_eq!(reader.count().unwrap(), 2);
        assert_eq!(reader.head(1).unwrap().summary, "late");
        // An append by this writer cuts off a half line that nobody
        // finished.
        let mut file = OpenOptions::new().append(true).open(&path).unwrap();
        file.write_all(b"{\"id\":3,").unwrap();
        drop(file);
        history.append(&[entry(3, "third")]).unwrap();
        assert_eq!(reader.count().unwrap(), 3);
        assert_eq!(reader.entry(2).unwrap().summary, "third");
    }

    /// An entry whose line is long enough for packing to pay: a brief of
    /// some kilobytes, as a change that drew many glyphs holds outlines.
    fn long_entry(id: u64, summary: &str) -> HistoryEntry {
        let mut e = entry(id, summary);
        e.op = Op::SetBrief {
            brief: (0..400).map(|i| format!("M{id},{i} L{i},{id} ")).collect(),
        };
        e
    }

    fn packed_names(dir: &Path) -> Vec<String> {
        packed_files(&dir.join("history.jsonl"))
            .into_iter()
            .map(|(_, name)| name)
            .collect()
    }

    // Unit: which lines a pack packs, and what it leaves in the file, show
    // only in the files. The CLI shows that the history is smaller and that
    // undo still reaches the same font.
    #[test]
    fn older_changes_are_packed_and_read_back_whole() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.jsonl");
        let history = HistoryFile::new(path.clone());
        let entries: Vec<HistoryEntry> = (1..=4)
            .map(|id| long_entry(id, &format!("change {id}")))
            .collect();
        history.append(&entries).unwrap();
        let heads = history.heads(0..4).unwrap();
        let plain = fs::metadata(&path).unwrap().len();
        let newest = line_of(&entries[3]).unwrap().len() as u64;
        // Keep room for the newest line only: the three before it are packed.
        assert_eq!(history.pack(newest, false).unwrap(), 3);
        assert_eq!(packed_names(dir.path()), ["history.1.packed"]);
        assert!(
            history.bytes() < plain / 2,
            "{} of {plain}",
            history.bytes()
        );
        let text = fs::read_to_string(&path).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert!(lines[0].contains(r#""op":{"op":"packed","file":"history.1.packed""#));
        assert!(lines[3].contains("set_brief"), "the newest stays plain");
        // This process and a fresh one read the same entries and heads.
        for reader in [&history, &HistoryFile::new(path.clone())] {
            assert_eq!(reader.count().unwrap(), 4);
            assert_eq!(reader.heads(0..4).unwrap(), heads);
            assert_eq!(reader.all().unwrap(), entries);
        }
        // A second pack finds nothing more to pack.
        assert_eq!(history.pack(newest, false).unwrap(), 0);
        assert_eq!(packed_names(dir.path()), ["history.1.packed"]);
    }

    #[test]
    fn a_packed_history_is_cut_written_again_and_merged() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.jsonl");
        let history = HistoryFile::new(path.clone());
        let mut entries: Vec<HistoryEntry> = (1..=4)
            .map(|id| long_entry(id, &format!("change {id}")))
            .collect();
        history.append(&entries).unwrap();
        assert_eq!(history.pack(0, false).unwrap(), 4);
        // A change after undoing two: the cut keeps the packed lines.
        entries.truncate(2);
        entries.push(long_entry(3, "change 3 again"));
        history.cut_and_append(2, &entries[2..]).unwrap();
        assert_eq!(history.all().unwrap(), entries);
        // An undo that writes a packed change again writes it plain.
        entries[1].summary = "change 2, with marks".into();
        history.replace(1, &entries[1..2]).unwrap();
        assert_eq!(history.all().unwrap(), entries);
        // The next pack makes a second packed file beside the first.
        assert_eq!(history.pack(0, false).unwrap(), 2);
        assert_eq!(
            packed_names(dir.path()),
            ["history.1.packed", "history.2.packed"]
        );
        // Merging moves every packed change into one new file. The bodies
        // of the changes that were cut off or written again are gone with
        // the old files.
        let before = history.bytes();
        assert_eq!(history.pack(0, true).unwrap(), 0);
        assert_eq!(packed_names(dir.path()), ["history.3.packed"]);
        assert!(history.bytes() < before);
        assert_eq!(HistoryFile::new(path.clone()).all().unwrap(), entries);
        // A merge of one file that holds nothing else writes nothing, even
        // beside a short change that packing would not make shorter.
        entries.push(entry(4, "short"));
        history.append(&entries[3..]).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert_eq!(history.pack(0, true).unwrap(), 0);
        assert_eq!(packed_names(dir.path()), ["history.3.packed"]);
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
        // An append after the merge goes on the end, plain.
        entries.push(long_entry(5, "change 5"));
        history.append(&entries[4..]).unwrap();
        assert_eq!(history.all().unwrap(), entries);
    }

    // Unit: a build that predates packing cannot run in this test, so its
    // view is checked against the parse it uses: the head, then the whole
    // entry.
    #[test]
    fn an_older_build_lists_a_packed_change_and_refuses_to_read_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.jsonl");
        let history = HistoryFile::new(path.clone());
        history.append(&[long_entry(1, "change 1")]).unwrap();
        history.pack(0, false).unwrap();
        let line = history.line(0).unwrap();
        assert_eq!(parse_head(&line, 0, &path).unwrap().summary, "change 1");
        let err = parse_entry(&line, 0, &path).unwrap_err();
        assert_eq!(err.code, ErrorCode::NewerFormat, "{err:?}");
        assert!(err.message.contains("`packed`"), "{}", err.message);
    }

    #[test]
    fn a_missing_packed_file_is_named_with_the_next_step() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.jsonl");
        let history = HistoryFile::new(path.clone());
        history.append(&[long_entry(1, "change 1")]).unwrap();
        history.pack(0, false).unwrap();
        fs::remove_file(dir.path().join("history.1.packed")).unwrap();
        // The head still reads, from the line itself.
        assert_eq!(history.head(0).unwrap().summary, "change 1");
        let err = history.entry(0).unwrap_err();
        assert_eq!(err.code, ErrorCode::Format);
        assert!(err.message.contains("history.1.packed"), "{}", err.message);
        assert_eq!(err.hint.as_deref(), Some(PACKED_HINT));
        // A merge that cannot read it fails, and leaves the history as it was
        // with no file of its own behind.
        let text = fs::read_to_string(&path).unwrap();
        assert!(history.pack(0, true).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
        assert!(packed_names(dir.path()).is_empty());
        assert!(!dir.path().join(WRITING).exists());
        // A line that points outside the folder is refused, not followed.
        let line = String::from_utf8(history.line(0).unwrap()).unwrap();
        let outside = line.replace("history.1.packed", "../history.1.packed");
        fs::write(&path, outside + "\n").unwrap();
        let err = HistoryFile::new(path).entry(0).unwrap_err();
        assert!(
            err.message.contains("not the name of a packed file"),
            "{}",
            err.message
        );
    }

    #[test]
    fn a_change_that_packing_would_not_shrink_stays_plain() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.jsonl");
        let history = HistoryFile::new(path.clone());
        history.append(&[entry(1, "short")]).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert_eq!(history.pack(0, false).unwrap(), 0);
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
        assert!(packed_names(dir.path()).is_empty());
        // Nor is a line whose members stand in another order, as a person or
        // another tool may write it: its head does not end where its ops
        // start, so a packed line could not keep it.
        let mut line: serde_json::Value =
            serde_json::from_slice(&line_of(&long_entry(2, "reordered")).unwrap()).unwrap();
        let reordered: std::collections::BTreeMap<String, serde_json::Value> =
            serde_json::from_value(line.take()).unwrap();
        let mut file = OpenOptions::new().append(true).open(&path).unwrap();
        file.write_all(&serde_json::to_vec(&reordered).unwrap())
            .unwrap();
        file.write_all(b"\n").unwrap();
        drop(file);
        let text = fs::read_to_string(&path).unwrap();
        assert_eq!(history.pack(0, false).unwrap(), 0);
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
        assert_eq!(history.head(1).unwrap().summary, "reordered");
        assert_eq!(history.entry(1).unwrap(), long_entry(2, "reordered"));
        // Nor does a history that has not grown past the limit pack itself.
        history.append(&[long_entry(3, "long")]).unwrap();
        assert_eq!(history.pack_when_large().unwrap(), 0);
    }

    // Unit: the key's rule for a missing birth time has no surface of its own.
    #[test]
    fn a_key_without_a_birth_time_matches_the_same_inode() {
        let with = super::FileKey {
            ino: 7,
            created: Some(std::time::SystemTime::UNIX_EPOCH),
        };
        let without = super::FileKey {
            ino: 7,
            created: None,
        };
        let other = super::FileKey {
            ino: 8,
            created: None,
        };
        assert!(with.matches(without) && without.matches(with));
        assert!(!with.matches(other) && !without.matches(other));
        let later = super::FileKey {
            ino: 7,
            created: Some(std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1)),
        };
        assert!(!with.matches(later));
    }
}
