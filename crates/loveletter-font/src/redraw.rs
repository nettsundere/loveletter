//! This build's drawing engine draws every glyph again, as one change.
//! A font that an older engine drew needs this, and it does not need its
//! history replayed. (`font rebuild` replays the history, and that takes minutes;
//! drawing the glyphs again does not.)
//! A baked glyph keeps the outline that it has. Only the glyphs that come out
//! different are written.
//!
//! The run draws 27,000 glyphs to find the few that changed, and a person
//! must look at each of those few before they accept the run. So the run
//! keeps both outlines of each changed glyph, which it holds anyway, and
//! says of each how far it moved and in which piece. It also keeps the
//! glyphs that are built on a changed one as they stood. After the change
//! applies, [`Redrawn::follow`] compares them with the font, so the reply
//! names every glyph that the run leaves different, and no other.

use std::collections::{BTreeMap, BTreeSet};

use rayon::prelude::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::Result;
use crate::model::{Contour, Font, Glyph};
use crate::ops::Op;
use crate::timing::{timed, timed_sized};

/// What drawing every glyph again changes.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
pub struct Redrawn {
    /// The number of glyphs drawn from strokes, parts or shapes that were drawn again.
    pub drawn: usize,
    /// The glyphs that this engine draws differently, the one that moved
    /// furthest first. A letter whose picture follows a changed part is
    /// among them, and its `moved_in` names the part.
    pub changed: Vec<ChangedGlyph>,
    /// The glyphs that the engine draws as it did, and that still come out
    /// different: loveletter worked each out again because it is built from
    /// a changed glyph (a character laid out again around a changed part).
    /// The one that moved furthest comes first. Empty until the change
    /// applied, or was previewed.
    #[serde(default)]
    pub reached: Vec<ReachedGlyph>,
    /// The glyphs that the change drew or worked out again and that ended
    /// as they were: a glyph built from a changed one, or a glyph that the
    /// first pass drew from a part as it stood before the part was drawn.
    #[serde(default)]
    pub same_again: Vec<String>,
    /// The engine that drew the outlines before, and the engine that draws them now.
    pub engine_was: u32,
    pub engine: u32,
    /// All of it as one undo step; `None` when nothing changes.
    #[serde(skip)]
    pub op: Option<Op>,
    /// The changed glyphs, and the glyphs built on them, as they stood.
    #[serde(skip)]
    before: BTreeMap<String, Glyph>,
    /// The changed glyphs and the reached ones, as the run leaves them.
    #[serde(skip)]
    after: BTreeMap<String, Glyph>,
    /// For each changed glyph that others are built on, those others, in the
    /// font's order.
    #[serde(skip)]
    users: BTreeMap<String, Vec<String>>,
}

/// One glyph that the engine draws differently.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ChangedGlyph {
    pub glyph: String,
    /// The characters that the glyph stands for; empty when it has no code point.
    pub characters: String,
    /// How far the outline moved, in font units: the greatest distance from
    /// a point of one outline to the other outline.
    pub moved: f64,
    /// How far the ink box moved, in font units: the greatest move of one of
    /// its four edges. 0 when the outline changed inside its box.
    pub box_moved: f64,
    /// The pieces of the glyph in which the outline moved: `own` for what
    /// its own strokes and shapes draw, else the name of a part that it
    /// places. `whole` when the number of contours changed, so the pieces
    /// cannot be told apart. `record` when the outline is the same and only
    /// the advance, or the place of a part, changed.
    pub moved_in: Vec<String>,
    /// How many glyphs are built on this one, directly or through another glyph.
    pub reaches: usize,
    /// How many of those come out different as well (they are in `changed`
    /// or `reached`).
    pub reaches_changed: usize,
}

/// One glyph that is drawn as it was and comes out different, because it is
/// built from a changed glyph.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ReachedGlyph {
    pub glyph: String,
    /// The characters that the glyph stands for; empty when it has no code point.
    pub characters: String,
    /// How far the outline moved, in font units, as for a changed glyph.
    /// `null` when loveletter kept no outline of the glyph from before the run.
    pub moved: Option<f64>,
    /// How far the ink box moved, in font units. `null` as `moved` is.
    pub box_moved: Option<f64>,
    /// The changed glyphs that it is built on.
    pub through: Vec<String>,
}

impl Redrawn {
    /// A glyph of the run as it stood before: a changed glyph, or one that is
    /// built on a changed glyph.
    pub fn before(&self, name: &str) -> Option<&Glyph> {
        self.before.get(name)
    }

    /// The same glyph as the run leaves it. A glyph that the run did not
    /// change is the glyph as it stood.
    pub fn after(&self, name: &str) -> Option<&Glyph> {
        self.after.get(name).or_else(|| self.before.get(name))
    }

    /// The glyphs that are built on the changed glyph `name`, directly or
    /// through another glyph, in the font's order.
    pub fn users(&self, name: &str) -> &[String] {
        self.users.get(name).map_or(&[], Vec::as_slice)
    }

    /// [`Redrawn::follow`] for a change that a session applied: `reply` is
    /// what the session answered, and `after` its font. The apps count the
    /// changed glyphs from this, so their number is the CLI's.
    pub fn followed(mut self, after: &Font, reply: &crate::ops::Reply) -> Redrawn {
        let touched = match reply {
            crate::ops::Reply::Changed { glyphs } => glyphs.clone(),
            crate::ops::Reply::Glyph { glyph } => vec![glyph.name.clone()],
        };
        self.follow(after, &touched);
        self
    }

    /// Compare the glyphs that are built on a changed one with `after`, the
    /// font once the change applied (or its preview), and fill `reached` and
    /// `same_again`. `touched` names the glyphs that the change reported.
    pub fn follow(&mut self, after: &Font, touched: &[String]) {
        // The first pass draws the glyphs in the font's order, so it draws a
        // letter before a part of it that comes later, from the part as it
        // stood. The change draws such a letter again once the part is
        // drawn. Each changed glyph is therefore judged as the change
        // leaves it: one that ends as it was is not changed.
        let mut ended_as_it_was: Vec<String> = Vec::new();
        for i in 0..self.changed.len() {
            let name = self.changed[i].glyph.clone();
            let (Some(was), Some(now)) = (self.before.get(&name), after.glyphs.get(&name)) else {
                continue;
            };
            if self.after.get(&name) == Some(now) {
                continue;
            }
            if crate::rebuild::drawn_alike(was, now) {
                ended_as_it_was.push(name);
                continue;
            }
            let (moved, box_moved) = distances(&was.outline, &now.outline);
            let pieces = moved_in(after, was, now);
            let row = &mut self.changed[i];
            (row.moved, row.box_moved, row.moved_in) = (moved, box_moved, pieces);
            self.after.insert(name, now.clone());
        }
        self.changed
            .retain(|row| !ended_as_it_was.contains(&row.glyph));
        for name in &ended_as_it_was {
            self.after.remove(name);
        }
        let changed: BTreeSet<&str> = self.changed.iter().map(|c| c.glyph.as_str()).collect();
        let started = crate::timing::wanted().then(std::time::Instant::now);
        let mut reached: Vec<(ReachedGlyph, Glyph)> = self
            .before
            .par_iter()
            .filter(|(name, _)| !changed.contains(name.as_str()))
            .filter_map(|(name, was)| {
                let now = after.glyphs.get(name)?;
                if crate::rebuild::drawn_alike(was, now) {
                    return None;
                }
                let (moved, box_moved) = distances(&was.outline, &now.outline);
                Some((
                    ReachedGlyph {
                        glyph: name.clone(),
                        characters: was.unicodes.iter().collect(),
                        moved: Some(moved),
                        box_moved: Some(box_moved),
                        through: self.built_on(name),
                    },
                    now.clone(),
                ))
            })
            .collect();
        if let Some(started) = started {
            crate::timing::note(
                "redraw: compare the glyphs built on the changed ones with the font",
                format!(
                    "{:.1} ms, {} glyphs",
                    started.elapsed().as_secs_f64() * 1e3,
                    self.before.len() - changed.len()
                ),
            );
        }
        // A glyph that the change reported and that the run did not keep
        // from before: it cannot be measured, so it is named as reached.
        for name in touched {
            if changed.contains(name.as_str()) || self.before.contains_key(name) {
                continue;
            }
            if let Some(now) = after.glyphs.get(name) {
                reached.push((
                    ReachedGlyph {
                        glyph: name.clone(),
                        characters: now.unicodes.iter().collect(),
                        moved: None,
                        box_moved: None,
                        through: Vec::new(),
                    },
                    now.clone(),
                ));
            }
        }
        reached.sort_by(|(a, _), (b, _)| {
            b.moved
                .unwrap_or(f64::INFINITY)
                .total_cmp(&a.moved.unwrap_or(f64::INFINITY))
                .then_with(|| a.glyph.cmp(&b.glyph))
        });
        let moved: BTreeSet<String> = reached.iter().map(|(r, _)| r.glyph.clone()).collect();
        self.same_again = touched
            .iter()
            .filter(|name| !changed.contains(name.as_str()) && !moved.contains(*name))
            .cloned()
            .collect();
        for name in ended_as_it_was {
            if !self.same_again.contains(&name) {
                self.same_again.push(name);
            }
        }
        let differ: BTreeSet<String> = changed
            .iter()
            .map(|name| (*name).to_owned())
            .chain(moved)
            .collect();
        for row in &mut self.changed {
            row.reaches_changed = self.users.get(&row.glyph).map_or(0, |users| {
                users.iter().filter(|u| differ.contains(*u)).count()
            });
        }
        self.changed.sort_by(|a, b| {
            b.moved
                .total_cmp(&a.moved)
                .then_with(|| a.glyph.cmp(&b.glyph))
        });
        self.reached = Vec::with_capacity(reached.len());
        for (row, now) in reached {
            self.after.insert(row.glyph.clone(), now);
            self.reached.push(row);
        }
    }

    /// The changed glyphs that `name` is built on.
    fn built_on(&self, name: &str) -> Vec<String> {
        self.changed
            .iter()
            .filter(|c| self.users(&c.glyph).iter().any(|u| u == name))
            .map(|c| c.glyph.clone())
            .collect()
    }
}

/// Draw every glyph of `font` again, on a copy, and say what changed.
pub fn redraw(font: &Font) -> Result<Redrawn> {
    let names: Vec<String> = font
        .ordered_glyphs()
        .filter(|g| crate::ops::outline_is_derived(g))
        .map(|g| g.name.clone())
        .collect();
    let mut copy = font.clone();
    timed_sized(
        "redraw: draw every glyph again on a copy",
        || crate::ops::reexpand_all(&mut copy, &names),
        |_| format!("{} glyphs", names.len()),
    )?;
    // Each glyph is compared by itself, so the cores share the 27,000
    // comparisons; the names keep the font's order.
    let changed: Vec<String> = timed("redraw: find the glyphs that came out different", || {
        names
            .par_iter()
            .filter(
                |name| match (font.glyphs.get(*name), copy.glyphs.get(*name)) {
                    (Some(was), Some(now)) => !crate::rebuild::drawn_alike(was, now),
                    _ => false,
                },
            )
            .cloned()
            .collect()
    });
    let engine = crate::expand::DRAW_ENGINE;
    let mut ops: Vec<Op> = changed
        .iter()
        .filter_map(|name| copy.glyphs.get(name))
        .map(|g| Op::RestoreGlyph { glyph: g.clone() })
        .collect();
    if font.draw_engine != engine {
        ops.push(Op::SetDrawEngine { engine });
    }
    let op = (!ops.is_empty()).then(|| Op::Batch {
        label: Some(format!("draw {} glyphs again", changed.len())),
        ops,
    });
    let mut redrawn = Redrawn {
        drawn: names.len(),
        engine_was: font.draw_engine,
        engine,
        op,
        ..Redrawn::default()
    };
    // A font that this engine drew already pays for none of what follows.
    if changed.is_empty() {
        return Ok(redrawn);
    }
    let users = timed_sized(
        "redraw: find the glyphs built on the changed ones",
        || users_of(font, &changed),
        |users| format!("{} glyphs", users.values().map(Vec::len).sum::<usize>()),
    );
    let moves: BTreeSet<&str> = changed.iter().map(String::as_str).collect();
    let mut rows: Vec<ChangedGlyph> = timed_sized(
        "redraw: measure how far each changed glyph moved",
        || {
            changed
                .par_iter()
                .filter_map(|name| {
                    let (was, now) = (font.glyphs.get(name)?, copy.glyphs.get(name)?);
                    let (moved, box_moved) = distances(&was.outline, &now.outline);
                    let reached = users.get(name).map_or(&[][..], Vec::as_slice);
                    Some(ChangedGlyph {
                        glyph: name.clone(),
                        characters: was.unicodes.iter().collect(),
                        moved,
                        box_moved,
                        moved_in: moved_in(&copy, was, now),
                        reaches: reached.len(),
                        reaches_changed: reached
                            .iter()
                            .filter(|u| moves.contains(u.as_str()))
                            .count(),
                    })
                })
                .collect()
        },
        |rows: &Vec<ChangedGlyph>| format!("{} glyphs", rows.len()),
    );
    rows.sort_by(|a, b| {
        b.moved
            .total_cmp(&a.moved)
            .then_with(|| a.glyph.cmp(&b.glyph))
    });
    for name in changed.iter().chain(users.values().flatten()) {
        if !redrawn.before.contains_key(name)
            && let Some(was) = font.glyphs.get(name)
        {
            redrawn.before.insert(name.clone(), was.clone());
        }
    }
    for name in &changed {
        if let Some(now) = copy.glyphs.get(name) {
            redrawn.after.insert(name.clone(), now.clone());
        }
    }
    redrawn.changed = rows;
    redrawn.users = users;
    Ok(redrawn)
}

/// For each of `changed` that other glyphs are built on, those glyphs:
/// built on it directly, or on a glyph that is built on it, in the font's
/// order. The references of the font are read once for all of them.
fn users_of(font: &Font, changed: &[String]) -> BTreeMap<String, Vec<String>> {
    let mut direct: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let references = crate::dependents::all_references(font);
    for reference in &references {
        if reference.glyph != reference.on {
            direct
                .entry(reference.on.as_str())
                .or_default()
                .push(reference.glyph.as_str());
        }
    }
    let order: BTreeMap<&str, usize> = font
        .ordered_glyphs()
        .enumerate()
        .map(|(i, g)| (g.name.as_str(), i))
        .collect();
    changed
        .iter()
        .filter_map(|name| {
            let mut seen: BTreeSet<&str> = BTreeSet::new();
            let mut waiting: Vec<&str> = vec![name.as_str()];
            while let Some(on) = waiting.pop() {
                for user in direct.get(on).into_iter().flatten() {
                    if *user != name.as_str() && seen.insert(user) {
                        waiting.push(user);
                    }
                }
            }
            if seen.is_empty() {
                return None;
            }
            let mut users: Vec<&str> = seen.into_iter().collect();
            users.sort_by_key(|u| order.get(u).copied().unwrap_or(usize::MAX));
            Some((name.clone(), users.into_iter().map(str::to_owned).collect()))
        })
        .collect()
}

/// The pieces of a glyph in which its outline moved between `was` and `now`
/// (see [`ChangedGlyph::moved_in`]). `font` holds the glyph as `now`.
fn moved_in(font: &Font, was: &Glyph, now: &Glyph) -> Vec<String> {
    let whole = || vec!["whole".to_owned()];
    // Both outlines in the form that the files keep, where every subpath is
    // a contour of its own: `was` came from a file, and `now` did not.
    let (Ok(old), Ok(new)) = (
        crate::stored_outline::as_stored(&was.outline),
        crate::stored_outline::as_stored(&now.outline),
    ) else {
        return whole();
    };
    if crate::rebuild::outlines_alike(&old, &new) {
        return vec!["record".to_owned()];
    }
    if old.len() != new.len() {
        return whole();
    }
    let Ok(placed) = crate::expand::placed_contours(font, now) else {
        return whole();
    };
    let of_parts: usize = placed.iter().map(|(_, n)| n).sum();
    let Some(own) = new.len().checked_sub(of_parts) else {
        return whole();
    };
    let mut pieces = Vec::new();
    let mut start = 0;
    for (name, count) in
        std::iter::once(("own", own)).chain(placed.iter().map(|(n, c)| (n.as_str(), *c)))
    {
        let end = start + count;
        if !crate::rebuild::outlines_alike(&old[start..end], &new[start..end])
            && !pieces.iter().any(|p| p == name)
        {
            pieces.push(name.to_owned());
        }
        start = end;
    }
    pieces
}

/// How far `now` stands from `was`, in font units: the greatest distance
/// from a point of one outline to the other outline, and the greatest move
/// of an edge of the ink box. An outline with no ink stands as far from the
/// other as the other's box is long.
fn distances(was: &[Contour], now: &[Contour]) -> (f64, f64) {
    let round = |v: f64| (v * 1000.0).round() / 1000.0;
    let (a, b) = (lines(was), lines(now));
    let (Some(box_a), Some(box_b)) = (ink_box(&a), ink_box(&b)) else {
        let side = ink_box(&a)
            .or_else(|| ink_box(&b))
            .map_or(0.0, |r| r.width().max(r.height()));
        return (round(side), round(side));
    };
    let edges = [
        box_a.x0 - box_b.x0,
        box_a.y0 - box_b.y0,
        box_a.x1 - box_b.x1,
        box_a.y1 - box_b.y1,
    ];
    let box_moved = edges.iter().fold(0.0_f64, |most, e| most.max(e.abs()));
    (
        round(furthest(&a, &b).max(furthest(&b, &a))),
        round(box_moved),
    )
}

/// An outline as straight lines, a tenth of a unit from its curves at most.
fn lines(outline: &[Contour]) -> Vec<kurbo::Line> {
    let mut out = Vec::new();
    for contour in outline {
        let Ok(path) = contour.path.to_bezpath() else {
            continue;
        };
        let (mut first, mut last) = (kurbo::Point::ZERO, kurbo::Point::ZERO);
        kurbo::flatten(path.elements().iter().copied(), 0.1, |el| match el {
            kurbo::PathEl::MoveTo(p) => (first, last) = (p, p),
            kurbo::PathEl::LineTo(p) => {
                out.push(kurbo::Line::new(last, p));
                last = p;
            }
            kurbo::PathEl::ClosePath => {
                if last != first {
                    out.push(kurbo::Line::new(last, first));
                }
                last = first;
            }
            // `flatten` gives only moves, lines and closes.
            kurbo::PathEl::QuadTo(..) | kurbo::PathEl::CurveTo(..) => {}
        });
    }
    out
}

fn ink_box(lines: &[kurbo::Line]) -> Option<kurbo::Rect> {
    lines
        .iter()
        .map(|l| kurbo::Rect::from_points(l.p0, l.p1))
        .reduce(|a, b| a.union(b))
}

/// The greatest distance from an end of a line of `from` to the nearest
/// line of `to`.
fn furthest(from: &[kurbo::Line], to: &[kurbo::Line]) -> f64 {
    use kurbo::ParamCurveNearest;
    from.iter()
        .map(|line| {
            to.iter()
                .map(|other| other.nearest(line.p0, 1e-6).distance_sq)
                .fold(f64::INFINITY, f64::min)
        })
        .filter(|d| d.is_finite())
        .fold(0.0_f64, f64::max)
        .sqrt()
}
