//! A session on one style of a family that carries the family's shared
//! edits to its other styles. The apps hold this session, so every edit that
//! a person makes reaches the other styles, as `loveletter` without `--only`
//! does.

use std::ops::{Deref, DerefMut};
use std::path::{Path, PathBuf};

use loveletter_font::{Commit, Error, ErrorCode, Font, Op, Reply, Result, Session};

use crate::{FamilyStyle, StyleCarry, UfoStore, carry_to_family};

pub struct FamilySession {
    session: Session<UfoStore>,
    actor: String,
    /// Keep edits in this style: nothing is carried (`--only`).
    only: bool,
    /// What the last edit did in the other styles.
    last_carry: Vec<StyleCarry>,
    /// The last edit would have been carried, but stayed here under `only`.
    last_only: bool,
}

impl FamilySession {
    /// Open the style `style` of the family at `path` (the first style when
    /// `None`), recording changes under `actor`.
    pub fn open(path: &Path, style: Option<&str>, actor: &str) -> Result<Self> {
        Ok(Self::around(
            Session::open(UfoStore::open_style(path, style)?, actor)?,
            actor,
        ))
    }

    /// [`FamilySession::open`] for a session that writes off an app's main
    /// thread. It waits until another process's hold ends, however long that
    /// takes (see [`Session::open_waiting_out_holds`]).
    pub fn open_waiting_out_holds(path: &Path, style: Option<&str>, actor: &str) -> Result<Self> {
        Ok(Self::around(
            Session::open_waiting_out_holds(UfoStore::open_style(path, style)?, actor)?,
            actor,
        ))
    }

    fn around(session: Session<UfoStore>, actor: &str) -> Self {
        FamilySession {
            session,
            actor: actor.to_owned(),
            only: false,
            last_carry: Vec::new(),
            last_only: false,
        }
    }

    /// Run `op` in this style and carry it to the family's other styles,
    /// unless it is an edit to this style's own look or `only` is set. A
    /// style that could not be reached is reported in `last_carry`, never
    /// as a failure of the edit made here.
    pub fn execute(&mut self, op: Op) -> Result<Reply> {
        self.last_carry.clear();
        self.last_only = false;
        let shared = loveletter_font::family::is_shared(&op);
        let before = (!self.only && shared).then(|| (self.session.font().clone(), op.clone()));
        let reply = self.session.execute(op)?;
        self.last_only = self.only && shared;
        if let Some((before, op)) = before {
            let entry = self.latest_entry();
            self.last_carry = carry_to_family(
                self.session.store(),
                &op,
                &before,
                &self.actor,
                false,
                entry,
            )
            .unwrap_or_default();
        }
        Ok(reply)
    }

    /// The number of the last change in this style: the one that the family
    /// carries to its other styles.
    fn latest_entry(&self) -> Option<u64> {
        self.session
            .next_undo_redo()
            .ok()
            .and_then(|(undo, _)| undo)
            .map(|e| e.id)
    }

    /// Undo exactly the changes that `ids` names in this style (see
    /// [`Session::undo`]). In every other style of the family, undo the part
    /// of them that was carried there. A family-wide join, or a skeleton
    /// edit carried to every style, is undone in each style from that
    /// style's own record, never by working it out again. What happened in
    /// the other styles is in [`Self::last_carry`]. With `only` set, the
    /// other styles are left as they are.
    pub fn undo(&mut self, ids: &[u64]) -> Result<Vec<loveletter_font::EntrySummary>> {
        self.last_carry.clear();
        self.last_only = false;
        let undone = self.session.undo(ids)?;
        if !self.only {
            self.last_carry = step_in_family(self.session.store(), &undone, true, &self.actor);
        }
        Ok(undone)
    }

    /// Redo exactly the changes that `ids` names in this style. In every
    /// other style, redo the part of them that was carried there, from that
    /// style's own record (see [`Self::undo`]).
    pub fn redo(&mut self, ids: &[u64]) -> Result<Vec<loveletter_font::EntrySummary>> {
        self.last_carry.clear();
        self.last_only = false;
        let redone = self.session.redo(ids)?;
        if !self.only {
            self.last_carry = step_in_family(self.session.store(), &redone, false, &self.actor);
        }
        Ok(redone)
    }

    /// [`Self::execute`] an op worked out from the font as it is on disk,
    /// under the edit lock (see `Session::execute_built`). The op is carried
    /// to the family the same way.
    pub fn execute_built(
        &mut self,
        build: impl FnOnce(&loveletter_font::Font) -> Result<Op>,
    ) -> Result<Reply> {
        self.last_carry.clear();
        self.last_only = false;
        let mut built = None;
        let reply = self.session.execute_built(|font| {
            let op = build(font)?;
            built = Some((font.clone(), op.clone()));
            Ok(op)
        })?;
        if let Some((before, op)) = built {
            let shared = loveletter_font::family::is_shared(&op);
            self.last_only = self.only && shared;
            if !self.only && shared {
                let entry = self.latest_entry();
                self.last_carry = carry_to_family(
                    self.session.store(),
                    &op,
                    &before,
                    &self.actor,
                    false,
                    entry,
                )
                .unwrap_or_default();
            }
        }
        Ok(reply)
    }

    /// Where this session edits, so that the same style can be opened again
    /// on another thread. Long work runs there in a session of its own, the
    /// way an agent's command does, and this session picks up what it writes.
    pub fn place(&self) -> SessionPlace {
        let store = self.session.store();
        let path = store
            .designspace_path()
            .unwrap_or_else(|| store.ufo_path())
            .to_path_buf();
        let style = store.designspace_path().and_then(|ds| {
            UfoStore::family_styles(ds)
                .ok()?
                .into_iter()
                .find(|s| s.ufo == store.ufo_path())
                .map(|s| s.name)
        });
        SessionPlace {
            path,
            style,
            actor: self.actor.clone(),
            only: self.only,
        }
    }

    /// The folder that holds the open font: the folder of its designspace,
    /// or of its UFO when the font has no designspace. The apps start the
    /// dialog of File › Open… there, so that the person sees the open font
    /// and the fonts beside it without finding the way again.
    pub fn folder(&self) -> Option<PathBuf> {
        let store = self.session.store();
        let font = store.designspace_path().unwrap_or_else(|| store.ufo_path());
        // A font opened by a bare file name has no folder in its path, so
        // the path is made whole first.
        let font = std::path::absolute(font).ok()?;
        font.parent().map(Path::to_path_buf)
    }

    /// Run an edit that takes long to work out, on a thread other than the
    /// one watching the font. The op is worked out from the font as it is on
    /// disk, without the edit lock, so nobody waits for the work. It is
    /// written only if the font is still the one that it was worked out from.
    /// If another edit was written in the meantime (by a person in the
    /// window, or an agent), the op is worked out again from the newer font.
    /// So that edit is kept, never written over. `commit` is the point of no
    /// return: if the work is cancelled before it, nothing is written
    /// (`Ok(None)`). The edit is carried to the family as [`Self::execute`]
    /// carries it.
    pub fn execute_worked_out<T>(
        &mut self,
        mut work: impl FnMut(&Font) -> Result<(Op, T)>,
        commit: &Commit,
    ) -> Result<Option<WorkedOut<T>>> {
        match self.execute_worked_out_or_nothing(
            |font| work(font).map(|(op, extra)| (Some(op), extra)),
            commit,
        )? {
            Some(Worked::Written(worked)) => Ok(Some(worked)),
            Some(Worked::Unchanged(_)) => Err(Error::new(
                ErrorCode::Internal,
                "the edit was worked out to nothing",
            )),
            None => Ok(None),
        }
    }

    /// [`Self::execute_worked_out`] for work that may find nothing to
    /// change (a set already even, nothing to kern). Then its op is `None`,
    /// nothing is written, and what the work reported comes back as
    /// [`Worked::Unchanged`].
    pub fn execute_worked_out_or_nothing<T>(
        &mut self,
        mut work: impl FnMut(&Font) -> Result<(Option<Op>, T)>,
        commit: &Commit,
    ) -> Result<Option<Worked<T>>> {
        for _ in 0..WORK_TRIES {
            if commit.called_off() {
                return Ok(None);
            }
            self.session.reload_if_changed()?;
            let seen = self.session.font().clone();
            let (mut op, extra) = work(&seen)?;
            if op.is_none() {
                return Ok(Some(Worked::Unchanged(extra)));
            }
            let mut moved_on = false;
            let mut called_off = false;
            let written = self.execute_built(|font| {
                if *font != seen {
                    moved_on = true;
                    return Err(Error::new(
                        ErrorCode::Conflict,
                        "the font changed meanwhile",
                    ));
                }
                if !commit.commit() {
                    called_off = true;
                    return Err(Error::new(ErrorCode::Conflict, "called off"));
                }
                op.take()
                    .ok_or_else(|| Error::new(ErrorCode::Internal, "the edit was written already"))
            });
            match written {
                Ok(reply) => {
                    return Ok(Some(Worked::Written(WorkedOut {
                        reply,
                        cursor: self.session.cursor(),
                        extra,
                        carry: self.take_carry(),
                        only: self.take_only(),
                    })));
                }
                Err(_) if called_off => return Ok(None),
                Err(_) if moved_on => continue,
                Err(e) => return Err(e),
            }
        }
        Err(Error::new(
            ErrorCode::Conflict,
            "the font kept changing while the edit was worked out, so it was not written",
        )
        .with_hint("Wait until the other edits are done, then do it again."))
    }

    /// What an edit made in another session of this style did in the
    /// family, passed on through this session. The surface shows it on the
    /// last-change line, as it shows the carry of its own edits.
    pub fn record_carry(&mut self, carry: Vec<StyleCarry>, only: bool) {
        self.last_carry = carry;
        self.last_only = only;
    }

    pub fn set_only(&mut self, only: bool) {
        self.only = only;
    }

    pub fn only(&self) -> bool {
        self.only
    }

    pub fn last_carry(&self) -> &[StyleCarry] {
        &self.last_carry
    }

    /// What the last edit did in the other styles, returned once. The apps
    /// show it on the last-change line, whichever action made the edit
    /// (editor, menu or sheet), and never twice.
    pub fn take_carry(&mut self) -> Vec<StyleCarry> {
        std::mem::take(&mut self.last_carry)
    }

    /// Whether the last edit was one that the family would have shared, but
    /// that stayed in this style under `only`. It is returned once. The apps
    /// show "In Bold only" on the last-change line, so a kept edit is never
    /// silent.
    pub fn take_only(&mut self) -> bool {
        std::mem::take(&mut self.last_only)
    }

    /// The family's styles, first style first; a lone UFO is a family of one.
    pub fn styles(&self) -> Vec<FamilyStyle> {
        let store = self.session.store();
        let path = store.designspace_path().unwrap_or_else(|| store.ufo_path());
        UfoStore::family_styles(path).unwrap_or_default()
    }

    /// Whether the family still lists the style that this session edits. A
    /// style removed from the family (an agent's `font remove-style`) while a
    /// window shows it is no longer listed, and the window switches to the
    /// first style.
    pub fn listed(&self) -> bool {
        let store = self.session.store();
        let Some(ds) = store.designspace_path() else {
            return true;
        };
        UfoStore::family_styles(ds)
            .map(|styles| styles.iter().any(|s| s.ufo == store.ufo_path()))
            .unwrap_or(true)
    }

    /// The name of the style that this session edits.
    pub fn style(&self) -> String {
        self.session.font().info.style_name.clone()
    }

    /// The family's first style, when this session edits another one. The
    /// check for "draws the glyph its own way" compares against it.
    pub fn first_style(&self) -> Option<loveletter_font::Font> {
        use loveletter_font::FontStore;
        let ds = self.session.store().designspace_path()?;
        let first = UfoStore::open_style(ds, None).ok()?;
        if first.ufo_path() == self.session.store().ufo_path() {
            return None;
        }
        first.load().ok()
    }

    /// The glyphs that this style draws its own way, compared with the first
    /// style.
    pub fn overridden(&self) -> std::collections::BTreeSet<String> {
        let Some(first) = self.first_style() else {
            return Default::default();
        };
        self.session
            .font()
            .glyphs
            .values()
            .filter(|g| {
                first.glyphs.get(&g.name).is_none_or(|f| {
                    !loveletter_font::family::follows_family(self.session.font(), f, g)
                })
            })
            .map(|g| g.name.clone())
            .collect()
    }
}

/// How far back a style's history is read for the carried part of a
/// change, when that part is not the style's latest entry. This is enough
/// to name it, without reading all of a long history.
const CARRIED_LOOKBACK: usize = 64;

/// Undo (`undo`) or redo, in each other style of the family, the carried
/// part of the changes `stepped` made in the style that `store` opens (see
/// [`loveletter_font::CarriedFrom`]). Each style steps from its own record.
/// It steps only while that part is the style's next step, so an edit made
/// there since then is never undone with it. For a style whose part is not
/// its next step, the reply names the style and how to undo the part there.
/// Styles that hold no part of `stepped` are left out. A style that belongs
/// to no family gets nothing.
pub fn step_in_family(
    store: &UfoStore,
    stepped: &[loveletter_font::EntrySummary],
    undo: bool,
    actor: &str,
) -> Vec<StyleCarry> {
    let Some(ds) = store.designspace_path() else {
        return Vec::new();
    };
    let Ok(styles) = UfoStore::family_styles(ds) else {
        return Vec::new();
    };
    let Some(here) = styles.iter().find(|s| s.ufo == store.ufo_path()) else {
        return Vec::new();
    };
    let ours = |from: &Option<loveletter_font::CarriedFrom>| {
        from.as_ref()
            .is_some_and(|f| f.style == here.name && stepped.iter().any(|e| e.id == f.entry))
    };
    let mut rows = Vec::new();
    for style in styles.iter().filter(|s| s.ufo != store.ufo_path()) {
        let reached = (|| -> Result<Option<std::result::Result<(), String>>> {
            let mut other = Session::open(UfoStore::open_style(ds, Some(&style.name))?, actor)?;
            other.set_implied_marks(false);
            let mut stepped_here = false;
            loop {
                let (to_undo, to_redo) = other.next_undo_redo()?;
                let Some(next) = (if undo { to_undo } else { to_redo }) else {
                    break;
                };
                let (head, _) = other.history_head(next.id)?;
                if !head.is_some_and(|h| ours(&h.carried_from)) {
                    break;
                }
                if undo {
                    other.undo(&[next.id])?;
                } else {
                    other.redo(&[next.id])?;
                }
                stepped_here = true;
            }
            if stepped_here {
                return Ok(Some(Ok(())));
            }
            // A carried part further back: the style has changed since, and
            // its own edit is not undone with it.
            let (heads, cursor) = other.history_tail(CARRIED_LOOKBACK)?;
            let waiting = heads
                .iter()
                .filter(|h| (h.id <= cursor) == undo)
                .find(|h| ours(&h.carried_from));
            Ok(waiting.map(|h| {
                Err(format!(
                    "{} changed after it took this change, so its share (#{} \u{201c}{}\u{201d}) is left as it is: run `loveletter --in-style {} {} --id {}` after taking back what came after it",
                    style.name,
                    h.id,
                    h.summary,
                    style.name,
                    if undo { "undo" } else { "redo" },
                    h.id
                ))
            }))
        })();
        match reached {
            Ok(None) => {}
            Ok(Some(Ok(()))) => rows.push(StyleCarry {
                style: style.name.clone(),
                carried: true,
                kept: Vec::new(),
                error: None,
            }),
            Ok(Some(Err(why))) => rows.push(StyleCarry {
                style: style.name.clone(),
                carried: false,
                kept: Vec::new(),
                error: Some(why),
            }),
            Err(e) => rows.push(StyleCarry {
                style: style.name.clone(),
                carried: false,
                kept: Vec::new(),
                error: Some(e.message),
            }),
        }
    }
    rows
}

/// How [`SessionPlace::join_letters_with`] works out the joining. Given the
/// font and whether the work was cancelled, it returns the joining and the
/// letters to name as left apart.
pub type JoinWork<'a> = dyn Fn(
        &loveletter_font::Font,
        &dyn Fn() -> bool,
    ) -> Result<(
        loveletter_font::cursive::Joining,
        Vec<loveletter_font::cursive::Skipped>,
    )> + 'a;

/// What Join Letters reports besides its op: how many letters join, the
/// letters left apart with the reason, and how many forms that a person
/// edited by hand were kept as they are.
pub type JoinedLetters = (usize, Vec<loveletter_font::cursive::Skipped>, usize);

/// How many times [`FamilySession::execute_worked_out`] works out an edit
/// again, when the font keeps changing under it, before it gives up.
const WORK_TRIES: usize = 4;

/// Where a [`FamilySession`] edits: enough to open the same style again on
/// another thread.
#[derive(Debug, Clone)]
pub struct SessionPlace {
    path: PathBuf,
    style: Option<String>,
    actor: String,
    only: bool,
}

/// The `loveletter` command, if this build has one beside it. The search
/// order is: an explicit path (`LOVELETTER_CLI`), then beside the running
/// binary (where a workspace build and the app bundle put it), then the PATH.
pub fn cli() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("LOVELETTER_CLI") {
        return Some(PathBuf::from(path));
    }
    // On Windows the file is `loveletter.exe`.
    let name = format!("loveletter{}", std::env::consts::EXE_SUFFIX);
    if let Ok(exe) = std::env::current_exe() {
        let beside = exe.with_file_name(&name);
        if beside.is_file() {
            return Some(beside);
        }
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(&name))
        .find(|candidate| candidate.is_file())
}

/// What `font review --fix` did, as the command replies it.
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct FixRun {
    pub applied: Vec<FixApplied>,
    pub skipped: Vec<FixSkipped>,
}

/// One fix that ran.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct FixApplied {
    pub glyph: Option<String>,
    pub code: String,
    pub command: String,
}

/// One fix that was left to the designer or to a whole-font command.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct FixSkipped {
    pub glyph: Option<String>,
    pub code: String,
    pub fix: String,
    pub reason: String,
}

/// What `font release-check` found, as the command replies it.
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct ReleaseRun {
    /// The styles that were built and read.
    pub styles: Vec<String>,
    pub findings: Vec<ReleaseFinding>,
}

/// One thing a foundry's gate would refuse, with its fix.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct ReleaseFinding {
    pub style: String,
    pub code: String,
    pub message: String,
    pub fix: String,
}

/// The kind of a Check window row that the release check added. The style
/// stands in the glyph's place, and the row opens no glyph.
pub const RELEASE_ROW_KIND: &str = "release";

impl ReleaseRun {
    /// The findings as rows of the Check window, in the gate's order.
    pub fn check_rows(&self) -> Vec<loveletter_font::CheckRow> {
        self.findings
            .iter()
            .map(|f| loveletter_font::CheckRow {
                kind: RELEASE_ROW_KIND,
                glyph: f.style.clone(),
                message: f.message.clone(),
                fix: f.fix.clone(),
                notes: Vec::new(),
            })
            .collect()
    }
}

/// What `font compare` found, as the command replies it: each character
/// beside the first font that draws it, most different first.
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct CompareRun {
    /// How many characters had a font to compare with.
    pub compared: usize,
    /// How many characters no font named draws.
    pub no_reference: usize,
    /// The fonts used, in the order tried, with how many characters each gave.
    pub fonts: Vec<CompareFont>,
    /// The listed characters, in the order asked.
    pub rows: Vec<CompareRow>,
    /// The picture of the listed pairs, when one was asked for.
    #[serde(default)]
    pub sheet: Option<CompareSheetFile>,
}

/// A font that `font compare` took characters from.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct CompareFont {
    pub name: String,
    pub characters: usize,
}

/// One character beside its reference.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct CompareRow {
    #[serde(rename = "char")]
    pub ch: String,
    pub glyph: String,
    pub reference: String,
    pub difference: f64,
}

/// Where `font compare` wrote its picture.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct CompareSheetFile {
    pub path: String,
}

/// What `render rows` set, as the command replies it: the picture, and
/// each row with its source and what it drew.
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct TextRowsRun {
    /// The picture of the rows.
    pub path: String,
    pub rows: Vec<TextRowRun>,
}

/// One row of `render rows`.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct TextRowRun {
    /// The source as `--row` names it: `style:Bold`, `before:3`, `font:…`.
    pub source: String,
    /// The caption over the row, as the picture shows it.
    pub label: String,
    /// The digest of what the row drew.
    pub layout_sha: String,
    /// The characters of the text that the source does not draw.
    pub missing: String,
}

/// What the Blind Reading sheet asks `font reading sheets` for: the
/// characters (as typed, a file of them, or a set; one of the three), the
/// reference (other fonts, or the font some changes ago), and where and how
/// to write the sheets.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ReadingSheetsAsk {
    pub characters: Option<String>,
    pub characters_file: Option<PathBuf>,
    pub set: Option<String>,
    /// The reference fonts, in the order to try them (`--against`).
    pub against: Vec<String>,
    pub against_style: Option<String>,
    /// The font as it stood this many changes ago (`--before`).
    pub before: Option<usize>,
    /// Read what this change of the history wrote (`--change`), or this
    /// change and every later one (`--since`).
    pub change: Option<u64>,
    pub since: Option<u64>,
    /// With a change: how many of the characters built on what it wrote to
    /// read (`--sample`); the command's 60 when `None`.
    pub sample: Option<usize>,
    pub out: PathBuf,
    pub seed: u64,
    pub size: f64,
    pub reference_only: bool,
}

/// What `font reading sheets` wrote, as the command replies it.
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct ReadingSheetsRun {
    /// The characters on each set's sheets.
    pub characters: usize,
    /// Characters asked for that the font does not draw, left out.
    pub not_drawn: String,
    /// Characters that no reference font draws, left out of both sets.
    pub no_reference: String,
    /// The key file, to keep from the reader.
    pub key: String,
    pub sets: Vec<ReadingSetRun>,
    /// What to tell the reader with the sheets.
    pub reader_brief: String,
    /// With a change: what it wrote and the characters picked.
    #[serde(default)]
    pub change: Option<crate::reading_runs::ReadingChangeRun>,
}

/// One set of sheets: the font's (`font`) or the reference's (`reference`).
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct ReadingSetRun {
    pub role: String,
    pub folder: String,
    pub sheets: Vec<String>,
}

/// What `font reading score` found, as the command replies it.
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct ReadingScoreRun {
    pub font: Option<ReadingSetScore>,
    pub reference: Option<ReadingSetScore>,
    pub comparison: Option<ReadingComparison>,
    /// How the two reads differ, when one is a control read under other
    /// conditions.
    #[serde(default)]
    pub conditions: Option<String>,
    /// Several reads of the same characters, scored together.
    #[serde(default)]
    pub reads: Option<crate::reading_runs::ReadingReadsRun>,
}

/// How a reader read one set.
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct ReadingSetScore {
    /// The characters in the rows that the reader answered.
    pub answered: usize,
    pub read_right: usize,
    pub misread: Vec<ReadingMisread>,
}

/// A character read wrong, and what the reader wrote; `None` where the
/// reader skipped it.
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct ReadingMisread {
    pub char: String,
    pub read_as: Option<String>,
}

/// The font's reading beside the reference's.
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct ReadingComparison {
    /// Read right in the reference and wrong in the font.
    pub faults: Vec<ReadingMisread>,
    pub before_after: Option<ReadingBeforeAfter>,
}

/// A read of the font before and after a change.
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct ReadingBeforeAfter {
    pub worse: usize,
    pub better: usize,
}

impl SessionPlace {
    /// The Blind Reading sheet's Write Sheets: run `font reading sheets` on
    /// this style through the `loveletter` command, as an agent does.
    /// Nothing is written to the font.
    pub fn reading_sheets(&self, ask: &ReadingSheetsAsk) -> Result<ReadingSheetsRun> {
        let mut args: Vec<String> = vec!["font".into(), "reading".into(), "sheets".into()];
        if let Some(file) = &ask.characters_file {
            args.extend(["--characters-file".into(), file.display().to_string()]);
        }
        if let Some(set) = &ask.set {
            args.extend(["--set".into(), set.clone()]);
        }
        for font in &ask.against {
            args.extend(["--against".into(), font.clone()]);
        }
        if let Some(style) = &ask.against_style {
            args.extend(["--against-style".into(), style.clone()]);
        }
        if let Some(n) = ask.before {
            args.extend(["--before".into(), n.to_string()]);
        }
        if let Some(id) = ask.change {
            args.extend(["--change".into(), id.to_string()]);
        }
        if let Some(id) = ask.since {
            args.extend(["--since".into(), id.to_string()]);
        }
        if let Some(n) = ask.sample {
            args.extend(["--sample".into(), n.to_string()]);
        }
        args.extend([
            "--out".into(),
            ask.out.display().to_string(),
            "--seed".into(),
            ask.seed.to_string(),
            "--size".into(),
            ask.size.to_string(),
        ]);
        if ask.reference_only {
            args.push("--reference-only".into());
        }
        // The characters come last, after `--`, so that characters that
        // start with a hyphen are not read as a flag.
        if let Some(chars) = &ask.characters {
            args.extend(["--".into(), chars.clone()]);
        }
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let reply = self.run_cli(&args, true)?;
        serde_json::from_value(reply["result"].clone()).map_err(|e| {
            Error::new(
                ErrorCode::Internal,
                format!("the reply of font reading sheets could not be read: {e}"),
            )
        })
    }

    /// The Blind Reading sheet's Score: run `font reading score` through
    /// the `loveletter` command, as an agent does. It reads the folders'
    /// keys and the answer files, not the font. With no answer files, it
    /// scores the answers saved in each folder, and several reads together.
    pub fn reading_score(
        &self,
        dirs: &[PathBuf],
        font_answers: &[PathBuf],
        reference_answers: &[PathBuf],
    ) -> Result<ReadingScoreRun> {
        let mut args: Vec<String> = vec!["font".into(), "reading".into(), "score".into()];
        for file in font_answers {
            args.extend(["--font-answers".into(), file.display().to_string()]);
        }
        for file in reference_answers {
            args.extend(["--reference-answers".into(), file.display().to_string()]);
        }
        // The folders come after `--`, as the command asks when they follow
        // the answers.
        args.push("--".into());
        args.extend(dirs.iter().map(|d| d.display().to_string()));
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let reply = self.run_cli(&args, false)?;
        serde_json::from_value(reply["result"].clone()).map_err(|e| {
            Error::new(
                ErrorCode::Internal,
                format!("the reply of font reading score could not be read: {e}"),
            )
        })
    }

    /// The Compare Text window: run `render rows` on this style through the
    /// `loveletter` command, as an agent does. `rows` are the sources as
    /// `--row` names them, top to bottom, and the picture goes to `out`.
    /// Nothing is written to the font.
    pub fn text_rows(
        &self,
        text: &str,
        rows: &[String],
        size: f64,
        out: &Path,
    ) -> Result<TextRowsRun> {
        let size = size.to_string();
        let out = out.display().to_string();
        let mut args: Vec<&str> = vec!["render", "rows", "--size", &size, "--out", &out];
        for row in rows {
            args.push("--row");
            args.push(row);
        }
        // The text comes last, after `--`, so that a text that starts with
        // a hyphen is not read as a flag.
        args.push("--");
        args.push(text);
        let reply = self.run_cli(&args, true)?;
        serde_json::from_value(reply["result"].clone()).map_err(|e| {
            Error::new(
                ErrorCode::Internal,
                format!("the reply of render rows could not be read: {e}"),
            )
        })
    }

    /// **Compare** in the Compare Characters window: run `font compare` on
    /// this style through the `loveletter` command, as an agent does. The
    /// fonts are tried in the order given, `set` narrows the characters, and
    /// the picture of the first `top` pairs goes to `sheet`. Nothing is written
    /// to the font.
    pub fn compare_characters(
        &self,
        fonts: &[String],
        set: Option<&str>,
        top: usize,
        sheet: &Path,
    ) -> Result<CompareRun> {
        let top = top.to_string();
        let sheet = sheet.display().to_string();
        let mut args: Vec<&str> = vec!["font", "compare", "--top", &top, "--sheet", &sheet];
        for font in fonts {
            args.push("--against");
            args.push(font);
        }
        if let Some(set) = set {
            args.push("--set");
            args.push(set);
        }
        let reply = self.run_cli(&args, true)?;
        serde_json::from_value(reply["result"].clone()).map_err(|e| {
            Error::new(
                ErrorCode::Internal,
                format!("the reply of font compare could not be read: {e}"),
            )
        })
    }

    /// **Release Check** in the Check window: run `font release-check` on the
    /// family through the `loveletter` command, as an agent does, and report
    /// what the gate found. Nothing is written.
    pub fn release_check(&self) -> Result<ReleaseRun> {
        let reply = self.run_cli(&["font", "release-check"], false)?;
        serde_json::from_value(reply["result"].clone()).map_err(|e| {
            Error::new(
                ErrorCode::Internal,
                format!("the reply of font release-check could not be read: {e}"),
            )
        })
    }

    /// Run the `loveletter` command on this font as this session's actor
    /// (`in_style` adds the style and `--only` when the session keeps edits
    /// in the style) and give its reply, or its error in plain words.
    fn run_cli(&self, args: &[&str], in_style: bool) -> Result<serde_json::Value> {
        let mut command = self.cli_command(in_style)?;
        command.args(args);
        let output = command.output().map_err(|e| {
            Error::new(
                ErrorCode::Internal,
                format!("could not run the loveletter command: {e}"),
            )
        })?;
        let reply: serde_json::Value = serde_json::from_slice(&output.stdout).map_err(|e| {
            Error::new(
                ErrorCode::Internal,
                format!("the loveletter command gave no JSON reply: {e}"),
            )
        })?;
        if reply["ok"] != serde_json::Value::Bool(true) {
            let message = reply["error"]["message"]
                .as_str()
                .unwrap_or("the loveletter command failed")
                .to_owned();
            let mut error = Error::new(ErrorCode::Internal, message);
            if let Some(hint) = reply["error"]["hint"].as_str() {
                error = error.with_hint(hint);
            }
            return Err(error);
        }
        Ok(reply)
    }

    /// The `loveletter` command, set to work on this font as this session's
    /// actor. With `in_style`, it also names the style, and passes `--only`
    /// when the session keeps edits in the style.
    pub(crate) fn cli_command(&self, in_style: bool) -> Result<std::process::Command> {
        let Some(cli) = cli() else {
            return Err(Error::new(
                ErrorCode::NotFound,
                "the loveletter command was not found beside the app",
            )
            .with_hint(
                "Install the loveletter command next to the app, put it on the PATH, or name it in LOVELETTER_CLI.",
            ));
        };
        let mut command = std::process::Command::new(cli);
        loveletter_process::window::without_a_window(&mut command);
        command
            .arg("--font")
            .arg(&self.path)
            .arg("--actor")
            .arg(&self.actor);
        if in_style {
            if let Some(style) = &self.style {
                command.arg("--in-style").arg(style);
            }
            if self.only {
                command.arg("--only");
            }
        }
        Ok(command)
    }

    /// The style that the session edits, as the designspace names it.
    pub fn style(&self) -> Option<&str> {
        self.style.as_deref()
    }

    /// **Fix** in the Check window: run `font review --fix` on this style
    /// through the `loveletter` command, as an agent does, and report what
    /// it ran. The command records each fix as its own change under this
    /// session's actor, so the window takes them in as any agent's edits.
    pub fn review_fix(&self) -> Result<FixRun> {
        let reply = self.run_cli(&["font", "review", "--fix"], true)?;
        serde_json::from_value(reply["result"]["fixes"].clone()).map_err(|e| {
            Error::new(
                ErrorCode::Internal,
                format!("the reply of font review --fix could not be read: {e}"),
            )
        })
    }

    /// The font (its designspace or UFO) that the session edits. An app
    /// compares it with the font that a window shows when a task started
    /// earlier lands, so that the result of one font never lands on another.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// A separate session on the same style. It records as the same actor,
    /// and keeps edits in the style when the first session does.
    pub fn open(&self) -> Result<FamilySession> {
        let mut session = FamilySession::open(&self.path, self.style.as_deref(), &self.actor)?;
        session.set_only(self.only);
        Ok(session)
    }

    /// [`SessionPlace::open`] for an app's edit that is queued behind another
    /// process's hold. The session waits until the hold ends, however long
    /// that takes, both to read the font and to write the edit. So the edit
    /// is never refused for having waited (see
    /// [`Session::open_waiting_out_holds`]).
    pub fn open_waiting_out_holds(&self) -> Result<FamilySession> {
        let mut session =
            FamilySession::open_waiting_out_holds(&self.path, self.style.as_deref(), &self.actor)?;
        session.set_only(self.only);
        Ok(session)
    }

    /// Font > Join Letters in either app, off its main thread. It does what
    /// `font join on` (`on`) or `font join off` does in this style. A
    /// separate session works out and writes the change, and carries it to
    /// the family (see [`FamilySession::execute_worked_out`]). The extra is
    /// how many letters join, or stop joining. `Ok(None)`: cancelled before
    /// anything was written.
    pub fn join_letters(&self, on: bool, commit: &Commit) -> Result<Option<WorkedOut<usize>>> {
        let mut session = self.open()?;
        session.execute_worked_out(
            |font| {
                let joining = if on {
                    loveletter_font::cursive::join_on(font)?
                } else {
                    loveletter_font::cursive::join_off(font)
                };
                let letters = joining.letters.len();
                let op = joining.op.ok_or_else(|| {
                    Error::new(
                        ErrorCode::Validation,
                        if on {
                            "the letters join already"
                        } else {
                            "the letters do not join"
                        },
                    )
                })?;
                Ok((op, letters))
            },
            commit,
        )
    }

    /// [`SessionPlace::join_letters`] with the joining worked out by `join`
    /// (given the font and whether the work was cancelled), with the letters
    /// to name as left apart. The apps pass the joining that reads the
    /// capitals in words, as `font join on` does. The extra is how many
    /// letters join, and the letters left apart with the reason. Off is
    /// `font join off`.
    pub fn join_letters_with(
        &self,
        on: bool,
        commit: &Commit,
        join: &JoinWork<'_>,
    ) -> Result<Option<WorkedOut<JoinedLetters>>> {
        let mut session = self.open()?;
        session.execute_worked_out(
            |font| {
                let (joining, apart) = if on {
                    join(font, &|| commit.called_off())?
                } else {
                    (loveletter_font::cursive::join_off(font), Vec::new())
                };
                let letters = joining.letters.len();
                let kept_by_hand = joining.kept_by_hand.len();
                let op = joining.op.ok_or_else(|| {
                    Error::new(
                        ErrorCode::Validation,
                        if on {
                            "the letters join already"
                        } else {
                            "the letters do not join"
                        },
                    )
                })?;
                Ok((op, (letters, apart, kept_by_hand)))
            },
            commit,
        )
    }

    /// Font > Even the Colour in either app, off its main thread. It does
    /// what `font even` does in this style, and a separate session works out
    /// and writes the change (see
    /// [`FamilySession::execute_worked_out_or_nothing`]). `told` receives how
    /// many ideographs, out of how many, are drawn again in the current
    /// round. The change comes back without its op. `Ok(None)`: cancelled
    /// before anything was written.
    pub fn even_colour(
        &self,
        commit: &Commit,
        told: &dyn Fn(usize, usize),
    ) -> Result<Option<Worked<loveletter_font::EvenChange>>> {
        let mut session = self.open()?;
        session.execute_worked_out_or_nothing(
            |font| match loveletter_font::even_colour_until(font, &|| commit.called_off(), told)? {
                Some(mut change) => Ok((change.op.take(), change)),
                None => Err(Error::new(ErrorCode::Conflict, "called off")),
            },
            commit,
        )
    }

    /// Font > Balance the Set in either app, off its main thread. It does
    /// what `font balance` does in this style, and a separate session works
    /// out and writes the change (see
    /// [`FamilySession::execute_worked_out_or_nothing`]). `told` receives how
    /// many characters, out of how many, are set in the current round. The
    /// change comes back without its op. `Ok(None)`: cancelled before
    /// anything was written.
    pub fn balance(
        &self,
        commit: &Commit,
        told: &dyn Fn(usize, usize),
    ) -> Result<Option<Worked<loveletter_font::han_balance::BalanceChange>>> {
        let mut session = self.open()?;
        session.execute_worked_out_or_nothing(
            |font| match loveletter_font::han_balance::balance_until(
                font,
                None,
                &|| commit.called_off(),
                told,
            )? {
                Some(mut change) => Ok((change.op.take(), change)),
                None => Err(Error::new(ErrorCode::Conflict, "called off")),
            },
            commit,
        )
    }

    /// Font > Lay Out Stale Han Characters in either app, off its main
    /// thread. It does what `glyph compose --stale` does: every composed
    /// character that an older layout rule laid out is laid out again from
    /// the structure that it keeps, as one undo step (see
    /// [`FamilySession::execute_worked_out_or_nothing`]). `told` receives how
    /// many characters are laid out, of how many. The result comes back
    /// without its op. `Ok(None)`: cancelled before anything was written.
    pub fn compose_stale(
        &self,
        commit: &Commit,
        told: &dyn Fn(usize, usize),
    ) -> Result<Option<Worked<loveletter_font::han_compose::ComposedAgain>>> {
        let mut session = self.open()?;
        session.execute_worked_out_or_nothing(
            |font| match loveletter_font::han_compose::compose_again_until(
                font,
                &[],
                true,
                &[],
                &|| commit.called_off(),
                told,
            )? {
                Some(mut again) => Ok((again.op.take(), again)),
                None => Err(Error::new(ErrorCode::Conflict, "called off")),
            },
            commit,
        )
    }

    /// Font > Auto Kern in either app, off its main thread. It does what
    /// `kern auto` does in this style, as one change with the name that the
    /// CLI gives it. A separate session works out and writes the change (see
    /// [`FamilySession::execute_worked_out_or_nothing`]). The kerning comes
    /// back without its ops. `Ok(None)`: cancelled before anything was
    /// written.
    pub fn auto_kern(&self, commit: &Commit) -> Result<Option<Worked<loveletter_font::AutoKern>>> {
        let mut session = self.open()?;
        session.execute_worked_out_or_nothing(kern_from_shapes, commit)
    }

    /// Font > Auto Kern (`words` false) or Auto Kern from Words (`words`
    /// true) in either app, off its main thread, one kerning at a time in
    /// the same sheet. From words, it does what `kern auto --words` does in
    /// this style. The frequent pairs of the font's scripts set the
    /// sidebearings. Then only the pairs that occur in words are kerned, in
    /// the font's effective voice, as one change. A separate session works
    /// out and writes the change (see
    /// [`FamilySession::execute_worked_out_or_nothing`]). What was kerned
    /// comes back without its ops. `Ok(None)`: cancelled before anything
    /// was written.
    pub fn kern(&self, words: bool, commit: &Commit) -> Result<Option<Worked<Kerned>>> {
        let mut session = self.open()?;
        session.execute_worked_out_or_nothing(
            |font| {
                if words {
                    kern_from_words(font).map(|(op, fit)| (op, Kerned::Words(fit)))
                } else {
                    kern_from_shapes(font).map(|(op, auto)| (op, Kerned::Shapes(auto)))
                }
            },
            commit,
        )
    }
}

impl SessionPlace {
    /// Font > Auto Kern Vertical in either app, off its main thread. It does
    /// what `kern auto --vertical` does in this style, as one change with the
    /// name that the CLI gives it. A separate session works out and writes
    /// the change (see [`FamilySession::execute_worked_out_or_nothing`]).
    /// What was kerned comes back. `Ok(None)`: cancelled before anything was
    /// written.
    pub fn kern_vertical(
        &self,
        commit: &Commit,
    ) -> Result<Option<Worked<loveletter_font::vertical_kerning::VerticalKerning>>> {
        let mut session = self.open()?;
        session
            .execute_worked_out_or_nothing(loveletter_font::vertical_kerning::auto_kern_op, commit)
    }
}

impl SessionPlace {
    /// An edit already worked out on the main thread (the pen that Pen
    /// Advice proposed). A separate session writes it off the main thread
    /// and carries it to the family (see [`FamilySession::execute_worked_out`]).
    /// A new pen draws every letter again and kerns again what is kept up to
    /// date with the shapes, which takes seconds on a whole font. The extra
    /// reports what the write kerned again. `Ok(None)`: cancelled before
    /// anything was written.
    pub fn execute(&self, op: Op, commit: &Commit) -> Result<Option<Worked<Rekerned>>> {
        let mut session = self.open()?;
        let Some(worked) = session.execute_worked_out(|_| Ok((op.clone(), ())), commit)? else {
            return Ok(None);
        };
        Ok(Some(Worked::Written(WorkedOut {
            reply: worked.reply,
            cursor: worked.cursor,
            extra: Rekerned {
                pairs: session.last_rekern(),
                waited: session.kerning_waited(),
            },
            carry: worked.carry,
            only: worked.only,
        })))
    }
}

/// What an edit kerned again where the kerning is kept up to date with the
/// shapes (see [`Session::last_rekern`] and [`Session::kerning_waited`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rekerned {
    /// How many pairs were kerned again.
    pub pairs: usize,
    /// Whether the kerning would have changed but waits for Auto Kern.
    pub waited: bool,
}

/// What [`SessionPlace::kern`] kerned: every pair from the shapes, or the
/// pairs that occur in words, after the sidebearings were set.
#[derive(Debug)]
pub enum Kerned {
    Shapes(loveletter_font::AutoKern),
    Words(loveletter_font::WordFit),
}

/// `kern auto` on `font`: the change, with the name that the CLI gives it
/// (`None` when nothing needs kerning), and the kerning without its ops.
fn kern_from_shapes(font: &Font) -> Result<(Option<Op>, loveletter_font::AutoKern)> {
    let mut auto = loveletter_font::auto_kern(font, None, None)?;
    let ops = std::mem::take(&mut auto.ops);
    let op = (!ops.is_empty()).then(|| Op::Batch {
        label: Some(format!("kern {} pairs", auto.pairs)),
        ops,
    });
    Ok((op, auto))
}

/// `kern auto --words` on `font`, in its effective voice. (Every later
/// re-kern of a font that is kept up to date with its shapes uses that
/// voice.) Returns the change that spaces and kerns (`None` when nothing
/// moves), and the fit without its ops.
fn kern_from_words(font: &Font) -> Result<(Option<Op>, loveletter_font::WordFit)> {
    let (model, _, _) = loveletter_font::effective_model(font)?;
    let mut fit = loveletter_font::even_words(font, &model, None, &[])?;
    let ops = std::mem::take(&mut fit.ops);
    let op = (!ops.is_empty()).then(|| Op::Batch {
        label: Some(format!(
            "space {} glyphs and kern {} pairs from words",
            fit.sidebearings.len(),
            fit.kerning.pairs
        )),
        ops,
    });
    Ok((op, fit))
}

/// The result of work that may find nothing to change (see
/// [`FamilySession::execute_worked_out_or_nothing`]).
#[derive(Debug)]
pub enum Worked<T> {
    /// The edit was written.
    Written(WorkedOut<T>),
    /// The work found nothing to change, and nothing was written: what the
    /// work reported.
    Unchanged(T),
}

/// The result of an edit worked out off the watching thread.
#[derive(Debug)]
pub struct WorkedOut<T> {
    pub reply: Reply,
    /// The history position that the edit was written at. The watching
    /// session has picked up the edit once its own [`Session::cursor`]
    /// reaches this position.
    pub cursor: u64,
    /// What the work reported besides the op (how many letters joined).
    pub extra: T,
    /// What the edit did in the family's other styles.
    pub carry: Vec<StyleCarry>,
    /// The edit would have been carried, but stayed in this style.
    pub only: bool,
}

impl std::fmt::Debug for FamilySession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FamilySession")
            .field("style", &self.style())
            .field("only", &self.only)
            .finish()
    }
}

impl Deref for FamilySession {
    type Target = Session<UfoStore>;
    fn deref(&self) -> &Self::Target {
        &self.session
    }
}

impl DerefMut for FamilySession {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.session
    }
}
