//! What a printed sample page sets: phrases in the font at a ladder of
//! sizes, so that a person sees the font on paper as a reader will.
//!
//! The person can give the font phrases of their own (`print phrases --set`,
//! or the Sample Page Phrases sheet). They are stored with the font, so the
//! CLI and both apps set the same ones. Without them, the page sets a
//! built-in phrase for each script that the font draws: a pangram or a
//! classic sample text.
//!
//! A page set in columns (`print sample --vertical`) takes the built-in
//! phrases of the scripts that are read in columns: Han, kana and Hangul.
//! When the font draws none of them, the columns hold its other phrases,
//! and the reply says so.
//!
//! Only the text lives here. `loveletter-render` sets it into pages.

use std::collections::BTreeSet;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::model::Font;
use crate::ops::Op;
use crate::{Error, ErrorCode, Result};

/// The sizes that a sample page sets each phrase at, in points, largest
/// first.
pub const DEFAULT_SIZES: [f64; 9] = [72.0, 48.0, 36.0, 24.0, 18.0, 14.0, 12.0, 10.0, 9.0];

/// The most phrases that a font keeps, and the longest phrase, in
/// characters. A page of more is a document, not a sample.
pub const MAX_PHRASES: usize = 40;
pub const MAX_PHRASE_CHARS: usize = 400;

/// A built-in phrase: the script that it shows, and its text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuiltInPhrase {
    /// The script, as `score::script_of_char` names it, or `figures`.
    pub script: &'static str,
    pub text: &'static str,
}

/// One built-in phrase per script, in the order that the scripts first
/// appear in Unicode, with Latin capitals beside the lowercase pangram and
/// the figures last.
pub const BUILT_IN: &[BuiltInPhrase] = &[
    BuiltInPhrase {
        script: "latin",
        text: "The quick brown fox jumps over the lazy dog.",
    },
    BuiltInPhrase {
        script: "latin",
        text: "SPHINX OF BLACK QUARTZ, JUDGE MY VOW!",
    },
    BuiltInPhrase {
        script: "greek",
        text: "Ξεσκεπάζω την ψυχοφθόρα βδελυγμία.",
    },
    BuiltInPhrase {
        script: "cyrillic",
        text: "Съешь же ещё этих мягких французских булок, да выпей чаю.",
    },
    BuiltInPhrase {
        script: "armenian",
        text: "Բել դղյակի ձախ ժամն օֆ ազգությանը ցպահանջ չճշտած վնաս էր եւ փառք։",
    },
    BuiltInPhrase {
        script: "hebrew",
        text: "דג סקרן שט בים מאוכזב ולפתע מצא חברה",
    },
    BuiltInPhrase {
        script: "arabic",
        text: "صف خلق خود كمثل الشمس إذ بزغت يحظى الضجيع بها نجلاء معطار",
    },
    BuiltInPhrase {
        script: "devanagari",
        text: "ऋषियों को सताने वाले दुष्ट राक्षसों के राजा रावण का सर्वनाश करने वाले विष्णुवतार भगवान श्रीराम, अयोध्या के महाराज दशरथ के बड़े सपुत्र थे।",
    },
    BuiltInPhrase {
        script: "thai",
        text: "เป็นมนุษย์สุดประเสริฐเลิศคุณค่า",
    },
    BuiltInPhrase {
        script: "kana",
        text: "いろはにほへと　ちりぬるを　わかよたれそ　つねならむ",
    },
    BuiltInPhrase {
        script: "kana",
        text: "イロハニホヘト　チリヌルヲ　ワカヨタレソ　ツネナラム",
    },
    BuiltInPhrase {
        script: "hangul",
        text: "다람쥐 헌 쳇바퀴에 타고파",
    },
    BuiltInPhrase {
        script: "han",
        text: "天地玄黄，宇宙洪荒。日月盈昃，辰宿列张。",
    },
    BuiltInPhrase {
        script: "figures",
        text: "0123456789",
    },
];

/// The scripts that are read in columns, top to bottom.
pub const COLUMN_SCRIPTS: [&str; 3] = ["han", "kana", "hangul"];

/// One phrase as the page sets it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SamplePhrase {
    pub text: String,
    /// The script of a built-in phrase (`latin`, `han`, `figures`…). `None`
    /// for the person's own phrase.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script: Option<String>,
    /// Whether the person gave the phrase (`print phrases --set`).
    pub own: bool,
    /// The characters that the font does not draw yet. The page shows an
    /// empty box in place of each.
    pub missing: Vec<char>,
}

/// The phrases that a sample page sets, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SamplePhrases {
    pub phrases: Vec<SamplePhrase>,
    /// Whether these are the person's own phrases rather than the built-in ones.
    pub own: bool,
    /// Whether the phrases are for a page set in columns.
    pub vertical: bool,
    /// Something that the person should know about the choice, in plain
    /// words: a page in columns for a font that draws no script read in
    /// columns, for example.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// Every character that the font maps.
fn drawn(font: &Font) -> BTreeSet<char> {
    font.glyphs
        .values()
        .flat_map(|g| g.unicodes.iter().copied())
        .collect()
}

/// The characters of `text` that the font does not draw, each once, in the
/// order of the text. Spaces are never missing.
fn missing_in(text: &str, has: &BTreeSet<char>) -> Vec<char> {
    let mut missing = Vec::new();
    for c in text.chars() {
        if !c.is_whitespace() && !has.contains(&c) && !missing.contains(&c) {
            missing.push(c);
        }
    }
    missing
}

/// Whether the font draws enough of a built-in phrase for it to show the
/// font: at least half of its different letters.
fn covers(text: &str, has: &BTreeSet<char>) -> bool {
    let letters: BTreeSet<char> = text.chars().filter(|c| c.is_alphanumeric()).collect();
    let drawn = letters.iter().filter(|c| has.contains(c)).count();
    drawn > 0 && drawn * 2 >= letters.len()
}

fn built_in(phrase: &BuiltInPhrase, has: &BTreeSet<char>) -> SamplePhrase {
    SamplePhrase {
        text: phrase.text.to_owned(),
        script: Some(phrase.script.to_owned()),
        own: false,
        missing: missing_in(phrase.text, has),
    }
}

/// The built-in phrases that the font draws enough of, for a page set in
/// lines or in columns. A page in columns takes those of Han, kana and
/// Hangul. When the font draws none of these, it takes the others, and the
/// note says so.
pub fn built_in_phrases(font: &Font, vertical: bool) -> (Vec<SamplePhrase>, Option<String>) {
    let has = drawn(font);
    let fitting: Vec<&BuiltInPhrase> = BUILT_IN.iter().filter(|p| covers(p.text, &has)).collect();
    if !vertical {
        return (fitting.iter().map(|p| built_in(p, &has)).collect(), None);
    }
    let in_columns: Vec<SamplePhrase> = fitting
        .iter()
        .filter(|p| COLUMN_SCRIPTS.contains(&p.script))
        .map(|p| built_in(p, &has))
        .collect();
    if !in_columns.is_empty() {
        return (in_columns, None);
    }
    let note = (!fitting.is_empty()).then(|| {
        "The font draws no Han, kana or Hangul, the scripts that are read in columns. \
         The columns hold its other phrases, each letter standing upright under the one before."
            .to_owned()
    });
    (fitting.iter().map(|p| built_in(p, &has)).collect(), note)
}

/// The phrases that a sample page of `font` sets: the font's own phrases
/// when it has any, else the built-in ones for the scripts that it draws.
pub fn sample_phrases(font: &Font, vertical: bool) -> SamplePhrases {
    if !font.sample_phrases.is_empty() {
        let has = drawn(font);
        return SamplePhrases {
            phrases: font
                .sample_phrases
                .iter()
                .map(|text| SamplePhrase {
                    text: text.clone(),
                    script: None,
                    own: true,
                    missing: missing_in(text, &has),
                })
                .collect(),
            own: true,
            vertical,
            note: None,
        };
    }
    let (phrases, note) = built_in_phrases(font, vertical);
    SamplePhrases {
        phrases,
        own: false,
        vertical,
        note,
    }
}

/// The phrases as the font keeps them: each trimmed, the empty ones left
/// out. Refuses a phrase that holds a line break or a control character,
/// a phrase that is too long, and too many phrases.
pub fn clean_phrases<S: AsRef<str>>(phrases: &[S]) -> Result<Vec<String>> {
    let kept: Vec<String> = phrases
        .iter()
        .map(|p| p.as_ref().trim().to_owned())
        .filter(|p| !p.is_empty())
        .collect();
    if let Some(bad) = kept.iter().find(|p| p.chars().any(char::is_control)) {
        return Err(
            Error::new(ErrorCode::Validation, "a sample phrase is one line of text")
                .with_detail("phrase", bad.as_str())
                .with_hint("Give each phrase on a line of its own, without tabs or line breaks."),
        );
    }
    if let Some(long) = kept.iter().find(|p| p.chars().count() > MAX_PHRASE_CHARS) {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("a sample phrase holds at most {MAX_PHRASE_CHARS} characters"),
        )
        .with_detail("characters", long.chars().count())
        .with_hint("Split the text into shorter phrases."));
    }
    if kept.len() > MAX_PHRASES {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("a font keeps at most {MAX_PHRASES} sample phrases"),
        )
        .with_detail("phrases", kept.len())
        .with_hint("Keep the phrases that show the font best, and leave the rest out."));
    }
    Ok(kept)
}

/// The op that gives the font these phrases (an empty list returns it to
/// the built-in ones). `None` when the font already has exactly these.
pub fn set_phrases_op<S: AsRef<str>>(font: &Font, phrases: &[S]) -> Result<Option<Op>> {
    let phrases = clean_phrases(phrases)?;
    Ok((phrases != font.sample_phrases).then_some(Op::SetSamplePhrases { phrases }))
}

/// Check sizes in points: each above 0 and at most 400, and at least one.
pub fn validate_sizes(sizes: &[f64]) -> Result<()> {
    if sizes.is_empty() {
        return Err(Error::new(
            ErrorCode::Validation,
            "a sample page needs at least one size",
        )
        .with_hint("Pass sizes in points, as in `--sizes 72,36,12`."));
    }
    if let Some(bad) = sizes
        .iter()
        .find(|s| !(s.is_finite() && **s > 0.0 && **s <= 400.0))
    {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("{bad} pt is not a size that a page can print"),
        )
        .with_detail("size", *bad)
        .with_hint("Pass sizes in points above 0 and up to 400, as in `--sizes 72,36,12`."));
    }
    Ok(())
}

/// The pages of each style that `print sample --pages` keeps: single pages
/// and ranges of pages, counted from 1 within each style.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageChoice {
    /// Each range from its first page to its last, both kept.
    ranges: Vec<(usize, usize)>,
}

impl PageChoice {
    /// Read a list of pages and ranges, such as `1`, `1-3` or `1,4-5`.
    pub fn parse(spec: &str) -> Result<Self> {
        let refused = || {
            Error::new(
                ErrorCode::Usage,
                format!("`{spec}` is not a list of pages"),
            )
            .with_detail("pages", spec)
            .with_hint(
                "Count the pages from 1 within each style, as in `--pages 1`, `--pages 1-3` or `--pages 1,4`.",
            )
        };
        let number =
            |text: &str| -> Option<usize> { text.trim().parse::<usize>().ok().filter(|n| *n > 0) };
        let mut ranges = Vec::new();
        for part in spec.split(',') {
            let range = match part.split_once('-') {
                Some((first, last)) => (number(first), number(last)),
                None => (number(part), number(part)),
            };
            match range {
                (Some(first), Some(last)) if first <= last => ranges.push((first, last)),
                _ => return Err(refused()),
            }
        }
        Ok(PageChoice { ranges })
    }

    /// Whether the choice keeps page `number` of a style.
    pub fn keeps(&self, number: usize) -> bool {
        self.ranges
            .iter()
            .any(|(first, last)| (*first..=*last).contains(&number))
    }

    /// The highest page that the choice names.
    pub fn last(&self) -> usize {
        self.ranges.iter().map(|(_, last)| *last).max().unwrap_or(0)
    }
}

/// The styles that `print sample --styles` names, in the family's order and
/// each once. A name matches in any case. An empty list keeps every style.
pub fn choose_styles<S: AsRef<str>>(family: &[String], asked: &[S]) -> Result<Vec<String>> {
    let asked: Vec<&str> = asked
        .iter()
        .map(|a| a.as_ref().trim())
        .filter(|a| !a.is_empty())
        .collect();
    if asked.is_empty() {
        return Ok(family.to_vec());
    }
    if let Some(unknown) = asked
        .iter()
        .find(|a| !family.iter().any(|s| s.eq_ignore_ascii_case(a)))
    {
        return Err(Error::new(
            ErrorCode::NotFound,
            format!("the family has no style named `{unknown}`"),
        )
        .with_detail("styles", family.join(", "))
        .with_hint(format!(
            "The family's styles are {}. Name one or more of them, as in `--styles {}`.",
            family.join(", "),
            family.first().map_or("Regular", String::as_str)
        )));
    }
    Ok(family
        .iter()
        .filter(|s| asked.iter().any(|a| s.eq_ignore_ascii_case(a)))
        .cloned()
        .collect())
}

// Why not the CLI or the UI: the CLI test sets the pages of real fonts. This test fixes the
// rule that picks a built-in phrase at its edge, half the letters drawn, which no template meets.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_phrase_is_kept_when_half_its_letters_are_drawn() {
        let has: BTreeSet<char> = "abc".chars().collect();
        assert!(covers("abcd", &has));
        assert!(!covers("abcdefg", &has));
        assert!(!covers("…", &has));
        assert_eq!(missing_in("ab dd.", &has), vec!['d', '.']);
    }
}
