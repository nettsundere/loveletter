//! How shipping fonts kern their own `fi` and `fl`: the same as the letters
//! at the two ends of the ligature, or not. This is the evidence for kerning
//! a ligature of letters by its outer letters. For every pair of the
//! ligature with a letter or a mark, the lab reads the font's table. It
//! compares the value with the same pair of the plain letter at that end
//! (f at the start, i or l at the end).
//!
//! `-- --ligatures`: every system font that draws `ﬁ` or `ﬂ` and kerns.

use std::path::PathBuf;

use loveletter_compile::import_ttf;
use loveletter_font::{Font, kern_value, template};

fn judged(c: char) -> bool {
    c.is_alphabetic() || ".,:;'\"«»()-!?‘’“”…–—".contains(c)
}

/// The tally for one side, over the pairs where the ligature or its letter
/// is kerned. Each pair falls into one of four counts:
/// - the same value;
/// - both kerned, with different values;
/// - only the letter kerned;
/// - only the ligature kerned.
#[derive(Default, Clone, Copy)]
struct Tally {
    same: usize,
    differ: usize,
    letter_only: usize,
    ligature_only: usize,
}

impl Tally {
    fn all(self) -> usize {
        self.same + self.differ + self.letter_only + self.ligature_only
    }

    fn add(&mut self, letter: f64, ligature: f64) {
        if letter == 0.0 && ligature == 0.0 {
            return;
        }
        if (letter - ligature).abs() <= 1.0 {
            self.same += 1;
        } else if letter == 0.0 {
            self.ligature_only += 1;
        } else if ligature == 0.0 {
            self.letter_only += 1;
        } else {
            self.differ += 1;
        }
    }
}

fn name_of(font: &Font, c: char) -> Option<&str> {
    font.glyphs
        .values()
        .find(|g| g.unicodes.contains(&c) && !g.outline.is_empty())
        .map(|g| g.name.as_str())
}

pub fn run() {
    let mut chars: Vec<char> = ["latin-basic", "cyrillic-basic"]
        .iter()
        .flat_map(|t| template::builtin(t).unwrap().glyphs)
        .flat_map(|g| g.unicodes)
        .filter(|c| judged(*c))
        .collect();
    chars.extend(['ﬁ', 'ﬂ']);
    chars.sort_unstable();
    chars.dedup();
    let mut files: Vec<PathBuf> = Vec::new();
    for dir in [
        "/System/Library/Fonts",
        "/System/Library/Fonts/Supplemental",
    ] {
        if let Ok(entries) = std::fs::read_dir(dir) {
            files.extend(entries.flatten().map(|e| e.path()));
        }
    }
    files.sort();
    let (mut read, mut with_ligature) = (0usize, 0usize);
    // [the left side, the right side] over every font.
    let mut total = [Tally::default(); 2];
    let mut as_letters = [0usize; 2];
    let mut judged_fonts = [0usize; 2];
    for path in files {
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        let Ok(imported) = import_ttf(&bytes, 0, Some(&chars), None, None) else {
            continue;
        };
        if imported.pairs < 50 {
            continue;
        }
        read += 1;
        let font = imported.font;
        let ligatures: Vec<(&str, char, char)> = [('ﬁ', 'f', 'i'), ('ﬂ', 'f', 'l')]
            .into_iter()
            .filter_map(|(lig, first, last)| Some((name_of(&font, lig)?, first, last)))
            .collect();
        if ligatures.is_empty() {
            continue;
        }
        with_ligature += 1;
        let others: Vec<&str> = font
            .glyphs
            .values()
            .filter(|g| !g.outline.is_empty() && !g.unicodes.is_empty())
            .map(|g| g.name.as_str())
            .collect();
        let mut font_tally = [Tally::default(); 2];
        for (ligature, first, last) in &ligatures {
            let (Some(first), Some(last)) = (name_of(&font, *first), name_of(&font, *last)) else {
                continue;
            };
            for other in &others {
                // The left side: the glyph that stands before the ligature, and before f.
                font_tally[0].add(
                    kern_value(&font, other, first),
                    kern_value(&font, other, ligature),
                );
                // The right side: the glyph that follows the ligature, and follows i or l.
                font_tally[1].add(
                    kern_value(&font, last, other),
                    kern_value(&font, ligature, other),
                );
            }
        }
        for side in 0..2 {
            let t = font_tally[side];
            if t.all() == 0 {
                continue;
            }
            judged_fonts[side] += 1;
            if t.same * 10 >= t.all() * 9 {
                as_letters[side] += 1;
            }
            total[side].same += t.same;
            total[side].differ += t.differ;
            total[side].letter_only += t.letter_only;
            total[side].ligature_only += t.ligature_only;
        }
        if std::env::var("ROWS").is_ok() {
            println!(
                "{:<36} left side: same {:>3} differ {:>3} letter only {:>3} ligature only {:>3} | right side: same {:>3} differ {:>3} letter only {:>3} ligature only {:>3}",
                format!("{} {}", imported.family, imported.style),
                font_tally[0].same,
                font_tally[0].differ,
                font_tally[0].letter_only,
                font_tally[0].ligature_only,
                font_tally[1].same,
                font_tally[1].differ,
                font_tally[1].letter_only,
                font_tally[1].ligature_only
            );
        }
    }
    println!("{read} fonts with kerning read; {with_ligature} draw ﬁ or ﬂ under their code points");
    for (side, label) in [
        "the left side (what stands before: as f)",
        "the right side (what follows: as i or l)",
    ]
    .iter()
    .enumerate()
    {
        let t = total[side];
        let all = t.all().max(1) as f64;
        println!(
            "  {label}: {} pairs where either is kerned; the same kern {:.0}%, both kerned differently {:.0}%, only the letter {:.0}%, only the ligature {:.0}%; {} of {} fonts kern the ligature as the letter on nine pairs in ten",
            t.all(),
            100.0 * t.same as f64 / all,
            100.0 * t.differ as f64 / all,
            100.0 * t.letter_only as f64 / all,
            100.0 * t.ligature_only as f64 / all,
            as_letters[side],
            judged_fonts[side]
        );
    }
}
