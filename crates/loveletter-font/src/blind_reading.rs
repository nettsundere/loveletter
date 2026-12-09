//! Blind reading: a reader other than the platform's text recogniser reads
//! the font by eye. A text recogniser was trained on the usual fonts, so it
//! reads a familiar shape well even where the drawing is off. A person or a
//! language model reads only what the picture shows.
//!
//! loveletter writes sheets of characters in a shuffled order, ten to a row,
//! each row numbered. The same characters are set in a reference font in
//! another order, so that the reader cannot carry a reading from one set to
//! the other. The reader answers one line per row: its number, then its
//! characters in order. This module keeps the key (which character stands
//! where) and scores the answers against it. A fault is a character that the
//! reader read right in the reference and wrong in the font.
//!
//! A control read sets in the reference only the characters that a first
//! read of the font got wrong. Its key holds the reference's set alone, and
//! its score is compared with the first read's over the characters that
//! both reads answered.
//!
//! The reference can also be another version of a loveletter font: a copy
//! with a change, or the font as it stood some changes ago. The comparison
//! then reads as before and after. The reference's set shows the font
//! before the change, and the font's set shows it after.
//!
//! A reader's answers can be saved beside the sheets, one file per sheet,
//! in `answers/<set folder>/`. Several reads of the same characters, each in
//! its own folder, are then scored together: a character is a confirmed
//! fault only when every read of the font misread it and the reference was
//! read right, and the characters that the reads disagree on are the
//! reader's noise.
//!
//! The pictures themselves are drawn outside this crate.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::{Error, ErrorCode, Result};
use crate::model::{Font, Glyph};

/// The version of the key file. A key that another version wrote is refused.
pub const KEY_VERSION: u32 = 1;
/// How many characters a row holds.
pub const PER_ROW: usize = 10;
/// How many rows a sheet holds.
pub const ROWS_PER_SHEET: usize = 8;
/// The name of the key file beside the sheets.
pub const KEY_FILE: &str = "key.json";
/// The folder beside the key that holds the saved answers: one folder per
/// set (`answers/a`, `answers/b`), and in it one text file per sheet.
pub const ANSWERS_FOLDER: &str = "answers";

/// What to tell the reader, ready to pass on with the sheets.
pub fn reader_brief() -> String {
    format!(
        "Each picture holds numbered rows of up to {PER_ROW} characters. Read them by eye only: use no text recogniser or other tool. Write one line per row: the row's number, a tab, then the characters of the row in order, with ? for a character that you cannot read. Write each character in the form that the sheet shows: simplified, traditional or a variant."
    )
}

/// The file name of sheet `page` (from 0) of a set of `pages` sheets:
/// `sheet-01.png`. The number has two digits or more, so that the sheets
/// sort in order.
pub fn sheet_name(page: usize, pages: usize) -> String {
    let width = pages.to_string().len().max(2);
    format!("sheet-{:0width$}.png", page + 1)
}

/// One sheet of a set: its file name and the rows that it holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sheet {
    /// `sheet-01.png`, in the set's folder.
    pub name: String,
    /// The first and the last row on the sheet, counted from 1.
    pub first_row: usize,
    pub last_row: usize,
}

impl KeySet {
    /// The set's sheets, in order, as `font reading sheets` wrote them.
    pub fn sheets(&self, rows_per_sheet: usize) -> Vec<Sheet> {
        let per = rows_per_sheet.max(1);
        let pages = self.rows.len().div_ceil(per);
        (0..pages)
            .map(|page| Sheet {
                name: sheet_name(page, pages),
                first_row: page * per + 1,
                last_row: ((page + 1) * per).min(self.rows.len()),
            })
            .collect()
    }
}

/// Which set of sheets: the font's or the reference's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SetRole {
    Font,
    Reference,
}

/// What stands where on the sheets. loveletter writes it beside the sheets
/// and reads it back to score the answers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ReadingKey {
    pub version: u32,
    /// The seed that the order of the characters came from.
    pub seed: u64,
    /// The size that the characters were drawn at, in pixels per em.
    pub size: f64,
    pub per_row: usize,
    pub rows_per_sheet: usize,
    /// The font's set first, then the reference's when there is one. A key
    /// of a control read holds the reference's set alone.
    pub sets: Vec<KeySet>,
    /// The change that the sheets read, when they were written with
    /// `--change` or `--since`: the reference shows the font before it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change: Option<KeyChange>,
}

/// The change, or the run of changes, that a read before and after reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct KeyChange {
    /// The change's id in the font's history.
    pub id: u64,
    /// `true` for that change and every later one (`--since`).
    pub since: bool,
}

/// One set of sheets in the key.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct KeySet {
    pub role: SetRole,
    /// The folder of the sheets, beside the key. Its name does not say
    /// which font the sheets show.
    pub folder: String,
    /// The fonts that drew the set: the font's family and style, or each
    /// reference font that supplied characters.
    pub drawn_in: Vec<String>,
    /// Row `n` (from 1) is `rows[n - 1]`.
    pub rows: Vec<String>,
    /// Where each font in `drawn_in` was read from, in the same order. A key
    /// written before this field has none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fonts: Vec<SetFont>,
}

/// What kind of font drew a set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SetFontKind {
    /// A font that loveletter edits: a designspace or a UFO.
    Loveletter,
    /// A built font file or an installed font.
    Built,
}

/// One font that drew a set, and where it was read from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SetFont {
    pub kind: SetFontKind,
    /// The family and style, or the name of the reference font.
    pub name: String,
    /// The file or folder that the font was read from.
    pub path: String,
    /// The style that drew the set, for a loveletter font.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    /// The face in a font collection, for a built font.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub face: Option<u32>,
    /// For a loveletter font as it stood some changes ago: how many changes
    /// loveletter took back to draw it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changes_back: Option<usize>,
}

impl SetFont {
    /// The font in words: `Demo Regular (Regular of /fonts/Demo.designspace,
    /// 2 changes ago)`.
    pub fn describe(&self) -> String {
        let mut place = match &self.style {
            Some(style) => format!("{style} of {}", self.path),
            None => self.path.clone(),
        };
        match self.changes_back {
            Some(1) => place.push_str(", 1 change ago"),
            Some(n) => place.push_str(&format!(", {n} changes ago")),
            None => {}
        }
        format!("{} ({place})", self.name)
    }
}

impl ReadingKey {
    pub fn set(&self, role: SetRole) -> Option<&KeySet> {
        self.sets.iter().find(|s| s.role == role)
    }

    /// Read a key that [`ReadingKey`] wrote as JSON.
    pub fn from_json(text: &str) -> Result<ReadingKey> {
        let key: ReadingKey = serde_json::from_str(text).map_err(|e| {
            Error::new(
                ErrorCode::Format,
                format!("the key of the reading sheets cannot be read: {e}"),
            )
            .with_hint("Write the sheets again with `font reading sheets`.")
        })?;
        if key.version != KEY_VERSION {
            return Err(Error::new(
                ErrorCode::Format,
                format!(
                    "the key of the reading sheets is version {}, and this build reads version {KEY_VERSION}",
                    key.version
                ),
            )
            .with_hint("Write the sheets again with this build's `font reading sheets`."));
        }
        Ok(key)
    }
}

/// The characters in an order that no word has, the same for one seed.
/// The reference's set takes another seed, so its order differs.
pub fn shuffled(chars: &[char], seed: u64) -> Vec<char> {
    let mut all = chars.to_vec();
    // splitmix64 turns any seed, 0 too, into a good starting state.
    let mut state = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
    state = (state ^ (state >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    state = (state ^ (state >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    state ^= state >> 31;
    state |= 1;
    for i in (1..all.len()).rev() {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let j = (state % (i as u64 + 1)) as usize;
        all.swap(i, j);
    }
    all
}

/// The seed of the reference's order, from the seed of the font's.
pub fn reference_seed(seed: u64) -> u64 {
    seed ^ 0xA5A5_5A5A_C3C3_3C3C
}

/// The characters cut into rows of `per_row`.
pub fn rows_of(chars: &[char], per_row: usize) -> Vec<String> {
    chars
        .chunks(per_row.max(1))
        .map(|row| row.iter().collect())
        .collect()
}

/// A reader's answers to one set: each row's characters as read.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Answers {
    pub rows: BTreeMap<usize, Vec<char>>,
    /// Rows answered more than once. The last answer counts.
    pub repeated: BTreeSet<usize>,
    /// Lines that start with no row number, as written.
    pub not_understood: Vec<String>,
}

/// Characters that a reader writes between characters or around them. They
/// are dropped from an answer unless the set itself holds them.
const NOISE: &[char] = &[
    ',', '，', '、', ';', '；', '|', '"', '\'', '“', '”', '‘', '’', '「', '」', '`', '·',
];

/// Characters that may stand between a row number and the characters.
const AFTER_NUMBER: &[char] = &[':', '：', '.', ')', '*', '-', '—', '|'];

impl Answers {
    /// Read the lines of an answers file into these answers. A line is a row
    /// number, then the characters of that row in order. `Row 3: 巳 己`,
    /// `3. 巳己` and `3<tab>巳己` all read the same. After a tab, everything
    /// is the row's characters. Spaces and the characters in [`NOISE`] are
    /// dropped, unless `set` holds them.
    pub fn read(&mut self, text: &str, set: &HashSet<char>) {
        for line in text.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let Some((row, rest)) = row_number(trimmed) else {
                if self.not_understood.len() < 20 {
                    self.not_understood.push(trimmed.to_owned());
                }
                continue;
            };
            let read: Vec<char> = rest
                .chars()
                .filter(|c| set.contains(c) || !(c.is_whitespace() || NOISE.contains(c)))
                .collect();
            if self.rows.insert(row, read).is_some() {
                self.repeated.insert(row);
            }
        }
    }
}

/// The row number at the start of a line, and what follows it.
fn row_number(line: &str) -> Option<(usize, &str)> {
    let mut rest = line.trim_start_matches(['-', '*', '#', ' ']);
    if rest.get(..3).is_some_and(|w| w.eq_ignore_ascii_case("row")) {
        rest = rest[3..].trim_start();
    }
    let digits = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    let row: usize = rest[..digits].parse().ok()?;
    let rest = &rest[digits..];
    if let Some(after_tab) = rest.strip_prefix('\t') {
        return Some((row, after_tab));
    }
    Some((
        row,
        rest.trim_start_matches(|c: char| c.is_whitespace() || AFTER_NUMBER.contains(&c)),
    ))
}

/// A character that the reader read wrong.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct Misreading {
    pub char: String,
    /// `U+5DF3`.
    pub code_point: String,
    /// What the reader wrote in its place; `null` where the reader skipped
    /// it.
    pub read_as: Option<String>,
    /// The row of the set that it stood in.
    pub row: usize,
}

/// A row whose answer holds another number of characters than the row.
/// The score lines the answer up with the row by the fewest changes, so a
/// character that the reader skipped costs only itself, not every reading
/// after it.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct UnevenRow {
    pub row: usize,
    pub expected: usize,
    pub read: usize,
    /// Characters of the row that the reader skipped. Each counts as read
    /// wrong.
    pub skipped: Vec<String>,
    /// Characters of the answer that stand for no character of the row.
    /// They count neither way.
    pub extra: Vec<String>,
}

/// How a reader read one set.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct SetScore {
    pub role: SetRole,
    pub drawn_in: Vec<String>,
    /// Where each font that drew the set was read from, as the key records
    /// it.
    pub fonts: Vec<SetFont>,
    /// The characters on the set's sheets.
    pub characters: usize,
    /// The characters in the rows that the reader answered.
    pub answered: usize,
    pub read_right: usize,
    pub read_wrong: usize,
    /// `read_right` over `answered`; `null` with no row answered.
    pub score: Option<f64>,
    /// Every character read wrong, in row order.
    pub misread: Vec<Misreading>,
    /// Rows of the sheets with no answer. Their characters count neither
    /// way.
    pub unanswered_rows: Vec<usize>,
    pub uneven_rows: Vec<UnevenRow>,
    /// Row numbers in the answers that the sheets do not have.
    pub unknown_rows: Vec<usize>,
    /// Rows answered more than once; the last answer counts.
    pub repeated_rows: Vec<usize>,
    /// Lines of the answers that start with no row number (at most 20).
    pub not_understood: Vec<String>,
    /// Each answered character: read right, and what was read.
    #[serde(skip)]
    #[schemars(skip)]
    outcomes: BTreeMap<char, (bool, Option<char>, usize)>,
}

/// Score one set's answers against its key.
pub fn score_set(set: &KeySet, answers: &Answers) -> SetScore {
    let mut outcomes = BTreeMap::new();
    let mut misread = Vec::new();
    let mut unanswered_rows = Vec::new();
    let mut uneven_rows = Vec::new();
    for (at, row) in set.rows.iter().enumerate() {
        let number = at + 1;
        let Some(read) = answers.rows.get(&number) else {
            unanswered_rows.push(number);
            continue;
        };
        let expected: Vec<char> = row.chars().collect();
        let readings = if read.len() == expected.len() {
            read.iter().copied().map(Some).collect()
        } else {
            let (readings, extra) = align(&expected, read);
            uneven_rows.push(UnevenRow {
                row: number,
                expected: expected.len(),
                read: read.len(),
                skipped: expected
                    .iter()
                    .zip(&readings)
                    .filter(|(_, got)| got.is_none())
                    .map(|(c, _)| c.to_string())
                    .collect(),
                extra: extra.iter().map(char::to_string).collect(),
            });
            readings
        };
        for (c, got) in expected.iter().zip(readings) {
            let right = got == Some(*c);
            outcomes.insert(*c, (right, got, number));
            if !right {
                misread.push(misreading(*c, got, number));
            }
        }
    }
    let answered = outcomes.len();
    let read_right = outcomes.values().filter(|(right, _, _)| *right).count();
    SetScore {
        role: set.role,
        drawn_in: set.drawn_in.clone(),
        fonts: set.fonts.clone(),
        characters: set.rows.iter().map(|r| r.chars().count()).sum(),
        answered,
        read_right,
        read_wrong: answered - read_right,
        score: (answered > 0).then(|| read_right as f64 / answered as f64),
        misread,
        unanswered_rows,
        uneven_rows,
        unknown_rows: answers
            .rows
            .keys()
            .copied()
            .filter(|r| *r == 0 || *r > set.rows.len())
            .collect(),
        repeated_rows: answers.repeated.iter().copied().collect(),
        not_understood: answers.not_understood.clone(),
        outcomes,
    }
}

/// Line up a row's answer with the row by the fewest changes. A change is
/// a character read as another, a character skipped, or an extra character
/// in the answer. The reply holds, for each character of the row, what the
/// reader wrote for it (`None` where the reader skipped it), and then the
/// extra characters of the answer.
///
/// Where two line-ups cost the same, the one that reads the row place by
/// place for longer wins. So an answer that stops short loses its last
/// characters, as it would place by place.
fn align(expected: &[char], read: &[char]) -> (Vec<Option<char>>, Vec<char>) {
    let (n, m) = (expected.len(), read.len());
    // cost[i][j]: the fewest changes that line up expected[i..] with read[j..].
    let mut cost = vec![vec![0usize; m + 1]; n + 1];
    for i in (0..=n).rev() {
        for j in (0..=m).rev() {
            cost[i][j] = if i == n {
                m - j
            } else if j == m {
                n - i
            } else {
                let substitute = cost[i + 1][j + 1] + usize::from(expected[i] != read[j]);
                substitute.min(cost[i + 1][j] + 1).min(cost[i][j + 1] + 1)
            };
        }
    }
    let mut readings = Vec::with_capacity(n);
    let mut extra = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < n || j < m {
        if i < n && j < m && cost[i][j] == cost[i + 1][j + 1] + usize::from(expected[i] != read[j])
        {
            readings.push(Some(read[j]));
            i += 1;
            j += 1;
        } else if i < n && cost[i][j] == cost[i + 1][j] + 1 {
            readings.push(None);
            i += 1;
        } else {
            extra.push(read[j]);
            j += 1;
        }
    }
    (readings, extra)
}

fn misreading(c: char, got: Option<char>, row: usize) -> Misreading {
    Misreading {
        char: c.to_string(),
        code_point: format!("U+{:04X}", u32::from(c)),
        read_as: got.map(String::from),
        row,
    }
}

/// The font's reading beside the reference's, over the characters that the
/// reader answered in both.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct Comparison {
    /// The characters answered in both sets.
    pub characters: usize,
    /// Read right in the reference and wrong in the font: the drawing is at
    /// fault, not the reader. `read_as` and `row` are the font's.
    pub faults: Vec<Misreading>,
    /// Read right in the font and wrong in the reference. `read_as` and
    /// `row` are the reference's.
    pub reverse: Vec<Misreading>,
    /// Read wrong in both: the reader does not know the character.
    pub both_wrong: usize,
    /// Set when the reference is another version of the same loveletter
    /// font: the comparison then reads as before and after the change.
    pub before_after: Option<BeforeAfter>,
}

/// A read of two versions of a loveletter font. The reference's set shows
/// the font before the change, and the font's set shows it after.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct BeforeAfter {
    /// The version before the change: the reference's set.
    pub before: String,
    /// The version after the change: the font's set.
    pub after: String,
    /// Characters that the change made harder to read: read right before
    /// and wrong after. They are the `faults`.
    pub worse: usize,
    /// Characters that the change made easier to read: read wrong before
    /// and right after. They are the `reverse`.
    pub better: usize,
}

/// Compare the two sets' readings, character by character.
pub fn compare(font: &SetScore, reference: &SetScore) -> Comparison {
    let mut faults = Vec::new();
    let mut reverse = Vec::new();
    let mut both_wrong = 0;
    let mut characters = 0;
    for (c, (ours_right, ours_read, ours_row)) in &font.outcomes {
        let Some((theirs_right, theirs_read, theirs_row)) = reference.outcomes.get(c) else {
            continue;
        };
        characters += 1;
        match (ours_right, theirs_right) {
            (false, true) => faults.push(misreading(*c, *ours_read, *ours_row)),
            (true, false) => reverse.push(misreading(*c, *theirs_read, *theirs_row)),
            (false, false) => both_wrong += 1,
            (true, true) => {}
        }
    }
    let versions = |s: &SetScore| {
        !s.fonts.is_empty() && s.fonts.iter().all(|f| f.kind == SetFontKind::Loveletter)
    };
    let before_after = (versions(font) && versions(reference)).then(|| BeforeAfter {
        before: described(&reference.fonts),
        after: described(&font.fonts),
        worse: faults.len(),
        better: reverse.len(),
    });
    Comparison {
        characters,
        faults,
        reverse,
        both_wrong,
        before_after,
    }
}

fn described(fonts: &[SetFont]) -> String {
    fonts
        .iter()
        .map(SetFont::describe)
        .collect::<Vec<_>>()
        .join(", ")
}

/// The glyphs that a change wrote: the glyphs of `after` that differ from
/// `before` in what a record of them keeps, by name. An outline that the
/// glyph's strokes, parts or shapes draw is left out of the comparison. A
/// change to a part draws every glyph built on it again, but writes only the
/// part; the glyphs built on it are its users.
pub fn glyphs_written<'a>(before: &Font, after: &'a Font) -> Vec<&'a str> {
    after
        .glyphs
        .iter()
        .filter(|(name, now)| match before.glyphs.get(*name) {
            None => true,
            Some(was) if was == *now => false,
            Some(was) => {
                let derived = |g: &Glyph| crate::ops::outline_is_derived(g);
                if !(derived(was) && derived(now)) {
                    return true;
                }
                let mut was = was.clone();
                let mut now = (*now).clone();
                was.outline.clear();
                now.outline.clear();
                was != now
            }
        })
        .map(|(name, _)| name.as_str())
        .collect()
}

/// One read of one set: the folder whose key and saved answers it came
/// from, and how the reader read it.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct SetRead {
    /// The folder of the read, as named.
    pub folder: String,
    #[serde(flatten)]
    pub score: SetScore,
}

/// Several reads of the same characters, scored together.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct Reads {
    /// Each read of the font's set, in the order of the folders named.
    pub font: Vec<SetRead>,
    /// Each read of the reference's set, in the order of the folders named.
    pub reference: Vec<SetRead>,
    /// Confirmed faults: misread in every read of the font that answered
    /// them (two reads or more), and read right in every read of the
    /// reference that answered them. The surest come first: those read as
    /// the same character every time, then those read the most times.
    pub confirmed: Vec<ReadFault>,
    /// Misread in the one read of the font that answered them, and read
    /// right in the reference: faults that a second read has yet to
    /// confirm.
    pub read_once: Vec<ReadFault>,
    /// Read right in one read of the font and wrong in another: the
    /// reader's noise, not a fault of the font.
    pub noise: Vec<Flip>,
    /// Misread in every read of the font and in a read of the reference
    /// too: the reader does not know them.
    pub both_wrong: Vec<String>,
    /// Misread in every read of the font, with no read of the reference to
    /// tell the font's fault from the reader's.
    pub no_reference: Vec<String>,
    /// How often the reads of the font disagree.
    pub font_agreement: Agreement,
    /// How often the reads of the reference disagree, when it was read more
    /// than once.
    pub reference_agreement: Option<Agreement>,
}

/// A character misread in every read of the font.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct ReadFault {
    pub char: String,
    /// `U+5DF3`.
    pub code_point: String,
    /// What each read of the font that answered it wrote in its place, in
    /// the order of the reads; `null` where the reader skipped it.
    pub read_as: Vec<Option<String>>,
    /// Whether every read wrote the same wrong character (not `?`). Such a
    /// fault is the surest: the reader saw one other character in it every
    /// time.
    pub same_each_time: bool,
}

/// A character that the reads of the font disagree on.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct Flip {
    pub char: String,
    /// `U+5DF3`.
    pub code_point: String,
    /// How many reads of the font read it right, and how many wrong.
    pub right_in: usize,
    pub wrong_in: usize,
}

/// How often several reads of one set disagree: the noise of the reader.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct Agreement {
    /// The characters that two reads or more answered.
    pub read_again: usize,
    /// Of those, the characters read right in one read and wrong in another.
    pub flipped: usize,
    /// `flipped` over `read_again`; `null` when no character was read
    /// again.
    pub flip_rate: Option<f64>,
    /// The characters misread in one read or more and answered in another.
    pub misread_read_again: usize,
    /// Of those, the share that another read got right (`flipped` over
    /// `misread_read_again`): how many of one read's misreadings are noise.
    pub misreadings_that_flipped: Option<f64>,
}

/// Each character's verdicts across `reads`: read right, and what was read,
/// one per read that answered it, in the order of the reads.
fn verdicts(reads: &[SetRead]) -> BTreeMap<char, Vec<(bool, Option<char>)>> {
    let mut all: BTreeMap<char, Vec<(bool, Option<char>)>> = BTreeMap::new();
    for read in reads {
        for (c, (right, got, _)) in &read.score.outcomes {
            all.entry(*c).or_default().push((*right, *got));
        }
    }
    all
}

fn agreement(verdicts: &BTreeMap<char, Vec<(bool, Option<char>)>>) -> Agreement {
    let again: Vec<&Vec<(bool, Option<char>)>> =
        verdicts.values().filter(|v| v.len() >= 2).collect();
    let flipped = again
        .iter()
        .filter(|v| v.iter().any(|(r, _)| *r) && v.iter().any(|(r, _)| !*r))
        .count();
    let misread = again.iter().filter(|v| v.iter().any(|(r, _)| !*r)).count();
    let share = |n: usize, of: usize| (of > 0).then(|| n as f64 / of as f64);
    Agreement {
        read_again: again.len(),
        flipped,
        flip_rate: share(flipped, again.len()),
        misread_read_again: misread,
        misreadings_that_flipped: share(flipped, misread),
    }
}

/// Score several reads of the same characters together. A character is a
/// confirmed fault when every read of the font that answered it misread it,
/// two reads or more, and every read of the reference that answered it read
/// it right. Characters that the reads of the font disagree on are noise.
pub fn across_reads(font: Vec<SetRead>, reference: Vec<SetRead>) -> Reads {
    let ours = verdicts(&font);
    let theirs = verdicts(&reference);
    let mut confirmed = Vec::new();
    let mut read_once = Vec::new();
    let mut noise = Vec::new();
    let mut both_wrong = Vec::new();
    let mut no_reference = Vec::new();
    for (c, said) in &ours {
        let wrong = said.iter().filter(|(right, _)| !*right).count();
        if wrong == 0 {
            continue;
        }
        if wrong < said.len() {
            noise.push(Flip {
                char: c.to_string(),
                code_point: format!("U+{:04X}", u32::from(*c)),
                right_in: said.len() - wrong,
                wrong_in: wrong,
            });
            continue;
        }
        match theirs.get(c) {
            None => no_reference.push(c.to_string()),
            Some(t) if t.iter().all(|(right, _)| *right) => {
                let read_as: Vec<Option<String>> =
                    said.iter().map(|(_, got)| got.map(String::from)).collect();
                let fault = ReadFault {
                    char: c.to_string(),
                    code_point: format!("U+{:04X}", u32::from(*c)),
                    // `?` says that the reader could not read it: that is
                    // no other character seen in it.
                    same_each_time: read_as
                        .iter()
                        .all(|r| r.as_deref().is_some_and(|r| r != "?") && *r == read_as[0]),
                    read_as,
                };
                if said.len() >= 2 {
                    confirmed.push(fault);
                } else {
                    read_once.push(fault);
                }
            }
            Some(_) => both_wrong.push(c.to_string()),
        }
    }
    // The surest first: read as one other character every time, then read
    // wrong the most times.
    confirmed.sort_by_key(|f| (!f.same_each_time, std::cmp::Reverse(f.read_as.len())));
    let reference_agreement = (reference.len() > 1).then(|| agreement(&theirs));
    Reads {
        font_agreement: agreement(&ours),
        reference_agreement,
        font,
        reference,
        confirmed,
        read_once,
        noise,
        both_wrong,
        no_reference,
    }
}

// Why not the CLI or the UI: moves up to the CLI: `font reading score` reads a key and
// answer files written by hand, without a font, and its reply shows every count here. The
// cases are not written as CLI tests yet.
#[cfg(test)]
mod tests {
    use super::*;

    fn set(rows: &[&str]) -> KeySet {
        KeySet {
            role: SetRole::Font,
            folder: "a".into(),
            drawn_in: vec!["Demo Regular".into()],
            rows: rows.iter().map(|r| (*r).to_owned()).collect(),
            fonts: Vec::new(),
        }
    }

    fn answers(text: &str, key: &KeySet) -> Answers {
        let chars: HashSet<char> = key.rows.iter().flat_map(|r| r.chars()).collect();
        let mut a = Answers::default();
        a.read(text, &chars);
        a
    }

    #[test]
    fn a_shuffle_keeps_every_character_and_follows_its_seed() {
        let chars: Vec<char> = "abcdefghijklmnopqrstuvwxyz".chars().collect();
        let one = shuffled(&chars, 7);
        let mut sorted = one.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, chars);
        assert_eq!(one, shuffled(&chars, 7));
        assert_ne!(one, shuffled(&chars, reference_seed(7)));
        assert_ne!(one, chars);
    }

    #[test]
    fn spaces_punctuation_and_row_words_are_noise() {
        let key = set(&["巳己已", "土士"]);
        let a = answers(
            "Row 1: 巳、己 已\n**2.** 土, 士\nI cannot read these.",
            &key,
        );
        let s = score_set(&key, &a);
        assert_eq!(s.read_right, 5, "{s:?}");
        assert!(s.uneven_rows.is_empty());
        assert_eq!(s.not_understood, vec!["I cannot read these.".to_owned()]);
    }

    #[test]
    fn a_skipped_character_costs_only_itself() {
        let key = set(&["abcdef"]);
        let s = score_set(&key, &answers("1\tabdef", &key));
        assert_eq!(
            s.uneven_rows,
            vec![UnevenRow {
                row: 1,
                expected: 6,
                read: 5,
                skipped: vec!["c".into()],
                extra: Vec::new(),
            }]
        );
        assert_eq!((s.read_right, s.read_wrong), (5, 1), "{s:?}");
        assert_eq!(s.misread[0].char, "c");
        assert_eq!(s.misread[0].read_as, None);
    }

    #[test]
    fn an_extra_character_is_reported_and_counts_neither_way() {
        let key = set(&["abcd"]);
        let s = score_set(&key, &answers("1\tabxcd", &key));
        assert_eq!(s.uneven_rows[0].extra, ["x"]);
        assert!(s.uneven_rows[0].skipped.is_empty());
        assert_eq!((s.answered, s.read_right), (4, 4), "{s:?}");
    }

    #[test]
    fn an_uneven_row_still_names_a_misreading() {
        // The reader skips b and reads e as z: one skip, one misreading.
        let key = set(&["abcdef"]);
        let s = score_set(&key, &answers("1\tacdzf", &key));
        assert_eq!(s.uneven_rows[0].skipped, ["b"]);
        let wrong: Vec<_> = s
            .misread
            .iter()
            .map(|m| (m.char.as_str(), m.read_as.as_deref()))
            .collect();
        assert_eq!(wrong, [("b", None), ("e", Some("z"))]);
    }

    #[test]
    fn an_answer_that_stops_short_loses_its_last_characters() {
        let key = set(&["abcd"]);
        let s = score_set(&key, &answers("1\txy", &key));
        assert_eq!(s.uneven_rows[0].skipped, ["c", "d"]);
        assert_eq!(s.read_right, 0);
        assert_eq!(s.misread[0].read_as.as_deref(), Some("x"));
    }

    #[test]
    fn an_even_row_scores_place_by_place() {
        // A swap of two neighbours is two misreadings, not a skip and an
        // extra character.
        let key = set(&["abcd"]);
        let s = score_set(&key, &answers("1\tbacd", &key));
        assert!(s.uneven_rows.is_empty());
        assert_eq!(s.read_wrong, 2);
    }

    #[test]
    fn a_character_of_the_set_is_never_noise() {
        let key = set(&["a,b"]);
        let s = score_set(&key, &answers("1\ta,b", &key));
        assert_eq!(s.read_right, 3, "{s:?}");
    }

    #[test]
    fn a_fault_is_right_in_the_reference_and_wrong_in_the_font() {
        let ours = set(&["ab"]);
        let mut theirs = set(&["ba"]);
        theirs.role = SetRole::Reference;
        let o = score_set(&ours, &answers("1 xb", &ours));
        let t = score_set(&theirs, &answers("1 ba", &theirs));
        let c = compare(&o, &t);
        assert_eq!(c.characters, 2);
        assert_eq!(
            c.faults.iter().map(|m| m.char.as_str()).collect::<Vec<_>>(),
            ["a"]
        );
        assert!(c.reverse.is_empty());
        assert_eq!(c.both_wrong, 0);
    }

    fn read(rows: &[&str], answer: &str, role: SetRole) -> SetRead {
        let mut key = set(rows);
        key.role = role;
        let a = answers(answer, &key);
        SetRead {
            folder: "read".into(),
            score: score_set(&key, &a),
        }
    }

    #[test]
    fn a_fault_is_confirmed_only_when_every_read_of_the_font_misreads_it() {
        // Two reads of the font: a is misread as x both times, b only in the
        // first read, c in the second read (the only read that has c), and e
        // in both. The reference reads every character right except e.
        let first = read(&["abde"], "1 xydq", SetRole::Font);
        let second = read(&["cbae"], "1 zbxq", SetRole::Font);
        let reference = read(&["abcde"], "1 abcd?", SetRole::Reference);
        let reads = across_reads(vec![first, second], vec![reference]);
        let chars = |v: &[ReadFault]| v.iter().map(|f| f.char.clone()).collect::<Vec<_>>();
        assert_eq!(chars(&reads.confirmed), ["a"], "{reads:?}");
        assert!(reads.confirmed[0].same_each_time);
        assert_eq!(
            reads.confirmed[0].read_as,
            [Some("x".to_owned()), Some("x".to_owned())]
        );
        // c was read once, and wrong: a second read has yet to confirm it.
        assert_eq!(chars(&reads.read_once), ["c"], "{reads:?}");
        let noise: Vec<&str> = reads.noise.iter().map(|f| f.char.as_str()).collect();
        assert_eq!(noise, ["b"], "{reads:?}");
        // e was misread in both reads of the font and in the reference.
        assert_eq!(reads.both_wrong, ["e"]);
        // a, b and e were read twice; b flipped. Of the three misread at
        // least once, one flipped.
        let agree = &reads.font_agreement;
        assert_eq!((agree.read_again, agree.flipped), (3, 1), "{agree:?}");
        assert_eq!(agree.misread_read_again, 3, "{agree:?}");
        assert!(reads.reference_agreement.is_none());
    }
}
