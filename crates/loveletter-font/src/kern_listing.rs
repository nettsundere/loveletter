//! The kerning pairs of a font as `kern list` lists them, and the search
//! that narrows them (`kern list --search`, and the apps' Kerning Pairs
//! sheet). One rule serves the CLI and the three apps, so a search finds the
//! same pairs everywhere.

use std::collections::{BTreeMap, BTreeSet};

use crate::Font;

/// One pair as `kern list` lists it: left and right (upper and lower in a
/// column), its value, and whether it was set by hand. A line pair set by
/// hand also says who set it and whether the voice learns from it, as `kern
/// marks` lists it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Pair {
    pub first: String,
    pub second: String,
    pub value: f64,
    pub by_hand: bool,
    /// Who set it by hand; `None` for a pair that the measure kerned.
    pub actor: Option<String>,
    /// The person who marked an agent's pair good.
    pub taught_by: Option<String>,
    /// Whether the voice learns from it.
    pub teaches: bool,
}

impl Pair {
    /// Whether `kern mark good` would change the pair: it does not teach
    /// the voice yet. The measure's pair is then kept at its value by hand,
    /// and an agent's pair teaches.
    pub fn can_mark_good(&self) -> bool {
        !self.teaches
    }

    /// Whether `kern mark clear` would change the pair: it is an agent's
    /// pair that a person marked good.
    pub fn can_clear_mark(&self) -> bool {
        self.taught_by.is_some()
    }
}

/// Every pair of the font, in the order that `kern list` lists them: the
/// line's pairs, or the column's with `vertical`.
pub fn pairs(font: &Font, vertical: bool) -> Vec<Pair> {
    let kerning = if vertical {
        &font.vertical_kerning
    } else {
        &font.kerning
    };
    // Only the line's pairs carry marks: the voice is the line's.
    let marks: BTreeMap<(String, String), crate::kern_marks::MarkedKern> = if vertical {
        BTreeMap::new()
    } else {
        crate::kern_marks::kern_marks(font)
            .marks
            .into_iter()
            .map(|m| ((m.left.clone(), m.right.clone()), m))
            .collect()
    };
    kerning
        .iter()
        .flat_map(|(first, row)| {
            let marks = &marks;
            row.iter().map(move |(second, value)| {
                let mark = marks.get(&(first.clone(), second.clone()));
                Pair {
                    first: first.clone(),
                    second: second.clone(),
                    value: *value,
                    by_hand: if vertical {
                        font.vertically_kerned_by_hand(first, second)
                    } else {
                        font.kerned_by_hand(first, second)
                    },
                    actor: mark.map(|m| m.actor.clone()),
                    taught_by: mark.and_then(|m| m.taught_by.clone()),
                    // A column pair teaches no voice, and is never offered a mark.
                    teaches: vertical || mark.is_some_and(|m| m.teaches),
                }
            })
        })
        .collect()
}

/// The glyphs that draw each character, so that a search can name a
/// letter by its character as well as by its glyph's name.
pub fn glyphs_by_character(font: &Font) -> BTreeMap<char, BTreeSet<String>> {
    let mut by_character: BTreeMap<char, BTreeSet<String>> = BTreeMap::new();
    for (name, glyph) in &font.glyphs {
        for c in &glyph.unicodes {
            by_character.entry(*c).or_default().insert(name.clone());
        }
    }
    by_character
}

/// The pairs that a search finds.
///
/// - No words: every pair.
/// - One word: the pairs that the word's glyph is in, on either side.
/// - Two words: the pairs of the first glyph, then the second.
///
/// A word names a glyph by its name or by its character. A single word
/// that names no glyph is read as its characters, so `AV` finds the pair
/// `A V`. `by_hand_only` keeps the pairs set by hand.
pub fn matching<'a>(
    pairs: &'a [Pair],
    by_character: &BTreeMap<char, BTreeSet<String>>,
    search: &str,
    by_hand_only: bool,
) -> Vec<&'a Pair> {
    let names = |word: &str| -> BTreeSet<String> {
        let mut names = BTreeSet::from([word.to_owned()]);
        let mut chars = word.chars();
        if let (Some(c), None) = (chars.next(), chars.next())
            && let Some(glyphs) = by_character.get(&c)
        {
            names.extend(glyphs.iter().cloned());
        }
        names
    };
    let known = |word: &str| pairs.iter().any(|p| p.first == word || p.second == word);
    let mut words: Vec<String> = search.split_whitespace().map(str::to_owned).collect();
    if let [word] = words.as_slice()
        && word.chars().count() == 2
        && !known(word)
    {
        words = word.chars().map(String::from).collect();
    }
    let sides: Vec<BTreeSet<String>> = words.iter().map(|w| names(w)).collect();
    pairs
        .iter()
        .filter(|p| !by_hand_only || p.by_hand)
        .filter(|p| match sides.as_slice() {
            [] => true,
            [one] => one.contains(&p.first) || one.contains(&p.second),
            [first, second, ..] => first.contains(&p.first) && second.contains(&p.second),
        })
        .collect()
}
