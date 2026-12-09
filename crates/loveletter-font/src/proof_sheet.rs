//! What a full proof sets: the text that a person reads to find what is
//! wrong with a font. The text is chosen from the characters that the font
//! itself draws, so nobody has to hunt pair by pair. For each script that the
//! font covers, the proof sets these items:
//! - every pair of its lowercase letters (in a joined font, every join);
//! - every capital before every lowercase letter;
//! - its other letters in context;
//! - its punctuation between words.
//!
//! A Han font gets its most frequent characters and the pairs that most often
//! stand together. Any other script gets every letter that the font draws
//! (a sample, when there are very many).
//!
//! Only the text lives here. `loveletter-render` sets it into pages, keeps
//! the last proof and shows what changed since.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

use crate::model::Font;
use crate::score::script_of_char;

/// One section of the proof: what it shows, for which script, and its
/// items in rows, as the page lays them out. Pairs get one row per first
/// letter, so a person reads `a?` along a row and `?a` down a column.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProofSection {
    /// `pairs`, `capitals`, `letters`, `punctuation`, `frequent`.
    pub kind: &'static str,
    /// The script, as `score::script_of_char` names it: `latin`, `han`.
    pub script: &'static str,
    pub rows: Vec<Vec<String>>,
}

impl ProofSection {
    /// The name that pages and replies use: `latin-pairs`.
    pub fn name(&self) -> String {
        format!("{}-{}", self.script, self.kind)
    }

    /// Every item, row after row.
    pub fn items(&self) -> impl Iterator<Item = &String> {
        self.rows.iter().flatten()
    }
}

/// A script written in two cases: its basic lowercase and capital
/// letters, and the lowercase letters that its context words are made of.
struct Cased {
    script: &'static str,
    lower: &'static [(char, char)],
    upper: &'static [(char, char)],
    /// Two letters that a word of context is spelt with (`n`, `o`).
    context: (char, char),
}

const CASED: [Cased; 3] = [
    Cased {
        script: "latin",
        lower: &[('a', 'z')],
        upper: &[('A', 'Z')],
        context: ('n', 'o'),
    },
    Cased {
        script: "cyrillic",
        lower: &[('а', 'я'), ('ё', 'ё')],
        upper: &[('А', 'Я'), ('Ё', 'Ё')],
        context: ('н', 'о'),
    },
    Cased {
        script: "greek",
        lower: &[('α', 'ω')],
        upper: &[('Α', 'Ρ'), ('Σ', 'Ω')],
        context: ('ν', 'ο'),
    },
];

/// Letters that join in Arabic: every pair is a join that a reader sees.
const ARABIC_LETTERS: (char, char) = ('\u{621}', '\u{64A}');

/// Punctuation after a word (`non, non`).
const AFTER_WORD: &[char] = &['.', ',', ';', ':', '!', '?', '…'];
/// Punctuation around a word, as pairs (`(non)`, `«non»`).
const AROUND_WORD: &[(char, char)] = &[
    ('(', ')'),
    ('[', ']'),
    ('{', '}'),
    ('“', '”'),
    ('‘', '’'),
    ('„', '“'),
    ('«', '»'),
    ('‹', '›'),
    ('"', '"'),
    ('\'', '\''),
    ('¿', '?'),
    ('¡', '!'),
];
/// Punctuation inside a word or between two (`non-non`).
const INSIDE_WORD: &[char] = &['-', '–', '—', '/', '&', '·', '’', '@'];

/// How many items a row of letters, characters or punctuation holds.
const ROW: usize = 16;
/// How many Han characters, and Han pairs, the frequency sample sets.
const HAN_SAMPLE: usize = 300;
const HAN_PAIRS: usize = 120;
/// The largest number of letters that the proof sets for a script with very
/// many (Hangul syllables): an even sample across them.
const LETTERS_SAMPLE: usize = 400;

/// The proof of `font`: its sections, script by script, in the order that
/// the scripts first appear in Unicode. Each section is there only when the
/// font draws what it needs. An empty font has none.
pub fn proof_sections(font: &Font) -> Vec<ProofSection> {
    let has: BTreeSet<char> = font
        .glyphs
        .values()
        .flat_map(|g| g.unicodes.iter().copied())
        .collect();
    let mut sections = Vec::new();
    let mut paired: BTreeSet<char> = BTreeSet::new();
    for cased in &CASED {
        let lower = drawn(&has, cased.lower);
        let upper = drawn(&has, cased.upper);
        paired.extend(lower.iter().chain(&upper));
        if lower.is_empty() && upper.is_empty() {
            continue;
        }
        if !lower.is_empty() {
            sections.push(ProofSection {
                kind: "pairs",
                script: cased.script,
                rows: pairs(&lower, &lower),
            });
        }
        if !upper.is_empty() && !lower.is_empty() {
            sections.push(ProofSection {
                kind: "capitals",
                script: cased.script,
                rows: pairs(&upper, &lower),
            });
        }
        let context = [cased.context.0, cased.context.1]
            .iter()
            .all(|c| has.contains(c))
            .then_some(cased.context);
        let others: Vec<char> = has
            .iter()
            .copied()
            .filter(|c| {
                script_of_char(*c) == Some(cased.script) && c.is_alphabetic() && !paired.contains(c)
            })
            .collect();
        if !others.is_empty() {
            let items = sample(&others, LETTERS_SAMPLE)
                .into_iter()
                .map(|c| match context {
                    Some((n, _)) => format!("{n}{c}{n}"),
                    None => c.to_string(),
                })
                .collect();
            sections.push(ProofSection {
                kind: "letters",
                script: cased.script,
                rows: rows_of(items, ROW),
            });
        }
        if let Some((n, o)) = context {
            let items = punctuation(&has, &format!("{n}{o}{n}"));
            if !items.is_empty() {
                sections.push(ProofSection {
                    kind: "punctuation",
                    script: cased.script,
                    rows: rows_of(items, 8),
                });
            }
        }
    }
    let arabic = drawn(&has, &[ARABIC_LETTERS]);
    paired.extend(&arabic);
    if !arabic.is_empty() {
        sections.push(ProofSection {
            kind: "pairs",
            script: "arabic",
            rows: pairs(&arabic, &arabic),
        });
    }
    let han: Vec<char> = has
        .iter()
        .copied()
        .filter(|c| script_of_char(*c) == Some("han"))
        .collect();
    if !han.is_empty() {
        sections.extend(han_sections(&has, &han));
    }
    // Every other script that the font draws: its letters, one by one.
    let mut by_script: BTreeMap<&'static str, Vec<char>> = BTreeMap::new();
    for c in &has {
        let Some(script) = script_of_char(*c) else {
            continue;
        };
        if script == "han" || paired.contains(c) || CASED.iter().any(|k| k.script == script) {
            continue;
        }
        by_script.entry(script).or_default().push(*c);
    }
    let mut others: Vec<(&'static str, Vec<char>)> = by_script.into_iter().collect();
    others.sort_by_key(|(_, chars)| chars.first().copied());
    for (script, chars) in others {
        let items = sample(&chars, LETTERS_SAMPLE)
            .into_iter()
            .map(String::from)
            .collect();
        sections.push(ProofSection {
            kind: "letters",
            script,
            rows: rows_of(items, ROW),
        });
    }
    sections
}

/// The characters of `ranges` that the font draws, in order.
fn drawn(has: &BTreeSet<char>, ranges: &[(char, char)]) -> Vec<char> {
    ranges
        .iter()
        .flat_map(|(a, b)| *a..=*b)
        .filter(|c| has.contains(c))
        .collect()
}

/// Every `left` before every `right`, one row per left letter.
fn pairs(left: &[char], right: &[char]) -> Vec<Vec<String>> {
    left.iter()
        .map(|l| right.iter().map(|r| format!("{l}{r}")).collect())
        .collect()
}

fn rows_of(items: Vec<String>, per_row: usize) -> Vec<Vec<String>> {
    items.chunks(per_row).map(<[String]>::to_vec).collect()
}

/// At most `n` of `chars`, evenly spread, keeping the first and the order.
fn sample(chars: &[char], n: usize) -> Vec<char> {
    if chars.len() <= n {
        return chars.to_vec();
    }
    (0..n).map(|i| chars[i * chars.len() / n]).collect()
}

/// The punctuation that the font draws, each in its place in a line: after
/// a word, around one, or between two.
fn punctuation(has: &BTreeSet<char>, word: &str) -> Vec<String> {
    let mut items = Vec::new();
    for p in AFTER_WORD.iter().filter(|p| has.contains(p)) {
        items.push(format!("{word}{p} {word}"));
    }
    for (open, close) in AROUND_WORD
        .iter()
        .filter(|(o, c)| has.contains(o) && has.contains(c))
    {
        items.push(format!("{open}{word}{close}"));
    }
    for p in INSIDE_WORD.iter().filter(|p| has.contains(p)) {
        items.push(format!("{word}{p}{word}"));
    }
    items
}

/// A Han font's proof: its most frequent characters first, and the pairs
/// that most often stand together on a line (punctuation among them). The
/// counts that ship with the crate give both.
fn han_sections(has: &BTreeSet<char>, han: &[char]) -> Vec<ProofSection> {
    let mut counts: BTreeMap<char, u64> = BTreeMap::new();
    let list = crate::words::frequent("han");
    for (pair, n) in list.map(|l| l.entries.as_slice()).unwrap_or_default() {
        for c in pair.chars() {
            *counts.entry(c).or_default() += u64::from(*n);
        }
    }
    let mut ranked = han.to_vec();
    ranked.sort_by_key(|c| (std::cmp::Reverse(counts.get(c).copied().unwrap_or(0)), *c));
    ranked.truncate(HAN_SAMPLE);
    let mut sections = vec![ProofSection {
        kind: "frequent",
        script: "han",
        rows: rows_of(ranked.into_iter().map(String::from).collect(), 20),
    }];
    let pairs: Vec<String> = list
        .map(|l| l.entries.as_slice())
        .unwrap_or_default()
        .iter()
        .filter(|(pair, _)| pair.chars().all(|c| has.contains(&c)))
        .filter(|(pair, _)| pair.chars().any(|c| script_of_char(c) == Some("han")))
        .take(HAN_PAIRS)
        .map(|(pair, _)| pair.clone())
        .collect();
    if !pairs.is_empty() {
        sections.push(ProofSection {
            kind: "pairs",
            script: "han",
            rows: rows_of(pairs, 12),
        });
    }
    sections
}

// Why not the CLI or the UI: `font proof` replies with pages and the items that changed, not
// with every item that it chose, so the choice for Greek and Arabic is checked here.
#[cfg(test)]
mod tests {
    use super::*;

    fn font_with(chars: &str) -> Font {
        let mut font = Font::new("T", "Regular", crate::model::Metrics::default());
        for c in chars.chars() {
            let name = format!("uni{:04X}", u32::from(c));
            let g = crate::model::Glyph::new(&name, vec![c], 500.0);
            font.glyphs.insert(name, g);
        }
        font
    }

    #[test]
    fn a_cased_script_gets_pairs_capitals_and_punctuation_in_words() {
        let font = font_with("abnoAB.,()-é");
        let sections = proof_sections(&font);
        let names: Vec<String> = sections.iter().map(ProofSection::name).collect();
        assert_eq!(
            names,
            [
                "latin-pairs",
                "latin-capitals",
                "latin-letters",
                "latin-punctuation"
            ]
        );
        assert_eq!(sections[0].rows.len(), 4);
        assert_eq!(sections[0].rows[0][1], "ab");
        assert_eq!(sections[1].rows[0][0], "Aa");
        assert_eq!(sections[2].rows[0], ["nén"]);
        assert!(sections[3].items().any(|i| i == "non. non"));
        assert!(sections[3].items().any(|i| i == "(non)"));
    }

    #[test]
    fn greek_and_arabic_get_their_own_pairs() {
        let font = font_with("αβΑ\u{628}\u{62A}");
        let names: Vec<String> = proof_sections(&font)
            .iter()
            .map(ProofSection::name)
            .collect();
        assert_eq!(names, ["greek-pairs", "greek-capitals", "arabic-pairs"]);
    }
}
