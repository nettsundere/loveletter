//! Facts about Han characters from the Unicode Character Database (Unihan,
//! under the Unicode License v3, which is compatible with MIT):
//!
//! - the 通用规范汉字表 (2013) and its three levels;
//! - how often each character is read (现代汉语频率词典, Unihan's
//!   `kHanyuPinlu`);
//! - its radical, residual and total strokes;
//! - its simplified and traditional forms.
//!
//! The facts ship with the crate in `unihan.txt`, with its licence at the
//! top. `cargo xtask unihan` writes the file from the Unicode files, so no
//! font ever needs a download.
//!
//! Unihan's old `kFrequency` bands were removed from the database in Unicode
//! 16. The counts of `kHanyuPinlu` order the characters instead, and the
//! levels of the standard table order the characters that it did not count.
//!
//! Japan's and Korea's lists come from Unihan too: the 2,136 常用漢字 (2010,
//! `kJoyoKanji`), the 人名用漢字 (`kJinmeiyoKanji`) and the 1,800 교육용 기초
//! 한자 (2007, `kKoreanEducationHanja`). Unihan has neither a Japanese
//! frequency nor the school grades of either list (`kGradeLevel` belongs to
//! Hong Kong). So those lists are ordered fewest strokes first.

use std::collections::HashMap;
use std::sync::OnceLock;

const DATA: &str = include_str!("unihan.txt");

/// The Unicode version that the facts come from.
pub const UNICODE_VERSION: &str = "18.0.0";

/// The source of a character's facts, for a reply.
pub const SOURCE: &str = "Unihan 18.0.0 (Unicode License v3): kHanyuPinlu counts (现代汉语频率词典) for the frequency order, kTGH for the 通用规范汉字表 (2013) levels, kRSUnicode, kTotalStrokes, kSimplifiedVariant and kTraditionalVariant";

/// Where Japan's lists come from, for a reply.
pub const JAPANESE_SOURCE: &str = "Unihan 18.0.0 (Unicode License v3): kJoyoKanji for the 常用漢字 (2010), kJinmeiyoKanji for the 人名用漢字, kTotalStrokes for the order (fewest strokes first: Unihan carries no Japanese frequency and no school grade); the kana are the kana template's";

/// Where Korea's lists come from, for a reply.
pub const KOREAN_SOURCE: &str = "KS X 1001 for the 2,350 Hangul syllables Korean text uses; Unihan 18.0.0 (Unicode License v3) kKoreanEducationHanja for the 1,800 교육용 기초 한자 (2007), kTotalStrokes for their order (fewest strokes first: Unihan carries no grade)";

/// The size of the 常用漢字 and of the 교육용 기초 한자.
pub const JOYO_SIZE: usize = 2136;
pub const KOREAN_EDUCATION_SIZE: usize = 1800;

/// The size of each level of the 通用规范汉字表: 3500, 3000 and 1605.
pub const LEVEL_SIZES: [usize; 3] = [3500, 3000, 1605];

/// One character's facts.
#[derive(Debug, Clone, PartialEq)]
pub struct HanFacts {
    pub ch: char,
    /// How often it was read: the sum of the counts of its readings. `None`
    /// for a character that the frequency dictionary did not count.
    pub count: Option<u32>,
    /// Its place in the 通用规范汉字表; `None` for a traditional form.
    pub serial: Option<u16>,
    /// Its radical number, with `'` after it for a simplified radical
    /// (`149'` is 讠).
    pub radical: String,
    /// Strokes beyond the radical.
    pub residual_strokes: i8,
    pub strokes: u8,
    /// Its traditional forms. The character itself is among them when
    /// traditional text uses it too (后: 后 後). Empty when it has none.
    pub traditional: Vec<char>,
    /// Its simplified forms, for a traditional one.
    pub simplified: Vec<char>,
    /// One of the 常用漢字 as the list prints it.
    pub joyo: bool,
    /// For another encoding of one of the 常用漢字 (剥), the form that the
    /// list prints (剝).
    pub joyo_form: Option<char>,
    /// One of the 人名用漢字.
    pub jinmeiyo: bool,
    /// One of Korea's 1,800 교육용 기초 한자.
    pub korean_education: bool,
}

impl HanFacts {
    /// Its level in the 通用规范汉字表: 1 (the 3500 in common use), 2 or 3.
    pub fn level(&self) -> Option<u8> {
        self.serial.map(|s| match s {
            0..=3500 => 1,
            3501..=6500 => 2,
            _ => 3,
        })
    }

    /// Whether it is a traditional form outside the standard table.
    pub fn is_traditional(&self) -> bool {
        self.serial.is_none() && !self.simplified.is_empty()
    }

    /// Whether it is a simplified form that has a distinct traditional one
    /// (们, not 的). Such characters tell a simplified font from a
    /// traditional one.
    pub fn is_simplified(&self) -> bool {
        self.serial.is_some() && self.traditional.iter().any(|t| *t != self.ch)
    }
}

/// Every fact, parsed once.
struct Facts {
    rows: Vec<HanFacts>,
    by_char: HashMap<char, usize>,
    radicals: HashMap<String, char>,
    /// The standard characters, most frequent first. The characters that the
    /// dictionary counted come first, by their count. The rest follow by
    /// level and place.
    ranked: Vec<char>,
    /// The 常用漢字, 人名用漢字 and 교육용 기초 한자, fewest strokes first.
    joyo: Vec<char>,
    jinmeiyo: Vec<char>,
    korean_education: Vec<char>,
}

fn parse() -> Facts {
    let mut rows = Vec::new();
    let mut radicals = HashMap::new();
    for line in DATA.lines().filter(|l| !l.starts_with('#')) {
        let fields: Vec<&str> = line.split('\t').collect();
        match fields[..] {
            ["r", number, unified] => {
                if let Some(c) = unified.chars().next() {
                    radicals.insert(number.to_owned(), c);
                }
            }
            [
                "c",
                ch,
                count,
                serial,
                rs,
                strokes,
                traditional,
                simplified,
                lists,
            ] => {
                let Some(ch) = ch.chars().next() else {
                    continue;
                };
                let (radical, residual) = rs.split_once('.').unwrap_or((rs, "0"));
                let joyo_form = lists
                    .strip_prefix('j')
                    .and_then(|rest| rest.chars().next())
                    .filter(|c| !c.is_ascii());
                rows.push(HanFacts {
                    ch,
                    count: count.parse().ok(),
                    serial: serial.parse().ok(),
                    radical: radical.to_owned(),
                    residual_strokes: residual.parse().unwrap_or(0),
                    strokes: strokes.parse().unwrap_or(0),
                    traditional: traditional.chars().collect(),
                    simplified: simplified.chars().collect(),
                    joyo: lists.starts_with('j') && joyo_form.is_none(),
                    joyo_form,
                    jinmeiyo: lists.contains('n'),
                    korean_education: lists.contains('k'),
                });
            }
            // The file is part of the crate, and its unit test reads every
            // line. A line of any other shape is skipped rather than trusted.
            _ => {}
        }
    }
    let by_char = rows.iter().enumerate().map(|(i, r)| (r.ch, i)).collect();
    let mut standard: Vec<&HanFacts> = rows.iter().filter(|r| r.serial.is_some()).collect();
    standard.sort_by_key(|r| {
        (
            std::cmp::Reverse(r.count.unwrap_or(0)),
            r.serial.unwrap_or(u16::MAX),
        )
    });
    let ranked = standard.iter().map(|r| r.ch).collect();
    let by_strokes = |pick: fn(&HanFacts) -> bool| -> Vec<char> {
        let mut list: Vec<&HanFacts> = rows.iter().filter(|r| pick(r)).collect();
        list.sort_by_key(|r| (r.strokes, r.ch));
        list.iter().map(|r| r.ch).collect()
    };
    let joyo = by_strokes(|r| r.joyo);
    let jinmeiyo = by_strokes(|r| r.jinmeiyo);
    let korean_education = by_strokes(|r| r.korean_education);
    Facts {
        rows,
        by_char,
        radicals,
        ranked,
        joyo,
        jinmeiyo,
        korean_education,
    }
}

fn facts_table() -> &'static Facts {
    static FACTS: OnceLock<Facts> = OnceLock::new();
    FACTS.get_or_init(parse)
}

/// The facts of one character, if it is in the standard table or is a
/// traditional form of a character there.
pub fn facts(c: char) -> Option<&'static HanFacts> {
    let t = facts_table();
    t.by_char.get(&c).map(|i| &t.rows[*i])
}

/// The 8105 characters of the 通用规范汉字表, most frequent first.
pub fn ranked() -> &'static [char] {
    &facts_table().ranked
}

/// The 2,136 常用漢字 as the list prints them, fewest strokes first.
pub fn joyo() -> &'static [char] {
    &facts_table().joyo
}

/// The 人名用漢字, fewest strokes first.
pub fn jinmeiyo() -> &'static [char] {
    &facts_table().jinmeiyo
}

/// Korea's 1,800 교육용 기초 한자, fewest strokes first.
pub fn korean_education() -> &'static [char] {
    &facts_table().korean_education
}

/// The other encodings of those 常用漢字 that the list prints in a different
/// form, each with the printed form: 剥 for 剝, 叱 for 𠮟, 填 for 塡, 頬 for 頰.
pub fn joyo_other_encodings() -> impl Iterator<Item = (char, char)> {
    facts_table()
        .rows
        .iter()
        .filter_map(|r| Some((r.ch, r.joyo_form?)))
}

/// The ideograph formed from a radical alone (`85` 水, `149'` 讠).
pub fn radical_char(radical: &str) -> Option<char> {
    facts_table().radicals.get(radical).copied()
}

/// How many characters the frequency dictionary counted. The frequency order
/// is measured up to that many characters. Beyond them, it follows the levels
/// of the standard.
pub fn counted() -> usize {
    facts_table()
        .rows
        .iter()
        .filter(|r| r.count.is_some())
        .count()
}

// Why not the CLI or the UI: the licence notice and the number of rows belong to the shipped
// data file, and no reply shows the data whole.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_data_carries_its_licence_and_every_standard_character() {
        assert!(DATA.contains("UNICODE LICENSE V3"));
        assert!(DATA.contains("Permission is hereby granted, free of charge"));
        assert!(DATA.contains(&format!("Database {UNICODE_VERSION}")));
        assert_eq!(ranked().len(), LEVEL_SIZES.iter().sum::<usize>());
        let lines = DATA.lines().filter(|l| !l.starts_with('#')).count();
        assert_eq!(
            lines,
            facts_table().rows.len() + facts_table().radicals.len(),
            "a line of unihan.txt was not read"
        );
        assert_eq!(ranked()[0], '的');
        let de = facts('的').unwrap_or_else(|| unreachable!());
        assert_eq!(
            (de.radical.as_str(), de.residual_strokes, de.strokes),
            ("106", 3, 8)
        );
        assert_eq!(de.level(), Some(1));
        assert_eq!(radical_char("149'"), Some('讠'));
        assert_eq!(facts('們').map(|f| f.simplified.clone()), Some(vec!['们']));
        assert!(facts('们').is_some_and(HanFacts::is_simplified));
        assert!(facts('們').is_some_and(HanFacts::is_traditional));
        assert_eq!(joyo().len(), JOYO_SIZE);
        assert_eq!(korean_education().len(), KOREAN_EDUCATION_SIZE);
        assert_eq!(joyo()[0], '一');
        assert!(facts('気').is_some_and(|f| f.joyo && !f.is_traditional()));
        assert!(facts('學').is_some_and(|f| f.korean_education));
        assert!(facts('乘').is_some_and(|f| f.jinmeiyo));
        assert_eq!(joyo_other_encodings().count(), 4);
        assert!(joyo_other_encodings().any(|(c, form)| (c, form) == ('剥', '剝')));
    }
}
