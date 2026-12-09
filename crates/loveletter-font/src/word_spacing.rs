//! Spacing and kerning solved together, from the words that people read.
//!
//! A pair is measured on its own, but the eye reads a word. Most of what a
//! kern table does is make up for sidebearings that suit one neighbour and
//! not another. So the frequent pairs of a script decide the sidebearings
//! first. The pairs come from the word lists in `words`, or from a text of
//! the person's own. The two sides of each glyph move by the amounts that
//! leave the least kerning to do over every pair that the glyph is often in,
//! weighted by how often. The font's own stem letter stays fixed, so that
//! nothing drifts. Then the ordinary class kerning runs on the result, and
//! what is left in the table is the true exceptions. Pairs set by hand are
//! kept as always, and a placeholder never moves.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use kurbo::Shape;

use crate::layout::Typesetter;
use crate::model::{Font, GlyphStatus};
use crate::ops::{Op, apply};
use crate::spacing::{
    AutoKern, CAPITAL_STEMS, KernModel, LOWERCASE_STEMS, Stems, is_text_punctuation, kern_between,
    measured, outline,
};
use crate::words;
use crate::{Error, ErrorCode, Result};

/// The most that a side may move, in pens. Sidebearings serve the word, but
/// the colour of the letter is the designer's choice.
const MOST_SHIFT: f64 = 0.5;
/// Rounds of alternating least squares; the weights settle within a few.
const ROUNDS: usize = 24;
/// Prose lists hold words as they are read, mostly in lowercase. Text also
/// starts sentences and names with a capital, and sets titles and headings in
/// capitals. So every word is also read in those two ways, at these fractions
/// of its count, so that a pair of capitals (AV, LT) counts as a pair that
/// words hold.
pub(crate) const CAPITALISED_SHARE: f64 = 0.3;
pub(crate) const CAPITALS_SHARE: f64 = 0.1;

/// What `kern auto --words` does, as one batch: sidebearings first, then the
/// kerning that is still needed.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct WordFit {
    pub ops: Vec<Op>,
    /// The glyphs whose sides moved, with their new sidebearings.
    pub sidebearings: Vec<(String, f64, f64)>,
    /// The mean absolute move of a side, in font units.
    pub mean_shift: f64,
    /// How many words (and character pairs) were read.
    pub words: usize,
    /// The lists used: `en`, `ru`, `zh`, `own`.
    pub lists: Vec<String>,
    /// The kerning run on the moved sidebearings, trimmed to the pairs that
    /// words hold.
    pub kerning: AutoKern,
    /// Class pairs that the run would have kerned and that no word in the lists
    /// ever shows. They are left out of the table.
    pub dropped: usize,
}

/// How often the frequent pairs of glyphs stand together. The counts come from
/// the word lists of the scripts that the font draws, and from `extra`, the
/// person's own words with their counts. Each word weighs the square root of
/// its count, and it is also read capitalised and in capitals (see
/// [`CAPITALISED_SHARE`]). With no list at all, the call refuses and says what
/// to pass.
#[derive(Debug, Clone, Default)]
pub struct WordPairs {
    pub weight: HashMap<(String, String), f64>,
    /// The words read, each counted once however many ways it was read.
    pub words: usize,
    /// The lists used: `en`, `ru`, `zh`, `own`.
    pub lists: Vec<String>,
}

pub fn word_pairs(font: &Font, extra: &[(String, u32)]) -> Result<WordPairs> {
    // The scripts that the font draws, and their lists.
    let mut scripts: BTreeSet<&str> = BTreeSet::new();
    for g in font.ordered_glyphs().filter(|g| !g.outline.is_empty()) {
        if let Some(s) = font.script_of_glyph(g) {
            scripts.insert(s);
        }
    }
    let mut lists = Vec::new();
    let mut corpus: Vec<(&str, u32)> = Vec::new();
    for script in &scripts {
        if let Some(list) = words::frequent(script) {
            lists.push(words::list_name(script).unwrap_or(script).to_owned());
            corpus.extend(list.entries.iter().map(|(w, c)| (w.as_str(), *c)));
        }
    }
    if !extra.is_empty() {
        lists.push("own".to_owned());
        corpus.extend(extra.iter().map(|(w, c)| (w.as_str(), *c)));
    }
    if corpus.is_empty() {
        return Err(Error::new(
            ErrorCode::Validation,
            format!(
                "no word list covers this font's scripts ({})",
                scripts.iter().copied().collect::<Vec<_>>().join(", ")
            ),
        )
        .with_hint(
            "Pass --words-file <text> with words in the font's script, or run `kern auto` without --words.",
        ));
    }

    // How often each pair of glyphs stands together. The weight is the square
    // root of the count, so that the few commonest words do not decide
    // everything.
    let mut weight: HashMap<(String, String), f64> = HashMap::new();
    let mut words_read = 0usize;
    // The font is read once for all the words, not once per word.
    let setter = Typesetter::of(font);
    let mut read = |text: &str, w: f64| {
        let laid = setter.layout(text);
        if !laid.missing.is_empty() {
            return false;
        }
        let placed: Vec<&str> = laid
            .glyphs
            .iter()
            .filter(|g| g.advance > 0.0)
            .filter_map(|g| g.glyph.as_deref())
            .collect();
        for pair in placed.windows(2) {
            *weight
                .entry((pair[0].to_owned(), pair[1].to_owned()))
                .or_insert(0.0) += w;
        }
        true
    };
    for (word, count) in &corpus {
        let w = f64::from(*count).sqrt();
        if !read(word, w) {
            continue;
        }
        words_read += 1;
        let capitals: String = word.to_uppercase();
        if capitals != *word {
            let mut chars = word.chars();
            let capitalised: String = chars
                .next()
                .map(|c| c.to_uppercase().chain(chars).collect())
                .unwrap_or_default();
            if capitalised != *word {
                read(&capitalised, w * CAPITALISED_SHARE);
            }
            read(&capitals, w * CAPITALS_SHARE);
        }
    }
    Ok(WordPairs {
        weight,
        words: words_read,
        lists,
    })
}

/// Sidebearings settled from the frequent pairs: the ops, the moved sides
/// with their new sidebearings, and the mean move of a side.
#[derive(Debug, Clone, Default)]
pub struct SidebearingFit {
    pub ops: Vec<Op>,
    pub sidebearings: Vec<(String, f64, f64)>,
    pub mean_shift: f64,
}

/// Move the two sides of each glyph by the amounts that leave the least
/// kerning to do over every pair that the glyph is often in, weighted by how
/// often. This is what `font space --from-words` does. The stem letters of the
/// font stay fixed, a placeholder never moves, and no side moves more than
/// [`MOST_SHIFT`].
pub fn even_sidebearings(
    font: &Font,
    m: &KernModel,
    tightness: Option<f64>,
    pairs: &WordPairs,
) -> Result<SidebearingFit> {
    let weight = &pairs.weight;
    // What each frequent pair needs, as the pair measure kerns it now.
    let rule = crate::spacing::SpacingRule {
        tightness: tightness.unwrap_or(crate::spacing::SpacingRule::default().tightness),
        ..Default::default()
    };
    let m = &m.in_font(font, tightness)?;
    let stems = Stems::of(m, font, &rule, tightness)?;
    // Every glyph in a frequent pair is read once.
    let mut reads = HashMap::new();
    for (l, r) in weight.keys() {
        for name in [l, r] {
            if !reads.contains_key(name) {
                reads.insert(name.clone(), measured(m, font, font.glyph(name)?)?);
            }
        }
    }
    let mut asks: Vec<((String, String), f64, f64)> = Vec::new();
    for ((l, r), w) in weight {
        let (Some(lm), Some(rm)) = (&reads[l], &reads[r]) else {
            continue;
        };
        let target = kern_between(m, font, lm, rm, &stems).unwrap_or(0.0);
        asks.push(((l.clone(), r.clone()), *w, target));
    }

    // The sides that may move. A placeholder never changes, so its sides stay.
    // So do the stem letters that the measure is anchored to, and any glyph
    // that stands on the em (an ideograph, a mark of Han text).
    let movable = |name: &str| -> bool {
        font.glyph(name).is_ok_and(|g| {
            g.status != GlyphStatus::Placeholder
                && !font.full_width(g)
                && !LOWERCASE_STEMS.contains(&name)
                && !CAPITAL_STEMS.contains(&name)
        })
    };
    let mut right_shift: BTreeMap<String, f64> = BTreeMap::new();
    let mut left_shift: BTreeMap<String, f64> = BTreeMap::new();
    for ((l, r), _, _) in &asks {
        if movable(l) {
            right_shift.entry(l.clone()).or_insert(0.0);
        }
        if movable(r) {
            left_shift.entry(r.clone()).or_insert(0.0);
        }
    }
    let most = |name: &str| {
        MOST_SHIFT
            * font
                .pen_of(font.glyph(name).unwrap_or_else(|_| unreachable!()))
                .width
    };
    // The ink of a capital stays inside its advance, or extends by at most
    // the width of a serif (see [`crate::overhang`]). The frequent pairs may
    // ask for the arm of Г or the bar of Т to reach over the next lowercase
    // letter. But a sidebearing that does that collides with every capital
    // after it, and a kern cannot repair what it does to Г·Р. The overhang
    // serves capital·lowercase through kerning, pair by pair. So each side of
    // a capital has a lower limit on its shift: the least shift that keeps its
    // sidebearing (upright, as `check` reads it) at the allowance. A side that
    // is already past the limit is moved back as far as one pass may move a
    // side. The limits are stored as `[left, right]` per glyph.
    let allowance = crate::overhang::overhang_allowance(font);
    let floors: BTreeMap<String, [f64; 2]> = right_shift
        .keys()
        .chain(left_shift.keys())
        .filter_map(|name| {
            let glyph = font.glyph(name).ok()?;
            if !crate::overhang::is_capital_letter(font, glyph) {
                return None;
            }
            // Use the sidebearings of the body on which the review measures the
            // overhang (the ink in the zone of the capital, not a tail under
            // the line or a hook over it). The limit and `capital_overhang` then
            // agree about the same letter.
            let upright = font.upright_glyph(glyph);
            let (body_left, body_right) = crate::spacing::body_edges(font, &upright).ok()??;
            let (left, right) = (body_left, upright.advance - body_right);
            Some((
                name.clone(),
                [(-(left + allowance)).ceil(), (-(right + allowance)).ceil()],
            ))
        })
        .collect();
    let bounded = |name: &str, shift: f64, side: usize| -> f64 {
        let cap = most(name);
        let floor = floors.get(name).map_or(-cap, |f| f[side].min(cap));
        shift.clamp(-cap, cap).max(floor)
    };
    for _ in 0..ROUNDS {
        // Solve the right sides, given the left sides.
        let mut sum: BTreeMap<&str, (f64, f64)> = BTreeMap::new();
        for ((l, r), w, t) in &asks {
            if right_shift.contains_key(l) {
                let e = sum.entry(l.as_str()).or_insert((0.0, 0.0));
                e.0 += w * (t - left_shift.get(r).copied().unwrap_or(0.0));
                e.1 += w;
            }
        }
        for (name, (num, den)) in sum {
            right_shift.insert(name.to_owned(), bounded(name, num / den, 1));
        }
        // Solve the left sides, given the right sides.
        let mut sum: BTreeMap<&str, (f64, f64)> = BTreeMap::new();
        for ((l, r), w, t) in &asks {
            if left_shift.contains_key(r) {
                let e = sum.entry(r.as_str()).or_insert((0.0, 0.0));
                e.0 += w * (t - right_shift.get(l).copied().unwrap_or(0.0));
                e.1 += w;
            }
        }
        for (name, (num, den)) in sum {
            left_shift.insert(name.to_owned(), bounded(name, num / den, 0));
        }
    }

    // Move the sidebearings, where a side moves by a whole unit or more.
    let mut ops = Vec::new();
    let mut sidebearings = Vec::new();
    let mut total_shift = 0.0;
    let mut names: BTreeSet<&String> = right_shift.keys().collect();
    names.extend(left_shift.keys());
    for name in names {
        let dr = right_shift.get(name).copied().unwrap_or(0.0).round();
        let dl = left_shift.get(name).copied().unwrap_or(0.0).round();
        if dr == 0.0 && dl == 0.0 {
            continue;
        }
        let glyph = font.glyph(name)?;
        let b = outline(glyph)?.bounding_box();
        let (left, right) = (b.x0 + dl, glyph.advance - b.x1 + dr);
        total_shift += dr.abs() + dl.abs();
        sidebearings.push((name.clone(), left, right));
        ops.push(Op::SetSidebearings {
            glyph: name.clone(),
            left: Some(left),
            right: Some(right),
        });
    }
    let moved_sides = sidebearings.len().max(1) as f64 * 2.0;
    Ok(SidebearingFit {
        ops,
        mean_shift: total_shift / moved_sides,
        sidebearings,
    })
}

/// Whether words hold the pair of sides `left`·`right`: some glyph of the one
/// stands before some glyph of the other in a word that `weight` read. A
/// punctuation mark stands beside every letter in text, even though no word
/// list spells one, so its pairs always count. `members` gives the glyphs of
/// a side: the members of a class, or the glyph itself.
pub(crate) fn words_hold(
    font: &Font,
    members: &dyn Fn(&str) -> Vec<String>,
    weight: &HashMap<(String, String), f64>,
    left: &str,
    right: &str,
) -> bool {
    let punctuation = |side: &str| {
        members(side)
            .iter()
            .any(|n| font.glyph(n).is_ok_and(|g| is_text_punctuation(font, g)))
    };
    punctuation(left)
        || punctuation(right)
        || members(left).iter().any(|lm| {
            members(right)
                .iter()
                .any(|rm| weight.contains_key(&(lm.clone(), rm.clone())))
        })
}

/// Trim an automatic run to the pairs that words hold. A table entry for two
/// letters that no word puts together is weight that the font carries for
/// nothing, and the fonts that people read keep to a few thousand pairs in
/// the same way. A punctuation mark stands beside every letter in text, even
/// though no word list spells one, so its pairs always stay. Pairs set by hand
/// also stay. Returns how many pairs were left out.
pub fn trim_to_words(font: &Font, kerning: &mut AutoKern, pairs: &WordPairs) -> usize {
    let weight = &pairs.weight;
    let mut members: HashMap<String, Vec<String>> = HashMap::new();
    for op in &kerning.ops {
        if let Op::SetGroup { name, members: m } = op
            && !m.is_empty()
        {
            members.insert(name.clone(), m.clone());
        }
    }
    for (name, m) in &font.groups {
        members.entry(name.clone()).or_insert_with(|| m.clone());
    }
    let of = |side: &str| -> Vec<String> {
        members
            .get(side)
            .cloned()
            .unwrap_or_else(|| vec![side.to_owned()])
    };
    let read = |l: &str, r: &str| words_hold(font, &of, weight, l, r);
    let mut dropped = 0usize;
    kerning.ops.retain(|op| match op {
        Op::SetKern {
            left,
            right,
            value: Some(_),
            by_hand: false,
        } if !read(left, right) => {
            dropped += 1;
            false
        }
        _ => true,
    });
    kerning.kerned.retain(|(l, r, _)| read(l, r));
    kerning.pairs = kerning.kerned.len();
    dropped
}

/// Settle the sidebearings from words, then add the kerning that the moved
/// font still needs, trimmed to the pairs that words hold, as one batch.
/// `extra` holds the person's own words with their counts.
pub fn even_words(
    font: &Font,
    m: &KernModel,
    tightness: Option<f64>,
    extra: &[(String, u32)],
) -> Result<WordFit> {
    let pairs = word_pairs(font, extra)?;
    let fit = even_sidebearings(font, m, tightness, &pairs)?;
    let mut spaced = font.clone();
    for op in &fit.ops {
        apply(&mut spaced, op)?;
    }
    // The kerning run on the moved sidebearings, trimmed to words as this run
    // is. It also makes kerning follow the shapes from now on.
    let run = crate::model::AutoKerning::new(tightness, true, extra);
    let ran = crate::auto_kerning::auto_kern_run(m, &spaced, &run)?;
    let (kerning, dropped) = (ran.kerning, ran.dropped);
    let mut ops = fit.ops;
    ops.extend(kerning.ops.iter().cloned());
    Ok(WordFit {
        ops,
        mean_shift: fit.mean_shift,
        sidebearings: fit.sidebearings,
        words: pairs.words,
        lists: pairs.lists,
        kerning,
        dropped,
    })
}

/// Count the words of a text, for `--words-file`. A word is a run of letters,
/// separated from anything else, with its case kept.
pub fn count_words(text: &str) -> Vec<(String, u32)> {
    let mut counts: BTreeMap<String, u32> = BTreeMap::new();
    for word in text.split(|c: char| !(c.is_alphabetic() || c == '\'' || c == '\u{2019}')) {
        let word = word.trim_matches(|c: char| !c.is_alphabetic());
        if !word.is_empty() {
            *counts.entry(word.to_owned()).or_insert(0) += 1;
        }
    }
    counts.into_iter().collect()
}

// Why not the CLI or the UI: a reply shows the new sidebearings, not the shape of the solve:
// stems held, moves bounded, a capital kept inside its advance under word weights set by hand.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::model::Metrics;
    use crate::template;

    fn latin() -> Font {
        let t = template::builtin("latin-basic").unwrap();
        let mut font =
            Font::from_template("Test", "Regular", Metrics::default(), Some(&t)).unwrap();
        let op = crate::ops::derive_all_op(&font).unwrap();
        apply(&mut font, &op).unwrap();
        // The remaining placeholder is `space`; give it a drawn neighbour too.
        font
    }

    #[test]
    fn a_capital_is_never_spaced_to_overhang_its_advance() {
        // These words are nothing but T before o. The pair asks for the right
        // side of T to move in by far more than the sidebearing of T, and
        // without the limit the pass would put the bar of T past its advance.
        // Its right side moves in no further than the width of a serif past
        // the edge.
        let font = latin();
        let mut weight = HashMap::new();
        weight.insert(("T".to_owned(), "o".to_owned()), 1000.0);
        weight.insert(("o".to_owned(), "T".to_owned()), 1000.0);
        let pairs = WordPairs {
            weight,
            words: 2,
            lists: Vec::new(),
        };
        let fit = even_sidebearings(&font, &KernModel::default(), None, &pairs).unwrap();
        let allowance = crate::overhang::overhang_allowance(&font);
        let t = fit.sidebearings.iter().find(|(n, _, _)| n == "T");
        let (_, _, right) = t.unwrap();
        assert!(
            *right >= -allowance - 0.5,
            "T's right sidebearing {right} passes the allowance {allowance}"
        );
        // The pair still asks for the move that the limit refused: T moved in
        // as far as the limit allows, not nowhere.
        let before = font.glyph("T").unwrap().sidebearings().unwrap().unwrap().1;
        assert!(
            *right < before,
            "T's right side {right} should have moved in from {before}"
        );
    }

    #[test]
    fn stems_stay_and_moves_are_bounded() {
        let font = latin();
        let fit = even_words(&font, &KernModel::default(), None, &[]).unwrap();
        assert!(fit.words > 500, "{}", fit.words);
        assert_eq!(fit.lists, vec!["en".to_owned()]);
        assert!(
            fit.sidebearings
                .iter()
                .all(|(n, _, _)| n != "n" && n != "H")
        );
        for (name, left, right) in &fit.sidebearings {
            let g = font.glyph(name).unwrap();
            let b = outline(g).unwrap().bounding_box();
            let pen = font.pen_of(g).width;
            assert!((left - b.x0).abs() <= MOST_SHIFT * pen + 0.5, "{name} left");
            assert!(
                (right - (g.advance - b.x1)).abs() <= MOST_SHIFT * pen + 0.5,
                "{name} right"
            );
        }
        assert!(fit.dropped > 100, "{} dropped", fit.dropped);
    }

    #[test]
    fn a_font_with_no_list_is_refused_with_the_way_out() {
        let t = template::builtin("thai-basic").unwrap();
        let font = Font::from_template("Test", "Regular", Metrics::default(), Some(&t)).unwrap();
        let e = even_words(&font, &KernModel::default(), None, &[]).unwrap_err();
        assert!(e.message.contains("no word list"), "{e:?}");
        assert!(
            e.hint
                .as_deref()
                .is_some_and(|h| h.contains("--words-file"))
        );
    }

    #[test]
    fn counting_words_keeps_case_and_drops_punctuation() {
        let counts = count_words("To be, or not to be: that's it. To!");
        let get = |w: &str| counts.iter().find(|(x, _)| x == w).map(|(_, c)| *c);
        assert_eq!(get("To"), Some(2));
        assert_eq!(get("to"), Some(1));
        assert_eq!(get("that's"), Some(1));
        assert_eq!(get("be"), Some(2));
    }
}
