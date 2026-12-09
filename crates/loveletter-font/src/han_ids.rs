//! The structures of the Han characters, as ideographic description
//! sequences (海 is ⿰氵每). They ship with the crate, so that
//! `font compose --han` can compose a set without a file of the person's own.
//!
//! The sequences are Henry Chan's (<https://github.com/hfhchan/ids>, his own
//! work under the MIT License, whose notice is kept at the top of
//! `han_ids.txt`). `cargo xtask han-ids` writes the file again. It keeps the
//! characters of the CJK Unified Ideographs block (U+4E00–U+9FFF), every
//! character that the Unihan data names ([`crate::unihan`]: China's 8,105,
//! their traditional forms, Japan's and Korea's lists, in whatever block,
//! 䏝 in Extension A and 𬉼 in Extension E among them), and the parts that
//! those characters are built from. A character of these that the file
//! neither decomposes nor leaves whole has no row (乱 has a part that Unicode
//! cannot encode, and 㧐 is not in the file at all). Unless the supplement
//! below decomposes it, `font compose --han` reports such a character as
//! having no structure.
//!
//! `han_ids_extra.txt` is the tool's own supplement, encoded by hand. It
//! holds two kinds of rows:
//!
//! - the characters of the block that hfhchan leaves whole, written by hand
//!   with GlyphWiki and CHISE as references only, so that
//!   `font compose --han` composes them too, and 24 characters of China's
//!   8,105 that the file has no structure for (㧐 is 扌 beside 双);
//! - corrected rows of `han_ids.txt` that were found to compose a different
//!   character.
//!
//! A character that the file leaves whole (一, 王: a part of its own) has a
//! row whose structure is the character itself. It has no structure: it is
//! drawn, not composed.

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use crate::han_compose::StructureLine;
use crate::han_structure::{Node, Structure};
use crate::model::{Font, Position};

const DATA: &str = include_str!("han_ids.txt");
const EXTRA: &str = include_str!("han_ids_extra.txt");

/// The source of the structures, for a reply.
pub const SOURCE: &str = "hfhchan/ids by Henry Chan (release 2024-01-12, MIT License), and the tool's own hand-encoded supplement (han_ids_extra.txt)";

/// The rows of both files, `han_ids.txt` first: each character with its
/// structure, or with itself when it is drawn whole.
fn rows() -> impl Iterator<Item = (char, &'static str)> {
    DATA.lines()
        .chain(EXTRA.lines())
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| {
            let (ch, ids) = l.split_once('\t')?;
            let mut chars = ch.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) => Some((c, ids)),
                _ => None,
            }
        })
}

/// Whether a row's structure is its character itself: drawn whole.
fn is_whole_row(c: char, ids: &str) -> bool {
    ids.chars().eq([c])
}

/// The structures. A row of the supplement replaces the row of
/// `han_ids.txt` that it corrects, because it comes later.
fn table() -> &'static HashMap<char, &'static str> {
    static TABLE: OnceLock<HashMap<char, &'static str>> = OnceLock::new();
    TABLE.get_or_init(|| rows().filter(|(c, ids)| !is_whole_row(*c, ids)).collect())
}

/// The characters drawn whole. A character that the supplement decomposes
/// (丆, whole in `han_ids.txt`) is not among them.
fn whole_table() -> &'static HashSet<char> {
    static WHOLE: OnceLock<HashSet<char>> = OnceLock::new();
    WHOLE.get_or_init(|| {
        rows()
            .filter(|(c, ids)| is_whole_row(*c, ids) && !table().contains_key(c))
            .map(|(c, _)| c)
            .collect()
    })
}

/// The structure of `c`, when the shipped sequences decompose it.
pub fn structure(c: char) -> Option<&'static str> {
    table().get(&c).copied()
}

/// Whether the shipped sequences leave `c` whole on purpose (一, 王 and 果
/// are parts of their own). Such a character is drawn, not composed. A
/// character with neither a structure nor this mark has no row at all.
pub fn whole(c: char) -> bool {
    whole_table().contains(&c)
}

/// Whether the shipped sequences write `form` themselves as a part in
/// `position` (刂 on the right of 列, 灬 below 照). Where they do, they choose
/// the form or its base character by character. A base that they write there
/// (刀 on the right of 切, 火 below 灾) is then meant whole, not as the form.
pub fn writes_in(form: char, position: Position) -> bool {
    static WRITTEN: OnceLock<HashSet<(char, Position)>> = OnceLock::new();
    WRITTEN
        .get_or_init(|| {
            fn walk(node: &Node, out: &mut HashSet<(char, Position)>) {
                if let Node::Composite { operator, parts } = node {
                    for (part, position) in parts.iter().zip(operator.positions()) {
                        if let Node::Part(c) = part {
                            out.insert((*c, *position));
                        }
                        walk(part, out);
                    }
                }
            }
            let mut out = HashSet::new();
            for text in table().values() {
                if let Ok(structure) = Structure::parse(text) {
                    walk(&structure.root, &mut out);
                }
            }
            out
        })
        .contains(&(form, position))
}

/// How many characters the shipped sequences decompose.
pub fn count() -> usize {
    table().len()
}

/// Every character the shipped sequences decompose, in the file's order,
/// for `font compose --han all`.
pub fn all_chars() -> Vec<char> {
    rows()
        .filter(|(c, ids)| !is_whole_row(*c, ids))
        .map(|(c, _)| c)
        .collect()
}

/// The lines that compose `chars` in turn. Before each character come the
/// parts that the font lacks and that decompose in turn, and the parts that
/// the run composes too. So every part is composed before the characters
/// that use it. (When 偌 was laid out on a 若 that was not yet composed
/// again, it came out 126 units high.) A character asked for that has no
/// structure gets a line of its own. The line's structure is the character
/// itself when the sequences leave it whole (it is atomic, drawn rather
/// than composed). It is empty when the sequences have no row for it.
pub fn lines_for(font: &Font, chars: &[char]) -> Vec<StructureLine> {
    let has: HashSet<char> = font
        .glyphs
        .values()
        .flat_map(|g| g.unicodes.iter().copied())
        .collect();
    let asked: HashSet<char> = chars.iter().copied().collect();
    let mut lines = Vec::new();
    let mut seen = HashSet::new();
    for c in chars {
        visit(*c, true, &has, &asked, &mut seen, &mut lines);
    }
    lines
}

fn visit(
    c: char,
    asked_for: bool,
    has: &HashSet<char>,
    asked: &HashSet<char>,
    seen: &mut HashSet<char>,
    lines: &mut Vec<StructureLine>,
) {
    if !seen.insert(c) {
        return;
    }
    let structure = structure(c);
    if let Some(ids) = structure {
        for part in ids.chars() {
            if (!has.contains(&part) || asked.contains(&part)) && self::structure(part).is_some() {
                visit(part, asked.contains(&part), has, asked, seen, lines);
            }
        }
    }
    if structure.is_some() || asked_for {
        let structure = match structure {
            Some(ids) => ids.to_owned(),
            None if whole(c) => c.to_string(),
            None => String::new(),
        };
        lines.push(StructureLine {
            ch: c,
            structure,
            line: lines.len() + 1,
        });
    }
}

// Why not the CLI or the UI: every shipped sequence must parse, and the licence notice must
// ship with them. Both are facts about the whole shipped file, which no reply shows.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::han_structure::Structure;

    #[test]
    fn every_shipped_structure_parses_and_the_licence_travels() {
        assert!(DATA.contains("MIT License") && DATA.contains("Copyright (c) 2021 Henry Chan"));
        assert!(DATA.contains("Permission is hereby granted, free of charge"));
        assert!(EXTRA.contains("MIT License"));
        assert!(EXTRA.contains("GlyphWiki"));
        assert!(EXTRA.contains("CHISE"));
        // Every line is read, as a structure or as a character drawn whole.
        // A correction in the supplement replaces the row that it corrects.
        let lines: std::collections::HashSet<&str> = DATA
            .lines()
            .chain(EXTRA.lines())
            .filter(|l| !l.starts_with('#'))
            .filter_map(|l| l.split_once('\t').map(|(c, _)| c))
            .collect();
        assert_eq!(
            lines.len(),
            count() + whole_table().len(),
            "a line of han_ids.txt or han_ids_extra.txt was not read"
        );
        assert_eq!(structure('阶'), Some("⿰阝介"));
        assert_eq!(structure('希'), Some("⿱㐅布"));
        assert_eq!(structure('胃'), Some("⿱田月"));
        for (c, ids) in table() {
            assert!(Structure::parse(ids).is_ok(), "{c} {ids}");
        }
        assert_eq!(structure('海'), Some("⿰氵每"));
        assert_eq!(structure('一'), None);
        assert!(whole('一') && whole('王'));
        // 乱 has a part that Unicode cannot encode: it has no row at all.
        assert!(structure('乱').is_none() && !whole('乱'));
        // 㧐 is not in Henry Chan's file. The supplement decomposes it as the
        // simplified form of 㩳, which is 扌 beside 雙.
        assert!(!DATA.lines().any(|l| l.starts_with("㧐\t")));
        assert_eq!(structure('㧐'), Some("⿰扌双"));
        // The supplement decomposes some of the characters that the
        // sequences left whole. Its row wins over the row drawn whole.
        assert!(DATA.lines().any(|l| l == "丆\t丆"));
        assert_eq!(structure('丆'), Some("⿱一丿"));
        assert!(!whole('丆'));
        assert_eq!(structure('澘'), Some("⿰氵替"));
        assert_eq!(structure('澚'), Some("⿰氵奥"));
        assert_eq!(structure('濲'), Some("⿰氵穀"));
        assert_eq!(structure('烪'), Some("⿰火关"));
        // Most of China's 8,105 standard characters decompose, in every
        // block. The rest are drawn whole, or have no row: Henry Chan's file
        // gives them a part that Unicode cannot encode. The number without a
        // row may fall when the file is written again from a newer release,
        // but it must not rise.
        let standard = crate::unihan::ranked();
        let decomposed = standard.iter().filter(|c| structure(**c).is_some()).count();
        assert!(decomposed * 10 > standard.len() * 8, "{decomposed}");
        let without = standard
            .iter()
            .filter(|c| structure(**c).is_none() && !whole(**c))
            .count();
        assert!(without <= 253, "{without} of the 8,105 have no row");
    }
}
