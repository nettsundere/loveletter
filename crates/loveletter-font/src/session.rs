//! A session owns one font. It applies ops through `apply`, saves through a
//! `FontStore`, and records every op with its inverse in
//! `.loveletter/history.jsonl` next to the font. Undo works from any process,
//! because the inverses are complete ops, not state held in memory.

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::history::HistoryFile;
pub use crate::history::HistoryHead;
use crate::model::Font;
use crate::ops::{
    Op, Reply, apply, apply_following, outline_redraws_as_recorded, put_back,
    restore_derived_outlines,
};
use crate::{Error, ErrorCode, Result};

/// Where a font is persisted. The format crate implements this for UFO.
pub trait FontStore {
    /// The font as the files hold it, with every outline written in the form
    /// that [`crate::stored_outline`] produces. A session keeps its font in
    /// this form between changes.
    fn load(&self) -> Result<Font>;
    fn save(&self, font: &Font) -> Result<()>;
    /// Save `after` as [`FontStore::save`] would, where `before` is the font
    /// as the files hold it. A store that can tell which files `after`
    /// changes writes only those and compares nothing else. It writes the
    /// file of each glyph that differs, the file of each glyph drawn on one,
    /// and the font's own files as always. A change to one glyph of thousands
    /// therefore costs the writing of a few files, and the files end up as a
    /// whole save would leave them. A store that cannot tell saves the whole
    /// font.
    fn save_changed(&self, before: &Font, after: &Font) -> Result<()> {
        let _ = before;
        self.save(after)
    }
    /// The places read off the ink that the files hold for the glyphs that
    /// `after` changes from `before`, by glyph. These are the anchors that a
    /// build writes for `mark` and `mkmk` (see
    /// [`crate::mark_seating::derived_anchors`]). Only places that differ from
    /// what this build reads off the ink of `before` are returned: places read
    /// off an older drawing, such as a part that an older build drew, or a
    /// base whose file was written again since. The record of a change keeps
    /// them, so that its undo writes them back as they were. A store that
    /// cannot tell returns none.
    fn ink_places_as_written(
        &self,
        before: &Font,
        after: &Font,
    ) -> Result<BTreeMap<String, Vec<crate::model::Anchor>>> {
        let _ = (before, after);
        Ok(BTreeMap::new())
    }
    /// [`FontStore::save_changed`], where each glyph that `ink` names is
    /// written with the places read off its ink (from
    /// [`FontStore::ink_places_as_written`]) instead of reading them again.
    fn save_changed_keeping_ink(
        &self,
        before: &Font,
        after: &Font,
        ink: &BTreeMap<String, Vec<crate::model::Anchor>>,
    ) -> Result<()> {
        let _ = ink;
        self.save_changed(before, after)
    }
    /// The directory that holds the `.loveletter` folder.
    fn root(&self) -> &Path;
    /// Files whose modification proves that the font on disk changed. They
    /// are cheap to stat; a session polls them to notice edits by other
    /// processes.
    fn stamp_paths(&self) -> Vec<PathBuf> {
        Vec::new()
    }
    /// Every file of the font, with the time it was last written and its
    /// size. A session keeps these to tell which files a save by another
    /// process changed. A store that cannot tell returns none, and the
    /// session then reads the whole font after every change.
    fn file_stamps(&self) -> Result<FileStamps> {
        Ok(FileStamps::default())
    }
    /// The font that `font` holds, with the files that changed between
    /// `before` and `after` read again and the rest kept: a few glyphs after
    /// an edit, or the kerning after a kern. Returns `None` when what changed
    /// cannot be read on its own (the font's info or lib, or the set of
    /// glyphs). The session then reads the whole font with
    /// [`FontStore::load`].
    fn load_changed(
        &self,
        font: &Font,
        before: &FileStamps,
        after: &FileStamps,
    ) -> Result<Option<Font>> {
        let _ = (font, before, after);
        Ok(None)
    }
    /// Whether the font was last saved by a build that drew outlines as
    /// lines, so that opening it draws them again as curves (see
    /// [`crate::outline_refit`]). A store that cannot tell returns false.
    fn outlines_predate_curves(&self) -> bool {
        false
    }
    /// Save as [`FontStore::save`] does, and leave the font marked as still
    /// owing its outlines as curves. An undo or a redo writes this way to a
    /// font whose upgrade waits for the next change.
    fn save_owing_curves(&self, font: &Font) -> Result<()> {
        self.save(font)
    }
    /// Carry out a change to the family around the font
    /// ([`Op::RemoveStyle`], [`Op::RestoreStyle`]), which the font itself
    /// does not hold. The session calls this before it records the change,
    /// and again for each undo and redo of it. A store with no family
    /// refuses, and the session records nothing.
    fn change_family(&self, op: &Op) -> Result<()> {
        Err(Error::new(
            ErrorCode::Usage,
            format!("{}: this font is not part of a family", op.summary()),
        )
        .with_hint("Open the font through its .designspace."))
    }
}

/// The actor that an upgrade of a font saved by an older build is recorded as.
pub const UPGRADE_ACTOR: &str = "loveletter";

/// The upgrade that a font saved by an older build is owed. The session makes
/// it in memory when it reads the font, and writes it with the next change,
/// as a separate entry just before that change. Reading never writes.
#[derive(Debug)]
struct Upgrade {
    /// The font as its files hold it.
    stored: Font,
    op: Op,
    inverse: Op,
}

/// The change that took the history from `previous` to `cursor`. This is the
/// entry now on top, or, when the history moved backwards, the entry that was
/// just undone. Only the head of that entry is read.
fn change_between(history: &HistoryFile, previous: u64, cursor: u64) -> Result<Change> {
    let count = history.count()?;
    let top = (cursor as usize).checked_sub(1).filter(|i| *i < count);
    match top {
        Some(top) if cursor >= previous => {
            let head = history.head(top)?;
            Ok(Change {
                actor: head.actor,
                summary: head.summary,
                cursor,
            })
        }
        _ => {
            // The history moved backwards: the entry just undone names the change.
            let undone = ((cursor as usize) < count)
                .then(|| history.head(cursor as usize))
                .transpose()?;
            Ok(Change {
                actor: undone
                    .as_ref()
                    .map_or("unknown".into(), |e| e.actor.clone()),
                summary: undone.map_or("font changed on disk".into(), |e| {
                    format!("undo {}", e.summary)
                }),
                cursor,
            })
        }
    }
}

/// A change another process made to the font, as the history records it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Change {
    /// Which surface made it: `cli`, `gui-macos`, `gui-gtk`, or `unknown`
    /// when the files changed without a history entry.
    pub actor: String,
    pub summary: String,
    /// History position after the change.
    pub cursor: u64,
}

/// The modification time and size of every watched file. Two equal stamps
/// mean that nothing on disk changed.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct Stamp(Vec<Option<(SystemTime, u64)>>);

/// The modification time, size and inode of every file of the font, by
/// path. Once the stamp has changed, these tell which files another process
/// wrote. The inode is there for a file written again in the same instant
/// at the same size: a save renames each file into place, so the new file
/// has a new inode even where the file system keeps coarse times.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FileStamps(pub BTreeMap<PathBuf, (SystemTime, u64, u64)>);

impl FileStamps {
    /// One short text for all the stamps. Two equal digests mean that no
    /// file of the font was written in between. A cache of something derived
    /// from the font's files is keyed by it.
    pub fn digest(&self) -> String {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        let mut mix = |bytes: &[u8]| {
            for byte in bytes {
                hash ^= u64::from(*byte);
                hash = hash.wrapping_mul(0x0100_0000_01b3);
            }
        };
        for (path, (modified, len, ino)) in &self.0 {
            mix(path.as_os_str().as_encoded_bytes());
            let nanos = modified
                .duration_since(SystemTime::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos());
            mix(&nanos.to_le_bytes());
            mix(&len.to_le_bytes());
            mix(&ino.to_le_bytes());
        }
        format!("{hash:016x}")
    }
}

/// Where a change came from when the family carried it to this style: the
/// style that it was made in, and its number in that style's history. Undoing
/// that change in its own style also takes this one back, and each style
/// undoes from its own record (see `loveletter_format::FamilySession::undo`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CarriedFrom {
    pub style: String,
    pub entry: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct HistoryEntry {
    pub id: u64,
    /// Unix seconds.
    pub at: u64,
    /// Which surface made the change: `cli`, `gui-macos`, `gui-gtk`.
    pub actor: String,
    pub summary: String,
    /// The change in another style of the family that this one was carried
    /// from, when the change belongs to the family (see [`CarriedFrom`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub carried_from: Option<CarriedFrom>,
    pub op: Op,
    pub inverse: Op,
    /// The places read off the ink that the files held before the change,
    /// where this build reads them differently (see
    /// [`FontStore::ink_places_as_written`]). Undo writes these back. The
    /// field comes last, so that a read of the entry's head never reads them.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub ink_places: BTreeMap<String, Vec<crate::model::Anchor>>,
    /// The change as its files held it when undo took it back (see
    /// [`AsWritten`]). Redo writes this back. Undo records it, and redo
    /// drops it again, so the history holds it only while the change waits
    /// to be redone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub redo: Option<AsWritten>,
}

/// What one recorded op holds, told without the op itself. An op of a long
/// run (a join, a rebuild) holds thousands of glyphs, so a reader first
/// asks what kind it is, how large it is and which glyphs it names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct RecordedOp {
    /// The op's kind, as its `op` field names it (`set_advance`, `batch`).
    pub kind: String,
    /// The label of a batch that has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// How many ops it is: those inside a batch, or 1.
    pub ops: usize,
    /// The glyphs that the op names, in order and once each.
    pub glyphs: Vec<String>,
    /// Whether the op also reaches glyphs that it does not name (a new pen
    /// or new metrics redraw the whole font).
    pub whole_font: bool,
    /// The op's size as JSON, in bytes. The history may keep it packed.
    pub bytes: usize,
}

impl RecordedOp {
    /// Describe `op`.
    pub fn of(op: &Op) -> Result<Self> {
        let json = serde_json::to_string(op).map_err(|e| {
            Error::new(ErrorCode::Io, "a recorded op could not be written as JSON")
                .with_detail("reason", e.to_string())
        })?;
        let (label, ops) = match op {
            Op::Batch { label, ops } => (label.clone(), ops.len()),
            _ => (None, 1),
        };
        // The kind is the op's own `op` field, which is the first field of
        // the JSON: `{"op":"set_advance",…}`.
        let kind = json
            .strip_prefix("{\"op\":\"")
            .and_then(|rest| rest.split('"').next())
            .unwrap_or_default()
            .to_owned();
        let (named, all) = crate::dependents::named_and_whether_all(op);
        let mut glyphs: Vec<String> = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        for name in named {
            if seen.insert(name) {
                glyphs.push(name.to_owned());
            }
        }
        Ok(Self {
            kind,
            label,
            ops,
            glyphs,
            whole_font: !all,
            bytes: json.len(),
        })
    }
}

/// The files that a change wrote, as undo found them when it took the change
/// back. Redo puts these back instead of making the change again. Making it
/// again would lay characters out and draw them by the rules of the build
/// that redoes it, and these may differ from the rules of the build that
/// made the change. Bringing a character up to this build's rules stays the
/// job of the commands that do it on purpose (`glyph compose --stale`, `font
/// redraw`).
///
/// The record is the undo's own inverse, kept as a change's inverse is kept:
/// without the outlines that the glyphs draw again exactly, and without the
/// glyphs that the undo left as they were. Undo checks it by redoing it on a
/// copy of the font, and keeps whole any glyph that the copy gets otherwise.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AsWritten {
    /// The op that takes the font from where the undo left it to the files
    /// that the change wrote.
    pub op: Op,
    /// The places read off the ink that those files held, where this build
    /// reads them differently (see [`FontStore::ink_places_as_written`]).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub ink_places: BTreeMap<String, Vec<crate::model::Anchor>>,
}

/// A recorded change, given by its number, the actor that made it and what it
/// did. Undo and redo report this, and the apps' Undo and Redo items show it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EntrySummary {
    pub id: u64,
    pub actor: String,
    pub summary: String,
    /// The glyphs that undoing or redoing the change changed, as the reply of
    /// applying it reported. The apps scroll their grid to these after Undo
    /// or Redo, so that the change is in view. This is empty for a change that
    /// is only named (the captions of the Undo and Redo items) and for one
    /// that changed no glyph.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub glyphs: Vec<String>,
}

impl From<&HistoryEntry> for EntrySummary {
    fn from(entry: &HistoryEntry) -> Self {
        EntrySummary {
            id: entry.id,
            actor: entry.actor.clone(),
            summary: entry.summary.clone(),
            glyphs: Vec::new(),
        }
    }
}

impl From<&HistoryHead> for EntrySummary {
    fn from(head: &HistoryHead) -> Self {
        EntrySummary {
            id: head.id,
            actor: head.actor.clone(),
            summary: head.summary.clone(),
            glyphs: Vec::new(),
        }
    }
}

impl EntrySummary {
    /// The change that undo or redo stepped over: `reply` reports what it changed.
    fn stepped(entry: &HistoryEntry, reply: Reply) -> Self {
        let glyphs = match reply {
            Reply::Changed { glyphs } => glyphs,
            Reply::Glyph { glyph } => vec![glyph.name],
        };
        EntrySummary {
            glyphs,
            ..EntrySummary::from(entry)
        }
    }
}

/// Whether `ids` names exactly these changes, in any order.
fn same_changes(ids: &[u64], entries: &[&HistoryEntry]) -> bool {
    let mut asked = ids.to_vec();
    asked.sort_unstable();
    asked.dedup();
    let mut found: Vec<u64> = entries.iter().map(|e| e.id).collect();
    found.sort_unstable();
    asked.len() == ids.len() && asked == found
}

/// `#103` or `#103, #101`: the changes that a caller named.
fn numbered(ids: &[u64]) -> String {
    ids.iter()
        .map(|id| format!("#{id}"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// `--id 104 --id 103`: the flags that name these changes.
fn id_flags(entries: &[&HistoryEntry]) -> String {
    entries
        .iter()
        .map(|e| format!("--id {}", e.id))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The stamps of what each outline was drawn from are written when the
/// session ends, whatever it did: a redraw that changed nothing still drew
/// every glyph, and an undo drew some. Writing them is only a shortcut for
/// the next run, so a failure is let pass.
impl<S: FontStore> Drop for Session<S> {
    fn drop(&mut self) {
        crate::timing::timed("close: keep what each outline was drawn from", || {
            crate::expand::stamps::save(&self.font, &self.dir.join(STAMPS_FILE))
        });
    }
}

#[derive(Debug)]
pub struct Session<S: FontStore> {
    store: S,
    font: Font,
    dir: PathBuf,
    actor: String,
    /// The files as this session last wrote or read them.
    stamp: Stamp,
    /// The history position that this session last saw.
    cursor: u64,
    /// Whether a change kerns the glyphs that it affects again, in the same
    /// change, in a font whose kerning follows its shapes (`--no-rekern` turns
    /// this off).
    rekern: bool,
    /// The pairs whose kern the last change moved by kerning again.
    last_rekern: usize,
    /// The same pairs, each with its old kern and its new kern, so that a
    /// surface can name what moved and not only how many pairs.
    last_rekern_pairs: Vec<KernMove>,
    /// Whether the last change asked for kerning that the font is holding
    /// back, because its table was made by another version of the measure.
    kerning_waited: bool,
    /// Whether the session has loaded the kerning profiles that are kept
    /// beside the history, and how many profiles had been read off outlines
    /// when they were last written down (see `kern_profiles`).
    kern_profiles_loaded: bool,
    kern_profiles_written: u64,
    /// How many pairs had been read when the values that kerning reads off
    /// pairs were last written down beside the profiles (see `kern_pairs`).
    kern_pairs_written: u64,
    /// A change by another process that this session caught up with while it
    /// made its own. It is still to be reported to the caller that polls
    /// `reload_if_changed`.
    caught_up: Option<Change>,
    /// Whether a correction records the join marks that it implies (see
    /// [`crate::join_marks::implied_marks`]). This is off where a change is
    /// carried to a style that nobody looked at.
    implied_marks: bool,
    /// The upgrade that the font in memory has and its files do not have yet.
    upgrade: Option<Upgrade>,
    /// The history file, which the session reads line by line as needed.
    history: HistoryFile,
    /// Every file of the font as this session last read or wrote it, once
    /// the session has taken in a change by another process. The stamps tell
    /// which files the next change moved, so that only those are read. A
    /// session that never watched the font (a command) keeps none.
    files: Option<FileStamps>,
    /// Notified while an edit waits for the lock of another process (see
    /// [`Session::set_wait_notice`]).
    wait_notice: WaitNoticeHook,
    /// Whether the last poll found that the files had moved while the history
    /// stayed where it was, and left them to settle (see
    /// [`Session::reload_if_changed`]).
    settling: bool,
    /// Whether the edits of this session wait for the lock of another process
    /// for as long as the font is held, and not only up to the edit wait of
    /// the process (see [`Session::open_waiting_out_holds`]).
    waits_out_holds: bool,
    /// The change in another style that the next recorded change is carried
    /// from (see [`Session::carry_from`]).
    carried_from: Option<CarriedFrom>,
    /// The ops applied to the font in memory that wait to be saved together
    /// (see [`Session::stage`]).
    staged: Option<Staged>,
}

/// Ops that a session applied to its font in memory, to be saved later as one
/// change (see [`Session::stage`]).
#[derive(Debug)]
struct Staged {
    /// The font as its files held it before the first op.
    before: Font,
    ops: Vec<Op>,
    /// The op that takes back each op, in the order in which the ops applied.
    inverses: Vec<Op>,
    /// The corrections among the ops made in this style. A share of a change
    /// made in another style implies no marks here, as a carried change does
    /// not (see [`Session::set_implied_marks`]).
    corrections: Vec<crate::join_marks::Correction>,
    /// The glyphs that the ops changed.
    glyphs: std::collections::BTreeSet<String>,
    /// One index of which glyph is drawn on which, for every op. The font
    /// is read for it once, not once per op.
    following: crate::dependents::Following,
}

/// What an edit reports through [`Session::set_wait_notice`] while it waits
/// for the lock of another process. It reports that it is waiting, and how
/// long so far. Then it reports that the wait is over, and whether it took
/// the lock (the edit goes on) or gave up (the edit fails as `Locked`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaitNotice {
    Waiting { waited: Duration },
    Over { waited: Duration, taken: bool },
}

/// The caller that asked to be notified about waits (see [`WaitNotice`]).
type WaitNoticeFn = Box<dyn FnMut(WaitNotice) + Send>;

#[derive(Default)]
struct WaitNoticeHook(Mutex<Option<WaitNoticeFn>>);

impl std::fmt::Debug for WaitNoticeHook {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("WaitNoticeHook")
    }
}

/// How many times a reload reads the files again when a save changed them
/// during the read, before it leaves the result to the next poll.
const RELOAD_TRIES: usize = 3;

/// How long a read that failed waits before it reads again (see
/// [`read_settled`]).
const FAILED_READ_PAUSE: Duration = Duration::from_millis(50);

/// What a read of the files took in (see [`Session::take_in`]).
struct TakenIn {
    fresh: Fresh,
    cursor: u64,
    change: Change,
    files: FileStamps,
}

/// The font as the files hold it, after a read. It is either kept as it was
/// (only the history moved), updated with the files that moved, or read whole.
enum Fresh {
    Kept,
    Changed(Font),
    Whole(Font),
}

/// A change to this many glyphs or fewer kerns only those glyphs again: this
/// is an edit. A sweep over more glyphs (`font space`, a remap, a style
/// change) kerns the whole font again, as `kern auto` would.
pub const REKERN_MOST: usize = 3;

/// A pair whose kern a change moved by kerning again, and how it moved.
/// `before` is its old kern (when it had one) and `after` is its new kern
/// (when it still has one). A hand `kern set` lists these, so that a person
/// sees what the voice moved and can keep only the pair that they asked for.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct KernMove {
    pub left: String,
    pub right: String,
    pub before: Option<f64>,
    pub after: Option<f64>,
}

/// What kerning a change needs from the font: nothing, a wait for
/// `kern auto` (the table was made by another measure), or what to kern by.
enum Rekern {
    Nothing,
    Waits,
    Asked(crate::auto_kerning::Follow),
}

/// What kerning a change needs, worked out from `before` and `after` alone,
/// before any kerning reads are loaded: nothing, a wait for `kern auto`, or
/// what to kern by. The callers load the reads first and then work out the
/// plan. A change in a font whose kerning does not follow its shapes
/// therefore never reads the profiles and pairs kept beside the history.
fn rekern_ask(before: &Font, after: &Font, op: &Op, reply: &Reply) -> Result<Rekern> {
    use crate::auto_kerning::{Follow, KerningState, follow};
    let asked = follow(before, after, op, reply);
    if asked == Follow::Nothing {
        return Ok(Rekern::Nothing);
    }
    // A table made by another version of the measure stays as it is until a
    // person runs `kern auto`: the change is reported, not kerned.
    if !KerningState::of(after).follows() {
        return Ok(Rekern::Waits);
    }
    Ok(Rekern::Asked(asked))
}

pub const HISTORY_DIR: &str = ".loveletter";

thread_local! {
    /// Whether the font being read on this thread is opened to work on it,
    /// by a session (see [`opening_to_work`]).
    static OPENING_TO_WORK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether the font that this thread reads now is opened by a session to
/// work on it. A store keeps derived files beside the font (its glyph pack)
/// only then: a font read only to compare with (`--against`) must find its
/// folder as it was.
pub fn opening_to_work() -> bool {
    OPENING_TO_WORK.with(std::cell::Cell::get)
}

/// Run `read` as a session's open (see [`opening_to_work`]).
fn as_opening<T>(read: impl FnOnce() -> T) -> T {
    let was = OPENING_TO_WORK.with(|o| o.replace(true));
    let out = read();
    OPENING_TO_WORK.with(|o| o.set(was));
    out
}

/// The file in [`HISTORY_DIR`] that keeps what each outline was drawn from
/// (see `expand::stamps`).
const STAMPS_FILE: &str = "outline-stamps";

impl<S: FontStore> Session<S> {
    pub fn open(store: S, actor: impl Into<String>) -> Result<Self> {
        Self::open_with(store, actor.into(), false)
    }

    /// [`Session::open`] for a session that writes off the main thread of an
    /// app. To read the font, it waits for a save of another process for as
    /// long as the save lasts. To write every change, it waits for the lock of
    /// another process for as long as the font is held. It does not give up
    /// after the edit wait of the process. That wait blocks nobody: the
    /// window keeps responding and shows that the font is held. A hold also
    /// cannot outlast its holder, because the lock goes when the process
    /// does. So a change made while an agent saves, or runs one command after
    /// another, lands once the font is free. It is never refused for having
    /// waited.
    pub fn open_waiting_out_holds(store: S, actor: impl Into<String>) -> Result<Self> {
        Self::open_with(store, actor.into(), true)
    }

    fn open_with(store: S, actor: String, waits_out_holds: bool) -> Result<Self> {
        use crate::timing::timed;
        let wait = if waits_out_holds {
            LockWait::Out
        } else {
            LockWait::Within(edit_wait())
        };
        // A font that is no longer there (a style taken out of its family
        // while a window or a queued edit still pointed at it) is not made
        // again by opening it: its folder would stand in the way of the style
        // coming back on undo.
        if !store.root().is_dir() {
            return Err(Error::new(
                ErrorCode::NotFound,
                format!("{} is not there", store.root().display()),
            )
            .with_hint("Open the font again from its .designspace."));
        }
        let dir = store.root().join(HISTORY_DIR);
        fs::create_dir_all(&dir)?;
        let font = timed("open: read the font", || {
            as_opening(|| read_settled(&store, &dir, wait))
        })?;
        timed("open: read what each outline was drawn from", || {
            crate::expand::stamps::load(&font, &dir.join(STAMPS_FILE))
        });
        let history = HistoryFile::new(dir.join("history.jsonl"));
        let mut session = Session {
            store,
            font,
            dir,
            actor,
            stamp: Stamp::default(),
            cursor: 0,
            rekern: true,
            last_rekern: 0,
            last_rekern_pairs: Vec::new(),
            kerning_waited: false,
            kern_profiles_loaded: false,
            kern_profiles_written: crate::kern_profiles::read_count(),
            kern_pairs_written: crate::kern_pairs::read_count(),
            caught_up: None,
            implied_marks: true,
            upgrade: None,
            history,
            files: None,
            wait_notice: WaitNoticeHook::default(),
            settling: false,
            waits_out_holds,
            carried_from: None,
            staged: None,
        };
        session.cursor = session.read_cursor()?;
        session.stamp = session.current_stamp();
        session.take_stored(session.font.clone());
        Ok(session)
    }

    /// Hold `stored`, the font as its files hold it. Where an older build left
    /// its outlines as lines, upgrade it in memory: the outlines are drawn
    /// again as curves (see [`crate::outline_refit`]). The next change writes
    /// that upgrade as a separate entry (actor [`UPGRADE_ACTOR`]), so that a
    /// person sees it and can undo it. Nothing is written here: reading a
    /// font never changes its files or its history.
    fn take_stored(&mut self, stored: Font) {
        self.upgrade = None;
        if !self.store.outlines_predate_curves() {
            self.font = stored;
            return;
        }
        let Some(op) = crate::outline_refit::refit_as_curves(&stored) else {
            self.font = stored;
            return;
        };
        let mut font = stored.clone();
        let upgraded = apply(&mut font, &op).and_then(|(_, inverse)| {
            restore_derived_outlines(&mut font)?;
            keep_outlines_as_stored(&mut font, &stored)?;
            Ok(inverse)
        });
        match upgraded {
            Ok(inverse) => {
                self.font = font;
                self.upgrade = Some(Upgrade {
                    stored,
                    op,
                    inverse,
                });
            }
            // A refit that does not apply leaves the font as it is stored.
            Err(_) => self.font = stored,
        }
    }

    /// The font as its files hold it, without the upgrade that it is owed.
    fn stored(&self) -> &Font {
        self.upgrade.as_ref().map_or(&self.font, |u| &u.stored)
    }

    /// Notice edits made by other processes. When nothing changed, this is
    /// cheap: a stat of a few files. When files moved, the session takes them
    /// in without the font lock, so that no edit waits on a reader. Every file
    /// is whole, because a save renames each file into place. Only the files
    /// that moved are read. The stamps taken before and after the read show
    /// whether a save moved anything in the meantime; if one did, the session
    /// reads again. When a save outlasts the tries, the session reports
    /// nothing and lets the next poll see the result. The change is reported
    /// from the history.
    pub fn reload_if_changed(&mut self) -> Result<Option<Change>> {
        let mut before = self.current_stamp();
        if before == self.stamp {
            // Nothing new on disk. A change that this session caught up with
            // while making its own is still news to whoever is watching.
            return Ok(self.caught_up.take());
        }
        let previous = self.cursor;
        for _ in 0..RELOAD_TRIES {
            let taken = self.take_in(previous);
            let after = self.current_stamp();
            if after != before {
                before = after;
                continue;
            }
            // The files moved while the history stayed where it was, or its
            // newest entry cannot be read yet. Either a save is half done, or a
            // change was made without an entry. A save renames its glyphs into
            // place before it appends its entry and moves the cursor. It holds
            // the save mark from its first file to its cursor. So while another
            // process holds the mark, the change is left to settle, for as many
            // polls as that takes. Once it is whole, it is reported as the
            // history records it. When nobody holds the mark, a change without
            // an entry is reported on the next poll.
            let whole = taken.as_ref().is_ok_and(|t| t.cursor != previous);
            if !whole {
                // A save that ended after the files were stamped moved them:
                // read again, without checking the mark.
                let now = self.current_stamp();
                if now != before {
                    before = now;
                    continue;
                }
                if self.saving_elsewhere() {
                    self.settling = true;
                    return Ok(None);
                }
            }
            let taken = taken?;
            if taken.cursor == previous && !self.settling {
                self.settling = true;
                return Ok(None);
            }
            self.settling = false;
            let change = taken.change.clone();
            self.commit(taken, before);
            // The newest change replaces the one caught up with and not yet reported.
            self.caught_up = None;
            return Ok(Some(change));
        }
        Ok(None)
    }

    /// Read what the files hold now: the font, the history position, the
    /// change that took it there, and the stamp of every file as read. The
    /// font is either read whole, or the files that moved since this session
    /// last read them are put into the font that it holds. Nothing in the
    /// session changes until [`Session::commit`] takes the result.
    fn take_in(&self, previous: u64) -> Result<TakenIn> {
        let cursor = self.read_cursor()?;
        let change = change_between(&self.history, previous, cursor)?;
        let files = self.store.file_stamps()?;
        // Only the files that moved are read, into the font as this session
        // holds it. This is not done while the session holds an upgrade that
        // the files lack (the files hold lines, the font holds curves), nor
        // before it has read the stamps of the files once.
        let fresh = match &self.files {
            Some(before) if self.upgrade.is_none() && *before == files => Fresh::Kept,
            Some(before) if self.upgrade.is_none() => {
                match self.store.load_changed(&self.font, before, &files)? {
                    Some(font) => Fresh::Changed(font),
                    None => Fresh::Whole(self.store.load()?),
                }
            }
            _ => Fresh::Whole(self.store.load()?),
        };
        Ok(TakenIn {
            fresh,
            cursor,
            change,
            files,
        })
    }

    /// Hold what [`Session::take_in`] read, as of `stamp`.
    fn commit(&mut self, taken: TakenIn, stamp: Stamp) {
        match taken.fresh {
            Fresh::Kept => {}
            Fresh::Changed(font) => self.font = font,
            Fresh::Whole(font) => self.take_stored(font),
        }
        self.cursor = taken.cursor;
        self.stamp = stamp;
        self.files = Some(taken.files);
    }

    fn current_stamp(&self) -> Stamp {
        stamp_of(&self.store, &self.dir)
    }

    /// The change that took this session's history from `previous` to where
    /// it stands now, named as [`Session::reload_if_changed`] names a change
    /// of another process. `None` when the history did not move. A window
    /// reads this after a change of its own, so that its last-change line
    /// names every change in the same words, whoever made it. A change taken
    /// back reads `undo <summary>`, under the actor who made the change.
    pub fn change_since(&self, previous: u64) -> Result<Option<Change>> {
        if self.cursor == previous {
            return Ok(None);
        }
        change_between(&self.history, previous, self.cursor).map(Some)
    }

    /// With the edit lock held, take in whatever another process wrote since
    /// this session last read the font. A change is then always made to the
    /// font as it is on disk. Otherwise a command that computed for a while
    /// (`kern auto`), or an app between two polls, would save its stale copy
    /// over the change of another process. That change would vanish without
    /// a history entry. Нефтяночка lost a glyph `!` that way, and #59 could
    /// no longer be undone.
    ///
    /// Returns whether the files had moved, so that the font in memory may
    /// have changed.
    fn catch_up(&mut self) -> Result<bool> {
        let stamp = self.current_stamp();
        if stamp == self.stamp {
            return Ok(false);
        }
        let previous = self.cursor;
        let taken = self.take_in(previous)?;
        let moved = taken.cursor != previous;
        let change = taken.change.clone();
        self.commit(taken, stamp);
        // The watcher still learns of the other process's change: the
        // next `reload_if_changed` reports it, even though this session's
        // own write will have hidden it from the file stamps by then.
        if moved {
            self.caught_up = Some(change);
        }
        Ok(true)
    }

    /// After this session wrote, remember the files as they are now, so that
    /// its own edits are not reported back as somebody else's. A session that
    /// watches the font also keeps the stamp of every file current, so that
    /// the next change it takes in reads only what moved since.
    fn note_own_write(&mut self, cursor: u64) {
        self.cursor = cursor;
        self.stamp = self.current_stamp();
        if self.files.is_some() {
            self.files = self.store.file_stamps().ok();
        }
    }

    /// Ask to be notified while an edit waits for the lock of another process
    /// (see [`WaitNotice`]). An app shows the wait on its status line, so that
    /// a person knows that the font is held and that the app has not hung.
    /// The notice is called on the thread that edits.
    pub fn set_wait_notice(&mut self, notice: impl FnMut(WaitNotice) + Send + 'static) {
        *self.wait_notice.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(Box::new(notice));
    }

    pub fn font(&self) -> &Font {
        &self.font
    }

    pub fn store(&self) -> &S {
        &self.store
    }

    /// The history position that this session last read or wrote. A window
    /// that watches the font has taken in the change of another session once
    /// its own position reaches the position of that session.
    pub fn cursor(&self) -> u64 {
        self.cursor
    }

    /// The actor that this session records changes as.
    pub fn actor(&self) -> &str {
        &self.actor
    }

    /// Apply, save and record. On any failure the session reloads the font in
    /// memory from disk, so that it never drifts from the files.
    pub fn execute(&mut self, op: Op) -> Result<Reply> {
        self.execute_built(|_| Ok(op))
    }

    /// [`Session::execute`] an op that is worked out from the font as it is on
    /// disk, under the edit lock. Some changes are stated as where something
    /// ends up (a mark nudged to a place). If such a change were worked out
    /// from the copy in memory, it would overwrite an edit that another
    /// process made since.
    pub fn execute_built(&mut self, build: impl FnOnce(&Font) -> Result<Op>) -> Result<Reply> {
        self.execute_caught_up(|font, _| build(font))
    }

    /// [`Session::execute`] an op that was worked out from the font in memory,
    /// outside the edit lock, because working it out takes a while. When
    /// another process saved the font since, the op could overwrite that
    /// edit. So the session takes the edit in, under the lock, and `again`
    /// works the op out from the font as it then is. Otherwise `op` is used
    /// as it is, and nothing is copied or compared to find that out.
    pub fn execute_worked_out(
        &mut self,
        op: Op,
        again: impl FnOnce(&Font) -> Result<Op>,
    ) -> Result<Reply> {
        self.execute_caught_up(|font, moved| if moved { again(font) } else { Ok(op) })
    }

    /// [`Session::execute_built`], where `build` also learns whether the font
    /// took in another process's change under the lock.
    fn execute_caught_up(
        &mut self,
        build: impl FnOnce(&Font, bool) -> Result<Op>,
    ) -> Result<Reply> {
        use crate::timing::timed;
        // The staged ops are in the font in memory and not in its files. A
        // change saved now would write them without their record.
        if self.staged.is_some() {
            return Err(Error::new(
                ErrorCode::Conflict,
                "ops wait to be saved together, so this change cannot be saved on its own",
            )
            .with_hint(
                "Save the staged ops first (`commit_staged`), or drop them (`discard_staged`).",
            ));
        }
        let _lock = timed("execute: take the lock", || self.lock_for_edit())?;
        let moved = timed("execute: catch up with the files", || self.catch_up())?;
        let op = build(&self.font, moved)?;
        let before = self.font.clone();
        let summary = op.summary();
        let corrections = crate::join_marks::corrections_of(&op);
        // An op that fails takes back what it had applied, by its ops'
        // inverses. That draws the joined forms and the variants again and
        // does not restore them: after a failed batch with a pen change,
        // 2,912 glyphs of a joined hand stood otherwise than before, in a
        // session that an app keeps. The font from before the op is at hand,
        // so it is put back whole.
        let (reply, inverse) = match timed("execute: apply", || apply(&mut self.font, &op)) {
            Ok(applied) => applied,
            Err(e) => {
                self.font = before;
                return Err(e);
            }
        };
        self.record(before, op, inverse, reply, summary, &corrections)
    }

    /// Save a change that is already applied to the font in memory, and record
    /// it in the history. `before` is the font as its files hold it, `op` took
    /// it to the font in memory, `inverse` takes it back, and `reply` names what
    /// it changed. The caller holds the edit lock.
    fn record(
        &mut self,
        before: Font,
        op: Op,
        inverse: Op,
        reply: Reply,
        summary: String,
        corrections: &[crate::join_marks::Correction],
    ) -> Result<Reply> {
        use crate::timing::timed;
        restore_derived_outlines(&mut self.font)?;
        // A pair kerned by hand records who kerned it, in the same change,
        // before kerning follows. An agent's pair does not teach the voice the
        // kerns that follow.
        let (op, inverse) = match self.imply_kern_marks(&before, op, inverse, &summary) {
            Ok(folded) => folded,
            Err(e) => {
                self.font = before;
                return Err(e);
            }
        };
        // Where kerning follows the shapes, a change that moves ink or the
        // kerning policy kerns what it affects again, in the same change.
        let rekerned = timed("execute: kern again what the change moved", || {
            self.rekern_after(&before, op, inverse, &reply)
        });
        let (op, inverse, rekerned) = match rekerned {
            Ok(folded) => folded,
            Err(e) => {
                self.font = before;
                return Err(e);
            }
        };
        // The hand pairs that kerning carried onto new classes also keep
        // their marks.
        let (op, inverse) = match self.imply_kern_marks(&before, op, inverse, &summary) {
            Ok(folded) => folded,
            Err(e) => {
                self.font = before;
                return Err(e);
            }
        };
        self.last_rekern = rekerned.len();
        self.last_rekern_pairs = rekerned;
        // The kerning of a column also follows the drawings: when the change
        // redrew a glyph that a column holds, its pairs are measured again in
        // the same change.
        let (op, inverse) =
            match crate::vertical_kerning::fold_follow(&before, &mut self.font, op, inverse) {
                Ok(folded) => folded,
                Err(e) => {
                    self.font = before;
                    return Err(e);
                }
            };
        // A correction to a pair is a judgement on that pair. The marks that
        // it implies go into the same change, so undoing it withdraws them.
        let (op, inverse) = match self.imply_marks(&before, op, inverse, corrections, &summary) {
            Ok(folded) => folded,
            Err(e) => {
                self.font = before;
                return Err(e);
            }
        };
        // The session holds exactly what the files hold. An outline is saved
        // in the file's own form (the contours of a UFO), which reads back in
        // that form. So a glyph that this change drew is given that form
        // before the save. Nothing is read back, the app shows the font that
        // the files hold, and its preview matches the CLI's layout of the font.
        if let Err(e) = keep_outlines_as_stored(&mut self.font, &before) {
            self.font = before;
            return Err(e);
        }
        // Readers wait for the files only from here to the cursor. Until now
        // they read the font as it was saved before this change.
        let _saving = timed("execute: mark the save", || mark_saving(&self.dir))?;
        // A change to the family around the font is carried out first. When it
        // cannot be carried out, nothing is saved or recorded.
        if let Err(e) = self.change_family(&op) {
            self.font = before;
            return Err(e);
        }
        // Only the files that the change moved are written. They are found by
        // comparing with the font as the files hold it: `before`, or, while the
        // font still owes its upgrade, the stored font that the upgrade came
        // from.
        let stored_before = self.upgrade.as_ref().map_or(&before, |u| &u.stored);
        // Keep the places that the files read off older ink, before the save
        // writes them again; undo writes them back as they were. Files that
        // cannot be read keep none, and undo then reads the places again.
        let mut ink_places = timed("execute: keep the places read off the ink", || {
            self.store.ink_places_as_written(stored_before, &self.font)
        })
        .ok();
        if let Err(e) = timed("execute: save", || {
            self.store.save_changed(stored_before, &self.font)
        }) {
            // The change was not recorded, so the family change is taken back too.
            let _ = self.change_family(&inverse);
            let stored = self.store.load()?;
            self.take_stored(stored);
            return Err(e);
        }
        timed("execute: keep kern profiles", || self.keep_kern_profiles());
        let count = timed("execute: count the history", || self.history.count())?;
        let cursor = (self.read_cursor()? as usize).min(count);
        // When nothing undone waits to be redone, the entry goes on the end.
        // Otherwise the undone entries are cut off first.
        let appending = cursor == count;
        let mut id = match cursor.checked_sub(1) {
            Some(top) => self.history.head(top)?.id + 1,
            None => 1,
        };
        let mut entries = Vec::with_capacity(2);
        // This save writes the upgrade that the font was read with. It goes
        // in just before the change, as a separate entry.
        if let Some(upgrade) = self.upgrade.take() {
            let (op, inverse) = compact_change(
                upgrade.op,
                upgrade.inverse,
                Some((&upgrade.stored, &before)),
            );
            entries.push(HistoryEntry {
                id,
                at: now(),
                actor: UPGRADE_ACTOR.into(),
                summary: format!("upgrade: {}", crate::outline_refit::REFIT_SUMMARY),
                carried_from: None,
                op,
                inverse,
                // The upgrade puts back the files as they were.
                ink_places: ink_places.take().unwrap_or_default(),
                redo: None,
            });
            id += 1;
        }
        let (op, inverse) = timed("execute: compact the change", || {
            compact_change(op, inverse, Some((&before, &self.font)))
        });
        let entry = HistoryEntry {
            id,
            at: now(),
            actor: self.actor.clone(),
            summary,
            carried_from: self.carried_from.take(),
            op,
            inverse,
            ink_places: ink_places.take().unwrap_or_default(),
            redo: None,
        };
        entries.push(entry);
        timed("execute: record the change", || {
            if appending {
                self.history.append(&entries)
            } else {
                self.history.cut_and_append(cursor, &entries)
            }
        })?;
        let cursor = (cursor + entries.len()) as u64;
        self.write_cursor(cursor)?;
        // A long history packs its older changes now (see
        // `HistoryFile::pack_when_large`). The change is recorded already. A
        // pack that fails leaves the history as it was, and the change stands.
        let _ = timed("execute: pack older changes", || {
            self.history.pack_when_large()
        });
        self.note_own_write(cursor);
        Ok(reply)
    }

    /// Apply `op` to the font in memory, after the ops staged before it,
    /// without saving or recording anything. [`Session::commit_staged`] then
    /// saves them all as one change: one save, one entry in the history, one
    /// undo step. A file of many commands runs this way in minutes; saved one
    /// by one, each command reads and writes the whole font.
    ///
    /// Each op applies as [`Session::execute`] would apply it, and the font
    /// in memory holds its outlines as the files would. So the next op is
    /// worked out from the font as it would be after a save. An op that does
    /// not apply leaves the font and the ops before it as they were.
    pub fn stage(&mut self, op: Op) -> Result<Reply> {
        self.stage_op(op, true)
    }

    /// [`Session::stage`] for this style's share of a change made in another
    /// style of the family. Like a carried change, it implies no marks here.
    pub fn stage_carried(&mut self, op: Op) -> Result<Reply> {
        self.stage_op(op, false)
    }

    fn stage_op(&mut self, op: Op, own: bool) -> Result<Reply> {
        let mut staged = match self.staged.take() {
            Some(staged) => staged,
            None => {
                // The ops start from the font as its files hold it now.
                let _lock = self.lock_for_edit()?;
                self.catch_up()?;
                Staged {
                    before: self.font.clone(),
                    ops: Vec::new(),
                    inverses: Vec::new(),
                    corrections: Vec::new(),
                    glyphs: Default::default(),
                    following: Default::default(),
                }
            }
        };
        let applied = self.apply_staged(&op, &mut staged.following);
        if applied.is_err() {
            // The op took back what it had applied by its inverses, which
            // draws the joined forms and the variants again and does not
            // restore them (see `execute_caught_up`). The font is made again
            // from the copy of before the first staged op and the ops that
            // did apply. That costs their time once more, and only when an
            // op fails.
            self.font = staged.before.clone();
            let mut following = crate::dependents::Following::default();
            for staged_op in &staged.ops {
                if let Err(e) = self.apply_staged(staged_op, &mut following) {
                    // The ops applied a moment ago, so this cannot fail; if
                    // it does, the font is the one from before them all.
                    self.font = staged.before;
                    return Err(e);
                }
            }
            staged.following = following;
        }
        if let Ok((reply, inverse)) = &applied {
            if own {
                staged
                    .corrections
                    .extend(crate::join_marks::corrections_of(&op));
            }
            match reply {
                Reply::Changed { glyphs } => staged.glyphs.extend(glyphs.iter().cloned()),
                Reply::Glyph { glyph } => {
                    staged.glyphs.insert(glyph.name.clone());
                }
            }
            staged.ops.push(op);
            staged.inverses.push(inverse.clone());
        }
        if !staged.ops.is_empty() {
            self.staged = Some(staged);
        }
        applied.map(|(reply, _)| reply)
    }

    /// Apply one staged op, and give the glyphs that it drew the form that
    /// the files keep. On an error the font is as it was.
    fn apply_staged(
        &mut self,
        op: &Op,
        following: &mut crate::dependents::Following,
    ) -> Result<(Reply, Op)> {
        let (reply, inverse) = crate::ops::apply_in(&mut self.font, op, following)?;
        let names: Vec<&str> = match &reply {
            Reply::Changed { glyphs } => glyphs.iter().map(String::as_str).collect(),
            Reply::Glyph { glyph } => vec![glyph.name.as_str()],
        };
        let settled = restore_derived_outlines(&mut self.font)
            .and_then(|()| keep_glyphs_as_stored(&mut self.font, &names));
        if let Err(e) = settled {
            put_back(&mut self.font, &inverse)?;
            following.refresh_all();
            return Err(e);
        }
        Ok((reply, inverse))
    }

    /// Whether ops wait to be saved (see [`Session::stage`]).
    pub fn has_staged(&self) -> bool {
        self.staged.is_some()
    }

    /// How many glyphs the staged ops changed: the ones that they name, and
    /// the ones that followed them (a part's users, laid out again).
    pub fn staged_glyphs(&self) -> usize {
        let Some(staged) = &self.staged else {
            return 0;
        };
        let mut names: std::collections::BTreeSet<&str> =
            staged.glyphs.iter().map(String::as_str).collect();
        for inverse in &staged.inverses {
            names.extend(crate::dependents::glyphs_of(inverse));
        }
        names.len()
    }

    /// Whether another process saved this font since the session read or
    /// last wrote it. The history beside the font does not count: styles
    /// that share a folder share it, and one style's change moves it for all.
    pub fn files_moved(&self) -> bool {
        let font_files = self.store.stamp_paths().len();
        let now = self.current_stamp();
        // A stamp lists the font's own files first (see `stamp_of`).
        now.0.get(..font_files) != self.stamp.0.get(..font_files)
    }

    /// Save the staged ops (see [`Session::stage`]) as one change, labelled
    /// `label` in the history, and return its reply. Returns `None` when no
    /// op is staged. When another process saved the font while the ops were
    /// staged, nothing is saved: the ops were worked out from a font that is
    /// no longer there.
    pub fn commit_staged(&mut self, label: Option<String>) -> Result<Option<Reply>> {
        let Some(staged) = self.staged.take() else {
            return Ok(None);
        };
        let _lock = crate::timing::timed("commit: take the lock", || self.lock_for_edit())?;
        if self.files_moved() {
            self.font = staged.before;
            return Err(Error::new(
                ErrorCode::Conflict,
                format!(
                    "another process saved {} while the ops waited, so they were not saved",
                    self.font.info.style_name
                ),
            )
            .with_hint("Run them again: they are worked out again from the font as it is now."));
        }
        let mut inverses = staged.inverses;
        inverses.reverse();
        let op = Op::Batch {
            label: label.clone(),
            ops: staged.ops,
        };
        let inverse = Op::Batch {
            label,
            ops: inverses,
        };
        let summary = op.summary();
        let reply = Reply::Changed {
            glyphs: staged.glyphs.into_iter().collect(),
        };
        self.record(
            staged.before,
            op,
            inverse,
            reply,
            summary,
            &staged.corrections,
        )
        .map(Some)
    }

    /// Drop the staged ops: the font in memory is again what its files hold.
    pub fn discard_staged(&mut self) {
        if let Some(staged) = self.staged.take() {
            self.font = staged.before;
        }
    }

    /// Where the kerning of the font follows its shapes, kern what `op`
    /// affects again and fold that into the change. The op of the entry then
    /// replays both, and its inverse takes both back.
    ///
    /// An edit kerns its own glyphs. A sweep kerns the whole font, and so does
    /// a change to the hand pairs or the voice that moves the effective voice.
    /// A hand pair that is handed back gets the measure's value. Nothing is
    /// kerned for a kerning run of its own, with rekern off, or in a font
    /// whose kerning does not follow. Nothing is kerned either in a font whose
    /// table waits for `kern auto` (see [`crate::auto_kerning::KerningState`]),
    /// and [`Session::kerning_waited`] reports that. Returns
    /// `(op, inverse, pairs whose kern changed)`.
    fn rekern_after(
        &mut self,
        before: &Font,
        op: Op,
        inverse: Op,
        reply: &Reply,
    ) -> Result<(Op, Op, Vec<KernMove>)> {
        self.kerning_waited = false;
        if !self.rekern {
            return Ok((op, inverse, Vec::new()));
        }
        let asked = match rekern_ask(before, &self.font, &op, reply)? {
            Rekern::Nothing => return Ok((op, inverse, Vec::new())),
            Rekern::Waits => {
                self.kerning_waited = true;
                return Ok((op, inverse, Vec::new()));
            }
            Rekern::Asked(asked) => asked,
        };
        self.warm_kerning();
        let plan = crate::auto_kerning::follow_ops(&asked, before, &self.font, &op)?;
        if plan.is_empty() {
            return Ok((op, inverse, Vec::new()));
        }
        let kerning_before = self.font.kerning.clone();
        let mut back = Vec::with_capacity(plan.len() + 1);
        // One index of which glyph is drawn on which serves the whole plan, as
        // it does for a batch. When the kern ops were applied one by one, each
        // of them read the whole font again to find the users of its pair.
        let mut following = crate::dependents::Following::default();
        for kern_op in &plan {
            let (_, inv) = apply_following(&mut self.font, kern_op, &mut following)?;
            crate::dependents::refuse_left_built_on(&self.font, kern_op)?;
            back.push(inv);
        }
        back.reverse();
        back.push(inverse);
        let label = Some(op.summary());
        let mut ops = Vec::with_capacity(plan.len() + 1);
        ops.push(op);
        ops.extend(plan);
        Ok((
            Op::Batch {
                label: label.clone(),
                ops,
            },
            Op::Batch { label, ops: back },
            pairs_moved(&kerning_before, &self.font.kerning),
        ))
    }

    /// Record the join marks that the corrections of the change imply (see
    /// [`crate::join_marks::implied_marks`]) and fold them into the change.
    /// The op of the entry sets them with the change, and its inverse takes
    /// them away with it. Returns `(op, inverse)`.
    fn imply_marks(
        &mut self,
        before: &Font,
        op: Op,
        inverse: Op,
        corrections: &[crate::join_marks::Correction],
        summary: &str,
    ) -> Result<(Op, Op)> {
        if corrections.is_empty() || !self.implied_marks {
            return Ok((op, inverse));
        }
        let marks =
            crate::join_marks::implied_marks(before, &self.font, corrections, &self.actor, summary);
        if marks.is_empty() {
            return Ok((op, inverse));
        }
        fold_marks(&mut self.font, op, inverse, marks, summary)
    }

    /// Record who kerned each pair that the change kerned by hand (see
    /// [`crate::kern_marks::implied_marks`]) and fold the marks into the
    /// change, as [`Session::imply_marks`] does with the join marks. Returns
    /// `(op, inverse)`.
    fn imply_kern_marks(
        &mut self,
        before: &Font,
        op: Op,
        inverse: Op,
        summary: &str,
    ) -> Result<(Op, Op)> {
        if !self.implied_marks {
            return Ok((op, inverse));
        }
        let marks = crate::kern_marks::implied_marks(before, &self.font, &op, &self.actor);
        if marks.is_empty() {
            return Ok((op, inverse));
        }
        fold_marks(&mut self.font, op, inverse, marks, summary)
    }

    /// Load once what kerning kept beside the history: the glyph profiles,
    /// the sides that the classes are grouped by, and the numbers of the
    /// pairs (see `kern_profiles`, `kern_pairs`). With these, a new process
    /// can kern without reading every glyph's outline and every pair again.
    /// A change calls this before it kerns anything again. A surface that is
    /// about to kern, fit or queue the Kerning Check also calls it
    /// (`kern auto`, `kern voice fit`, `kern check`, the Check sheet).
    pub fn warm_kerning(&mut self) {
        if !self.kern_profiles_loaded {
            crate::kern_profiles::load(&self.dir, &self.font.info.style_name);
            crate::kern_pairs::load(&self.dir, &self.font.info.style_name);
            self.kern_profiles_loaded = true;
        }
    }

    /// Write down what kerning read (glyph profiles, the numbers of pairs)
    /// when any of it is new, without making a change. This runs after
    /// something that only reads, such as the queue of the Kerning Check or a
    /// `kern auto` with nothing left to do, so that the next process reads
    /// none of it again. It holds the font lock while it writes. When another
    /// process has the lock, it gives up quietly: the readings can be made
    /// again.
    pub fn keep_kerning(&mut self) {
        if crate::kern_profiles::read_count() == self.kern_profiles_written
            && crate::kern_pairs::read_count() == self.kern_pairs_written
        {
            return;
        }
        let Ok(_lock) = self.lock() else {
            return;
        };
        self.keep_kern_profiles();
    }

    /// Write down what kerning read since the last time: the profiles read
    /// off outlines and the numbers read off pairs. The caller holds the font
    /// lock. A file that cannot be written only costs the next process its
    /// reads, so a failure here is not a failure of the change.
    fn keep_kern_profiles(&mut self) {
        let read = crate::kern_profiles::read_count();
        if read != self.kern_profiles_written {
            let band = crate::spacing::kern_band(&self.font);
            if crate::kern_profiles::save(&self.dir, &self.font, &band).is_ok() {
                self.kern_profiles_written = read;
            }
        }
        // Also write what kerning read off pairs of them, so that the next
        // process kerns the font again by arithmetic.
        let read = crate::kern_pairs::read_count();
        if read != self.kern_pairs_written {
            let contexts = crate::spacing::pair_contexts(&self.font);
            let style = &self.font.info.style_name;
            if crate::kern_pairs::save(&self.dir, style, &contexts).is_ok() {
                self.kern_pairs_written = read;
            }
        }
    }

    /// The votes of a `kern auto` that was undone right after it ran: the
    /// automatic kerns that it took back, for the next `kern voice fit` to
    /// read. There are votes only when that change is the newest in the
    /// history and the only one undone, so walking back through older changes
    /// is no vote. Redoing the change takes the votes back, and the next
    /// change forgets them. An agent's undo casts no votes: only a person's
    /// undo teaches (see [`crate::kern_marks`]).
    pub fn kern_votes(&self) -> Result<Vec<crate::spacing::KernVote>> {
        let count = self.history.count()?;
        let cursor = self.read_cursor()? as usize;
        if cursor + 1 != count {
            return Ok(Vec::new());
        }
        Ok(crate::kern_marks::undo_votes(
            &self.dir,
            &self.history.entry(cursor)?,
            &self.font,
        ))
    }

    /// The pairs whose kern the last change moved by kerning again: the
    /// glyphs of an edit, or the whole font after a sweep or after a change to
    /// the hand pairs or the voice (see [`crate::auto_kerning`]).
    pub fn last_rekern(&self) -> usize {
        self.last_rekern
    }

    /// The pairs whose kern the last change moved by kerning again, each with
    /// its old kern and its new kern (see [`KernMove`]).
    pub fn last_rekern_pairs(&self) -> &[KernMove] {
        &self.last_rekern_pairs
    }

    /// Whether the last change would have kerned something again if the
    /// table of the font had not been made by another version of the measure.
    /// The table stayed as it is, and the surface reports that it waits for
    /// `kern auto` (see [`crate::auto_kerning::KerningState::waits_because`]).
    pub fn kerning_waited(&self) -> bool {
        self.kerning_waited
    }

    /// Whether a correction records the join marks that it implies (see
    /// [`crate::join_marks::implied_marks`]). This is on unless turned off,
    /// as it is where a change is carried to a style that nobody looked at.
    pub fn set_implied_marks(&mut self, on: bool) {
        self.implied_marks = on;
    }

    /// Whether changes kern what they affect again where kerning follows
    /// the shapes; on unless turned off.
    pub fn set_rekern(&mut self, on: bool) {
        self.rekern = on;
    }

    /// Record the next change as belonging to the family. `from` is the change
    /// in another style that this change is carried from, so that undoing that
    /// change there also takes this one back (see [`CarriedFrom`]).
    pub fn carry_from(&mut self, from: CarriedFrom) {
        self.carried_from = Some(from);
    }

    /// Apply without saving or recording, to show what would happen.
    pub fn preview(&self, op: &Op) -> Result<Reply> {
        self.preview_font(op).map(|(reply, _)| reply)
    }

    /// [`Session::preview`], with the font as the change would leave it. A
    /// dry run that shows what moved reads its glyphs from this font.
    pub fn preview_font(&self, op: &Op) -> Result<(Reply, Font)> {
        let mut font = self.font.clone();
        let (reply, _) = apply(&mut font, op)?;
        restore_derived_outlines(&mut font)?;
        Ok((reply, font))
    }

    /// What `op` would do, with the pairs that kerning would move again (see
    /// [`KernMove`]), worked out without saving or recording. This is the dry
    /// run of a `kern set`, so that the person sees what the voice would move
    /// before it happens. The pairs are worked out regardless of the `rekern`
    /// setting, and `self.font` is left as it was.
    pub fn preview_rekern(&mut self, op: &Op) -> Result<(Reply, Vec<KernMove>)> {
        let before = self.font.clone();
        let mut after = self.font.clone();
        let (reply, _) = apply(&mut after, op)?;
        restore_derived_outlines(&mut after)?;
        // As the change would record them: an agent's pair moves no voice.
        let marks = if self.implied_marks {
            crate::kern_marks::implied_marks(&before, &after, op, &self.actor)
        } else {
            Vec::new()
        };
        for mark in &marks {
            apply(&mut after, mark)?;
        }
        let asked = match rekern_ask(&before, &after, op, &reply)? {
            Rekern::Nothing | Rekern::Waits => return Ok((reply, Vec::new())),
            Rekern::Asked(asked) => asked,
        };
        self.warm_kerning();
        let plan = crate::auto_kerning::follow_ops(&asked, &before, &after, op)?;
        if plan.is_empty() {
            return Ok((reply, Vec::new()));
        }
        let kerning_before = after.kerning.clone();
        for kern_op in &plan {
            apply(&mut after, kern_op)?;
        }
        Ok((reply, pairs_moved(&kerning_before, &after.kerning)))
    }

    /// The change that `undo` would take back and the change that `redo` would
    /// apply again, as they stand on disk now. The apps' Undo and Redo items
    /// name these.
    pub fn next_undo_redo(&self) -> Result<(Option<EntrySummary>, Option<EntrySummary>)> {
        let count = self.history.count()?;
        let cursor = (self.read_cursor()? as usize).min(count);
        let undo = cursor
            .checked_sub(1)
            .map(|i| self.history.head(i))
            .transpose()?
            .map(|head| EntrySummary::from(&head));
        let redo = (cursor < count)
            .then(|| self.history.head(cursor))
            .transpose()?
            .map(|head| EntrySummary::from(&head));
        Ok((undo, redo))
    }

    /// Undo exactly the changes that `ids` names. They must be the latest
    /// applied changes, so that a caller never takes back more than it meant,
    /// nor a change that another actor made since the caller looked. Returns
    /// them, newest first.
    pub fn undo(&mut self, ids: &[u64]) -> Result<Vec<EntrySummary>> {
        self.undo_as(ids, true)
    }

    /// The font as it stood `steps` changes ago, and how many changes were
    /// taken back: the inverses of the latest applied changes, newest first,
    /// applied to a copy of the font in memory. Nothing is written, and the
    /// cursor stays. With more steps than the history holds, the font as the
    /// history starts.
    pub fn font_before(&self, steps: usize) -> Result<(Font, usize)> {
        let count = self.history.count()?;
        let cursor = (self.read_cursor()? as usize).min(count);
        let first = cursor.saturating_sub(steps);
        let entries = self.history.entries(first..cursor)?;
        let mut font = self.font().clone();
        for entry in entries.iter().rev() {
            put_back(&mut font, &entry.inverse)?;
        }
        restore_derived_outlines(&mut font)?;
        Ok((font, entries.len()))
    }

    /// What `undo` would take back, checked the same way and applied to a copy
    /// of the font, with nothing saved: the font and the cursor stay as they
    /// are.
    pub fn preview_undo(&mut self, ids: &[u64]) -> Result<Vec<EntrySummary>> {
        self.undo_as(ids, false)
    }

    fn undo_as(&mut self, ids: &[u64], write: bool) -> Result<Vec<EntrySummary>> {
        let _lock = self.lock_for_edit()?;
        self.catch_up()?;
        let count = self.history.count()?;
        let mut cursor = (self.read_cursor()? as usize).min(count);
        if cursor == 0 {
            return Err(Error::new(ErrorCode::Validation, "nothing to undo"));
        }
        let top = self.history.head(cursor - 1)?;
        if ids.is_empty() {
            return Err(
                Error::new(ErrorCode::Usage, "say which change to undo").with_hint(format!(
                    "The latest change is #{} \u{201c}{}\u{201d} by {}: run `loveletter undo --id {}`.",
                    top.id, top.summary, top.actor, top.id
                )),
            );
        }
        // The latest applied changes, as many as were named, newest first.
        // Only those are read whole.
        let first = cursor.saturating_sub(ids.len());
        let mut entries = self.history.entries(first..cursor)?;
        let latest: Vec<&HistoryEntry> = entries.iter().rev().collect();
        if !same_changes(ids, &latest) {
            return Err(Error::new(
                ErrorCode::Conflict,
                format!(
                    "the latest change is #{} \u{201c}{}\u{201d} by {}, not {}",
                    top.id,
                    top.summary,
                    top.actor,
                    numbered(ids)
                ),
            )
            .with_hint(format!(
                "Run `loveletter undo {}` to undo it, or `loveletter history` to see every change.",
                id_flags(&latest)
            )));
        }
        // A font that owes its upgrade is taken back as its files hold it. The
        // upgrade waits for the next change, which records it.
        let mut font = self.stored().clone();
        let mut done = Vec::new();
        let mut rewritten = false;
        // The entries taken back, newest first, so that their family changes are undone too.
        let mut family = Vec::new();
        let newest = entries.len().saturating_sub(1);
        for i in (0..entries.len()).rev() {
            // Undoing a letter's joining is a judgement on the joins that it
            // had. The marks that this implies are kept in the entry that the
            // undo judges, so Redo takes them away and Undo records them again.
            let corrections = crate::join_marks::undo_corrections_of(&entries[i].op);
            let prior =
                (write && self.implied_marks && !corrections.is_empty()).then(|| font.clone());
            // The font as the change left it, which redo writes back. The
            // newest change left it as its files hold it. An older one left it
            // as the undo of the newer ones leaves it.
            let older = (write && i != newest && prior.is_none()).then(|| font.clone());
            let (reply, redo) = crate::timing::timed("undo: put the change back", || {
                put_back(&mut font, &entries[i].inverse)
            })?;
            restore_derived_outlines(&mut font)?;
            family.push(i);
            let mut as_written = None;
            if write {
                let written = prior
                    .as_ref()
                    .or(older.as_ref())
                    .unwrap_or_else(|| self.stored());
                let op = crate::timing::timed("undo: keep what the change wrote", || {
                    compact_redo(entries[i].inverse.clone(), redo, written, &font)
                });
                let op = crate::timing::timed("undo: check what redo writes", || {
                    checked_redo(op, written, &font)
                });
                // Only the newest change's files are on disk to read the
                // places off.
                let ink_places = if i == newest {
                    crate::timing::timed("undo: keep the places read off the ink", || {
                        self.store.ink_places_as_written(written, &font)
                    })
                    .unwrap_or_default()
                } else {
                    BTreeMap::new()
                };
                as_written = op.map(|op| AsWritten { op, ink_places });
            }
            if let Some(prior) = prior {
                let implied_by = format!("undo {}", entries[i].summary);
                let marks = crate::join_marks::implied_marks(
                    &prior,
                    &font,
                    &corrections,
                    &self.actor,
                    &implied_by,
                );
                if !marks.is_empty() {
                    let entry = &mut entries[i];
                    let empty = || Op::Batch {
                        label: None,
                        ops: vec![],
                    };
                    let op = std::mem::replace(&mut entry.op, empty());
                    let inverse = std::mem::replace(&mut entry.inverse, empty());
                    (entry.inverse, entry.op) =
                        fold_marks(&mut font, inverse, op, marks, &entry.summary)?;
                    // Redo takes the marks away first, as the entry's op now
                    // does, then writes the change back.
                    if let (Some(written), Op::Batch { ops, .. }) = (&mut as_written, &entry.op) {
                        let mut steps = ops[..ops.len().saturating_sub(1)].to_vec();
                        steps.push(std::mem::replace(&mut written.op, empty()));
                        written.op = Op::Batch {
                            label: None,
                            ops: steps,
                        };
                    }
                }
            }
            if let Some(written) = as_written {
                entries[i].redo = Some(written);
                rewritten = true;
            }
            cursor -= 1;
            done.push(EntrySummary::stepped(&entries[i], reply));
        }
        if !write {
            return Ok(done);
        }
        // The places read off the ink of each glyph go back as the files held
        // them before the oldest change that the undo takes back and that
        // names the glyph.
        let mut ink = BTreeMap::new();
        for &i in &family {
            ink.extend(
                entries[i]
                    .ink_places
                    .iter()
                    .map(|(k, v)| (k.clone(), v.clone())),
            );
        }
        let _saving = mark_saving(&self.dir)?;
        for i in family {
            self.change_family(&entries[i].inverse)?;
        }
        self.save_stepped(font, &ink)?;
        if rewritten {
            crate::timing::timed("undo: record the change again", || {
                self.history.replace(first, &entries)
            })?;
        }
        self.write_cursor(cursor as u64)?;
        crate::kern_marks::note_undo(&self.dir, &entries, &self.actor);
        self.note_own_write(cursor as u64);
        Ok(done)
    }

    /// Redo exactly the changes that `ids` names. They must be the next
    /// changes that wait to be redone. Returns them, oldest first.
    pub fn redo(&mut self, ids: &[u64]) -> Result<Vec<EntrySummary>> {
        self.redo_as(ids, true)
    }

    /// What `redo` would bring back, checked and applied to a copy of the
    /// font, with nothing saved.
    pub fn preview_redo(&mut self, ids: &[u64]) -> Result<Vec<EntrySummary>> {
        self.redo_as(ids, false)
    }

    fn redo_as(&mut self, ids: &[u64], write: bool) -> Result<Vec<EntrySummary>> {
        let _lock = self.lock_for_edit()?;
        self.catch_up()?;
        let count = self.history.count()?;
        let mut cursor = (self.read_cursor()? as usize).min(count);
        if cursor >= count {
            return Err(Error::new(ErrorCode::Validation, "nothing to redo"));
        }
        let next = self.history.head(cursor)?;
        if ids.is_empty() {
            return Err(
                Error::new(ErrorCode::Usage, "say which change to redo").with_hint(format!(
                    "The next change to redo is #{} \u{201c}{}\u{201d} by {}: run `loveletter redo --id {}`.",
                    next.id, next.summary, next.actor, next.id
                )),
            );
        }
        // The next waiting changes, as many as were named. Only those are read
        // whole.
        let entries = self.history.entries(cursor..cursor + ids.len())?;
        let waiting: Vec<&HistoryEntry> = entries.iter().collect();
        if !same_changes(ids, &waiting) {
            return Err(Error::new(
                ErrorCode::Conflict,
                format!(
                    "the next change to redo is #{} \u{201c}{}\u{201d} by {}, not {}",
                    next.id,
                    next.summary,
                    next.actor,
                    numbered(ids)
                ),
            )
            .with_hint(format!(
                "Run `loveletter redo {}` to redo it, or `loveletter history` to see every change.",
                id_flags(&waiting)
            )));
        }
        // As for undo, start from the font as its files hold it.
        let mut font = self.stored().clone();
        let mut done = Vec::new();
        let first = cursor;
        // The places read off the ink go back as the files held them when the
        // undo took each change back. A later change that redraws a glyph
        // brings its own places, or none where this build reads them alike.
        let mut ink: BTreeMap<String, Vec<crate::model::Anchor>> = BTreeMap::new();
        for entry in &entries {
            // A change that undo recorded as written goes back as written. A
            // change without that record (an older build undid it) is made
            // again from its op.
            let (reply, _) = match &entry.redo {
                Some(written) => put_back(&mut font, &written.op)?,
                None => apply(&mut font, &entry.op)?,
            };
            restore_derived_outlines(&mut font)?;
            if let Reply::Changed { glyphs } = &reply {
                for name in glyphs {
                    ink.remove(name);
                }
            }
            if let Some(written) = &entry.redo {
                ink.extend(
                    written
                        .ink_places
                        .iter()
                        .map(|(k, v)| (k.clone(), v.clone())),
                );
            }
            cursor += 1;
            done.push(EntrySummary::stepped(entry, reply));
        }
        if !write {
            return Ok(done);
        }
        let _saving = mark_saving(&self.dir)?;
        for entry in &entries {
            self.change_family(&entry.op)?;
        }
        self.save_stepped(font, &ink)?;
        self.write_cursor(cursor as u64)?;
        // The changes are applied again, so their records of what they wrote
        // go: the next undo records them afresh. If this write fails, a record
        // stays on an applied change, where nothing reads it.
        if entries.iter().any(|e| e.redo.is_some()) {
            let entries: Vec<HistoryEntry> = entries
                .into_iter()
                .map(|e| HistoryEntry { redo: None, ..e })
                .collect();
            let _ = self.history.replace(first, &entries);
        }
        self.note_own_write(cursor as u64);
        Ok(done)
    }

    /// Save `font`, the stored font that an undo or a redo stepped to. A font
    /// that still owes its upgrade stays marked as owing it, and is upgraded
    /// in memory again.
    fn save_stepped(
        &mut self,
        mut font: Font,
        ink: &BTreeMap<String, Vec<crate::model::Anchor>>,
    ) -> Result<()> {
        keep_outlines_as_stored(&mut font, self.stored())?;
        if self.upgrade.is_some() {
            self.store.save_owing_curves(&font)?;
            self.take_stored(font);
        } else {
            // Only the files of the restored glyphs are written.
            let stored = std::mem::replace(&mut self.font, font);
            self.store
                .save_changed_keeping_ink(&stored, &self.font, ink)?;
        }
        Ok(())
    }

    /// Carry out, in order, what `op` changes in the family around the font
    /// (see [`FontStore::change_family`]). Nothing happens for an op that
    /// changes only the font.
    fn change_family(&self, op: &Op) -> Result<()> {
        match op {
            Op::AddStyle { .. } | Op::RemoveStyle { .. } | Op::RestoreStyle { .. } => {
                self.store.change_family(op)
            }
            Op::Batch { ops, .. } => ops.iter().try_for_each(|o| self.change_family(o)),
            _ => Ok(()),
        }
    }

    /// History entries, oldest first, with the cursor (entries at or before
    /// the cursor are applied). Every entry is parsed whole, which takes
    /// seconds on a font with a long history. A listing calls
    /// [`Session::history_tail`] instead.
    pub fn history(&self) -> Result<(Vec<HistoryEntry>, u64)> {
        Ok((self.history.all()?, self.read_cursor()?))
    }

    /// The change numbered `id`, parsed whole, with the cursor. This reads one
    /// entry, where [`Session::history`] parses every entry. Returns `None`
    /// when the history holds no such change.
    pub fn history_entry(&self, id: u64) -> Result<(Option<HistoryEntry>, u64)> {
        let entry = match self.history_index(id)? {
            Some(i) => Some(self.history.entry(i)?),
            None => None,
        };
        Ok((entry, self.read_cursor()?))
    }

    /// Who made change `id`, when, and what it did, without its ops, with the
    /// cursor. Returns `None` when the history holds no such change.
    pub fn history_head(&self, id: u64) -> Result<(Option<HistoryHead>, u64)> {
        let head = match self.history_index(id)? {
            Some(i) => Some(self.history.head(i)?),
            None => None,
        };
        Ok((head, self.read_cursor()?))
    }

    /// The position of change `id` in the history. The changes are numbered
    /// from 1, one per entry, so the session looks for it at the position that
    /// its number gives. It searches the heads only when the change is not
    /// there (a history edited by hand).
    fn history_index(&self, id: u64) -> Result<Option<usize>> {
        let count = self.history.count()?;
        if let Some(i) = id.checked_sub(1).and_then(|i| usize::try_from(i).ok())
            && i < count
            && self.history.head(i)?.id == id
        {
            return Ok(Some(i));
        }
        for i in 0..count {
            if self.history.head(i)?.id == id {
                return Ok(Some(i));
            }
        }
        Ok(None)
    }

    /// The newest change that the font at `store` has applied, as the history
    /// names it: the change at the cursor, not a newer one that was undone
    /// and waits to be redone. `None` for a font with no applied change. This
    /// reads the history's index and one line of it, never the font, so it
    /// is cheap on a font of any size and waits for no other process.
    pub fn newest_applied(store: &S) -> Result<Option<HistoryHead>> {
        let dir = store.root().join(HISTORY_DIR);
        let history = HistoryFile::new(dir.join("history.jsonl"));
        let count = history.count()?;
        let cursor = match fs::read_to_string(dir.join("cursor")) {
            Ok(text) => text.trim().parse::<u64>().map_err(|_| {
                Error::new(ErrorCode::Format, "history cursor is not a number")
                    .with_detail("path", dir.join("cursor").display().to_string())
            })?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => count as u64,
            Err(e) => return Err(e.into()),
        };
        // Changes are numbered from 1, one per entry, so the change at the
        // cursor stands at the position that its number gives. A history
        // edited by hand may not keep that, and is searched from its end.
        if let Some(i) = cursor.checked_sub(1).and_then(|i| usize::try_from(i).ok())
            && i < count
        {
            let head = history.head(i)?;
            if head.id == cursor {
                return Ok(Some(head));
            }
        }
        for i in (0..count).rev() {
            let head = history.head(i)?;
            if head.id <= cursor {
                return Ok((head.id > 0).then_some(head));
            }
        }
        Ok(None)
    }

    /// The newest `limit` changes as the history names them (who, when, what),
    /// oldest first, with the cursor. This is for a listing, and it does not
    /// parse the changes themselves.
    pub fn history_tail(&self, limit: usize) -> Result<(Vec<HistoryHead>, u64)> {
        let count = self.history.count()?;
        Ok((
            self.history.heads(count.saturating_sub(limit)..count)?,
            self.read_cursor()?,
        ))
    }

    /// The changes made in a stretch of time, as [`Self::history_tail`]
    /// names them: the newest `limit` of the changes made at `since` or
    /// later and at `until` or earlier, oldest first, then how many changes
    /// the two dates left before `limit` cut them, and the cursor. Without
    /// a date this is the newest `limit` changes and the count of them all.
    ///
    /// The dates cut the list first, and `limit` then keeps the newest of
    /// what they left. A clock that was set back can put an older time on a
    /// newer change, so every change's time is read, not only the times at
    /// the two ends. Without a date only the newest `limit` heads are read.
    pub fn history_between(
        &self,
        since: Option<crate::date_bound::Bound>,
        until: Option<crate::date_bound::Bound>,
        limit: usize,
    ) -> Result<(Vec<HistoryHead>, usize, u64)> {
        if since.is_none() && until.is_none() {
            let (heads, cursor) = self.history_tail(limit)?;
            return Ok((heads, self.history_len()?, cursor));
        }
        let (mut heads, cursor) = self.history_tail(usize::MAX)?;
        heads.retain(|e| {
            since.is_none_or(|b| b.is_at_or_before(e.at))
                && until.is_none_or(|b| b.is_at_or_after(e.at))
        });
        let in_range = heads.len();
        heads.drain(..in_range.saturating_sub(limit));
        Ok((heads, in_range, cursor))
    }

    /// How many changes the history holds, applied or waiting to be redone.
    /// This reads no change.
    pub fn history_len(&self) -> Result<usize> {
        self.history.count()
    }

    /// Pack every change in the history now, and merge its packed files
    /// into one (see `HistoryFile::pack`). Every change keeps its number,
    /// actor, time and summary, and undoes and redoes to the same font. A
    /// change is recorded without what can be drawn again, so nothing else
    /// is left to take out. Returns the bytes that the history took on disk
    /// before and after.
    pub fn compact_history(&self) -> Result<(u64, u64)> {
        let _lock = self.lock_for_edit()?;
        let size_before = self.history.bytes();
        {
            let _saving = mark_saving(&self.dir)?;
            self.history.pack(0, true)?;
        }
        Ok((size_before, self.history.bytes()))
    }

    /// Whether another session saves the font at this moment, so that its
    /// files and history entry are not all written yet (see [`saving_now`]).
    /// The session asks only while the files are not whole, and that is while
    /// such a save holds the save mark.
    fn saving_elsewhere(&self) -> bool {
        saving_now(&self.dir)
    }

    /// Take the font lock now or report `Locked`. This is for polls that can
    /// try again on their next tick.
    fn lock(&self) -> Result<FontLock> {
        self.lock_within(Duration::ZERO)
    }

    /// Take the font lock for an edit. Another process holds it only during a
    /// save or a reload, so wait a little before giving up. An agent's command
    /// must not fail because the app held the lock for a moment.
    fn lock_for_edit(&self) -> Result<FontLock> {
        let mut notice = self.wait_notice.0.lock().unwrap_or_else(|e| e.into_inner());
        let notice = notice
            .as_deref_mut()
            .map(|n| n as &mut dyn FnMut(WaitNotice));
        let wait = if self.waits_out_holds {
            LockWait::Out
        } else {
            LockWait::Within(edit_wait())
        };
        take_lock(&self.dir, wait, notice)
    }

    fn lock_within(&self, wait: Duration) -> Result<FontLock> {
        lock_within(&self.dir, wait, None)
    }

    fn cursor_path(&self) -> PathBuf {
        self.dir.join("cursor")
    }

    fn read_cursor(&self) -> Result<u64> {
        let path = self.cursor_path();
        if !path.exists() {
            return Ok(self.history.count()? as u64);
        }
        let text = fs::read_to_string(&path)?;
        text.trim().parse().map_err(|_| {
            Error::new(ErrorCode::Format, "history cursor is not a number")
                .with_detail("path", path.display().to_string())
        })
    }

    fn write_cursor(&self, cursor: u64) -> Result<()> {
        fs::write(self.cursor_path(), format!("{cursor}\n"))?;
        Ok(())
    }
}

/// Apply to `font` the join marks that a change implied, and fold them into
/// the change. The result is one batch under the change's `summary`. Its op
/// sets the marks after the change, and its inverse takes them away before
/// it undoes the change.
fn fold_marks(
    font: &mut Font,
    op: Op,
    inverse: Op,
    marks: Vec<Op>,
    summary: &str,
) -> Result<(Op, Op)> {
    let mut back = Vec::with_capacity(marks.len() + 1);
    for mark in &marks {
        let (_, inv) = apply(font, mark)?;
        back.push(inv);
    }
    back.reverse();
    back.push(inverse);
    let mut ops = Vec::with_capacity(marks.len() + 1);
    ops.push(op);
    ops.extend(marks);
    let label = Some(summary.to_owned());
    Ok((
        Op::Batch {
            label: label.clone(),
            ops,
        },
        Op::Batch { label, ops: back },
    ))
}

/// What a history entry keeps of a change: the op and its inverse, without
/// what can be derived again.
///
/// An unbaked glyph is recorded without its outline: its strokes draw it, and
/// `restore_derived_outlines` puts it back once the whole change has applied.
/// The kerning and groups in a change keep one op per pair or group, and none
/// for the pairs and groups that the change left as they were. So an
/// automatic kerning run that rewrites every pair records only the pairs whose
/// value moved. This holds whether the run is the whole change (`kern auto`)
/// or follows an edit, a sweep or a hand pair in the same entry. Ops on
/// glyphs that the change left as they were are left out (see
/// `superseded_ops`). So are restores that a later restore of the same glyph
/// overwrites. An entry therefore grows with what the change moved, not with
/// what it was sent.
///
/// The change was drawn in this process a moment ago, so its drawings are in
/// memory (see [`without_derived_outlines`]).
fn compact_change(op: Op, inverse: Op, states: Option<(&Font, &Font)>) -> (Op, Op) {
    compact_ops(op, inverse, states, true)
}

/// The record that redo writes back (see [`AsWritten`]): `redo`, the op that
/// [`put_back`] returned when the undo applied `undo`, kept as a change's
/// inverse is kept. `written` is the font as the change left it, and
/// `undone` the font as the undo leaves it. The undo's own ops are not kept,
/// so their outlines are not drawn again to compact them.
fn compact_redo(undo: Op, redo: Op, written: &Font, undone: &Font) -> Op {
    let redo = without_inverse_of_step(redo, &undo);
    compact_ops(undo, redo, Some((written, undone)), false).1
}

/// `redo`, the op that [`put_back`] returned when it applied `undo`, without
/// the inverse of the undo's last step: the step that put the drawn glyphs
/// back as they were (see `natural_variation::as_they_were`). `apply` returns
/// that inverse last, with the glyphs as they stood halfway through the
/// undo. Left in the record, it put back a joined form that the rest of the
/// record had just taken out, and then moved the form that was gone. The
/// record ends with a step of its own instead, which gives every drawn glyph
/// back as the change's files held it (see [`compact_ops`]).
fn without_inverse_of_step(redo: Op, undo: &Op) -> Op {
    let (undone, label, mut ops) = match (undo, redo) {
        (Op::Batch { ops: undone, .. }, Op::Batch { label, ops }) => (undone, label, ops),
        (_, redo) => return redo,
    };
    let step = undone
        .last()
        .is_some_and(crate::natural_variation::is_as_they_were);
    let rest = undone.len() - usize::from(step);
    // The restores of the characters that the undo laid out at its end come
    // first; then the inverse of each op, the last op first; then the
    // inverse of the step.
    let Some(relaid) = ops.len().checked_sub(rest + usize::from(step)) else {
        return Op::Batch { label, ops };
    };
    for (k, op) in undone[..rest].iter().enumerate() {
        if matches!(op, Op::Batch { .. }) {
            let at = relaid + rest - 1 - k;
            let inverse = std::mem::replace(
                &mut ops[at],
                Op::Batch {
                    label: None,
                    ops: vec![],
                },
            );
            ops[at] = without_inverse_of_step(inverse, op);
        }
    }
    if step {
        ops.pop();
    }
    Op::Batch { label, ops }
}

/// `op`, the record that redo writes back, checked by redoing it on a copy
/// of `undone`, the font as the undo leaves it. A glyph that the copy comes
/// out with otherwise than `written` (the font as the change left it) goes
/// into the record's last step as it was written. The follows of a glyph
/// that the record puts back can differ from the follows of the change's
/// own op: `glyph set-pen-scale` leaves a letter's joined forms as they
/// are, but a letter put back draws its forms again. The check runs again
/// once the step holds those glyphs. A record that it cannot make exact is
/// `None`, and redo then makes the change again from its op.
fn checked_redo(op: Op, written: &Font, undone: &Font) -> Option<Op> {
    let mut op = op;
    for _ in 0..2 {
        let mut font = undone.clone();
        put_back(&mut font, &op).ok()?;
        restore_derived_outlines(&mut font).ok()?;
        let otherwise = glyphs_as_written(written, &font);
        if otherwise.is_empty() {
            return Some(op);
        }
        op = with_step_holding(op, otherwise);
    }
    None
}

/// The ops that put back, as `written` holds them, the glyphs that `redone`
/// holds otherwise: those that it lacks or holds differently, then the
/// variants, and last the places in the glyph order. A glyph that `written`
/// lacks is taken out first. Most glyphs are the same in both, field for
/// field, and are told apart at once. Only the rest are compared as files,
/// where an outline written another way is the same outline.
fn glyphs_as_written(written: &Font, redone: &Font) -> Vec<Op> {
    use crate::superseded_ops::same_glyph;
    let mut taken_out = Vec::new();
    let mut restored = Vec::new();
    for name in redone.glyphs.keys() {
        if !written.glyphs.contains_key(name) {
            taken_out.push(Op::DeleteGlyph { name: name.clone() });
        }
    }
    for (name, was) in &written.glyphs {
        let same = redone
            .glyphs
            .get(name)
            .is_some_and(|now| now == was || same_glyph(was, now));
        if !same {
            // A variant comes after the glyph that it varies, which draws it.
            let variant = crate::natural_variation::is_variant(written, name);
            restored.push((variant, Op::RestoreGlyph { glyph: was.clone() }));
        }
    }
    restored.sort_by_key(|(variant, _)| *variant);
    let mut ops = taken_out;
    ops.extend(restored.into_iter().map(|(_, op)| op));
    if !ops.is_empty() || written.glyph_order != redone.glyph_order {
        ops.extend(
            written
                .glyph_order
                .iter()
                .enumerate()
                .filter(|(at, name)| redone.glyph_order.get(*at) != Some(*name))
                .map(|(to, name)| Op::MoveGlyph {
                    name: name.clone(),
                    to,
                }),
        );
    }
    ops
}

/// `op` with `ops` at the end of its last step, the one that puts the drawn
/// glyphs back as they were and that nothing follows (see
/// `natural_variation::as_they_were`). An op without such a step gets one.
fn with_step_holding(op: Op, ops: Vec<Op>) -> Op {
    let step = |mut held: Vec<Op>, more: Vec<Op>| {
        held.extend(more);
        Op::Batch {
            label: Some(crate::natural_variation::AS_THEY_WERE.to_owned()),
            ops: held,
        }
    };
    match op {
        Op::Batch {
            label,
            ops: mut steps,
        } => {
            match steps.pop() {
                Some(Op::Batch {
                    label: last,
                    ops: held,
                }) if crate::natural_variation::is_as_they_were_label(last.as_deref()) => {
                    steps.push(step(held, ops));
                }
                Some(other) => {
                    steps.push(other);
                    steps.push(step(Vec::new(), ops));
                }
                None => steps.push(step(Vec::new(), ops)),
            }
            Op::Batch { label, ops: steps }
        }
        other => Op::Batch {
            label: None,
            ops: vec![other, step(Vec::new(), ops)],
        },
    }
}

/// [`compact_change`], where `outlines_of_op` says whether the op's own
/// outlines are left out too, or only the inverse's.
fn compact_ops(
    op: Op,
    inverse: Op,
    states: Option<(&Font, &Font)>,
    outlines_of_op: bool,
) -> (Op, Op) {
    let (op, inverse) = match states {
        Some((before, after)) => {
            crate::superseded_ops::without_unchanged_glyphs(op, inverse, before, after)
        }
        None => (op, inverse),
    };
    let inverse = crate::superseded_ops::without_superseded(inverse);
    // The variants and joined forms that the change drew again come back as
    // they were, not as this build would draw them from the letters that are
    // put back. A join run records its forms itself.
    let joins = !draws_joins(&inverse);
    let inverse = match states
        .and_then(|(before, after)| crate::natural_variation::as_they_were(before, after, joins))
    {
        Some(step) => with_step_last(inverse, step),
        None => inverse,
    };
    // The inverse restores the font as it was before; the op, as after.
    let (op, inverse) = match states {
        Some((before, after)) if outlines_of_op => rayon::join(
            || without_derived_outlines(op, after),
            || without_derived_outlines(inverse, before),
        ),
        Some((before, _)) => (
            op,
            crate::timing::timed("undo: leave out the outlines drawn again", || {
                without_derived_outlines(inverse, before)
            }),
        ),
        None => (op, inverse),
    };
    let forward = flattened(&op);
    let backward = flattened(&inverse);
    let kerning = |o: &Op| kerning_key(o).is_some();
    if !forward.iter().any(kerning) || !kerning_stands_apart(&forward, &backward) {
        return (op, inverse);
    }
    let last_forward = last_per_key(&forward);
    let last_backward = last_per_key(&backward);
    let unchanged: std::collections::BTreeSet<KerningKey> = last_forward
        .iter()
        .filter(|(key, (_, o))| last_backward.get(*key).is_some_and(|(_, b)| b == o))
        .map(|(key, _)| key.clone())
        .collect();
    let kept = |ops: &[Op], last: &std::collections::BTreeMap<KerningKey, (usize, Op)>| {
        ops.iter()
            .enumerate()
            .filter_map(|(i, o)| {
                let key = kerning_key(o)?;
                (!unchanged.contains(&key) && last.get(&key).is_some_and(|(at, _)| *at == i))
                    .then(|| o.clone())
            })
            .collect::<Vec<_>>()
    };
    let rest = |ops: &[Op]| {
        ops.iter()
            .filter(|o| !kerning(o))
            .cloned()
            .collect::<Vec<_>>()
    };
    let label = |o: &Op| match o {
        Op::Batch { label, .. } => label.clone(),
        _ => None,
    };
    // Going forward, the kerning comes after everything else; going back, it
    // comes before. The ops keep their order, without the ones that changed
    // nothing.
    let mut ops = rest(&forward);
    ops.extend(kept(&forward, &last_forward));
    let mut back = kept(&backward, &last_backward);
    back.extend(rest(&backward));
    (
        Op::Batch {
            label: label(&op),
            ops,
        },
        Op::Batch {
            label: label(&inverse),
            ops: back,
        },
    )
}

/// Whether the kerning ops of a change can be separated from the rest of it.
/// Every other op that might add or remove a glyph that a pair names must come
/// before the kerning going forward, and after it going back. A note, the
/// voice, the setting of whether kerning follows, and a join mark touch no
/// glyph and may stand anywhere.
fn kerning_stands_apart(forward: &[Op], backward: &[Op]) -> bool {
    let kerning = |o: &Op| kerning_key(o).is_some();
    let binds = |o: &Op| {
        !kerning(o)
            && !matches!(
                o,
                Op::SetNote { .. }
                    | Op::SetVoice { .. }
                    | Op::SetAutoKerning { .. }
                    | Op::SetJoinMark { .. }
                    | Op::SetKernMark { .. }
            )
    };
    let after_the_rest = match (
        forward.iter().rposition(binds),
        forward.iter().position(kerning),
    ) {
        (Some(other), Some(kern)) => other < kern,
        _ => true,
    };
    let before_the_rest = match (
        backward.iter().position(binds),
        backward.iter().rposition(kerning),
    ) {
        (Some(other), Some(kern)) => kern < other,
        _ => true,
    };
    after_the_rest && before_the_rest
}

/// Whether `op` holds a run that draws the joined forms (see
/// `cursive::label_draws_joins`), at its top or one batch down (a run that
/// was folded with the join marks that it implied).
///
/// The step that takes back a change to the pen of a joined font places its
/// forms too (`cursive::label_puts_joins_back`). It counts only at the top.
/// One batch down, other ops of the change stand beside it, and the follows
/// at the end of the undo draw the forms of what those ops put back. The
/// entry then keeps every form as it was, in its last step.
fn draws_joins(op: &Op) -> bool {
    match op {
        Op::Batch { label, ops } => {
            crate::cursive::label_draws_joins(label.as_deref())
                || ops.iter().any(|o| {
                    matches!(o, Op::Batch { label, .. }
                        if crate::cursive::label_draws_joins(label.as_deref())
                            && !crate::cursive::label_puts_joins_back(label.as_deref()))
                })
        }
        _ => false,
    }
}

/// `op` with `step` as its last step. The step goes into the op's own batch,
/// which keeps its label (a joining run stays one, see `cursive::joining_run`),
/// or beside the op in a batch of the two.
fn with_step_last(op: Op, step: Op) -> Op {
    match op {
        Op::Batch { label, mut ops } => {
            ops.push(step);
            Op::Batch { label, ops }
        }
        other => Op::Batch {
            label: None,
            ops: vec![other, step],
        },
    }
}

/// Give every glyph that a change drew (one new to the font, or one whose
/// outline is not what it was) its outline in the form that the file will
/// keep (see [`crate::stored_outline`]). The font in memory is then the font
/// on disk once it is saved. The other glyphs already have that form, because
/// `before` is the font as it was loaded or last saved. Every anchor is kept
/// as the file keeps it, with no negative zero. `-0.0` equals `0.0`, so no
/// comparison can tell the changed glyphs from the rest by it, and the file
/// would contain `-0`.
fn keep_outlines_as_stored(after: &mut Font, before: &Font) -> Result<()> {
    use crate::stored_outline::without_negative_zero;
    for (name, glyph) in after.glyphs.iter_mut() {
        if before
            .glyphs
            .get(name)
            .is_none_or(|was| was.outline != glyph.outline)
        {
            glyph.outline = crate::stored_outline::as_stored(&glyph.outline)?;
        }
        for a in &mut glyph.anchors {
            (a.x, a.y) = (without_negative_zero(a.x), without_negative_zero(a.y));
        }
    }
    Ok(())
}

/// [`keep_outlines_as_stored`] for the glyphs named, which an op drew. An
/// outline already in the stored form stays as it is.
fn keep_glyphs_as_stored(font: &mut Font, names: &[&str]) -> Result<()> {
    use crate::stored_outline::without_negative_zero;
    for name in names {
        if let Some(glyph) = font.glyphs.get_mut(*name) {
            glyph.outline = crate::stored_outline::as_stored(&glyph.outline)?;
            for a in &mut glyph.anchors {
                (a.x, a.y) = (without_negative_zero(a.x), without_negative_zero(a.y));
            }
        }
    }
    Ok(())
}

/// `op` without the outlines that `state` would draw again exactly. `state` is
/// the font as it stands once the op (or inverse) has applied. Each glyph is
/// drawn again on its own, in parallel, and the batch keeps its order.
///
/// Inside a run that draws the joined forms, and inside the step that puts
/// back the glyphs that the follows of a change drew (see
/// `natural_variation::as_they_were`), a glyph is checked only against a
/// drawing that this process has already made (see [`crate::expand::if_drawn`]).
/// Such a run draws thousands of forms and variants. The ones that it drew the
/// same as before are in memory, so checking them costs nothing. A glyph that
/// the run did not draw is one whose drawing the run moved. Checking that it
/// draws back to its file would cost a drawing of its own, which on a large
/// joined font is a sixth of the run. Its record keeps its outline instead,
/// which puts it back as it was without drawing it at all.
fn without_derived_outlines(op: Op, state: &Font) -> Op {
    without_derived_outlines_in(op, state, false)
}

fn without_derived_outlines_in(op: Op, state: &Font, drawn_only: bool) -> Op {
    use rayon::prelude::*;
    match op {
        Op::Batch { label, ops } => {
            let drawn_only = drawn_only
                || crate::cursive::label_draws_joins(label.as_deref())
                || crate::natural_variation::is_as_they_were_label(label.as_deref());
            Op::Batch {
                label,
                ops: ops
                    .into_par_iter()
                    .map(|o| without_derived_outlines_in(o, state, drawn_only))
                    .collect(),
            }
        }
        Op::RestoreGlyph { mut glyph }
            if if drawn_only {
                crate::expand::if_drawn(|| outline_redraws_as_recorded(state, &glyph))
            } else {
                outline_redraws_as_recorded(state, &glyph)
            } =>
        {
            glyph.outline.clear();
            Op::RestoreGlyph { glyph }
        }
        other => other,
    }
}

fn flattened(op: &Op) -> Vec<Op> {
    match op {
        // The variants as they were stay one step, the last one (see
        // `natural_variation::as_they_were`).
        Op::Batch { ops, .. } if !crate::natural_variation::is_as_they_were(op) => {
            ops.iter().flat_map(flattened).collect()
        }
        other => vec![other.clone()],
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum KerningKey {
    Pair(String, String),
    Group(String),
}

fn kerning_key(op: &Op) -> Option<KerningKey> {
    match op {
        Op::SetKern { left, right, .. } => Some(KerningKey::Pair(left.clone(), right.clone())),
        Op::SetGroup { name, .. } => Some(KerningKey::Group(name.clone())),
        _ => None,
    }
}

/// The last op on each pair or group, with its position.
fn last_per_key(ops: &[Op]) -> std::collections::BTreeMap<KerningKey, (usize, Op)> {
    let mut last = std::collections::BTreeMap::new();
    for (i, o) in ops.iter().enumerate() {
        if let Some(key) = kerning_key(o) {
            last.insert(key, (i, o.clone()));
        }
    }
    last
}

/// The pairs that have a different kern in `after` than in `before`, or that
/// exist in only one of them, each with its old kern and its new kern.
fn pairs_moved(before: &crate::model::Kerning, after: &crate::model::Kerning) -> Vec<KernMove> {
    let value = |table: &crate::model::Kerning, l: &str, r: &str| {
        table.get(l).and_then(|row| row.get(r)).copied()
    };
    let mut moved: Vec<KernMove> = after
        .iter()
        .flat_map(|(l, row)| row.iter().map(move |(r, v)| (l.clone(), r.clone(), *v)))
        .filter(|(l, r, v)| value(before, l, r) != Some(*v))
        .map(|(l, r, v)| {
            let had = value(before, &l, &r);
            KernMove {
                left: l,
                right: r,
                before: had,
                after: Some(v),
            }
        })
        .collect();
    for (l, row) in before {
        for r in row.keys() {
            if value(after, l, r).is_none() {
                moved.push(KernMove {
                    left: l.clone(),
                    right: r.clone(),
                    before: row.get(r).copied(),
                    after: None,
                });
            }
        }
    }
    moved
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// How long an edit waits for the change of another process, and a first read
/// for its save, in milliseconds. The app holds the lock only for the moment
/// of its change, so an agent's command must not fail because the app held
/// the lock for a moment. The wait is two seconds unless the process asks for
/// longer (`set_edit_wait`).
static EDIT_WAIT_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(2000);

/// For the rest of this process, wait up to `wait` for another process before
/// an edit or a read gives up. This is the CLI's `--wait`, for when another
/// agent runs a long batch (an edit waits for all of it) or saves a large
/// font (a read waits for the save).
pub fn set_edit_wait(wait: Duration) {
    let ms = u64::try_from(wait.as_millis()).unwrap_or(u64::MAX);
    EDIT_WAIT_MS.store(ms, std::sync::atomic::Ordering::Relaxed);
}

fn edit_wait() -> Duration {
    Duration::from_millis(EDIT_WAIT_MS.load(std::sync::atomic::Ordering::Relaxed))
}

/// How long an app waits for a save by another process before its own change
/// gives up. This is longer than the two seconds of a command, because a
/// person sees the wait on the status line (see [`Session::set_wait_notice`]),
/// while an agent can simply run its command again. It is also short enough
/// that a window that stops responding seems paused, not hung.
pub const APP_EDIT_WAIT: Duration = Duration::from_secs(5);

/// A font held against the edits of other processes for a moment, by
/// [`hold_against_edits`]. The hold ends when it is dropped.
pub struct EditHold {
    /// Kept only to be dropped: the lock goes when the hold does.
    _lock: FontLock,
}

impl std::fmt::Debug for EditHold {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("EditHold")
    }
}

/// Hold the font at `root` (a UFO) against the edits of other processes,
/// without waiting. Returns `None` when another process holds it now to save
/// or read the font; its files must then be left alone until that process is
/// done. The apps take this hold before they kill a command line that they
/// started on the font, so that a save is never torn.
pub fn hold_against_edits(root: &Path) -> Option<EditHold> {
    lock_within(&root.join(HISTORY_DIR), Duration::ZERO, None)
        .ok()
        .map(|lock| EditHold { _lock: lock })
}

/// The first pause, in milliseconds, that a waiting process takes before it
/// tries the lock again. Each miss doubles it, so that several processes that
/// wait at once spread out instead of all trying in the same instant.
const LOCK_BACKOFF_BASE_MS: u64 = 8;

/// The pause after `n` misses, before jitter: [`LOCK_BACKOFF_BASE_MS`] doubled
/// for each miss, up to a couple of seconds. The `--wait` limit still caps the
/// whole wait.
fn backoff_step_ms(n: u32) -> u64 {
    LOCK_BACKOFF_BASE_MS.saturating_mul(1u64 << n.min(8))
}

/// How long to pause before the next try after `attempt` misses: the growing
/// pause plus `jitter_ms`, capped at `ceiling` so that a `--wait` limit is
/// never overshot.
fn backoff_sleep(attempt: u32, jitter_ms: u64, ceiling: Duration) -> Duration {
    Duration::from_millis(backoff_step_ms(attempt).saturating_add(jitter_ms)).min(ceiling)
}

/// A random number below `max`, small enough for a pause, from a tiny
/// xorshift generator. Two processes that start together still take different
/// pauses, so their tries stop colliding. The seed comes from the process id
/// and the clock, so no dependency is needed.
fn jitter_ms(state: &mut u64, max: u64) -> u64 {
    let mut x = *state;
    x ^= x >> 12;
    x ^= x << 25;
    x ^= x >> 27;
    *state = x;
    x.wrapping_mul(0x2545_F491_4F6C_DD1D) % (max + 1)
}

/// A seed for [`jitter_ms`] that differs per process and per call.
fn backoff_seed() -> u64 {
    let nanos = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let pid = (std::process::id() as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    (pid ^ nanos) | 1
}

/// The font lock, held while the value lives: an exclusive lock on the font's
/// `lock` file. Dropping it closes the file, which releases the lock and gives
/// the file handle back. So an app that runs for a long time, and takes the
/// lock on every poll and save, never runs out of open files.
#[derive(Debug)]
pub struct FontLock {
    /// Kept only to be dropped: closing the file ends the lock.
    _file: File,
}

/// How long a lock is waited for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LockWait {
    /// Wait up to this long, then report the font as held (`Locked`).
    Within(Duration),
    /// For as long as another process holds the font.
    Out,
}

/// The longest pause between tries in a wait without a deadline. A wait that
/// grows its pauses to seconds tries only now and then, and an agent that runs
/// one command after another holds the font at most of those moments. A waiter
/// that tries this often finds the gaps between the agent's commands.
const WAITING_OUT_NAP_MS: u64 = 64;

/// Take the font lock in `dir`, waiting up to `wait` for another process. The
/// pauses between tries grow and are jittered, so that waiting processes spread
/// out instead of colliding. `notice` is notified of each miss and of how the
/// wait ended (see [`WaitNotice`]).
fn lock_within(
    dir: &Path,
    wait: Duration,
    notice: Option<&mut dyn FnMut(WaitNotice)>,
) -> Result<FontLock> {
    take_lock(dir, LockWait::Within(wait), notice)
}

/// The stamp of the font's files, its history and its cursor, as
/// [`Session::reload_if_changed`] compares them.
fn stamp_of<S: FontStore>(store: &S, dir: &Path) -> Stamp {
    let mut paths = store.stamp_paths();
    paths.push(dir.join("history.jsonl"));
    paths.push(dir.join("cursor"));
    Stamp(
        paths
            .iter()
            .map(|p| {
                let meta = fs::metadata(p).ok()?;
                Some((meta.modified().ok()?, meta.len()))
            })
            .collect(),
    )
}

/// Read the font for a new session without its edit lock. A change holds that
/// lock from the moment it is worked out until its cursor is written, which
/// takes minutes for a batch of thousands of ops. Its files do not move until
/// it saves, so the reader goes ahead. No edit waits for a reader either. A
/// 22,000-glyph font takes about 2 seconds to read.
///
/// A save holds the save mark from its first file to its cursor (see
/// [`SAVE_MARK_FILE`]). So the reader first waits until no save is under way.
/// It then stamps the files, reads them and stamps them again. When the stamps
/// differ, or a save began during the read, it reads again. A read that fails
/// is tried again too, after a moment: a save that began under it can take a
/// file away mid-read, and Windows refuses to open a file that is being
/// replaced or deleted for a moment. When saves keep landing, it reads once
/// more while it holds the save mark itself, shared with other readers. The
/// next save then waits for that one read, and a fault of the files shows.
fn read_settled<S: FontStore>(store: &S, dir: &Path, wait: LockWait) -> Result<Font> {
    for _ in 0..RELOAD_TRIES {
        drop(wait_for_saves(dir, wait)?);
        let before = stamp_of(store, dir);
        let Ok(font) = store.load() else {
            std::thread::sleep(FAILED_READ_PAUSE);
            continue;
        };
        if stamp_of(store, dir) == before && !saving_now(dir) {
            return Ok(font);
        }
    }
    let _no_save = wait_for_saves(dir, wait)?;
    store.load()
}

/// The file that the edit lock is taken on. A change holds it alone, from the
/// moment it is worked out until its cursor is written. So two changes never
/// interleave: each is worked out from the font that the one before it saved.
const EDIT_LOCK_FILE: &str = "lock";

/// The file that marks a save under way. A change takes it, alone, only while
/// it writes: from its first file to its cursor, under the edit lock. A reader
/// takes it shared, for the moment of a look, to learn that no save is under
/// way. So a reader waits only for a save, never for a change that is still
/// being worked out.
pub const SAVE_MARK_FILE: &str = "saving";

/// The mark of a save under way, held while the value lives (see
/// [`SAVE_MARK_FILE`]). Dropping it closes the file, which ends the mark.
#[derive(Debug)]
struct SaveMark {
    /// Kept only to be dropped: closing the file ends the mark.
    _file: File,
}

/// Mark a save of the font whose history is in `dir` as under way. The caller
/// holds the edit lock, so no other save can hold the mark. Readers hold it only
/// for the moment of a look, or for one read when saves keep landing under them,
/// so the save waits at most that long.
fn mark_saving(dir: &Path) -> Result<SaveMark> {
    let file = open_lock_file(&dir.join(SAVE_MARK_FILE))?;
    file.lock()?;
    Ok(SaveMark { _file: file })
}

/// Whether another session saves the font whose history is in `dir` at this
/// moment, so that its files and history entry are not all written yet. The
/// look takes the save mark shared and lets it go at once. It never takes the
/// edit lock, so no edit waits for it.
fn saving_now(dir: &Path) -> bool {
    open_lock_file(&dir.join(SAVE_MARK_FILE)).is_ok_and(|file| {
        matches!(
            file.try_lock_shared(),
            Err(std::fs::TryLockError::WouldBlock)
        )
    })
}

/// Wait up to `wait` until no save of the font whose history is in `dir` is
/// under way. The result holds the save mark shared, so no save starts until
/// it is dropped.
fn wait_for_saves(dir: &Path, wait: LockWait) -> Result<File> {
    take_file_lock(&dir.join(SAVE_MARK_FILE), Share::WithReaders, wait, None)
}

/// Open a lock file, made if it is not there yet.
fn open_lock_file(path: &Path) -> std::io::Result<File> {
    OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(path)
}

/// Whether a lock is held alone or shared with other readers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Share {
    Alone,
    WithReaders,
}

/// [`lock_within`], or, with [`LockWait::Out`], wait for as long as the font is
/// held, with pauses of at most [`WAITING_OUT_NAP_MS`].
fn take_lock(
    dir: &Path,
    wait: LockWait,
    notice: Option<&mut dyn FnMut(WaitNotice)>,
) -> Result<FontLock> {
    take_file_lock(&dir.join(EDIT_LOCK_FILE), Share::Alone, wait, notice)
        .map(|file| FontLock { _file: file })
}

/// Take the lock on the file at `path` as `share` says, and wait for it as
/// [`take_lock`] does. Returns the open file, which holds the lock until it is
/// closed.
fn take_file_lock(
    path: &Path,
    share: Share,
    wait: LockWait,
    mut notice: Option<&mut dyn FnMut(WaitNotice)>,
) -> Result<File> {
    let started = Instant::now();
    // A wait without a deadline has none, and so does a wait too long to express.
    let deadline = match wait {
        LockWait::Within(wait) => started.checked_add(wait),
        LockWait::Out => None,
    };
    let mut attempt = 0u32;
    let mut jitter = backoff_seed();
    loop {
        // Open one handle per try and close it when the try misses, so that a
        // miss leaks nothing.
        let file = open_lock_file(path)?;
        let tried = match share {
            Share::Alone => file.try_lock(),
            Share::WithReaders => file.try_lock_shared(),
        };
        match tried {
            Ok(()) => {
                if attempt > 0
                    && let Some(notice) = notice.as_mut()
                {
                    notice(WaitNotice::Over {
                        waited: started.elapsed(),
                        taken: true,
                    });
                }
                return Ok(file);
            }
            Err(std::fs::TryLockError::Error(e)) => return Err(e.into()),
            Err(std::fs::TryLockError::WouldBlock) => {}
        }
        drop(file);
        if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
            break;
        }
        if let Some(notice) = notice.as_mut() {
            notice(WaitNotice::Waiting {
                waited: started.elapsed(),
            });
        }
        // Wait for the lock with growing, jittered pauses, so that waiting
        // processes spread out instead of all trying in the same instant.
        let ceiling = match deadline {
            Some(deadline) => deadline.saturating_duration_since(Instant::now()),
            None => Duration::from_millis(WAITING_OUT_NAP_MS),
        };
        let nap = backoff_sleep(
            attempt,
            jitter_ms(&mut jitter, backoff_step_ms(attempt)),
            ceiling,
        );
        std::thread::sleep(nap);
        attempt += 1;
    }
    if attempt > 0
        && let Some(notice) = notice.as_mut()
    {
        notice(WaitNotice::Over {
            waited: started.elapsed(),
            taken: false,
        });
    }
    // The lock files are in the font's history folder.
    let font = path
        .parent()
        .and_then(Path::parent)
        .map_or_else(|| path.display().to_string(), |p| p.display().to_string());
    Err(Error::new(
        ErrorCode::Locked,
        format!("another process holds `{font}`; retry after it finishes"),
    )
    .with_hint("Wait for it to finish, or close the other app."))
}

// Why not the CLI or the UI: these tests race one read against another process's save inside
// a single poll, which no command or window can set up. The CLI and the apps show only that a
// change is taken in.
#[cfg(test)]
mod reload_tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use std::cell::Cell;

    use super::*;
    use crate::model::Metrics;

    /// A store whose `load` moves a stamped file during the loads numbered in
    /// `moves`, as a save in progress does under a reader. During the loads
    /// numbered in `begins_saving`, a save begins: it marks the save, and the
    /// mark lasts a moment past the end of the load.
    #[derive(Debug, Default)]
    struct MovingStore {
        root: PathBuf,
        loads: Cell<u32>,
        moves: Vec<u32>,
        begins_saving: Vec<u32>,
        /// The loads that fail, as a read of a file that Windows holds
        /// for a moment does.
        fails: Vec<u32>,
    }

    impl FontStore for MovingStore {
        fn load(&self) -> Result<Font> {
            let n = self.loads.get() + 1;
            self.loads.set(n);
            if self.fails.contains(&n) {
                return Err(Error::new(ErrorCode::Format, "cannot read a.glif"));
            }
            if self.moves.contains(&n) {
                fs::write(self.root.join("moved"), "x".repeat(n as usize))?;
            }
            if self.begins_saving.contains(&n) {
                let history = self.root.join(HISTORY_DIR);
                let (marked, is_marked) = std::sync::mpsc::channel();
                std::thread::spawn(move || {
                    let mark = mark_saving(&history);
                    let _ = marked.send(());
                    std::thread::sleep(Duration::from_millis(100));
                    drop(mark);
                });
                let _ = is_marked.recv();
            }
            let mut font = Font::new("Demo", "Regular", Metrics::default());
            font.brief = format!("load {n}");
            Ok(font)
        }
        fn save(&self, _: &Font) -> Result<()> {
            Ok(())
        }
        fn root(&self) -> &Path {
            &self.root
        }
        fn stamp_paths(&self) -> Vec<PathBuf> {
            vec![self.root.join("moved")]
        }
    }

    fn session(moves: Vec<u32>) -> (tempfile::TempDir, Session<MovingStore>) {
        let dir = tempfile::tempdir().unwrap();
        let store = MovingStore {
            root: dir.path().to_path_buf(),
            moves,
            ..Default::default()
        };
        let session = Session::open(store, "test").unwrap();
        (dir, session)
    }

    #[test]
    fn a_read_a_save_moved_under_is_done_again_and_a_change_without_an_entry_settles_first() {
        let (dir, mut session) = session(vec![2]);
        assert_eq!(session.font().brief, "load 1");
        // Another process wrote, with no history entry. The second read (the
        // files moved during the first) is left to settle for one poll.
        fs::write(dir.path().join("moved"), "start").unwrap();
        assert_eq!(session.reload_if_changed().unwrap(), None);
        assert_eq!(session.store().loads.get(), 3, "read again once");
        assert_eq!(session.font().brief, "load 1", "nothing taken in yet");
        // The files stay as they were: the change is taken in and reported once.
        let change = session.reload_if_changed().unwrap().expect("a change");
        assert_eq!(change.summary, "font changed on disk");
        assert_eq!(session.font().brief, "load 4");
        // The files have settled: there is nothing more to take in.
        assert_eq!(session.reload_if_changed().unwrap(), None);
    }

    // A save caught between its files and its history entry is a moment that
    // a CLI test can only hope to hit; here the test holds the save mark over
    // it.
    #[test]
    fn a_change_is_not_told_while_its_save_holds_the_font() {
        let (dir, mut session) = session(vec![]);
        let held = mark_saving(&session.dir).unwrap();
        // The files of the save landed; its entry is not written yet. However
        // many polls pass, nothing is reported or taken in.
        fs::write(dir.path().join("moved"), "start").unwrap();
        for _ in 0..5 {
            assert_eq!(session.reload_if_changed().unwrap(), None);
        }
        assert_eq!(session.font().brief, "load 1");
        // The save released the mark: what the files hold now is reported, once.
        drop(held);
        let change = session.reload_if_changed().unwrap().expect("a change");
        assert_eq!(change.summary, "font changed on disk");
        assert_eq!(session.reload_if_changed().unwrap(), None);
    }

    #[test]
    fn opening_reads_again_when_a_save_moves_the_files_during_the_read() {
        let (_dir, session) = session(vec![1]);
        assert_eq!(session.font().brief, "load 2");
    }

    // A save that has begun but moved no file yet when the read ends is a
    // moment of microseconds, which no command can hit on cue.
    #[test]
    fn opening_reads_again_when_a_save_begins_during_the_read() {
        let dir = tempfile::tempdir().unwrap();
        let store = MovingStore {
            root: dir.path().to_path_buf(),
            begins_saving: vec![1],
            ..Default::default()
        };
        let session = Session::open(store, "test").unwrap();
        assert_eq!(session.font().brief, "load 2");
    }

    // Windows refuses to open a file that a save replaces at that moment; no
    // command can make the refusal happen on cue.
    #[test]
    fn opening_reads_again_when_a_read_fails_for_a_moment() {
        let dir = tempfile::tempdir().unwrap();
        let store = MovingStore {
            root: dir.path().to_path_buf(),
            fails: vec![1],
            ..Default::default()
        };
        let session = Session::open(store, "test").unwrap();
        assert_eq!(session.font().brief, "load 2");
    }

    #[test]
    fn opening_fails_with_the_fault_when_every_read_fails() {
        let dir = tempfile::tempdir().unwrap();
        let store = MovingStore {
            root: dir.path().to_path_buf(),
            fails: (1..=RELOAD_TRIES as u32 + 1).collect(),
            ..Default::default()
        };
        let error = Session::open(store, "test").expect_err("the files cannot be read");
        assert_eq!(error.code, ErrorCode::Format);
    }

    // The edit wait of the process is a setting of the whole process, so the
    // test that a read does not spend it sits beside the session. The
    // CLI test `an_edit_waits_out_the_hold_and_a_read_goes_ahead` shows the
    // same from outside.
    #[test]
    fn opening_goes_ahead_while_a_change_is_worked_out() {
        let dir = tempfile::tempdir().unwrap();
        let history = dir.path().join(HISTORY_DIR);
        fs::create_dir_all(&history).unwrap();
        // Another session works out a change: it holds the edit lock, and has
        // not begun to save.
        let held = lock_within(&history, Duration::ZERO, None).unwrap();
        let store = MovingStore {
            root: dir.path().to_path_buf(),
            ..Default::default()
        };
        let started = Instant::now();
        let session = Session::open(store, "test").expect("the font is read while it is held");
        assert_eq!(session.font().brief, "load 1");
        assert!(
            started.elapsed() < edit_wait(),
            "the read waited for the change ({:?})",
            started.elapsed()
        );
        drop(held);
    }

    #[test]
    fn a_save_that_keeps_moving_the_files_is_left_to_the_next_poll() {
        let (dir, mut session) = session((2..20).collect());
        fs::write(dir.path().join("moved"), "start").unwrap();
        assert_eq!(session.reload_if_changed().unwrap(), None);
        assert_eq!(session.font().brief, "load 1", "a torn read was kept");
        assert_eq!(session.store().loads.get(), 1 + RELOAD_TRIES as u32);
    }
}

// Why not the CLI or the UI: no reply or window shows whether the hold notices another holder
// of the font, or how the waits between tries grow. The cancel scenario of the apps shows only
// that a save was never torn.
#[cfg(test)]
mod hold_tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn the_hold_is_had_only_while_no_one_else_holds_the_font() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join(HISTORY_DIR);
        fs::create_dir_all(&dir).unwrap();
        let held = lock_within(&dir, Duration::ZERO, None).unwrap();
        assert!(hold_against_edits(root.path()).is_none());
        drop(held);
        assert!(hold_against_edits(root.path()).is_some());
    }

    #[test]
    fn the_backoff_schedule_grows_and_stays_within_the_ceiling() {
        // The pauses grow as misses add up.
        assert!(backoff_step_ms(0) < backoff_step_ms(1));
        assert!(backoff_step_ms(1) < backoff_step_ms(2));
        assert!(backoff_step_ms(8) > backoff_step_ms(4));
        // And, jitter or not, a nap capped to a ceiling never overshoots it.
        let ceiling = Duration::from_millis(5);
        for attempt in 0..16 {
            for jitter in [0, 1, 100, 100_000] {
                let nap = backoff_sleep(attempt, jitter, ceiling);
                assert!(
                    nap <= ceiling,
                    "attempt {attempt} jitter {jitter}: {nap:?} > {ceiling:?}"
                );
            }
        }
        // Without a cap the nap grows with the attempt.
        assert!(
            backoff_sleep(0, 0, Duration::from_secs(60))
                < backoff_sleep(4, 0, Duration::from_secs(60))
        );
    }

    #[test]
    fn a_held_lock_returns_the_clear_error_naming_the_font() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join(HISTORY_DIR);
        fs::create_dir_all(&dir).unwrap();
        let held = lock_within(&dir, Duration::ZERO, None).unwrap();
        let err = lock_within(&dir, Duration::from_millis(50), None).unwrap_err();
        assert_eq!(err.code, ErrorCode::Locked);
        assert!(
            err.message.contains("retry after it finishes"),
            "{}",
            err.message
        );
        let font = dir.parent().unwrap().display().to_string();
        assert!(err.message.contains(&font), "{}", err.message);
        drop(held);
    }

    #[test]
    fn a_waiter_takes_the_lock_once_the_holder_releases_it() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join(HISTORY_DIR);
        fs::create_dir_all(&dir).unwrap();
        // A holder that lets go after a short while, as a save finishing
        // does. It says when it holds the lock, so the waiter below starts
        // while the font is genuinely taken.
        let (held_tx, held_rx) = std::sync::mpsc::channel();
        let held_dir = dir.clone();
        let holder = std::thread::spawn(move || {
            let held = lock_within(&held_dir, Duration::ZERO, None).unwrap();
            held_tx.send(()).unwrap();
            std::thread::sleep(Duration::from_millis(200));
            drop(held);
        });
        held_rx.recv().unwrap();
        let start = Instant::now();
        let took = lock_within(&dir, Duration::from_secs(10), None).unwrap();
        // It waited for the holder, not for the ceiling: the lock was still
        // taken for most of the holder's nap, so a fast fail would have
        // returned `Locked` long before it finished.
        assert!(
            start.elapsed() >= Duration::from_millis(100),
            "the waiter should have waited for the holder, not failed fast"
        );
        drop(took);
        holder.join().unwrap();
    }
}

// Why not the CLI or the UI: a leaked file handle shows only after hours in the app, as "too
// many open files". This test counts the open files of its own process instead.
#[cfg(test)]
mod lock_handle_tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn open_files() -> usize {
        fs::read_dir("/dev/fd").map(|d| d.count()).unwrap_or(0)
    }

    #[test]
    fn taking_the_lock_again_and_again_leaks_no_file_handle() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join(HISTORY_DIR);
        fs::create_dir_all(&dir).unwrap();
        // Warm up whatever the first take opens for good.
        drop(lock_within(&dir, Duration::ZERO, None).unwrap());
        let before = open_files();
        for _ in 0..200 {
            drop(lock_within(&dir, Duration::ZERO, None).unwrap());
        }
        let held = lock_within(&dir, Duration::ZERO, None).unwrap();
        for _ in 0..50 {
            assert!(lock_within(&dir, Duration::ZERO, None).is_err());
        }
        drop(held);
        assert!(open_files() <= before + 2, "{before} -> {}", open_files());
    }
}
