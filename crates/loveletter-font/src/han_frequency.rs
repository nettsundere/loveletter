//! How much of the Han text that people read a font can set. The report
//! counts the characters that the font draws among the 500, 1000 and 2500
//! most frequent, and in each level of the 通用规范汉字表. It also names the
//! most frequent characters that the font lacks. The facts come with the
//! crate ([`crate::unihan`]), or from a person's own list (one character per
//! line, most frequent first), which then replaces them. `font score` and
//! `prompt` report this in one line, and `font coverage` lists the missing
//! characters band by band.
//!
//! A font that draws the traditional forms is scored on them. Each character
//! of the order counts as drawn when the font draws one of its traditional
//! forms (后: 后 or 後), and a missing character is named by its traditional
//! form.
//!
//! The lists follow what the font writes:
//!
//! - A font that draws kana (or targets them) is Japanese. It is scored on
//!   the kana of the kana template, the 2,136 常用漢字 and the 人名用漢字, not
//!   on Chinese frequency.
//! - A font that draws Hangul (or targets it) is Korean. It is scored on the
//!   2,350 syllables of KS X 1001, on all 11,172, and, when it also writes
//!   Han, on the 1,800 교육용 기초 한자.
//! - Any other font that targets Han or draws an ideograph is Chinese.
//!
//! Unihan has no Japanese or Korean frequency, so those kanji and hanja are
//! ordered with the fewest strokes first. A person's own list, saved with the
//! font (`font coverage --save-frequency`), can replace any of them.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::model::Font;
use crate::unihan::{self, HanFacts};
use crate::{Error, ErrorCode, Result};

/// The frequency bands that the report of the built-in order uses, and the
/// bands that a person's own list is cut into. Each band is shorter than the
/// list, and the whole list is the last band.
pub const BANDS: [usize; 3] = [500, 1000, 2500];
const OWN_BANDS: [usize; 4] = [500, 1000, 2500, 3500];

/// How many of the most frequent missing characters the line names.
pub const NAMED_MISSING: usize = 10;

/// A frequency list that a person brought: its characters, most frequent first.
#[derive(Debug, Clone, PartialEq)]
pub struct FrequencyList {
    /// The file it was read from, as given.
    pub file: String,
    pub characters: Vec<char>,
    /// Lines that repeated an earlier character (the first position counts).
    pub repeated: usize,
}

/// Read a frequency list: one character per line, most frequent first. A line
/// may contain more after a tab or a space (a count, a reading), and that part
/// is ignored. `U+7684` stands for its character. Blank lines and lines that
/// start with `#` are skipped.
pub fn read_frequency_file(path: &Path) -> Result<FrequencyList> {
    let shown = path.display().to_string();
    let text = std::fs::read_to_string(path).map_err(|e| {
        Error::new(
            ErrorCode::NotFound,
            format!("cannot read the frequency list {shown}: {e}"),
        )
        .with_detail("file", shown.as_str())
        .with_hint(
            "Pass a UTF-8 text file with one character per line, most frequent first \
             (a count may follow after a tab), or leave --frequency-file out to use the \
             built-in order.",
        )
    })?;
    parse_frequency_list(&shown, &text)
}

/// [`read_frequency_file`] on text already read.
pub fn parse_frequency_list(file: &str, text: &str) -> Result<FrequencyList> {
    let mut characters = Vec::new();
    let mut seen = HashSet::new();
    let mut repeated = 0;
    for (i, line) in text.lines().enumerate() {
        let line = line.trim_start_matches('\u{FEFF}').trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let first = line.split(['\t', ' ', ',']).next().unwrap_or(line);
        let ch = match first
            .strip_prefix("U+")
            .or_else(|| first.strip_prefix("u+"))
        {
            Some(hex) => u32::from_str_radix(hex, 16).ok().and_then(char::from_u32),
            None => {
                let mut cs = first.chars();
                match (cs.next(), cs.next()) {
                    (Some(c), None) => Some(c),
                    _ => None,
                }
            }
        };
        let Some(ch) = ch else {
            return Err(Error::new(
                ErrorCode::Validation,
                format!(
                    "line {} of {file} holds `{first}`, not one character",
                    i + 1
                ),
            )
            .with_detail("file", file)
            .with_detail("line", i + 1)
            .with_hint(
                "Put one character per line, most frequent first (`的`, or `U+7684`); a count \
                 or anything else may follow after a tab.",
            ));
        };
        if seen.insert(ch) {
            characters.push(ch);
        } else {
            repeated += 1;
        }
    }
    if characters.is_empty() {
        return Err(
            Error::new(ErrorCode::Validation, format!("{file} lists no characters"))
                .with_detail("file", file)
                .with_hint("Put one character per line, most frequent first."),
        );
    }
    Ok(FrequencyList {
        file: file.to_owned(),
        characters,
        repeated,
    })
}

/// A person's own frequency list, saved with the font. `font score`,
/// `font coverage` and the briefing score the font on it until it is cleared.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SavedFrequencyList {
    /// The name of the file it was read from (`my-list.txt`).
    pub name: String,
    /// Its characters, most frequent first, written one after another.
    pub characters: String,
}

impl SavedFrequencyList {
    /// The list as it is saved: named after its file, without repeats.
    pub fn from_list(list: &FrequencyList) -> SavedFrequencyList {
        let name = Path::new(&list.file)
            .file_name()
            .map_or_else(|| list.file.clone(), |n| n.to_string_lossy().into_owned());
        SavedFrequencyList {
            name,
            characters: list.characters.iter().collect(),
        }
    }

    /// The saved list as a list to score the font on.
    pub fn to_list(&self) -> FrequencyList {
        FrequencyList {
            file: self.name.clone(),
            characters: self.characters.chars().collect(),
            repeated: 0,
        }
    }

    pub fn validate(&self) -> Result<()> {
        let hint = "Save a list with `font coverage --save-frequency <file>`: one character \
                    per line, most frequent first.";
        if self.name.trim().is_empty() {
            return Err(
                Error::new(ErrorCode::Validation, "a saved frequency list needs a name")
                    .with_hint(hint),
            );
        }
        let mut seen = HashSet::new();
        if self.characters.is_empty() {
            return Err(Error::new(
                ErrorCode::Validation,
                format!("the frequency list {} holds no characters", self.name),
            )
            .with_hint(hint));
        }
        for c in self.characters.chars() {
            if c.is_control() || c.is_whitespace() {
                return Err(Error::new(
                    ErrorCode::Validation,
                    format!(
                        "the frequency list {} holds U+{:04X}, which is not a character to draw",
                        self.name,
                        u32::from(c)
                    ),
                )
                .with_hint(hint));
            }
            if !seen.insert(c) {
                return Err(Error::new(
                    ErrorCode::Validation,
                    format!("the frequency list {} names {c} twice", self.name),
                )
                .with_hint(hint));
            }
        }
        Ok(())
    }
}

/// One character that a font lacks, with what the facts record about it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MissingCharacter {
    #[serde(rename = "char")]
    pub ch: char,
    /// `U+7684`.
    pub code_point: String,
    /// The glyph name that it would take (`uni7684`).
    pub glyph: String,
    /// Its position in the order, where 1 is the most frequent.
    pub rank: usize,
    /// Its level in the 通用规范汉字表 (1 to 3), when it is in the table.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strokes: Option<u8>,
    /// The radical that it is filed under, as the ideograph formed from that
    /// radical alone (水 for 氵, 讠 for the simplified speech radical).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radical: Option<char>,
    /// The number of the radical (`85`; `149'` for a simplified radical).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radical_number: Option<String>,
    /// The number of strokes beyond the radical.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub residual_strokes: Option<i8>,
}

/// A radical that the missing characters of a band share, and how many share
/// it. Once drawn, this part serves them all (`font compose`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RadicalShare {
    pub radical: char,
    pub number: String,
    pub missing: usize,
}

/// One band of the order: how many of its characters the font draws.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct FrequencyBand {
    /// `the 500 most frequent`, `通用规范汉字表 level 1 (3500)`, `the first
    /// 500` (of a person's own list).
    pub name: String,
    pub size: usize,
    pub drawn: usize,
    pub missing_count: usize,
    /// The missing characters of the band that no earlier band holds, most
    /// frequent first, up to the limit asked for (`font coverage --limit`;
    /// none in `font score`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub missing: Vec<MissingCharacter>,
    /// The radicals that most of those characters share, most shared first (up to five).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub radicals: Vec<RadicalShare>,
}

/// How much of the Han text that people read the font can set.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct HanFrequency {
    /// `built-in`, or the file of the person's own list.
    pub list: String,
    /// The writing that the built-in lists are chosen for: `Chinese`,
    /// `Japanese` (kana, 常用漢字, 人名用漢字) or `Korean` (Hangul syllables,
    /// 교육용 기초 한자). Absent for a person's own list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    /// Whether the person's list is the one saved with the font.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub saved: bool,
    /// Where the order comes from, and its licence.
    pub source: String,
    /// The forms that the font is scored on: `simplified` or `traditional` (by
    /// the forms that it draws), or `as listed` for the lists of Japan and
    /// Korea and for a person's own list.
    pub form: String,
    pub bands: Vec<FrequencyBand>,
    /// The most frequent characters that the font lacks, most frequent first.
    /// For Japanese and Korean, the kana or syllables come first, then the
    /// kanji or hanja with the fewest strokes first.
    pub most_frequent_missing: Vec<char>,
    /// Lines of the person's list that repeated an earlier character.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub repeated: usize,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

/// Every character that the font draws (a space counts as drawn by being empty).
fn drawn_chars(font: &Font) -> HashSet<char> {
    font.ordered_glyphs()
        .filter(|g| crate::score::drawn(g))
        .flat_map(|g| g.unicodes.iter().copied())
        .collect()
}

/// Whether the font draws the traditional forms: more of the characters that
/// it draws are traditional only than simplified only.
fn draws_traditional(drawn: &HashSet<char>) -> bool {
    let (mut simplified, mut traditional) = (0, 0);
    for f in drawn.iter().filter_map(|c| unihan::facts(*c)) {
        if f.is_simplified() {
            simplified += 1;
        } else if f.is_traditional() {
            traditional += 1;
        }
    }
    traditional > simplified
}

/// One entry of the order, as the font is scored on it: the forms that count
/// as drawing it, and the form that is named when it is missing.
struct Entry {
    shown: char,
    forms: Vec<char>,
    facts: Option<&'static HanFacts>,
    level: Option<u8>,
}

fn entry(c: char, traditional: bool) -> Entry {
    let facts = unihan::facts(c);
    let level = facts.and_then(HanFacts::level);
    match facts.filter(|f| traditional && !f.traditional.is_empty()) {
        Some(f) => {
            let shown = f.traditional.iter().copied().find(|t| *t != c).unwrap_or(c);
            Entry {
                shown,
                forms: f.traditional.clone(),
                facts: unihan::facts(shown),
                level,
            }
        }
        None => Entry {
            shown: c,
            forms: vec![c],
            facts,
            level,
        },
    }
}

fn missing_row(e: &Entry, rank: usize) -> MissingCharacter {
    let f = e.facts;
    MissingCharacter {
        ch: e.shown,
        code_point: format!("U+{:04X}", u32::from(e.shown)),
        glyph: format!("uni{:04X}", u32::from(e.shown)),
        rank,
        level: e.level,
        strokes: f.map(|f| f.strokes).filter(|s| *s > 0),
        radical: f.and_then(|f| unihan::radical_char(&f.radical)),
        radical_number: f.map(|f| f.radical.clone()).filter(|r| !r.is_empty()),
        residual_strokes: f.map(|f| f.residual_strokes),
    }
}

/// The writing that the built-in lists of a font are chosen for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Writing {
    Chinese,
    Japanese,
    Korean,
}

impl Writing {
    pub fn name(self) -> &'static str {
        match self {
            Writing::Chinese => "Chinese",
            Writing::Japanese => "Japanese",
            Writing::Korean => "Korean",
        }
    }
}

/// What the font writes, by the letters that it draws: kana make it Japanese
/// and Hangul makes it Korean, whichever it draws more of. Before it draws
/// any, its target decides, in the order kana, Hangul, Han. Returns `None` for
/// a font that writes none of them.
pub fn writing(font: &Font, scripts: &[String]) -> Option<Writing> {
    let drawn = drawn_chars(font);
    let count = |script: &str| {
        drawn
            .iter()
            .filter(|c| crate::score::script_of_char(**c) == Some(script) && c.is_alphabetic())
            .count()
    };
    let (kana, hangul) = (count("kana"), count("hangul"));
    let targets = |script: &str| scripts.iter().any(|s| s == script);
    if kana > 0 && kana >= hangul {
        Some(Writing::Japanese)
    } else if hangul > 0 {
        Some(Writing::Korean)
    } else if targets("kana") {
        Some(Writing::Japanese)
    } else if targets("hangul") {
        Some(Writing::Korean)
    } else if writes_han(&drawn, scripts) {
        Some(Writing::Chinese)
    } else {
        None
    }
}

/// Whether the font targets Han or draws an ideograph.
fn writes_han(drawn: &HashSet<char>, scripts: &[String]) -> bool {
    scripts.iter().any(|s| s == "han")
        || drawn
            .iter()
            .any(|c| crate::score::script_of_char(*c) == Some("han"))
}

/// Whether the frequency report applies to the font: the font keeps a list of
/// its own, or it writes Chinese, Japanese or Korean (see [`writing`]).
pub fn applies(font: &Font, scripts: &[String]) -> bool {
    font.frequency_list.is_some() || writing(font, scripts).is_some()
}

/// The kana of the kana template: what a Japanese font must draw before its
/// first kanji.
fn template_kana() -> Vec<char> {
    crate::template::template_for_script("kana")
        .and_then(|name| crate::template::builtin(name).ok())
        .map(|t| {
            t.glyphs
                .iter()
                .flat_map(|g| g.unicodes.iter().copied())
                .filter(|c| crate::score::script_of_char(*c) == Some("kana"))
                .collect()
        })
        .unwrap_or_default()
}

/// One entry made of the character alone.
fn plain(c: char) -> Entry {
    Entry {
        shown: c,
        forms: vec![c],
        facts: unihan::facts(c),
        level: None,
    }
}

/// The order and its bands for a writing: each band holds the positions in
/// the order that belong to it.
type Bands = Vec<(String, Vec<usize>)>;

fn chinese(traditional: bool) -> (Vec<Entry>, Bands) {
    let entries: Vec<Entry> = unihan::ranked()
        .iter()
        .map(|c| entry(*c, traditional))
        .collect();
    let mut bands = Vec::new();
    for size in BANDS {
        bands.push((format!("the {size} most frequent"), (0..size).collect()));
    }
    for level in 1..=3u8 {
        let places = (0..entries.len())
            .filter(|i| entries[*i].level == Some(level))
            .collect();
        let size = unihan::LEVEL_SIZES[usize::from(level - 1)];
        bands.push((format!("通用规范汉字表 level {level} ({size})"), places));
    }
    (entries, bands)
}

/// Put `lists` one after another: the result is the order, with each list as a band.
fn in_turn(lists: Vec<(String, Vec<Entry>)>) -> (Vec<Entry>, Bands) {
    let mut entries = Vec::new();
    let mut bands = Vec::new();
    for (name, list) in lists {
        let start = entries.len();
        entries.extend(list);
        bands.push((name, (start..entries.len()).collect()));
    }
    (entries, bands)
}

fn japanese() -> (Vec<Entry>, Bands) {
    // The four 常用漢字 that the list prints apart from their usual encoding
    // (剝 and 剥) count as drawn in either encoding.
    let others: Vec<(char, char)> = unihan::joyo_other_encodings().collect();
    let joyo = unihan::joyo()
        .iter()
        .map(|c| {
            let mut e = plain(*c);
            e.forms
                .extend(others.iter().filter(|(_, f)| f == c).map(|(o, _)| *o));
            e
        })
        .collect();
    in_turn(vec![
        (
            "kana".to_owned(),
            template_kana().into_iter().map(plain).collect(),
        ),
        ("常用漢字".to_owned(), joyo),
        (
            "人名用漢字".to_owned(),
            unihan::jinmeiyo().iter().copied().map(plain).collect(),
        ),
    ])
}

fn korean(hanja: bool) -> (Vec<Entry>, Bands) {
    let common = crate::hangul::common_syllables();
    let in_common: HashSet<char> = common.iter().copied().collect();
    let rest: Vec<Entry> = (u32::from(crate::hangul::FIRST)..=u32::from(crate::hangul::LAST))
        .filter_map(char::from_u32)
        .filter(|c| !in_common.contains(c))
        .map(plain)
        .collect();
    let (mut entries, mut bands) = in_turn(vec![(
        "KS X 1001 syllables".to_owned(),
        common.into_iter().map(plain).collect(),
    )]);
    entries.extend(rest);
    bands.push(("Hangul syllables".to_owned(), (0..entries.len()).collect()));
    if hanja {
        let start = entries.len();
        entries.extend(unihan::korean_education().iter().copied().map(plain));
        bands.push((
            "교육용 기초 한자".to_owned(),
            (start..entries.len()).collect(),
        ));
    }
    (entries, bands)
}

/// The first `n` ideographs that the font lacks, in the order that it is
/// scored on (the list that it keeps, or the built-in lists for what it
/// writes). These are what `font compose --han <n>` composes.
pub fn first_missing_han(font: &Font, n: usize) -> Vec<char> {
    let report = HanFrequency::of(font, None, usize::MAX);
    let mut rows: Vec<&MissingCharacter> = report.bands.iter().flat_map(|b| &b.missing).collect();
    rows.sort_by_key(|m| m.rank);
    rows.dedup_by_key(|m| m.rank);
    rows.into_iter()
        .map(|m| m.ch)
        .filter(|c| crate::score::script_of_char(*c) == Some("han"))
        .take(n)
        .collect()
}

/// Each character's place among the most frequent, 1 for the most frequent:
/// in the person's own list when the font keeps one, else in the built-in
/// Chinese order, the only built-in order by frequency (the Japanese and
/// Korean lists run by strokes). A traditional form outside the standard
/// table takes the place of the character that it is a form of (鍋 that of
/// 锅, 後 that of 后); one in the table keeps its own (瞭, though it is a
/// form of 了). A character outside the order has no place. Read once for a
/// whole review, not per character.
pub fn places(font: &Font) -> HashMap<char, usize> {
    let mut places = HashMap::new();
    if let Some(saved) = &font.frequency_list {
        for (i, c) in saved.to_list().characters.iter().enumerate() {
            places.entry(*c).or_insert(i + 1);
        }
        return places;
    }
    let ranked = unihan::ranked();
    for (i, c) in ranked.iter().enumerate() {
        places.entry(*c).or_insert(i + 1);
    }
    for (i, c) in ranked.iter().enumerate() {
        for form in unihan::facts(*c).map_or(&[][..], |f| &f.traditional) {
            places.entry(*form).or_insert(i + 1);
        }
    }
    places
}

impl HanFrequency {
    /// The report for `font`. It is scored on `list` when one is given, else on
    /// the list saved with the font, else on the built-in lists for what it
    /// writes. Each band lists up to `limit` of its missing characters.
    pub fn of(font: &Font, list: Option<&FrequencyList>, limit: usize) -> HanFrequency {
        let saved = font
            .frequency_list
            .as_ref()
            .map(SavedFrequencyList::to_list);
        let is_saved = list.is_none() && saved.is_some();
        let list = list.or(saved.as_ref());
        let drawn = drawn_chars(font);
        let scripts = crate::score::effective_target(font).scripts;
        let language = match list {
            Some(_) => None,
            None => Some(writing(font, &scripts).unwrap_or(Writing::Chinese)),
        };
        let traditional = language == Some(Writing::Chinese) && draws_traditional(&drawn);
        let (entries, bands) = match (list, language) {
            (Some(l), _) => {
                let n = l.characters.len();
                let mut bands: Bands = OWN_BANDS
                    .into_iter()
                    .filter(|s| *s < n)
                    .map(|size| (format!("the first {size}"), (0..size).collect()))
                    .collect();
                bands.push((format!("all {n}"), (0..n).collect()));
                (
                    l.characters.iter().map(|c| entry(*c, false)).collect(),
                    bands,
                )
            }
            (None, Some(Writing::Japanese)) => japanese(),
            (None, Some(Writing::Korean)) => korean(writes_han(&drawn, &scripts)),
            (None, _) => chinese(traditional),
        };
        let is_drawn: Vec<bool> = entries
            .iter()
            .map(|e| e.forms.iter().any(|f| drawn.contains(f)))
            .collect();

        let mut held: HashSet<usize> = HashSet::new();
        let bands = bands
            .into_iter()
            .map(|(name, places)| {
                let missing_places: Vec<usize> =
                    places.iter().copied().filter(|i| !is_drawn[*i]).collect();
                let new: Vec<usize> = missing_places
                    .iter()
                    .copied()
                    .filter(|i| !held.contains(i))
                    .collect();
                let mut by_radical: BTreeMap<String, usize> = BTreeMap::new();
                for i in &new {
                    if let Some(f) = entries[*i].facts {
                        *by_radical.entry(f.radical.clone()).or_default() += 1;
                    }
                }
                let mut radicals: Vec<RadicalShare> = by_radical
                    .into_iter()
                    .filter(|(_, n)| *n > 1)
                    .filter_map(|(number, missing)| {
                        Some(RadicalShare {
                            radical: unihan::radical_char(&number)?,
                            number,
                            missing,
                        })
                    })
                    .collect();
                radicals.sort_by_key(|r| std::cmp::Reverse(r.missing));
                radicals.truncate(5);
                let band = FrequencyBand {
                    name,
                    size: places.len(),
                    drawn: places.len() - missing_places.len(),
                    missing_count: missing_places.len(),
                    missing: new
                        .iter()
                        .take(limit)
                        .map(|i| missing_row(&entries[*i], i + 1))
                        .collect(),
                    radicals: if limit == 0 { Vec::new() } else { radicals },
                };
                held.extend(places);
                band
            })
            .collect();

        HanFrequency {
            list: list.map_or_else(|| "built-in".to_owned(), |l| l.file.clone()),
            language: language.map(|w| w.name().to_owned()),
            saved: is_saved,
            source: match (list, language) {
                (Some(_), _) => "the person's own list, most frequent first".to_owned(),
                (None, Some(Writing::Japanese)) => unihan::JAPANESE_SOURCE.to_owned(),
                (None, Some(Writing::Korean)) => unihan::KOREAN_SOURCE.to_owned(),
                (None, _) => unihan::SOURCE.to_owned(),
            },
            form: match (list, language, traditional) {
                (None, Some(Writing::Chinese), true) => "traditional",
                (None, Some(Writing::Chinese), false) => "simplified",
                _ => "as listed",
            }
            .to_owned(),
            bands,
            most_frequent_missing: entries
                .iter()
                .zip(&is_drawn)
                .filter(|(_, d)| !**d)
                .map(|(e, _)| e.shown)
                .take(NAMED_MISSING)
                .collect(),
            repeated: list.map_or(0, |l| l.repeated),
        }
    }

    /// The report in one line, for the briefing, for example: `Han frequency
    /// (built-in order, simplified forms): draws 421 of the 500 most frequent,
    /// 548 of the 1000, 617 of the 2500; 通用规范汉字表 levels 1, 2, 3: 649 of
    /// 3500, 9 of 3000, 6 of 1605; most frequent missing: 甚 革 志`.
    pub fn line(&self) -> String {
        if let Some(language @ ("Japanese" | "Korean")) = self.language.as_deref() {
            let said: Vec<String> = self
                .bands
                .iter()
                .map(|b| format!("{} of {} {}", b.drawn, b.size, b.name))
                .collect();
            let mut out = format!("{language} coverage: draws {}", said.join(", "));
            if self.most_frequent_missing.is_empty() {
                out.push_str("; none missing");
            } else {
                out.push_str(&format!(
                    "; first missing: {}",
                    self.most_frequent_missing
                        .iter()
                        .map(char::to_string)
                        .collect::<Vec<_>>()
                        .join(" ")
                ));
            }
            return out;
        }
        let built_in = self.list == "built-in";
        let (frequency, levels): (Vec<&FrequencyBand>, Vec<&FrequencyBand>) = self
            .bands
            .iter()
            .partition(|b| !(built_in && b.name.starts_with("通用规范汉字表")));
        let mut said: Vec<String> = frequency
            .iter()
            .enumerate()
            .map(|(i, b)| match (built_in, i) {
                (true, 0) => format!("{} of {}", b.drawn, b.name),
                (true, _) => format!("{} of the {}", b.drawn, b.size),
                (false, _) => format!("{} of {}", b.drawn, b.name),
            })
            .collect();
        let mut out = if built_in {
            format!(
                "Han frequency (built-in order, {} forms): draws {}",
                self.form,
                said.join(", ")
            )
        } else if self.saved {
            format!(
                "Frequency ({}, saved with the font): draws {}",
                self.list,
                said.join(", ")
            )
        } else {
            format!("Frequency ({}): draws {}", self.list, said.join(", "))
        };
        if !levels.is_empty() {
            said = levels
                .iter()
                .map(|b| format!("{} of {}", b.drawn, b.size))
                .collect();
            out.push_str(&format!(
                "; 通用规范汉字表 levels 1, 2, 3: {}",
                said.join(", ")
            ));
        }
        if self.most_frequent_missing.is_empty() {
            out.push_str("; none missing");
        } else {
            out.push_str(&format!(
                "; most frequent missing: {}",
                self.most_frequent_missing
                    .iter()
                    .map(char::to_string)
                    .collect::<Vec<_>>()
                    .join(" ")
            ));
        }
        out
    }
}
