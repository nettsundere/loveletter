//! A test that judges kerning on text, and compares it with the font left unkerned.
//!
//! A kern table lists one pair at a time, but a pair matters as often as
//! it occurs in text: `th` thousands of times a page, `Qj` never. So the judge
//! weights every gap between two glyphs by how often it occurs in the script's
//! text. Then it measures, gap by gap, how far a kerning is from the font's own.
//! It measures the same distance for no kerning at all. The result that counts
//! is the fraction of that error that a kerning removes. 0 is no
//! better than leaving the font unkerned, 100 is the designer's own table,
//! and below 0 the kerning does harm.
//!
//! The text comes from the font crate's single source of text pairs (`text_pairs`).
//! The Kerning Check ranks by the same pairs, so the judge and the Check cannot drift
//! apart. The text is the script's word list, with the punctuation of its prose
//! beside the words, at the rates counted in the list's own sources.
//!
//! The judge scores three settings separately, because a face is used in all three
//! ways and they contain different pairs:
//! - the words as the list writes them (prose: nearly all lowercase);
//! - every word capitalised (titles);
//! - every word in capitals (headings).
//!
//! The fidelity test and its lab example share this module; each uses a part of it.

use std::collections::BTreeMap;

use loveletter_font::{Font, Reading, kern_value, text_pairs};
use serde::{Deserialize, Serialize};

/// The settings in which a text is judged, in the order that every `[_; 3]` here
/// uses, and the reading that sets the text in each.
pub const SETTINGS: [&str; 3] = ["as written", "Title Case", "ALL CAPS"];
pub const READINGS: [Reading; 3] = [Reading::AS_WRITTEN, Reading::TITLE_CASE, Reading::CAPITALS];

/// The scripts with a word list, as `script_of_glyph` names them.
pub const SCRIPTS: [&str; 2] = ["latin", "cyrillic"];

/// The kinds of pair that a kerning voice distinguishes, in the order that every
/// `[_; 5]` here uses.
pub const KINDS: [&str; 5] = [
    "capitals",
    "capital then lowercase",
    "lowercase",
    "lowercase then capital",
    "letter and mark",
];

/// The index in [`KINDS`] of the kind of a gap between two characters.
pub fn kind_of(left: char, right: char) -> usize {
    if !left.is_alphabetic() || !right.is_alphabetic() {
        return 4;
    }
    match (left.is_uppercase(), right.is_uppercase()) {
        (true, true) => 0,
        (true, false) => 1,
        (false, false) => 2,
        (false, true) => 3,
    }
}

/// One gap that occurs in text, in one font.
#[derive(Debug, Clone)]
pub struct Gap {
    pub left: String,
    pub right: String,
    /// The two characters, for a report.
    pub text: String,
    /// Index into [`KINDS`].
    pub kind: usize,
    /// The gap's fraction of all gaps in each setting. In each setting, the fractions
    /// sum to 1 over the gaps that the font can set.
    pub weight: [f64; 3],
    /// The font's own kern for the gap, in thousandths of the em.
    pub theirs: f64,
}

/// The character that a glyph stands for: its own, else the first letter of the
/// ligature that it is. A glyph with neither gets a full stop, so its
/// gaps count as gaps next to a mark.
fn shown(font: &Font, name: &str) -> char {
    let Some(glyph) = font.glyphs.get(name) else {
        return '.';
    };
    glyph
        .unicodes
        .first()
        .copied()
        .or_else(|| {
            glyph
                .ligature_of
                .iter()
                .filter_map(|part| font.glyphs.get(part)?.unicodes.first().copied())
                .next()
        })
        .unwrap_or('.')
}

/// The gaps in the script's text that `font` can set, with the font's
/// own kern for each. Empty for a script without a list, or for a font without
/// its letters.
pub fn gaps(font: &Font, script: &str) -> Vec<Gap> {
    let per_mille = 1000.0 / f64::from(font.metrics.upm);
    let mut weights: BTreeMap<(String, String), [f64; 3]> = BTreeMap::new();
    for (setting, reading) in READINGS.iter().enumerate() {
        let Some(text) = text_pairs(font, reading)
            .into_iter()
            .find(|t| t.script == script)
        else {
            continue;
        };
        for (pair, share) in text.share {
            weights.entry(pair).or_default()[setting] = share;
        }
    }
    weights
        .into_iter()
        .map(|((left, right), weight)| {
            let (l, r) = (shown(font, &left), shown(font, &right));
            Gap {
                text: format!("{l}{r}"),
                kind: kind_of(l, r),
                weight,
                theirs: kern_value(font, &left, &right) * per_mille,
                left,
                right,
            }
        })
        .collect()
}

/// The judgement of one font's text in one script. It holds the mean distance per
/// gap from the font's own kerning, in thousandths of the em, both unkerned and with
/// the measured kerning.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TextJudgement {
    pub script: String,
    /// The number of gaps in the script's text that the font kerns itself.
    pub kerned_gaps: usize,
    /// Per setting ([`SETTINGS`]): `[unkerned, ours]`.
    pub error: [[f64; 2]; 3],
    /// Per kind of pair ([`KINDS`]), the three settings in equal parts:
    /// `[unkerned, ours]`.
    pub kinds: [[f64; 2]; 5],
}

impl TextJudgement {
    /// The fraction of the unkerned text's error that the kerning removes in a
    /// setting, in percent. Below 0, the kerning does harm.
    pub fn removed(&self, setting: usize) -> f64 {
        let [unkerned, ours] = self.error[setting];
        if unkerned > 0.0 {
            100.0 * (1.0 - ours / unkerned)
        } else {
            0.0
        }
    }

    /// [`Self::removed`] over the three settings in equal parts.
    pub fn removed_overall(&self) -> f64 {
        (0..3).map(|s| self.removed(s)).sum::<f64>() / 3.0
    }
}

/// A font kerns enough of a script's text to be judged on it under two conditions.
/// It kerns at least this many of the text's gaps. And its unkerned text is at least
/// this far, per gap, from its own kerning (thousandths of the em). Below that, the
/// "error removed" is a ratio of two numbers near zero.
pub const JUDGED_FROM_GAPS: usize = 30;
pub const JUDGED_FROM_ERROR: f64 = 0.1;

/// Judge `ours` (a kern per gap, in thousandths of the em, in the order of
/// `gaps`). `None` when the font kerns too little of the script to judge.
pub fn judge(script: &str, gaps: &[Gap], ours: &[f64]) -> Option<TextJudgement> {
    let kerned_gaps = gaps.iter().filter(|g| g.theirs != 0.0).count();
    let mut error = [[0.0f64; 2]; 3];
    let mut kinds = [[0.0f64; 2]; 5];
    for (gap, ours) in gaps.iter().zip(ours) {
        for (error, w) in error.iter_mut().zip(gap.weight) {
            error[0] += w * gap.theirs.abs();
            error[1] += w * (ours - gap.theirs).abs();
            kinds[gap.kind][0] += w * gap.theirs.abs() / 3.0;
            kinds[gap.kind][1] += w * (ours - gap.theirs).abs() / 3.0;
        }
    }
    if kerned_gaps < JUDGED_FROM_GAPS || error.iter().any(|e| e[0] < JUDGED_FROM_ERROR) {
        return None;
    }
    let round = |v: f64| (v * 1000.0).round() / 1000.0;
    Some(TextJudgement {
        script: script.to_owned(),
        kerned_gaps,
        error: error.map(|e| e.map(round)),
        kinds: kinds.map(|e| e.map(round)),
    })
}

/// The middle value; 0 for an empty slice.
pub fn median(values: &mut [f64]) -> f64 {
    values.sort_by(f64::total_cmp);
    values.get(values.len() / 2).copied().unwrap_or(0.0)
}

/// Text made of numbers, as running prose sets them, gap by gap. Each
/// pair of neighbouring characters comes with its fraction of the text's gaps (the
/// fractions sum to 1). Figures are not in the word lists, so this function models
/// their text instead. It uses these parts, each as this fraction of all numbers:
///
/// - years, 30 %: 1800 to 2026, each weighted by `exp(-(2026 - y) / 40)`,
///   since books mention a year less often the longer ago it was (Michel et al.,
///   "Quantitative Analysis of Culture Using Millions of Digitized Books",
///   Science 2011: the mentions of a year fall off over a few decades);
/// - page and section numbers, 20 %: 1 to 999 weighted by `1 / n`, which
///   gives Newcomb's and Benford's law of leading digits (Benford 1938);
/// - dates, 15 %: half `12.05.1990` (day and month written with two
///   digits), half `5/12/1990`; days and months evenly spread, years as above;
/// - times, 10 %: `9:45`, `14:05`, hours and minutes evenly spread;
/// - prices, 10 %: a whole part by Benford's law up to 999, then two
///   digits of cents, half after a full stop and half after a comma;
/// - counts and measures, 15 %: 1 to 99 999 by Benford's law, half with a
///   comma between thousands, and a third with one decimal after a full
///   stop.
///
/// A comma follows 8 in 100 numbers, and a full stop follows 5 in 100. These are
/// the rates after a word in the English lists' own sources. Currency
/// signs and the per cent sign are symbols, which the measured kerning never
/// kerns, so they are left out.
pub fn numbers_text() -> BTreeMap<(char, char), f64> {
    fn add(text: &str, weight: f64, gaps: &mut BTreeMap<(char, char), f64>) {
        let chars: Vec<char> = text.chars().collect();
        for pair in chars.windows(2) {
            *gaps.entry((pair[0], pair[1])).or_default() += weight;
        }
        // The punctuation mark that may follow the number, and the gap that it makes.
        if let Some(last) = chars.last() {
            *gaps.entry((*last, ',')).or_default() += 0.08 * weight;
            *gaps.entry((*last, '.')).or_default() += 0.05 * weight;
        }
    }
    let years: Vec<(u32, f64)> = (1800..=2026)
        .map(|y| (y, (-(2026.0 - f64::from(y)) / 40.0).exp()))
        .collect();
    let year_total: f64 = years.iter().map(|(_, w)| w).sum();
    let benford = |most: u32| -> Vec<(u32, f64)> {
        let total: f64 = (1..=most).map(|n| 1.0 / f64::from(n)).sum();
        (1..=most)
            .map(|n| (n, 1.0 / f64::from(n) / total))
            .collect()
    };
    let mut gaps: BTreeMap<(char, char), f64> = BTreeMap::new();
    for (y, w) in &years {
        add(&y.to_string(), 0.30 * w / year_total, &mut gaps);
    }
    for (n, w) in benford(999) {
        add(&n.to_string(), 0.20 * w, &mut gaps);
    }
    let day_month = 1.0 / (31.0 * 12.0);
    for (y, w) in &years {
        let w = 0.15 * day_month * w / year_total;
        for day in 1..=31 {
            for month in 1..=12 {
                add(&format!("{day:02}.{month:02}.{y}"), 0.5 * w, &mut gaps);
                add(&format!("{month}/{day}/{y}"), 0.5 * w, &mut gaps);
            }
        }
    }
    for hour in 0..24 {
        for minute in 0..60 {
            add(&format!("{hour}:{minute:02}"), 0.10 / 1440.0, &mut gaps);
        }
    }
    for (n, w) in benford(999) {
        for cents in 0..100 {
            let w = 0.10 * w / 100.0;
            add(&format!("{n}.{cents:02}"), 0.5 * w, &mut gaps);
            add(&format!("{n},{cents:02}"), 0.5 * w, &mut gaps);
        }
    }
    for (n, w) in benford(99_999) {
        let plain = n.to_string();
        let grouped = if n >= 1000 {
            format!("{},{:03}", n / 1000, n % 1000)
        } else {
            plain.clone()
        };
        let w = 0.15 * w;
        for (text, share) in [(&plain, 0.5), (&grouped, 0.5)] {
            add(text, share * 2.0 / 3.0 * w, &mut gaps);
            add(&format!("{text}.5"), share / 3.0 * w, &mut gaps);
        }
    }
    let total: f64 = gaps.values().sum();
    for weight in gaps.values_mut() {
        *weight /= total;
    }
    gaps
}
