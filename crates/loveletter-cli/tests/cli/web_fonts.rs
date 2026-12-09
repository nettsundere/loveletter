//! CLI blackbox tests: `font build --out <name>.woff2` (or `.woff`) writes the
//! web font made from the TrueType that it builds. A WOFF2 reader gets back
//! the tables of that TrueType byte for byte, except `glyf` and `loca`. Those
//! two travel under the WOFF2 glyph transform and come back glyph for glyph.
//! This test sits below the UI layer because the tables of a file are not
//! visible through the accessibility tree. The Export scenario of the apps
//! checks that the file that the sheet writes is the one that this command
//! writes.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use assert_cmd::Command;
use serde_json::Value;

fn loveletter() -> Command {
    static DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    let config = DIR.get_or_init(|| tempfile::tempdir().expect("temp config dir"));
    let mut cmd = Command::cargo_bin("loveletter").expect("binary built by cargo test");
    cmd.env("LOVELETTER_CONFIG_DIR", config.path());
    cmd
}

fn ok(font: &Path, args: &[&str]) -> Value {
    let out = loveletter()
        .arg("--font")
        .arg(font)
        .args(args)
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
    assert!(out.status.success() && v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

fn font_from(template: &str) -> (tempfile::TempDir, PathBuf) {
    crate::fixtures::font(&["--family", "Demo", "--template", template], &[])
}

/// The tables of a TrueType font, by tag.
fn sfnt_tables(ttf: &[u8]) -> BTreeMap<[u8; 4], Vec<u8>> {
    let u16_at = |at: usize| u16::from_be_bytes(ttf[at..at + 2].try_into().unwrap());
    let u32_at = |at: usize| u32::from_be_bytes(ttf[at..at + 4].try_into().unwrap()) as usize;
    (0..usize::from(u16_at(4)))
        .map(|i| {
            let at = 12 + 16 * i;
            let tag: [u8; 4] = ttf[at..at + 4].try_into().unwrap();
            let (offset, length) = (u32_at(at + 8), u32_at(at + 12));
            (tag, ttf[offset..offset + length].to_vec())
        })
        .collect()
}

/// The tables that a WOFF2 file holds, read as a WOFF2 reader reads them (W3C
/// WOFF2, section 5): the header, the directory, and the one Brotli stream.
/// Every table is untransformed except `glyf` and `loca`, which take the
/// glyph transform. `glyf` holds its streams (they are not compared here,
/// because fontTools rebuilds them below), and `loca` holds nothing, because
/// it is rebuilt from `glyf`.
fn woff2_tables(file: &[u8]) -> (u32, BTreeMap<[u8; 4], Vec<u8>>) {
    const KNOWN: [&[u8; 4]; 63] = [
        b"cmap", b"head", b"hhea", b"hmtx", b"maxp", b"name", b"OS/2", b"post", b"cvt ", b"fpgm",
        b"glyf", b"loca", b"prep", b"CFF ", b"VORG", b"EBDT", b"EBLC", b"gasp", b"hdmx", b"kern",
        b"LTSH", b"PCLT", b"VDMX", b"vhea", b"vmtx", b"BASE", b"GDEF", b"GPOS", b"GSUB", b"EBSC",
        b"JSTF", b"MATH", b"CBDT", b"CBLC", b"COLR", b"CPAL", b"SVG ", b"sbix", b"acnt", b"avar",
        b"bdat", b"bloc", b"bsln", b"cvar", b"fdsc", b"feat", b"fmtx", b"fvar", b"gvar", b"hsty",
        b"just", b"lcar", b"mort", b"morx", b"opbd", b"prop", b"trak", b"Zapf", b"Silf", b"Glat",
        b"Gloc", b"Feat", b"Sill",
    ];
    assert_eq!(&file[..4], b"wOF2");
    let u32_at = |at: usize| u32::from_be_bytes(file[at..at + 4].try_into().unwrap());
    assert_eq!(
        u32_at(8) as usize,
        file.len(),
        "the header's length is the file's"
    );
    assert_eq!(file.len() % 4, 0, "padded to a word");
    let count = usize::from(u16::from_be_bytes(file[12..14].try_into().unwrap()));
    let total_sfnt = u32_at(16);
    let compressed = u32_at(20) as usize;
    let mut at = 48;
    let base128 = |at: &mut usize| {
        let mut n = 0u32;
        loop {
            let b = file[*at];
            *at += 1;
            n = (n << 7) | u32::from(b & 0x7f);
            if b & 0x80 == 0 {
                return n;
            }
        }
    };
    let mut entries = Vec::new();
    for _ in 0..count {
        let flags = file[at];
        at += 1;
        let tag: [u8; 4] = if flags & 63 == 63 {
            let t = file[at..at + 4].try_into().unwrap();
            at += 4;
            t
        } else {
            *KNOWN[usize::from(flags & 63)]
        };
        // 0 means untransformed for every table except `glyf` and `loca`, for
        // which it means the glyph transform.
        assert_eq!(flags >> 6, 0, "{tag:?}");
        let mut length = base128(&mut at) as usize;
        if &tag == b"glyf" || &tag == b"loca" {
            length = base128(&mut at) as usize;
        }
        if &tag == b"loca" {
            assert_eq!(length, 0, "loca is rebuilt from glyf");
            let glyf = entries.last().map(|(t, _): &([u8; 4], usize)| *t);
            assert_eq!(glyf, Some(*b"glyf"), "loca straight after glyf");
        }
        entries.push((tag, length));
    }
    let mut stream = Vec::new();
    brotli::BrotliDecompress(&mut &file[at..at + compressed], &mut stream).unwrap();
    let mut tables = BTreeMap::new();
    let mut from = 0;
    for (tag, length) in entries {
        tables.insert(tag, stream[from..from + length].to_vec());
        from += length;
    }
    assert_eq!(from, stream.len(), "the stream is the tables, back to back");
    (total_sfnt, tables)
}

/// fontTools, when this machine has it, opens the file and decodes every
/// table. It is the reference reader that every font tool shares. With
/// `like`, the TrueType that the file was made from, every glyph that it
/// rebuilds must match that font: its points (which lie on the curve), its
/// contours, its components, its box and its instructions. Returns `None`
/// without fontTools.
fn font_tools_reads(path: &Path, like: Option<&Path>) -> Option<bool> {
    let script = "import sys\nfrom fontTools.ttLib import TTFont\nf = TTFont(sys.argv[1])\n\
                  [f[t] for t in f.keys() if t != 'GlyphOrder']\n\
                  def key(g, glyf):\n    g.expand(glyf)\n    return (getattr(g, 'numberOfContours', 0), \
                  list(getattr(g, 'coordinates', [])), list(getattr(g, 'endPtsOfContours', [])), \
                  [b & 0x41 for b in getattr(g, 'flags', [])], \
                  g.program.getBytecode() if hasattr(g, 'program') else b'', \
                  [(c.glyphName, c.x, c.y, c.flags) for c in getattr(g, 'components', [])], \
                  tuple(getattr(g, a, 0) for a in ('xMin', 'yMin', 'xMax', 'yMax')))\n\
                  if len(sys.argv) > 2:\n    t = TTFont(sys.argv[2])\n\
                  \x20   assert f.getGlyphOrder() == t.getGlyphOrder()\n\
                  \x20   for n in t.getGlyphOrder():\n\
                  \x20       assert key(f['glyf'][n], f['glyf']) == key(t['glyf'][n], t['glyf']), n\n\
                  print(f.flavor)";
    let out = std::process::Command::new("python3")
        .args(["-I", "-c", script])
        .arg(path)
        .args(like)
        .output()
        .ok()?;
    let stderr = String::from_utf8_lossy(&out.stderr);
    // No fontTools, or no Python at all: Windows answers `python3` with a
    // stub that offers the Microsoft Store and fails ("Python was not
    // found"). The check is then left out, as on a machine without Python.
    if stderr.contains("No module named") || stderr.contains("Python was not found") {
        return None;
    }
    assert!(
        out.status.success(),
        "fontTools could not read it: {stderr}"
    );
    Some(true)
}

/// The ink that Core Text draws `text` with at 16 px from a font file. Core
/// Text reads WOFF2 itself (as Safari does), so a WOFF2 that it draws exactly
/// as its TrueType is one that a browser reads whole.
#[cfg(target_os = "macos")]
fn core_text_ink(font: &Path, text: &str) -> f64 {
    let helper = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/core_text_draw.swift");
    let out = std::process::Command::new("xcrun")
        .arg("swift")
        .arg(&helper)
        .arg(font)
        .arg(text)
        .arg("16")
        .output()
        .expect("xcrun swift runs (Xcode command line tools)");
    assert!(
        out.status.success(),
        "Core Text could not draw from {}: {}",
        font.display(),
        String::from_utf8_lossy(&out.stderr)
    );
    let v: Value = serde_json::from_slice(&out.stdout).expect("the helper prints JSON");
    v["16"].as_f64().unwrap()
}

/// Every table of `got` matches `want` byte for byte, except `glyf` and `loca`
/// (sent transformed), and the checksum adjustment and transform flag of
/// `head`.
fn same_tables_but_the_glyphs(got: &BTreeMap<[u8; 4], Vec<u8>>, want: &BTreeMap<[u8; 4], Vec<u8>>) {
    for (tag, data) in want {
        let got = &got[tag];
        match tag {
            b"glyf" | b"loca" => {}
            b"head" => {
                assert_eq!(got[..8], data[..8]);
                assert_eq!(got[12..16], data[12..16]);
                let flags = |h: &[u8]| u16::from_be_bytes([h[16], h[17]]);
                assert_eq!(flags(got), flags(data) | 1 << 11);
                assert_eq!(got[18..], data[18..]);
            }
            _ => assert_eq!(got, data, "{}", String::from_utf8_lossy(tag)),
        }
    }
}

#[test]
fn a_build_to_woff2_writes_the_truetype_s_tables_in_one_brotli_stream() {
    let (dir, ds) = font_from("latin-basic");
    let out = dir.path().join("site").join("Demo.woff2");
    let r = ok(&ds, &["font", "build", "--out", out.to_str().unwrap()]);
    assert_eq!(r["format"], "woff2", "{r}");
    assert_eq!(r["path"], out.display().to_string());
    let file = std::fs::read(&out).unwrap();
    assert_eq!(r["bytes"], file.len());
    // The TrueType that it was made from is in the font's own folder, and
    // nothing else is beside the web font.
    let ttf_path = dir.path().join(".loveletter/web/Demo.ttf");
    let ttf = std::fs::read(&ttf_path).unwrap();
    assert_eq!(r["truetype_bytes"], ttf.len());
    assert!(!out.with_extension("ttf").exists());
    assert!(
        file.len() * 2 < ttf.len(),
        "Brotli halves it at least: {} of {}",
        file.len(),
        ttf.len()
    );
    // A WOFF2 reader gets every table back as the TrueType has it, except the
    // glyphs, which it rebuilds from the transform. `head` differs only in its
    // checksum adjustment, which is the rebuilt font's, and in bit 11 of its
    // flags, which marks the font as transformed.
    let (total_sfnt, tables) = woff2_tables(&file);
    let want = sfnt_tables(&ttf);
    assert_eq!(
        tables.keys().collect::<Vec<_>>(),
        want.keys().collect::<Vec<_>>()
    );
    same_tables_but_the_glyphs(&tables, &want);
    let padded: usize = want.values().map(|d| (d.len() + 3) & !3).sum();
    assert_eq!(total_sfnt as usize, 12 + 16 * want.len() + padded);
    if let Some(read) = font_tools_reads(&out, Some(&ttf_path)) {
        assert!(read);
    }
    #[cfg(target_os = "macos")]
    {
        let text = "Hamburgefonstiv";
        let ink = core_text_ink(&out, text);
        assert!(ink > 0.0);
        assert_eq!(
            ink,
            core_text_ink(&ttf_path, text),
            "Core Text draws both alike"
        );
    }

    // The same with `.woff`: the WOFF 1.0 of the same TrueType.
    let woff = dir.path().join("Demo.woff");
    let r = ok(&ds, &["font", "build", "--out", woff.to_str().unwrap()]);
    assert_eq!(r["format"], "woff", "{r}");
    assert_eq!(&std::fs::read(&woff).unwrap()[..4], b"wOFF");
    if let Some(read) = font_tools_reads(&woff, None) {
        assert!(read);
    }
    // A TrueType build reports no format of its own: the file is the font.
    let plain = dir.path().join("Demo.ttf");
    let r = ok(&ds, &["font", "build", "--out", plain.to_str().unwrap()]);
    assert!(r.get("format").is_none(), "{r}");
}

#[test]
fn a_han_font_s_woff2_is_read_back_whole() {
    // Hundreds of ideographs make a stream far longer than one Brotli block.
    let (dir, ds) = font_from("cjk-basic");
    let out = dir.path().join("Han.woff2");
    let r = ok(&ds, &["font", "build", "--out", out.to_str().unwrap()]);
    let ttf_path = dir.path().join(".loveletter/web/Han.ttf");
    let ttf = std::fs::read(&ttf_path).unwrap();
    let (_, tables) = woff2_tables(&std::fs::read(&out).unwrap());
    let want = sfnt_tables(&ttf);
    assert_eq!(tables.len(), want.len());
    same_tables_but_the_glyphs(&tables, &want);
    // The glyph transform makes it smaller than half the TrueType (without the
    // transform, Brotli alone left 53%).
    let (packed, ttf_bytes) = (
        r["bytes"].as_u64().unwrap(),
        r["truetype_bytes"].as_u64().unwrap(),
    );
    assert!(packed < ttf_bytes / 2, "{packed} of {ttf_bytes}");
    if let Some(read) = font_tools_reads(&out, Some(&ttf_path)) {
        assert!(read);
    }
    #[cfg(target_os = "macos")]
    {
        let text = "字八法国人大中";
        let ink = core_text_ink(&out, text);
        assert!(ink > 0.0);
        assert_eq!(
            ink,
            core_text_ink(&ttf_path, text),
            "Core Text draws both alike"
        );
    }
}
