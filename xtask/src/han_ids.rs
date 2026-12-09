//! `cargo xtask han-ids <file>` writes the Han structures that the font crate
//! ships (`crates/loveletter-font/src/han_ids.txt`). It takes them from Henry
//! Chan's ideographic description sequences (<https://github.com/hfhchan/ids>,
//! `release/ids-<date>.txt`, under the MIT License). With these structures,
//! `font compose --han` composes characters without a file of the person's
//! own. Nothing is downloaded here, so building and testing never touch the
//! network.
//!
//! Only the following is kept:
//!
//! - every character of the CJK Unified Ideographs block (U+4E00–U+9FFF);
//! - every character that the shipped Unihan facts name
//!   (`crates/loveletter-font/src/unihan.txt`, written by `cargo xtask
//!   unihan`), in whatever block it is: China's 8,105 standard characters,
//!   their traditional forms, Japan's 常用漢字 and 人名用漢字, and Korea's
//!   교육용 기초 한자. Some of them are in Extension A (䏝) or later (𬉼);
//! - every part named in the sequences of those characters, and in turn the
//!   parts of those parts, so a set composes from the parts up.
//!
//! For each such character, the task keeps the first sequence that
//! decomposes it and is well formed. A well-formed sequence gives each
//! operator all its parts, with no `？` for a part that Unicode cannot encode.
//! A character that the file leaves whole (王 is a part of its own) gets a row
//! whose structure is the character itself: it is drawn, not composed. A
//! character that the file neither decomposes nor leaves whole has no row,
//! and `font compose --han` reports it as having no structure.
//!
//! The other public tables were considered and left out. CHISE, cjkvi-ids and
//! Kawabata's are GPL; Wikimedia's and KanjiVG are CC BY-SA; makemeahanzi is
//! LGPL. BabelStone's waives every right, but it grew from Kawabata's (CHISE)
//! data, and yi-bai's names no sources. Henry Chan's table is his own work
//! under the MIT License, and its notice is copied to the top of the written
//! file.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::Path;

use anyhow::{Context, Result, bail};

/// The MIT License of hfhchan/ids, as its LICENSE gives it.
const LICENCE: &str = "MIT License

Copyright (c) 2021 Henry Chan

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the \"Software\"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED \"AS IS\", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.";

/// Where the written file goes, relative to the workspace root.
pub const OUTPUT: &str = "crates/loveletter-font/src/han_ids.txt";

/// How many parts an ideographic description operator takes, when the
/// character is an operator.
fn arity(c: char) -> Option<usize> {
    match u32::from(c) {
        0x2FF2 | 0x2FF3 => Some(3),
        0x2FFE | 0x2FFF => Some(1),
        0x2FF0..=0x2FFD => Some(2),
        _ => None,
    }
}

/// Whether a part is a character a font can draw: an ideograph, a radical
/// or a CJK stroke, not `？` or a private code point.
fn is_part(c: char) -> bool {
    matches!(
        u32::from(c),
        0x2E80..=0x2FDF
            | 0x31C0..=0x31EF
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xF900..=0xFAFF
            | 0x20000..=0x3FFFD
    )
}

/// Whether `ids` is one well formed structure (not a part alone).
fn well_formed(ids: &str) -> bool {
    fn node(chars: &[char], at: &mut usize) -> bool {
        let Some(&c) = chars.get(*at) else {
            return false;
        };
        *at += 1;
        match arity(c) {
            Some(n) => (0..n).all(|_| node(chars, at)),
            None => is_part(c),
        }
    }
    let chars: Vec<char> = ids.chars().collect();
    let mut at = 0;
    chars.first().is_some_and(|c| arity(*c).is_some()) && node(&chars, &mut at) && at == chars.len()
}

/// The characters that the Unihan facts name (`unihan`, the text of
/// `unihan.txt`): the character of each row, its traditional and simplified
/// forms, and the form that the 常用漢字 list prints for it.
pub fn listed(unihan: &str) -> BTreeSet<char> {
    unihan
        .lines()
        .filter_map(|l| l.strip_prefix("c\t"))
        .flat_map(|l| {
            let fields: Vec<&str> = l.split('\t').collect();
            // The character, then (after the count, place, radical and
            // strokes) its traditional forms, simplified forms and lists.
            [0, 5, 6, 7]
                .into_iter()
                .filter_map(|i| fields.get(i).copied())
                .flat_map(str::chars)
                .collect::<Vec<char>>()
        })
        .filter(|c| is_part(*c))
        .collect()
}

/// The text of the written file, made from Henry Chan's sequences at `source`
/// for the block, the characters `listed` and their parts.
pub fn generate(source: &Path, listed: &BTreeSet<char>) -> Result<String> {
    let text = std::fs::read_to_string(source).with_context(|| {
        format!(
            "cannot read {}: download release/ids-<date>.txt from https://github.com/hfhchan/ids first",
            source.display()
        )
    })?;
    let mut structures: BTreeMap<char, String> = BTreeMap::new();
    let mut whole: BTreeSet<char> = BTreeSet::new();
    for line in text.lines().filter(|l| !l.starts_with('#')) {
        // The file has a stray space here and there (`U+534D `).
        let fields: Vec<&str> = line.split('\t').map(str::trim).collect();
        let [code, ch, sequences @ ..] = &fields[..] else {
            continue;
        };
        let Some(c) = code
            .strip_prefix("U+")
            .and_then(|h| u32::from_str_radix(h, 16).ok())
            .and_then(char::from_u32)
        else {
            bail!("{}: not a code point: {code}", source.display());
        };
        // A line whose character does not match its code point (U+25039 𧁧)
        // is a slip in the file, so neither is trusted.
        if !ch.starts_with(c) {
            eprintln!("skipped: {code} is not {ch}");
            continue;
        }
        // A character listed twice keeps its first sequence.
        if let Some(ids) = sequences.iter().find(|s| well_formed(s)) {
            structures.entry(c).or_insert_with(|| (*ids).to_owned());
        }
        // `U+738B<TAB>王<TAB>王`: the file leaves the character whole.
        if sequences.iter().any(|s| s.chars().eq([c])) {
            whole.insert(c);
        }
    }
    if structures.len() < 5000 {
        bail!(
            "{} decomposes only {} characters: is it hfhchan/ids?",
            source.display(),
            structures.len()
        );
    }

    // The characters of the CJK Unified Ideographs block (U+4E00–U+9FFF) and
    // the characters that the Unihan facts name start the list of rows. The
    // loop below then follows the parts: it keeps every part named in those
    // structures, whatever block the part itself is in.
    let mut wanted: Vec<char> = structures
        .keys()
        .chain(&whole)
        .filter(|c| (0x4E00..=0x9FFF).contains(&u32::from(**c)))
        .chain(listed)
        .copied()
        .collect();
    let mut kept: BTreeSet<char> = BTreeSet::new();
    let mut kept_whole: BTreeSet<char> = BTreeSet::new();
    while let Some(c) = wanted.pop() {
        if let Some(ids) = structures.get(&c) {
            if kept.insert(c) {
                wanted.extend(ids.chars().filter(|p| is_part(*p) && !kept.contains(p)));
            }
        } else if whole.contains(&c) {
            kept_whole.insert(c);
        }
    }

    let mut out = String::new();
    writeln!(
        out,
        "# Han structures: Henry Chan's ideographic description sequences\n\
         # (https://github.com/hfhchan/ids, {}), written by `cargo xtask han-ids\n\
         # <file>` (see xtask/src/han_ids.rs for what is kept and how to write it\n\
         # again).\n\
         #\n\
         # character<TAB>its structure (the character itself: it is drawn whole)\n\
         #",
        source
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    )?;
    for line in LICENCE.lines() {
        if line.is_empty() {
            out.push_str("#\n");
        } else {
            writeln!(out, "# {line}")?;
        }
    }
    for c in kept.union(&kept_whole) {
        match structures.get(c) {
            Some(ids) => writeln!(out, "{c}\t{ids}")?,
            None => writeln!(out, "{c}\t{c}")?,
        }
    }
    Ok(out)
}

/// Write the file into the workspace.
pub fn run(workspace: &Path, source: &Path) -> Result<()> {
    let unihan_path = workspace.join(crate::unihan::OUTPUT);
    let unihan = std::fs::read_to_string(&unihan_path).with_context(|| {
        format!(
            "cannot read {}: write it with `cargo xtask unihan <dir>` first",
            unihan_path.display()
        )
    })?;
    let listed = listed(&unihan);
    if listed.len() < 8105 {
        bail!(
            "{} names only {} characters: write it again with `cargo xtask unihan <dir>`",
            unihan_path.display(),
            listed.len()
        );
    }
    let text = generate(source, &listed)?;
    let path = workspace.join(OUTPUT);
    std::fs::write(&path, &text).with_context(|| format!("cannot write {}", path.display()))?;
    let rows: Vec<(&str, &str)> = text
        .lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| l.split_once('\t'))
        .collect();
    let drawn_whole = rows.iter().filter(|(c, ids)| c == ids).count();
    let with_row: BTreeSet<char> = rows.iter().flat_map(|(c, _)| c.chars()).collect();
    let without = listed.difference(&with_row).count();
    println!(
        "wrote {} ({} bytes, {} structures, {} characters drawn whole)",
        path.display(),
        text.len(),
        rows.len() - drawn_whole,
        drawn_whole
    );
    println!(
        "{without} characters that the Unihan facts name have no row: the file neither \
         gives them a well-formed structure nor leaves them whole"
    );
    Ok(())
}
