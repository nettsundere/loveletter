//! `cargo xtask han-variants <dir>`: write the drawn alternatives that the
//! font crate ships for Han parts (`crates/loveletter-font/src/han_variants.txt`).
//! The source is the Unicode Character Database in `<dir>`, of one Unicode
//! version: `Unihan_Variants.txt` (unpacked from `Unihan.zip`) and
//! `EquivalentUnifiedIdeograph.txt`. Nothing is downloaded here, so building
//! and testing never touch the network.
//!
//! When the font lacks a part but draws one of these alternatives, `font
//! compose --han --missing` composes the part from it instead of a
//! placeholder cross. The file keeps only alternatives that look like the
//! part. It never keeps those that mean the same but look different: a
//! simplified 贝 for 貝 would change how a reader reads the composed character.
//!
//! - `equivalent`: the unified ideograph that a radical or a stroke is drawn
//!   as (`EquivalentUnifiedIdeograph.txt`: ⻀ is 艹, ㇐ is 一), every row;
//! - `z`: the same character, another glyph (`kZVariant`: 戶 户);
//! - `spoofing`: a character that looks the same (`kSpoofingVariant`:
//!   𡈼 壬),
//!
//! The last two are kept only for a character that the shipped Han
//! structures name as a part, because composition never asks about others.
//!
//! The data is under the Unicode License v3 (MIT-compatible). Its notice
//! goes at the top of the written file, as the licence requires.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::Path;

use anyhow::{Context, Result, bail};

/// Where the written file goes, from the workspace root.
pub const OUTPUT: &str = "crates/loveletter-font/src/han_variants.txt";

fn code_point(field: &str) -> Option<char> {
    let hex = field.trim().strip_prefix("U+").unwrap_or(field.trim());
    let hex = hex.split('<').next()?;
    char::from_u32(u32::from_str_radix(hex, 16).ok()?)
}

/// The Unicode version that a UCD file's header names (`# …-18.0.0.txt`).
fn version_of(text: &str) -> Option<String> {
    let first = text.lines().next()?;
    let name = first.trim_start_matches('#').trim();
    let stem = name.strip_suffix(".txt")?;
    Some(stem.rsplit('-').next()?.to_owned())
}

/// The parts that the shipped Han structures name. A row whose structure is
/// its character itself (王) marks a character drawn whole, not a part.
fn parts_named(workspace: &Path) -> Result<BTreeSet<char>> {
    let path = workspace.join(crate::han_ids::OUTPUT);
    let text = std::fs::read_to_string(&path)
        .with_context(|| format!("cannot read {}", path.display()))?;
    Ok(text
        .lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| l.split_once('\t'))
        .filter(|(c, ids)| c != ids)
        .flat_map(|(_, ids)| ids.chars())
        .filter(|c| !(0x2FF0..=0x2FFF).contains(&u32::from(*c)))
        .collect())
}

/// The file's text, from the UCD files in `dir`.
pub fn generate(workspace: &Path, dir: &Path) -> Result<String> {
    let read = |name: &str| {
        let path = dir.join(name);
        std::fs::read_to_string(&path).with_context(|| {
            format!(
                "cannot read {}: unpack Unihan.zip and put EquivalentUnifiedIdeograph.txt from \
                 https://www.unicode.org/Public/UCD/latest/ucd/ in {} first",
                path.display(),
                dir.display()
            )
        })
    };
    let equivalent = read("EquivalentUnifiedIdeograph.txt")?;
    let variants = read("Unihan_Variants.txt")?;
    let version = version_of(&equivalent).unwrap_or_else(|| "unknown".to_owned());
    let parts = parts_named(workspace)?;

    // (part, alternative) → kind, so a pair listed twice keeps one row.
    let mut rows: BTreeMap<(char, char), &str> = BTreeMap::new();
    for line in equivalent.lines() {
        let line = line.split('#').next().unwrap_or_default().trim();
        if line.is_empty() {
            continue;
        }
        let Some((from, to)) = line.split_once(';') else {
            bail!("EquivalentUnifiedIdeograph.txt: not a mapping: {line}");
        };
        let Some(to) = code_point(to) else {
            bail!("EquivalentUnifiedIdeograph.txt: not a code point: {line}");
        };
        let (first, last) = match from.split_once("..") {
            Some((a, b)) => (code_point(a), code_point(b)),
            None => (code_point(from), code_point(from)),
        };
        let (Some(first), Some(last)) = (first, last) else {
            bail!("EquivalentUnifiedIdeograph.txt: not a range: {line}");
        };
        for c in (u32::from(first)..=u32::from(last)).filter_map(char::from_u32) {
            rows.insert((c, to), "equivalent");
        }
    }
    for line in variants.lines().filter(|l| !l.starts_with('#')) {
        let fields: Vec<&str> = line.split('\t').collect();
        let [from, field, values] = fields[..] else {
            continue;
        };
        let kind = match field {
            "kZVariant" => "z",
            "kSpoofingVariant" => "spoofing",
            _ => continue,
        };
        let Some(from) = code_point(from) else {
            continue;
        };
        if !parts.contains(&from) {
            continue;
        }
        for to in values.split_whitespace().filter_map(code_point) {
            if to != from {
                rows.entry((from, to)).or_insert(kind);
            }
        }
    }
    if rows.len() < 200 {
        bail!(
            "{} gives only {} alternatives: are these the UCD files?",
            dir.display(),
            rows.len()
        );
    }

    let mut out = String::new();
    writeln!(
        out,
        "# Drawn alternatives for Han parts, from the Unicode Character Database\n\
         # {version}: EquivalentUnifiedIdeograph.txt and Unihan_Variants.txt\n\
         # (kZVariant, kSpoofingVariant), written by `cargo xtask han-variants <dir>`\n\
         # (see xtask/src/han_variants.rs for what is kept and how to write it again).\n\
         #\n\
         # part<TAB>alternative<TAB>kind: equivalent (the unified ideograph a radical\n\
         # or stroke is drawn as), z (the same character, another glyph), spoofing\n\
         # (looks the same)\n\
         #"
    )?;
    for line in crate::unihan::LICENCE.lines() {
        if line.is_empty() {
            out.push_str("#\n");
        } else {
            writeln!(out, "# {line}")?;
        }
    }
    for ((from, to), kind) in &rows {
        writeln!(out, "{from}\t{to}\t{kind}")?;
    }
    Ok(out)
}

pub fn run(workspace: &Path, dir: &Path) -> Result<()> {
    let text = generate(workspace, dir)?;
    let path = workspace.join(OUTPUT);
    std::fs::write(&path, &text).with_context(|| format!("cannot write {}", path.display()))?;
    println!(
        "wrote {} ({} bytes, {} alternatives)",
        path.display(),
        text.len(),
        text.lines().filter(|l| !l.starts_with('#')).count()
    );
    Ok(())
}
