//! An older copy of the same font installed on the system. An app that
//! finds a font by its name (a browser given `font-family: Demo`, a text
//! editor, a design tool) prefers the installed copy to a web font or a
//! file of the same family and style. So a person who checks a new build
//! keeps seeing the old drawing, and nothing tells them why. `font build`
//! and the apps' Export read the installed fonts' names. They report which
//! file shadows the one just built, so that it can be removed or replaced.
//!
//! Only the name and head tables of each installed file are read, never the
//! whole file, so a folder of large fonts is read in a moment.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use read_fonts::tables::head::Head;
use read_fonts::tables::name::Name;
use read_fonts::types::NameId;
use read_fonts::{FontData, FontRead, FontRef, TableProvider};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Where to look for installed fonts instead of the system's own places:
/// folders separated as `PATH` separates them (`:` on macOS and Linux, `;`
/// on Windows).
/// When it is set, no font service is asked (Core Text, fontconfig or
/// DirectWrite): only the folders that an agent or a test names are read.
pub const INSTALLED_FONTS_ENV: &str = "LOVELETTER_INSTALLED_FONTS";

/// An installed font of the same family and style as the one just built,
/// older than it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct InstalledCopy {
    /// The installed file.
    pub path: String,
    /// Its family and style names, as its name table gives them.
    pub family: String,
    pub style: String,
    /// Its version (the head table's font revision), to three places.
    pub version: String,
    /// The day it was built (the head table's modified date), `YYYY-MM-DD`.
    pub built: Option<String>,
}

/// What a font file records about itself: family, style, PostScript name,
/// revision and the head's modified time (seconds since 1904).
#[derive(Debug, Clone, PartialEq)]
struct Identity {
    family: String,
    style: String,
    postscript: String,
    revision: f64,
    modified: i64,
}

/// The folders installed fonts are read from: [`INSTALLED_FONTS_ENV`] when
/// set, else the places that a person installs fonts to. On macOS that is the
/// user's and the computer's Fonts folders (where Font Book puts them; the
/// system's own fonts are not a person's copies). On Linux, fontconfig's
/// list of every font it serves (`fc-list`), and the usual font folders
/// when fontconfig is not there. On Windows, the person's own Fonts folder
/// and the computer's, where a font installed for every user goes.
pub fn installed_font_files() -> Vec<PathBuf> {
    if let Some(dirs) = std::env::var_os(INSTALLED_FONTS_ENV) {
        let dirs: Vec<PathBuf> = std::env::split_paths(&dirs).collect();
        return crate::kern_reference::list_fonts(&dirs);
    }
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let mut dirs: Vec<PathBuf> = Vec::new();
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = &home {
            dirs.push(home.join("Library/Fonts"));
        }
        dirs.push(PathBuf::from("/Library/Fonts"));
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Some(files) = fontconfig_files() {
            return files;
        }
        if let Some(home) = &home {
            dirs.push(home.join(".local/share/fonts"));
            dirs.push(home.join(".fonts"));
        }
        dirs.push(PathBuf::from("/usr/local/share/fonts"));
        dirs.push(PathBuf::from("/usr/share/fonts"));
    }
    #[cfg(windows)]
    {
        let _ = &home;
        dirs.extend(crate::kern_reference::windows_font_dirs().into_iter().rev());
    }
    crate::kern_reference::list_fonts(&dirs)
}

/// Every font file fontconfig serves, `None` when `fc-list` cannot be run.
#[cfg(all(unix, not(target_os = "macos")))]
fn fontconfig_files() -> Option<Vec<PathBuf>> {
    let out = std::process::Command::new("fc-list")
        .args(["--format", "%{file}\n"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let mut files: Vec<PathBuf> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|l| !l.is_empty())
        .map(PathBuf::from)
        .collect();
    files.sort();
    files.dedup();
    Some(files)
}

/// A name from a name table: the typographic one (`preferred`) when the
/// table has it, else the legacy one; empty when it has neither. An English
/// record comes first, so a font whose table lists its Japanese name first
/// (Hiragino Sans GB) is found by the name that people type.
fn name_in(name: &Name<'_>, preferred: NameId, legacy: NameId) -> String {
    let english = |r: &read_fonts::tables::name::NameRecord| {
        (r.platform_id() == 3 && r.language_id() == 0x409)
            || (r.platform_id() == 1 && r.language_id() == 0)
    };
    let find = |id: NameId| {
        let records: Vec<_> = name
            .name_record()
            .iter()
            .filter(|r| r.name_id() == id)
            .collect();
        records
            .iter()
            .filter(|r| english(r))
            .chain(records.iter())
            .find_map(|r| r.string(name.string_data()).ok().map(|s| s.to_string()))
            .filter(|s| !s.is_empty())
    };
    find(preferred).or_else(|| find(legacy)).unwrap_or_default()
}

fn identity_of(name: &Name<'_>, head: &Head<'_>) -> Identity {
    Identity {
        family: name_in(name, NameId::TYPOGRAPHIC_FAMILY_NAME, NameId::FAMILY_NAME),
        style: name_in(
            name,
            NameId::TYPOGRAPHIC_SUBFAMILY_NAME,
            NameId::SUBFAMILY_NAME,
        ),
        postscript: name_in(name, NameId::POSTSCRIPT_NAME, NameId::POSTSCRIPT_NAME),
        revision: head.font_revision().to_f64(),
        modified: head.modified().as_secs(),
    }
}

/// The identity of a font held whole in memory: the one just built.
fn identity_of_bytes(bytes: &[u8]) -> Option<Identity> {
    let font = FontRef::new(bytes).ok()?;
    Some(identity_of(&font.name().ok()?, &font.head().ok()?))
}

fn read_at(file: &mut File, offset: u64, len: usize) -> Option<Vec<u8>> {
    file.seek(SeekFrom::Start(offset)).ok()?;
    let mut buf = vec![0; len];
    file.read_exact(&mut buf).ok()?;
    Some(buf)
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(b.get(at..at + 2)?.try_into().ok()?))
}

/// The identities of the faces in an installed file (one for a `.ttf` or
/// `.otf`, each face of a `.ttc`), read from its name and head tables
/// alone. Empty for a file that is no font.
fn identities_in(path: &Path) -> Vec<Identity> {
    face_identities_in(path)
        .into_iter()
        .map(|(_, identity)| identity)
        .collect()
}

/// The fonts that `font compare` tries when none is named: the platform's
/// own text faces, for the scripts that loveletter's templates draw, in the
/// order to try them. A face that is not installed is skipped, and so is a
/// face whose outlines loveletter cannot read ([`unreadable_outlines`]).
#[cfg(target_os = "macos")]
pub const COMPARE_FONTS: &[&str] = &[
    "PingFang SC",
    "Hiragino Sans GB",
    "Heiti SC",
    "Hiragino Sans",
    "Apple SD Gothic Neo",
    "Geeza Pro",
    "Thonburi",
    "Kohinoor Devanagari",
    "Kohinoor Bangla",
    "Gujarati Sangam MN",
    "Gurmukhi MN",
    "Kannada Sangam MN",
    "Malayalam Sangam MN",
    "Tamil Sangam MN",
    "Telugu Sangam MN",
    "Helvetica Neue",
    "Arial",
];
/// The fonts that `font compare` tries when none is named (see the macOS
/// list): the faces that Windows sets its text in.
#[cfg(windows)]
pub const COMPARE_FONTS: &[&str] = &[
    "Microsoft YaHei",
    "Yu Gothic",
    "Malgun Gothic",
    "Segoe UI",
    "Leelawadee UI",
    "Nirmala UI",
    "Arial",
];
/// The fonts that `font compare` tries when none is named (see the macOS list).
#[cfg(not(any(target_os = "macos", windows)))]
pub const COMPARE_FONTS: &[&str] = &[
    "Noto Sans CJK SC",
    "Noto Sans",
    "Noto Sans Arabic",
    "Noto Sans Thai",
    "Noto Sans Devanagari",
    "DejaVu Sans",
];

/// One face of a font installed on the machine, as `font compare` takes it
/// for a reference.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct InstalledFace {
    /// The file that holds the face.
    pub path: String,
    /// Which face of the file, first is 0 (a `.ttc` holds several).
    pub face: u32,
    /// Its family and style names, as its name table gives them.
    pub family: String,
    pub style: String,
}

/// Every face of every font installed on the machine, the system's own
/// fonts included, as the files in the font folders name them. With
/// [`INSTALLED_FONTS_ENV`] set, only the folders it names are read.
/// [`find_installed`] asks the platform's font service first, which also
/// knows the faces whose files lie elsewhere.
pub fn installed_faces() -> Vec<InstalledFace> {
    scanned_faces().faces
}

/// [`installed_faces`] with the PostScript name of each face.
fn scanned_faces() -> Answers {
    let files = if let Some(dirs) = std::env::var_os(INSTALLED_FONTS_ENV) {
        let dirs: Vec<PathBuf> = std::env::split_paths(&dirs).collect();
        crate::kern_reference::list_fonts(&dirs)
    } else {
        #[cfg(all(unix, not(target_os = "macos")))]
        if let Some(files) = fontconfig_files() {
            return faces_of(&files);
        }
        crate::kern_reference::list_fonts(&crate::kern_reference::system_font_dirs())
    };
    faces_of(&files)
}

fn faces_of(files: &[PathBuf]) -> Answers {
    let mut answers = Answers::default();
    for path in files {
        for (face, id) in face_identities_in(path) {
            answers.push(
                InstalledFace {
                    path: path.display().to_string(),
                    face,
                    family: id.family,
                    style: id.style,
                },
                vec![id.postscript],
            );
        }
    }
    answers
}

/// A name as [`face_named`] compares it: without case, spaces or hyphens.
fn name_key(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .flat_map(char::to_lowercase)
        .collect()
}

/// The face that `name` names among `faces`: a family and its style
/// (`Hiragino Sans GB W3`), or a family alone, whose regular face comes
/// first. Case, spaces and hyphens do not count.
pub fn face_named<'a>(name: &str, faces: &'a [InstalledFace]) -> Option<&'a InstalledFace> {
    let wanted = name_key(name);
    let regular = |f: &&InstalledFace| {
        matches!(
            name_key(&f.style).as_str(),
            "regular" | "roman" | "book" | "normal" | "w3" | "medium"
        )
    };
    faces
        .iter()
        .find(|f| name_key(&format!("{}{}", f.family, f.style)) == wanted)
        .or_else(|| {
            let family: Vec<&InstalledFace> = faces
                .iter()
                .filter(|f| name_key(&f.family) == wanted)
                .collect();
            family
                .iter()
                .find(|f| regular(f))
                .or_else(|| family.first())
                .copied()
        })
}

/// Each installed face that `names` name, in the same order: `None` where
/// no installed face has that name. A name is a family (`Hiragino Sans
/// GB`, whose regular face comes first), a family and a style (`Hiragino
/// Sans GB W3`), or a face's full or PostScript name (`HiraginoSansGB-W3`).
///
/// loveletter asks the platform's font service first: Core Text on macOS,
/// fontconfig on Linux, DirectWrite on Windows. The service knows every
/// face that apps can use, wherever its file lies. On macOS, PingFang SC
/// lies outside the Fonts folders, so only the service finds it. On
/// Windows, only the service knows a family by its name in another
/// language (`微软雅黑` for Microsoft YaHei). loveletter looks for a name
/// that the service does not know in the files of the font folders, by the
/// names in their tables. It does the same for every name when the service
/// cannot be asked. With [`INSTALLED_FONTS_ENV`] set, loveletter reads only
/// the folders that it names and asks no service.
pub fn find_installed(names: &[String]) -> Vec<Option<InstalledFace>> {
    let mut found: Vec<Option<InstalledFace>> = vec![None; names.len()];
    if std::env::var_os(INSTALLED_FONTS_ENV).is_none() && !names.is_empty() {
        #[cfg(target_os = "macos")]
        if let Some(asked) = core_text_faces(names) {
            found = asked;
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        if let Some(asked) = fontconfig_faces(names) {
            found = asked;
        }
        #[cfg(windows)]
        if let Some(asked) = direct_write_faces(names) {
            found = asked;
        }
    }
    if found.iter().any(Option::is_none) {
        let scanned = scanned_faces();
        for (slot, name) in found.iter_mut().zip(names) {
            if slot.is_none() {
                *slot = scanned.pick(name);
            }
        }
    }
    found
}

/// Installed faces as a font service or the files in the font folders name
/// them, with the other names that a person may type for each.
#[derive(Debug, Default)]
struct Answers {
    faces: Vec<InstalledFace>,
    /// The full and PostScript names of each face in `faces`, in the same
    /// order.
    other_names: Vec<Vec<String>>,
}

impl Answers {
    fn push(&mut self, face: InstalledFace, other_names: Vec<String>) {
        self.faces.push(face);
        self.other_names.push(other_names);
    }

    /// The face that `name` names: by family and style as [`face_named`]
    /// matches them, else by its full or PostScript name.
    fn pick(&self, name: &str) -> Option<InstalledFace> {
        if let Some(face) = face_named(name, &self.faces) {
            return Some(face.clone());
        }
        let wanted = name_key(name);
        self.other_names
            .iter()
            .position(|names| names.iter().any(|n| name_key(n) == wanted))
            .and_then(|at| self.faces.get(at))
            .cloned()
    }
}

/// The script that asks Core Text for the faces of each name passed to it:
/// the faces of the family of that name, and the face of that full or
/// PostScript name. It writes one line per face: the place of the name in
/// the list, the file, and the face's PostScript, family and style names,
/// separated by tabs. A face that Core Text knows but that is not on the
/// disk (a font that macOS can download) has no file and is left out.
#[cfg(target_os = "macos")]
const CORE_TEXT_SCRIPT: &str = r#"
ObjC.import("CoreText");
function run(names) {
  var key = function (ref) { return ObjC.castRefToObject(ref); };
  var rows = [];
  names.forEach(function (name, at) {
    [$.kCTFontFamilyNameAttribute, $.kCTFontNameAttribute].forEach(function (by) {
      var asked = $.CTFontDescriptorCreateWithAttributes(
        $.NSDictionary.dictionaryWithObjectForKey($(name), key(by)));
      var faces = ObjC.castRefToObject($.CTFontDescriptorCreateMatchingFontDescriptors(
        asked, $.NSSet.setWithObject(key(by))));
      if (faces.isNil()) return;
      for (var i = 0; i < faces.count; i++) {
        var face = faces.objectAtIndex(i);
        var url = face.objectForKey(key($.kCTFontURLAttribute));
        if (url.isNil()) continue;
        rows.push([at, url.path.js,
          ObjC.unwrap(face.objectForKey(key($.kCTFontNameAttribute))),
          ObjC.unwrap(face.objectForKey(key($.kCTFontFamilyNameAttribute))),
          ObjC.unwrap(face.objectForKey(key($.kCTFontStyleNameAttribute)))].join("\t"));
      }
    });
  });
  return rows.join("\n");
}
"#;

/// The face of each name as Core Text finds it, `None` where it finds
/// none. The whole answer is `None` when Core Text cannot be asked.
///
/// loveletter asks through `osascript`, whose JavaScript reaches Core Text's
/// own functions. So the CLI links no platform framework and needs no
/// unsafe code. fontconfig on Linux is asked the same way, through its own
/// tool.
#[cfg(target_os = "macos")]
fn core_text_faces(names: &[String]) -> Option<Vec<Option<InstalledFace>>> {
    let out = std::process::Command::new("osascript")
        .args(["-l", "JavaScript", "-e", CORE_TEXT_SCRIPT, "--"])
        .args(names)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let listing = String::from_utf8_lossy(&out.stdout);
    let mut per_name: Vec<Answers> = names.iter().map(|_| Answers::default()).collect();
    let mut files: std::collections::HashMap<String, Vec<(u32, Identity)>> =
        std::collections::HashMap::new();
    for row in core_text_listing(&listing) {
        let Some(answers) = per_name.get_mut(row.asked) else {
            continue;
        };
        let faces = files
            .entry(row.path.clone())
            .or_insert_with(|| face_identities_in(Path::new(&row.path)));
        let Some(face) = face_index(faces, &row.postscript, &row.family) else {
            continue;
        };
        answers.push(
            InstalledFace {
                path: row.path,
                face,
                family: row.family,
                style: row.style,
            },
            vec![row.postscript],
        );
    }
    Some(
        names
            .iter()
            .zip(&per_name)
            .map(|(name, answers)| answers.pick(name))
            .collect(),
    )
}

/// One face in Core Text's answer.
#[cfg(any(test, target_os = "macos"))]
#[derive(Debug, PartialEq)]
struct CoreTextFace {
    /// The place in the list of the name that found it.
    asked: usize,
    path: String,
    postscript: String,
    family: String,
    style: String,
}

/// The faces in the lines that `CORE_TEXT_SCRIPT` writes.
#[cfg(any(test, target_os = "macos"))]
fn core_text_listing(listing: &str) -> Vec<CoreTextFace> {
    listing
        .lines()
        .filter_map(|line| {
            let mut fields = line.split('\t');
            Some(CoreTextFace {
                asked: fields.next()?.parse().ok()?,
                path: fields.next().filter(|p| !p.is_empty())?.to_owned(),
                postscript: fields.next()?.to_owned(),
                family: fields.next()?.to_owned(),
                style: fields.next().unwrap_or_default().to_owned(),
            })
        })
        .collect()
}

/// Which face of a file Core Text means. Core Text names a face but not
/// its place in a collection, so loveletter finds the place by the name:
/// the face with that PostScript name, else the face of that family, else
/// the only face. The family decides for a named instance of a variable
/// face. PingFang SC Regular is one: its collection holds only the face
/// whose default is Medium, and loveletter reads that face.
#[cfg(any(test, target_os = "macos"))]
fn face_index(faces: &[(u32, Identity)], postscript: &str, family: &str) -> Option<u32> {
    let same = |a: &str, b: &str| !a.is_empty() && a.trim().eq_ignore_ascii_case(b.trim());
    faces
        .iter()
        .find(|(_, id)| same(&id.postscript, postscript))
        .or_else(|| faces.iter().find(|(_, id)| same(&id.family, family)))
        .or_else(|| faces.first().filter(|_| faces.len() == 1))
        .map(|(at, _)| *at)
}

/// The face of each name as fontconfig finds it, `None` where it finds
/// none. The whole answer is `None` when `fc-list` cannot be run.
#[cfg(all(unix, not(target_os = "macos")))]
fn fontconfig_faces(names: &[String]) -> Option<Vec<Option<InstalledFace>>> {
    let out = std::process::Command::new("fc-list")
        .args([
            "--format",
            "%{file}\t%{index}\t%{family}\t%{style}\t%{fullname}\t%{postscriptname}\n",
        ])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let answers = fontconfig_answers(&String::from_utf8_lossy(&out.stdout));
    Some(names.iter().map(|name| answers.pick(name)).collect())
}

/// The faces in `fc-list`'s lines: the file, the index, then the families,
/// styles, full names and PostScript name, each list separated by commas.
/// fontconfig names a face in several languages, so each family is paired
/// with each style. A named instance of a variable face is left out
/// (fontconfig writes its number above the face's own, in the index's
/// upper half). loveletter reads a face at its default instance, so a
/// `Bold` instance would read as the default weight.
#[cfg(any(test, all(unix, not(target_os = "macos"))))]
fn fontconfig_answers(listing: &str) -> Answers {
    let list = |field: Option<&str>| -> Vec<String> {
        field
            .unwrap_or_default()
            .split(',')
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_owned)
            .collect()
    };
    let mut answers = Answers::default();
    for line in listing.lines() {
        let mut fields = line.split('\t');
        let (Some(path), Some(index)) = (
            fields.next().filter(|p| !p.is_empty()),
            fields.next().and_then(|i| i.trim().parse::<u32>().ok()),
        ) else {
            continue;
        };
        if index >> 16 != 0 {
            continue;
        }
        let families = list(fields.next());
        let mut styles = list(fields.next());
        if styles.is_empty() {
            styles.push(String::new());
        }
        let mut other_names = list(fields.next());
        other_names.extend(list(fields.next()));
        for family in &families {
            for style in &styles {
                answers.push(
                    InstalledFace {
                        path: path.to_owned(),
                        face: index,
                        family: family.clone(),
                        style: style.clone(),
                    },
                    other_names.clone(),
                );
            }
        }
    }
    answers
}

/// The face of each name as DirectWrite finds it, `None` where it finds
/// none. The whole answer is `None` when DirectWrite cannot be asked.
///
/// DirectWrite finds a family by any of its names, but it finds no face by
/// a family and a style together. So loveletter asks for the whole name as
/// a family first, then for the name without its last word, and so on, and
/// takes the first family that holds a face of the whole name. `Segoe UI
/// Semibold` is the family `Segoe UI` with its face `Semibold`.
#[cfg(windows)]
fn direct_write_faces(names: &[String]) -> Option<Vec<Option<InstalledFace>>> {
    let service = loveletter_process::font_service::FontService::open().ok()?;
    Some(
        names
            .iter()
            .map(|name| {
                family_prefixes(name).find_map(|family| {
                    let faces = service.family_faces(family).ok()?;
                    direct_write_answers(&faces).pick(name)
                })
            })
            .collect(),
    )
}

/// The whole of `name`, then `name` without its last word, and so on down
/// to its first word: the families that `name` may name.
#[cfg(any(test, windows))]
fn family_prefixes(name: &str) -> impl Iterator<Item = &str> {
    let name = name.trim();
    let shorter = name
        .char_indices()
        .rev()
        .filter(|&(_, c)| c.is_whitespace())
        .map(move |(at, _)| name[..at].trim_end());
    std::iter::once(name)
        .chain(shorter)
        .filter(|family| !family.is_empty())
}

/// The faces that DirectWrite gave, each under every pair of family and
/// style names that it has. A named instance of a variable face is left
/// out, as fontconfig's are: loveletter reads a face at its default
/// instance, so a `Bold` instance would read as the default weight.
#[cfg(any(test, windows))]
fn direct_write_answers(faces: &[loveletter_process::font_service::Face]) -> Answers {
    let mut answers = Answers::default();
    for face in faces.iter().filter(|face| face.default_instance) {
        for (family, style) in &face.names {
            answers.push(
                InstalledFace {
                    path: face.path.display().to_string(),
                    face: face.index,
                    family: family.clone(),
                    style: style.clone(),
                },
                face.other_names.clone(),
            );
        }
    }
    answers
}

/// Where each face of an open font file starts: one face for a `.ttf` or
/// `.otf`, each face of a `.ttc`.
fn face_starts(file: &mut File) -> Vec<u64> {
    let Some(header) = read_at(file, 0, 12) else {
        return Vec::new();
    };
    if header.starts_with(b"ttcf") {
        let count = u32_at(&header, 8).unwrap_or(0).min(256) as usize;
        match read_at(file, 12, 4 * count) {
            Some(offsets) => (0..count)
                .filter_map(|i| u32_at(&offsets, 4 * i).map(u64::from))
                .collect(),
            None => Vec::new(),
        }
    } else {
        vec![0]
    }
}

/// The tables of the face that starts at `start`: each tag with the
/// table's offset and length. `None` for a face that is no OpenType face (a
/// WOFF file, or no font).
fn table_records(file: &mut File, start: u64) -> Option<Vec<([u8; 4], u64, usize)>> {
    let header = read_at(file, start, 12)?;
    if !matches!(&header[0..4], [0, 1, 0, 0] | b"OTTO" | b"true" | b"typ1") {
        return None;
    }
    let tables = usize::from(u16_at(&header, 4)?);
    let records = read_at(file, start + 12, 16 * tables)?;
    Some(
        records
            .as_chunks::<16>()
            .0
            .iter()
            .map(|r| {
                (
                    [r[0], r[1], r[2], r[3]],
                    u64::from(u32_at(r, 8).unwrap_or(0)),
                    u32_at(r, 12).unwrap_or(0) as usize,
                )
            })
            .collect(),
    )
}

/// [`identities_in`] with the index of each face in its file.
fn face_identities_in(path: &Path) -> Vec<(u32, Identity)> {
    let Ok(mut file) = File::open(path) else {
        return Vec::new();
    };
    face_starts(&mut file)
        .into_iter()
        .enumerate()
        .filter_map(|(i, start)| Some((i as u32, face_identity(&mut file, start)?)))
        .collect()
}

fn face_identity(file: &mut File, start: u64) -> Option<Identity> {
    let records = table_records(file, start)?;
    let table = |tag: &[u8; 4]| -> Option<(u64, usize)> {
        records
            .iter()
            .find(|(t, _, _)| t == tag)
            .map(|(_, at, len)| (*at, *len))
    };
    let (name_at, name_len) = table(b"name")?;
    let (head_at, head_len) = table(b"head")?;
    // A name table is small; one that claims more is a broken file.
    if name_len > 4 << 20 || head_len > 1024 {
        return None;
    }
    let name_bytes = read_at(file, name_at, name_len)?;
    let head_bytes = read_at(file, head_at, head_len)?;
    let name = Name::read(FontData::new(&name_bytes)).ok()?;
    let head = Head::read(FontData::new(&head_bytes)).ok()?;
    Some(identity_of(&name, &head))
}

/// Why loveletter cannot read the outlines of face `face` of the font file
/// at `path`: the tables that hold its drawings, when none of them is one
/// that loveletter reads (`glyf`, `CFF `, `CFF2`). An empty list means that
/// the face holds no drawings that loveletter knows of. Recent macOS keeps
/// the outlines of PingFang SC in Apple's `hvgl` table, and a colour emoji
/// font may hold only pictures (`sbix`, `CBDT`). `None` when loveletter can
/// read the outlines, or when the file holds no such OpenType face (the
/// reader then says what is wrong with it).
pub fn unreadable_outlines(path: &Path, face: u32) -> Option<Vec<String>> {
    let mut file = File::open(path).ok()?;
    let start = *face_starts(&mut file).get(face as usize)?;
    let tags: Vec<[u8; 4]> = table_records(&mut file, start)?
        .into_iter()
        .map(|(tag, _, _)| tag)
        .collect();
    if tags
        .iter()
        .any(|t| matches!(t, b"glyf" | b"CFF " | b"CFF2"))
    {
        return None;
    }
    Some(
        tags.iter()
            .filter(|t| matches!(*t, b"hvgl" | b"sbix" | b"CBDT" | b"SVG "))
            .map(|t| String::from_utf8_lossy(t).trim_end().to_owned())
            .collect(),
    )
}

/// A date in the head table's count (seconds since 1904-01-01) as
/// `YYYY-MM-DD`; `None` for no date at all.
fn day_of(seconds_since_1904: i64) -> Option<String> {
    if seconds_since_1904 <= 0 {
        return None;
    }
    // Days from 1904-01-01 to 1970-01-01.
    let days = seconds_since_1904.div_euclid(86_400) - 24_107;
    // Howard Hinnant's civil-from-days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    Some(format!("{y:04}-{m:02}-{d:02}"))
}

/// Whether `installed` is older than `built`: a lower version, or the same
/// version built earlier.
fn older(installed: &Identity, built: &Identity) -> bool {
    let (a, b) = (
        (installed.revision * 1000.0).round(),
        (built.revision * 1000.0).round(),
    );
    a < b || (a == b && installed.modified < built.modified)
}

/// Whether two font files hold the same font, all but the day each was
/// built: every table the same, the head's dates and checksum aside. A
/// build that was installed and then built again unchanged looks the same.
/// Only its date moved, and nothing that an app shows differs.
fn same_drawing(installed: &[u8], built: &[u8]) -> bool {
    let (Ok(a), Ok(b)) = (FontRef::new(installed), FontRef::new(built)) else {
        return installed == built;
    };
    let tags = |f: &FontRef<'_>| -> Vec<read_fonts::types::Tag> {
        let mut tags: Vec<_> = f
            .table_directory
            .table_records()
            .iter()
            .map(|r| r.tag())
            .collect();
        tags.sort();
        tags
    };
    if tags(&a) != tags(&b) {
        return false;
    }
    let head = read_fonts::types::Tag::new(b"head");
    tags(&a).into_iter().all(|tag| {
        let (Some(x), Some(y)) = (a.table_data(tag), b.table_data(tag)) else {
            return false;
        };
        let (x, y) = (x.as_bytes(), y.as_bytes());
        if tag != head {
            return x == y;
        }
        // The head's checksum adjustment (bytes 8..12) and its created and
        // modified dates (20..36) change with the day it was built.
        let keep = |h: &[u8]| -> Vec<u8> {
            h.iter()
                .enumerate()
                .filter(|(i, _)| !(8..12).contains(i) && !(20..36).contains(i))
                .map(|(_, b)| *b)
                .collect()
        };
        keep(x) == keep(y)
    })
}

/// The installed fonts (from `files`) of the same family and style as the
/// font `built` (its bytes, written to `built_path`), older than it: each
/// one that an app would show in its place. The built file itself, and a copy
/// that draws the same (the same build installed, or built again
/// unchanged), are not counted.
pub fn older_copies_in(files: &[PathBuf], built: &[u8], built_path: &Path) -> Vec<InstalledCopy> {
    let Some(own) = identity_of_bytes(built) else {
        return Vec::new();
    };
    if own.family.is_empty() {
        return Vec::new();
    }
    let built_path = std::fs::canonicalize(built_path).unwrap_or_else(|_| built_path.to_owned());
    let same = |a: &str, b: &str| a.trim().eq_ignore_ascii_case(b.trim());
    let mut out = Vec::new();
    for path in files {
        if std::fs::canonicalize(path).is_ok_and(|p| p == built_path) {
            continue;
        }
        for face in identities_in(path) {
            if !same(&face.family, &own.family) || !same(&face.style, &own.style) {
                continue;
            }
            if !older(&face, &own) {
                continue;
            }
            if std::fs::read(path).is_ok_and(|bytes| same_drawing(&bytes, built)) {
                continue;
            }
            out.push(InstalledCopy {
                path: path.display().to_string(),
                family: face.family.clone(),
                style: face.style.clone(),
                version: format!("{:.3}", face.revision),
                built: day_of(face.modified),
            });
        }
    }
    out
}

/// [`older_copies_in`] for the fonts installed on this system
/// ([`installed_font_files`]).
pub fn older_installed_copies(built: &[u8], built_path: &Path) -> Vec<InstalledCopy> {
    older_copies_in(&installed_font_files(), built, built_path)
}

/// What to do about an older installed copy, in a person's words: which
/// file it is, what it does, and how to take it away on this system.
pub fn next_step(copies: &[InstalledCopy]) -> Option<String> {
    let first = copies.first()?;
    let when = first
        .built
        .as_deref()
        .map(|d| format!(", built {d}"))
        .unwrap_or_default();
    let more = match copies.len() {
        1 => String::new(),
        n => format!(" (and {} more)", n - 1),
    };
    let remove = if cfg!(target_os = "macos") {
        "remove it in Font Book (or delete the file)"
    } else if cfg!(windows) {
        "remove it in Settings, Personalization, Fonts (or delete the file)"
    } else {
        "delete the file and run `fc-cache -f`"
    };
    Some(format!(
        "An older {} {} is installed at {}{more} (version {}{when}): apps and browsers that find the font by its name show that copy instead of this build or a web font of the same name. To see this one, {remove}, or install this build in its place.",
        first.family, first.style, first.path, first.version
    ))
}

// Why not the CLI or the UI: the CLI can ask only this machine's font service, and
// its fonts show few of the cases. So these tests read answers written by hand.
#[cfg(test)]
mod tests {
    // The CLI test proves that the warning names an older installed copy with
    // its day. The date arithmetic has no surface of its own.
    use super::*;

    #[test]
    fn a_head_date_reads_as_its_day() {
        // 2026-10-14 00:00 UTC, as fontc writes it.
        assert_eq!(day_of(3_874_780_800).as_deref(), Some("2026-10-14"));
        assert_eq!(day_of(0), None);
    }

    fn face(path: &str, at: u32, family: &str, style: &str) -> InstalledFace {
        InstalledFace {
            path: path.to_owned(),
            face: at,
            family: family.to_owned(),
            style: style.to_owned(),
        }
    }

    // The CLI test can ask only this machine's font service, so
    // the rules that match a typed name to the service's answers are checked
    // here, over answers written out.
    #[test]
    fn a_typed_name_finds_its_face_among_the_answers() {
        let mut answers = Answers::default();
        let ttc = "/Fonts/Hiragino Sans GB.ttc";
        answers.push(
            face(ttc, 1, "Hiragino Sans GB", "W6"),
            vec!["HiraginoSansGB-W6".into()],
        );
        answers.push(
            face(ttc, 0, "Hiragino Sans GB", "W3"),
            vec!["HiraginoSansGB-W3".into()],
        );
        answers.push(
            face("/Fonts/Arial.ttf", 0, "Arial", "Regular"),
            vec!["ArialMT".into()],
        );
        // A family alone takes its regular face, whatever the order.
        assert_eq!(answers.pick("Hiragino Sans GB").map(|f| f.face), Some(0));
        // A family and a style, without case, spaces or hyphens.
        assert_eq!(answers.pick("hiragino sans gb w6").map(|f| f.face), Some(1));
        assert_eq!(answers.pick("HiraginoSansGB-W6").map(|f| f.face), Some(1));
        // A PostScript name that is not the family and the style.
        assert_eq!(
            answers.pick("ArialMT").map(|f| f.path),
            Some("/Fonts/Arial.ttf".to_owned())
        );
        assert_eq!(answers.pick("Hiragino Sans"), None);
    }

    // Core Text names a face but not its place in a collection,
    // and this Mac's collections show only some of the cases.
    #[test]
    fn a_core_text_face_takes_its_place_in_the_collection() {
        let rows = core_text_listing(
            "0\t/Reserved/PingFangUI.ttc\tPingFangSC-Regular\tPingFang SC\tRegular\n\
             1\t/Fonts/Arial.ttf\tArialMT\tArial\tRegular\n\
             \n\
             2\t\tGone\tGone\tRegular\n",
        );
        assert_eq!(rows.len(), 2, "{rows:?}");
        assert_eq!(rows[0].asked, 0);
        assert_eq!(rows[0].family, "PingFang SC");
        assert_eq!(rows[1].postscript, "ArialMT");
        let identity = |family: &str, style: &str, postscript: &str| Identity {
            family: family.to_owned(),
            style: style.to_owned(),
            postscript: postscript.to_owned(),
            revision: 1.0,
            modified: 0,
        };
        let pingfang = [
            (
                0,
                identity(
                    ".PingFang UI SC",
                    "Default Text",
                    ".PingFangUITextSC-Default",
                ),
            ),
            (20, identity("PingFang SC", "Medium", "PingFangSC-Medium")),
            (21, identity("PingFang TC", "Medium", "PingFangTC-Medium")),
        ];
        // By PostScript name first.
        assert_eq!(
            face_index(&pingfang, "PingFangTC-Medium", "PingFang SC"),
            Some(21)
        );
        // A named instance of a variable face takes the face of its family.
        assert_eq!(
            face_index(&pingfang, "PingFangSC-Regular", "PingFang SC"),
            Some(20)
        );
        assert_eq!(face_index(&pingfang, "Other-Regular", "Other"), None);
        // The only face of a file is the face.
        let arial = [(0, identity("Arial", "Regular", "ArialMT"))];
        assert_eq!(face_index(&arial, "Arial-Other", "Arial Other"), Some(0));
    }

    // The Linux container's fonts show only some of the cases.
    #[test]
    fn a_fontconfig_listing_reads_as_faces_without_named_instances() {
        let answers = fontconfig_answers(
            "/f/NotoSansCJK.ttc\t2\tNoto Sans CJK SC,Noto Sans CJK SC Regular\tRegular,標準\tNoto Sans CJK SC\tNotoSansCJKSC-Regular\n\
             /f/NotoSans.ttf\t0\tNoto Sans\tRegular\tNoto Sans Regular\tNotoSans-Regular\n\
             /f/NotoSans.ttf\t131072\tNoto Sans\tBold\tNoto Sans Bold\tNotoSans-Bold\n",
        );
        assert_eq!(
            answers.pick("Noto Sans CJK SC").map(|f| (f.path, f.face)),
            Some(("/f/NotoSansCJK.ttc".to_owned(), 2))
        );
        assert_eq!(
            answers.pick("NotoSansCJKSC-Regular").map(|f| f.face),
            Some(2)
        );
        assert_eq!(answers.pick("Noto Sans").map(|f| f.face), Some(0));
        // The Bold named instance would read as the default weight.
        assert_eq!(answers.pick("Noto Sans Bold"), None);
    }

    // DirectWrite runs only on Windows, and one machine's fonts show only
    // some of the cases.
    #[test]
    fn a_direct_write_family_reads_as_faces_without_named_instances() {
        use loveletter_process::font_service::Face;
        let names = |pairs: &[(&str, &str)]| -> Vec<(String, String)> {
            pairs
                .iter()
                .map(|(family, style)| ((*family).to_owned(), (*style).to_owned()))
                .collect()
        };
        let faces = [
            Face {
                path: "C:/Windows/Fonts/seguisb.ttf".into(),
                index: 0,
                names: names(&[("Segoe UI", "Semibold"), ("Segoe UI Semibold", "Regular")]),
                other_names: vec!["Segoe UI Semibold".into(), "SegoeUI-Semibold".into()],
                default_instance: true,
            },
            Face {
                path: "C:/Windows/Fonts/segoeui.ttf".into(),
                index: 0,
                names: names(&[("Segoe UI", "Regular")]),
                other_names: vec!["Segoe UI".into(), "SegoeUI".into()],
                default_instance: true,
            },
            Face {
                path: "C:/Windows/Fonts/msyh.ttc".into(),
                index: 1,
                names: names(&[
                    ("Microsoft YaHei UI", "Regular"),
                    ("微软雅黑 UI", "Regular"),
                ]),
                other_names: vec!["MicrosoftYaHeiUI".into()],
                default_instance: true,
            },
            Face {
                path: "C:/Windows/Fonts/bahnschrift.ttf".into(),
                index: 0,
                names: names(&[("Bahnschrift", "Bold")]),
                other_names: vec!["Bahnschrift-Bold".into()],
                default_instance: false,
            },
        ];
        let answers = direct_write_answers(&faces);
        let found = |name: &str| answers.pick(name).map(|f| (f.path, f.face));
        // A family alone takes its regular face, whatever the order.
        assert_eq!(
            found("Segoe UI"),
            Some(("C:/Windows/Fonts/segoeui.ttf".to_owned(), 0))
        );
        // A family and a face, under either naming scheme.
        assert_eq!(
            found("segoe ui semibold"),
            Some(("C:/Windows/Fonts/seguisb.ttf".to_owned(), 0))
        );
        assert_eq!(
            found("SegoeUI-Semibold"),
            Some(("C:/Windows/Fonts/seguisb.ttf".to_owned(), 0))
        );
        // A family by its name in another language, and its face's place in
        // the collection.
        assert_eq!(
            found("微软雅黑 UI"),
            Some(("C:/Windows/Fonts/msyh.ttc".to_owned(), 1))
        );
        // The Bold named instance would read as the default weight.
        assert_eq!(found("Bahnschrift Bold"), None);
    }

    // DirectWrite runs only on Windows, so the order in which a name is asked
    // for as a family is checked here.
    #[test]
    fn a_name_is_asked_for_as_a_family_then_without_its_last_words() {
        let asked: Vec<&str> = family_prefixes(" Hiragino Sans GB W3 ").collect();
        assert_eq!(
            asked,
            [
                "Hiragino Sans GB W3",
                "Hiragino Sans GB",
                "Hiragino Sans",
                "Hiragino"
            ]
        );
        assert_eq!(
            family_prefixes("微软雅黑").collect::<Vec<_>>(),
            ["微软雅黑"]
        );
        assert_eq!(family_prefixes("  ").count(), 0);
    }
}
