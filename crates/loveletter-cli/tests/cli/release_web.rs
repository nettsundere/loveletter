//! CLI e2e: `font release-web` cuts every style of the family down to the
//! characters that the languages, `--characters` and a site's pages ask for.
//! It writes each style as WOFF2 beside a stylesheet. These tests read the
//! files that a browser gets: they unpack each WOFF2 and read its character
//! map and glyph count. The cut's sizes and the characters it lacks are
//! checked against the reply. A text engine sets text in the cut exactly
//! where it sets it in the whole font, with its kerning and small capitals.
//! With `--slices`, the Han characters are split
//! into files of their own. A second release from unchanged files reuses
//! each style's build. A changed style is built again, and only that one.

#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::{Path, PathBuf};

use assert_cmd::Command;
use read_fonts::FontRead;
use read_fonts::tables::cmap::{Cmap, CmapSubtable};
use serde_json::Value;

fn loveletter() -> Command {
    static DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    let config = DIR.get_or_init(|| tempfile::tempdir().expect("temp config dir"));
    let mut cmd = Command::cargo_bin("loveletter").expect("binary built by cargo test");
    cmd.env("LOVELETTER_CONFIG_DIR", config.path());
    cmd
}

fn run(font: &Path, args: &[&str]) -> Value {
    let out = loveletter()
        .arg("--font")
        .arg(font)
        .args(args)
        .output()
        .unwrap();
    serde_json::from_slice(&out.stdout).expect("stdout is one JSON document")
}

fn ok(font: &Path, args: &[&str]) -> Value {
    let v = run(font, args);
    assert!(v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

/// A family of two styles, Regular and Bold, that writes Latin, Cyrillic
/// and some Han, with small capitals.
fn family() -> (tempfile::TempDir, PathBuf) {
    crate::fixtures::font(
        &["--family", "Demo", "--template", "latin-basic"],
        &[
            &["font", "add-template", "cyrillic-basic"],
            &["font", "add-template", "cjk-basic"],
            &["glyph", "derive", "--all"],
            &["font", "features", "add", "smcp"],
            &["font", "add-style", "Bold"],
        ],
    )
}

/// The tags that WOFF2 names by number (W3C WOFF2, 5.1).
const KNOWN_TAGS: [&[u8; 4]; 63] = [
    b"cmap", b"head", b"hhea", b"hmtx", b"maxp", b"name", b"OS/2", b"post", b"cvt ", b"fpgm",
    b"glyf", b"loca", b"prep", b"CFF ", b"VORG", b"EBDT", b"EBLC", b"gasp", b"hdmx", b"kern",
    b"LTSH", b"PCLT", b"VDMX", b"vhea", b"vmtx", b"BASE", b"GDEF", b"GPOS", b"GSUB", b"EBSC",
    b"JSTF", b"MATH", b"CBDT", b"CBLC", b"COLR", b"CPAL", b"SVG ", b"sbix", b"acnt", b"avar",
    b"bdat", b"bloc", b"bsln", b"cvar", b"fdsc", b"feat", b"fmtx", b"fvar", b"gvar", b"hsty",
    b"just", b"lcar", b"mort", b"morx", b"opbd", b"prop", b"trak", b"Zapf", b"Silf", b"Glat",
    b"Gloc", b"Feat", b"Sill",
];

/// The tables of a WOFF2 file, unpacked from its Brotli stream, by tag. A
/// table under the glyph transform (`glyf`, `loca`) holds the transformed
/// bytes.
fn woff2_tables(bytes: &[u8]) -> BTreeMap<String, Vec<u8>> {
    assert_eq!(&bytes[..4], b"wOF2", "a WOFF2 file");
    let u16_at = |at: usize| u16::from_be_bytes([bytes[at], bytes[at + 1]]) as usize;
    let u32_at = |at: usize| u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
    let count = u16_at(12);
    let compressed = u32_at(20);
    let base128 = |at: &mut usize| {
        let mut n = 0usize;
        loop {
            let b = bytes[*at];
            *at += 1;
            n = (n << 7) | usize::from(b & 0x7f);
            if b & 0x80 == 0 {
                return n;
            }
        }
    };
    let mut at = 48;
    let mut directory = Vec::new();
    for _ in 0..count {
        let flags = bytes[at];
        at += 1;
        let tag: [u8; 4] = if flags & 0x3f == 0x3f {
            let tag = bytes[at..at + 4].try_into().unwrap();
            at += 4;
            tag
        } else {
            *KNOWN_TAGS[usize::from(flags & 0x3f)]
        };
        let length = base128(&mut at);
        let version = flags >> 6;
        let glyphs = &tag == b"glyf" || &tag == b"loca";
        let transformed = if glyphs { version == 0 } else { version != 0 };
        let length = if transformed {
            base128(&mut at)
        } else {
            length
        };
        directory.push((String::from_utf8_lossy(&tag).into_owned(), length));
    }
    let mut stream = Vec::new();
    brotli::Decompressor::new(&bytes[at..at + compressed], 4096)
        .read_to_end(&mut stream)
        .unwrap();
    let mut tables = BTreeMap::new();
    let mut offset = 0;
    for (tag, length) in directory {
        tables.insert(tag, stream[offset..offset + length].to_vec());
        offset += length;
    }
    tables
}

/// The characters that a WOFF2 file maps, and how many glyphs it holds. A
/// mapping to `.notdef` (the closing segment of a format 4 subtable) maps
/// no character.
fn woff2_font(path: &Path) -> (BTreeSet<char>, usize) {
    let tables = woff2_tables(&std::fs::read(path).unwrap());
    let cmap = Cmap::read(read_fonts::FontData::new(&tables["cmap"])).unwrap();
    let mapped = |(c, g): (u32, read_fonts::types::GlyphId)| {
        (g.to_u32() != 0).then(|| char::from_u32(c)).flatten()
    };
    let mut characters = BTreeSet::new();
    for record in cmap.encoding_records() {
        match record.subtable(cmap.offset_data()).unwrap() {
            CmapSubtable::Format4(t) => characters.extend(t.iter().filter_map(mapped)),
            CmapSubtable::Format12(t) => characters.extend(t.iter().filter_map(mapped)),
            _ => {}
        }
    }
    let maxp = &tables["maxp"];
    (
        characters,
        usize::from(u16::from_be_bytes([maxp[4], maxp[5]])),
    )
}

/// A TrueType font that holds the tables of a WOFF2 file that a text engine
/// reads to set text. The outlines (`glyf`, `loca`) are left out: WOFF2 keeps
/// them transformed, and setting text does not read them.
fn font_for_shaping(woff2: &[u8]) -> Vec<u8> {
    // In tag order, as a reader looks a table up.
    let tables: Vec<(String, Vec<u8>)> = woff2_tables(woff2)
        .into_iter()
        .filter(|(tag, _)| tag != "glyf" && tag != "loca")
        .collect();
    let mut out = Vec::new();
    out.extend(0x0001_0000_u32.to_be_bytes());
    out.extend((tables.len() as u16).to_be_bytes());
    // The search fields; no reader here uses them.
    out.extend([0_u8; 6]);
    let mut offset = 12 + 16 * tables.len();
    let mut data = Vec::new();
    for (tag, bytes) in &tables {
        out.extend(tag.as_bytes());
        out.extend(0_u32.to_be_bytes());
        out.extend((offset as u32).to_be_bytes());
        out.extend((bytes.len() as u32).to_be_bytes());
        let padded = bytes.len().div_ceil(4) * 4;
        data.extend(bytes);
        data.resize(data.len() + padded - bytes.len(), 0);
        offset += padded;
    }
    out.extend(data);
    out
}

/// How a text engine sets `text` in `ttf`, with small capitals on or off:
/// each glyph's number and where its origin lands.
fn set_text(ttf: &[u8], text: &str, small_capitals: bool) -> Vec<(u32, i32, i32)> {
    let font = harfrust::Font::new(ttf.to_vec(), 0).unwrap();
    let shaper = harfrust::ShaperFont::new(&font);
    let mut buffer = harfrust::Buffer::new();
    buffer.push_str(text);
    buffer.guess_segment_properties();
    let features = [harfrust::Feature::new(
        harfrust::Tag::new(b"smcp"),
        u32::from(small_capitals),
        ..,
    )];
    harfrust::shape(
        &shaper,
        &mut buffer,
        harfrust::ShapeOptions::new().features(&features),
    )
    .unwrap();
    let mut pen = 0;
    buffer
        .glyph_infos()
        .iter()
        .zip(buffer.glyph_positions())
        .map(|(info, at)| {
            let placed = (info.glyph_id, pen + at.x_offset, at.y_offset);
            pen += at.x_advance;
            placed
        })
        .collect()
}

#[test]
fn release_web_keeps_the_features_and_kerning_of_the_whole_font() {
    let (dir, ds) = family();
    // A pair kerned by hand, so that the kerning is there to keep.
    ok(&ds, &["kern", "set", "A", "V", "-120"]);
    let whole = dir.path().join("whole.ttf");
    ok(
        &ds,
        &[
            "--in-style",
            "Regular",
            "font",
            "build",
            "--out",
            whole.to_str().unwrap(),
        ],
    );
    let whole = std::fs::read(&whole).unwrap();
    let out = dir.path().join("web");
    let reply = ok(
        &ds,
        &[
            "font",
            "release-web",
            "--out",
            out.to_str().unwrap(),
            "--languages",
            "en,ru",
        ],
    );
    let regular = &reply["styles"][0];
    assert_eq!(regular["style"], "Regular", "{reply}");
    let cut =
        font_for_shaping(&std::fs::read(regular["files"][0]["path"].as_str().unwrap()).unwrap());

    let positions = |placed: &[(u32, i32, i32)]| -> Vec<(i32, i32)> {
        placed.iter().map(|(_, x, y)| (*x, *y)).collect()
    };
    // The whole font kerns A V, and its small capitals are other glyphs, so
    // the comparison below tests both.
    // V after A starts before a second A would, which starts one advance on.
    let kerned = set_text(&whole, "AV", false)[1].1;
    let unkerned = set_text(&whole, "AA", false)[1].1;
    assert!(
        kerned < unkerned,
        "the whole font kerns A V: {kerned} {unkerned}"
    );
    let text = "Hello, AVATAR! Тётя ёлка";
    let plain: Vec<u32> = set_text(&whole, text, false).iter().map(|p| p.0).collect();
    let small: Vec<u32> = set_text(&whole, text, true).iter().map(|p| p.0).collect();
    assert_ne!(plain, small, "the whole font has small capitals");

    // The cut sets every glyph where the whole font does, with small capitals
    // on and off, and its small capitals are glyphs of their own too.
    for small_capitals in [false, true] {
        let in_whole = set_text(&whole, text, small_capitals);
        let in_cut = set_text(&cut, text, small_capitals);
        assert!(
            in_cut.iter().all(|p| p.0 != 0),
            "no character falls to .notdef: {in_cut:?}"
        );
        assert_eq!(
            positions(&in_cut),
            positions(&in_whole),
            "small capitals {small_capitals}"
        );
    }
    let plain: Vec<u32> = set_text(&cut, text, false).iter().map(|p| p.0).collect();
    let small: Vec<u32> = set_text(&cut, text, true).iter().map(|p| p.0).collect();
    assert_ne!(plain, small, "the cut keeps the small capitals");
}

fn is_han(c: char) -> bool {
    ('\u{4e00}'..='\u{9fff}').contains(&c) || ('\u{3400}'..='\u{4dbf}').contains(&c)
}

/// The code points that a CSS `unicode-range` names (`U+0020-00FF, U+2116`).
fn ranges(range: &str) -> Vec<(u32, u32)> {
    range
        .split(", ")
        .map(|part| {
            let part = part.strip_prefix("U+").unwrap();
            let (start, end) = part.split_once('-').unwrap_or((part, part));
            (
                u32::from_str_radix(start, 16).unwrap(),
                u32::from_str_radix(end, 16).unwrap(),
            )
        })
        .collect()
}

fn in_ranges(c: char, ranges: &[(u32, u32)]) -> bool {
    ranges
        .iter()
        .any(|(start, end)| (*start..=*end).contains(&u32::from(c)))
}

/// A site of two pages and a stylesheet, whose text names some Cyrillic, some
/// Han and a sign that the font does not draw.
fn site(dir: &Path) -> PathBuf {
    let site = dir.join("site");
    std::fs::create_dir_all(site.join("node_modules")).unwrap();
    std::fs::write(
        site.join("index.html"),
        "<html><head><style>p { color: red }</style><script>let x = '☃';</script></head>\
         <body><p title=\"Ёлка\">Hello &mdash; мир</p><!-- 雪 --><img alt=\"一\"></body></html>",
    )
    .unwrap();
    std::fs::write(site.join("about.md"), "# 人 and 𓁐\n").unwrap();
    std::fs::write(site.join("site.css"), "q::before { content: \"\\2605\" }").unwrap();
    // A folder that the release does not read.
    std::fs::write(site.join("node_modules").join("readme.md"), "♞").unwrap();
    site
}

#[test]
fn release_web_cuts_every_style_to_the_characters_asked_for() {
    let (dir, ds) = family();
    let site = site(dir.path());
    let out = dir.path().join("web");
    let reply = ok(
        &ds,
        &[
            "font",
            "release-web",
            "--out",
            out.to_str().unwrap(),
            "--languages",
            "en,ru",
            "--characters",
            "大☺",
            "--characters-from",
            site.to_str().unwrap(),
        ],
    );
    assert_eq!(reply["slices"], false, "{reply}");
    let languages: Vec<&str> = reply["languages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["tag"].as_str().unwrap())
        .collect();
    assert_eq!(languages, ["en", "ru"]);
    // The site's three files count, and node_modules, scripts, styles and
    // comments do not.
    assert_eq!(reply["from_files"]["files"], 3, "{reply}");
    let styles = reply["styles"].as_array().unwrap();
    assert_eq!(styles.len(), 2);
    for (style, weight) in styles.iter().zip([400, 700]) {
        assert_eq!(style["weight"], weight, "{style}");
        assert_eq!(style["family"], "Demo", "{style}");
        let file = &style["files"][0];
        assert_eq!(file["slice"], "all");
        let path = PathBuf::from(file["path"].as_str().unwrap());
        assert_eq!(path.parent(), Some(out.as_path()));
        let (characters, glyphs) = woff2_font(&path);
        // The file holds what the reply says, and less than the whole font.
        assert_eq!(
            characters.len(),
            style["web"]["characters"].as_u64().unwrap() as usize
        );
        assert_eq!(glyphs, file["glyphs"].as_u64().unwrap() as usize);
        assert!(
            glyphs < style["full"]["glyphs"].as_u64().unwrap() as usize,
            "{style}"
        );
        assert!(
            file["bytes"].as_u64().unwrap() == std::fs::metadata(&path).unwrap().len(),
            "{style}"
        );
        assert!(
            style["web"]["ttf_bytes"].as_u64().unwrap()
                < style["full"]["ttf_bytes"].as_u64().unwrap(),
            "{style}"
        );
        // English and Russian, the typed characters and the site's: ★ comes
        // only from what its stylesheet writes with `content:`.
        for c in ['A', 'z', '0', 'Ж', 'ё', '大', '一', '人', '★'] {
            assert!(characters.contains(&c), "{c} in {}", path.display());
        }
        // Han that no source asked for, and what the site only names in a
        // script, a comment or node_modules, stay out.
        for c in ['雪', '☃', '♞'] {
            assert!(!characters.contains(&c), "{c} in {}", path.display());
        }
        assert!(
            !characters
                .iter()
                .any(|c| is_han(*c) && !"大一人".contains(*c))
        );
        // The font draws neither ☺ nor 𓁐: each is reported, not drawn; 𓁐
        // comes from the site.
        let missing = style["missing"].as_str().unwrap();
        assert!(missing.contains('☺') && missing.contains('𓁐'), "{style}");
        assert!(
            style["missing_from_files"].as_str().unwrap().contains('𓁐'),
            "{style}"
        );
        assert!(
            !style["missing_from_files"].as_str().unwrap().contains('☺'),
            "{style}"
        );
        assert_eq!(
            style["missing_count"].as_u64().unwrap() as usize,
            missing.chars().count()
        );
    }

    // The stylesheet: one rule per style, with the weight, the style, swap,
    // a relative URL and the file's range.
    let css = std::fs::read_to_string(reply["css"].as_str().unwrap()).unwrap();
    assert!(
        reply["css"].as_str().unwrap().ends_with("demo.css"),
        "{reply}"
    );
    assert_eq!(css.matches("@font-face").count(), 2, "{css}");
    assert!(
        css.contains("src: url(\"Demo-Regular.woff2\") format(\"woff2\");"),
        "{css}"
    );
    assert!(
        css.contains("src: url(\"Demo-Bold.woff2\") format(\"woff2\");"),
        "{css}"
    );
    assert!(css.contains("font-weight: 700;"), "{css}");
    assert!(css.contains("font-display: swap;"), "{css}");
    // One file per style: its range holds every character of the file in a
    // few runs, since no other file of the face competes for the code
    // points between them.
    for style in styles {
        let file = &style["files"][0];
        let range = file["unicode_range"].as_str().unwrap();
        assert!(css.contains(&format!("unicode-range: {range};")), "{css}");
        let runs = ranges(range);
        let (characters, _) = woff2_font(Path::new(file["path"].as_str().unwrap()));
        assert!(characters.iter().all(|c| in_ranges(*c, &runs)), "{range}");
        assert!(runs.len() < 20, "{range}");
    }
    let mut files: Vec<String> = std::fs::read_dir(&out)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    files.sort();
    assert_eq!(files, ["Demo-Bold.woff2", "Demo-Regular.woff2", "demo.css"]);
}

/// `--the-rest <tag>` writes the characters that the cut leaves out as one
/// more file for each style, in a face of its own, so that a page showing the
/// whole font can set them while no other page downloads them.
#[test]
fn the_rest_writes_the_characters_that_the_cut_leaves_out() {
    let (dir, ds) = family();
    let out = dir.path().join("web");
    // Two changes, and the second of them undone: the build holds the first.
    // Its words hold the two characters that end a comment in a stylesheet.
    ok(&ds, &["font", "set-brief", "kept */ in the build"]);
    let kept = ok(&ds, &["history", "--limit", "1"])["cursor"]
        .as_u64()
        .unwrap();
    ok(&ds, &["font", "set-brief", "undone before the build"]);
    let undone = ok(&ds, &["history", "--limit", "1"])["cursor"]
        .as_u64()
        .unwrap();
    assert!(undone > kept, "{undone} follows {kept}");
    ok(&ds, &["undo", "--id", &undone.to_string()]);
    let reply = ok(
        &ds,
        &[
            "font",
            "release-web",
            "--out",
            out.to_str().unwrap(),
            "--languages",
            "en",
            "--the-rest",
            "rest",
        ],
    );
    let rest = reply["the_rest"].as_array().expect("the rest faces");
    assert_eq!(rest.len(), reply["styles"].as_array().unwrap().len());
    for style in rest {
        let family = style["family"].as_str().unwrap();
        assert!(family.ends_with("Rest"), "{style}");
        let file = style["files"][0]["file"].as_str().unwrap();
        assert!(file.ends_with("-rest.woff2"), "{style}");
        let path = out.join(file);
        assert!(path.is_file(), "{file}");
        // Cyrillic is not in `en`, so it lives in the rest file.
        let (characters, _) = woff2_font(&path);
        assert!(characters.contains(&'Ё'), "{file}");
    }
    // A dry run names the same rest files before anything is written.
    let plan = ok(
        &ds,
        &[
            "--dry-run",
            "font",
            "release-web",
            "--out",
            out.to_str().unwrap(),
            "--languages",
            "en",
            "--the-rest",
            "rest",
        ],
    );
    for style in plan["styles"].as_array().unwrap() {
        let rest = &style["the_rest"];
        assert!(
            rest["file"].as_str().unwrap().ends_with("-rest.woff2"),
            "{style}"
        );
        assert!(rest["characters"].as_u64().unwrap() > 0, "{style}");
        assert!(
            !rest["unicode_range"].as_str().unwrap().is_empty(),
            "{style}"
        );
    }
    // A tag that the release refuses, the dry run refuses in the same words:
    // the plan and the release decide by one rule.
    let empty_tag = [
        "font",
        "release-web",
        "--out",
        out.to_str().unwrap(),
        "--languages",
        "en",
        "--the-rest",
        " ",
    ];
    let refused = run(&ds, &empty_tag);
    let mut planned = vec!["--dry-run"];
    planned.extend(empty_tag);
    let refused_plan = run(&ds, &planned);
    assert_eq!(refused["ok"], false, "{refused}");
    assert_eq!(refused_plan["ok"], false, "{refused_plan}");
    assert_eq!(refused_plan["error"], refused["error"], "{refused_plan}");
    // The site's own file holds no Cyrillic, and the stylesheet names both
    // faces.
    let base = reply["styles"][0]["files"][0]["file"].as_str().unwrap();
    let (characters, _) = woff2_font(&out.join(base));
    assert!(!characters.contains(&'Ё'), "{base}");
    let css = std::fs::read_to_string(out.join("demo.css")).unwrap();
    // The stylesheet says which drawing engine made the outlines, so a page
    // that shows an older drawing can be traced to its build.
    let engine = ok(&ds, &["--in-style", "Regular", "font", "info"])["draw_engine"]
        .as_u64()
        .unwrap_or_default();
    assert!(engine > 0, "font info names the engine");
    assert!(css.contains(&format!("drawing engine {engine}")), "{css}");
    // ...and which change of the source it holds: the newest one that is
    // applied, not the one that was undone (item 252).
    let named = css
        .find(&format!("Built from #{kept} "))
        .unwrap_or_else(|| panic!("the stylesheet names change {kept}: {css}"));
    // The line is part of the comment, and the first rule follows the
    // comment: text between them would make a browser drop that rule.
    let comment_ends = css.find("*/").expect("the stylesheet opens with a comment");
    assert!(named < comment_ends, "{css}");
    assert!(
        css[comment_ends + 2..]
            .trim_start()
            .starts_with("@font-face"),
        "{css}"
    );
    let rest_family = rest[0]["family"].as_str().unwrap();
    assert!(
        css.contains(&format!("font-family: \"{rest_family}\"")),
        "{css}"
    );
    assert!(css.matches("@font-face").count() > reply["styles"].as_array().unwrap().len());
}

/// A text engine splits some Indic vowel signs before it looks for their
/// glyphs: Bengali ো is ে and া, and Kannada ೀ is ಿ and ೕ. A page holds only
/// the whole sign. Before, the cut left the parts out, and Safari drew an
/// empty box in the middle of the word.
#[test]
fn release_web_keeps_the_parts_that_text_engines_split_a_sign_into() {
    let (dir, ds) = crate::fixtures::font(
        &["--family", "Demo", "--template", "bengali-basic"],
        &[
            &["font", "add-template", "kannada-basic"],
            &["font", "add-template", "telugu-basic"],
            &["font", "add-template", "malayalam-basic"],
            &["glyph", "derive", "--all"],
        ],
    );
    let out = dir.path().join("web");
    let args = [
        "font",
        "release-web",
        "--out",
        out.to_str().unwrap(),
        "--characters",
        "লো ড় ಪ್ರೀ ಕೋ ಕೈ కై കൌ",
        "--the-rest",
        "rest",
    ];
    let reply = ok(&ds, &args);
    assert_eq!(reply["styles"][0]["missing_count"], 0, "{reply}");
    let (cut, _) = woff2_font(&out.join("Demo-Regular.woff2"));
    for part in [
        '\u{09C7}', '\u{09BE}', '\u{09A1}', '\u{09BC}', '\u{0CBF}', '\u{0CD5}', '\u{0CC6}',
        '\u{0CC2}', '\u{0CD6}', '\u{0C46}', '\u{0C56}', '\u{0D46}', '\u{0D57}',
    ] {
        assert!(
            cut.contains(&part),
            "the cut keeps U+{:04X}",
            u32::from(part)
        );
    }
    // A character is in one file only, so the rest does not repeat a part.
    let (rest, _) = woff2_font(&out.join("Demo-Regular-rest.woff2"));
    assert!(rest.is_disjoint(&cut), "{:?}", rest.intersection(&cut));
    // The plan counts the same characters as the release.
    let mut dry = vec!["--dry-run"];
    dry.extend(args);
    let plan = ok(&ds, &dry);
    assert_eq!(
        plan["styles"][0]["characters"].as_u64().unwrap() as usize,
        cut.len(),
        "{plan}"
    );
}

#[test]
fn release_web_slices_han_into_files_of_their_own() {
    let (dir, ds) = family();
    let out = dir.path().join("web");
    let reply = ok(
        &ds,
        &[
            "font",
            "release-web",
            "--out",
            out.to_str().unwrap(),
            "--languages",
            "en,zh-Hans",
            "--slices",
        ],
    );
    assert_eq!(reply["slices"], true);
    assert_eq!(reply["slice_size"], 200);
    let css = std::fs::read_to_string(reply["css"].as_str().unwrap()).unwrap();
    for style in reply["styles"].as_array().unwrap() {
        let files = style["files"].as_array().unwrap();
        assert!(files.len() >= 2, "{style}");
        assert_eq!(files[0]["slice"], "base");
        let held: Vec<BTreeSet<char>> = files
            .iter()
            .map(|f| woff2_font(Path::new(f["path"].as_str().unwrap())).0)
            .collect();
        // A file's range holds each of its characters and none of another
        // file's, so a browser downloads a slice only for its own characters.
        for (i, file) in files.iter().enumerate() {
            let runs = ranges(file["unicode_range"].as_str().unwrap());
            assert!(held[i].iter().all(|c| in_ranges(*c, &runs)), "{file}");
            for (j, other) in held.iter().enumerate() {
                if i != j {
                    assert!(!other.iter().any(|c| in_ranges(*c, &runs)), "{file}");
                }
            }
        }
        let mut all = BTreeSet::new();
        for (i, file) in files.iter().enumerate() {
            let characters = held[i].clone();
            // The base file holds no Han, and a Han slice nothing else.
            if i == 0 {
                assert!(!characters.iter().any(|c| is_han(*c)), "{file}");
            } else {
                assert!(characters.iter().all(|c| is_han(*c)), "{file}");
                assert!(characters.len() <= 200);
            }
            assert!(
                all.is_disjoint(&characters),
                "{file}: a character in two slices"
            );
            all.extend(characters);
            // Each file has a rule of its own with its range.
            let name = file["file"].as_str().unwrap();
            assert!(css.contains(&format!("url(\"{name}\")")), "{name}");
            assert!(
                css.contains(file["unicode_range"].as_str().unwrap()),
                "{name}"
            );
        }
        assert_eq!(
            all.len(),
            style["web"]["characters"].as_u64().unwrap() as usize
        );
        // Every character asked for is kept or reported missing.
        assert_eq!(
            style["missing_count"].as_u64().unwrap() + style["web"]["characters"].as_u64().unwrap(),
            reply["asked"].as_u64().unwrap(),
            "{style}"
        );
        assert!(style["missing_count"].as_u64().unwrap() > 0, "{style}");
    }
    assert_eq!(
        css.matches("@font-face").count(),
        2 * reply["styles"][0]["files"].as_array().unwrap().len()
    );
}

#[test]
fn release_web_reuses_a_style_built_from_unchanged_files() {
    let (dir, ds) = family();
    let out = dir.path().join("web");
    let args = |out: &Path| {
        vec![
            "font".to_owned(),
            "release-web".to_owned(),
            "--out".to_owned(),
            out.display().to_string(),
            "--languages".to_owned(),
            "en".to_owned(),
        ]
    };
    let release = |out: &Path| {
        let a = args(out);
        let refs: Vec<&str> = a.iter().map(String::as_str).collect();
        ok(&ds, &refs)
    };
    let reused = |reply: &Value| -> Vec<bool> {
        reply["styles"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["reused_build"].as_bool().unwrap())
            .collect()
    };
    let first = release(&out);
    assert_eq!(reused(&first), [false, false], "{first}");
    let second = release(&dir.path().join("again"));
    assert_eq!(reused(&second), [true, true], "{second}");
    // The same build gives the same files.
    for (a, b) in first["styles"]
        .as_array()
        .unwrap()
        .iter()
        .zip(second["styles"].as_array().unwrap())
    {
        assert_eq!(
            std::fs::read(a["files"][0]["path"].as_str().unwrap()).unwrap(),
            std::fs::read(b["files"][0]["path"].as_str().unwrap()).unwrap()
        );
    }
    // A change in Regular alone builds Regular again, and Bold is reused.
    ok(
        &ds,
        &["glyph", "set-advance", "a", "--advance", "640", "--only"],
    );
    let third = release(&dir.path().join("third"));
    assert_eq!(reused(&third), [false, true], "{third}");
}

#[test]
fn release_web_dry_run_lists_what_each_style_lacks_and_writes_nothing() {
    let (dir, ds) = family();
    let out = dir.path().join("web");
    let reply = ok(
        &ds,
        &[
            "--dry-run",
            "font",
            "release-web",
            "--out",
            out.to_str().unwrap(),
            "--languages",
            "ru",
            "--characters",
            "☺",
            "--slices",
        ],
    );
    assert_eq!(reply["dry_run"], true);
    assert!(!out.exists(), "a dry run writes nothing");
    for style in reply["styles"].as_array().unwrap() {
        assert!(style["missing"].as_str().unwrap().contains('☺'), "{style}");
        assert_eq!(style["files"][0]["slice"], "base", "{style}");
        assert!(style["characters"].as_u64().unwrap() > 60, "{style}");
    }
}

#[test]
fn release_web_refuses_in_plain_words_with_the_next_step() {
    let (dir, ds) = family();
    let out = dir.path().join("web");
    let out = out.to_str().unwrap();
    let unknown = run(
        &ds,
        &[
            "font",
            "release-web",
            "--out",
            out,
            "--languages",
            "klingon",
        ],
    );
    assert_eq!(unknown["ok"], false, "{unknown}");
    assert_eq!(unknown["error"]["code"], "usage", "{unknown}");
    assert!(
        unknown["error"]["message"]
            .as_str()
            .unwrap()
            .contains("`klingon` is not a language"),
        "{unknown}"
    );
    assert!(
        unknown["error"]["hint"]
            .as_str()
            .unwrap()
            .contains("en, ru, zh-Hans"),
        "{unknown}"
    );
    let nothing = run(&ds, &["font", "release-web", "--out", out]);
    assert_eq!(nothing["ok"], false, "{nothing}");
    assert!(
        nothing["error"]["hint"]
            .as_str()
            .unwrap()
            .contains("--languages"),
        "{nothing}"
    );
    let gone = dir.path().join("no-such-site");
    let missing = run(
        &ds,
        &[
            "font",
            "release-web",
            "--out",
            out,
            "--characters-from",
            gone.to_str().unwrap(),
        ],
    );
    assert_eq!(missing["error"]["code"], "not_found", "{missing}");
    assert!(!Path::new(out).exists(), "a refused release writes nothing");
}
