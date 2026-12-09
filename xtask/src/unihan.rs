//! `cargo xtask unihan <dir>`: write the Han facts that the font crate ships
//! (`crates/loveletter-font/src/unihan.txt`) from the Unicode Character
//! Database. `<dir>` holds the unpacked files of `Unihan.zip` and
//! `CJKRadicals.txt`, all of one Unicode version. Nothing is downloaded
//! here, so building and testing never use the network.
//!
//! The file keeps only these facts:
//!
//! - every character of the 通用规范汉字表 (2013) with its place in it
//!   (`kTGH`: 1–3500 level 1, 3501–6500 level 2, 6501–8105 level 3);
//! - the frequency order: how often each character was read in
//!   现代汉语频率词典 (`kHanyuPinlu`). This is the sum of the counts of its
//!   readings. Each character keeps only its own readings, not those that
//!   Unihan copies from another form;
//! - its radical and residual strokes (`kRSUnicode`, first value) and its
//!   total strokes (`kTotalStrokes`, the first value: China's);
//! - its traditional forms (`kTraditionalVariant`), and for each of those a
//!   row with its own radical, strokes and simplified forms
//!   (`kSimplifiedVariant`);
//! - the radicals: each number mapped to the ideograph formed from the
//!   radical alone (`CJKRadicals.txt`);
//! - Japan's and Korea's lists: the 常用漢字 (2010, `kJoyoKanji`: 2,136, of
//!   which four have the printed form encoded separately, 剝 for 剥), the
//!   人名用漢字 (`kJinmeiyoKanji`) and Korea's 1,800 교육용 기초 한자 (2007,
//!   `kKoreanEducationHanja`). Each of their characters that is neither
//!   standard nor a traditional form gets a row of its own (its radical and
//!   strokes). Unihan has no grade for either list: `kGradeLevel` holds Hong
//!   Kong's primary school grades, not Japan's 教育漢字.
//!
//! The data is under the Unicode License v3 (MIT-compatible). Its notice is
//! copied to the top of the written file, as the licence requires.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::Path;

use anyhow::{Context, Result, bail};

/// The Unicode License v3, as published at <https://www.unicode.org/license.txt>.
pub const LICENCE: &str = "UNICODE LICENSE V3

COPYRIGHT AND PERMISSION NOTICE

Copyright © 1991-2026 Unicode, Inc.

NOTICE TO USER: Carefully read the following legal agreement. BY
DOWNLOADING, INSTALLING, COPYING OR OTHERWISE USING DATA FILES, AND/OR
SOFTWARE, YOU UNEQUIVOCALLY ACCEPT, AND AGREE TO BE BOUND BY, ALL OF THE
TERMS AND CONDITIONS OF THIS AGREEMENT. IF YOU DO NOT AGREE, DO NOT
DOWNLOAD, INSTALL, COPY, DISTRIBUTE OR USE THE DATA FILES OR SOFTWARE.

Permission is hereby granted, free of charge, to any person obtaining a
copy of data files and any associated documentation (the \"Data Files\") or
software and any associated documentation (the \"Software\") to deal in the
Data Files or Software without restriction, including without limitation
the rights to use, copy, modify, merge, publish, distribute, and/or sell
copies of the Data Files or Software, and to permit persons to whom the
Data Files or Software are furnished to do so, provided that either (a)
this copyright and permission notice appear with all copies of the Data
Files or Software, or (b) this copyright and permission notice appear in
associated Documentation.

THE DATA FILES AND SOFTWARE ARE PROVIDED \"AS IS\", WITHOUT WARRANTY OF ANY
KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF
MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT OF
THIRD PARTY RIGHTS.

IN NO EVENT SHALL THE COPYRIGHT HOLDER OR HOLDERS INCLUDED IN THIS NOTICE
BE LIABLE FOR ANY CLAIM, OR ANY SPECIAL INDIRECT OR CONSEQUENTIAL DAMAGES,
OR ANY DAMAGES WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS,
WHETHER IN AN ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION,
ARISING OUT OF OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THE DATA
FILES OR SOFTWARE.

Except as contained in this notice, the name of a copyright holder shall
not be used in advertising or otherwise to promote the sale, use or other
dealings in these Data Files or Software without prior written
authorization of the copyright holder.";

/// Where the written file goes, from the workspace root.
pub const OUTPUT: &str = "crates/loveletter-font/src/unihan.txt";

/// The fields read, per character.
#[derive(Default)]
struct Row {
    serial: Option<u16>,
    /// The frequency dictionary's count of each reading.
    readings: Vec<(String, u32)>,
    /// Its first Mandarin reading (`kMandarin`).
    mandarin: Option<String>,
    radical_strokes: Option<String>,
    strokes: Option<u8>,
    traditional: Vec<char>,
    simplified: Vec<char>,
    /// In the 常用漢字: `Some(None)` for the 2,136 as the list prints them,
    /// and `Some(Some(printed))` for the four that are encoded separately,
    /// whose other form text often uses instead (剥 for the list's 剝).
    joyo: Option<Option<char>>,
    jinmeiyo: bool,
    korean_education: bool,
}

impl Row {
    /// The ninth column: `j` 常用漢字 (followed by the printed form, for a
    /// character that the list prints in another encoding), `n` 人名用漢字,
    /// `k` 교육용 기초 한자.
    fn lists(&self) -> String {
        let mut out = String::new();
        if let Some(form) = self.joyo {
            out.push('j');
            out.extend(form);
        }
        if self.jinmeiyo {
            out.push('n');
        }
        if self.korean_education {
            out.push('k');
        }
        out
    }
}

fn code_point(field: &str) -> Option<char> {
    let hex = field.strip_prefix("U+")?;
    // A variant can have its source after `<` (`U+8BF4<kXXX`).
    let hex = hex.split('<').next()?;
    char::from_u32(u32::from_str_radix(hex, 16).ok()?)
}

/// Every `U+XXXX<TAB>field<TAB>value` line of the Unihan files in `dir` whose
/// field is one of `fields`.
fn read_fields(dir: &Path, fields: &[&str]) -> Result<Vec<(char, String, String)>> {
    let mut out = Vec::new();
    for file in [
        "Unihan_IRGSources.txt",
        "Unihan_OtherMappings.txt",
        "Unihan_Readings.txt",
        "Unihan_Variants.txt",
    ] {
        let path = dir.join(file);
        let text = std::fs::read_to_string(&path).with_context(|| {
            format!(
                "cannot read {}: unpack Unihan.zip into {} first",
                path.display(),
                dir.display()
            )
        })?;
        for line in text.lines().filter(|l| !l.starts_with('#')) {
            let mut parts = line.splitn(3, '\t');
            let (Some(cp), Some(field), Some(value)) = (parts.next(), parts.next(), parts.next())
            else {
                continue;
            };
            if !fields.contains(&field) {
                continue;
            }
            let Some(c) = code_point(cp) else {
                bail!("{}: not a code point: {cp}", path.display());
            };
            out.push((c, field.to_owned(), value.to_owned()));
        }
    }
    Ok(out)
}

/// The version line of a UCD file (`# Unicode Version 18.0.0`).
fn version(dir: &Path) -> Result<String> {
    let path = dir.join("Unihan_Readings.txt");
    let text = std::fs::read_to_string(&path)
        .with_context(|| format!("cannot read {}", path.display()))?;
    text.lines()
        .find_map(|l| l.strip_prefix("# Unicode Version "))
        .map(str::to_owned)
        .with_context(|| format!("{} names no Unicode version", path.display()))
}

/// The file's text, from the Unicode files in `dir`.
pub fn generate(dir: &Path) -> Result<String> {
    let version = version(dir)?;
    let mut rows: BTreeMap<char, Row> = BTreeMap::new();
    for (c, field, value) in read_fields(
        dir,
        &[
            "kTGH",
            "kHanyuPinlu",
            "kMandarin",
            "kRSUnicode",
            "kTotalStrokes",
            "kTraditionalVariant",
            "kSimplifiedVariant",
            "kJoyoKanji",
            "kJinmeiyoKanji",
            "kKoreanEducationHanja",
        ],
    )? {
        let row = rows.entry(c).or_default();
        match field.as_str() {
            "kTGH" => {
                let serial = value
                    .split(' ')
                    .find_map(|v| v.strip_prefix("2013:"))
                    .with_context(|| format!("kTGH of {c} has no 2013 place: {value}"))?;
                row.serial = Some(serial.parse().context("kTGH place")?);
            }
            "kHanyuPinlu" => {
                // `de(75596) dì(157) dí(84)`: the count of every reading.
                for part in value.split(' ') {
                    let (reading, n) = part
                        .split_once('(')
                        .and_then(|(r, n)| Some((r, n.strip_suffix(')')?)))
                        .with_context(|| format!("kHanyuPinlu of {c}: {value}"))?;
                    row.readings
                        .push((reading.to_owned(), n.parse().context("kHanyuPinlu count")?));
                }
            }
            "kMandarin" => row.mandarin = value.split(' ').next().map(str::to_owned),
            "kRSUnicode" => row.radical_strokes = value.split(' ').next().map(str::to_owned),
            "kTotalStrokes" => {
                row.strokes = Some(
                    value
                        .split(' ')
                        .next()
                        .unwrap_or_default()
                        .parse()
                        .context("kTotalStrokes")?,
                );
            }
            "kTraditionalVariant" => {
                row.traditional = value.split(' ').filter_map(code_point).collect();
            }
            "kSimplifiedVariant" => {
                row.simplified = value.split(' ').filter_map(code_point).collect();
            }
            // `2010`, or the code point of the form that the list prints.
            "kJoyoKanji" => row.joyo = Some(code_point(&value)),
            "kJinmeiyoKanji" => row.jinmeiyo = true,
            "kKoreanEducationHanja" => row.korean_education = true,
            _ => {}
        }
    }

    let standard: BTreeSet<char> = rows
        .iter()
        .filter(|(_, r)| r.serial.is_some())
        .map(|(c, _)| *c)
        .collect();
    if standard.len() != 8105 {
        bail!(
            "kTGH names {} characters, not the 8105 of the 通用规范汉字表",
            standard.len()
        );
    }
    // The dictionary counted simplified text, and Unihan also files each
    // count under every form of the character: 著 has 着's `zhe`, and 呐 has
    // 呢's `ne`. A standard character keeps only the readings that are its
    // own. So its count leaves out two kinds of readings:
    // - those of a standard character that it is the traditional form of
    //   (著 keeps only zhù);
    // - a count that it shares exactly with standard characters whose first
    //   reading it is (呐 loses ne(2307) to 呢, and 罢 loses ba(2073) to 吧).
    let mut holders: BTreeMap<(&str, u32), Vec<char>> = BTreeMap::new();
    for c in &standard {
        for (reading, n) in &rows[c].readings {
            holders.entry((reading.as_str(), *n)).or_default().push(*c);
        }
    }
    let first_reading = |c: &char, reading: &str| rows[c].mandarin.as_deref() == Some(reading);
    let counts: BTreeMap<char, u32> = standard
        .iter()
        .filter_map(|c| {
            let r = &rows[c];
            let shared: BTreeSet<&str> = r
                .simplified
                .iter()
                .filter(|s| **s != *c && standard.contains(s))
                .flat_map(|s| rows[s].readings.iter().map(|(reading, _)| reading.as_str()))
                .collect();
            let copied = |reading: &str, n: u32| {
                !first_reading(c, reading)
                    && holders[&(reading, n)]
                        .iter()
                        .any(|h| h != c && first_reading(h, reading))
            };
            let own: Vec<u32> = r
                .readings
                .iter()
                .filter(|(reading, n)| !shared.contains(reading.as_str()) && !copied(reading, *n))
                .map(|(_, n)| *n)
                .collect();
            (!own.is_empty()).then(|| (*c, own.iter().sum()))
        })
        .collect();
    // The traditional forms of the standard characters, for a font that
    // draws them instead.
    let traditional: BTreeSet<char> = standard
        .iter()
        .flat_map(|c| rows[c].traditional.iter().copied())
        .filter(|t| !standard.contains(t))
        .collect();
    // The characters of Japan's and Korea's lists that have no row yet.
    let listed: BTreeSet<char> = rows
        .iter()
        .filter(|(c, r)| {
            (r.joyo.is_some() || r.jinmeiyo || r.korean_education)
                && !standard.contains(c)
                && !traditional.contains(c)
        })
        .map(|(c, _)| *c)
        .collect();
    let count = |pick: fn(&Row) -> bool| rows.values().filter(|r| pick(r)).count();
    for (name, n, want) in [
        ("kJoyoKanji", count(|r| r.joyo == Some(None)), 2136),
        ("kKoreanEducationHanja", count(|r| r.korean_education), 1800),
    ] {
        if n != want {
            bail!("{name} names {n} characters, not {want}");
        }
    }

    let radicals_path = dir.join("CJKRadicals.txt");
    let radicals_text = std::fs::read_to_string(&radicals_path).with_context(|| {
        format!(
            "cannot read {}: put CJKRadicals.txt (same Unicode version) beside the Unihan files",
            radicals_path.display()
        )
    })?;

    let mut out = String::new();
    writeln!(
        out,
        "# Han facts from the Unicode Character Database {version}: Unihan.zip and\n\
         # CJKRadicals.txt, written by `cargo xtask unihan <dir>` (see\n\
         # xtask/src/unihan.rs for what is kept and how to write it again).\n\
         #\n\
         # c<TAB>character<TAB>kHanyuPinlu count<TAB>kTGH 2013 place<TAB>kRSUnicode<TAB>\n\
         #   kTotalStrokes<TAB>traditional forms<TAB>simplified forms (empty: none)<TAB>\n\
         #   lists: j 常用漢字 (kJoyoKanji; the printed form after it when encoded\n\
         #   apart), n 人名用漢字 (kJinmeiyoKanji), k 교육용 기초 한자\n\
         #   (kKoreanEducationHanja)\n\
         # r<TAB>radical number<TAB>the ideograph formed from the radical alone\n\
         #"
    )?;
    for line in LICENCE.lines() {
        if line.is_empty() {
            out.push_str("#\n");
        } else {
            writeln!(out, "# {line}")?;
        }
    }
    for line in radicals_text.lines().filter(|l| !l.starts_with('#')) {
        let fields: Vec<&str> = line.split(';').map(str::trim).collect();
        if let [number, _, unified] = fields[..]
            && let Some(u) = u32::from_str_radix(unified, 16)
                .ok()
                .and_then(char::from_u32)
        {
            writeln!(out, "r\t{number}\t{u}")?;
        }
    }
    let chars = |cs: &[char], own: char| -> String { cs.iter().filter(|c| **c != own).collect() };
    for c in standard.iter().chain(&traditional).chain(&listed) {
        let r = &rows[c];
        let is_standard = r.serial.is_some();
        writeln!(
            out,
            "c\t{c}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            counts.get(c).map(|n| n.to_string()).unwrap_or_default(),
            r.serial.map(|n| n.to_string()).unwrap_or_default(),
            r.radical_strokes.as_deref().unwrap_or_default(),
            r.strokes.map(|n| n.to_string()).unwrap_or_default(),
            if is_standard {
                // Keep the character itself when it is one of its own
                // traditional forms (后: 后 後): a traditional text uses both.
                r.traditional.iter().collect::<String>()
            } else {
                String::new()
            },
            if is_standard || !traditional.contains(c) {
                String::new()
            } else {
                chars(&r.simplified, *c)
            },
            r.lists(),
        )?;
    }
    Ok(out)
}

/// Write the file into the workspace.
pub fn run(workspace: &Path, dir: &Path) -> Result<()> {
    let text = generate(dir)?;
    let path = workspace.join(OUTPUT);
    std::fs::write(&path, &text).with_context(|| format!("cannot write {}", path.display()))?;
    println!(
        "wrote {} ({} bytes, {} characters)",
        path.display(),
        text.len(),
        text.lines().filter(|l| l.starts_with("c\t")).count()
    );
    Ok(())
}
