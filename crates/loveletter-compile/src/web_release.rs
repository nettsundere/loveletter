//! The family for the web, cut down to the characters that a site needs.
//! `font release-web` and both apps' File › Release for the Web… write it
//! through this module.
//!
//! Each style is built and hinted as `font release` builds it. Then it is cut
//! down ([`crate::subset`]) to the characters that the chosen languages
//! use, those that the person adds, and those that a site's own pages hold.
//! Each style is written as WOFF2 beside a stylesheet with one `@font-face`
//! rule per file. A character that the font does not draw is reported per
//! style, never drawn.
//!
//! Where the characters come from:
//!
//! - English: the printable ASCII characters, the Latin-1 letters and signs
//!   that English borrows (café, résumé, £, ©), Œ œ, the typographic quotes
//!   and dashes, and common signs (€ ™ † • … ‰ ′ ″ −). This follows the
//!   Unicode CLDR's exemplar characters for English: its letters, its
//!   auxiliary letters and its punctuation.
//! - Russian: the printable ASCII characters, А to я with Ё ё, the stress
//!   mark, « » „ “ — – … № and ₽ (CLDR's exemplar characters for Russian).
//! - Simplified Chinese: the 3,500 characters of level 1 of the 通用规范汉字表
//!   (2013), the state standard's characters in common use. They come from
//!   Unihan's `kTGH`, which ships with loveletter ([`loveletter_font::unihan`]).
//!   With them come the CJK punctuation, the full-width forms and the
//!   vertical forms. Level 1 holds nearly every character of modern running
//!   text. Levels 2 and 3 add 4,605 rarer characters that a page seldom
//!   needs. A site's own pages name those that it does use
//!   (`--characters-from`).
//!
//! With `slices`, the Han characters are split by how often they are read
//! (Unihan's `kHanyuPinlu` counts, the frequency order of `unihan`) into
//! files of [`SLICE_SIZE`] characters each. Every other character stays in
//! one base file. Each file gets its own `@font-face` rule with a
//! `unicode-range`, so a browser downloads only the files whose characters
//! a page holds.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use loveletter_font::progress::{self, Progress};
use loveletter_font::timing::timed;
use loveletter_font::{Error, ErrorCode, Font, FontStore, Result};
use loveletter_format::UfoStore;
use rayon::prelude::*;
use schemars::JsonSchema;
use serde::Serialize;

use crate::subset::Subsetter;
use crate::web_font::woff2;
use crate::web_specimen::{face_of, file_part};

/// How many Han characters each slice holds, most frequent first.
pub const SLICE_SIZE: usize = 200;

/// The word that the progress of the web release goes by.
pub const PROGRESS: &str = "release-web";

/// A language whose characters the web release can keep.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Language {
    /// Its tag, as `--languages` takes it: `en`, `ru`, `zh-Hans`.
    pub tag: &'static str,
    /// Its name in English.
    pub name: &'static str,
    /// Where its characters come from.
    pub source: &'static str,
}

/// The languages that the web release knows, in the order that the apps
/// list them.
pub const LANGUAGES: [Language; 3] = [
    Language {
        tag: "en",
        name: "English",
        source: "CLDR's exemplar characters for English (letters, auxiliary letters, punctuation), with printable ASCII, the Latin-1 signs and common typographic signs",
    },
    Language {
        tag: "ru",
        name: "Russian",
        source: "CLDR's exemplar characters for Russian (А–я, Ё ё, punctuation « » „ “ — …), with printable ASCII, the stress mark, № and ₽",
    },
    Language {
        tag: "zh-Hans",
        name: "Simplified Chinese",
        source: "Level 1 of the 通用规范汉字表 (2013), 3,500 characters, from Unihan's kTGH as loveletter ships it; the CJK punctuation, full-width forms and vertical forms",
    },
];

/// The language that `tag` names, in any case (`zh-hans`); `zh` and `zh-CN`
/// stand for Simplified Chinese. A tag that it does not know is refused,
/// and the refusal lists the tags that it knows.
pub fn language(tag: &str) -> Result<&'static Language> {
    let wanted = tag.trim().to_ascii_lowercase();
    let wanted = match wanted.as_str() {
        "zh" | "zh-cn" | "zh-hans-cn" => "zh-hans",
        other => other,
    };
    LANGUAGES
        .iter()
        .find(|l| l.tag.to_ascii_lowercase() == wanted)
        .ok_or_else(|| {
            Error::new(
                ErrorCode::Usage,
                format!("`{}` is not a language that the web release knows", tag.trim()),
            )
            .with_detail("flag", "--languages")
            .with_hint(format!(
                "Pass some of {} (comma separated), and add any other characters with --characters or --characters-from.",
                LANGUAGES.map(|l| l.tag).join(", ")
            ))
        })
}

/// The characters that `language` needs.
pub fn characters_of(language: &Language) -> BTreeSet<char> {
    let mut set: BTreeSet<char> = (' '..='~').collect();
    set.insert('\u{a0}');
    let add = |set: &mut BTreeSet<char>, text: &str| set.extend(text.chars());
    match language.tag {
        "en" => {
            set.extend('\u{a1}'..='\u{ff}');
            add(&mut set, "ŒœŸ‐‑–—‘’‚“”„†‡•…‰′″‹›⁄€™−");
        }
        "ru" => {
            set.extend('А'..='я');
            add(&mut set, "Ёё\u{301}‐‑–—‘‚“„«»…№₽§");
        }
        "zh-Hans" => {
            set.extend(
                loveletter_font::unihan::ranked()
                    .iter()
                    .copied()
                    .filter(|c| {
                        loveletter_font::unihan::facts(*c).and_then(|f| f.level()) == Some(1)
                    }),
            );
            // CJK punctuation, the ideographic space and the marks that
            // Chinese text uses from the general punctuation block.
            set.extend('\u{3000}'..='\u{3003}');
            set.extend('\u{3005}'..='\u{3011}');
            set.extend('\u{3014}'..='\u{301f}');
            add(&mut set, "·—‘’“”…※℃×÷°‰");
            // Full-width forms: ASCII and the signs.
            set.extend('\u{ff01}'..='\u{ff5e}');
            set.extend('\u{ffe0}'..='\u{ffe6}');
            // Vertical forms of punctuation, and the compatibility forms.
            set.extend('\u{fe10}'..='\u{fe19}');
            set.extend('\u{fe30}'..='\u{fe4f}');
        }
        _ => {}
    }
    set
}

/// Whether `font` draws at least nine in ten of the characters that
/// `language` needs. The apps tick such a language at first.
pub fn covers(font: &Font, language: &Language) -> bool {
    let drawn: BTreeSet<char> = font
        .glyphs
        .values()
        .flat_map(|g| g.unicodes.iter().copied())
        .collect();
    let wanted = characters_of(language);
    let have = wanted.iter().filter(|c| drawn.contains(c)).count();
    !wanted.is_empty() && have * 10 >= wanted.len() * 9
}

/// Whether `c` is a Han character, the kind that slices split.
pub fn is_han(c: char) -> bool {
    matches!(u32::from(c),
        0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0x20000..=0x3FFFF)
}

/// What the person asks the web release for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Request {
    /// The languages, as their tags.
    pub languages: Vec<String>,
    /// Characters to keep besides those of the languages.
    pub characters: String,
    /// Files and folders whose text names more characters to keep: HTML,
    /// Markdown, plain text, and the generated text (`content:`) of CSS.
    pub characters_from: Vec<PathBuf>,
    /// Split the Han characters into slices by frequency.
    pub slices: bool,
    /// Also write the characters that the cut leaves out, one file per
    /// style under this tag: a page that shows the whole font links this
    /// face, and the site's own pages never download it.
    pub the_rest: Option<String>,
}

/// What the web release wrote.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct WebRelease {
    /// The folder that holds the files.
    pub dir: String,
    /// The stylesheet with an `@font-face` rule for each file.
    pub css: String,
    /// The languages that were asked for, each with the number of its
    /// characters and where they come from.
    pub languages: Vec<LanguageSet>,
    /// The number of characters that `--characters` added.
    pub extra_characters: usize,
    /// What the files of `--characters-from` added, when any were given.
    pub from_files: Option<FromFiles>,
    /// The number of characters asked for, all sources together.
    pub asked: usize,
    /// Whether the Han characters were split into slices.
    pub slices: bool,
    /// How many Han characters each slice holds, when sliced.
    pub slice_size: Option<usize>,
    /// Each style, in the family's order.
    pub styles: Vec<StyleRelease>,
    /// The faces of the characters that the cut leaves out, when
    /// `--the-rest` asked for them: one per style, each in a face of its own.
    #[serde(default)]
    pub the_rest: Vec<StyleRelease>,
    /// Tables of the built font that the cut left out because it does not
    /// rewrite them. Empty for every font that loveletter builds.
    pub dropped_tables: Vec<String>,
    /// How the files are made, in a sentence or two.
    pub note: String,
    /// What to do with the folder.
    pub next: String,
}

/// One language of a web release.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct LanguageSet {
    pub tag: String,
    pub name: String,
    /// How many characters it asks for.
    pub characters: usize,
    /// Where its characters come from.
    pub source: String,
}

/// What a site's pages added to a web release.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct FromFiles {
    /// The files and folders as given.
    pub paths: Vec<String>,
    /// How many files were read.
    pub files: usize,
    /// How many different characters they hold.
    pub characters: usize,
    /// How many of those no language asked for.
    pub added: usize,
}

/// One style of a web release.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct StyleRelease {
    pub style: String,
    /// The CSS family, weight and style that its `@font-face` rules give.
    pub family: String,
    pub weight: u16,
    pub italic: bool,
    /// The whole style, before the cut.
    pub full: FontSize,
    /// The style for the web: every file together.
    pub web: FontSize,
    /// The files, the base file first.
    pub files: Vec<WebFile>,
    /// The characters asked for that the style does not draw.
    pub missing: String,
    pub missing_count: usize,
    /// Those of them that the files of `--characters-from` use: what a
    /// reader of the site would see in another font.
    pub missing_from_files: String,
    /// Whether the style's TrueType was read from its `.loveletter/web/`,
    /// where the same build of loveletter had built it from the same files,
    /// instead of being built and hinted again.
    pub reused_build: bool,
}

/// How big a font is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
pub struct FontSize {
    /// The size as TrueType, in bytes (for the web files, every file
    /// together).
    pub ttf_bytes: u64,
    /// The size as WOFF2, in bytes: what a browser downloads. `null` for the
    /// whole font, which the web release does not compress: that is the
    /// slowest step of `font release`, which writes that file.
    pub woff2_bytes: Option<u64>,
    pub characters: usize,
    pub glyphs: usize,
}

/// One WOFF2 file of a web release.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct WebFile {
    /// Its name in the folder.
    pub file: String,
    pub path: String,
    pub bytes: u64,
    pub characters: usize,
    pub glyphs: usize,
    /// `base` for the file of every character that is not Han, `han-01`,
    /// `han-02`… for the slices of Han characters, most frequent first;
    /// `all` when the style is one file.
    pub slice: String,
    /// The `unicode-range` of its `@font-face` rule.
    pub unicode_range: String,
}

/// The characters that `request` asks for, with what each source added.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    pub characters: BTreeSet<char>,
    pub languages: Vec<LanguageSet>,
    pub extra: usize,
    pub from_files: Option<FromFiles>,
    /// The characters that the files of `--characters-from` hold.
    pub in_files: BTreeSet<char>,
    /// For each of those characters, the files that use it, by their place
    /// among the files read.
    pub used_by: BTreeMap<char, Vec<u32>>,
}

/// Gather the characters that `request` asks for. A request with no
/// language and no characters is refused, and so is a language that the
/// release does not know or a file that cannot be read.
pub fn asked(request: &Request) -> Result<Asked> {
    let mut characters = BTreeSet::new();
    let mut languages = Vec::new();
    for tag in &request.languages {
        let language = language(tag)?;
        if languages
            .iter()
            .any(|l: &LanguageSet| l.tag == language.tag)
        {
            continue;
        }
        let set = characters_of(language);
        languages.push(LanguageSet {
            tag: language.tag.into(),
            name: language.name.into(),
            characters: set.len(),
            source: language.source.into(),
        });
        characters.extend(set);
    }
    let extra: BTreeSet<char> = request.characters.chars().filter(|c| shown(*c)).collect();
    let extra_count = extra.difference(&characters).count();
    characters.extend(extra);
    let (from_files, in_files, used_by) = if request.characters_from.is_empty() {
        (None, BTreeSet::new(), BTreeMap::new())
    } else {
        let (files, used_by) = characters_in_files(&request.characters_from)?;
        let found: BTreeSet<char> = used_by.keys().copied().collect();
        let added = found.difference(&characters).count();
        characters.extend(found.iter().copied());
        (
            Some(FromFiles {
                paths: request
                    .characters_from
                    .iter()
                    .map(|p| p.display().to_string())
                    .collect(),
                files,
                characters: found.len(),
                added,
            }),
            found,
            used_by,
        )
    };
    if characters.is_empty() {
        return Err(Error::new(
            ErrorCode::Usage,
            "the web release was asked for no characters",
        )
        .with_hint(format!(
            "Pass --languages ({}), --characters <text> or --characters-from <folder>.",
            LANGUAGES.map(|l| l.tag).join(", ")
        )));
    }
    Ok(Asked {
        characters,
        languages,
        extra: extra_count,
        from_files,
        in_files,
        used_by,
    })
}

/// The characters that a cut of a font keeps: those of `asked` that the font
/// `draws`, and the parts that a text engine splits them into (Bengali ো is
/// ে and া). A page never names such a part, but without it the reader sees
/// an empty box in the middle of the word.
fn kept(asked: &BTreeSet<char>, draws: impl Fn(char) -> bool) -> BTreeSet<char> {
    asked
        .iter()
        .filter(|c| draws(**c))
        .flat_map(|c| {
            std::iter::once(*c).chain(loveletter_font::layout::parts_engines_look_for(*c))
        })
        .filter(|c| draws(*c))
        .collect()
}

/// Whether a character is one that a page shows: not a control character.
fn shown(c: char) -> bool {
    !c.is_control()
}

/// How many text files `paths` hold, and each character that they use with
/// the files that use it (by their place among the files, in path order). A
/// folder is read whole, except for hidden folders and `node_modules`; in a
/// folder, only HTML, Markdown, plain text and CSS files count. A file named
/// on its own is read whatever its extension.
fn characters_in_files(paths: &[PathBuf]) -> Result<(usize, BTreeMap<char, Vec<u32>>)> {
    let mut files = Vec::new();
    for path in paths {
        if path.is_dir() {
            let mut folders = vec![path.clone()];
            while let Some(folder) = folders.pop() {
                let entries = std::fs::read_dir(&folder).map_err(|e| io_error(&folder, &e))?;
                for entry in entries {
                    let entry = entry.map_err(|e| io_error(&folder, &e))?;
                    let path = entry.path();
                    let name = entry.file_name().to_string_lossy().into_owned();
                    if name.starts_with('.') || name == "node_modules" {
                        continue;
                    }
                    if path.is_dir() {
                        folders.push(path);
                    } else if TextKind::of(&path).is_some() {
                        files.push(path);
                    }
                }
            }
        } else if path.is_file() {
            files.push(path.clone());
        } else {
            return Err(Error::new(
                ErrorCode::NotFound,
                format!("{} is neither a file nor a folder", path.display()),
            )
            .with_detail("flag", "--characters-from")
            .with_hint("Name the site's folder, or the pages to read, as they are on disk."));
        }
    }
    files.sort();
    let mut used_by: BTreeMap<char, Vec<u32>> = BTreeMap::new();
    for (place, file) in files.iter().enumerate() {
        let place = u32::try_from(place).unwrap_or(u32::MAX);
        let bytes = std::fs::read(file).map_err(|e| io_error(file, &e))?;
        let text = String::from_utf8_lossy(&bytes);
        let text = match TextKind::of(file).unwrap_or(TextKind::Plain) {
            TextKind::Html => html_text(&text),
            TextKind::Css => css_text(&text),
            TextKind::Plain => text.into_owned(),
        };
        let found: BTreeSet<char> = text
            .chars()
            .filter(|c| shown(*c) && *c != '\u{fffd}')
            .collect();
        for c in found {
            used_by.entry(c).or_default().push(place);
        }
    }
    Ok((files.len(), used_by))
}

/// How a file's text is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TextKind {
    /// The text of the page, and the attributes that a reader sees.
    Html,
    /// The generated text of `content:` declarations.
    Css,
    /// The whole text: Markdown and plain text.
    Plain,
}

impl TextKind {
    fn of(path: &Path) -> Option<TextKind> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        match ext.as_str() {
            "html" | "htm" | "xhtml" => Some(TextKind::Html),
            "css" => Some(TextKind::Css),
            "md" | "markdown" | "txt" => Some(TextKind::Plain),
            _ => None,
        }
    }
}

/// The attributes whose values a reader sees or hears.
const SHOWN_ATTRIBUTES: [&str; 6] = [
    "alt",
    "title",
    "placeholder",
    "aria-label",
    "label",
    "value",
];

/// The text that a page shows: its text without the tags, comments,
/// scripts and styles, with the attributes that a reader sees, and with
/// character references decoded.
pub fn html_text(html: &str) -> String {
    let mut out = String::with_capacity(html.len() / 2);
    let lower = html.to_ascii_lowercase();
    let mut at = 0;
    while at < html.len() {
        let rest = &html[at..];
        let Some(open) = rest.find('<') else {
            out.push_str(&decode_references(rest));
            break;
        };
        out.push_str(&decode_references(&rest[..open]));
        let tag_start = at + open;
        if html[tag_start..].starts_with("<!--") {
            at = html[tag_start..]
                .find("-->")
                .map_or(html.len(), |end| tag_start + end + 3);
            continue;
        }
        let Some(close) = html[tag_start..].find('>') else {
            break;
        };
        let tag = &html[tag_start + 1..tag_start + close];
        at = tag_start + close + 1;
        let name: String = tag
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric())
            .collect::<String>()
            .to_ascii_lowercase();
        if name == "script" || name == "style" {
            let end = format!("</{name}");
            at = lower[at..].find(&end).map_or(html.len(), |e| at + e);
            continue;
        }
        for (attribute, value) in attributes(tag) {
            if SHOWN_ATTRIBUTES.contains(&attribute.as_str()) {
                out.push(' ');
                out.push_str(&decode_references(&value));
            }
        }
        out.push(' ');
    }
    out
}

/// The attributes of a tag's text (`img src="a" alt="b"`), names lowercased.
fn attributes(tag: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = tag.trim_start_matches(|c: char| c.is_ascii_alphanumeric() || c == '/');
    loop {
        rest = rest.trim_start();
        let name_len = rest
            .find(|c: char| c.is_whitespace() || c == '=' || c == '>' || c == '/')
            .unwrap_or(rest.len());
        if name_len == 0 {
            if rest.is_empty() {
                break;
            }
            rest = &rest[rest.chars().next().map_or(1, char::len_utf8)..];
            continue;
        }
        let name = rest[..name_len].to_ascii_lowercase();
        rest = rest[name_len..].trim_start();
        let Some(after) = rest.strip_prefix('=') else {
            out.push((name, String::new()));
            continue;
        };
        let after = after.trim_start();
        let (value, tail) = match after.chars().next() {
            Some(q @ ('"' | '\'')) => {
                let body = &after[1..];
                match body.find(q) {
                    Some(end) => (&body[..end], &body[end + 1..]),
                    None => (body, ""),
                }
            }
            _ => {
                let end = after.find(char::is_whitespace).unwrap_or(after.len());
                (&after[..end], &after[end..])
            }
        };
        out.push((name, value.to_owned()));
        rest = tail;
    }
    out
}

/// The named character references that pages use most, and what they stand
/// for. A name that is not here is kept as it is written.
const NAMED_REFERENCES: [(&str, char); 44] = [
    ("amp", '&'),
    ("lt", '<'),
    ("gt", '>'),
    ("quot", '"'),
    ("apos", '\''),
    ("nbsp", '\u{a0}'),
    ("shy", '\u{ad}'),
    ("ensp", '\u{2002}'),
    ("emsp", '\u{2003}'),
    ("thinsp", '\u{2009}'),
    ("zwnj", '\u{200c}'),
    ("zwj", '\u{200d}'),
    ("ndash", '–'),
    ("mdash", '—'),
    ("lsquo", '‘'),
    ("rsquo", '’'),
    ("sbquo", '‚'),
    ("ldquo", '“'),
    ("rdquo", '”'),
    ("bdquo", '„'),
    ("laquo", '«'),
    ("raquo", '»'),
    ("lsaquo", '‹'),
    ("rsaquo", '›'),
    ("hellip", '…'),
    ("middot", '·'),
    ("bull", '•'),
    ("dagger", '†'),
    ("Dagger", '‡'),
    ("permil", '‰'),
    ("prime", '′'),
    ("Prime", '″'),
    ("copy", '©'),
    ("reg", '®'),
    ("trade", '™'),
    ("sect", '§'),
    ("para", '¶'),
    ("deg", '°'),
    ("plusmn", '±'),
    ("times", '×'),
    ("divide", '÷'),
    ("minus", '−'),
    ("euro", '€'),
    ("larr", '←'),
];

/// Text with its character references (`&amp;`, `&#8212;`, `&#x2014;`)
/// decoded.
fn decode_references(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let end = rest[1..]
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '#'))
            .map(|e| e + 1);
        let decoded = end.filter(|e| rest[*e..].starts_with(';')).and_then(|e| {
            let name = &rest[1..e];
            let c = if let Some(hex) = name.strip_prefix("#x").or_else(|| name.strip_prefix("#X")) {
                u32::from_str_radix(hex, 16).ok().and_then(char::from_u32)
            } else if let Some(dec) = name.strip_prefix('#') {
                dec.parse::<u32>().ok().and_then(char::from_u32)
            } else {
                NAMED_REFERENCES
                    .iter()
                    .find(|(n, _)| *n == name)
                    .map(|(_, c)| *c)
            };
            c.map(|c| (c, e + 1))
        });
        match decoded {
            Some((c, len)) => {
                out.push(c);
                rest = &rest[len..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// The text that a stylesheet puts on the page: the strings of its
/// `content:` declarations, with CSS escapes (`\201C`) decoded.
pub fn css_text(css: &str) -> String {
    let mut out = String::new();
    let mut rest = css;
    while let Some(at) = rest.find("content") {
        rest = &rest[at + "content".len()..];
        let Some(value) = rest.trim_start().strip_prefix(':') else {
            continue;
        };
        let end = value.find([';', '}']).unwrap_or(value.len());
        let declaration = &value[..end];
        let mut chars = declaration.chars();
        while let Some(c) = chars.next() {
            if c != '"' && c != '\'' {
                continue;
            }
            let quote = c;
            while let Some(c) = chars.next() {
                if c == quote {
                    break;
                }
                if c != '\\' {
                    out.push(c);
                    continue;
                }
                let mut hex = String::new();
                let mut next = None;
                for c in chars.by_ref() {
                    if c.is_ascii_hexdigit() && hex.len() < 6 {
                        hex.push(c);
                    } else {
                        next = Some(c);
                        break;
                    }
                }
                if let Some(c) = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                    out.push(c);
                    // One space after an escape ends it and is not text.
                    match next {
                        Some(' ') | None => {}
                        Some(c) if c == quote => break,
                        Some(c) => out.push(c),
                    }
                } else if let Some(c) = next {
                    out.push(c);
                }
            }
            out.push(' ');
        }
        rest = &value[end..];
    }
    out
}

/// The slices of a set of characters: every character that is not Han in
/// the base slice, then the Han characters, [`SLICE_SIZE`] to a slice, in
/// the order [`han_order`] gives. Each slice is named as [`WebFile::slice`]
/// names it.
pub fn slices(
    characters: &BTreeSet<char>,
    used_by: &BTreeMap<char, Vec<u32>>,
) -> Vec<(String, BTreeSet<char>)> {
    slices_of(characters, used_by, SLICE_SIZE)
}

/// [`slices`] with `size` Han characters to a slice.
pub fn slices_of(
    characters: &BTreeSet<char>,
    used_by: &BTreeMap<char, Vec<u32>>,
    size: usize,
) -> Vec<(String, BTreeSet<char>)> {
    let base: BTreeSet<char> = characters.iter().copied().filter(|c| !is_han(*c)).collect();
    let han = han_order(characters.iter().copied().filter(|c| is_han(*c)), used_by);
    let mut out = Vec::new();
    if !base.is_empty() {
        out.push(("base".to_owned(), base));
    }
    for (i, chunk) in han.chunks(size.max(1)).enumerate() {
        out.push((format!("han-{:02}", i + 1), chunk.iter().copied().collect()));
    }
    out
}

/// The order that slices cut Han characters in. A browser downloads every
/// slice that holds a character of the page, so the characters that the
/// same pages use should share a slice:
///
/// - first the characters that a site's pages use (`used_by`, from
///   `--characters-from`), those that more pages use first, and among
///   those, the characters that the very same pages use together;
/// - then the rest, by how often Chinese text uses them (Unihan's
///   `kHanyuPinlu` counts, then the levels of the standard table);
/// - characters that neither orders come last, by code point.
pub fn han_order(
    characters: impl Iterator<Item = char>,
    used_by: &BTreeMap<char, Vec<u32>>,
) -> Vec<char> {
    let rank: BTreeMap<char, usize> = loveletter_font::unihan::ranked()
        .iter()
        .enumerate()
        .map(|(i, c)| (*c, i))
        .collect();
    let none = Vec::new();
    let mut han: Vec<char> = characters.collect();
    han.sort_by_key(|c| {
        let pages = used_by.get(c).unwrap_or(&none);
        (
            std::cmp::Reverse(pages.len()),
            pages.clone(),
            rank.get(c).copied().unwrap_or(usize::MAX),
            *c,
        )
    });
    han
}

/// The most code points that a range spans between two characters of its
/// file. A wider gap starts a new range, so a rule still tells a browser
/// which scripts its file holds: Unicode gives most scripts a block of 128
/// code points or more.
pub const RANGE_GAP: u32 = 256;

/// The CSS `unicode-range` of a file that holds `characters`, one of the
/// files that hold `face` between them (one style's files). A range runs
/// over the code points between two of the file's characters when no other
/// file of the face holds one of them and the gap is at most [`RANGE_GAP`].
/// So a style in one file gets a rule a few ranges long, and a slice gets
/// exact ranges only where another slice holds the characters in between.
/// A browser still sets only the characters that the file's own character
/// map holds, and a character in a gap falls back to the next font.
pub fn unicode_range(characters: &BTreeSet<char>, face: &BTreeSet<char>) -> String {
    let mut runs: Vec<(char, char)> = Vec::new();
    for &c in characters {
        match runs.last_mut() {
            Some((_, end))
                if u32::from(c) - u32::from(*end) <= RANGE_GAP
                    && face
                        .range((
                            std::ops::Bound::Excluded(*end),
                            std::ops::Bound::Excluded(c),
                        ))
                        .next()
                        .is_none() =>
            {
                *end = c;
            }
            _ => runs.push((c, c)),
        }
    }
    runs.iter()
        .map(|&(start, end)| {
            let (start, end) = (u32::from(start), u32::from(end));
            if start == end {
                format!("U+{start:04X}")
            } else {
                format!("U+{start:04X}-{end:04X}")
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// What a web release would write, worked out from the source without
/// building anything (`--dry-run`).
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct WebReleasePlan {
    pub dry_run: bool,
    /// The folder that would hold the files.
    pub dir: String,
    /// The stylesheet that would be written.
    pub css: String,
    pub languages: Vec<LanguageSet>,
    pub extra_characters: usize,
    pub from_files: Option<FromFiles>,
    pub asked: usize,
    pub slices: bool,
    pub slice_size: Option<usize>,
    /// Each style, in the family's order.
    pub styles: Vec<PlannedStyle>,
    pub next: String,
}

/// One style of a planned web release.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct PlannedStyle {
    pub style: String,
    /// How many of the characters asked for the style draws.
    pub characters: usize,
    /// The characters asked for that the style does not draw.
    pub missing: String,
    pub missing_count: usize,
    /// Those of them that the files of `--characters-from` use.
    pub missing_from_files: String,
    /// The files that it would be written as, the base file first.
    pub files: Vec<PlannedFile>,
    /// The file of the characters that the cut leaves out, when
    /// `--the-rest` asked for one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub the_rest: Option<PlannedFile>,
}

/// One file of a planned web release.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct PlannedFile {
    pub file: String,
    /// As [`WebFile::slice`] names it.
    pub slice: String,
    pub characters: usize,
    pub unicode_range: String,
}

/// Work out what [`release_web`] would write into `dir`, from the source
/// alone: the characters asked for, those that each style lacks, and the
/// files. Nothing is built or written.
pub fn plan(
    store: &UfoStore,
    open: &Font,
    request: &Request,
    dir: &Path,
) -> Result<WebReleasePlan> {
    let asked = asked(request)?;
    let family = open.info.family.clone();
    let mut styles = styles(store, open)?;
    let mut rows = Vec::with_capacity(styles.len());
    for style in &mut styles {
        let stem = style.stem(&family);
        let drawn_by_font: BTreeSet<char> = style
            .font()?
            .glyphs
            .values()
            .flat_map(|g| g.unicodes.iter().copied())
            .collect();
        let drawn = kept(&asked.characters, |c| drawn_by_font.contains(&c));
        let missing: String = asked.characters.difference(&drawn_by_font).collect();
        let missing_from_files: String = missing
            .chars()
            .filter(|c| asked.in_files.contains(c))
            .collect();
        let parts = if request.slices {
            slices(&drawn, &asked.used_by)
        } else {
            vec![("all".to_owned(), drawn.clone())]
        };
        let files = parts
            .iter()
            .map(|(slice, characters)| PlannedFile {
                file: file_name(&stem, slice, request.slices),
                slice: slice.clone(),
                characters: characters.len(),
                unicode_range: unicode_range(characters, &drawn),
            })
            .collect();
        // The characters that the cut leaves out, when the release would
        // write them as a face of their own.
        // The plan decides as the release does: the same check of the tag,
        // and no file when the cut leaves nothing out.
        let the_rest = rest_tag(request.the_rest.as_deref())?.and_then(|tag| {
            let left: BTreeSet<char> = drawn_by_font.difference(&drawn).copied().collect();
            (!left.is_empty()).then(|| PlannedFile {
                file: format!("{stem}-{tag}.woff2"),
                slice: tag.to_owned(),
                characters: left.len(),
                unicode_range: unicode_range(&left, &drawn_by_font),
            })
        });
        rows.push(PlannedStyle {
            style: style.name.clone(),
            characters: drawn.len(),
            missing_count: missing.chars().count(),
            missing,
            missing_from_files,
            files,
            the_rest,
        });
    }
    let css = dir.join(format!("{}.css", family_file(&family)));
    Ok(WebReleasePlan {
        dry_run: true,
        dir: dir.display().to_string(),
        css: css.display().to_string(),
        languages: asked.languages,
        extra_characters: asked.extra,
        from_files: asked.from_files,
        asked: asked.characters.len(),
        slices: request.slices,
        slice_size: request.slices.then_some(SLICE_SIZE),
        styles: rows,
        next: "Run it again without --dry-run to build every style and write the files.".into(),
    })
}

/// One style of the family, ready to be built.
struct Style {
    /// Its name, as the family lists it.
    name: String,
    store: UfoStore,
    /// Its font, read only when it must be built or planned. The open style
    /// comes with the session's font.
    font: Option<Font>,
}

impl Style {
    /// The style's font, read from its files the first time it is needed.
    fn font(&mut self) -> Result<&Font> {
        let font = match self.font.take() {
            Some(font) => font,
            None => self.store.load()?,
        };
        Ok(self.font.insert(font))
    }

    /// `<Family>-<Style>`, the base name of the style's files.
    fn stem(&self, family: &str) -> String {
        format!("{}-{}", file_part(family), file_part(&self.name))
    }

    /// Where the style's TrueType for the web is built: its `.loveletter/web/`.
    fn built_path(&self, family: &str) -> PathBuf {
        self.store
            .root()
            .join(loveletter_font::session::HISTORY_DIR)
            .join("web")
            .join(format!("{}.ttf", self.stem(family)))
    }
}

/// The styles of the family that `store` holds, in the family's order. The
/// open style is `open`, as the session holds it; the others are read only
/// when they must be built.
fn styles(store: &UfoStore, open: &Font) -> Result<Vec<Style>> {
    let own = || Style {
        name: open.info.style_name.clone(),
        store: store.clone(),
        font: Some(open.clone()),
    };
    let Some(ds) = store.designspace_path() else {
        return Ok(vec![own()]);
    };
    let family = UfoStore::family_styles(ds)?;
    if family.len() < 2 {
        return Ok(vec![own()]);
    }
    let mut out = Vec::with_capacity(family.len());
    for style in &family {
        if style.ufo == store.ufo_path() {
            out.push(own());
        } else {
            out.push(Style {
                name: style.name.clone(),
                store: UfoStore::open_style(ds, Some(&style.name))?,
                font: None,
            });
        }
    }
    Ok(out)
}

/// A style built and cut, before its files are written.
struct Cut {
    row: StyleRelease,
    /// Each file's name and bytes.
    files: Vec<(String, Vec<u8>)>,
    dropped: Vec<String>,
    /// The face of the characters that the cut leaves out, when
    /// `--the-rest` asked for one.
    rest: Option<StyleRelease>,
    /// The rest file's bytes.
    rest_bytes: Option<Vec<u8>>,
}

/// Write the web release of the family that `store` holds into `dir`. The
/// open style is `open`, as the session holds it. `cancelled` stops the
/// release between steps and during the hinting, and before anything is
/// written; a stopped release writes nothing. Progress goes to
/// [`loveletter_font::progress`].
pub fn release_web(
    store: &UfoStore,
    open: &Font,
    request: &Request,
    dir: &Path,
    cancelled: &AtomicBool,
) -> Result<WebRelease> {
    let asked = asked(request)?;
    let family = open.info.family.clone();
    let mut styles = styles(store, open)?;
    // Each step is reported as it starts, so the person sees what runs.
    let steps = styles.len() + 2;
    let mut done = 0;
    let mut step = |detail: String| {
        progress::report(Progress {
            what: PROGRESS,
            done,
            of: steps,
            detail,
        });
        done += 1;
    };
    let stopped = || {
        progress::clear();
        Error::new(
            ErrorCode::Stopped,
            "the web release was stopped; nothing was written",
        )
        .with_hint("Run it again to write the folder.")
    };

    // The builds run one after another, since each compiles on every core;
    // the cuts are independent and run side by side.
    let mut built_styles = Vec::with_capacity(styles.len());
    for style in &mut styles {
        let name = style.name.clone();
        step(format!("building {name}"));
        let built = timed(&format!("release-web: build {name}"), || {
            built(style, &family, cancelled)
        });
        let Some((ttf, reused)) = built.inspect_err(|_| progress::clear())? else {
            return Err(stopped());
        };
        if cancelled.load(Ordering::Relaxed) {
            return Err(stopped());
        }
        built_styles.push((name, style.stem(&family), ttf, reused));
    }
    step("cutting every style".into());
    let mut cuts = timed("release-web: cut every style", || {
        built_styles
            .par_iter()
            .map(|(name, stem, ttf, reused)| {
                let mut cut = timed(&format!("release-web: cut {name}"), || {
                    cut_style(
                        name,
                        &family,
                        stem,
                        ttf,
                        &asked,
                        request.slices,
                        request.the_rest.as_deref(),
                    )
                })?;
                cut.row.reused_build = *reused;
                Ok(cut)
            })
            .collect::<Result<Vec<Cut>>>()
    })
    .inspect_err(|_| progress::clear())?;
    if cancelled.load(Ordering::Relaxed) {
        return Err(stopped());
    }
    tell_faces_apart(&mut cuts);

    // Everything is made; now the folder is written.
    step("writing the files".into());
    // The stylesheet names the change that this build comes from, so a page
    // that shows an older drawing can be traced to its build. The line is
    // read here, off the main thread of an app, and from the history alone.
    let source = loveletter_format::newest_change_line(store);
    let written = write_folder(dir, &family, &asked, &mut cuts, source.as_deref());
    progress::clear();
    let css_path = written?;

    let mut dropped: Vec<String> = cuts.iter().flat_map(|c| c.dropped.clone()).collect();
    dropped.sort();
    dropped.dedup();
    let the_rest: Vec<StyleRelease> = cuts.iter().filter_map(|c| c.rest.clone()).collect();
    let styles: Vec<StyleRelease> = cuts.into_iter().map(|c| c.row).collect();
    let next = next_step(&css_path, &styles, request.slices);
    Ok(WebRelease {
        dir: dir.display().to_string(),
        css: css_path.display().to_string(),
        languages: asked.languages,
        extra_characters: asked.extra,
        from_files: asked.from_files,
        asked: asked.characters.len(),
        slices: request.slices,
        slice_size: request.slices.then_some(SLICE_SIZE),
        styles,
        the_rest,
        dropped_tables: dropped,
        note: NOTE.into(),
        next,
    })
}

/// Write every style's files and the stylesheet into `dir`, and give each
/// file its path. Returns the stylesheet's path.
fn write_folder(
    dir: &Path,
    family: &str,
    asked: &Asked,
    cuts: &mut [Cut],
    source: Option<&str>,
) -> Result<PathBuf> {
    std::fs::create_dir_all(dir).map_err(|e| io_error(dir, &e))?;
    for cut in cuts.iter_mut() {
        for (name, bytes) in &cut.files {
            let path = dir.join(name);
            std::fs::write(&path, bytes).map_err(|e| io_error(&path, &e))?;
        }
        for file in &mut cut.row.files {
            file.path = dir.join(&file.file).display().to_string();
        }
        if let (Some(rest), Some(bytes)) = (&mut cut.rest, &cut.rest_bytes) {
            for file in &mut rest.files {
                let path = dir.join(&file.file);
                std::fs::write(&path, bytes).map_err(|e| io_error(&path, &e))?;
                file.path = path.display().to_string();
            }
        }
    }
    let css_path = dir.join(format!("{}.css", family_file(family)));
    let rows: Vec<&StyleRelease> = cuts.iter().map(|c| &c.row).collect();
    let rests: Vec<&StyleRelease> = cuts.iter().filter_map(|c| c.rest.as_ref()).collect();
    let css = stylesheet(family, asked, &rows, &rests, source);
    std::fs::write(&css_path, css).map_err(|e| io_error(&css_path, &e))?;
    Ok(css_path)
}

/// What to do with the folder, in the reply's `next`.
fn next_step(css: &Path, styles: &[StyleRelease], sliced: bool) -> String {
    let mut next = if sliced {
        format!(
            "Link {} from the site's pages: each style is split into files by unicode-range, and a browser downloads only the files whose characters a page holds.",
            css.display()
        )
    } else {
        format!(
            "Link {} from the site's pages, or copy its @font-face rules into the site's stylesheet; the WOFF2 files sit beside it.",
            css.display()
        )
    };
    if styles.iter().any(|s| s.missing_count > 0) {
        next.push_str(" Each style's `missing` lists the characters asked for that it does not draw; a browser sets those in a fallback font.");
    }
    if !sliced
        && styles
            .iter()
            .any(|s| s.web.woff2_bytes.is_some_and(|b| b > 500_000))
    {
        next.push_str(" A style is over 500 KB: --slices splits its Han characters by frequency, so that a page with few of them downloads only those.");
    }
    next
}

const NOTE: &str = "Each style is built and hinted as `font release` builds it, then cut down to the characters asked for and every glyph that they reach through the font's features (local, vertical and alternate forms, ligatures, small capitals, figures) and the parts that glyphs are built from. Kerning, mark positions and contextual spacing stay for every pair of kept glyphs; the names, licence, line metrics and hinting stay as they are; the glyph names are left out, as browsers do not read them. A style's TrueType is kept in its .loveletter/web/ with the stamp of the files it was built from, so a release from unchanged files reads it instead of building it again (`reused_build`).";

/// What a style's TrueType for the web is built from: the stamp of every file
/// of the style, and of this build of loveletter. `None` when this build
/// cannot stamp itself, and then nothing is reused.
fn build_stamp(store: &UfoStore) -> Result<Option<String>> {
    let files = store.file_stamps()?.digest();
    let tool = std::env::current_exe().ok().and_then(|exe| {
        let meta = std::fs::metadata(&exe).ok()?;
        let modified = meta
            .modified()
            .ok()?
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?;
        Some(format!(
            "{} {} {}",
            exe.display(),
            meta.len(),
            modified.as_nanos()
        ))
    });
    Ok(tool.map(|tool| format!("{files} {tool}\n")))
}

/// The style's TrueType for the web, built and hinted as `font release`
/// builds it, and whether it was reused. A TrueType that the same build of
/// loveletter made from the same files is read from the style's
/// `.loveletter/web/` instead of being built again. `None` when `cancelled`
/// stopped the hinting.
fn built(
    style: &mut Style,
    family: &str,
    cancelled: &AtomicBool,
) -> Result<Option<(Vec<u8>, bool)>> {
    let path = style.built_path(family);
    let stamp_path = path.with_extension("ttf.stamp");
    let stamp = build_stamp(&style.store)?;
    if let Some(stamp) = &stamp
        && std::fs::read_to_string(&stamp_path).is_ok_and(|kept| kept == *stamp)
        && let Ok(ttf) = std::fs::read(&path)
    {
        return Ok(Some((ttf, true)));
    }
    // The stamp goes first, so that a reader never pairs it with a file that
    // is being written again.
    let _ = std::fs::remove_file(&stamp_path);
    let source = style.store.build_path().to_path_buf();
    let font = style.font()?;
    if font.glyphs.values().any(|g| !g.layers.is_empty()) {
        return Err(Error::new(
            ErrorCode::Validation,
            format!(
                "{} cannot be cut down for the web: it is a colour font",
                font.info.style_name
            ),
        )
        .with_hint("`font release` writes the whole font as WOFF2; serve that file instead."));
    }
    crate::compile(&source, &path)?;
    if cancelled.load(Ordering::Relaxed) {
        return Ok(None);
    }
    let compiled = std::fs::read(&path).map_err(|e| io_error(&path, &e))?;
    let Some((hinted, _)) = crate::hinting::hint_with(font, &compiled, cancelled, &|_, _| {})?
    else {
        return Ok(None);
    };
    std::fs::write(&path, &hinted).map_err(|e| io_error(&path, &e))?;
    if let Some(stamp) = stamp {
        std::fs::write(&stamp_path, stamp).map_err(|e| io_error(&stamp_path, &e))?;
    }
    Ok(Some((hinted, false)))
}

/// The name of a style's file: `<stem>.woff2`, or with its slice when sliced
/// (`SeaofLove-Regular-han-01.woff2`).
fn file_name(stem: &str, slice: &str, sliced: bool) -> String {
    if sliced {
        format!("{stem}-{slice}.woff2")
    } else {
        format!("{stem}.woff2")
    }
}

/// A tag as a face's word: its first letter a capital, the rest as written
/// (`rest` → `Rest`).
fn title_word(tag: &str) -> String {
    let mut chars = tag.chars();
    let mut word: String = match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => return String::new(),
    };
    word.retain(|c| c.is_alphanumeric() || c == ' ' || c == '-');
    word
}

/// The family's name as a file name: its words lowercased and joined with
/// hyphens (`Sea of Love` → `sea-of-love`).
fn family_file(family: &str) -> String {
    let words: Vec<String> = family
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect();
    if words.is_empty() {
        "family".to_owned()
    } else {
        words.join("-")
    }
}

/// Cut one built style (`name`, its files named after `stem`) down to what
/// `asked` asks for, as one file or in slices, and make each file's WOFF2.
fn cut_style(
    name: &str,
    family: &str,
    stem: &str,
    ttf: &[u8],
    asked: &Asked,
    sliced: bool,
    the_rest: Option<&str>,
) -> Result<Cut> {
    let subsetter = Subsetter::new(ttf)?;
    let drawn = kept(&asked.characters, |c| subsetter.draws(c));
    let missing: Vec<char> = asked
        .characters
        .iter()
        .copied()
        .filter(|c| !subsetter.draws(*c))
        .collect();
    let parts: Vec<(String, BTreeSet<char>)> = if sliced {
        slices(&drawn, &asked.used_by)
    } else {
        vec![("all".to_owned(), drawn.clone())]
    };
    let made = parts
        .par_iter()
        .map(|(slice, characters)| {
            let cut = subsetter.subset(characters)?;
            let bytes = timed(&format!("release-web: WOFF2 {stem} {slice}"), || {
                woff2(&cut.ttf)
            })?;
            Ok((
                WebFile {
                    file: file_name(stem, slice, sliced),
                    path: String::new(),
                    bytes: bytes.len() as u64,
                    characters: cut.characters,
                    glyphs: cut.glyphs,
                    slice: slice.clone(),
                    unicode_range: unicode_range(characters, &drawn),
                },
                cut.ttf.len() as u64,
                bytes,
            ))
        })
        .collect::<Result<Vec<_>>>()?;
    let counts = crate::built_counts(ttf)?;
    let built = read_fonts::FontRef::new(ttf).ok();
    let (weight, italic) = built
        .as_ref()
        .and_then(|f| read_fonts::TableProvider::os2(f).ok())
        .map_or((400, false), |os2| {
            (
                os2.us_weight_class(),
                os2.fs_selection()
                    .contains(read_fonts::tables::os2::SelectionFlags::ITALIC),
            )
        });
    let (css_family, weight, italic) = face_of(family, name, weight, italic);
    let in_files: String = missing
        .iter()
        .filter(|c| asked.in_files.contains(c))
        .collect();
    let web = FontSize {
        ttf_bytes: made.iter().map(|(_, ttf, _)| ttf).sum(),
        woff2_bytes: Some(made.iter().map(|(f, _, _)| f.bytes).sum()),
        characters: drawn.len(),
        glyphs: made.iter().map(|(f, _, _)| f.glyphs).sum(),
    };
    let (files, bytes): (Vec<WebFile>, Vec<Vec<u8>>) =
        made.into_iter().map(|(f, _, b)| (f, b)).unzip();
    // The characters that the cut leaves out, as a face of its own for a
    // page that shows the whole font.
    let mut rest_bytes: Option<Vec<u8>> = None;
    let rest = match rest_tag(the_rest)? {
        None => None,
        Some(tag) => {
            let all: BTreeSet<char> = subsetter.characters().collect();
            let left: BTreeSet<char> = all.difference(&drawn).copied().collect();
            if left.is_empty() {
                None
            } else {
                let cut = subsetter.subset(&left)?;
                let bytes = timed(&format!("release-web: WOFF2 {stem} {tag}"), || {
                    woff2(&cut.ttf)
                })?;
                let size = FontSize {
                    ttf_bytes: cut.ttf.len() as u64,
                    woff2_bytes: Some(bytes.len() as u64),
                    characters: cut.characters,
                    glyphs: cut.glyphs,
                };
                rest_bytes = Some(bytes.clone());
                Some(StyleRelease {
                    style: name.to_owned(),
                    family: format!("{} {}", css_family, title_word(tag)),
                    weight,
                    italic,
                    full: FontSize {
                        ttf_bytes: ttf.len() as u64,
                        woff2_bytes: None,
                        characters: counts.characters,
                        glyphs: counts.glyphs,
                    },
                    web: size,
                    files: vec![WebFile {
                        file: format!("{stem}-{tag}.woff2"),
                        path: String::new(),
                        bytes: bytes.len() as u64,
                        characters: cut.characters,
                        glyphs: cut.glyphs,
                        slice: tag.to_owned(),
                        unicode_range: unicode_range(&left, &all),
                    }],
                    missing: String::new(),
                    missing_count: 0,
                    missing_from_files: String::new(),
                    reused_build: false,
                })
            }
        }
    };
    Ok(Cut {
        rest_bytes,
        rest,
        files: files.iter().map(|f| f.file.clone()).zip(bytes).collect(),
        row: StyleRelease {
            style: name.to_owned(),
            family: css_family,
            weight,
            italic,
            full: FontSize {
                ttf_bytes: ttf.len() as u64,
                woff2_bytes: None,
                characters: counts.characters,
                glyphs: counts.glyphs,
            },
            web,
            files,
            missing_count: missing.len(),
            missing: missing.into_iter().collect(),
            missing_from_files: in_files,
            reused_build: false,
        },
        dropped: subsetter.dropped_tables().to_vec(),
    })
}

/// Give every style a face of its own, as the web specimen does: a style
/// that CSS would pick by the same family, weight and style as an earlier
/// one gets a CSS family named after it.
fn tell_faces_apart(cuts: &mut [Cut]) {
    let mut seen: Vec<(String, u16, bool)> = Vec::new();
    for cut in cuts.iter_mut() {
        let row = &mut cut.row;
        if seen.contains(&(row.family.clone(), row.weight, row.italic)) {
            row.family = format!("{} {}", row.family, row.style);
        }
        seen.push((row.family.clone(), row.weight, row.italic));
    }
}

/// The tag of the rest face as the release uses it: `--the-rest` without the
/// spaces around it, or `None` when the release writes no rest face. An empty
/// tag is refused, because it names the file and the face. The plan and the
/// release both ask here, so a dry run names what the release writes.
fn rest_tag(the_rest: Option<&str>) -> Result<Option<&str>> {
    let Some(tag) = the_rest else {
        return Ok(None);
    };
    let tag = tag.trim();
    if tag.is_empty() {
        return Err(Error::new(
            ErrorCode::Usage,
            "`--the-rest` names the file and the face, and this tag is empty",
        )
        .with_hint("Pass a short word, such as `--the-rest rest`."));
    }
    Ok(Some(tag))
}

/// The stylesheet of a web release: one `@font-face` rule per file, each
/// with the file's `unicode-range`, and the URLs relative to the stylesheet.
fn stylesheet(
    family: &str,
    asked: &Asked,
    styles: &[&StyleRelease],
    rests: &[&StyleRelease],
    source: Option<&str>,
) -> String {
    let languages: Vec<&str> = asked.languages.iter().map(|l| l.tag.as_str()).collect();
    let mut css = format!(
        "/* {family} for the web ({}), written by `loveletter font release-web`,\n   drawing engine {}.{} Each rule loads one file; unicode-range tells a\n   browser which characters it holds, so a page downloads only the files\n   that it uses. */\n\n",
        if languages.is_empty() {
            "the characters asked for".to_owned()
        } else {
            languages.join(", ")
        },
        loveletter_font::DRAW_ENGINE,
        // The line stands inside the comment. A change's summary is a
        // person's or an agent's words, so the two characters that would end
        // the comment are taken apart.
        source.map_or_else(String::new, |source| format!(
            "\n   Built from {}.",
            source.replace("*/", "* /")
        ))
    );
    for style in styles {
        for file in &style.files {
            css.push_str(&format!(
                "@font-face {{\n  font-family: \"{}\";\n  src: url(\"{}\") format(\"woff2\");\n  font-weight: {};\n  font-style: {};\n  font-display: swap;\n  unicode-range: {};\n}}\n\n",
                style.family.replace(['"', '\\'], ""),
                file.file,
                style.weight,
                if style.italic { "italic" } else { "normal" },
                file.unicode_range,
            ));
        }
    }
    if !rests.is_empty() {
        css.push_str(
            "/* Every character that the site's own pages do not ask for, as faces\n   of their own: a page that shows the whole font sets its text in these,\n   and no other page downloads them. */\n\n",
        );
        for style in rests {
            for file in &style.files {
                css.push_str(&format!(
                    "@font-face {{\n  font-family: \"{}\";\n  src: url(\"{}\") format(\"woff2\");\n  font-weight: {};\n  font-style: {};\n  font-display: swap;\n  unicode-range: {};\n}}\n\n",
                    style.family.replace(['"', '\\'], ""),
                    file.file,
                    style.weight,
                    if style.italic { "italic" } else { "normal" },
                    file.unicode_range,
                ));
            }
        }
    }
    css
}

fn io_error(path: &Path, e: &std::io::Error) -> Error {
    let error = Error::new(
        ErrorCode::Io,
        format!("cannot read or write {}: {e}", path.display()),
    )
    .with_detail("path", path.display().to_string());
    // A full disk stops a run once, where the first file is written, rather
    // than turning every later file into a fault of its own: the message
    // says what took the room (AGENTS.md, item 248).
    if is_disk_full(e) {
        return error.with_hint(
            "The disk is full. Free space where the folder is written (`du -sh` on what grew, the build folder and a session's temporary folders are the usual ones) and run the release again; nothing that was written so far is needed.",
        );
    }
    error
}

/// Whether the error is the disk's running out, on either kind of system.
fn is_disk_full(e: &std::io::Error) -> bool {
    // ENOSPC is 28 on Linux and macOS, 112 on Windows.
    matches!(e.raw_os_error(), Some(28) | Some(112)) || e.kind() == std::io::ErrorKind::StorageFull
}

// Why not the CLI or the UI: a test cannot fill the disk that it runs on, and
// the error that a full disk makes is the only thing this reads.
#[cfg(test)]
mod disk_tests {
    use super::*;

    #[test]
    fn a_full_disk_is_told_apart_from_another_io_fault() {
        assert!(is_disk_full(&std::io::Error::from_raw_os_error(28)));
        assert!(is_disk_full(&std::io::Error::from_raw_os_error(112)));
        assert!(!is_disk_full(&std::io::Error::from_raw_os_error(2)));
        let full = io_error(
            Path::new("/tmp/x.woff2"),
            &std::io::Error::from_raw_os_error(28),
        );
        assert!(
            full.hint
                .as_deref()
                .is_some_and(|h| h.contains("disk is full"))
        );
        let other = io_error(
            Path::new("/tmp/x.woff2"),
            &std::io::Error::from_raw_os_error(2),
        );
        assert!(other.hint.is_none());
    }
}
