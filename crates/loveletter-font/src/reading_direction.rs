//! Which way a script reads.
//!
//! Direction is a property of the text, not of the font: a run of Arabic
//! reads right to left in any font, and a run of Latin reads left to right.
//! The table below names the right-to-left scripts. A shaping engine makes
//! the same split when it segments a buffer. With the table, the layout can
//! order a line the way that the engine will draw it.
//!
//! The ranges are the Unicode blocks whose letters have bidi class `R` or
//! `AL`. They are written as inclusive code point ranges, so the test is one
//! lookup.

/// The way a line of text reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    LeftToRight,
    RightToLeft,
}

/// The scripts that read right to left, as inclusive code point ranges.
const RIGHT_TO_LEFT: &[(u32, u32)] = &[
    // Hebrew, and the Hebrew presentation forms.
    (0x0590, 0x05FF),
    (0xFB1D, 0xFB4F),
    // Arabic, its supplements, and the Arabic presentation forms.
    (0x0600, 0x06FF),
    (0x0750, 0x077F),
    (0x0870, 0x089F),
    (0x08A0, 0x08FF),
    (0xFB50, 0xFDFF),
    (0xFE70, 0xFEFF),
    (0x1EE00, 0x1EEFF),
    // Syriac, and the Syriac supplement.
    (0x0700, 0x074F),
    (0x0860, 0x086F),
    // Thaana, N'Ko, Samaritan, Mandaic.
    (0x0780, 0x07BF),
    (0x07C0, 0x07FF),
    (0x0800, 0x083F),
    (0x0840, 0x085F),
    // Adlam, Mende Kikakui.
    (0x1E900, 0x1E95F),
    (0x1E800, 0x1E8DF),
    // The historic scripts that Unicode classes as right to left.
    (0x10840, 0x1085F),
    (0x10860, 0x1087F),
    (0x10880, 0x108AF),
    (0x108E0, 0x108FF),
    (0x10900, 0x1091F),
    (0x10920, 0x1093F),
    (0x10A00, 0x10A5F),
    (0x10A60, 0x10A7F),
    (0x10A80, 0x10A9F),
    (0x10AC0, 0x10AFF),
    (0x10B00, 0x10B3F),
    (0x10B40, 0x10B5F),
    (0x10B60, 0x10B7F),
    (0x10B80, 0x10BAF),
    (0x10C00, 0x10C4F),
    (0x10C80, 0x10CFF),
    (0x10D00, 0x10D3F),
    (0x10E60, 0x10E7E),
    (0x10E80, 0x10EBF),
    (0x10F00, 0x10F2F),
    (0x10F30, 0x10F6F),
    (0x10F70, 0x10FAF),
    (0x10FB0, 0x10FDF),
    (0x10FE0, 0x10FFF),
];

/// Whether the script that this character belongs to reads right to left.
pub fn reads_right_to_left(ch: char) -> bool {
    let cp = ch as u32;
    RIGHT_TO_LEFT
        .iter()
        .any(|(first, last)| cp >= *first && cp <= *last)
}

/// The direction of a line, taken from the first character whose script has
/// a direction. A shaping engine uses the same rule to set a buffer's
/// direction. The function skips characters with no direction of their own
/// (spaces, punctuation, digits, symbols). A line made only of them reads
/// left to right.
pub fn line_direction(text: &str) -> Direction {
    for ch in text.chars() {
        if is_number_digit(ch) {
            continue;
        }
        if reads_right_to_left(ch) {
            return Direction::RightToLeft;
        }
        if ch.is_alphabetic() {
            return Direction::LeftToRight;
        }
    }
    Direction::LeftToRight
}

/// Whether `c` is a digit that numbers are written with: the European
/// digits, the Arabic-Indic ones (٠–٩) and the extended Arabic-Indic ones
/// (۰–۹).
pub fn is_number_digit(c: char) -> bool {
    c.is_ascii_digit() || matches!(u32::from(c), 0x0660..=0x0669 | 0x06F0..=0x06F9)
}

/// The marks that stay inside a number when a digit stands on either side:
/// the decimal and thousands separators, the colon of a time, the slash of
/// a date (Unicode's common separators), the Arabic decimal and thousands
/// separators.
fn separates_digits(c: char) -> bool {
    matches!(c, '.' | ',' | ':' | '/' | '\u{A0}' | '\u{66B}' | '\u{66C}')
}

/// The stretches of a line that are numbers, by position in `chars`: runs of
/// digits and the separators between them. A number reads left to right in
/// any line, as the bidirectional algorithm in every text engine requires
/// (`1234` in an Arabic sentence reads from its left). So
/// [`directional_runs`] gives each of these stretches a level of its own.
pub fn number_runs(chars: &[char]) -> Vec<std::ops::Range<usize>> {
    let mut runs = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if !is_number_digit(chars[i]) {
            i += 1;
            continue;
        }
        let start = i;
        let mut end = i + 1;
        while end < chars.len() {
            if is_number_digit(chars[end]) {
                end += 1;
            } else if separates_digits(chars[end])
                && chars.get(end + 1).is_some_and(|c| is_number_digit(*c))
            {
                end += 2;
            } else {
                break;
            }
        }
        if end - start > 1 {
            runs.push(start..end);
        }
        i = end;
    }
    runs
}

/// A stretch of a line that reads one way: the positions of its characters
/// in the line's `chars`, and its embedding level, as the bidirectional
/// algorithm (Unicode Standard Annex #9) resolves it. An even level reads
/// left to right and an odd one right to left.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirectionalRun {
    pub chars: std::ops::Range<usize>,
    pub level: u8,
}

impl DirectionalRun {
    /// The way that the run reads.
    pub fn direction(&self) -> Direction {
        if self.level % 2 == 1 {
            Direction::RightToLeft
        } else {
            Direction::LeftToRight
        }
    }
}

/// How a character takes part in the bidirectional algorithm.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Class {
    /// A letter of a script written left to right.
    Left,
    /// A letter of a script written right to left.
    Right,
    /// A digit, or a separator between digits.
    Number,
    /// A space, a punctuation mark, a symbol: it reads the way of the letters
    /// around it.
    Neutral,
}

/// The directional runs of a line, in the order that the text is written.
///
/// This is the bidirectional algorithm for a line of plain text, with no
/// explicit embedding controls. The paragraph reads the way of its first
/// letter. A letter of a right-to-left script stands at level 1. A letter of
/// a left-to-right script stands at the paragraph's level (0) or, in a
/// right-to-left paragraph, at level 2. A number stands at level 2 after a
/// right-to-left letter, so that it reads left to right inside the run,
/// and reads as a left-to-right letter after one of those. A mark takes the
/// class of the character before it (`is_mark` names the marks). A neutral
/// takes the direction of the letters on both sides of it when they agree,
/// else the paragraph's. A text engine that draws the line resolves the same
/// levels (rules P2, W1, W2, W7, N1, N2, I1 and I2 of the annex), so a run
/// laid out in its own direction, and the runs placed by
/// [`drawing_order`], stand where the engine puts them.
pub fn directional_runs(chars: &[char], is_mark: &dyn Fn(char) -> bool) -> Vec<DirectionalRun> {
    if chars.is_empty() {
        return Vec::new();
    }
    let mut in_number = vec![false; chars.len()];
    for run in number_runs(chars) {
        in_number[run].fill(true);
    }
    let mut classes: Vec<Class> = Vec::with_capacity(chars.len());
    for (i, &ch) in chars.iter().enumerate() {
        let class = if in_number[i] || is_number_digit(ch) {
            Class::Number
        } else if reads_right_to_left(ch) {
            Class::Right
        } else if is_mark(ch) {
            classes.last().copied().unwrap_or(Class::Neutral)
        } else if ch.is_alphabetic() {
            Class::Left
        } else {
            Class::Neutral
        };
        classes.push(class);
    }
    let paragraph = classes
        .iter()
        .find_map(|c| match c {
            Class::Right => Some(Direction::RightToLeft),
            Class::Left => Some(Direction::LeftToRight),
            _ => None,
        })
        .unwrap_or(Direction::LeftToRight);
    let right_to_left = paragraph == Direction::RightToLeft;
    // A number after a left-to-right letter reads as one (W7). After a
    // right-to-left letter, or at the start of a right-to-left paragraph, it
    // stays a number, and sways the neutrals around it as a right-to-left
    // letter would.
    let mut last_letter = paragraph;
    for class in classes.iter_mut() {
        match class {
            Class::Left => last_letter = Direction::LeftToRight,
            Class::Right => last_letter = Direction::RightToLeft,
            Class::Number if last_letter == Direction::LeftToRight => *class = Class::Left,
            _ => {}
        }
    }
    // The direction that a neutral's neighbour pulls it toward: a number pulls
    // as a right-to-left letter does (N1).
    let side = |class: Class| match class {
        Class::Left => Some(Direction::LeftToRight),
        Class::Right | Class::Number => Some(Direction::RightToLeft),
        Class::Neutral => None,
    };
    let level_of = |class: Class, direction: Direction| -> u8 {
        match (class, direction) {
            (Class::Number, _) => 2,
            (_, Direction::RightToLeft) => 1,
            (_, Direction::LeftToRight) if right_to_left => 2,
            (_, Direction::LeftToRight) => 0,
        }
    };
    let mut levels: Vec<u8> = Vec::with_capacity(chars.len());
    let mut i = 0;
    while i < classes.len() {
        if let Some(direction) = side(classes[i]) {
            levels.push(level_of(classes[i], direction));
            i += 1;
            continue;
        }
        let start = i;
        while i < classes.len() && side(classes[i]).is_none() {
            i += 1;
        }
        let before = start.checked_sub(1).and_then(|j| side(classes[j]));
        let after = classes.get(i).copied().and_then(side);
        let direction = match (before.unwrap_or(paragraph), after.unwrap_or(paragraph)) {
            (b, a) if b == a => b,
            _ => paragraph,
        };
        levels.extend(std::iter::repeat_n(
            level_of(Class::Neutral, direction),
            i - start,
        ));
    }
    let mut runs: Vec<DirectionalRun> = Vec::new();
    for (i, &level) in levels.iter().enumerate() {
        match runs.last_mut() {
            Some(run) if run.level == level => run.chars.end = i + 1,
            _ => runs.push(DirectionalRun {
                chars: i..i + 1,
                level,
            }),
        }
    }
    runs
}

/// The order in which a text engine draws the runs, from the left of the line
/// to its right (rule L2 of the annex): from the highest level down to 1,
/// every sequence of runs at that level or above is turned round. Each run
/// is then set in its own direction, so the glyphs of a right-to-left run
/// stand with the first written one rightmost.
pub fn drawing_order(runs: &[DirectionalRun]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..runs.len()).collect();
    let highest = runs.iter().map(|r| r.level).max().unwrap_or(0);
    for level in (1..=highest).rev() {
        let mut i = 0;
        while i < order.len() {
            if runs[order[i]].level < level {
                i += 1;
                continue;
            }
            let start = i;
            while i < order.len() && runs[order[i]].level >= level {
                i += 1;
            }
            order[start..i].reverse();
        }
    }
    order
}

// Why not the CLI or the UI: the CLI test checks the drawn line against Core Text. These tests
// fix the run levels and the characters of a number, which no reply shows.
#[cfg(test)]
mod tests {
    use super::*;

    // This test fixes which characters make a number.
    #[test]
    fn a_number_is_its_digits_and_the_separators_between_them() {
        let chars: Vec<char> = "ب ١٢٣ و 3.14, ٥".chars().collect();
        let runs = number_runs(&chars);
        assert_eq!(runs, [2..5, 8..12]);
    }

    fn levels(text: &str) -> Vec<(String, u8)> {
        let chars: Vec<char> = text.chars().collect();
        directional_runs(&chars, &|_| false)
            .iter()
            .map(|r| (chars[r.chars.clone()].iter().collect(), r.level))
            .collect()
    }

    fn drawn(text: &str) -> Vec<String> {
        let chars: Vec<char> = text.chars().collect();
        let runs = directional_runs(&chars, &|_| false);
        drawing_order(&runs)
            .into_iter()
            .map(|i| {
                let run: String = chars[runs[i].chars.clone()].iter().collect();
                match runs[i].direction() {
                    Direction::LeftToRight => run,
                    Direction::RightToLeft => run.chars().rev().collect(),
                }
            })
            .collect()
    }

    // This test fixes the levels that the runs take, which no engine reports.
    #[test]
    fn a_line_that_reads_both_ways_is_split_at_its_letters_and_its_numbers() {
        // One direction: one run, whatever is in it.
        assert_eq!(levels("hello 123"), [("hello 123".to_owned(), 0)]);
        assert_eq!(levels("كتاب"), [("كتاب".to_owned(), 1)]);
        assert_eq!(levels("   "), [("   ".to_owned(), 0)]);
        // A space between two directions takes the paragraph's.
        assert_eq!(
            levels("hello كتاب"),
            [("hello ".to_owned(), 0), ("كتاب".to_owned(), 1)]
        );
        assert_eq!(
            levels("كتاب hello"),
            [("كتاب ".to_owned(), 1), ("hello".to_owned(), 2)]
        );
        // A number after an Arabic word reads left to right inside the
        // Arabic run; after a Latin word it is part of the Latin run.
        assert_eq!(
            levels("abc كتاب ١٢٣ def"),
            [
                ("abc ".to_owned(), 0),
                ("كتاب ".to_owned(), 1),
                ("١٢٣".to_owned(), 2),
                (" def".to_owned(), 0),
            ]
        );
        assert_eq!(
            levels("كتاب 3.14 hello"),
            [
                ("كتاب ".to_owned(), 1),
                ("3.14".to_owned(), 2),
                (" ".to_owned(), 1),
                ("hello".to_owned(), 2),
            ]
        );
        // A line that starts with digits reads the way of its first letter.
        assert_eq!(levels("١٢٣ hello"), [("١٢٣ hello".to_owned(), 0)]);
        // A vowel mark stays with its letter.
        let chars: Vec<char> = "a\u{301} كتاب".chars().collect();
        let runs = directional_runs(&chars, &|c| c == '\u{301}');
        assert_eq!(runs[0].chars, 0..3);
    }

    #[test]
    fn the_runs_are_drawn_as_a_text_engine_orders_them() {
        assert_eq!(drawn("hello كتاب"), ["hello ", "باتك"]);
        assert_eq!(drawn("كتاب hello"), ["hello", " باتك"]);
        assert_eq!(drawn("abc كتاب ١٢٣ def"), ["abc ", "١٢٣", " باتك", " def"]);
        assert_eq!(drawn("كتاب ١٢٣ hello"), ["hello", " ", "١٢٣", " باتك"]);
    }
}
