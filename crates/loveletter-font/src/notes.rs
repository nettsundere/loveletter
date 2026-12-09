//! Notes: how a person steers an agent, and how an agent answers. A note is
//! attached to a glyph, a region or a point of one, or a run of text. The
//! change that addresses a note resolves it by its history id. Every surface
//! builds its note ops here, so the app and the CLI write the same note.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crate::model::{Font, Metrics, Note, NoteStatus, NoteTarget};
use crate::ops::Op;
use crate::session::{FontStore, Session};
use crate::{Error, ErrorCode, Result};

/// A note's text, cut to the length of a history summary.
pub fn short(text: &str) -> String {
    let line = text.lines().next().unwrap_or_default().trim();
    let mut out: String = line.chars().take(40).collect();
    if line.chars().count() > 40 || text.lines().count() > 1 {
        out.push('…');
    }
    out
}

pub(crate) fn not_found(id: u64) -> Error {
    Error::new(ErrorCode::NotFound, format!("there is no note {id}"))
        .with_hint("Run `loveletter note list` to see the notes and their ids.")
}

/// The note with this id.
pub fn note(font: &Font, id: u64) -> Result<&Note> {
    font.notes
        .iter()
        .find(|n| n.id == id)
        .ok_or_else(|| not_found(id))
}

/// The id that a new note gets.
pub fn next_id(font: &Font) -> u64 {
    font.notes.iter().map(|n| n.id).max().unwrap_or(0) + 1
}

/// The notes still waiting for a change, in the order that they were
/// written.
pub fn open(font: &Font) -> impl Iterator<Item = &Note> {
    font.notes.iter().filter(|n| n.status == NoteStatus::Open)
}

/// The open notes attached to `glyph` itself (the whole glyph, a region or
/// a point of it), by id, oldest first. They hold what a person already
/// said about the glyph, to show beside what the tool reports about it.
pub fn open_about(font: &Font, glyph: &str) -> Vec<u64> {
    open(font)
        .filter(|n| match &n.target {
            NoteTarget::Glyph { glyph: g }
            | NoteTarget::Region { glyph: g, .. }
            | NoteTarget::Handle { glyph: g, .. } => g == glyph,
            NoteTarget::TextRun { .. } => false,
        })
        .map(|n| n.id)
        .collect()
}

/// A text-run target: the text and the glyphs that the font lays it out
/// with.
pub fn text_run(font: &Font, text: &str) -> NoteTarget {
    let layout = crate::layout::layout_text(font, text);
    NoteTarget::TextRun {
        text: text.to_owned(),
        glyphs: layout.glyphs.into_iter().filter_map(|g| g.glyph).collect(),
    }
}

/// Each distinct word of `text` (split at white space) as a run that a note
/// may be about, in reading order. A person can then attach a note to one
/// word of the preview without selecting it with a pointer.
pub fn word_runs(font: &Font, text: &str) -> Vec<(String, NoteTarget)> {
    let mut seen: Vec<&str> = Vec::new();
    let mut out = Vec::new();
    for word in text.split_whitespace() {
        if seen.contains(&word) {
            continue;
        }
        seen.push(word);
        out.push((word.to_owned(), text_run(font, word)));
    }
    out
}

/// The op that writes a new note, and the note that it writes. The target
/// must point at something that the font has.
pub fn add(
    font: &Font,
    target: NoteTarget,
    text: &str,
    author: &str,
    created: u64,
) -> Result<(Op, Note)> {
    match &target {
        NoteTarget::Glyph { glyph } | NoteTarget::Region { glyph, .. } => {
            font.glyph(glyph)?;
        }
        NoteTarget::Handle { glyph, handle } => {
            let g = font.glyph(glyph)?;
            if !crate::editing::handles_of(g)?
                .iter()
                .any(|h| &h.id == handle)
            {
                return Err(Error::new(
                    ErrorCode::NotFound,
                    format!("glyph `{glyph}` has no handle `{handle}`"),
                )
                .with_hint(format!(
                    "Run `loveletter glyph show {glyph}` to see its strokes; handles are named handle-<stroke>-<n>."
                )));
            }
        }
        NoteTarget::TextRun { .. } => {}
    }
    let note = Note {
        id: next_id(font),
        author: author.to_owned(),
        created,
        text: text.trim().to_owned(),
        target,
        status: NoteStatus::Open,
        resolved_by: None,
        resolution: None,
    };
    note.validate()?;
    Ok((
        Op::SetNote {
            id: note.id,
            note: Some(note.clone()),
        },
        note,
    ))
}

/// The op that marks a note resolved by the history entry `by`. The caller
/// must check that the entry exists, because the font does not hold its
/// history.
pub fn resolve(font: &Font, id: u64, by: u64, resolution: Option<&str>) -> Result<Op> {
    let mut note = note(font, id)?.clone();
    note.status = NoteStatus::Resolved;
    note.resolved_by = Some(by);
    note.resolution = resolution
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_owned);
    Ok(Op::SetNote {
        id,
        note: Some(note),
    })
}

/// The op that opens a resolved note again.
pub fn reopen(font: &Font, id: u64) -> Result<Op> {
    let mut note = note(font, id)?.clone();
    if note.status == NoteStatus::Open {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("note {id} is already open"),
        ));
    }
    note.status = NoteStatus::Open;
    note.resolved_by = None;
    note.resolution = None;
    Ok(Op::SetNote {
        id,
        note: Some(note),
    })
}

/// The op that deletes a note.
pub fn delete(font: &Font, id: u64) -> Result<Op> {
    note(font, id)?;
    Ok(Op::SetNote { id, note: None })
}

/// The changes that the resolved notes name, by id: what a list of the
/// notes quotes beside each resolved note.
pub fn resolving_changes(font: &Font) -> BTreeSet<u64> {
    font.notes
        .iter()
        .filter(|n| n.status == NoteStatus::Resolved)
        .filter_map(|n| n.resolved_by)
        .collect()
}

/// The name of each change in `wanted`, by id, in the history of the font
/// whose `.loveletter` folder is in `root`. A change no longer in the
/// history is left out. Only the heads of the entries are read, from the
/// newest back to the oldest wanted change. The font itself is not read at
/// all. The history of a long-lived font can reach a gigabyte, and reading
/// its font takes seconds; a list of notes needs neither.
pub fn change_summaries(root: &Path, wanted: &BTreeSet<u64>) -> Result<BTreeMap<u64, String>> {
    let Some(&oldest) = wanted.first() else {
        return Ok(BTreeMap::new());
    };
    let session = Session::open(
        HistoryOnly {
            root: root.to_owned(),
        },
        "notes",
    )?;
    let Some(newest) = session.history_tail(1)?.0.last().map(|h| h.id) else {
        return Ok(BTreeMap::new());
    };
    // Each change is numbered after the one before it, so the oldest wanted
    // change lies at most this far from the end. A history out of order
    // (one edited by hand) is read whole when a change is not found there.
    let reach = newest.saturating_sub(oldest).saturating_add(1) as usize;
    let mut heads = session.history_tail(reach)?.0;
    let missing = wanted.iter().any(|id| !heads.iter().any(|h| h.id == *id));
    if missing && heads.len() == reach {
        heads = session.history_tail(usize::MAX)?.0;
    }
    Ok(heads
        .into_iter()
        .filter(|h| wanted.contains(&h.id))
        .map(|h| (h.id, h.summary))
        .collect())
}

/// A store that holds no font, only the history beside it. A session on
/// this store reads the heads of the history without reading the font
/// first. It never writes.
struct HistoryOnly {
    root: PathBuf,
}

impl FontStore for HistoryOnly {
    fn load(&self) -> Result<Font> {
        Ok(Font::new("", "", Metrics::default()))
    }

    fn save(&self, _font: &Font) -> Result<()> {
        Err(Error::new(
            ErrorCode::Internal,
            "the history is only read here, never written",
        ))
    }

    fn root(&self) -> &Path {
        &self.root
    }
}

/// The history entries that "undo the change that answered note `id`"
/// takes back, newest first. They are the change `by`, and the note's own
/// resolution when it lies right on top of that change (a resolution always
/// comes after its change). So the note opens again with the change undone.
/// Anything else on top stays, and undo by id refuses and names it.
pub fn undo_answer(
    entries: &[crate::session::HistoryEntry],
    cursor: u64,
    id: u64,
    by: u64,
) -> Vec<u64> {
    let resolution_on_top = entries.iter().find(|e| e.id == cursor).is_some_and(|top| {
        top.id != by
            && matches!(&top.op, Op::SetNote { id: n, note: Some(note) }
                if *n == id && note.resolved_by == Some(by))
    });
    if resolution_on_top {
        vec![cursor, by]
    } else {
        vec![by]
    }
}

/// [`undo_answer`] for the font that `session` edits. It reads only the
/// latest applied change (the one that would be the note's resolution), not
/// the whole history, because the history of a long-lived font can reach a
/// gigabyte.
pub fn undo_answer_in<S: crate::session::FontStore>(
    session: &crate::session::Session<S>,
    id: u64,
    by: u64,
) -> crate::Result<Vec<u64>> {
    let (_, cursor) = session.history_tail(0)?;
    let (top, _) = session.history_entry(cursor)?;
    Ok(undo_answer(top.as_slice(), cursor, id, by))
}

/// How many of the latest changes a Resolve button looks back through.
const LOOK_BACK: u64 = 50;

/// Whether `op` only edits notes: adds, resolves, reopens or deletes them.
fn only_notes(op: &Op) -> bool {
    match op {
        Op::SetNote { .. } => true,
        Op::Batch { ops, .. } => !ops.is_empty() && ops.iter().all(only_notes),
        _ => false,
    }
}

/// Whether `op` edits note `id`.
fn edits_note(op: &Op, id: u64) -> bool {
    match op {
        Op::SetNote { id: edited, .. } => *edited == id,
        Op::Batch { ops, .. } => ops.iter().any(|op| edits_note(op, id)),
        _ => false,
    }
}

/// The change that answers note `id` when a person resolves it with the last
/// change: the newest of `applied` (newest first) that is not a note's own
/// edit. None when an edit of the note itself comes first: nothing changed
/// in the font since the note was written, so nothing answers it yet.
pub fn answering_change(
    applied: impl IntoIterator<Item = crate::session::HistoryEntry>,
    id: u64,
) -> Option<u64> {
    for entry in applied {
        if edits_note(&entry.op, id) {
            return None;
        }
        if !only_notes(&entry.op) {
            return Some(entry.id);
        }
    }
    None
}

/// [`answering_change`] for the font that `session` edits. It reads the
/// applied changes one by one from the newest, at most [`LOOK_BACK`] of
/// them, and stops at the first that answers: the history of a long-lived
/// font can reach a gigabyte.
pub fn answering_change_in<S: crate::session::FontStore>(
    session: &crate::session::Session<S>,
    id: u64,
) -> crate::Result<Option<u64>> {
    let (_, cursor) = session.history_tail(0)?;
    let mut found = None;
    let mut stop = false;
    let mut at = cursor;
    while at > 0 && cursor - at < LOOK_BACK && !stop {
        if let (Some(entry), _) = session.history_entry(at)? {
            if edits_note(&entry.op, id) {
                stop = true;
            } else if !only_notes(&entry.op) {
                found = Some(entry.id);
                stop = true;
            }
        }
        at -= 1;
    }
    Ok(found)
}

// Why not the CLI or the UI: the apps' Undo That Change and their word picker call these
// helpers, and no command does. The histories that they must handle (another answer on top,
// entries out of order) take many steps in the app or a file edited by hand.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn entry(id: u64, op: Op) -> crate::session::HistoryEntry {
        crate::session::HistoryEntry {
            id,
            at: 0,
            actor: "cli".into(),
            summary: op.summary(),
            carried_from: None,
            inverse: op.clone(),
            op,
            ink_places: Default::default(),
            redo: None,
        }
    }

    fn resolution(note: u64, by: u64) -> Op {
        Op::SetNote {
            id: note,
            note: Some(Note {
                id: note,
                author: "person".into(),
                created: 0,
                text: "lower".into(),
                target: NoteTarget::Glyph { glyph: "n".into() },
                status: NoteStatus::Resolved,
                resolved_by: Some(by),
                resolution: None,
            }),
        }
    }

    // The apps' Undo That Change calls this. The CLI undoes by the ids that
    // an agent names, so no CLI reply shows the choice.
    #[test]
    fn undoing_an_answer_takes_its_resolution_along_and_nothing_else() {
        let change = Op::SetInfo {
            info: crate::model::FontInfo {
                family: "Demo".into(),
                style_name: "Regular".into(),
                ..Default::default()
            },
        };
        // The resolution right on top of the change: both.
        let history = vec![entry(1, change.clone()), entry(2, resolution(7, 1))];
        assert_eq!(undo_answer(&history, 2, 7, 1), vec![2, 1]);
        // Another note's resolution, or another change, on top: only the
        // change, so undo by id refuses and names what is in the way.
        let history = vec![entry(1, change.clone()), entry(2, resolution(8, 1))];
        assert_eq!(undo_answer(&history, 2, 7, 1), vec![1]);
        let history = vec![
            entry(1, change.clone()),
            entry(2, resolution(7, 1)),
            entry(3, change),
        ];
        assert_eq!(undo_answer(&history, 3, 7, 1), vec![1]);
    }

    #[test]
    fn a_change_is_named_from_the_heads_even_in_a_history_out_of_order() {
        // A history out of order comes only from editing by hand, which no
        // surface does. So no app or CLI run reaches the full read that this
        // code falls back to.
        let dir = tempfile::tempdir().unwrap();
        let history = dir.path().join(crate::session::HISTORY_DIR);
        std::fs::create_dir_all(&history).unwrap();
        let change = |id: u64, summary: &str| {
            let op = Op::SetNote { id, note: None };
            let mut e = entry(id, op);
            e.summary = summary.into();
            serde_json::to_string(&e).unwrap()
        };
        let lines = [change(1, "one"), change(9, "nine"), change(2, "two")].join("\n");
        std::fs::write(history.join("history.jsonl"), lines + "\n").unwrap();
        std::fs::write(history.join("cursor"), "3").unwrap();
        let named = |wanted: &[u64]| {
            change_summaries(dir.path(), &wanted.iter().copied().collect()).unwrap()
        };
        assert_eq!(
            named(&[1, 9]),
            BTreeMap::from([(1, "one".to_owned()), (9, "nine".to_owned())])
        );
        assert_eq!(named(&[5, 12]), BTreeMap::new());
        assert_eq!(named(&[]), BTreeMap::new());
    }

    #[test]
    fn a_long_note_is_cut_for_the_history_line() {
        assert_eq!(short("lower"), "lower");
        let long = "the drop on Ё is too small and sits too far right of the letter top";
        assert!(short(long).ends_with('…'));
        assert_eq!(short(long).chars().count(), 41);
        assert_eq!(short("two\nlines"), "two…");
    }

    #[test]
    fn each_word_of_the_preview_is_a_run_once_in_reading_order() {
        // The words are offered in the apps' target picker, which the CLI
        // does not have (it takes --text-run directly).
        let font = Font::new("T", "Regular", crate::model::Metrics::default());
        let words: Vec<String> = word_runs(&font, "  дом нефть дом ")
            .into_iter()
            .map(|(w, t)| {
                assert!(matches!(&t, NoteTarget::TextRun { text, .. } if *text == w));
                w
            })
            .collect();
        assert_eq!(words, ["дом", "нефть"]);
        assert!(word_runs(&font, "   ").is_empty());
    }

    #[test]
    fn the_answering_change_is_the_newest_that_is_not_a_notes_own() {
        let advance = Op::SetAdvance {
            glyph: "n".into(),
            advance: 500.0,
        };
        // Newest first: note 2's resolution, a change to the font, then the
        // edit of note 1.
        let applied = vec![
            entry(5, resolution(2, 3)),
            entry(4, advance),
            entry(3, resolution(1, 0)),
        ];
        // For note 1, another note's edit is passed over, and the change to
        // the font answers it.
        assert_eq!(answering_change(applied.clone(), 1), Some(4));
        // For note 2, its own edit is the newest: nothing changed since.
        assert_eq!(answering_change(applied, 2), None);
        // A history of notes only answers nothing.
        assert_eq!(answering_change(vec![entry(1, resolution(1, 0))], 2), None);
    }
}
