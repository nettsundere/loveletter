//! Rebuild a font from its history onto a new base: the same decisions
//! made again on a fresh copy of its template, or on another font.
//!
//! The recipe of a font is its history: every change recorded with who made
//! it. Lords Connected's recipe lived in an agent's script instead (`г` as
//! a mirrored `s`, `Г` as a crane, the bold at 575, the loop of `y`). So a
//! new template version meant running the script again by hand. Here the
//! history is the script. Its entries are of three kinds, by level:
//!
//! - **Decisions**, replayed as recorded: a skeleton drawn, a pen set, a
//!   pair kerned by hand, a letter told to join, a note. Whoever made them
//!   (a person or an agent), they belong to the font.
//! - **Runs**, made again on the new base rather than copied: joining the
//!   letters (`font join on|off`), the automatic kerning (`kern auto`),
//!   natural variation (`font variants on|off`) and another template's
//!   glyphs (`font add-template`). Their output is drawn from the font's
//!   letters, so copying it would bring the old base's letters back. A
//!   family carries `join on` to a style in the same way.
//! - **Consequences**, left out: the kerning that a change redid by itself
//!   (the run at the end measures it all), the joined forms that a letter
//!   brought along (the new base draws its own), outlines refitted on
//!   opening, and an earlier rebuild (the entries that it replayed are
//!   replayed directly).
//!
//! The rebuild skips what no longer applies (a glyph that the new base
//! lacks, a change that the base refuses) and gives the reason, so nothing
//! is silent. Where the new base names a letter its own way, glyph names
//! are mapped by code point. The result is one change to the font that
//! receives it: the difference between that font as it is and as rebuilt,
//! in one undo step.

use std::collections::{BTreeMap, BTreeSet};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::model::{Font, Metrics};
use crate::ops::{Op, apply, restore_derived_outlines};
use crate::session::{FontStore, HistoryEntry, Session};
use crate::{Error, ErrorCode, Result};

/// The text that a rebuild's own history entry starts with, so that a later
/// rebuild can recognise it.
pub const REBUILD_LABEL: &str = "rebuild onto";

/// What happened to one history entry in the rebuild.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RebuiltEntry {
    pub id: u64,
    pub actor: String,
    pub summary: String,
    /// How it was made differently (changed), or why it was left out
    /// (skipped); nothing for an entry replayed as recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub how: Option<String>,
    /// The parts of it that did not apply, each with the reason.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts_skipped: Vec<SkippedPart>,
}

/// One op of an entry that did not apply.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SkippedPart {
    /// The op's kind, as the schema names it: `set_strokes`.
    pub op: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub glyph: Option<String>,
    pub reason: String,
}

/// The computed rebuild: the change, and what became of each entry.
#[derive(Debug, Clone, PartialEq)]
pub struct Rebuilt {
    /// The change that turns the receiving font into the rebuilt one;
    /// `None` when they are already the same.
    pub op: Option<Op>,
    /// Entries replayed as recorded.
    pub applied: Vec<RebuiltEntry>,
    /// Entries made again on the new base, or replayed in part.
    pub changed: Vec<RebuiltEntry>,
    /// Entries left out.
    pub skipped: Vec<RebuiltEntry>,
    /// Glyph names of the font replayed under another name in the base.
    pub mapped: BTreeMap<String, String>,
    /// Glyphs that the change draws anew, adds or removes in the receiving font.
    pub glyphs: Vec<String>,
    /// Whether the kerning was measured again at the end.
    pub kerned: bool,
    /// Glyphs that the new base draws differently from the drawing that a
    /// recorded edit was made over. The edit was replayed and stands, so the
    /// base's new drawing does not show. For example, б was redrawn in the
    /// template, and a person's earlier б was replayed over it.
    pub over_new_drawing: Vec<OverNewDrawing>,
}

/// A recorded edit replayed over a drawing that changed since it was made.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct OverNewDrawing {
    pub glyph: String,
    /// The entry whose edit stands.
    pub id: u64,
    pub summary: String,
}

/// What a rebuild is applied to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Base {
    /// A fresh copy of a template: the font itself is rebuilt on it.
    Template,
    /// Another font, as it is: the rebuild makes the changes there. The font
    /// keeps its own names.
    Font,
}

/// The font's recipe: its applied history, oldest first. A font with
/// none has nothing to rebuild.
pub fn recipe<S: FontStore>(session: &Session<S>) -> Result<Vec<HistoryEntry>> {
    let (entries, cursor) = session.history()?;
    let applied: Vec<HistoryEntry> = entries.into_iter().take(cursor as usize).collect();
    if applied.is_empty() {
        return Err(Error::new(
            ErrorCode::Validation,
            "the font has no recorded changes to replay",
        )
        .with_hint(
            "Its recipe is its history (`loveletter history`): make the changes first, then rebuild.",
        ));
    }
    Ok(applied)
}

/// Rebuild the session's font on a fresh copy of `template`, from the
/// change numbered `from` on (all of them when `None`). This changes
/// nothing: [`write`] makes it one change.
pub fn onto_template<S: FontStore>(
    session: &Session<S>,
    template: &str,
    from: Option<u64>,
) -> Result<Rebuilt> {
    let entries = recipe(session)?;
    let font = session.font();
    let base = crate::timing::timed("rebuild: the template's fresh copy", || {
        template_base(font, &entries, template)
    })?;
    let kept = replay_file::ReplayFile::beside(session.store().root());
    rebuild_kept(
        &entries,
        from,
        font,
        base,
        Base::Template,
        font,
        Some(&kept),
    )
}

/// Replay the `source` session's recipe onto the font that `target` holds,
/// from the change numbered `from` on. This changes nothing: [`write`] makes
/// it one change in `target`.
pub fn onto_font<S: FontStore, T: FontStore>(
    source: &Session<S>,
    target: &Session<T>,
    from: Option<u64>,
) -> Result<Rebuilt> {
    let entries = recipe(source)?;
    let kept = replay_file::ReplayFile::beside(source.store().root());
    rebuild_kept(
        &entries,
        from,
        source.font(),
        target.font().clone(),
        Base::Font,
        target.font(),
        Some(&kept),
    )
}

/// What a rebuild is called in the history of the font that it changes:
/// `rebuild onto latin-cursive`, or `rebuild onto Other.designspace from
/// Lords` when another font's recipe arrives.
pub fn label(onto: &str, from_family: Option<&str>) -> String {
    match from_family {
        Some(family) => format!("{REBUILD_LABEL} {onto} from {family}"),
        None => format!("{REBUILD_LABEL} {onto}"),
    }
}

/// Make the rebuild one change in `target` under `label`, with kerning and
/// marks as the replay left them (nothing is kerned or checked again on the
/// way in). Returns the new history entry's number; `None` when nothing
/// changes.
pub fn write<S: FontStore>(
    target: &mut Session<S>,
    rebuilt: &Rebuilt,
    label: &str,
) -> Result<Option<u64>> {
    let Some(Op::Batch { ops, .. }) = rebuilt.op.clone() else {
        return Ok(None);
    };
    target.set_rekern(false);
    target.set_implied_marks(false);
    let written = target.execute(Op::Batch {
        label: Some(label.to_owned()),
        ops,
    });
    target.set_rekern(true);
    target.set_implied_marks(true);
    written?;
    let (entries, _) = target.history()?;
    Ok(entries.last().map(|e| e.id))
}

/// One history entry as the Rebuild sheet lists it: what became of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Applied,
    Changed,
    Skipped,
}

impl Rebuilt {
    /// Every entry with what became of it, in history order: the rows of
    /// the apps' preview, the same as the reply's three lists.
    pub fn rows(&self) -> Vec<(Outcome, &RebuiltEntry)> {
        let mut rows: Vec<(Outcome, &RebuiltEntry)> = self
            .applied
            .iter()
            .map(|e| (Outcome::Applied, e))
            .chain(self.changed.iter().map(|e| (Outcome::Changed, e)))
            .chain(self.skipped.iter().map(|e| (Outcome::Skipped, e)))
            .collect();
        rows.sort_by_key(|(_, e)| e.id);
        rows
    }
}

/// The font that a template rebuild starts from: the template as this build
/// ships it, in the font's family and style. It has the lines and units per
/// em that the font was made with, read from the history (the metrics before
/// the first change to them). It is monospace when the font was made so.
pub fn template_base(font: &Font, entries: &[HistoryEntry], template: &str) -> Result<Font> {
    let template = crate::template::builtin(template)?;
    let made_with = first_before(entries, |o| match o {
        Op::SetMetrics { metrics } => Some(metrics.clone()),
        _ => None,
    })
    .unwrap_or_else(|| font.metrics.clone());
    let mut best: Option<Font> = None;
    for proportions in [
        crate::template::FontProportions::Template,
        crate::template::FontProportions::Script,
    ] {
        let base = Font::from_template_in(
            font.info.family.clone(),
            font.info.style_name.clone(),
            Metrics {
                upm: made_with.upm,
                ..Metrics::default()
            },
            Some(&template),
            proportions,
        )?;
        let off = (base.metrics.x_height - made_with.x_height).abs();
        if best
            .as_ref()
            .is_none_or(|b| off < (b.metrics.x_height - made_with.x_height).abs())
        {
            best = Some(base);
        }
    }
    let mut base = best.ok_or_else(|| Error::new(ErrorCode::Internal, "no base was made"))?;
    let monospace_changed = entries.iter().any(|e| {
        flattened(&e.op)
            .iter()
            .any(|o| matches!(o, Op::SetMonospace { .. }))
    });
    if font.monospace.is_some() && !monospace_changed {
        base.set_monospace(font.monospace)?;
    }
    Ok(base)
}

/// The value that the font had before the first op that `pick` reads
/// anything from. That op's own inverse holds the value.
fn first_before<T>(entries: &[HistoryEntry], pick: impl Fn(&Op) -> Option<T>) -> Option<T> {
    let entry = entries
        .iter()
        .find(|e| flattened(&e.op).iter().any(|o| pick(o).is_some()))?;
    // The inverse runs backwards: its last such op undoes the first.
    flattened(&entry.inverse).iter().rev().find_map(pick)
}

/// Replay `entries` (the font's applied history, oldest first) from the
/// entry numbered `from` on, onto `base`. Then compute the change that turns
/// `receiving` (the font that will hold the result, as it is now) into the
/// rebuilt font. `source` is the font that the history belongs to, as it is
/// now. Its glyphs' code points map the names that the base spells another
/// way.
pub fn rebuild(
    entries: &[HistoryEntry],
    from: Option<u64>,
    source: &Font,
    base: Font,
    kind: Base,
    receiving: &Font,
) -> Result<Rebuilt> {
    rebuild_kept(entries, from, source, base, kind, receiving, None)
}

/// [`rebuild`], starting from the replay that `kept` holds when that replay
/// was made from the same base, by the same build, of the same first entries.
/// The entries after those are replayed onto it, and the replay is kept again
/// for the next rebuild. Replaying an entry depends only on the font that the
/// entries before it left, the entry itself, the base and this build, so the
/// result is the one that a replay from the start gives.
fn rebuild_kept(
    entries: &[HistoryEntry],
    from: Option<u64>,
    source: &Font,
    base: Font,
    kind: Base,
    receiving: &Font,
    kept: Option<&replay_file::ReplayFile>,
) -> Result<Rebuilt> {
    if let Some(first) = from
        && !entries.iter().any(|e| e.id == first)
    {
        return Err(Error::new(
            ErrorCode::NotFound,
            format!("the history has no applied change #{first}"),
        )
        .with_hint("Run `loveletter history` to see the changes and their numbers."));
    }
    let mapped = name_map(source, &base);
    // What the replay is made from, besides its entries: the key of a kept
    // replay. Working it out costs a reading of the base, so it is worked
    // out only where a replay can be kept.
    let key = kept.and_then(|_| replay_file::key(&base, kind, from, &mapped));
    let mut font = base;
    let mut out = Rebuilt {
        op: None,
        applied: Vec::new(),
        changed: Vec::new(),
        skipped: Vec::new(),
        mapped: mapped.clone(),
        glyphs: Vec::new(),
        kerned: false,
        over_new_drawing: Vec::new(),
    };
    // Kerning that the replay left to be measured: a change that redid its
    // kerning by itself, or a run made before later changes.
    let mut kern_owed = false;
    let replayed: Vec<&HistoryEntry> = entries
        .iter()
        .filter(|e| from.is_none_or(|f| e.id >= f))
        .collect();
    let of = replayed.len() + 1;
    let stamps: Vec<String> = match &key {
        Some(_) => crate::timing::timed("rebuild: stamp the entries", || {
            replayed
                .iter()
                .map(|e| replay_file::entry_stamp(e))
                .collect()
        }),
        None => Vec::new(),
    };
    // The replay that an earlier rebuild kept, when it was made of the first
    // of these same entries: the replay goes on from where it stopped.
    let mut start = 0;
    if let (Some(kept), Some(key)) = (kept, &key)
        && let Some(replay) =
            crate::timing::timed("rebuild: read the kept replay", || kept.read(key, &stamps))
    {
        start = replay.entries.len();
        font = replay.font;
        out.applied = replay.applied;
        out.changed = replay.changed;
        out.skipped = replay.skipped;
        out.over_new_drawing = replay.over_new_drawing;
        kern_owed = replay.kern_owed;
        for (done, entry) in replayed.iter().take(start).enumerate() {
            crate::progress::report(crate::progress::Progress {
                what: "rebuild",
                done: done + 1,
                of,
                detail: entry.summary.clone(),
            });
        }
    }
    let replayed_now = replayed.len() - start;
    for (done, entry) in replayed.iter().copied().enumerate().skip(start) {
        let row = |how: Option<String>, parts: Vec<SkippedPart>| RebuiltEntry {
            id: entry.id,
            actor: entry.actor.clone(),
            summary: entry.summary.clone(),
            how,
            parts_skipped: parts,
        };
        if kind == Base::Template {
            out.over_new_drawing
                .extend(edits_over_new_drawing(&font, entry, &mapped));
        }
        let drawn_before = crate::expand::outlines_drawn();
        let replayed = crate::timing::timed_sized(
            &format!("rebuild: replay #{} {}", entry.id, entry.summary),
            || replay_entry(&mut font, entry, kind, &mapped),
            |_| {
                format!(
                    "{} outlines drawn",
                    crate::expand::outlines_drawn() - drawn_before
                )
            },
        )?;
        match replayed {
            Replayed::AsRecorded { kerning_left } => {
                kern_owed |= kerning_left;
                if kerning_left {
                    out.changed.push(row(
                        Some(
                            "replayed; the kerning it moved by itself is measured again at the end"
                                .into(),
                        ),
                        Vec::new(),
                    ));
                } else {
                    out.applied.push(row(None, Vec::new()));
                }
            }
            Replayed::InPart {
                parts,
                kerning_left,
            } => {
                kern_owed |= kerning_left;
                out.changed.push(row(
                    Some("replayed in part: what no longer applies is listed".into()),
                    parts,
                ));
            }
            Replayed::Again { how, kerned } => {
                kern_owed = if kerned {
                    false
                } else {
                    kern_owed || font.auto_kerning.is_some()
                };
                out.changed.push(row(Some(how), Vec::new()));
            }
            Replayed::Not { why, parts } => out.skipped.push(row(Some(why), parts)),
        }
        crate::timing::timed("replay: derived outlines put back", || {
            restore_derived_outlines(&mut font)
        })?;
        // Report the rebuild's progress: this entry is done, out of every
        // entry and the change computed at the end.
        crate::progress::report(crate::progress::Progress {
            what: "rebuild",
            done: done + 1,
            of,
            detail: entry.summary.clone(),
        });
    }
    // Keep the replay for the next rebuild, before the kerning and the
    // change are worked out on it.
    if let (Some(kept), Some(key)) = (kept, &key)
        && replayed_now > 0
    {
        crate::timing::timed("rebuild: keep the replay", || {
            kept.write(&replay_file::Replay {
                key,
                entries: &stamps,
                applied: &out.applied,
                changed: &out.changed,
                skipped: &out.skipped,
                over_new_drawing: &out.over_new_drawing,
                kern_owed,
                font: &font,
            });
        });
    }
    // Kerning that follows the shapes is measured once more on the
    // rebuilt letters, in the way that `kern auto` last kerned the font.
    if kern_owed && let Some(run) = font.auto_kerning.clone() {
        kern_again(&mut font, &run)?;
        out.kerned = true;
    }
    if kind == Base::Font {
        font.info = receiving.info.clone();
    }
    let change = crate::timing::timed("rebuild: work out the change", || {
        change_to_drawn(receiving, &mut font, start > 0)
    })?;
    out.glyphs = change.1;
    out.op = change.0;
    crate::progress::report(crate::progress::Progress {
        what: "rebuild",
        done: of,
        of,
        detail: "the change worked out".into(),
    });
    crate::progress::clear();
    Ok(out)
}

/// What became of one entry.
enum Replayed {
    AsRecorded {
        kerning_left: bool,
    },
    InPart {
        parts: Vec<SkippedPart>,
        kerning_left: bool,
    },
    /// Made again on the new base: a run.
    Again {
        how: String,
        kerned: bool,
    },
    Not {
        why: String,
        parts: Vec<SkippedPart>,
    },
}

fn replay_entry(
    font: &mut Font,
    entry: &HistoryEntry,
    kind: Base,
    mapped: &BTreeMap<String, String>,
) -> Result<Replayed> {
    let op = &entry.op;
    let label = match op {
        Op::Batch { label, .. } => label.as_deref(),
        _ => None,
    };
    if entry.summary.starts_with(REBUILD_LABEL)
        || label.is_some_and(|l| l.starts_with(REBUILD_LABEL))
    {
        return Ok(Replayed::Not {
            why: "an earlier rebuild: the changes it replayed are replayed from their own entries"
                .into(),
            parts: Vec::new(),
        });
    }
    if label == Some(crate::outline_refit::REFIT_SUMMARY)
        || entry.summary == crate::outline_refit::REFIT_SUMMARY
    {
        return Ok(Replayed::Not {
            why: "outlines an older build drew as lines, drawn again as curves on opening: the new base draws its own".into(),
            parts: Vec::new(),
        });
    }
    // Runs: made again on the new base, from its own letters. The join
    // style that the run chose (its low height) is a decision, replayed as
    // recorded. The forms are drawn from the new base's letters at that style.
    if let Some(run) = crate::cursive::joining_run(op) {
        let joining = match run {
            crate::cursive::JoinRun::On { tuned } => match recorded_join_style(op) {
                Some(style) => crate::cursive::join_on_styled(font, tuned, style)?,
                None => crate::cursive::join_on_tuned(font, tuned)?,
            },
            crate::cursive::JoinRun::Off => crate::cursive::join_off(font),
        };
        let how = match run {
            crate::cursive::JoinRun::On { .. } => format!(
                "joined again on the new base: {} forms drawn from its own letters, not copied",
                joining.forms.len()
            ),
            crate::cursive::JoinRun::Off => "stopped joining on the new base".to_owned(),
        };
        if let Some(op) = joining.op {
            apply(font, &op)?;
        }
        return Ok(Replayed::Again { how, kerned: false });
    }
    let steps = flattened(op);
    // Spacing the whole font is a run too. The letters that it measured are
    // drawn again here, so the rebuild spaces them again by its rule rather
    // than copying sidebearings measured on the old drawings.
    if let Some(run) = steps.iter().find_map(|o| match o {
        Op::SetSpacing { run: Some(run) } => Some(*run),
        _ => None,
    }) {
        let spacing = crate::spacing::space_font(font, run, None)?;
        let n = spacing.spaced.len();
        let mut ops = spacing.ops;
        if !ops.iter().any(|o| matches!(o, Op::SetSpacing { .. })) {
            ops.push(Op::SetSpacing { run: Some(run) });
        }
        apply(
            font,
            &Op::Batch {
                label: Some(format!("space {n} glyphs")),
                ops,
            },
        )?;
        return Ok(Replayed::Again {
            how: format!(
                "{n} glyphs spaced again at tightness {} on the new base, not copied",
                run.tightness
            ),
            kerned: false,
        });
    }
    if let Some(template) = label.and_then(|l| l.strip_prefix("add template ")) {
        let addition = match crate::template::addition(font, template) {
            Ok(addition) => addition,
            // When the font is rebuilt onto that template, the base has every
            // glyph of it. The entry adds nothing, and the replay goes on.
            Err(e)
                if e.code == crate::ErrorCode::Validation
                    && e.details.contains_key("template")
                    && e.message.starts_with("every glyph") =>
            {
                return Ok(Replayed::Again {
                    how: format!("nothing to add: every glyph of {template} is in the new base"),
                    kerned: false,
                });
            }
            Err(e) => return Err(e),
        };
        let added = addition.added.len();
        apply(font, &addition.op)?;
        return Ok(Replayed::Again {
            how: format!(
                "{added} glyphs added again from {template} as this build ships it, not copied"
            ),
            kerned: false,
        });
    }
    if let Some(variation) = steps.iter().find_map(|o| match o {
        Op::SetNaturalVariation { variation } => Some(*variation),
        _ => None,
    }) && steps.len() > 1
    {
        let varying = match variation {
            Some(v) => crate::natural_variation::variants_on(font, v)?,
            None => crate::natural_variation::variants_off(font),
        };
        if let Some(op) = varying.op {
            apply(font, &op)?;
        }
        return Ok(Replayed::Again {
            how: format!(
                "natural variation made again from the new base's letters ({} letters)",
                varying.letters.len()
            ),
            kerned: false,
        });
    }
    if let Some(run) = steps.iter().find_map(|o| match o {
        Op::SetAutoKerning { run: Some(run) } => Some(run.clone()),
        _ => None,
    }) {
        // A kerning voice that the entry asked for comes with it: a decision.
        for step in &steps {
            if let Op::SetVoice { .. } = step {
                apply(font, step)?;
            }
        }
        kern_again(font, &run)?;
        return Ok(Replayed::Again {
            how: "kerned again on the new base, as `kern auto` was asked to kern".into(),
            kerned: true,
        });
    }
    // A decision: replayed op by op, leaving out what a run made of it.
    let lone_kerning = steps
        .iter()
        .all(|o| matches!(o, Op::SetKern { .. } | Op::SetGroup { .. }));
    let joins_set = steps.iter().any(|o| matches!(o, Op::SetGlyphJoins { .. }));
    let mut parts = Vec::new();
    let mut applied = 0;
    let mut kerning_left = false;
    if let Some(replayed) = accepted_together(font, &steps, label, mapped)? {
        return Ok(replayed);
    }
    // One index of which glyph is drawn on which, for the whole entry. Its
    // steps are applied one by one, and each may be skipped on its own. An
    // index built afresh for each of 19,000 composed characters read the
    // whole font 19,000 times.
    let mut following = crate::dependents::Following::default();
    // The composed characters that the steps move are laid out once, at the
    // end, from the parts as they all stand then. Before, a pen set on each
    // of thousands of parts laid out every character that uses it again,
    // after every step.
    //
    // Only a batch waits so, as a batch does when it is applied live. A
    // change of one op (`font set-style`) follows at once, as it did when it
    // was made. Followed late, the letters built on other letters had their
    // forms and variants drawn a second time, and a font just made by its
    // commands did not rebuild to itself: 1,317 glyphs of a joined hand
    // were listed as changed (2026-11-24).
    if matches!(op, Op::Batch { .. }) {
        following.deferred_han = Some(Default::default());
        following.deferred_users = Some(Default::default());
    }
    for chunk in steps.chunks(crate::ops::DRAWN_AHEAD) {
        DRAWN_AHEAD_STAGE.tallied(|| {
            crate::ops::draw_ahead(font, chunk, |glyph| {
                mapped
                    .get(glyph)
                    .cloned()
                    .unwrap_or_else(|| glyph.to_owned())
            })
        });
        for step in chunk {
            let step = step.clone();
            if let Some(skipped) = replay_step(
                font,
                step,
                kind,
                mapped,
                lone_kerning,
                joins_set,
                &mut following,
            )? {
                match skipped {
                    Stepped::Applied => applied += 1,
                    Stepped::KerningLeft => kerning_left = true,
                    Stepped::Skipped(part) => parts.push(part),
                }
            }
        }
    }
    let relaid = crate::timing::timed_sized(
        &format!("replay {}: composed characters follow", label.unwrap_or("")),
        || crate::han_compose::follow_deferred(font, &mut following),
        |relaid| format!("{} laid out again", relaid.len()),
    );
    let _ = crate::timing::timed(
        &format!(
            "replay {}: glyphs built on what moved are drawn again",
            label.unwrap_or("")
        ),
        || crate::ops::follow_late(font, &relaid, &mut following, false),
    );
    DRAWN_AHEAD_STAGE.report();
    Ok(match (applied, parts.is_empty()) {
        (0, false) => Replayed::Not {
            why: "nothing in it applies to the new base".into(),
            parts,
        },
        (_, true) => Replayed::AsRecorded { kerning_left },
        _ => Replayed::InPart {
            parts,
            kerning_left,
        },
    })
}

/// Replay an entry that only accepts drawings (`glyph derive --all`) as the
/// one batch that it was. The batch draws the joined forms and the variants
/// of the accepted letters together (see `ops::follow_drawings_together`).
/// Replayed step by step, each step drew the forms and the variants of its
/// own glyph, one glyph after another: in a joined hand of 5,599 glyphs,
/// the 5,551 steps took 9.7 s, where the batch takes 3.5 s. The outlines
/// are the same ones.
///
/// A step on a glyph that the new base lacks is left out and named, as the
/// replay step by step names it. `None` for any other entry, and when the
/// batch refuses a step: the font is then as it was, and the caller replays
/// the steps one by one, so that only the refused step is skipped.
fn accepted_together(
    font: &mut Font,
    steps: &[Op],
    label: Option<&str>,
    mapped: &BTreeMap<String, String>,
) -> Result<Option<Replayed>> {
    if steps.len() < 2 || !steps.iter().all(|o| matches!(o, Op::DeriveGlyph { .. })) {
        return Ok(None);
    }
    let mut ops = Vec::with_capacity(steps.len());
    let mut parts = Vec::new();
    for step in steps {
        let step = renamed(step.clone(), mapped)?;
        match glyph_of(&step) {
            Some(name) if !font.glyphs.contains_key(&name) => parts.push(SkippedPart {
                op: kind_of(&step),
                reason: format!("the new base has no glyph `{name}`"),
                glyph: Some(name),
            }),
            _ => ops.push(step),
        }
    }
    if ops.len() < 2 {
        return Ok(None);
    }
    let batch = Op::Batch {
        label: label.map(str::to_owned),
        ops,
    };
    // A batch of other ops that fails does not put the joined forms and the
    // variants back exactly (item 467). This batch only accepts drawings:
    // its forms and variants wait and are drawn together, and a failure puts
    // them back by record. So the font is as it was, without a copy of it:
    // a copy costs seconds on a font of 19,000 glyphs. The format crate's
    // test `a_failed_batch_that_only_accepts_drawings_leaves_the_font_as_it_was`
    // holds this.
    if apply(font, &batch).is_err() {
        return Ok(None);
    }
    Ok(Some(if parts.is_empty() {
        Replayed::AsRecorded {
            kerning_left: false,
        }
    } else {
        Replayed::InPart {
            parts,
            kerning_left: false,
        }
    }))
}

/// The time that a replayed entry spends drawing its steps' glyphs in
/// advance, in parallel (printed with `LOVELETTER_TIMING`, once per entry).
static DRAWN_AHEAD_STAGE: crate::timing::Tally = crate::timing::Tally::new("drawn ahead");

/// What became of one replayed step.
enum Stepped {
    Applied,
    KerningLeft,
    Skipped(SkippedPart),
}

/// Replay one step of an entry: applied, left for the kerning run, or
/// skipped with its reason.
fn replay_step(
    font: &mut Font,
    step: Op,
    kind: Base,
    mapped: &BTreeMap<String, String>,
    lone_kerning: bool,
    joins_set: bool,
    following: &mut crate::dependents::Following,
) -> Result<Option<Stepped>> {
    {
        // Kerning that a change redid by itself, or a measured run over a
        // few pairs: measured again on the rebuilt letters.
        let generated = match &step {
            Op::SetKern { by_hand, .. } => !by_hand && !lone_kerning,
            Op::SetGroup { .. } => !lone_kerning,
            _ => false,
        };
        if generated {
            return Ok(Some(Stepped::KerningLeft));
        }
        if let Op::SetKern { by_hand: false, .. } = &step {
            return Ok(Some(Stepped::Skipped(SkippedPart {
                op: kind_of(&step),
                glyph: None,
                reason: "a kern measured on the old letters: run `kern auto` on the rebuilt font"
                    .into(),
            })));
        }
        // A joined form comes from its letter: the new base draws its own.
        if let Op::RestoreGlyph { glyph } = &step
            && crate::cursive::JoinForm::of_glyph(glyph).is_some()
        {
            return Ok(None);
        }
        if joins_set && !matches!(step, Op::SetGlyphJoins { .. }) {
            return Ok(None);
        }
        // Taking a style out of the family, or back in, changes the family,
        // never the drawing. The new base's family keeps its own styles.
        if matches!(
            step,
            Op::AddStyle { .. } | Op::RemoveStyle { .. } | Op::RestoreStyle { .. }
        ) {
            return Ok(Some(Stepped::Skipped(SkippedPart {
                op: kind_of(&step),
                glyph: None,
                reason: "a style added to the family, taken out or put back is the family's change"
                    .into(),
            })));
        }
        if kind == Base::Font && matches!(step, Op::SetInfo { .. }) {
            return Ok(Some(Stepped::Skipped(SkippedPart {
                op: kind_of(&step),
                glyph: None,
                reason: "the font keeps its own name".into(),
            })));
        }
        let step = renamed(step, mapped)?;
        let glyph = glyph_of(&step);
        if let Some(name) = &glyph
            && needs_glyph(&step)
            && !font.glyphs.contains_key(name)
        {
            return Ok(Some(Stepped::Skipped(SkippedPart {
                op: kind_of(&step),
                glyph: glyph.clone(),
                reason: format!("the new base has no glyph `{name}`"),
            })));
        }
        let step = match step {
            // Whether a letter joins is the decision. Its forms are drawn
            // from the new base's letter.
            Op::SetGlyphJoins { glyph, joins } => {
                match crate::cursive::set_join(font, &glyph, joins) {
                    Ok(op) => op,
                    Err(e) => {
                        return Ok(Some(Stepped::Skipped(SkippedPart {
                            op: "set_glyph_joins".into(),
                            glyph: Some(glyph),
                            reason: e.message,
                        })));
                    }
                }
            }
            other => other,
        };
        Ok(Some(match crate::ops::apply_in(font, &step, following) {
            Ok(_) => Stepped::Applied,
            Err(e) => Stepped::Skipped(SkippedPart {
                op: kind_of(&step),
                glyph,
                reason: e.message,
            }),
        }))
    }
}

/// Kern the whole font as `run` asks, in its own voice.
fn kern_again(font: &mut Font, run: &crate::model::AutoKerning) -> Result<()> {
    let (model, _, _) = crate::spacing::effective_model(font)?;
    let ran = crate::auto_kerning::auto_kern_run(&model, font, run)?;
    if !ran.kerning.ops.is_empty() {
        apply(
            font,
            &Op::Batch {
                label: None,
                ops: ran.kerning.ops,
            },
        )?;
    }
    Ok(())
}

/// The ops of a change, batches opened, in order.
/// The glyphs whose strokes `entry` sets over a drawing other than the one
/// that it was made over. The function compares the base's drawing of the
/// glyph, as it stands when the entry is replayed, with the one that its
/// undo would put back. A drawing moved sideways (spaced again) counts as
/// the same drawing.
fn edits_over_new_drawing(
    font: &Font,
    entry: &HistoryEntry,
    mapped: &BTreeMap<String, String>,
) -> Vec<OverNewDrawing> {
    let before: BTreeMap<String, Vec<crate::model::Stroke>> = flattened(&entry.inverse)
        .into_iter()
        .filter_map(|o| match o {
            Op::SetStrokes { glyph, strokes } => Some((glyph, strokes)),
            _ => None,
        })
        .collect();
    flattened(&entry.op)
        .into_iter()
        .filter_map(|o| match o {
            Op::SetStrokes { glyph, .. } => Some(glyph),
            _ => None,
        })
        .filter_map(|glyph| {
            let was = before.get(&glyph)?;
            let name = mapped.get(&glyph).unwrap_or(&glyph);
            let now = &font.glyphs.get(name)?.strokes;
            (!same_drawing(was, now)).then(|| OverNewDrawing {
                glyph: name.clone(),
                id: entry.id,
                summary: entry.summary.clone(),
            })
        })
        .collect()
}

/// Whether two stroke lists draw the same thing, one perhaps moved
/// sideways, to half a unit.
fn same_drawing(a: &[crate::model::Stroke], b: &[crate::model::Stroke]) -> bool {
    use kurbo::PathEl;
    let points = |s: &crate::model::Stroke| -> Option<Vec<kurbo::Point>> {
        let path = s.skeleton.to_bezpath().ok()?;
        Some(
            path.elements()
                .iter()
                .flat_map(|el| match *el {
                    PathEl::MoveTo(p) | PathEl::LineTo(p) => vec![p],
                    PathEl::QuadTo(p, q) => vec![p, q],
                    PathEl::CurveTo(p, q, r) => vec![p, q, r],
                    PathEl::ClosePath => Vec::new(),
                })
                .collect(),
        )
    };
    let (Some(pa), Some(pb)) = (
        a.iter().map(points).collect::<Option<Vec<_>>>(),
        b.iter().map(points).collect::<Option<Vec<_>>>(),
    ) else {
        return false;
    };
    let shift = match (
        pa.first().and_then(|p| p.first()),
        pb.first().and_then(|p| p.first()),
    ) {
        (Some(x), Some(y)) => y.x - x.x,
        _ => 0.0,
    };
    pa.len() == pb.len()
        && pa.iter().zip(&pb).all(|(x, y)| {
            x.len() == y.len()
                && x.iter()
                    .zip(y)
                    .all(|(p, q)| (p.x + shift - q.x).abs() < 0.5 && (p.y - q.y).abs() < 0.5)
        })
}

fn flattened(op: &Op) -> Vec<Op> {
    match op {
        Op::Batch { ops, .. } => ops.iter().flat_map(flattened).collect(),
        other => vec![other.clone()],
    }
}

/// The join style that a recorded `font join on` run chose, when it chose
/// one: its `SetJoinStyle` step. `None` for a run that kept a hand-set style
/// or read one off the font, so that the new run chooses or reads its own.
fn recorded_join_style(op: &Op) -> Option<crate::cursive::JoinStyle> {
    flattened(op).into_iter().find_map(|o| match o {
        Op::SetJoinStyle { style: Some(style) } => Some(style),
        _ => None,
    })
}

/// The op's kind as the schema names it.
fn kind_of(op: &Op) -> String {
    serde_json::to_value(op)
        .ok()
        .and_then(|v| v.get("op").and_then(|k| k.as_str().map(str::to_owned)))
        .unwrap_or_else(|| "op".into())
}

/// The glyph that an op is about, when it is about one.
fn glyph_of(op: &Op) -> Option<String> {
    let v = serde_json::to_value(op).ok()?;
    match v.get("glyph") {
        Some(serde_json::Value::String(name)) => Some(name.clone()),
        Some(serde_json::Value::Object(g)) => g.get("name")?.as_str().map(str::to_owned),
        _ => match op {
            Op::DeleteGlyph { name } => Some(name.clone()),
            _ => None,
        },
    }
}

/// Whether the op needs its glyph to be there already (adding or putting
/// one back does not).
fn needs_glyph(op: &Op) -> bool {
    !matches!(op, Op::AddGlyph { .. } | Op::RestoreGlyph { .. })
}

/// Names of `source`'s glyphs that the base spells another way, matched by
/// code point: `uni0433` where the base has `gecyr` for г.
fn name_map(source: &Font, base: &Font) -> BTreeMap<String, String> {
    let mut by_char: BTreeMap<char, &str> = BTreeMap::new();
    for g in base.glyphs.values() {
        for c in &g.unicodes {
            by_char.entry(*c).or_insert(&g.name);
        }
    }
    source
        .glyphs
        .values()
        .filter(|g| !base.glyphs.contains_key(&g.name))
        .filter_map(|g| {
            let there = g.unicodes.iter().find_map(|c| by_char.get(c))?;
            (*there != g.name).then(|| (g.name.clone(), (*there).to_owned()))
        })
        .collect()
}

/// The op with every glyph name that the map lists spelled the base's way.
fn renamed(op: Op, mapped: &BTreeMap<String, String>) -> Result<Op> {
    if mapped.is_empty() {
        return Ok(op);
    }
    let mut v =
        serde_json::to_value(&op).map_err(|e| Error::new(ErrorCode::Internal, e.to_string()))?;
    rename_in(&mut v, mapped, false);
    serde_json::from_value(v).map_err(|e| Error::new(ErrorCode::Internal, e.to_string()))
}

/// Rename glyph names under the keys that hold them.
fn rename_in(v: &mut serde_json::Value, mapped: &BTreeMap<String, String>, naming: bool) {
    use serde_json::Value;
    const NAMES: [&str; 9] = [
        "glyph",
        "name",
        "left",
        "right",
        "base",
        "of",
        "members",
        "components",
        "conjunct_of",
    ];
    match v {
        Value::String(s) if naming => {
            if let Some(to) = mapped.get(s.as_str()) {
                *s = to.clone();
            }
        }
        Value::Array(items) => {
            for item in items {
                rename_in(item, mapped, naming);
            }
        }
        Value::Object(map) => {
            for (key, value) in map.iter_mut() {
                rename_in(value, mapped, NAMES.contains(&key.as_str()));
            }
        }
        _ => {}
    }
}

/// The time that working out the change spends applying its steps to a
/// copy of the receiving font (printed with `LOVELETTER_TIMING`).
static CHANGE_STEPS: crate::timing::Tally =
    crate::timing::Tally::new("rebuild: change: steps applied to a copy");

/// The change that turns `from` into `to`, as one batch, and the glyphs that
/// it draws anew, adds or removes. Font-wide settings come first. Then come
/// the glyphs exactly as rebuilt, so they override what a setting redrew.
/// Groups and kerning come last. The function checks that the change,
/// applied to `from`, gives `to`; otherwise it refuses the rebuild rather
/// than write it wrong.
pub fn change_to(from: &Font, to: &mut Font) -> Result<(Option<Op>, Vec<String>)> {
    change_to_drawn(from, to, false)
}

/// [`change_to`]. With `draw_ahead`, the glyphs that the change puts back
/// are drawn first, side by side: `to` was read back from a file, so this
/// process has drawn none of them yet.
fn change_to_drawn(
    from: &Font,
    to: &mut Font,
    draw_ahead: bool,
) -> Result<(Option<Op>, Vec<String>)> {
    let mut mid = from.clone();
    let mut ops = Vec::new();
    // One index of which glyph is drawn on which serves every step. Each
    // step tells it what it touched, and a follow reads every glyph that the
    // index names as it stands. Built afresh for each step, the index read
    // the whole font once for each of the 1,300 glyphs that a rebuild of a
    // joined hand puts back.
    let mut following = crate::dependents::Following::default();
    let mut step = |mid: &mut Font, op: Op, ops: &mut Vec<Op>| -> Result<()> {
        CHANGE_STEPS.tallied(|| crate::ops::apply_in(mid, &op, &mut following))?;
        ops.push(op);
        Ok(())
    };
    if mid.info != to.info {
        step(
            &mut mid,
            Op::SetInfo {
                info: to.info.clone(),
            },
            &mut ops,
        )?;
    }
    if mid.metrics != to.metrics {
        let op = Op::SetMetrics {
            metrics: to.metrics.clone(),
        };
        step(&mut mid, op, &mut ops)?;
    }
    if mid.style != to.style {
        let op = Op::SetStyle {
            style: to.style.clone(),
        };
        step(&mut mid, op, &mut ops)?;
    }
    let scripts: BTreeSet<String> = mid
        .script_styles
        .keys()
        .chain(to.script_styles.keys())
        .cloned()
        .collect();
    for script in scripts {
        if mid.script_styles.get(&script) != to.script_styles.get(&script) {
            let op = Op::SetScriptStyle {
                style: to.script_styles.get(&script).cloned(),
                script,
            };
            step(&mut mid, op, &mut ops)?;
        }
    }
    if mid.classification != to.classification {
        let op = Op::SetClassification {
            classification: to.classification.clone(),
        };
        step(&mut mid, op, &mut ops)?;
    }
    if mid.brief != to.brief {
        let op = Op::SetBrief {
            brief: to.brief.clone(),
        };
        step(&mut mid, op, &mut ops)?;
    }
    if mid.sample_phrases != to.sample_phrases {
        let op = Op::SetSamplePhrases {
            phrases: to.sample_phrases.clone(),
        };
        step(&mut mid, op, &mut ops)?;
    }
    if mid.weight_policy != to.weight_policy {
        let op = Op::SetWeightPolicy {
            policy: to.weight_policy,
        };
        step(&mut mid, op, &mut ops)?;
    }
    if mid.target != to.target {
        let op = Op::SetTarget {
            target: to.target.clone(),
        };
        step(&mut mid, op, &mut ops)?;
    }
    if mid.frequency_list != to.frequency_list {
        let op = Op::SetFrequencyList {
            list: to.frequency_list.clone(),
        };
        step(&mut mid, op, &mut ops)?;
    }
    if mid.monospace != to.monospace {
        let op = Op::SetMonospace {
            advance: to.monospace,
        };
        step(&mut mid, op, &mut ops)?;
    }
    if mid.axes != to.axes {
        let op = Op::SetAxes {
            axes: to.axes.clone(),
        };
        step(&mut mid, op, &mut ops)?;
    }
    for master in mid.masters.clone() {
        if !to.masters.iter().any(|m| m.name == master.name) {
            step(&mut mid, Op::RemoveMaster { name: master.name }, &mut ops)?;
        }
    }
    for master in &to.masters {
        if !mid.masters.contains(master) {
            let op = Op::SetMaster {
                master: master.clone(),
            };
            step(&mut mid, op, &mut ops)?;
        }
    }
    if mid.join_style != to.join_style {
        let op = Op::SetJoinStyle {
            style: to.join_style,
        };
        step(&mut mid, op, &mut ops)?;
    }
    if mid.join_alternates != to.join_alternates {
        let op = Op::SetJoinAlternates {
            alternates: to.join_alternates.clone(),
        };
        step(&mut mid, op, &mut ops)?;
    }
    if mid.join_engine != to.join_engine {
        let op = Op::SetJoinEngine {
            engine: to.join_engine,
        };
        step(&mut mid, op, &mut ops)?;
    }
    if mid.join_weights != to.join_weights {
        let op = Op::SetJoinWeights {
            weights: to.join_weights.clone(),
        };
        step(&mut mid, op, &mut ops)?;
    }
    let reaches: BTreeSet<String> = mid
        .exit_reaches
        .keys()
        .chain(to.exit_reaches.keys())
        .cloned()
        .collect();
    for glyph in reaches {
        let now = to.exit_reaches.get(&glyph).copied();
        if mid.exit_reaches.get(&glyph).copied() != now {
            let op = Op::SetExitReach { glyph, reach: now };
            step(&mut mid, op, &mut ops)?;
        }
    }
    if mid.natural_variation != to.natural_variation {
        let op = Op::SetNaturalVariation {
            variation: to.natural_variation,
        };
        step(&mut mid, op, &mut ops)?;
    }
    if mid.vertical != to.vertical {
        step(&mut mid, Op::SetVertical { on: to.vertical }, &mut ops)?;
    }
    let tags: BTreeSet<String> = mid
        .feature_names
        .keys()
        .chain(to.feature_names.keys())
        .cloned()
        .collect();
    for tag in tags {
        if mid.feature_names.get(&tag) != to.feature_names.get(&tag) {
            let feature = serde_json::from_value(serde_json::Value::String(tag.clone()))
                .map_err(|e| Error::new(ErrorCode::Internal, e.to_string()))?;
            let op = Op::SetFeatureName {
                feature,
                name: to.feature_names.get(&tag).cloned(),
            };
            step(&mut mid, op, &mut ops)?;
        }
    }
    let ids: BTreeSet<u64> = mid.notes.iter().chain(&to.notes).map(|n| n.id).collect();
    for id in ids {
        let (was, now) = (
            mid.notes.iter().find(|n| n.id == id),
            to.notes.iter().find(|n| n.id == id),
        );
        if was != now {
            let op = Op::SetNote {
                id,
                note: now.cloned(),
            };
            step(&mut mid, op, &mut ops)?;
        }
    }
    let marks = |f: &Font| -> BTreeMap<(String, String), crate::join_marks::JoinMark> {
        f.join_marks
            .iter()
            .map(|m| ((m.left.clone(), m.right.clone()), m.clone()))
            .collect()
    };
    let (marks_was, marks_now) = (marks(&mid), marks(to));
    let pairs: BTreeSet<(String, String)> =
        marks_was.keys().chain(marks_now.keys()).cloned().collect();
    for (left, right) in pairs {
        let now = marks_now.get(&(left.clone(), right.clone()));
        if marks_was.get(&(left.clone(), right.clone())) != now {
            let op = Op::SetJoinMark {
                left,
                right,
                mark: now.cloned(),
            };
            step(&mut mid, op, &mut ops)?;
        }
    }
    // The steps below put back each glyph that the rebuild changed, one
    // after another, and their follows draw the variants of it as the rebuilt
    // font holds them. After a replay made in this same process, the
    // expander remembers those drawings. After a replay read back from its
    // file, the steps drew 2,000 of them one at a time. So then the glyphs
    // and their variants are drawn first, side by side. The expander
    // remembers each outline by everything that it is drawn from, and a step
    // finds its drawing there.
    if draw_ahead {
        crate::timing::timed("rebuild: change: changed glyphs drawn ahead", || {
            use rayon::prelude::*;
            let rebuilt: &Font = to;
            let changed: BTreeSet<&str> = rebuilt
                .glyph_order
                .iter()
                .filter(|n| {
                    let now = rebuilt.glyphs.get(*n);
                    now.is_some_and(|g| mid.glyphs.get(*n).is_none_or(|was| !drawn_alike(was, g)))
                })
                .map(String::as_str)
                .collect();
            let ahead: Vec<&String> = rebuilt
                .glyph_order
                .iter()
                .filter(|n| {
                    changed.contains(n.as_str())
                        || crate::natural_variation::variant_of(n)
                            .is_some_and(|(of, _)| changed.contains(of))
                })
                .filter(|n| {
                    rebuilt
                        .glyphs
                        .get(*n)
                        .is_some_and(crate::ops::outline_is_derived)
                })
                .collect();
            ahead.par_iter().for_each(|n| {
                let _ = crate::expand::expand_named(
                    rebuilt,
                    n,
                    &crate::expand::ExpandOptions::default(),
                );
            });
        });
    }
    // The glyphs, exactly as rebuilt.
    let mut glyphs = Vec::new();
    for name in mid.glyphs.keys().cloned().collect::<Vec<_>>() {
        if !to.glyphs.contains_key(&name) {
            glyphs.push(name.clone());
            step(&mut mid, Op::DeleteGlyph { name }, &mut ops)?;
        }
    }
    for name in &to.glyph_order {
        let Some(glyph) = to.glyphs.get(name) else {
            continue;
        };
        if !mid
            .glyphs
            .get(name)
            .is_some_and(|was| same_source(was, glyph))
        {
            glyphs.push(name.clone());
            let op = Op::RestoreGlyph {
                glyph: glyph.clone(),
            };
            step(&mut mid, op, &mut ops)?;
        }
    }
    // Groups and kerning, as they stand once the glyphs do.
    let groups: BTreeSet<String> = mid.groups.keys().chain(to.groups.keys()).cloned().collect();
    for name in groups {
        if mid.groups.get(&name) != to.groups.get(&name) {
            let op = Op::SetGroup {
                members: to.groups.get(&name).cloned().unwrap_or_default(),
                name,
            };
            step(&mut mid, op, &mut ops)?;
        }
    }
    let value = |f: &Font, l: &str, r: &str| f.kerning.get(l).and_then(|row| row.get(r)).copied();
    let pairs: BTreeSet<(String, String)> = mid
        .kerning
        .iter()
        .chain(&to.kerning)
        .flat_map(|(l, row)| row.keys().map(move |r| (l.clone(), r.clone())))
        .collect();
    for (left, right) in pairs {
        let now = value(to, &left, &right);
        let by_hand = to.kerned_by_hand(&left, &right);
        if value(&mid, &left, &right) != now || mid.kerned_by_hand(&left, &right) != by_hand {
            let op = Op::SetKern {
                left,
                right,
                value: now,
                by_hand,
            };
            step(&mut mid, op, &mut ops)?;
        }
    }
    // Who kerned each hand pair, as the rebuilt font has it, in its order.
    // Where the two differ, the list is removed and set again whole.
    if mid.kern_marks != to.kern_marks {
        for m in mid.kern_marks.clone() {
            let op = Op::SetKernMark {
                left: m.left,
                right: m.right,
                mark: None,
            };
            step(&mut mid, op, &mut ops)?;
        }
        for m in &to.kern_marks {
            let op = Op::SetKernMark {
                left: m.left.clone(),
                right: m.right.clone(),
                mark: Some(m.clone()),
            };
            step(&mut mid, op, &mut ops)?;
        }
    }
    if mid.voice != to.voice {
        let op = Op::SetVoice { voice: to.voice };
        step(&mut mid, op, &mut ops)?;
    }
    if mid.auto_kerning != to.auto_kerning {
        let op = Op::SetAutoKerning {
            run: to.auto_kerning.clone(),
        };
        step(&mut mid, op, &mut ops)?;
    }
    if mid.draw_engine != to.draw_engine {
        let op = Op::SetDrawEngine {
            engine: to.draw_engine,
        };
        step(&mut mid, op, &mut ops)?;
    }
    if mid.spacing != to.spacing {
        let op = Op::SetSpacing { run: to.spacing };
        step(&mut mid, op, &mut ops)?;
    }
    CHANGE_STEPS.report();
    crate::timing::timed("rebuild: change: derived outlines put back", || {
        restore_derived_outlines(&mut mid)
    })?;
    crate::timing::timed("rebuild: change: stale glyphs drawn again", || {
        draw_stale_again(&mid, to)
    })?;
    let differs = crate::timing::timed("rebuild: change: compare", || differing_fields(&mid, to));
    if !differs.is_empty() {
        return Err(Error::new(
            ErrorCode::Internal,
            format!(
                "the rebuilt font could not be written as one change: {} would come out different",
                differs.join(", ")
            ),
        )
        .with_hint("Nothing was changed. Run the rebuild with --dry-run to see what it replays."));
    }
    glyphs.sort();
    glyphs.dedup();
    Ok((
        (!ops.is_empty()).then_some(Op::Batch { label: None, ops }),
        glyphs,
    ))
}

/// Draw again each glyph of the rebuilt font `to` that matches `mid` in
/// everything but its outline. The replay drew it from parts as they stood
/// then (断 from a 斤 that a later run moved), and did not draw it again when
/// they moved. Drawn now, it matches what the change will draw.
fn draw_stale_again(mid: &Font, to: &mut Font) -> Result<()> {
    let bare = |g: &crate::model::Glyph| crate::model::Glyph {
        outline: Vec::new(),
        ..g.clone()
    };
    let stale: Vec<String> = to
        .glyphs
        .iter()
        .filter_map(|(name, g)| {
            let m = mid.glyphs.get(name)?;
            (!drawn_alike(m, g) && bare(m) == bare(g)).then(|| name.clone())
        })
        .collect();
    for name in &stale {
        crate::ops::reexpand(to, name)?;
    }
    Ok(())
}

/// Whether two glyphs hold the same drawing: alike as drawn, or, for a glyph
/// whose outline is drawn from its strokes and parts, the same in all that it
/// holds. Such an outline is drawn again from what the glyph holds and from
/// the glyphs that it is built on, so two routes may spell it differently: the
/// dry run named œ, drawn from its e by the replay, though the rebuild left it
/// as it was (2026-11-21). A part that really changed is named itself, and the
/// glyph follows it.
fn same_source(a: &crate::model::Glyph, b: &crate::model::Glyph) -> bool {
    let bare = |g: &crate::model::Glyph| crate::model::Glyph {
        outline: Vec::new(),
        ..g.clone()
    };
    drawn_alike(a, b)
        || (crate::ops::outline_is_derived(a)
            && crate::ops::outline_is_derived(b)
            && bare(a) == bare(b))
}

/// Whether two glyphs are the same once their outlines are spelled the way
/// that the files keep them. A glyph read back from disk and the same glyph
/// drawn afresh count as one drawing.
pub(crate) fn drawn_alike(a: &crate::model::Glyph, b: &crate::model::Glyph) -> bool {
    if a == b {
        return true;
    }
    let bare = |g: &crate::model::Glyph| crate::model::Glyph {
        outline: Vec::new(),
        ..g.clone()
    };
    bare(a) == bare(b) && outlines_alike(&a.outline, &b.outline)
}

/// Whether two outlines are the same once they are spelled the way that the
/// files keep them.
pub(crate) fn outlines_alike(a: &[crate::model::Contour], b: &[crate::model::Contour]) -> bool {
    let stored = |outline: &[crate::model::Contour]| crate::stored_outline::as_stored(outline).ok();
    outlines_close(a, b)
        || stored(a)
            .zip(stored(b))
            .is_some_and(|(x, y)| outlines_close(&x, &y))
}

/// Whether two outlines are the same points, to a thousandth of a unit. The
/// same drawing computed by two routes differs in the last digits.
fn outlines_close(a: &[crate::model::Contour], b: &[crate::model::Contour]) -> bool {
    use kurbo::PathEl;
    let points = |el: &PathEl| -> Vec<kurbo::Point> {
        match *el {
            PathEl::MoveTo(p) | PathEl::LineTo(p) => vec![p],
            PathEl::QuadTo(p, q) => vec![p, q],
            PathEl::CurveTo(p, q, r) => vec![p, q, r],
            PathEl::ClosePath => Vec::new(),
        }
    };
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| {
            let (Ok(x), Ok(y)) = (x.path.to_bezpath(), y.path.to_bezpath()) else {
                return false;
            };
            x.elements().len() == y.elements().len()
                && x.elements().iter().zip(y.elements()).all(|(e, f)| {
                    std::mem::discriminant(e) == std::mem::discriminant(f)
                        && points(e)
                            .iter()
                            .zip(points(f))
                            .all(|(p, q)| p.distance(q) < 1e-3)
                })
        })
}

/// The top-level fields in which two fonts differ, glyph order aside and
/// glyphs compared as drawings (see [`same_source`]).
fn differing_fields(a: &Font, b: &Font) -> Vec<String> {
    let (Ok(serde_json::Value::Object(va)), Ok(serde_json::Value::Object(vb))) =
        (serde_json::to_value(a), serde_json::to_value(b))
    else {
        return vec!["the font".into()];
    };
    let mut out: Vec<String> = va
        .keys()
        .chain(vb.keys())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .filter(|k| !matches!(k.as_str(), "glyph_order" | "glyphs") && va.get(*k) != vb.get(*k))
        .cloned()
        .collect();
    let names: BTreeSet<&String> = a.glyphs.keys().chain(b.glyphs.keys()).collect();
    let unlike: Vec<&String> = names
        .into_iter()
        .filter(|n| match (a.glyphs.get(*n), b.glyphs.get(*n)) {
            (Some(x), Some(y)) => !same_source(x, y),
            _ => true,
        })
        .collect();
    // Name the first of them, with the fields that differ, so that the
    // person (or the agent) can look at it.
    if let Some(first) = unlike.first() {
        let shown: Vec<&str> = unlike.iter().take(5).map(|n| n.as_str()).collect();
        let more = unlike.len().saturating_sub(shown.len());
        let what = match (a.glyphs.get(*first), b.glyphs.get(*first)) {
            (Some(x), Some(y)) => glyph_fields_apart(x, y).join(", "),
            _ => "it is in one font only".into(),
        };
        out.push(if more > 0 {
            format!(
                "{} glyphs ({} and {more} more; {first}: {what})",
                unlike.len(),
                shown.join(", ")
            )
        } else {
            format!("glyphs {} ({first}: {what})", shown.join(", "))
        });
    }
    out
}

/// The fields of two drawings of one glyph that differ.
fn glyph_fields_apart(a: &crate::model::Glyph, b: &crate::model::Glyph) -> Vec<String> {
    let (Ok(serde_json::Value::Object(va)), Ok(serde_json::Value::Object(vb))) =
        (serde_json::to_value(a), serde_json::to_value(b))
    else {
        return vec!["the glyph".into()];
    };
    va.keys()
        .chain(vb.keys())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .filter(|k| va.get(*k) != vb.get(*k))
        .filter(|k| k.as_str() != "outline" || !outlines_close(&a.outline, &b.outline))
        .cloned()
        .collect()
}

/// The replay that the last rebuild made, kept beside the font's history in
/// `.loveletter/rebuild-replay.json`. A dry run replays every entry of the
/// history onto a fresh base, and on a joined hand that takes most of a
/// minute. The next rebuild, after one more edit, replays the same entries
/// first. So the font that they left is kept, and the next rebuild replays
/// only the entries made since.
///
/// The file holds two lines. The first says what the replay was made from:
/// this build, the base, the kind of rebuild, the names mapped, and a stamp
/// of each entry replayed. The second holds the replay itself. A reader
/// reads the second line only when the first matches. A replay made by
/// another build, onto another base, or of other entries is not used.
///
/// Many processes may read the file while one writes it, without a lock: a
/// reader sees a whole replay or none (see [`crate::kept`]).
mod replay_file {
    use std::collections::BTreeMap;
    use std::io::BufRead;
    use std::path::{Path, PathBuf};

    use serde::{Deserialize, Serialize};

    use super::{Base, OverNewDrawing, RebuiltEntry};
    use crate::model::Font;
    use crate::session::HistoryEntry;

    const FILE: &str = "rebuild-replay.json";

    /// The folder that a font's replay is kept in.
    pub(super) struct ReplayFile {
        dir: PathBuf,
    }

    /// A replay as it is written: borrowed from the rebuild.
    #[derive(Serialize)]
    pub(super) struct Replay<'a> {
        pub(super) key: &'a str,
        pub(super) entries: &'a [String],
        pub(super) applied: &'a [RebuiltEntry],
        pub(super) changed: &'a [RebuiltEntry],
        pub(super) skipped: &'a [RebuiltEntry],
        pub(super) over_new_drawing: &'a [OverNewDrawing],
        pub(super) kern_owed: bool,
        pub(super) font: &'a Font,
    }

    /// The first line of the file: what the replay was made from.
    #[derive(Serialize, Deserialize)]
    struct Head {
        key: String,
        entries: Vec<String>,
    }

    /// The second line of the file: the replay.
    #[derive(Serialize)]
    struct BodyOut<'a> {
        applied: &'a [RebuiltEntry],
        changed: &'a [RebuiltEntry],
        skipped: &'a [RebuiltEntry],
        over_new_drawing: &'a [OverNewDrawing],
        kern_owed: bool,
        font: &'a Font,
    }

    #[derive(Deserialize)]
    struct BodyIn {
        applied: Vec<RebuiltEntry>,
        changed: Vec<RebuiltEntry>,
        skipped: Vec<RebuiltEntry>,
        over_new_drawing: Vec<OverNewDrawing>,
        kern_owed: bool,
        font: Font,
    }

    /// A replay as it is read back.
    pub(super) struct Found {
        pub(super) entries: Vec<String>,
        pub(super) applied: Vec<RebuiltEntry>,
        pub(super) changed: Vec<RebuiltEntry>,
        pub(super) skipped: Vec<RebuiltEntry>,
        pub(super) over_new_drawing: Vec<OverNewDrawing>,
        pub(super) kern_owed: bool,
        pub(super) font: Font,
    }

    impl ReplayFile {
        /// The replay folder of the font whose files are at `root`: the
        /// folder that holds its history.
        pub(super) fn beside(root: &Path) -> ReplayFile {
            ReplayFile {
                dir: root.join(crate::session::HISTORY_DIR),
            }
        }

        /// The kept replay, when it was made under `key` of the first of
        /// `stamps`, and of no entry that `stamps` lacks.
        pub(super) fn read(&self, key: &str, stamps: &[String]) -> Option<Found> {
            let file = std::fs::File::open(self.dir.join(FILE)).ok()?;
            let mut lines = std::io::BufReader::new(file);
            let mut head = String::new();
            lines.read_line(&mut head).ok()?;
            let head: Head = serde_json::from_str(&head).ok()?;
            if head.key != key
                || head.entries.len() > stamps.len()
                || head.entries[..] != stamps[..head.entries.len()]
            {
                return None;
            }
            let body: BodyIn = serde_json::from_reader(lines).ok()?;
            Some(Found {
                entries: head.entries,
                applied: body.applied,
                changed: body.changed,
                skipped: body.skipped,
                over_new_drawing: body.over_new_drawing,
                kern_owed: body.kern_owed,
                font: body.font,
            })
        }

        /// Keep `replay`, in place of the one kept before.
        pub(super) fn write(&self, replay: &Replay) {
            let head = Head {
                key: replay.key.to_owned(),
                entries: replay.entries.to_vec(),
            };
            let body = BodyOut {
                applied: replay.applied,
                changed: replay.changed,
                skipped: replay.skipped,
                over_new_drawing: replay.over_new_drawing,
                kern_owed: replay.kern_owed,
                font: replay.font,
            };
            let (Ok(mut text), Ok(body)) = (serde_json::to_vec(&head), serde_json::to_vec(&body))
            else {
                return;
            };
            text.push(b'\n');
            text.extend(body);
            crate::kept::write_whole(&self.dir.join(FILE), &text);
        }
    }

    /// A stamp of one history entry: every field of it, as written.
    pub(super) fn entry_stamp(entry: &HistoryEntry) -> String {
        serde_json::to_vec(entry)
            .map(|bytes| crate::kept::stamp(&bytes))
            .unwrap_or_default()
    }

    /// What a replay is made from, besides its entries: this build, the base
    /// as it is before the first entry, the kind of rebuild, the first entry
    /// replayed and the names mapped. `None` when one of them cannot be read.
    pub(super) fn key(
        base: &Font,
        kind: Base,
        from: Option<u64>,
        mapped: &BTreeMap<String, String>,
    ) -> Option<String> {
        let build = crate::kept::this_build()?;
        let base = crate::timing::timed("rebuild: stamp the base", || base.content_stamp());
        if base.is_empty() {
            return None;
        }
        let mapped = crate::kept::stamp(&serde_json::to_vec(mapped).ok()?);
        Some(format!("{build} {base} {kind:?} {from:?} {mapped}"))
    }
}

// Why not the CLI or the UI: an edit lands on a new drawing only when the shipped template
// changed under it, and no test can change the template that a build ships.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::model::{Glyph, Metrics, Stroke, SvgPath};

    fn stroke(skeleton: &str) -> Stroke {
        Stroke {
            flourish: None,
            id: "bowl".into(),
            role: Default::default(),
            skeleton: SvgPath::new(skeleton),
            start: None,
            end: None,
            width: Default::default(),
        }
    }

    fn entry(was: &str, now: &str) -> HistoryEntry {
        HistoryEntry {
            id: 7,
            at: 0,
            actor: "person".into(),
            summary: "edit strokes of a".into(),
            carried_from: None,
            op: Op::SetStrokes {
                glyph: "a".into(),
                strokes: vec![stroke(now)],
            },
            inverse: Op::SetStrokes {
                glyph: "a".into(),
                strokes: vec![stroke(was)],
            },
            ink_places: BTreeMap::new(),
            redo: None,
        }
    }

    #[test]
    fn an_edit_over_a_drawing_that_changed_since_is_named() {
        let mut font = Font::new("Demo", "Regular", Metrics::default());
        let mut a = Glyph::new("a", vec!['a'], 600.0);
        a.strokes = vec![stroke("M 100 0 L 100 500")];
        font.insert_glyph(a);
        let mapped = BTreeMap::new();
        // Made over this very drawing, since moved 40 units by spacing: the same.
        let same = entry("M 60 0 L 60 500", "M 300 0 L 300 500");
        assert!(edits_over_new_drawing(&font, &same, &mapped).is_empty());
        // Made over another drawing: the template has changed since.
        let moved = entry("M 100 0 L 100 450", "M 300 0 L 300 500");
        let over = edits_over_new_drawing(&font, &moved, &mapped);
        assert_eq!(over.len(), 1);
        assert_eq!((over[0].glyph.as_str(), over[0].id), ("a", 7));
    }
}
