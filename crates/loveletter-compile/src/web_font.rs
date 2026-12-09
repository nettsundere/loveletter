//! Web fonts made from a built TrueType font: WOFF 1.0 (each table
//! zlib-compressed) and WOFF2 (every table in one Brotli stream). WOFF
//! carries the font's tables byte for byte. WOFF2 carries `glyf` and
//! `loca` under the WOFF2 glyph transform (W3C WOFF2, 5.1). Brotli packs
//! the transformed tables about a seventh tighter: 234,657 to 201,716 bytes
//! on the `cjk-basic` font, 20,403 to 17,852 on `latin-basic`. WOFF2 carries
//! every other table byte for byte. The one change is bit 11 of `head`'s
//! flags, which marks that the font went through a lossless transform.
//!
//! A browser rebuilds every glyph exactly, here the very `glyf` and `loca`
//! that the compiler wrote. The code checks the rebuild before it writes the
//! file. When the rebuild would not give a font back exactly, the font keeps
//! the untransformed tables, as the format allows. `font release`, `font
//! specimen --web`, `font build --out <name>.woff2` (or `.woff`) and both
//! apps' Export write web fonts through this module.

use std::path::{Path, PathBuf};

use loveletter_font::{Error, ErrorCode, Result};

/// A web font format that a built font is written as, picked by the name of
/// the file that it goes to: `.woff2` or `.woff`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebFormat {
    /// WOFF2: one Brotli stream, the smallest; every browser supports it
    /// since 2016.
    Woff2,
    /// WOFF 1.0: each table zlib-compressed; every browser supports it since
    /// 2012.
    Woff,
}

impl WebFormat {
    /// The web format that a file name asks for, by its extension (any case);
    /// `None` for a `.ttf` or anything else.
    pub fn of_path(path: &Path) -> Option<WebFormat> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        match ext.as_str() {
            "woff2" => Some(WebFormat::Woff2),
            "woff" => Some(WebFormat::Woff),
            _ => None,
        }
    }

    /// Its name as `@font-face` and the replies spell it: `woff2`, `woff`.
    pub fn name(self) -> &'static str {
        match self {
            WebFormat::Woff2 => "woff2",
            WebFormat::Woff => "woff",
        }
    }

    /// The file's extension.
    pub fn extension(self) -> &'static str {
        self.name()
    }

    /// The built TrueType font `ttf` as this format.
    pub fn compress(self, ttf: &[u8]) -> Result<Vec<u8>> {
        match self {
            WebFormat::Woff2 => woff2(ttf),
            WebFormat::Woff => woff(ttf),
        }
    }
}

/// Where to build the TrueType font that the web font at `out` is made from.
/// It goes in `work` (the font's own `.loveletter` folder), named as `out`
/// with a `.ttf` extension, so nothing beside `out` is written or overwritten.
pub fn truetype_for(work: &Path, out: &Path) -> PathBuf {
    let name = out
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "font".to_owned());
    work.join("web").join(format!("{name}.ttf"))
}

/// Write the built TrueType font at `ttf` to `out` as `format`, and return
/// how many bytes it came to.
pub fn write_web_font(ttf: &Path, out: &Path, format: WebFormat) -> Result<u64> {
    let bytes = std::fs::read(ttf).map_err(|e| {
        Error::new(
            ErrorCode::Io,
            format!("cannot read the built font {}: {e}", ttf.display()),
        )
    })?;
    let packed = format.compress(&bytes)?;
    if let Some(dir) = out.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| {
            Error::new(
                ErrorCode::Io,
                format!("cannot make the folder {}: {e}", dir.display()),
            )
        })?;
    }
    std::fs::write(out, &packed).map_err(|e| {
        Error::new(
            ErrorCode::Io,
            format!("cannot write {}: {e}", out.display()),
        )
    })?;
    Ok(packed.len() as u64)
}

/// One table of a built font, as the font's table directory lists it.
struct Table<'a> {
    tag: [u8; 4],
    checksum: u32,
    data: &'a [u8],
}

/// The flavour (`0x00010000` for TrueType) and the tables of a font file,
/// sorted by tag, as a table directory lists them.
fn tables(ttf: &[u8]) -> Result<(u32, Vec<Table<'_>>)> {
    let bad = || {
        Error::new(
            ErrorCode::Format,
            "the built font's table directory could not be read",
        )
    };
    let u16_at = |at: usize| -> Option<u16> {
        Some(u16::from_be_bytes(ttf.get(at..at + 2)?.try_into().ok()?))
    };
    let u32_at = |at: usize| -> Option<u32> {
        Some(u32::from_be_bytes(ttf.get(at..at + 4)?.try_into().ok()?))
    };
    let flavor = u32_at(0).ok_or_else(bad)?;
    let count = usize::from(u16_at(4).ok_or_else(bad)?);
    let mut tables = Vec::with_capacity(count);
    for i in 0..count {
        let at = 12 + 16 * i;
        let tag = ttf
            .get(at..at + 4)
            .and_then(|t| <[u8; 4]>::try_from(t).ok())
            .ok_or_else(bad)?;
        let checksum = u32_at(at + 4).ok_or_else(bad)?;
        let offset = u32_at(at + 8).ok_or_else(bad)? as usize;
        let length = u32_at(at + 12).ok_or_else(bad)? as usize;
        let data = ttf.get(offset..offset + length).ok_or_else(bad)?;
        tables.push(Table {
            tag,
            checksum,
            data,
        });
    }
    tables.sort_by_key(|t| t.tag);
    Ok((flavor, tables))
}

fn pad4(n: usize) -> usize {
    (n + 3) & !3
}

fn too_big() -> Error {
    Error::new(
        ErrorCode::Format,
        "the built font is too big for a web font file (over 4 GB)",
    )
}

fn u32_of(n: usize) -> Result<u32> {
    u32::try_from(n).map_err(|_| too_big())
}

/// Compress a TrueType font into WOFF 1.0: the same tables, each
/// zlib-compressed where that makes it smaller, behind a WOFF header and
/// directory (W3C WOFF File Format 1.0).
pub fn woff(ttf: &[u8]) -> Result<Vec<u8>> {
    let (flavor, tables) = tables(ttf)?;
    let packed: Vec<Vec<u8>> = tables
        .iter()
        .map(|t| {
            let packed = miniz_oxide::deflate::compress_to_vec_zlib(t.data, 10);
            if packed.len() < t.data.len() {
                packed
            } else {
                t.data.to_vec()
            }
        })
        .collect();
    let header = 44 + 20 * tables.len();
    let total_sfnt =
        12 + 16 * tables.len() + tables.iter().map(|t| pad4(t.data.len())).sum::<usize>();
    let total = header + packed.iter().map(|p| pad4(p.len())).sum::<usize>();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"wOFF");
    out.extend_from_slice(&flavor.to_be_bytes());
    out.extend_from_slice(&u32_of(total)?.to_be_bytes());
    out.extend_from_slice(
        &u16::try_from(tables.len())
            .map_err(|_| too_big())?
            .to_be_bytes(),
    );
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&u32_of(total_sfnt)?.to_be_bytes());
    // The font's own version, 1.0: no WOFF reader uses it.
    out.extend_from_slice(&1u16.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    // No metadata block, no private block.
    out.extend_from_slice(&[0; 20]);
    let mut offset = header;
    for (t, p) in tables.iter().zip(&packed) {
        out.extend_from_slice(&t.tag);
        out.extend_from_slice(&u32_of(offset)?.to_be_bytes());
        out.extend_from_slice(&u32_of(p.len())?.to_be_bytes());
        out.extend_from_slice(&u32_of(t.data.len())?.to_be_bytes());
        out.extend_from_slice(&t.checksum.to_be_bytes());
        offset += pad4(p.len());
    }
    for p in &packed {
        out.extend_from_slice(p);
        out.resize(pad4(out.len()), 0);
    }
    Ok(out)
}

/// The tags that WOFF2 names by number in a table's flags byte (W3C WOFF2,
/// 5.1), so the most common tables take one byte in the directory, not five.
const KNOWN_TAGS: [&[u8; 4]; 63] = [
    b"cmap", b"head", b"hhea", b"hmtx", b"maxp", b"name", b"OS/2", b"post", b"cvt ", b"fpgm",
    b"glyf", b"loca", b"prep", b"CFF ", b"VORG", b"EBDT", b"EBLC", b"gasp", b"hdmx", b"kern",
    b"LTSH", b"PCLT", b"VDMX", b"vhea", b"vmtx", b"BASE", b"GDEF", b"GPOS", b"GSUB", b"EBSC",
    b"JSTF", b"MATH", b"CBDT", b"CBLC", b"COLR", b"CPAL", b"SVG ", b"sbix", b"acnt", b"avar",
    b"bdat", b"bloc", b"bsln", b"cvar", b"fdsc", b"feat", b"fmtx", b"fvar", b"gvar", b"hsty",
    b"just", b"lcar", b"mort", b"morx", b"opbd", b"prop", b"trak", b"Zapf", b"Silf", b"Glat",
    b"Gloc", b"Feat", b"Sill",
];

/// A number as WOFF2's UIntBase128: seven bits per byte, most significant
/// first, and every byte but the last with its top bit set.
fn base128(mut n: u32, out: &mut Vec<u8>) {
    let mut bytes = [0u8; 5];
    let mut len = 0;
    loop {
        bytes[len] = (n & 0x7f) as u8;
        len += 1;
        n >>= 7;
        if n == 0 {
            break;
        }
    }
    for i in (0..len).rev() {
        out.push(bytes[i] | if i > 0 { 0x80 } else { 0 });
    }
}

/// The sum of a block as big-endian 32-bit words, zero-padded to a word,
/// as a font's checksums are computed.
fn checksum(data: &[u8]) -> u32 {
    data.chunks(4).fold(0u32, |sum, word| {
        let mut w = [0u8; 4];
        w[..word.len()].copy_from_slice(word);
        sum.wrapping_add(u32::from_be_bytes(w))
    })
}

/// The `head` table with the `checkSumAdjustment` that the font rebuilt by
/// a WOFF2 reader will need. The function lays out `tables` (the rebuilt
/// font's, with `head` among them as it is sent) in tag order, each on a
/// word, behind a table directory, as WOFF2 decoders lay them out. Every
/// checksum is computed from the bytes, `head`'s with its adjustment at zero.
fn head_for_rebuilt(flavor: u32, tables: &[([u8; 4], &[u8])], head: &[u8]) -> Vec<u8> {
    let mut head = head.to_vec();
    if head.len() >= 12 {
        head[8..12].copy_from_slice(&[0; 4]);
    }
    let mut sorted: Vec<([u8; 4], &[u8])> = tables.to_vec();
    sorted.sort_by_key(|(tag, _)| *tag);
    let sum_of = |tag: &[u8; 4], data: &[u8]| {
        if tag == b"head" {
            checksum(&head)
        } else {
            checksum(data)
        }
    };
    let n = sorted.len() as u16;
    let entry_selector = 15 - n.max(1).leading_zeros() as u16;
    let search_range = (1u16 << entry_selector).wrapping_mul(16);
    let mut directory = Vec::with_capacity(12 + 16 * sorted.len());
    directory.extend_from_slice(&flavor.to_be_bytes());
    directory.extend_from_slice(&n.to_be_bytes());
    directory.extend_from_slice(&search_range.to_be_bytes());
    directory.extend_from_slice(&entry_selector.to_be_bytes());
    directory.extend_from_slice(&n.wrapping_mul(16).wrapping_sub(search_range).to_be_bytes());
    let mut offset = 12 + 16 * sorted.len();
    let mut sum = 0u32;
    for (tag, data) in &sorted {
        let table_sum = sum_of(tag, data);
        sum = sum.wrapping_add(table_sum);
        directory.extend_from_slice(tag);
        directory.extend_from_slice(&table_sum.to_be_bytes());
        directory.extend_from_slice(&(offset as u32).to_be_bytes());
        directory.extend_from_slice(&(data.len() as u32).to_be_bytes());
        offset += pad4(data.len());
    }
    // The whole font sums to the directory's sum and every table's.
    let sum = sum.wrapping_add(checksum(&directory));
    if head.len() >= 12 {
        head[8..12].copy_from_slice(&0xB1B0_AFBAu32.wrapping_sub(sum).to_be_bytes());
    }
    head
}

/// Bit 11 of `head.flags`: the font's data went through a lossless
/// transform (as WOFF2's). So the bytes that a reader rebuilds need not be
/// the bytes that were built, though every glyph is the same.
const HEAD_FLAG_TRANSFORMED: u16 = 1 << 11;

/// `head` with bit 11 of its flags set (see [`HEAD_FLAG_TRANSFORMED`]).
fn head_marked_transformed(head: &[u8]) -> Vec<u8> {
    let mut head = head.to_vec();
    if head.len() >= 18 {
        let flags = u16::from_be_bytes([head[16], head[17]]) | HEAD_FLAG_TRANSFORMED;
        head[16..18].copy_from_slice(&flags.to_be_bytes());
    }
    head
}

/// Compress a TrueType font into WOFF2 (W3C WOFF File Format 2.0). Every
/// table goes in one Brotli stream (quality 11, the font mode) behind a WOFF2
/// header and directory. `glyf` and `loca` go under the WOFF2 glyph transform
/// (see [`transform_glyf`]). The transform splits the outlines into streams
/// of contour counts, point counts, flags and coordinates. Brotli packs these
/// tighter than the TrueType layout, about a seventh smaller on a Han font. A
/// browser rebuilds every glyph exactly, and gets every other table byte for
/// byte. When the transform would not give a font's glyphs back exactly, the
/// font keeps its `glyf` and `loca` untransformed. This function checks that
/// by rebuilding the glyphs.
pub fn woff2(ttf: &[u8]) -> Result<Vec<u8>> {
    let (flavor, tables) = tables(ttf)?;
    let transformed = transform_glyf(&tables);
    // The entries in the order that they are sent: by tag, but a transformed
    // `loca` straight after `glyf`, as the format requires.
    let mut order: Vec<&Table<'_>> = tables.iter().collect();
    if transformed.is_some()
        && let Some(at) = order.iter().position(|t| &t.tag == b"loca")
    {
        let loca = order.remove(at);
        let glyf = order.iter().position(|t| &t.tag == b"glyf").unwrap_or(0);
        order.insert(glyf + 1, loca);
    }
    // `head` as the reader rebuilds it: marked as transformed when the font
    // is, and with the checksum adjustment of the rebuilt font.
    let head = tables.iter().find(|t| &t.tag == b"head").map(|t| {
        let head = match &transformed {
            Some(_) => head_marked_transformed(t.data),
            None => t.data.to_vec(),
        };
        let rebuilt: Vec<([u8; 4], &[u8])> = tables
            .iter()
            .map(|t| {
                let data: &[u8] = match (&t.tag, &transformed) {
                    (b"glyf", Some(g)) => &g.rebuilt_glyf,
                    (b"loca", Some(g)) => &g.rebuilt_loca,
                    (b"head", _) => &head,
                    _ => t.data,
                };
                (t.tag, data)
            })
            .collect();
        head_for_rebuilt(flavor, &rebuilt, &head)
    });
    // The stream: every table's bytes one after another, unpadded. A
    // transformed `loca` sends nothing, because the reader rebuilds it from
    // `glyf`.
    let mut stream = Vec::with_capacity(tables.iter().map(|t| t.data.len()).sum());
    for t in &order {
        match (&t.tag, &head, &transformed) {
            (b"head", Some(head), _) => stream.extend_from_slice(head),
            (b"glyf", _, Some(g)) => stream.extend_from_slice(&g.glyf),
            (b"loca", _, Some(_)) => {}
            _ => stream.extend_from_slice(t.data),
        }
    }
    let params = brotli::enc::BrotliEncoderParams {
        quality: 11,
        lgwin: 22,
        mode: brotli::enc::backward_references::BrotliEncoderMode::BROTLI_MODE_FONT,
        size_hint: stream.len(),
        ..Default::default()
    };
    let mut compressed = Vec::new();
    brotli::enc::BrotliCompress(&mut stream.as_slice(), &mut compressed, &params).map_err(|e| {
        Error::new(
            ErrorCode::Internal,
            format!("could not compress the font for WOFF2: {e}"),
        )
    })?;

    let mut directory = Vec::new();
    for t in &order {
        let glyph_table = &t.tag == b"glyf" || &t.tag == b"loca";
        // Bits 6 and 7 name the transform. For every table but `glyf` and
        // `loca`, 0 means none. For those two, 0 is the glyph transform and 3
        // means none.
        let transform = if glyph_table && transformed.is_none() {
            3 << 6
        } else {
            0
        };
        match KNOWN_TAGS.iter().position(|k| **k == t.tag) {
            Some(i) => directory.push(i as u8 | transform),
            None => {
                directory.push(63 | transform);
                directory.extend_from_slice(&t.tag);
            }
        }
        base128(u32_of(t.data.len())?, &mut directory);
        // A transformed table records how long it is as sent: for `glyf`, the
        // length of its streams; for `loca`, nothing.
        if let Some(g) = transformed.as_ref().filter(|_| glyph_table) {
            let sent = if &t.tag == b"glyf" { g.glyf.len() } else { 0 };
            base128(u32_of(sent)?, &mut directory);
        }
    }
    let total_sfnt =
        12 + 16 * tables.len() + tables.iter().map(|t| pad4(t.data.len())).sum::<usize>();
    let header = 48;
    let length = pad4(header + directory.len() + compressed.len());
    let mut out = Vec::with_capacity(length);
    out.extend_from_slice(b"wOF2");
    out.extend_from_slice(&flavor.to_be_bytes());
    out.extend_from_slice(&u32_of(length)?.to_be_bytes());
    out.extend_from_slice(
        &u16::try_from(tables.len())
            .map_err(|_| too_big())?
            .to_be_bytes(),
    );
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&u32_of(total_sfnt)?.to_be_bytes());
    out.extend_from_slice(&u32_of(compressed.len())?.to_be_bytes());
    // The font's own version, 1.0: no WOFF2 reader uses it.
    out.extend_from_slice(&1u16.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    // No metadata block, no private block.
    out.extend_from_slice(&[0; 20]);
    out.extend_from_slice(&directory);
    out.extend_from_slice(&compressed);
    out.resize(length, 0);
    Ok(out)
}

/// A font's `glyf` under the WOFF2 glyph transform, and the `glyf` and
/// `loca` that a reader rebuilds from it.
struct TransformedGlyf {
    /// The transformed table as it is sent.
    glyf: Vec<u8>,
    /// What a reader rebuilds: every glyph as it was, packed the way that
    /// the compiler packs it.
    rebuilt_glyf: Vec<u8>,
    rebuilt_loca: Vec<u8>,
}

/// Simple-glyph flags, as `glyf` stores them.
const ON_CURVE: u8 = 0x01;
const X_SHORT: u8 = 0x02;
const Y_SHORT: u8 = 0x04;
const REPEAT: u8 = 0x08;
const X_SAME_OR_POSITIVE: u8 = 0x10;
const Y_SAME_OR_POSITIVE: u8 = 0x20;
const OVERLAP_SIMPLE: u8 = 0x40;

/// Composite-glyph component flags.
const ARGS_ARE_WORDS: u16 = 0x0001;
const HAVE_SCALE: u16 = 0x0008;
const MORE_COMPONENTS: u16 = 0x0020;
const HAVE_X_AND_Y_SCALE: u16 = 0x0040;
const HAVE_TWO_BY_TWO: u16 = 0x0080;
const HAVE_INSTRUCTIONS: u16 = 0x0100;

/// Big-endian reads off a table, `None` past its end.
struct Reader<'a> {
    data: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Reader { data, at: 0 }
    }

    fn bytes(&mut self, n: usize) -> Option<&'a [u8]> {
        let b = self.data.get(self.at..self.at.checked_add(n)?)?;
        self.at += n;
        Some(b)
    }

    fn u8(&mut self) -> Option<u8> {
        Some(self.bytes(1)?[0])
    }

    fn u16(&mut self) -> Option<u16> {
        let b = self.bytes(2)?;
        Some(u16::from_be_bytes([b[0], b[1]]))
    }

    fn i16(&mut self) -> Option<i16> {
        Some(self.u16()? as i16)
    }

    fn u32(&mut self) -> Option<u32> {
        let b = self.bytes(4)?;
        Some(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }

    /// WOFF2's 255UInt16: one byte for values under 253, else a code byte
    /// and one or two more.
    fn u255(&mut self) -> Option<u16> {
        Some(match self.u8()? {
            253 => self.u16()?,
            254 => 506 + u16::from(self.u8()?),
            255 => 253 + u16::from(self.u8()?),
            n => u16::from(n),
        })
    }
}

/// A number as WOFF2's 255UInt16 (see [`Reader::u255`]).
fn u255(n: u16, out: &mut Vec<u8>) {
    match n {
        0..=252 => out.push(n as u8),
        253..=505 => out.extend_from_slice(&[255, (n - 253) as u8]),
        506..=761 => out.extend_from_slice(&[254, (n - 506) as u8]),
        _ => {
            out.push(253);
            out.extend_from_slice(&n.to_be_bytes());
        }
    }
}

/// A glyph as the transform keeps it: what a reader must get back.
#[derive(Debug, Clone, PartialEq, Eq)]
enum GlyphRecord {
    Empty,
    Simple {
        /// `[x_min, y_min, x_max, y_max]` as `glyf` holds it.
        bbox: [i16; 4],
        end_points: Vec<u16>,
        instructions: Vec<u8>,
        /// Every point's offset from the one before, and whether it lies on
        /// the curve.
        points: Vec<(i16, i16, bool)>,
        /// Whether its contours may overlap (the first flag's bit 6).
        overlap: bool,
    },
    Composite {
        bbox: [i16; 4],
        /// The components as `glyf` holds them.
        components: Vec<u8>,
        /// `None` when no component's flags show that the glyph has
        /// instructions.
        instructions: Option<Vec<u8>>,
    },
}

/// Read one glyph of `glyf`. `None` for a glyph that the transform cannot
/// carry as it is: one with no contours that is not empty, or one that
/// cannot be read.
fn read_glyph(data: &[u8]) -> Option<GlyphRecord> {
    if data.is_empty() {
        return Some(GlyphRecord::Empty);
    }
    let mut r = Reader::new(data);
    let contours = r.i16()?;
    let bbox = [r.i16()?, r.i16()?, r.i16()?, r.i16()?];
    if contours == 0 {
        return None;
    }
    if contours < 0 {
        let from = r.at;
        let mut instructions = false;
        loop {
            let flags = r.u16()?;
            r.bytes(2)?;
            r.bytes(if flags & ARGS_ARE_WORDS != 0 { 4 } else { 2 })?;
            if flags & HAVE_SCALE != 0 {
                r.bytes(2)?;
            } else if flags & HAVE_X_AND_Y_SCALE != 0 {
                r.bytes(4)?;
            } else if flags & HAVE_TWO_BY_TWO != 0 {
                r.bytes(8)?;
            }
            instructions |= flags & HAVE_INSTRUCTIONS != 0;
            if flags & MORE_COMPONENTS == 0 {
                break;
            }
        }
        let components = data[from..r.at].to_vec();
        let instructions = if instructions {
            let n = usize::from(r.u16()?);
            Some(r.bytes(n)?.to_vec())
        } else {
            None
        };
        return Some(GlyphRecord::Composite {
            bbox,
            components,
            instructions,
        });
    }
    let mut end_points = Vec::with_capacity(contours as usize);
    for _ in 0..contours {
        let end = r.u16()?;
        if end_points.last().is_some_and(|last| end <= *last) {
            return None;
        }
        end_points.push(end);
    }
    let n = usize::from(*end_points.last()?) + 1;
    let ins = usize::from(r.u16()?);
    let instructions = r.bytes(ins)?.to_vec();
    let mut flags = Vec::with_capacity(n);
    while flags.len() < n {
        let flag = r.u8()?;
        flags.push(flag);
        if flag & REPEAT != 0 {
            for _ in 0..r.u8()? {
                flags.push(flag);
            }
        }
    }
    flags.truncate(n);
    let mut coords = |short: u8, same: u8| -> Option<Vec<i16>> {
        flags
            .iter()
            .map(|f| {
                Some(if f & short != 0 {
                    let v = i16::from(r.u8()?);
                    if f & same != 0 { v } else { -v }
                } else if f & same != 0 {
                    0
                } else {
                    r.i16()?
                })
            })
            .collect()
    };
    let xs = coords(X_SHORT, X_SAME_OR_POSITIVE)?;
    let ys = coords(Y_SHORT, Y_SAME_OR_POSITIVE)?;
    let points = flags
        .iter()
        .zip(xs.iter().zip(&ys))
        .map(|(f, (x, y))| (*x, *y, f & ON_CURVE != 0))
        .collect();
    Some(GlyphRecord::Simple {
        bbox,
        end_points,
        instructions,
        points,
        overlap: flags[0] & OVERLAP_SIMPLE != 0,
    })
}

/// The box of a simple glyph's points, as `glyf` holds one; `None` for a
/// box beyond what 16 bits can hold.
fn points_bbox(points: &[(i16, i16, bool)]) -> Option<[i16; 4]> {
    let (mut x, mut y) = (0i32, 0i32);
    let mut b = [i32::MAX, i32::MAX, i32::MIN, i32::MIN];
    for (dx, dy, _) in points {
        x += i32::from(*dx);
        y += i32::from(*dy);
        b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
    }
    let c = |v: i32| i16::try_from(v).ok();
    Some([c(b[0])?, c(b[1])?, c(b[2])?, c(b[3])?])
}

/// One point's offset as WOFF2's triplet: a flag byte (bit 7 set off the
/// curve) and one to four bytes, chosen by the format's table of 128 forms.
fn triplet(dx: i16, dy: i16, on_curve: bool, flags: &mut Vec<u8>, glyphs: &mut Vec<u8>) {
    let on = if on_curve { 0 } else { 128 };
    let (x, y) = (i32::from(dx), i32::from(dy));
    let (ax, ay) = (x.unsigned_abs(), y.unsigned_abs());
    let x_sign = u8::from(x >= 0);
    let y_sign = u8::from(y >= 0);
    let signs = x_sign + 2 * y_sign;
    if x == 0 && ay < 1280 {
        flags.push(on + ((ay & 0xf00) >> 7) as u8 + y_sign);
        glyphs.push((ay & 0xff) as u8);
    } else if y == 0 && ax < 1280 {
        flags.push(on + 10 + ((ax & 0xf00) >> 7) as u8 + x_sign);
        glyphs.push((ax & 0xff) as u8);
    } else if ax < 65 && ay < 65 {
        flags.push(on + 20 + ((ax - 1) & 0x30) as u8 + (((ay - 1) & 0x30) >> 2) as u8 + signs);
        glyphs.push(((((ax - 1) & 0xf) << 4) | ((ay - 1) & 0xf)) as u8);
    } else if ax < 769 && ay < 769 {
        flags.push(
            on + 84
                + 12 * (((ax - 1) & 0x300) >> 8) as u8
                + (((ay - 1) & 0x300) >> 6) as u8
                + signs,
        );
        glyphs.push(((ax - 1) & 0xff) as u8);
        glyphs.push(((ay - 1) & 0xff) as u8);
    } else if ax < 4096 && ay < 4096 {
        flags.push(on + 120 + signs);
        glyphs.push((ax >> 4) as u8);
        glyphs.push((((ax & 0xf) << 4) | (ay >> 8)) as u8);
        glyphs.push((ay & 0xff) as u8);
    } else {
        flags.push(on + 124 + signs);
        glyphs.extend_from_slice(&(ax as u16).to_be_bytes());
        glyphs.extend_from_slice(&(ay as u16).to_be_bytes());
    }
}

/// Read one point's offset back from its triplet (see [`triplet`]).
fn read_triplet(flag: u8, r: &mut Reader<'_>) -> Option<(i16, i16, bool)> {
    let on_curve = flag & 0x80 == 0;
    let flag = flag & 0x7f;
    let signed = |sign: u8, v: u32| -> i32 { if sign & 1 != 0 { v as i32 } else { -(v as i32) } };
    let (dx, dy) = if flag < 10 {
        let b0 = u32::from(r.u8()?);
        (0, signed(flag, (u32::from(flag & 14) << 7) + b0))
    } else if flag < 20 {
        let b0 = u32::from(r.u8()?);
        (signed(flag, (u32::from((flag - 10) & 14) << 7) + b0), 0)
    } else if flag < 84 {
        let b0 = u32::from(flag - 20);
        let b1 = u32::from(r.u8()?);
        (
            signed(flag, 1 + (b0 & 0x30) + (b1 >> 4)),
            signed(flag >> 1, 1 + ((b0 & 0x0c) << 2) + (b1 & 0x0f)),
        )
    } else if flag < 120 {
        let b0 = u32::from(flag - 84);
        let (b1, b2) = (u32::from(r.u8()?), u32::from(r.u8()?));
        (
            signed(flag, 1 + ((b0 / 12) << 8) + b1),
            signed(flag >> 1, 1 + (((b0 % 12) >> 2) << 8) + b2),
        )
    } else if flag < 124 {
        let (b1, b2, b3) = (u32::from(r.u8()?), u32::from(r.u8()?), u32::from(r.u8()?));
        (
            signed(flag, (b1 << 4) + (b2 >> 4)),
            signed(flag >> 1, ((b2 & 0x0f) << 8) + b3),
        )
    } else {
        let (x, y) = (u32::from(r.u16()?), u32::from(r.u16()?));
        (signed(flag, x), signed(flag >> 1, y))
    };
    Some((i16::try_from(dx).ok()?, i16::try_from(dy).ok()?, on_curve))
}

/// Pack a glyph as `glyf` holds it, the way that the compiler packs one.
/// Each point's flag marks short offsets and unchanged coordinates. A flag
/// repeated twice or more uses the repeat bit (a flag repeated once is
/// simply written twice). Each glyph is aligned on two bytes.
fn write_glyph(glyph: &GlyphRecord, out: &mut Vec<u8>) {
    match glyph {
        GlyphRecord::Empty => {}
        GlyphRecord::Composite {
            bbox,
            components,
            instructions,
        } => {
            out.extend_from_slice(&(-1i16).to_be_bytes());
            bbox.iter()
                .for_each(|v| out.extend_from_slice(&v.to_be_bytes()));
            out.extend_from_slice(components);
            if let Some(ins) = instructions {
                out.extend_from_slice(&(ins.len() as u16).to_be_bytes());
                out.extend_from_slice(ins);
            }
        }
        GlyphRecord::Simple {
            bbox,
            end_points,
            instructions,
            points,
            overlap,
        } => {
            out.extend_from_slice(&(end_points.len() as i16).to_be_bytes());
            bbox.iter()
                .for_each(|v| out.extend_from_slice(&v.to_be_bytes()));
            end_points
                .iter()
                .for_each(|e| out.extend_from_slice(&e.to_be_bytes()));
            out.extend_from_slice(&(instructions.len() as u16).to_be_bytes());
            out.extend_from_slice(instructions);
            let mut xs = Vec::new();
            let mut ys = Vec::new();
            let coord = |v: i16, short: u8, same: u8, bytes: &mut Vec<u8>| -> u8 {
                match v {
                    0 => same,
                    -255..=-1 => {
                        bytes.push(v.unsigned_abs() as u8);
                        short
                    }
                    1..=255 => {
                        bytes.push(v as u8);
                        short | same
                    }
                    _ => {
                        bytes.extend_from_slice(&v.to_be_bytes());
                        0
                    }
                }
            };
            let mut flags: Vec<u8> = points
                .iter()
                .map(|(x, y, on)| {
                    u8::from(*on)
                        | coord(*x, X_SHORT, X_SAME_OR_POSITIVE, &mut xs)
                        | coord(*y, Y_SHORT, Y_SAME_OR_POSITIVE, &mut ys)
                })
                .collect();
            if *overlap && let Some(first) = flags.first_mut() {
                *first |= OVERLAP_SIMPLE;
            }
            let mut i = 0;
            while i < flags.len() {
                let flag = flags[i];
                let mut run = 1;
                while i + run < flags.len() && flags[i + run] == flag && run < 256 {
                    run += 1;
                }
                if run >= 3 {
                    out.push(flag | REPEAT);
                    out.push((run - 1) as u8);
                } else {
                    (0..run).for_each(|_| out.push(flag));
                }
                i += run;
            }
            out.extend_from_slice(&xs);
            out.extend_from_slice(&ys);
        }
    }
    if out.len() % 2 == 1 {
        out.push(0);
    }
}

/// The glyphs of a font's `glyf`, found through its `loca`; `None` when the
/// tables cannot be read.
fn font_glyphs<'a>(tables: &[Table<'a>]) -> Option<(Vec<&'a [u8]>, u16)> {
    let find = |tag: &[u8; 4]| tables.iter().find(|t| &t.tag == tag).map(|t| t.data);
    let (glyf, loca, head, maxp) = (
        find(b"glyf")?,
        find(b"loca")?,
        find(b"head")?,
        find(b"maxp")?,
    );
    let index_format = Reader { data: head, at: 50 }.u16()?;
    let count = usize::from(Reader { data: maxp, at: 4 }.u16()?);
    let mut r = Reader::new(loca);
    let offsets: Vec<usize> = (0..=count)
        .map(|_| match index_format {
            0 => r.u16().map(|o| usize::from(o) * 2),
            1 => r.u32().map(|o| o as usize),
            _ => None,
        })
        .collect::<Option<_>>()?;
    let glyphs = offsets
        .windows(2)
        .map(|w| glyf.get(w[0]..w[1]))
        .collect::<Option<_>>()?;
    Some((glyphs, index_format))
}

/// The WOFF2 glyph transform of a font's `glyf` and `loca` (W3C WOFF2,
/// 5.1). Each kind of data goes in a stream of its own:
/// - each glyph's contour count;
/// - its contours' point counts;
/// - its points' flags and offsets (as triplets);
/// - its components;
/// - its box (only where its points do not give it);
/// - its instructions.
///
/// `None` when the font has no glyphs to transform, or when the `glyf` and
/// `loca` rebuilt from the transform are not the font's own, byte for byte.
/// The font then keeps its tables as they are.
fn transform_glyf(tables: &[Table<'_>]) -> Option<TransformedGlyf> {
    let (glyphs, index_format) = font_glyphs(tables)?;
    let records: Vec<GlyphRecord> = glyphs
        .iter()
        .map(|g| read_glyph(g))
        .collect::<Option<_>>()?;
    let count = u16::try_from(records.len()).ok()?;
    let bitmap = |n: usize| vec![0u8; n];
    let mut n_contours = Vec::new();
    let mut n_points = Vec::new();
    let mut flags = Vec::new();
    let mut glyph_stream = Vec::new();
    let mut composite = Vec::new();
    let mut bbox_bits = bitmap(4 * records.len().div_ceil(32));
    let mut bboxes = Vec::new();
    let mut instructions = Vec::new();
    let mut overlap = bitmap(records.len().div_ceil(8));
    let mut any_overlap = false;
    for (i, glyph) in records.iter().enumerate() {
        let bit = 0x80u8 >> (i & 7);
        let mut explicit_bbox = |bbox: &[i16; 4], bits: &mut [u8]| {
            bits[i >> 3] |= bit;
            bbox.iter()
                .for_each(|v| bboxes.extend_from_slice(&v.to_be_bytes()));
        };
        match glyph {
            GlyphRecord::Empty => n_contours.extend_from_slice(&0i16.to_be_bytes()),
            GlyphRecord::Composite {
                bbox,
                components,
                instructions: ins,
            } => {
                n_contours.extend_from_slice(&(-1i16).to_be_bytes());
                composite.extend_from_slice(components);
                if let Some(ins) = ins {
                    u255(u16::try_from(ins.len()).ok()?, &mut glyph_stream);
                    instructions.extend_from_slice(ins);
                }
                explicit_bbox(bbox, &mut bbox_bits);
            }
            GlyphRecord::Simple {
                bbox,
                end_points,
                instructions: ins,
                points,
                overlap: overlaps,
            } => {
                n_contours.extend_from_slice(&(end_points.len() as i16).to_be_bytes());
                let mut from = 0u16;
                for end in end_points {
                    u255(end + 1 - from, &mut n_points);
                    from = end + 1;
                }
                for (dx, dy, on) in points {
                    triplet(*dx, *dy, *on, &mut flags, &mut glyph_stream);
                }
                u255(u16::try_from(ins.len()).ok()?, &mut glyph_stream);
                instructions.extend_from_slice(ins);
                if points_bbox(points).as_ref() != Some(bbox) {
                    explicit_bbox(bbox, &mut bbox_bits);
                }
                if *overlaps {
                    overlap[i >> 3] |= bit;
                    any_overlap = true;
                }
            }
        }
    }
    let mut bbox_stream = bbox_bits;
    bbox_stream.extend_from_slice(&bboxes);
    let mut glyf = Vec::new();
    glyf.extend_from_slice(&0u16.to_be_bytes());
    glyf.extend_from_slice(&u16::from(any_overlap).to_be_bytes());
    glyf.extend_from_slice(&count.to_be_bytes());
    glyf.extend_from_slice(&index_format.to_be_bytes());
    let streams = [
        &n_contours,
        &n_points,
        &flags,
        &glyph_stream,
        &composite,
        &bbox_stream,
        &instructions,
    ];
    for s in streams {
        glyf.extend_from_slice(&u32::try_from(s.len()).ok()?.to_be_bytes());
    }
    for s in streams {
        glyf.extend_from_slice(s);
    }
    if any_overlap {
        glyf.extend_from_slice(&overlap);
    }
    let (rebuilt_glyf, rebuilt_loca) = rebuild_glyf(&glyf)?;
    // The guard reads the bytes, not the glyph records: a record is what
    // `read_glyph` keeps of a glyph, so comparing records would let a reader
    // bug through on both sides at once.
    let table = |tag: &[u8; 4]| tables.iter().find(|t| &t.tag == tag).map(|t| t.data);
    let same = table(b"glyf") == Some(rebuilt_glyf.as_slice())
        && table(b"loca") == Some(rebuilt_loca.as_slice());
    same.then_some(TransformedGlyf {
        glyf,
        rebuilt_glyf,
        rebuilt_loca,
    })
}

/// What a WOFF2 reader rebuilds from a transformed `glyf` (W3C WOFF2,
/// 5.2): the `glyf` and `loca` tables. Every glyph is packed as
/// [`write_glyph`] packs it, and `loca` is in the format that the transform
/// names. `None` for streams that cannot be read.
fn rebuild_glyf(transformed: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
    let mut r = Reader::new(transformed);
    r.u16()?;
    let options = r.u16()?;
    let count = usize::from(r.u16()?);
    let index_format = r.u16()?;
    let mut sizes = [0usize; 7];
    for s in &mut sizes {
        *s = r.u32()? as usize;
    }
    let mut streams = sizes.map(|n| r.bytes(n).map(Reader::new));
    let overlap = if options & 1 != 0 {
        r.bytes(count.div_ceil(8))
    } else {
        None
    };
    let [
        contours,
        points,
        flags,
        glyphs,
        composite,
        bbox,
        instructions,
    ] = &mut streams;
    let (contours, points, flags, glyphs, composite, bbox, instructions) = (
        contours.as_mut()?,
        points.as_mut()?,
        flags.as_mut()?,
        glyphs.as_mut()?,
        composite.as_mut()?,
        bbox.as_mut()?,
        instructions.as_mut()?,
    );
    let bbox_bits = bbox.bytes(4 * count.div_ceil(32))?;
    let has = |bits: &[u8], i: usize| bits[i >> 3] & (0x80 >> (i & 7)) != 0;
    let mut glyf = Vec::new();
    let mut offsets = Vec::with_capacity(count + 1);
    for i in 0..count {
        offsets.push(glyf.len());
        let explicit = |bbox: &mut Reader<'_>| -> Option<[i16; 4]> {
            Some([bbox.i16()?, bbox.i16()?, bbox.i16()?, bbox.i16()?])
        };
        let n = contours.i16()?;
        let glyph = match n {
            0 => GlyphRecord::Empty,
            n if n < 0 => {
                let from = composite.at;
                let mut has_instructions = false;
                loop {
                    let f = composite.u16()?;
                    composite.bytes(2)?;
                    composite.bytes(if f & ARGS_ARE_WORDS != 0 { 4 } else { 2 })?;
                    if f & HAVE_SCALE != 0 {
                        composite.bytes(2)?;
                    } else if f & HAVE_X_AND_Y_SCALE != 0 {
                        composite.bytes(4)?;
                    } else if f & HAVE_TWO_BY_TWO != 0 {
                        composite.bytes(8)?;
                    }
                    has_instructions |= f & HAVE_INSTRUCTIONS != 0;
                    if f & MORE_COMPONENTS == 0 {
                        break;
                    }
                }
                let components = composite.data[from..composite.at].to_vec();
                let ins = if has_instructions {
                    let len = usize::from(glyphs.u255()?);
                    Some(instructions.bytes(len)?.to_vec())
                } else {
                    None
                };
                if !has(bbox_bits, i) {
                    return None;
                }
                GlyphRecord::Composite {
                    bbox: explicit(bbox)?,
                    components,
                    instructions: ins,
                }
            }
            n => {
                let mut end_points = Vec::with_capacity(n as usize);
                let mut total = 0u32;
                for _ in 0..n {
                    total += u32::from(points.u255()?);
                    end_points.push(u16::try_from(total.checked_sub(1)?).ok()?);
                }
                let mut pts = Vec::with_capacity(total as usize);
                for _ in 0..total {
                    pts.push(read_triplet(flags.u8()?, glyphs)?);
                }
                let len = usize::from(glyphs.u255()?);
                let ins = instructions.bytes(len)?.to_vec();
                let bbox = if has(bbox_bits, i) {
                    explicit(bbox)?
                } else {
                    points_bbox(&pts)?
                };
                GlyphRecord::Simple {
                    bbox,
                    end_points,
                    instructions: ins,
                    points: pts,
                    overlap: overlap.is_some_and(|bits| has(bits, i)),
                }
            }
        };
        write_glyph(&glyph, &mut glyf);
    }
    offsets.push(glyf.len());
    let mut loca = Vec::with_capacity(offsets.len() * 4);
    for o in offsets {
        match index_format {
            0 => loca.extend_from_slice(&u16::try_from(o / 2).ok()?.to_be_bytes()),
            _ => loca.extend_from_slice(&u32::try_from(o).ok()?.to_be_bytes()),
        }
    }
    Some((glyf, loca))
}

// Why not the CLI or the UI: the encoder's bytes sit inside the Brotli stream, where no
// reader shows them, and a reader draws a glyph the same either way. The CLI tests read
// whole files back; these check each encoding and edge of the format on the bytes.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn base128_is_seven_bits_a_byte_most_significant_first() {
        let enc = |n| {
            let mut v = Vec::new();
            base128(n, &mut v);
            v
        };
        assert_eq!(enc(0), [0x00]);
        assert_eq!(enc(127), [0x7f]);
        assert_eq!(enc(128), [0x81, 0x00]);
        assert_eq!(enc(63_000), [0x83, 0xec, 0x18]);
        assert_eq!(enc(u32::MAX), [0x8f, 0xff, 0xff, 0xff, 0x7f]);
    }

    // The triplet and 255UInt16 forms are bytes inside the Brotli stream.
    // These tests check every edge of the format's table, where a CLI test
    // would see only a glyph drawn wrong.
    #[test]
    fn every_move_reads_back_off_its_triplet() {
        let edges = [
            0, 1, 2, 15, 16, 63, 64, 65, 66, 255, 256, 767, 768, 769, 770, 1279, 1280, 1281, 4095,
            4096, 4097, 20_000, 32_767,
        ];
        let values: Vec<i16> = edges.iter().flat_map(|v: &i16| [*v, -*v]).collect();
        for &dx in &values {
            for &dy in &values {
                for on in [true, false] {
                    let (mut flags, mut bytes) = (Vec::new(), Vec::new());
                    triplet(dx, dy, on, &mut flags, &mut bytes);
                    assert_eq!(flags.len(), 1);
                    let mut r = Reader::new(&bytes);
                    assert_eq!(read_triplet(flags[0], &mut r), Some((dx, dy, on)));
                    assert_eq!(r.at, bytes.len(), "{dx} {dy}: every byte read");
                }
            }
        }
    }

    #[test]
    fn a_255_uint16_reads_back_at_every_code() {
        for n in [0, 1, 252, 253, 254, 505, 506, 507, 761, 762, 763, 65_535] {
            let mut bytes = Vec::new();
            u255(n, &mut bytes);
            assert_eq!(Reader::new(&bytes).u255(), Some(n), "{n}: {bytes:?}");
        }
    }

    /// A font from a built-in template, built to TrueType.
    fn built(template: &str) -> Vec<u8> {
        let t = loveletter_font::template::builtin(template).unwrap();
        let font = loveletter_font::Font::from_template(
            "Demo",
            "Regular",
            loveletter_font::Metrics::default(),
            Some(&t),
        )
        .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let store = loveletter_format::UfoStore::create(dir.path().join("src"), &font).unwrap();
        let out = dir.path().join("demo.ttf");
        crate::compile(store.build_path(), &out).unwrap();
        crate::overlaps::flag_overlaps(&out).unwrap();
        std::fs::read(out).unwrap()
    }

    // No reader that draws the font can see what it rebuilds from the
    // transform, because it draws the same either way. So this
    // test checks on the bytes that the rebuild is the compiler's own `glyf`
    // and `loca`, byte for byte.
    #[test]
    fn the_transformed_glyphs_rebuild_the_built_glyf_and_loca_byte_for_byte() {
        let ttf = built("latin-basic");
        let (_, tables) = tables(&ttf).unwrap();
        let find = |tag: &[u8; 4]| tables.iter().find(|t| &t.tag == tag).unwrap().data;
        let transformed = transform_glyf(&tables).expect("the latin font transforms");
        assert_eq!(transformed.rebuilt_glyf, find(b"glyf"));
        assert_eq!(transformed.rebuilt_loca, find(b"loca"));
        assert!(transformed.glyf.len() < find(b"glyf").len());
        let file = woff2(&ttf).unwrap();
        assert!(
            file.len() < woff2_untransformed_len(&ttf),
            "smaller transformed"
        );
    }

    /// How long the WOFF2 of `ttf` is with every table untransformed.
    fn woff2_untransformed_len(ttf: &[u8]) -> usize {
        let (_, tables) = tables(ttf).unwrap();
        let stream: Vec<u8> = tables.iter().flat_map(|t| t.data.to_vec()).collect();
        let params = brotli::enc::BrotliEncoderParams {
            quality: 11,
            lgwin: 22,
            mode: brotli::enc::backward_references::BrotliEncoderMode::BROTLI_MODE_FONT,
            ..Default::default()
        };
        let mut out = Vec::new();
        brotli::enc::BrotliCompress(&mut stream.as_slice(), &mut out, &params).unwrap();
        out.len()
    }

    #[test]
    fn a_glyph_marked_overlapping_stays_marked() {
        let ttf = built("latin-basic");
        let (_, tables) = tables(&ttf).unwrap();
        let (glyphs, index_format) = font_glyphs(&tables).unwrap();
        // Mark the first drawn glyph's contours as overlapping, as the
        // build does where they overlap, and lay the tables out again.
        let mut marked = false;
        let (mut glyf, mut offsets) = (Vec::new(), vec![0usize]);
        for g in &glyphs {
            let mut record = read_glyph(g).unwrap();
            if let GlyphRecord::Simple { overlap, .. } = &mut record
                && !marked
            {
                *overlap = true;
                marked = true;
            }
            write_glyph(&record, &mut glyf);
            offsets.push(glyf.len());
        }
        let loca: Vec<u8> = offsets
            .iter()
            .flat_map(|o| match index_format {
                0 => ((o / 2) as u16).to_be_bytes().to_vec(),
                _ => (*o as u32).to_be_bytes().to_vec(),
            })
            .collect();
        let mut again: Vec<Table<'_>> = tables
            .iter()
            .filter(|t| &t.tag != b"glyf" && &t.tag != b"loca")
            .map(|t| Table { ..*t })
            .collect();
        again.push(Table {
            tag: *b"glyf",
            checksum: 0,
            data: &glyf,
        });
        again.push(Table {
            tag: *b"loca",
            checksum: 0,
            data: &loca,
        });
        let transformed = transform_glyf(&again).expect("an overlapping glyph transforms");
        // The option flag shows that the overlap bitmap follows the streams.
        assert_eq!(transformed.glyf[2..4], [0, 1]);
        assert_eq!(transformed.rebuilt_glyf, glyf);
        assert_eq!(transformed.rebuilt_loca, loca);
    }

    #[test]
    fn a_glyph_the_transform_cannot_carry_keeps_the_tables_untransformed() {
        let ttf = built("latin-basic");
        let (_, tables) = tables(&ttf).unwrap();
        // A glyph that claims no contours but still holds a header: the
        // transform would rebuild it empty, so nothing is transformed.
        let mut glyf = tables
            .iter()
            .find(|t| &t.tag == b"glyf")
            .unwrap()
            .data
            .to_vec();
        let (glyphs, _) = font_glyphs(&tables).unwrap();
        let first = glyphs
            .iter()
            .position(|g| !g.is_empty())
            .expect("a glyph with ink");
        let at = glyphs[first].as_ptr() as usize
            - tables
                .iter()
                .find(|t| &t.tag == b"glyf")
                .unwrap()
                .data
                .as_ptr() as usize;
        glyf[at..at + 2].copy_from_slice(&0i16.to_be_bytes());
        let mut broken: Vec<Table<'_>> = tables
            .iter()
            .filter(|t| &t.tag != b"glyf")
            .map(|t| Table { ..*t })
            .collect();
        broken.push(Table {
            tag: *b"glyf",
            checksum: 0,
            data: &glyf,
        });
        assert!(transform_glyf(&broken).is_none());
    }
}
