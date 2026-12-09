//! How big a built font is, what made it so, and whether it is more than
//! a web page should load.
//!
//! Generated forms multiply quickly. Five joined forms of every letter, with
//! three variants each, made a hand of 5,489 glyphs and 2.7 MB. The same
//! hand drawn to join came to about a thousand glyphs and 450 KB.
//!
//! A build reports its size and splits it by what the font contains:
//! letters, joined forms, variants, alternates, Han characters, hinting and
//! the layout rules. When the size goes over the budget, the build warns.
//! The warning names the feature that takes the most space, gives its
//! numbers, and says what to do about it.
//!
//! The budget applies to the TrueType file that a build writes. It is
//! 500 KB unless the build sets another (`font build --budget`). For a text
//! face on the web, that is generous but still a limit. A Latin text face
//! is usually 50 to 150 KB as TrueType. TrueType outlines compress to a
//! quarter or a third of their size, so 500 KB is roughly 120 to 170 KB
//! over the network. That is about a second on a slow mobile connection,
//! for one style. The hand drawn to join (450 KB) passes, and the one built
//! from generated forms (2.7 MB) does not.
//!
//! The build also reports the size of the font with each table compressed
//! by zlib (`woff_bytes`, the size of a WOFF file). So the amount of data
//! that a page loads is a measured number. WOFF2 is smaller still.

use std::io::Write;

use loveletter_font::{Error, ErrorCode, Font, Result};
use read_fonts::types::{GlyphId16, Tag};
use read_fonts::{FontRef, TableProvider};
use schemars::JsonSchema;
use serde::Serialize;

/// The largest size of a built font before the build warns, in bytes.
pub const DEFAULT_BUDGET: u64 = 500_000;

/// How big a built font is and what it is made of.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct SizeReport {
    /// The size of the TrueType file.
    pub bytes: u64,
    /// The size of the same tables compressed one by one with zlib: the
    /// size of a WOFF file.
    pub woff_bytes: u64,
    /// The budget that the build was checked against.
    pub budget: u64,
    pub over_budget: bool,
    /// How the bytes are split between features, largest first.
    pub features: Vec<FeatureSize>,
    /// The feature that takes the most space in a font over the budget
    /// (`join forms`, `variants`…). `None` within the budget.
    pub cause: Option<String>,
    /// The warning in words, with the numbers. `None` within the budget.
    pub warning: Option<String>,
    /// What to do about the cause.
    pub hint: Option<String>,
}

/// The part of the file that one feature takes.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct FeatureSize {
    /// `letters`, `join forms`, `variants`, `alternates`, `Han
    /// characters`, `hinting`, `layout rules`, `other tables`.
    pub feature: String,
    /// The number of glyphs that it adds; 0 for a feature made of tables.
    pub glyphs: usize,
    pub bytes: u64,
    /// The fraction of the whole file that it takes, 0 to 1.
    pub share: f64,
}

const LETTERS: &str = "letters";
const JOIN_FORMS: &str = "join forms";
const VARIANTS: &str = "variants";
const ALTERNATES: &str = "alternates";
const HAN: &str = "Han characters";
const HINTING: &str = "hinting";
const LAYOUT: &str = "layout rules";
const OTHER: &str = "other tables";

/// Read a size as a person writes it: `500KB`, `0.5 MB`, `200k`, `120000`
/// (bytes). A kilobyte is 1,000 bytes, as browsers and file managers count.
pub fn parse_size(text: &str) -> Result<u64> {
    let t = text
        .trim()
        .to_ascii_lowercase()
        .replace([' ', '_', ','], "");
    let split = t
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(t.len());
    let (number, unit) = t.split_at(split);
    let factor = match unit {
        "" | "b" => 1.0,
        "k" | "kb" => 1e3,
        "m" | "mb" => 1e6,
        _ => 0.0,
    };
    match number.parse::<f64>() {
        Ok(n) if n > 0.0 && factor > 0.0 && n.is_finite() => Ok((n * factor).round() as u64),
        _ => Err(Error::new(
            ErrorCode::Usage,
            format!("`{}` is not a size", text.trim()),
        )
        .with_detail("flag", "--budget")
        .with_hint("Pass a size such as `--budget 500KB`, `--budget 1.5MB` or `--budget 200000` (bytes).")),
    }
}

/// A size written as a person would read it: `385 KB`, `2.7 MB`,
/// `812 bytes`.
pub fn plain_size(bytes: u64) -> String {
    match bytes {
        b if b >= 1_000_000 => format!("{:.1} MB", b as f64 / 1e6),
        b if b >= 1_000 => format!("{} KB", (b as f64 / 1e3).round()),
        b => format!("{b} bytes"),
    }
}

/// Measure a built font against `budget`. The bytes are split by feature,
/// and the source tells which feature each glyph belongs to.
pub fn size_report(font: &Font, ttf: &[u8], budget: u64, file_name: &str) -> Result<SizeReport> {
    let built_names = crate::built_names::BuiltNames::of(font);
    let built = FontRef::new(ttf).map_err(|e| {
        Error::new(
            ErrorCode::Format,
            format!("cannot read the built font back: {e}"),
        )
    })?;
    let total = ttf.len() as u64;
    let table = |tag: &[u8; 4]| -> u64 {
        built
            .table_data(Tag::new(tag))
            .map_or(0, |d| d.len() as u64)
    };
    let mut hinting = [b"fpgm", b"prep", b"cvt ", b"gasp"]
        .iter()
        .map(|t| table(t))
        .sum::<u64>();
    let layout = [b"GSUB", b"GPOS", b"GDEF"]
        .iter()
        .map(|t| table(t))
        .sum::<u64>();
    let names = built.post().ok();
    let num_glyphs = built.maxp().map(|m| m.num_glyphs()).unwrap_or(0);
    let offsets = glyph_offsets(&built, num_glyphs);
    let glyf = built.table_data(Tag::new(b"glyf"));
    let glyf = glyf.as_ref().map(|d| d.as_bytes()).unwrap_or_default();
    // For each glyph, count its outline in `glyf`, its `loca` entry and its
    // `hmtx` record. Its instructions count as hinting.
    let mut by_feature: Vec<(&'static str, usize, u64)> = Vec::new();
    let mut add = |feature: &'static str, bytes: u64| match by_feature
        .iter_mut()
        .find(|(f, _, _)| *f == feature)
    {
        Some(row) => {
            row.1 += 1;
            row.2 += bytes;
        }
        None => by_feature.push((feature, 1, bytes)),
    };
    for gid in 0..num_glyphs {
        let (start, end) = offsets
            .get(usize::from(gid))
            .zip(offsets.get(usize::from(gid) + 1))
            .map_or((0, 0), |(a, b)| (*a, (*b).max(*a)));
        let data = glyf.get(start..end).unwrap_or_default();
        let instructions = instruction_bytes(data);
        hinting += instructions;
        let name = names
            .as_ref()
            .and_then(|p| p.glyph_name(GlyphId16::new(gid)))
            .unwrap_or_default();
        let outline = data.len() as u64 - instructions;
        add(feature_of(font, built_names.source(name)), outline + 4 + 4);
    }
    let glyph_bytes: u64 = by_feature.iter().map(|r| r.2).sum();
    let mut features: Vec<FeatureSize> = by_feature
        .into_iter()
        .map(|(feature, glyphs, bytes)| FeatureSize {
            feature: feature.into(),
            glyphs,
            bytes,
            share: 0.0,
        })
        .collect();
    features.push(FeatureSize {
        feature: HINTING.into(),
        glyphs: 0,
        bytes: hinting,
        share: 0.0,
    });
    features.push(FeatureSize {
        feature: LAYOUT.into(),
        glyphs: 0,
        bytes: layout,
        share: 0.0,
    });
    features.push(FeatureSize {
        feature: OTHER.into(),
        glyphs: 0,
        bytes: total.saturating_sub(glyph_bytes + hinting + layout),
        share: 0.0,
    });
    features.retain(|f| f.bytes > 0);
    for f in &mut features {
        f.share = ((f.bytes as f64 / total.max(1) as f64) * 1000.0).round() / 1000.0;
    }
    features.sort_by(|a, b| b.bytes.cmp(&a.bytes).then(a.feature.cmp(&b.feature)));
    let over_budget = total > budget;
    // The cause is the feature that takes the most space. The tables that
    // every font has are left out of this choice.
    let cause = over_budget
        .then(|| features.iter().find(|f| f.feature != OTHER))
        .flatten();
    let warning = cause.map(|c| {
        let glyphs = if c.glyphs > 0 {
            format!(" in {} glyphs", c.glyphs)
        } else {
            String::new()
        };
        format!(
            "{file_name} is {}, over the {} budget for a web font: {} take {}{glyphs} ({}% of the file).",
            plain_size(total),
            plain_size(budget),
            c.feature,
            plain_size(c.bytes),
            (c.share * 100.0).round()
        )
    });
    Ok(SizeReport {
        bytes: total,
        woff_bytes: woff_size(&built, ttf)?,
        budget,
        over_budget,
        cause: cause.map(|c| c.feature.clone()),
        hint: cause.map(|c| hint_for(&c.feature).to_owned()),
        warning,
        features,
    })
}

/// The feature that a glyph of the built font belongs to, found from the
/// source glyph of the same name.
fn feature_of(font: &Font, name: &str) -> &'static str {
    if loveletter_font::natural_variation::is_variant(font, name) {
        return VARIANTS;
    }
    if loveletter_font::cursive::JoinForm::of_name(name).is_some() {
        return JOIN_FORMS;
    }
    let Some(glyph) = font.glyphs.get(name) else {
        return LETTERS;
    };
    if glyph.alternate.is_some() {
        return ALTERNATES;
    }
    if glyph
        .unicodes
        .iter()
        .any(|c| loveletter_font::score::script_of_char(*c) == Some("han"))
    {
        return HAN;
    }
    LETTERS
}

/// What to do when `feature` takes the most space in a font over the
/// budget.
fn hint_for(feature: &str) -> &'static str {
    match feature {
        JOIN_FORMS => {
            "Draw the letters to join (`font join check` names the pairs that need forms) so fewer forms are generated, or serve a subset with only the characters the page uses."
        }
        VARIANTS => {
            "Cycle fewer variants (`font variants on --count 2`) or none (`font variants off`) for the web build."
        }
        ALTERNATES => {
            "Leave out the alternates the page does not use (`font features` lists them), or serve a subset."
        }
        HAN => {
            "Serve the Han characters in subsets the page loads as it needs them (CSS `unicode-range`), or split the font by frequency."
        }
        HINTING => {
            "Build with --no-hint for the web: screens of high density draw without hints, and the font program is a large part of this file."
        }
        LAYOUT => {
            "Fewer kerning pairs (`kern list`) or joining forms make the layout rules smaller; or serve a subset."
        }
        _ => {
            "Serve a subset with only the characters the page uses, or raise the budget with --budget if this size is expected."
        }
    }
}

/// Where each glyph starts in `glyf`, read from `loca`. The list holds one
/// more entry than there are glyphs, and is empty when the font has no
/// `glyf`.
fn glyph_offsets(built: &FontRef<'_>, num_glyphs: u16) -> Vec<usize> {
    let long = built
        .head()
        .map(|h| h.index_to_loc_format() == 1)
        .unwrap_or(false);
    let Some(loca) = built.table_data(Tag::new(b"loca")) else {
        return Vec::new();
    };
    let bytes = loca.as_bytes();
    (0..=usize::from(num_glyphs))
        .map_while(|i| {
            if long {
                bytes
                    .get(i * 4..i * 4 + 4)
                    .map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize)
            } else {
                bytes
                    .get(i * 2..i * 2 + 2)
                    .map(|b| usize::from(u16::from_be_bytes([b[0], b[1]])) * 2)
            }
        })
        .collect()
}

/// The bytes of TrueType instructions inside one `glyf` entry (with their
/// length field), simple or composite.
fn instruction_bytes(data: &[u8]) -> u64 {
    let u16_at = |at: usize| {
        data.get(at..at + 2)
            .map(|b| u16::from_be_bytes([b[0], b[1]]))
    };
    let Some(contours) = u16_at(0).map(|n| n as i16) else {
        return 0;
    };
    if contours >= 0 {
        let at = 10 + 2 * contours as usize;
        return u16_at(at).map_or(0, |n| u64::from(n) + 2);
    }
    // A composite: walk its components to the instructions after them.
    let mut at = 10;
    let mut instructed = false;
    loop {
        let Some(flags) = u16_at(at) else {
            return 0;
        };
        at += 4;
        at += if flags & 0x0001 != 0 { 4 } else { 2 };
        at += if flags & 0x0008 != 0 {
            2
        } else if flags & 0x0040 != 0 {
            4
        } else if flags & 0x0080 != 0 {
            8
        } else {
            0
        };
        instructed |= flags & 0x0100 != 0;
        if flags & 0x0020 == 0 {
            break;
        }
    }
    if instructed {
        u16_at(at).map_or(0, |n| u64::from(n) + 2)
    } else {
        0
    }
}

/// A WOFF file's size: its header and directory, and every table
/// compressed with zlib where that makes it smaller, each padded to four
/// bytes.
fn woff_size(built: &FontRef<'_>, ttf: &[u8]) -> Result<u64> {
    let records = built.table_directory().table_records();
    let mut size = 44 + 20 * records.len() as u64;
    for record in records {
        let start = record.offset() as usize;
        let end = start + record.length() as usize;
        let Some(data) = ttf.get(start..end) else {
            continue;
        };
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
        let compress =
            |e: std::io::Error| Error::new(ErrorCode::Internal, format!("cannot compress: {e}"));
        z.write_all(data).map_err(compress)?;
        let compressed = z.finish().map_err(compress)?;
        let len = (compressed.len() as u64).min(data.len() as u64);
        size += len.div_ceil(4) * 4;
    }
    Ok(size)
}

// Why not the CLI or the UI: `font build` shows the budget only after it builds the font, so
// each spelling of a size would cost a whole build. The CLI tests check two spellings and a
// refusal; these check every spelling that a person may type.
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn sizes_read_as_people_write_them() {
        assert_eq!(parse_size("500KB").unwrap(), 500_000);
        assert_eq!(parse_size("0.5 MB").unwrap(), 500_000);
        assert_eq!(parse_size("200k").unwrap(), 200_000);
        assert_eq!(parse_size("120000").unwrap(), 120_000);
        assert!(parse_size("big").is_err());
        assert!(parse_size("0KB").is_err());
        assert_eq!(plain_size(2_700_000), "2.7 MB");
        assert_eq!(plain_size(385_272), "385 KB");
    }
}
