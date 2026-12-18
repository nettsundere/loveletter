//! `font release --out <dir> [--license ofl]`: the family, ready to hand out.
//! The command:
//!
//! - builds every style as `font build` builds it;
//! - sets the licence that a style does not yet state (with `--license ofl`);
//! - writes the TrueType, WOFF2 and WOFF files of each style into `<dir>`;
//! - zips each TTF together with OFL.txt, the text of the SIL Open Font
//!   License, and zips the whole family into one archive named after it;
//! - counts the characters and glyphs of each style;
//! - writes `release.json` beside the files, with the family, its version,
//!   every file with its size, and the counts and licence of each style (a
//!   site or a script reads this instead of the reply);
//! - records the licensing as one undo step per style.

use std::io::Write;
use std::path::{Path, PathBuf};

use loveletter_font::session::Session;
use loveletter_font::{Error, ErrorCode, Font, FontInfo, FontStore, Op, Result};
use loveletter_format::UfoStore;
use serde_json::{Value, json};

use crate::ReleaseLicense;

/// The licence that `--license ofl` sets: name IDs 13 and 14, as the SIL Open
/// Font License 1.1 names itself.
const OFL_LICENSE: &str = "SIL Open Font License 1.1";
const OFL_URL: &str = "https://scripts.sil.org/OFL";
/// The first released version, written as a version name is written (name ID 5).
const FIRST_VERSION: &str = "1.000";

/// The SIL Open Font License 1.1, the text that goes beside the fonts, after
/// the font's own copyright line (see [`ofl_txt`]).
const OFL_TXT: &str = r#"This Font Software is licensed under the SIL Open Font License, Version 1.1.
This license is copied below, and is also available with a FAQ at:
https://openfontlicense.org


-----------------------------------------------------------
SIL OPEN FONT LICENSE Version 1.1 - 26 February 2007
-----------------------------------------------------------

PREAMBLE
The goals of the Open Font License (OFL) are to stimulate worldwide
development of collaborative font projects, to support the font creation
efforts of academic and linguistic communities, and to provide a free and
open framework in which fonts may be shared and improved in partnership
with others.

The OFL allows the licensed fonts to be used, studied, modified and
redistributed freely as long as they are not sold by themselves. The
fonts, including any derivative works, can be bundled, embedded,
redistributed and/or sold with any software provided that any reserved
names are not used by derivative works. The fonts and derivatives,
however, cannot be released under any other type of license. The
requirement for fonts to remain under this license does not apply to any
document created using the fonts or their derivatives.

DEFINITIONS
"Font Software" refers to the set of files released by the Copyright
Holder(s) under this license and clearly marked as such. This may
include source files, build scripts and documentation.

"Reserved Font Name" refers to any names specified as such after the
copyright statement(s).

"Original Version" refers to the collection of Font Software components as
distributed by the Copyright Holder(s).

"Modified Version" refers to any derivative made by adding to, deleting,
or substituting -- in part or in whole -- any of the components of the
Original Version, by changing formats or by porting the Font Software to a
new environment.

"Author" refers to any designer, engineer, programmer, technical
writer or other person who contributed to the Font Software.

PERMISSION & CONDITIONS
Permission is hereby granted, free of charge, to any person obtaining
a copy of the Font Software, to use, study, copy, merge, embed, modify,
redistribute, and sell modified and unmodified copies of the Font
Software, subject to the following conditions:

1) Neither the Font Software nor any of its individual components,
in Original or Modified Versions, may be sold by itself.

2) Original or Modified Versions of the Font Software may be bundled,
redistributed and/or sold with any software, provided that each copy
contains the above copyright notice and this license. These can be
included either as stand-alone text files, human-readable headers or
in the appropriate machine-readable metadata fields within text or
binary files as long as those fields can be easily viewed by the user.

3) No Modified Version of the Font Software may use the Reserved Font
Name(s) unless explicit written permission is granted by the corresponding
Copyright Holder. This restriction only applies to the primary font name as
presented to the users.

4) The name(s) of the Copyright Holder(s) or the Author(s) of the Font
Software shall not be used to promote, endorse or advertise any
Modified Version, except to acknowledge the contribution(s) of the
Copyright Holder(s) and the Author(s) or with their explicit written
permission.

5) The Font Software, modified or unmodified, in part or in whole,
must be distributed entirely under this license, and must not be
distributed under any other license. The requirement for fonts to
remain under this license does not apply to any document created
using the Font Software.

TERMINATION
This license becomes null and void if any of the above conditions are
not met.

DISCLAIMER
THE FONT SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND,
EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO ANY WARRANTIES OF
MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT
OF COPYRIGHT, PATENT, TRADEMARK, OR OTHER RIGHT. IN NO EVENT SHALL THE
COPYRIGHT HOLDER BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY,
INCLUDING ANY GENERAL, SPECIAL, INDIRECT, INCIDENTAL, OR CONSEQUENTIAL
DAMAGES, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING
FROM, OUT OF THE USE OR INABILITY TO USE THE FONT SOFTWARE OR FROM
OTHER DEALINGS IN THE FONT SOFTWARE.
"#;

/// The text of OFL.txt for a font: its copyright line, as the font states it,
/// over the licence. The licence's own first lines are a form to fill in
/// (`Copyright (c) <dates>, <Copyright Holder>`), and a file that ships the
/// form names nobody. No name is reserved, because the font states none.
fn ofl_txt(info: &FontInfo) -> String {
    let copyright = info.copyright.clone().unwrap_or_else(|| {
        let holder = info.designer.clone().unwrap_or_else(|| info.family.clone());
        let year = time::OffsetDateTime::now_utc().year();
        format!("Copyright (c) {year}, {holder}")
    });
    format!("{}\n\n{OFL_TXT}", copyright.trim_end())
}

/// `font release`: build and license every style of the family, and zip it
/// with OFL.txt into `out`. The licensing is recorded as one undo step per
/// style.
pub(crate) fn release(
    session: &mut Session<UfoStore>,
    out: &Path,
    license: Option<ReleaseLicense>,
    dry_run: bool,
) -> Result<Value> {
    let ofl = matches!(license, Some(ReleaseLicense::Ofl));
    let actor = session.actor().to_owned();
    let ds = session.store().designspace_path().map(Path::to_path_buf);
    let styles = match &ds {
        Some(ds) => UfoStore::family_styles(ds)?,
        None => Vec::new(),
    };
    let open_ufo = session.store().ufo_path().to_path_buf();
    let others: Vec<_> = styles.into_iter().filter(|s| s.ufo != open_ufo).collect();

    if dry_run {
        let mut rows = Vec::new();
        rows.push(planned(session.font()));
        if let Some(ds) = &ds {
            for style in &others {
                let font = UfoStore::open_style(ds, Some(&style.name))?.load()?;
                rows.push(planned(&font));
            }
        }
        return Ok(json!({
            "dry_run": true,
            "out": out.display().to_string(),
            "license": ofl.then_some("ofl"),
            "styles": rows,
            "family_zip": ofl.then(|| family_zip_path(out, &session.font().info.family)),
            "manifest": manifest_path(out),
        }));
    }

    std::fs::create_dir_all(out).map_err(|e| io_error(out, &e))?;

    let mut rows = Vec::new();
    let mut set = 0usize;
    let mut undo = Vec::new();
    // The TTF of every style by file name, for the zip of the family.
    let mut built: Vec<(String, Vec<u8>)> = Vec::new();

    // The open style first, then every other style of the family, in the order
    // of the family. Its licensing is set from what the style does not yet
    // state, and the style is then built from its files as they now stand.
    let (open_row, ttf) = release_style(session, out, ofl)?;
    if open_row["set"] == true {
        set += 1;
        undo.push(open_row["undo"].clone());
    }
    rows.push(open_row);
    built.push(ttf);

    for style in &others {
        let ds = ds
            .as_ref()
            .ok_or_else(|| Error::new(ErrorCode::Internal, "a family style has no designspace"))?;
        let store = UfoStore::open_style(ds, Some(&style.name))?;
        let mut other = Session::open(store, &actor)?;
        let (mut row, ttf) = release_style(&mut other, out, ofl)?;
        row["style"] = json!(style.name);
        if row["set"] == true {
            set += 1;
            undo.push(row["undo"].clone());
        }
        rows.push(row);
        built.push(ttf);
    }

    // One zip of the whole family, named after it, the way a site offers a
    // family for download: the TTF of every style, with the licence beside
    // them.
    let family_zip = if ofl {
        let path = family_zip_path(out, &session.font().info.family);
        let mut entries: Vec<(&str, &[u8])> = built
            .iter()
            .map(|(name, bytes)| (name.as_str(), bytes.as_slice()))
            .collect();
        let licence = ofl_txt(&session.font().info);
        entries.push(("OFL.txt", licence.as_bytes()));
        let bytes = zip(&entries)?;
        std::fs::write(&path, bytes).map_err(|e| io_error(&path, &e))?;
        Some(path)
    } else {
        None
    };

    // The folder describes itself: a site or a script reads release.json for
    // the files, their sizes and the counts, instead of this reply.
    let manifest = manifest(&session.font().info.family, &rows, family_zip.as_deref())?;
    let manifest_file = manifest_path(out);
    let mut text = serde_json::to_vec_pretty(&manifest).map_err(|e| {
        Error::new(
            ErrorCode::Internal,
            format!("release.json could not be written: {e}"),
        )
    })?;
    text.push(b'\n');
    std::fs::write(&manifest_file, text).map_err(|e| io_error(&manifest_file, &e))?;

    let several = rows.len() > 1;
    let one_undo = (undo.len() == 1).then(|| undo.pop()).flatten();
    let next = if set == 0 {
        format!(
            "Every style already says its licence; the built fonts and zips are in {}. {}",
            out.display(),
            if ofl {
                "Nothing was recorded in the history."
            } else {
                "Pass --license ofl to set the SIL Open Font License where a style does not say it."
            }
        )
    } else if several {
        format!(
            "The {} styles' licensing is one undo step each (`undo` per style); the fonts, WOFF2s, WOFFs and zips are in {}.",
            rows.len(),
            out.display()
        )
    } else {
        format!(
            "The licensing is one undo step (`undo`); the font, WOFF2, WOFF and zip are in {}.",
            out.display()
        )
    };
    let next = match &family_zip {
        Some(zip) => format!(
            "{next} Hand the family out as {}: every style's TTF with OFL.txt; each style's `characters` and `glyphs` are what a page about it quotes.",
            zip.display()
        ),
        None => next,
    };
    let next = format!(
        "{next} release.json beside the files lists the family, its version, every file with its size and each style's counts, for a site or a script to read."
    );
    Ok(json!({
        "dir": out.display().to_string(),
        "license": ofl.then_some("ofl"),
        "styles": rows,
        "family_zip": family_zip.map(|p| p.display().to_string()),
        "manifest": manifest_file.display().to_string(),
        "set": set,
        "undo": one_undo.unwrap_or(Value::Null),
        "next": next,
    }))
}

/// Where the description of the folder goes.
fn manifest_path(out: &Path) -> PathBuf {
    out.join("release.json")
}

/// What `release.json` holds: the family and its version (when every style
/// states the same one); each style with its files and their sizes, its
/// characters and glyphs, and the licence that it states; and the zip of the
/// family. It holds file names, not paths, because the folder is what gets
/// shared.
fn manifest(family: &str, rows: &[Value], family_zip: Option<&Path>) -> Result<Value> {
    let file = |path: &Value| -> Result<Value> {
        let Some(path) = path.as_str() else {
            return Ok(Value::Null);
        };
        let path = Path::new(path);
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let bytes = std::fs::metadata(path)
            .map_err(|e| io_error(path, &e))?
            .len();
        Ok(json!({ "file": name, "bytes": bytes }))
    };
    let mut styles = Vec::with_capacity(rows.len());
    for row in rows {
        let info = &row["info"];
        styles.push(json!({
            "style": row["style"],
            "version": info["version"],
            "ttf": file(&row["ttf"])?,
            "woff2": file(&row["woff2"])?,
            "woff": file(&row["woff"])?,
            "zip": file(&row["zip"])?,
            "characters": row["characters"],
            "glyphs": row["glyphs"],
            "license": info["license"].as_str().map(|name| json!({
                "name": name,
                "url": info["license_url"],
                "copyright": info["copyright"],
            })),
        }));
    }
    let versions: Vec<&Value> = rows.iter().map(|r| &r["info"]["version"]).collect();
    let version = match versions.first() {
        Some(first) if versions.iter().all(|v| *v == *first) => (*first).clone(),
        _ => Value::Null,
    };
    let family_zip = match family_zip {
        Some(path) => file(&json!(path.display().to_string()))?,
        None => Value::Null,
    };
    Ok(json!({
        "family": family,
        "version": version,
        "styles": styles,
        "family_zip": family_zip,
    }))
}

/// Where the zip of the family goes: the words of the family name, lowercased
/// and joined with hyphens (`Lords Connected` → `lords-connected.zip`). A site
/// serves it under that name.
fn family_zip_path(out: &Path, family: &str) -> PathBuf {
    let words: Vec<String> = family
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect();
    let name = if words.is_empty() {
        "family".to_owned()
    } else {
        words.join("-")
    };
    out.join(format!("{name}.zip"))
}

/// What `--license ofl` would set on a style, worked out from its font.
fn planned(font: &Font) -> Value {
    let info = ofl_info(&font.info);
    json!({
        "style": font.info.style_name,
        "set": info.is_some(),
        "license": info.map(|i| json!({
            "copyright": i.copyright,
            "license": i.license,
            "license_url": i.license_url,
            "version": i.version,
        })),
    })
}

/// Set the licence that a style does not yet state (one undo step). Then build
/// the style into `out` as TrueType, WOFF2 and WOFF, and zip its TTF with
/// OFL.txt. Returns the row of the style and its TTF (file name and bytes) for
/// the zip of the family.
fn release_style(
    session: &mut Session<UfoStore>,
    out: &Path,
    ofl: bool,
) -> Result<(Value, (String, Vec<u8>))> {
    let mut row = json!({ "set": false, "undo": null });
    if ofl && let Some(info) = ofl_info(&session.font().info) {
        // Set this in this style alone. The release sets every style itself,
        // so nothing needs to be carried to the family, and each style keeps
        // its one undo step.
        session.execute(Op::SetInfo { info: info.clone() })?;
        row["set"] = json!(true);
        let (heads, _) = session.history_tail(1)?;
        if let Some(entry) = heads.last() {
            row["undo"] = json!({ "id": entry.id, "summary": entry.summary });
        }
        row["license"] = json!({
            "copyright": info.copyright,
            "license": info.license,
            "license_url": info.license_url,
            "version": info.version,
        });
    }
    let font = session.font().clone();
    let source = session.store().build_path().to_path_buf();
    let (ttf, web, zip) = build_one(&font, &source, out, ofl)?;
    let bytes = std::fs::read(&ttf).map_err(|e| io_error(&ttf, &e))?;
    // What a page about the font quotes: the counts of its characters and glyphs.
    let counts = loveletter_compile::built_counts(&bytes)?;
    row["style"] = json!(font.info.style_name);
    // What the style states about itself once released, for release.json.
    row["info"] = json!({
        "family": font.info.family,
        "version": font.info.version,
        "copyright": font.info.copyright,
        "license": font.info.license,
        "license_url": font.info.license_url,
    });
    row["ttf"] = json!(ttf.display().to_string());
    row["woff2"] = json!(web.woff2.display().to_string());
    row["woff"] = json!(web.woff.display().to_string());
    row["zip"] = zip.map_or(Value::Null, |p| json!(p.display().to_string()));
    row["bytes"] = json!(bytes.len());
    row["characters"] = json!(counts.characters);
    row["glyphs"] = json!(counts.glyphs);
    let name = ttf.file_name().map_or_else(
        || format!("{}.ttf", file_part(&font.info.style_name)),
        |n| n.to_string_lossy().into_owned(),
    );
    Ok((row, (name, bytes)))
}

/// Build one style into `out` as `font build` builds it (hinted, with `gasp`
/// kept), plus its WOFF2 and WOFF files and, with `ofl`, the zip of its TTF
/// with OFL.txt. Without `ofl` there is no zip, because the licence that the
/// font states is its own, and it is not necessarily the OFL.
fn build_one(
    font: &Font,
    source: &Path,
    out: &Path,
    ofl: bool,
) -> Result<(PathBuf, WebFonts, Option<PathBuf>)> {
    let stem = format!(
        "{}-{}",
        file_part(&font.info.family),
        file_part(&font.info.style_name)
    );
    let ttf_path = out.join(format!("{stem}.ttf"));
    let has_colour = font.glyphs.values().any(|g| !g.layers.is_empty());
    if has_colour {
        loveletter_compile::compile_color(font, &ttf_path)?;
    } else {
        loveletter_compile::compile(source, &ttf_path)?;
    }
    loveletter_compile::hinting::hint_file(font, &ttf_path)?;
    let ttf = std::fs::read(&ttf_path).map_err(|e| io_error(&ttf_path, &e))?;
    let woff2_path = out.join(format!("{stem}.woff2"));
    let woff2 = loveletter_compile::web_font::woff2(&ttf)?;
    std::fs::write(&woff2_path, woff2).map_err(|e| io_error(&woff2_path, &e))?;
    let woff_path = out.join(format!("{stem}.woff"));
    let woff = loveletter_compile::web_font::woff(&ttf)?;
    std::fs::write(&woff_path, woff).map_err(|e| io_error(&woff_path, &e))?;
    let zip_path = ofl.then(|| {
        let zip = zip(&[
            (format!("{stem}.ttf").as_str(), ttf.as_slice()),
            ("OFL.txt", ofl_txt(&font.info).as_bytes()),
        ])?;
        let zip_path = out.join(format!("{stem}.zip"));
        std::fs::write(&zip_path, zip).map_err(|e| io_error(&zip_path, &e))?;
        Ok::<_, Error>(zip_path)
    });
    let zip_path = match zip_path {
        Some(p) => Some(p?),
        None => None,
    };
    Ok((
        ttf_path,
        WebFonts {
            woff2: woff2_path,
            woff: woff_path,
        },
        zip_path,
    ))
}

/// The web fonts of a style, written beside its TrueType file.
struct WebFonts {
    woff2: PathBuf,
    woff: PathBuf,
}

/// The licence that `--license ofl` sets on a style. What the style does not
/// yet state is filled in, and what it states is kept. Returns `None` when it
/// already states everything.
fn ofl_info(now: &FontInfo) -> Option<FontInfo> {
    let mut info = now.clone();
    let mut changed = false;
    if info.license.is_none() {
        info.license = Some(OFL_LICENSE.to_owned());
        changed = true;
    }
    if info.license_url.is_none() {
        info.license_url = Some(OFL_URL.to_owned());
        changed = true;
    }
    if info.version.is_none() {
        info.version = Some(FIRST_VERSION.to_owned());
        changed = true;
    }
    if info.copyright.is_none() {
        let holder = info.designer.clone().unwrap_or_else(|| info.family.clone());
        let year = time::OffsetDateTime::now_utc().year();
        info.copyright = Some(format!("Copyright (c) {year}, {holder}"));
        changed = true;
    }
    changed.then_some(info)
}

/// A family or style name as it goes into a file name: letters and digits are
/// kept, and anything else is dropped (`Bold Italic` → `BoldItalic`).
fn file_part(name: &str) -> String {
    name.chars().filter(|c| c.is_alphanumeric()).collect()
}

fn io_error(path: &Path, e: &std::io::Error) -> Error {
    Error::new(
        ErrorCode::Io,
        format!("cannot read or write {}: {e}", path.display()),
    )
    .with_detail("path", path.display().to_string())
}

/// A minimal ZIP archive. Each entry is compressed with DEFLATE, with its
/// CRC-32 and sizes recorded, behind the local headers and the central
/// directory that every unzip tool reads. There are no directories and no
/// timestamps (1980-01-01), and names are UTF-8.
fn zip(files: &[(&str, &[u8])]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in files {
        let name = name.as_bytes();
        let crc = crc32(data);
        let compressed = deflate(data)?;
        let offset = u32::try_from(out.len())
            .map_err(|_| Error::new(ErrorCode::Internal, "the zip grew past 4 GB"))?;
        // Local file header.
        out.extend_from_slice(&0x0403_4B50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed 2.0
        out.extend_from_slice(&0x0800u16.to_le_bytes()); // UTF-8 names
        out.extend_from_slice(&8u16.to_le_bytes()); // DEFLATE
        out.extend_from_slice(&0u16.to_le_bytes()); // mod time 00:00
        out.extend_from_slice(&0x21u16.to_le_bytes()); // mod date 1980-01-01
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra length
        out.extend_from_slice(name);
        out.extend_from_slice(&compressed);

        // Central directory entry.
        central.extend_from_slice(&0x0201_4B50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes()); // version made by 2.0
        central.extend_from_slice(&20u16.to_le_bytes()); // version needed 2.0
        central.extend_from_slice(&0x0800u16.to_le_bytes());
        central.extend_from_slice(&8u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0x21u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
        central.extend_from_slice(&(data.len() as u32).to_le_bytes());
        central.extend_from_slice(&(name.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes()); // extra length
        central.extend_from_slice(&0u16.to_le_bytes()); // comment length
        central.extend_from_slice(&0u16.to_le_bytes()); // disk number start
        central.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
        central.extend_from_slice(&0u32.to_le_bytes()); // external attrs
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name);
    }
    let cd_offset = u32::try_from(out.len())
        .map_err(|_| Error::new(ErrorCode::Internal, "the zip grew past 4 GB"))?;
    let cd_size = u32::try_from(central.len())
        .map_err(|_| Error::new(ErrorCode::Internal, "the zip grew past 4 GB"))?;
    let count = u16::try_from(files.len())
        .map_err(|_| Error::new(ErrorCode::Internal, "too many files in one zip"))?;
    out.extend_from_slice(&central);
    // End of central directory.
    out.extend_from_slice(&0x0605_4B50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // this disk
    out.extend_from_slice(&0u16.to_le_bytes()); // central directory disk
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // comment length
    Ok(out)
}

/// DEFLATE (raw, with no zlib header), the compression that ZIP files use.
fn deflate(data: &[u8]) -> Result<Vec<u8>> {
    use flate2::Compression;
    use flate2::write::DeflateEncoder;
    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(data).map_err(|e| {
        Error::new(
            ErrorCode::Internal,
            format!("compressing the zip failed: {e}"),
        )
    })?;
    encoder.finish().map_err(|e| {
        Error::new(
            ErrorCode::Internal,
            format!("compressing the zip failed: {e}"),
        )
    })
}

/// CRC-32 (IEEE, reflected), the checksum that every ZIP entry carries.
fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

/// `font release-check`: build every style of the family into a folder of
/// its own under the history, and read the built files for what a foundry's
/// gate refuses. The reply lists the styles checked and the findings, each
/// with its fix; nothing is written to the font.
pub(crate) fn release_check(session: &mut Session<UfoStore>) -> Result<Value> {
    let ds = session.store().designspace_path().map(Path::to_path_buf);
    let styles = match &ds {
        Some(ds) => UfoStore::family_styles(ds)?,
        None => Vec::new(),
    };
    let work = session
        .store()
        .root()
        .join(loveletter_font::session::HISTORY_DIR)
        .join("release-check");
    std::fs::create_dir_all(&work).map_err(|e| io_error(&work, &e))?;
    let mut built = Vec::new();
    let open_ufo = session.store().ufo_path().to_path_buf();
    // The open style, then every other style, in the family's order.
    let own = session.font().clone();
    let own_name = own.info.style_name.clone();
    let own_location = styles
        .iter()
        .find(|s| s.ufo == open_ufo)
        .map(|s| s.location.clone())
        .unwrap_or_default();
    built.push(built_style(
        &own,
        session.store().build_path(),
        &work,
        &own_name,
        own_location,
    )?);
    for style in styles.iter().filter(|s| s.ufo != open_ufo) {
        let ds = ds
            .as_ref()
            .ok_or_else(|| Error::new(ErrorCode::Internal, "a family style has no designspace"))?;
        let store = UfoStore::open_style(ds, Some(&style.name))?;
        let font = store.load()?;
        built.push(built_style(
            &font,
            store.build_path(),
            &work,
            &style.name,
            style.location.clone(),
        )?);
    }
    let findings = loveletter_compile::release_check::release_check(&built)?;
    let checked: Vec<&str> = built.iter().map(|b| b.name.as_str()).collect();
    let mut counts: std::collections::BTreeMap<&str, usize> = Default::default();
    for f in &findings {
        *counts.entry(f.code.as_str()).or_default() += 1;
    }
    Ok(json!({
        "styles": checked,
        "findings": findings,
        "counts": counts,
        "next_step": if findings.is_empty() {
            "The family passes: `font release --out <folder>` builds and zips it.".to_owned()
        } else {
            format!(
                "Run each finding's fix, worst first; `font release --license ofl` states the licence, copyright and version in one step. {} findings.",
                findings.len()
            )
        },
    }))
}

/// Build one style for the check, into `work`, and gather what the check
/// reads beside its bytes.
fn built_style(
    font: &Font,
    source: &Path,
    work: &Path,
    name: &str,
    location: std::collections::BTreeMap<String, f64>,
) -> Result<loveletter_compile::release_check::BuiltStyle> {
    let ttf = work.join(format!("{}.ttf", file_part(name)));
    let built = if font.glyphs.values().any(|g| !g.layers.is_empty()) {
        loveletter_compile::compile_color(font, &ttf)?
    } else {
        loveletter_compile::compile(source, &ttf)?
    };
    let bytes = std::fs::read(&built.path).map_err(|e| io_error(&built.path, &e))?;
    let built_names = loveletter_compile::built_names::BuiltNames::of(font);
    let marks = font
        .glyphs
        .values()
        .filter(|g| g.is_mark())
        .map(|g| built_names.built(&g.name).to_owned())
        .collect();
    Ok(loveletter_compile::release_check::BuiltStyle {
        name: name.to_owned(),
        ttf: bytes,
        location,
        marks,
    })
}

/// `font release-web`: every style of the family cut down to the characters
/// that `request` asks for, written as WOFF2 into `out` with its stylesheet.
/// With `dry_run`, the plan alone: what each style lacks and the files it
/// would be written as. Nothing in the font changes.
pub(crate) fn release_web(
    session: &mut Session<UfoStore>,
    out: &Path,
    request: &loveletter_compile::web_release::Request,
    dry_run: bool,
) -> Result<Value> {
    let to_json = |v: std::result::Result<Value, serde_json::Error>| {
        v.map_err(|e| {
            Error::new(
                ErrorCode::Internal,
                format!("the reply could not be written: {e}"),
            )
        })
    };
    if dry_run {
        let plan =
            loveletter_compile::web_release::plan(session.store(), session.font(), request, out)?;
        return to_json(serde_json::to_value(plan));
    }
    // The command line is stopped by its signals; nothing asks it to stop
    // halfway otherwise.
    let never = std::sync::atomic::AtomicBool::new(false);
    let written = loveletter_compile::web_release::release_web(
        session.store(),
        session.font(),
        request,
        out,
        &never,
    )?;
    to_json(serde_json::to_value(written))
}
