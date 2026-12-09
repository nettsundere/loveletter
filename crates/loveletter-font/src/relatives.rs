//! A letter's relatives: the glyphs that stand as the letter does on a side
//! and are drawn or spaced on their own, so a change to the letter's
//! spacing does not reach them. After i, l and j were loosened by 16 units a
//! side, dotlessi kept its old sides, the f ligatures kept f's left side,
//! and ŧ, built on t, kept its advance (2026-11-14). The relations come
//! from the font's own data, by one rule, with no list of names:
//! - a glyph whose first part is the letter: its left side, and its right
//!   side too when the letter is its only part that is not a mark (ґ on г;
//!   ĳ on i and j ties only its left side);
//! - a ligature of letters that starts with the letter (its left side) or
//!   ends with it (its right side);
//! - a glyph whose strokes are each one of the letter's, by id, role and
//!   skeleton (dotlessi and i): both sides.

use crate::model::{Font, Glyph, Stroke};

/// How a glyph is related to a letter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Relation {
    /// Its only part that is not a mark is the letter.
    BuiltOn,
    /// Its first part is the letter, and other parts follow.
    BuiltOnFirst,
    /// A ligature that starts with the letter.
    LigatureStart,
    /// A ligature that ends with the letter.
    LigatureEnd,
    /// Its strokes are some of the letter's.
    SomeOfItsStrokes,
}

impl Relation {
    /// The relation in words, for a reply.
    pub fn words(self) -> &'static str {
        match self {
            Relation::BuiltOn => "built on it",
            Relation::BuiltOnFirst => "built on it and other parts",
            Relation::LigatureStart => "a ligature that starts with it",
            Relation::LigatureEnd => "a ligature that ends with it",
            Relation::SomeOfItsStrokes => "drawn with some of its strokes",
        }
    }

    /// Whether the relation ties the glyph's left side, and its right side,
    /// to the letter's.
    pub fn sides(self) -> (bool, bool) {
        match self {
            Relation::BuiltOn | Relation::SomeOfItsStrokes => (true, true),
            Relation::BuiltOnFirst | Relation::LigatureStart => (true, false),
            Relation::LigatureEnd => (false, true),
        }
    }
}

/// Two skeletons within this many font units at every number are one.
const SAME_SKELETON: f64 = 2.0;

/// The numbers of a skeleton's path text, in order.
fn numbers(stroke: &Stroke) -> Vec<f64> {
    stroke
        .skeleton
        .0
        .split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
        .filter_map(|t| t.parse().ok())
        .collect()
}

fn same_stroke(a: &Stroke, b: &Stroke) -> bool {
    let (x, y) = (numbers(a), numbers(b));
    a.id == b.id
        && a.role == b.role
        && x.len() == y.len()
        && x.iter()
            .zip(&y)
            .all(|(p, q)| (p - q).abs() <= SAME_SKELETON)
}

/// How `glyph` is related to `letter` in `font`, if it is.
fn relation(font: &Font, glyph: &Glyph, letter: &Glyph) -> Option<Relation> {
    if glyph.name == letter.name {
        return None;
    }
    if glyph
        .components
        .first()
        .is_some_and(|c| c.base == letter.name)
    {
        let others = glyph.components[1..]
            .iter()
            .filter(|c| !font.glyphs.get(&c.base).is_some_and(Glyph::is_mark))
            .count();
        return Some(if others == 0 {
            Relation::BuiltOn
        } else {
            Relation::BuiltOnFirst
        });
    }
    if glyph.ligature_of.len() >= 2 {
        if glyph.ligature_of.first() == Some(&letter.name) {
            return Some(Relation::LigatureStart);
        }
        if glyph.ligature_of.last() == Some(&letter.name) {
            return Some(Relation::LigatureEnd);
        }
    }
    let some_of = glyph.components.is_empty()
        && !glyph.strokes.is_empty()
        && glyph.strokes.len() < letter.strokes.len()
        && glyph
            .strokes
            .iter()
            .all(|s| letter.strokes.iter().any(|l| same_stroke(s, l)));
    some_of.then_some(Relation::SomeOfItsStrokes)
}

/// The relatives of the letter named `letter` in `font`, in glyph order.
pub fn relatives_of(font: &Font, letter: &str) -> Vec<(String, Relation)> {
    let Some(letter) = font.glyphs.get(letter) else {
        return Vec::new();
    };
    font.ordered_glyphs()
        .filter_map(|g| relation(font, g, letter).map(|r| (g.name.clone(), r)))
        .collect()
}

/// A relative whose tied side did not move as far as its letter's.
#[derive(Debug, Clone, PartialEq)]
pub struct LeftBehind {
    pub glyph: String,
    pub relation: Relation,
    /// `"left"` or `"right"`.
    pub side: &'static str,
    /// How far the letter's side moved, in font units.
    pub letter_moved: f64,
    /// How far the relative's side moved.
    pub glyph_moved: f64,
}

impl LeftBehind {
    /// How far the relative's side has still to move to keep up.
    pub fn rest(&self) -> f64 {
        ((self.letter_moved - self.glyph_moved) * 10.0).round() / 10.0
    }

    /// The command that moves the relative the rest of the way.
    pub fn next(&self) -> String {
        format!(
            "loveletter glyph set-sidebearings {} --{}-by {}",
            self.glyph,
            self.side,
            self.rest()
        )
    }
}

/// The sides of a letter and of its relatives, taken before a change to the
/// letter's spacing, so that [`Watch::left_behind`] can say afterwards which
/// relatives did not follow. Only these few glyphs are measured: the font
/// itself is not copied.
#[derive(Debug, Clone)]
pub struct Watch {
    letter: String,
    letter_sides: Option<(f64, f64)>,
    relatives: Vec<Watched>,
}

/// A relative, how it is related, and its sides before the change.
type Watched = (String, Relation, Option<(f64, f64)>);

fn sides(font: &Font, name: &str) -> Option<(f64, f64)> {
    font.glyphs
        .get(name)
        .and_then(|g| crate::spacing::sidebearings_of(font, g).ok().flatten())
}

impl Watch {
    /// Take the sides of `letter` and of its relatives in `font`.
    pub fn before(font: &Font, letter: &str) -> Watch {
        Watch {
            letter: letter.to_owned(),
            letter_sides: sides(font, letter),
            relatives: relatives_of(font, letter)
                .into_iter()
                .map(|(name, relation)| {
                    let s = sides(font, &name);
                    (name, relation, s)
                })
                .collect(),
        }
    }

    /// The relatives, in `font` as the change left it, whose tied side did
    /// not move as far as the letter's. The amounts are compared, not the
    /// sides: a relative may be spaced apart from its letter on purpose, and
    /// i's dot, drawn wider than its stem, gives i other sides than dotlessi.
    pub fn left_behind(&self, font: &Font) -> Vec<LeftBehind> {
        let (Some(was), Some(now)) = (self.letter_sides, sides(font, &self.letter)) else {
            return Vec::new();
        };
        let mut behind = Vec::new();
        for (name, relation, stood) in &self.relatives {
            let (Some(stood), Some(stands)) = (*stood, sides(font, name)) else {
                continue;
            };
            let (left, right) = relation.sides();
            for (tied, side, letter_moved, glyph_moved) in [
                (left, "left", now.0 - was.0, stands.0 - stood.0),
                (right, "right", now.1 - was.1, stands.1 - stood.1),
            ] {
                let found = LeftBehind {
                    glyph: name.clone(),
                    relation: *relation,
                    side,
                    letter_moved: (letter_moved * 10.0).round() / 10.0,
                    glyph_moved: (glyph_moved * 10.0).round() / 10.0,
                };
                if tied && found.rest().abs() > 1.0 {
                    behind.push(found);
                }
            }
        }
        behind
    }
}
