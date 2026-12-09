//! Compile a loveletter source (designspace + UFO) to a TrueType font with
//! fontc, and verify that the result carries every glyph and code point that
//! the source has. The verification reads the built file back with read-fonts.
//! It therefore checks the file itself, not what fontc promises.

use std::path::{Path, PathBuf};

use fontc::{DisableFlags, Flags, Input, Options, generate_font};
use loveletter_font::{Color, ColorLayer, Error, ErrorCode, Font, Glyph, GlyphStatus, Result};
use read_fonts::types::{GlyphId, GlyphId16};
use read_fonts::{FontRef, TableProvider};

pub mod built_names;
mod current_features;
mod cursive_by_height;
pub mod export;
pub mod family_findings;
pub mod hinting;
pub mod import;
pub mod installed_copies;
pub mod joined_capitals;
pub mod kept_build;
pub mod kern_reference;
mod language_systems;
pub mod legibility;
mod overlaps;
pub mod readings;
mod reference_joining;
mod reference_ligatures;
pub mod release_check;
pub mod review_reading;
pub mod score_cache;
pub mod size_budget;
pub mod subset;
pub mod web_font;
pub mod web_release;
pub mod web_specimen;
pub use import::{
    IMPORT_NOTE, Imported, ImportedTo, import_ttf, import_ttf_to, same_script, voice_like,
    voice_like_file,
};

/// A compiled font on disk.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct BuiltFont {
    pub path: PathBuf,
    pub bytes: u64,
    /// Glyphs in the built font, `.notdef` included.
    pub glyph_count: u16,
    /// Axes of variation in the built font; 0 for a static font.
    pub axes: u16,
    /// Whether the bytes are a compile that was kept from an earlier run on
    /// the same files (see [`kept_build`]), not compiled now.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub reused: bool,
}

/// The vertical metrics of a built font, read straight off its tables. They
/// let a person set a loveletter font's numbers beside a shipping font's.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct TtfMeasure {
    pub upm: u16,
    pub ascender: i16,
    pub descender: i16,
    /// From OS/2, so absent on fonts that predate it.
    pub x_height: Option<i16>,
    pub cap_height: Option<i16>,
    pub glyph_count: u16,
    /// OS/2 usWeightClass: 400 regular, 700 bold.
    pub weight_class: u16,
    /// OS/2 usWidthClass: 5 normal, 1 ultra-condensed, 9 ultra-expanded.
    pub width_class: u16,
    /// Mean and median advance width across the glyphs, in font units.
    pub mean_advance: f64,
    pub median_advance: f64,
}

/// What a built font holds, in the numbers that a page about the font quotes:
/// how many characters it maps (its cmap) and how many glyphs it carries (its `maxp`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, schemars::JsonSchema)]
pub struct BuiltCounts {
    pub characters: usize,
    pub glyphs: usize,
}

/// Count a built font's characters and glyphs.
pub fn built_counts(ttf: &[u8]) -> Result<BuiltCounts> {
    use skrifa::MetadataProvider;
    let font = FontRef::from_index(ttf, 0).map_err(read_error)?;
    Ok(BuiltCounts {
        characters: font.charmap().mappings().count(),
        glyphs: usize::from(font.maxp().map_err(read_error)?.num_glyphs()),
    })
}

/// Read a built TrueType font's metrics: upm, ascender, descender, x-height,
/// cap-height, glyph count, weight and width class, and the advance spread.
pub fn measure_ttf(ttf: &[u8]) -> Result<TtfMeasure> {
    // `from_index` reads a single font (index 0) or the first face of a .ttc
    // collection. The system reference fonts ship as such collections.
    let font = FontRef::from_index(ttf, 0).map_err(read_error)?;
    let head = font.head().map_err(read_error)?;
    let hhea = font.hhea().map_err(read_error)?;
    let maxp = font.maxp().map_err(read_error)?;
    let os2 = font.os2().ok();
    let num_glyphs = maxp.num_glyphs();
    let mut advances: Vec<u16> = (0..num_glyphs)
        .filter_map(|i| {
            font.hmtx()
                .ok()
                .and_then(|h| h.advance(GlyphId::new(i as u32)))
        })
        // A mark takes no room on the line, so only the letters count towards
        // the set width.
        .filter(|a| *a > 0)
        .collect();
    advances.sort_unstable();
    let n = advances.len().max(1) as f64;
    let mean_advance = advances.iter().map(|a| f64::from(*a)).sum::<f64>() / n;
    let median_advance = advances
        .get(advances.len() / 2)
        .map(|a| f64::from(*a))
        .unwrap_or(0.0);
    Ok(TtfMeasure {
        upm: head.units_per_em(),
        ascender: hhea.ascender().into(),
        descender: hhea.descender().into(),
        x_height: os2.as_ref().and_then(|o| o.sx_height()),
        cap_height: os2.as_ref().and_then(|o| o.s_cap_height()),
        glyph_count: num_glyphs,
        weight_class: os2.as_ref().map_or(0, |o| o.us_weight_class()),
        width_class: os2.as_ref().map_or(0, |o| o.us_width_class()),
        mean_advance,
        median_advance,
    })
}

/// Read a shipping font's kern pairs as `(left, right, value)` triples of
/// Unicode characters. The pairs come from its GPOS `kern` feature. Where that
/// holds nothing, they come from its legacy `kern` table (a font carries one or
/// the other). The value is in the source font's units (negative tightens).
/// Only pairs whose two glyphs both map to a single BMP character are kept.
///
/// The GPOS reader reads PairPos format 1 and format 2 as a text engine reads them:
/// - within a lookup, the first subtable that holds a pair sets its value, a 0
///   included (an exception that cancels a class's kern for one glyph);
/// - a pair that two lookups hold keeps the later lookup's value;
/// - a pair that comes to 0 is left out.
pub fn kern_pairs(ttf: &[u8]) -> Result<Vec<(char, char, f64)>> {
    // A font carries its kerning in one place: the GPOS `kern` feature, or a
    // legacy `kern` table. The GPOS reader needs the GPOS table. For a font
    // without one (the older fonts), the reader goes straight to the legacy table.
    if let Ok(gpos) = kern_pairs_among(ttf, 0, None)
        && !gpos.is_empty()
    {
        return Ok(gpos);
    }
    // A font with GPOS but no kerning and no legacy table has no pairs. That
    // is a valid answer, not a sign that the font cannot be read.
    let font = FontRef::from_index(ttf, 0).map_err(read_error)?;
    if font.kern().is_err() {
        return Ok(Vec::new());
    }
    legacy_kern_pairs(ttf)
}

/// The legacy `kern` table that a font carries instead of a GPOS `kern`
/// feature: its horizontal format-0 pairs, with each glyph id mapped back to
/// the single BMP character that it draws.
fn legacy_kern_pairs(ttf: &[u8]) -> Result<Vec<(char, char, f64)>> {
    use read_fonts::tables::kern::SubtableKind;
    use std::collections::BTreeMap;

    let font = FontRef::from_index(ttf, 0).map_err(read_error)?;
    let cmap = font.cmap().map_err(read_error)?;

    // Glyph id -> the single BMP char it maps to, if any.
    let mut char_of = BTreeMap::<u32, char>::new();
    let cmap_data = cmap.offset_data();
    for record in cmap.encoding_records() {
        let Ok(subtable) = record.subtable(cmap_data) else {
            continue;
        };
        for (cp, gid) in subtable.iter() {
            if cp <= 0xFFFF
                && let Some(ch) = char::from_u32(cp)
            {
                char_of.entry(gid.to_u32()).or_insert(ch);
            }
        }
    }

    let mut pairs = BTreeMap::<(char, char), f64>::new();
    let kern = font.kern().map_err(read_error)?;
    for subtable in kern.subtables().flatten() {
        if !subtable.is_horizontal() || subtable.is_cross_stream() {
            continue;
        }
        let Ok(SubtableKind::Format0(st)) = subtable.kind() else {
            continue;
        };
        for pair in st.pairs() {
            let (Some(left), Some(right)) = (
                char_of.get(&u32::from(pair.left().to_u16())).copied(),
                char_of.get(&u32::from(pair.right().to_u16())).copied(),
            ) else {
                continue;
            };
            let value = f64::from(pair.value());
            if value == 0.0 {
                continue;
            }
            pairs.insert((left, right), value);
        }
    }
    Ok(pairs
        .into_iter()
        .map(|((left, right), value)| (left, right, value))
        .collect())
}

/// [`kern_pairs`], limited to the characters `among` when that is given. A
/// caller that reads a reference for a few letters then reads only their
/// pairs, not every pair of its thousands of glyphs.
pub(crate) fn kern_pairs_among(
    ttf: &[u8],
    face: u32,
    among: Option<&std::collections::BTreeSet<char>>,
) -> Result<Vec<(char, char, f64)>> {
    use read_fonts::tables::gpos::{PairPos, PositionSubtables};
    use read_fonts::types::Tag;
    use std::collections::BTreeMap;

    // The face that the caller asked for. In a collection, each face has its
    // own GPOS and cmap.
    let font = FontRef::from_index(ttf, face).map_err(read_error)?;
    let gpos = font.gpos().map_err(read_error)?;
    let cmap = font.cmap().map_err(read_error)?;

    // Glyph id -> the single BMP char it maps to, if any.
    let mut char_of = BTreeMap::<u32, char>::new();
    let cmap_data = cmap.offset_data();
    for record in cmap.encoding_records() {
        let Ok(subtable) = record.subtable(cmap_data) else {
            continue;
        };
        for (cp, gid) in subtable.iter() {
            if cp <= 0xFFFF
                && let Some(ch) = char::from_u32(cp)
                && among.is_none_or(|among| among.contains(&ch))
            {
                char_of.entry(gid.to_u32()).or_insert(ch);
            }
        }
    }

    let feature_list = gpos.feature_list().map_err(read_error)?;
    let lookup_list = gpos.lookup_list().map_err(read_error)?;
    let mut pairs = BTreeMap::<(char, char), f64>::new();
    // The `kern` features of several scripts may name the same lookups. The
    // reader reads each lookup once.
    let mut lookups_read = std::collections::BTreeSet::<u16>::new();

    for feature_record in feature_list.feature_records() {
        if feature_record.feature_tag() != Tag::new(b"kern") {
            continue;
        }
        let Ok(feature) = feature_record.feature(feature_list.offset_data()) else {
            continue;
        };
        for lookup_index in feature.lookup_list_indices() {
            if !lookups_read.insert(lookup_index.get()) {
                continue;
            }
            let Ok(lookup) = lookup_list.lookups().get(lookup_index.get() as usize) else {
                continue;
            };
            let Ok(subtables) = lookup.subtables() else {
                continue;
            };
            let PositionSubtables::Pair(pair_subtables) = subtables else {
                continue;
            };
            // The pairs of glyphs that a subtable of this lookup has already
            // set, and the value that this lookup gives each pair of characters.
            let mut decided = std::collections::BTreeSet::<(u32, u32)>::new();
            let mut this_lookup = BTreeMap::<(char, char), f64>::new();
            for subtable in pair_subtables.iter() {
                let Ok(pair) = subtable else {
                    continue;
                };
                match pair {
                    PairPos::Format1(format1) => {
                        let Ok(coverage) = format1.coverage() else {
                            continue;
                        };
                        for (first_gid, pair_set) in coverage.iter().zip(format1.pair_sets().iter())
                        {
                            // A glyph with no character gives no pair, because
                            // the reader only sets values for pairs of characters.
                            let Some(left) = char_of.get(&first_gid.to_u32()).copied() else {
                                continue;
                            };
                            let Ok(pair_set) = pair_set else {
                                continue;
                            };
                            for value_record in pair_set.pair_value_records().iter() {
                                let Ok(value_record) = value_record else {
                                    continue;
                                };
                                let second = value_record.second_glyph().to_u32();
                                let Some(right) = char_of.get(&second).copied() else {
                                    continue;
                                };
                                if !decided.insert((first_gid.to_u32(), second)) {
                                    continue;
                                }
                                let value = value_record
                                    .value_record1()
                                    .x_advance()
                                    .or_else(|| value_record.value_record2().x_advance())
                                    .unwrap_or(0);
                                this_lookup.insert((left, right), f64::from(value));
                            }
                        }
                    }
                    PairPos::Format2(format2) => {
                        let (Ok(coverage), Ok(class_def1), Ok(class_def2)) = (
                            format2.coverage(),
                            format2.class_def1(),
                            format2.class_def2(),
                        ) else {
                            continue;
                        };
                        let class1_records = format2.class1_records();
                        for first_gid in coverage.iter() {
                            let Some(left) = char_of.get(&first_gid.to_u32()).copied() else {
                                continue;
                            };
                            let class1 = class_def1.get(first_gid);
                            let Ok(class1_record) = class1_records.get(class1 as usize) else {
                                continue;
                            };
                            for (second_gid, class2) in class_def2.iter() {
                                let Some(right) = char_of.get(&second_gid.to_u32()).copied() else {
                                    continue;
                                };
                                if !decided.insert((first_gid.to_u32(), second_gid.to_u32())) {
                                    continue;
                                }
                                let Ok(class2_record) =
                                    class1_record.class2_records().get(class2 as usize)
                                else {
                                    continue;
                                };
                                let value = class2_record
                                    .value_record1()
                                    .x_advance()
                                    .or_else(|| class2_record.value_record2().x_advance())
                                    .unwrap_or(0);
                                this_lookup.insert((left, right), f64::from(value));
                            }
                        }
                    }
                    // Formats 3 and 4 are newer layouts; shipping faces write 1 and 2.
                    _ => {}
                }
            }
            pairs.extend(this_lookup);
        }
    }

    Ok(pairs
        .into_iter()
        .filter(|(_, value)| *value != 0.0)
        .map(|((left, right), value)| (left, right, value))
        .collect())
}

/// One glyph of a shipping font, read back as an SVG path for tracing or
/// reference. Coordinates are y-down (SVG convention), so the baseline is at
/// `y = 0`, ascenders reach up, and `advance` is in font units.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct ReferenceGlyph {
    pub ch: char,
    /// SVG `d` path data, contours separated by spaces.
    pub path: String,
    /// Advance width, in font units.
    pub advance: f64,
    /// Glyph outline bounds in y-down space: `y_min` is the top.
    pub x_min: f64,
    pub y_min: f64,
    pub x_max: f64,
    pub y_max: f64,
}

/// A word drawn with a shipping font's own outlines, for tracing or as a
/// visual reference beside loveletter's letters.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct ReferenceOutlines {
    pub upm: u16,
    pub ascender: f64,
    pub descender: f64,
    pub cap_height: Option<f64>,
    /// The laid-out glyphs, each positioned by its advance.
    pub glyphs: Vec<ReferenceGlyph>,
    /// Characters the font's `cmap` could not map.
    pub missing: Vec<char>,
    /// Union of every laid-out glyph's bounds, in y-down space.
    pub x_min: f64,
    pub y_min: f64,
    pub x_max: f64,
    pub y_max: f64,
}

/// An outline pen that collects an SVG `d` string in y-down coordinates, and
/// records the bounds that it covered. skrifa draws in y-up font units, and SVG
/// is y-down, so the pen negates each `y` as it arrives. `dx` moves the glyph
/// to its position on the laid-out line.
struct DownPen {
    path: String,
    dx: f32,
    x_min: f32,
    y_min: f32,
    x_max: f32,
    y_max: f32,
    empty: bool,
}

impl DownPen {
    fn new(dx: f32) -> Self {
        DownPen {
            path: String::new(),
            dx,
            x_min: 0.0,
            y_min: 0.0,
            x_max: 0.0,
            y_max: 0.0,
            empty: true,
        }
    }

    fn track(&mut self, x: f32, y: f32) {
        if self.empty {
            self.x_min = x;
            self.x_max = x;
            self.y_min = y;
            self.y_max = y;
            self.empty = false;
        } else {
            self.x_min = self.x_min.min(x);
            self.x_max = self.x_max.max(x);
            self.y_min = self.y_min.min(y);
            self.y_max = self.y_max.max(y);
        }
    }
}

fn num(v: f32) -> String {
    let s = format!("{v:.2}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-0" {
        "0".to_owned()
    } else {
        s.to_owned()
    }
}

impl skrifa::outline::OutlinePen for DownPen {
    fn move_to(&mut self, x: f32, y: f32) {
        let x = x + self.dx;
        self.track(x, -y);
        self.path.push_str(&format!("M{} {} ", num(x), num(-y)));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let x = x + self.dx;
        self.track(x, -y);
        self.path.push_str(&format!("L{} {} ", num(x), num(-y)));
    }
    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        let x = x + self.dx;
        let cx0 = cx0 + self.dx;
        self.track(x, -y);
        self.path.push_str(&format!(
            "Q{} {} {} {} ",
            num(cx0),
            num(-cy0),
            num(x),
            num(-y)
        ));
    }
    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        let x = x + self.dx;
        let cx0 = cx0 + self.dx;
        let cx1 = cx1 + self.dx;
        self.track(x, -y);
        self.path.push_str(&format!(
            "C{} {} {} {} {} {} ",
            num(cx0),
            num(-cy0),
            num(cx1),
            num(-cy1),
            num(x),
            num(-y)
        ));
    }
    fn close(&mut self) {
        self.path.push_str("Z ");
    }
}

/// Draw `text` with a shipping font's own outlines, as y-down SVG paths, so
/// that a person can trace them or hold them beside loveletter's letters. The
/// function reads pure geometry from the TTF and makes no raster, so it runs on
/// every platform.
pub fn reference_outlines(ttf: &[u8], text: &str) -> Result<ReferenceOutlines> {
    use skrifa::MetadataProvider;
    use skrifa::instance::{LocationRef, Size};
    use skrifa::outline::DrawSettings;

    let font = FontRef::new(ttf).map_err(read_error)?;
    let metrics = font.metrics(Size::unscaled(), LocationRef::default());
    let outlines = font.outline_glyphs();
    let charmap = font.charmap();
    let glyph_metrics = font.glyph_metrics(Size::unscaled(), LocationRef::default());

    let mut glyphs = Vec::new();
    let mut missing = Vec::new();
    let mut x = 0.0_f64;
    let mut union: Option<(f64, f64, f64, f64)> = None;

    for ch in text.chars() {
        let Some(gid) = charmap.map(ch) else {
            missing.push(ch);
            continue;
        };
        let Some(glyph) = outlines.get(gid) else {
            missing.push(ch);
            continue;
        };
        let mut pen = DownPen::new(x as f32);
        let settings = DrawSettings::unhinted(Size::unscaled(), LocationRef::default());
        if glyph.draw(settings, &mut pen).is_err() {
            missing.push(ch);
            continue;
        }
        if pen.empty {
            // A space: no outline, only an advance.
            let advance = f64::from(glyph_metrics.advance_width(gid).unwrap_or(0.0));
            x += advance;
            continue;
        }
        let advance = f64::from(glyph_metrics.advance_width(gid).unwrap_or(0.0));
        let bounds = (
            f64::from(pen.x_min),
            f64::from(pen.y_min),
            f64::from(pen.x_max),
            f64::from(pen.y_max),
        );
        union = Some(match union {
            None => bounds,
            Some(u) => (
                u.0.min(bounds.0),
                u.1.min(bounds.1),
                u.2.max(bounds.2),
                u.3.max(bounds.3),
            ),
        });
        glyphs.push(ReferenceGlyph {
            ch,
            path: pen.path.trim_end().to_owned(),
            advance,
            x_min: bounds.0,
            y_min: bounds.1,
            x_max: bounds.2,
            y_max: bounds.3,
        });
        x += advance;
    }

    let (x_min, y_min, x_max, y_max) = union.unwrap_or((0.0, 0.0, x, 0.0));
    Ok(ReferenceOutlines {
        upm: metrics.units_per_em,
        ascender: f64::from(metrics.ascent),
        descender: f64::from(metrics.descent),
        cap_height: metrics.cap_height.map(f64::from),
        glyphs,
        missing,
        x_min,
        y_min,
        x_max,
        y_max,
    })
}

/// A pen that collects a glyph's outline as a kurbo path in font units (y up).
/// The same measurement code that reads loveletter glyphs can then read the
/// glyphs of a shipping font.
#[derive(Default)]
struct KurboPen(kurbo::BezPath);

impl skrifa::outline::OutlinePen for KurboPen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to((f64::from(x), f64::from(y)));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to((f64::from(x), f64::from(y)));
    }
    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        self.0
            .quad_to((f64::from(cx), f64::from(cy)), (f64::from(x), f64::from(y)));
    }
    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.0.curve_to(
            (f64::from(cx0), f64::from(cy0)),
            (f64::from(cx1), f64::from(cy1)),
            (f64::from(x), f64::from(y)),
        );
    }
    fn close(&mut self) {
        self.0.close_path();
    }
}

/// A shipping font read back as a loveletter font of outlines, so that the
/// code that measures our glyphs can measure its glyphs too. The result has:
/// - one glyph per character, named and coded by the character;
/// - metrics from its tables;
/// - kerning from its `kern` feature or legacy `kern` table;
/// - a pen width estimated from its stems, so that the stem filter admits them.
///
/// `chars` picks the characters; `None` takes the Latin letters and digits.
pub fn reference_font(ttf: &[u8], chars: Option<&[char]>) -> Result<Font> {
    use skrifa::MetadataProvider;
    use skrifa::instance::{LocationRef, Size};
    use skrifa::outline::DrawSettings;

    let font = FontRef::from_index(ttf, 0).map_err(read_error)?;
    let metrics = font.metrics(Size::unscaled(), LocationRef::default());
    let outlines = font.outline_glyphs();
    let charmap = font.charmap();
    let glyph_metrics = font.glyph_metrics(Size::unscaled(), LocationRef::default());
    let upm = f64::from(metrics.units_per_em);

    let m = loveletter_font::Metrics {
        upm: metrics.units_per_em,
        ascender: f64::from(metrics.ascent),
        descender: f64::from(metrics.descent),
        x_height: metrics.x_height.map(f64::from).unwrap_or(upm * 0.5),
        cap_height: metrics.cap_height.map(f64::from).unwrap_or(upm * 0.7),
        italic_angle: f64::from(metrics.italic_angle),
    };
    let mut synth = loveletter_font::Font::new("reference", "Regular", m);
    synth.template = String::new();

    let default_chars: Vec<char> = ('A'..='Z').chain('a'..='z').chain('0'..='9').collect();
    let chars = chars.unwrap_or(&default_chars);
    for &ch in chars {
        let Some(gid) = charmap.map(ch) else { continue };
        let Some(glyph) = outlines.get(gid) else {
            continue;
        };
        let mut pen = KurboPen::default();
        let settings = DrawSettings::unhinted(Size::unscaled(), LocationRef::default());
        if glyph.draw(settings, &mut pen).is_err() {
            continue;
        }
        let advance = f64::from(glyph_metrics.advance_width(gid).unwrap_or(0.0));
        let name = if ch == ' ' {
            "space".to_owned()
        } else {
            ch.to_string()
        };
        let mut g = loveletter_font::Glyph::new(name, vec![ch], advance);
        if !pen.0.elements().is_empty() {
            g.outline = vec![loveletter_font::Contour {
                path: loveletter_font::SvgPath::from_bezpath(&pen.0),
            }];
        }
        synth.insert_glyph(g);
    }

    // Add the forms and required ligatures of a joining script, so that its
    // words are set the way that the reference's own engine sets them.
    let draw = |gid: skrifa::GlyphId| -> Option<loveletter_font::Glyph> {
        let glyph = outlines.get(gid)?;
        let mut pen = KurboPen::default();
        let settings = DrawSettings::unhinted(Size::unscaled(), LocationRef::default());
        glyph.draw(settings, &mut pen).ok()?;
        let advance = f64::from(glyph_metrics.advance_width(gid).unwrap_or(0.0));
        let mut g =
            loveletter_font::Glyph::new(format!("gid{}", gid.to_u32()), Vec::new(), advance);
        if !pen.0.elements().is_empty() {
            g.outline = vec![loveletter_font::Contour {
                path: loveletter_font::SvgPath::from_bezpath(&pen.0),
            }];
        }
        Some(g)
    };
    reference_joining::add(ttf, &mut synth, &draw);
    reference_ligatures::add(ttf, &mut synth, &draw);

    // The stem filter keeps runs between half and twice the pen width, so the
    // pen has to be near the font's own stem. Read it off a plain stem letter.
    // Fall back to the fraction of the em that a regular weight uses.
    let stem_of = |ch: char| -> Option<f64> {
        let g = synth.ordered_glyphs().find(|g| g.unicodes.contains(&ch))?;
        let mut path = kurbo::BezPath::new();
        for c in &g.outline {
            path.extend(c.path.to_bezpath().ok()?);
        }
        if path.elements().is_empty() {
            return None;
        }
        let bbox = kurbo::Shape::bounding_box(&path);
        let y = bbox.y0 + bbox.height() * 0.5;
        loveletter_font::measure::ink_runs_at_y(&path, y)
            .iter()
            .map(|(a, b)| b - a)
            .filter(|w| *w > 0.0)
            .reduce(f64::min)
    };
    let pen_width = ['l', 'I', 'i', '1', 'H', 'n']
        .iter()
        .find_map(|c| stem_of(*c))
        .unwrap_or(upm * 0.08);
    synth.style.pen.width = pen_width;

    if let Ok(pairs) = kern_pairs(ttf) {
        for (left, right, value) in pairs {
            if value == 0.0 || !chars.contains(&left) || !chars.contains(&right) {
                continue;
            }
            let (Some(l), Some(r)) = (
                synth.ordered_glyphs().find(|g| g.unicodes.contains(&left)),
                synth.ordered_glyphs().find(|g| g.unicodes.contains(&right)),
            ) else {
                continue;
            };
            let (l, r) = (l.name.clone(), r.name.clone());
            synth.kerning.entry(l).or_default().insert(r, value);
        }
    }
    Ok(synth)
}

/// Measure a shipping font's stems and sidebearings with the same scan lines
/// that loveletter uses on its own glyphs, so that the two sets of numbers can
/// be compared side by side.
pub fn reference_measure(ttf: &[u8]) -> Result<loveletter_font::FontMeasure> {
    loveletter_font::measure_font(&reference_font(ttf, None)?)
}

/// The characters that `font` carries and that the shipping font also maps.
fn shared_chars(font: &Font, ttf: &[u8]) -> Result<Vec<char>> {
    use skrifa::MetadataProvider;
    let reference = FontRef::from_index(ttf, 0).map_err(read_error)?;
    let charmap = reference.charmap();
    Ok(font
        .ordered_glyphs()
        .flat_map(|g| g.unicodes.iter().copied())
        .filter(|c| charmap.map(*c).is_some())
        .collect())
}

/// The distance from `font` to the shipping font at `reference`, measured
/// over the characters both have.
pub fn distance_to(
    font: &Font,
    reference: &Path,
    weights: &loveletter_font::Weights,
    size: loveletter_font::OpticalSize,
) -> Result<loveletter_font::Distance> {
    let bytes = std::fs::read(reference).map_err(|e| {
        Error::new(
            ErrorCode::Io,
            format!("cannot read {}: {e}", reference.display()),
        )
        .with_hint("Name a built font file (.ttf, .otf or .ttc) to compare against.")
    })?;
    let chars = shared_chars(font, &bytes)?;
    let theirs = reference_font(&bytes, Some(&chars))?;
    loveletter_font::distance(font, &theirs, weights, size)
}

/// The score, which combines these parts:
/// - lints and review;
/// - the shaping proofs that the font's descriptors promise, run on a fresh
///   build of `source`;
/// - coverage of the target's scripts;
/// - the distance, when the target or `against` names a reference.
///
/// It gives one verdict, the same on every surface.
pub fn score(
    font: &Font,
    source: &Path,
    against: Option<&Path>,
    weights: Option<&loveletter_font::Weights>,
) -> Result<loveletter_font::Score> {
    let mut target = loveletter_font::effective_target(font);
    if let Some(path) = against {
        target.reference = Some(path.display().to_string());
    }
    let proofs = loveletter_font::score::proofs(font);
    let shaped: Vec<Vec<String>> = if proofs.is_empty() {
        Vec::new()
    } else {
        let dir = tempfile::Builder::new()
            .prefix("loveletter-score")
            .tempdir()?;
        let out = dir.path().join("score.ttf");
        compile(source, &out)?;
        let bytes = std::fs::read(&out)?;
        proofs
            .iter()
            .map(|p| {
                Ok(shape(&bytes, &p.text)?
                    .into_iter()
                    .map(|g| g.glyph)
                    .collect())
            })
            .collect::<Result<Vec<_>>>()?
    };
    let shaping = loveletter_font::score::judge(&proofs, &shaped);
    let rhythm = specimen_rhythm(font)?;
    let reference = against
        .map(Path::to_path_buf)
        .or_else(|| target.reference.as_ref().map(PathBuf::from));
    let distance = match reference {
        Some(path) => Some(distance_to(
            font,
            &path,
            weights.unwrap_or(&target.weights),
            loveletter_font::OpticalSize::from_brief(&font.brief),
        )?),
        None => None,
    };
    // The whole-font review stays the same until the font changes. Its result
    // is stored beside the font, so a repeat score skips it (see `score_cache`).
    let reviews = score_cache::review(font, source)?;
    loveletter_font::score::assemble(font, &target, reviews, shaping, rhythm, distance)
}

/// The specimen word as a reader sees it. The word is set with the font, drawn
/// at 256 pixels and read back with `rhythm_of`. The summary then names the
/// letter that stands out most in the least even part.
fn specimen_rhythm(font: &Font) -> Result<Option<loveletter_font::RhythmSummary>> {
    use loveletter_render::{RasterOptions, SceneOptions, rasterize, rhythm_of, text_scene};
    let Some(text) = loveletter_font::score::specimen_text(font) else {
        return Ok(None);
    };
    let layout = loveletter_font::layout_text(font, &text);
    let scene = text_scene(font, &layout, &SceneOptions::SHAPE)?;
    let opts = RasterOptions {
        height: 256,
        margin: 0.05,
        background: true,
    };
    let pixmap = rasterize(&scene, &opts)?;
    let r = rhythm_of(font, &layout, &pixmap, &opts);
    let round = |v: f64| (v * 1000.0).round() / 1000.0;
    // The letter to name comes from the least even part.
    let parts = [
        ("gap", r.spacing.evenness, r.spacing.mean),
        ("ink", r.colour.evenness, r.colour.mean),
        ("counter", r.counters.evenness, r.counters.mean),
    ];
    let (part, _, mean) = parts
        .iter()
        .copied()
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap_or(parts[0]);
    let outlier = r
        .glyphs
        .iter()
        .filter_map(|g| {
            let value = match part {
                "gap" => g.gap_after?,
                "ink" => g.ink,
                _ => (g.counter > 0.0).then_some(g.counter)?,
            };
            Some((g, value))
        })
        .max_by(|a, b| (a.1 - mean).abs().total_cmp(&(b.1 - mean).abs()))
        .map(|(g, value)| loveletter_font::RhythmOutlier {
            glyph: g.glyph.clone().unwrap_or_default(),
            ch: g.ch,
            part: part.to_owned(),
            value: round(value),
            mean: round(mean),
        });
    Ok(Some(loveletter_font::RhythmSummary {
        text,
        rhythm: round(r.rhythm),
        colour: round(r.colour.evenness),
        spacing: round(r.spacing.evenness),
        counters: round(r.counters.evenness),
        outlier,
    }))
}

/// What the built font is missing compared with the source.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize)]
pub struct Verification {
    pub glyph_count: u16,
    /// Source glyph names absent from the built font's `post` table.
    pub missing_glyphs: Vec<String>,
    /// Source code points the built font's `cmap` does not map, as `U+XXXX`.
    pub missing_codepoints: Vec<String>,
}

impl Verification {
    pub fn is_complete(&self) -> bool {
        self.missing_glyphs.is_empty() && self.missing_codepoints.is_empty()
    }
}

/// Compile `source` (a `.designspace` or `.ufo`) and write the TrueType font to `out`.
/// A style of a loveletter font that was compiled before, from the same
/// files and by this build, is not compiled again: its kept bytes are
/// written to `out` (see [`kept_build`]).
pub fn compile(source: &Path, out: &Path) -> Result<BuiltFont> {
    let kept = kept_build::Kept::of(source);
    let before = kept.as_ref().and_then(kept_build::Kept::stamp_now);
    if let (Some(kept), Some(stamp)) = (&kept, &before)
        && let Some(bytes) = kept.read(stamp)
    {
        write_built(out, &bytes)?;
        let mut built = describe(out, &bytes)?;
        built.reused = true;
        return Ok(built);
    }
    let bytes = loveletter_font::timing::timed("compile: the font", || compile_bytes(source))?;
    // The compile is kept only when no file of the style moved while it
    // ran: the bytes then belong to the stamp. The compile itself refreshes
    // a stale features file once; the next compile is the one that is kept.
    if let (Some(kept), Some(stamp)) = (&kept, &before)
        && kept.stamp_now().as_ref() == Some(stamp)
    {
        kept.keep(stamp, &bytes);
    }
    write_built(out, &bytes)?;
    describe(out, &bytes)
}

/// The compiled bytes of `source`.
fn compile_bytes(source: &Path) -> Result<Vec<u8>> {
    // Use the feature code that this version of loveletter writes, even in a
    // font that an older version saved. A stale stored file is refreshed with
    // that code (see `current_features`).
    let current = current_features::current(source)?;
    let source = current
        .copy
        .as_ref()
        .map_or(source, |(_, copy)| copy.as_path());
    let input = Input::new(source).map_err(fontc_error)?;
    let ir_source = input.create_source().map_err(fontc_error)?;
    let options = Options {
        flags: Flags::default(),
        // The built font keeps the source's glyph names, except those that
        // PostScript refuses: the UFO's `public.postscriptNames` names those
        // by their code point (`loveletter_font::production_names`), and
        // every reader of the built names maps through `BuiltNames`.
        flags_to_disable: DisableFlags::default(),
        skip_features: false,
        compile_debg: false,
        output_file: None,
        debug_dir: None,
    };
    let bytes = generate_font(ir_source, options).map_err(fontc_error)?;
    // Every script entry that the feature code declares reaches every feature,
    // and no other entry is left that could hide one (see `language_systems`).
    let bytes = language_systems::complete(&bytes, &language_systems::declared_by(source)?)?;
    // An exit attaches only to an entry at its own level, so letters set
    // without `calt` stay on the baseline. Every anchor of a joined font sits
    // on the height of its level, so an exit a few units off still joins
    // (see `cursive_by_height`).
    let bytes = cursive_by_height::split(&bytes, current.bands.as_ref())?;
    // Every font tells a rasteriser how to draw it. A hinted build replaces
    // this ramp with its own (see `hinting`).
    hinting::with_gasp(&bytes)
}

/// Write a compiled font to `out`, making its folder when it is missing.
fn write_built(out: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(dir) = out.parent()
        && !dir.as_os_str().is_empty()
    {
        std::fs::create_dir_all(dir).map_err(|e| {
            Error::new(
                ErrorCode::Io,
                format!("cannot create {}: {e}", dir.display()),
            )
        })?;
    }
    std::fs::write(out, bytes).map_err(|e| {
        Error::new(
            ErrorCode::Io,
            format!("cannot write {}: {e}", out.display()),
        )
    })
}

fn describe(out: &Path, bytes: &[u8]) -> Result<BuiltFont> {
    let built = FontRef::new(bytes).map_err(read_error)?;
    let glyph_count = built.maxp().map_err(read_error)?.num_glyphs();
    let axes = built
        .fvar()
        .ok()
        .and_then(|f| f.axes().ok().map(|a| a.len()))
        .unwrap_or(0);
    Ok(BuiltFont {
        path: out.to_path_buf(),
        bytes: bytes.len() as u64,
        glyph_count,
        axes: u16::try_from(axes).unwrap_or(u16::MAX),
        reused: false,
    })
}

/// Build a variable font from the font's masters. The steps are:
/// - each master is drawn from the shared skeletons with its own style;
/// - every contour is resampled to one structure;
/// - the sources are written under `work_dir`;
/// - fontc compiles them.
///
/// Glyphs whose masters cannot interpolate cause an error that names each
/// one. A font with colour layers keeps them: every source carries the layer
/// glyphs, so the built variable font carries COLR too.
pub fn compile_variable(font: &Font, work_dir: &Path, out: &Path) -> Result<BuiltFont> {
    if font.masters.is_empty() {
        return Err(Error::new(
            ErrorCode::Validation,
            "the font has no masters besides its own style",
        )
        .with_hint("Run `font set-axes` and `font set-master` first, or build a static font."));
    }
    // Draw every source with separate contours for each stroke, so that a
    // master where strokes touch keeps the contour structure of the default.
    let mut drawn: Vec<Font> = loveletter_font::variable_sources(font)?;
    // A colour glyph's layers are content, not style: the same shape at every
    // weight. Every source gets the layer glyphs before the contours are
    // matched, so the masters interpolate between identical shapes and the
    // built font can carry COLR.
    let mut color_layers: Option<ColorLayers> = None;
    for source in &mut drawn {
        let added = add_layer_glyphs(source);
        if !added.colored.is_empty() {
            color_layers = Some(added);
        }
    }
    let problems = loveletter_font::match_structures(&mut drawn)?;
    if !problems.is_empty() {
        let names: Vec<String> = problems
            .iter()
            .map(|p| format!("{} in {}: {}", p.glyph, p.master, p.reason))
            .collect();
        return Err(Error::new(
            ErrorCode::Validation,
            format!("{} glyphs cannot interpolate between the masters", problems.len()),
        )
        .with_detail("incompatible", serde_json::to_value(&problems).unwrap_or_default())
        .with_hint(format!(
            "Give those glyphs a shape that keeps its contours at every weight, or lighten the master: {}",
            names.join("; ")
        )));
    }
    let mut sources = Vec::with_capacity(drawn.len());
    let default_location = font.default_location();
    let mut drawn = drawn.into_iter();
    if let Some(default) = drawn.next() {
        sources.push((font.info.style_name.clone(), default, default_location));
    }
    for (master, drawn) in font.masters.iter().zip(drawn) {
        sources.push((master.name.clone(), drawn, master.location.clone()));
    }
    let designspace = loveletter_format::write_variable_sources(work_dir, &sources)?;
    compile(&designspace, out)?;
    overlaps::flag_overlaps(out)?;
    let bytes = std::fs::read(out)
        .map_err(|e| Error::new(ErrorCode::Io, format!("cannot read {}: {e}", out.display())))?;
    let built = describe(out, &bytes)?;
    match color_layers {
        Some(layers) => write_color_tables(out, &layers, &built_names::BuiltNames::of(font)),
        None => Ok(built),
    }
}

/// One layer of a colour glyph before it is written out. It holds the glyph
/// that draws the layer, the palette entry that the layer paints, and how far
/// it fades. It also holds its gradient, if any, with the far colour as
/// another palette entry.
struct SourceLayer {
    glyph: String,
    palette: usize,
    alpha: f64,
    gradient: Option<SourceGradient>,
}

struct SourceGradient {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    palette: usize,
}

/// A colour glyph of the source, before it is written out: its name and its
/// layers in painting order.
struct SourceColorGlyph {
    name: String,
    layers: Vec<SourceLayer>,
}

/// The colours that a font's layers need: the palette, and every colour glyph
/// with its layers, ready to become COLR v0 records and CPAL entries.
struct ColorLayers {
    colored: Vec<SourceColorGlyph>,
    palette: Vec<Color>,
}

/// Give `drawn` one extra monochrome glyph per colour layer, and report the
/// colour records that they describe. Each layer becomes the baked glyph
/// `<name>.<i>`, whose outline is the shape that COLR paints in that layer's
/// colour. The static and the variable build both call this function, so a
/// set of layers is the same whether the font varies or not.
fn add_layer_glyphs(drawn: &mut Font) -> ColorLayers {
    // Read the layers out first, because the glyphs that they become go into
    // the same font that they came from.
    let sources: Vec<(String, f64, Vec<ColorLayer>)> = drawn
        .ordered_glyphs()
        .filter(|g| !g.layers.is_empty())
        .map(|g| (g.name.clone(), g.advance, g.layers.clone()))
        .collect();
    let mut colored: Vec<SourceColorGlyph> = Vec::new();
    let mut palette: Vec<Color> = Vec::new();
    let mut entry = |color: Color| -> usize {
        palette.iter().position(|c| c == &color).unwrap_or_else(|| {
            palette.push(color);
            palette.len() - 1
        })
    };
    for (name, advance, layers) in sources {
        let mut entries = Vec::new();
        for (i, layer) in layers.iter().enumerate() {
            let pi = entry(layer.color);
            let gradient = layer.gradient.map(|g| SourceGradient {
                x0: g.x0,
                y0: g.y0,
                x1: g.x1,
                y1: g.y1,
                palette: entry(g.color),
            });
            let layer_name = format!("{name}.{i}");
            let mut glyph = Glyph::new(layer_name.clone(), Vec::new(), advance);
            glyph.outline = layer.outline.clone();
            glyph.baked = true;
            glyph.status = GlyphStatus::Designed;
            drawn.insert_glyph(glyph);
            entries.push(SourceLayer {
                glyph: layer_name,
                palette: pi,
                alpha: layer.alpha,
                gradient,
            });
        }
        colored.push(SourceColorGlyph {
            name,
            layers: entries,
        });
    }
    ColorLayers { colored, palette }
}

/// Build a colour font: compile the monochrome base (with one extra glyph
/// per colour layer), then add COLR and CPAL tables so each layer paints its
/// shape in its colour, flat or as a gradient.
pub fn compile_color(font: &Font, out: &Path) -> Result<BuiltFont> {
    let mut drawn = font.clone();
    let layers = add_layer_glyphs(&mut drawn);
    if layers.colored.is_empty() {
        return Err(Error::new(
            ErrorCode::Validation,
            "the font has no colour layers",
        ));
    }

    // Compile the base with the layer glyphs in place.
    let tmp = std::env::temp_dir().join(format!("loveletter-color-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let store = loveletter_format::UfoStore::create(&tmp, &drawn)?;
    let source = store.build_path().to_path_buf();
    compile(&source, out)?;
    write_color_tables(out, &layers, &built_names::BuiltNames::of(font))
}

/// Add COLR and CPAL tables to the font already compiled at `out`, so that a
/// reader paints every layer glyph's shape in its palette colour. The table is
/// COLR version 1 with both sets of records:
/// - the v0 base and layer records paint every layer flat (in a gradient's
///   start colour), for a reader that knows only v0;
/// - the v1 paint list carries each layer's alpha and gradient.
///
/// The colour glyphs themselves stay as the monochrome fallback that a reader
/// without COLR shows.
fn write_color_tables(
    out: &Path,
    layers: &ColorLayers,
    names: &built_names::BuiltNames,
) -> Result<BuiltFont> {
    use write_fonts::tables::colr::{
        BaseGlyphList, BaseGlyphPaint, ColorLine, ColorStop, Extend, LayerList, Paint,
    };
    use write_fonts::types::{F2Dot14, FWord};
    // Map source names back to glyph ids, then write COLR + CPAL over the
    // monochrome tables.
    let bytes = std::fs::read(out)
        .map_err(|e| Error::new(ErrorCode::Io, format!("cannot read {}: {e}", out.display())))?;
    let fontref = FontRef::new(&bytes).map_err(read_error)?;
    let post = fontref.post().map_err(read_error)?;
    let num_glyphs = fontref.maxp().map_err(read_error)?.num_glyphs();
    let mut gid_of = std::collections::BTreeMap::new();
    for gid in 0..num_glyphs {
        if let Some(name) = post.glyph_name(GlyphId16::new(gid)) {
            gid_of.insert(name.to_string(), gid);
        }
    }
    let gid = |name: &str| -> Result<u16> {
        gid_of
            .get(name)
            .copied()
            .ok_or_else(|| Error::new(ErrorCode::Internal, format!("no glyph id for `{name}`")))
    };

    // A reader finds a base glyph record by binary search, so the records go
    // in glyph id order, whatever order the font holds its glyphs in.
    let mut ordered: Vec<(u16, &SourceColorGlyph)> = Vec::with_capacity(layers.colored.len());
    for source in &layers.colored {
        ordered.push((gid(names.built(&source.name))?, source));
    }
    ordered.sort_by_key(|(id, _)| *id);

    let fword =
        |v: f64| FWord::new(v.round().clamp(f64::from(i16::MIN), f64::from(i16::MAX)) as i16);
    let alpha = |a: f64| F2Dot14::from_f32(a.clamp(0.0, 1.0) as f32);
    let mut base_records = Vec::new();
    let mut layer_records = Vec::new();
    let mut base_paints = Vec::new();
    let mut layer_paints: Vec<Paint> = Vec::new();
    for (_, source) in &ordered {
        let first = layer_records.len() as u16;
        let base_gid = GlyphId16::new(gid(&source.name)?);
        base_records.push(write_fonts::tables::colr::BaseGlyph::new(
            base_gid,
            first,
            source.layers.len() as u16,
        ));
        let first_paint = layer_paints.len() as u32;
        for layer in &source.layers {
            let layer_gid = GlyphId16::new(gid(&layer.glyph)?);
            layer_records.push(write_fonts::tables::colr::Layer::new(
                layer_gid,
                layer.palette as u16,
            ));
            let fill = match &layer.gradient {
                None => Paint::solid(layer.palette as u16, alpha(layer.alpha)),
                Some(g) => {
                    // Two stops on one colour line, extended past both ends.
                    // The third point sets the stripes perpendicular to the
                    // direction of the gradient.
                    let line = ColorLine::new(
                        Extend::Pad,
                        2,
                        vec![
                            ColorStop::new(
                                F2Dot14::from_f32(0.0),
                                layer.palette as u16,
                                alpha(layer.alpha),
                            ),
                            ColorStop::new(
                                F2Dot14::from_f32(1.0),
                                g.palette as u16,
                                alpha(layer.alpha),
                            ),
                        ],
                    );
                    Paint::linear_gradient(
                        line,
                        fword(g.x0),
                        fword(g.y0),
                        fword(g.x1),
                        fword(g.y1),
                        fword(g.x0 - (g.y1 - g.y0)),
                        fword(g.y0 + (g.x1 - g.x0)),
                    )
                }
            };
            layer_paints.push(Paint::glyph(fill, layer_gid));
        }
        let count = u8::try_from(source.layers.len()).map_err(|_| {
            Error::new(
                ErrorCode::Validation,
                format!(
                    "`{}` has {} colour layers; COLR paints at most 255 in one glyph",
                    source.name,
                    source.layers.len()
                ),
            )
        })?;
        base_paints.push(BaseGlyphPaint::new(
            base_gid,
            Paint::colr_layers(count, first_paint),
        ));
    }
    let num_base_records = base_records.len() as u16;
    let num_layer_records = layer_records.len() as u16;
    let mut colr = write_fonts::tables::colr::Colr::new(
        num_base_records,
        Some(base_records),
        Some(layer_records),
        num_layer_records,
    );
    colr.base_glyph_list = Some(BaseGlyphList::new(base_paints.len() as u32, base_paints)).into();
    colr.layer_list = Some(LayerList::new(layer_paints.len() as u32, layer_paints)).into();
    let records: Vec<write_fonts::tables::cpal::ColorRecord> = layers
        .palette
        .iter()
        .map(|c| write_fonts::tables::cpal::ColorRecord::new(c.b, c.g, c.r, c.a))
        .collect();
    let cpal = write_fonts::tables::cpal::Cpal::new(
        records.len() as u16,
        1,
        records.len() as u16,
        Some(records),
        vec![0],
    );

    let new_bytes = write_fonts::FontBuilder::new()
        .add_table(&colr)
        .map_err(|e| Error::new(ErrorCode::Internal, format!("could not write COLR: {e}")))?
        .add_table(&cpal)
        .map_err(|e| Error::new(ErrorCode::Internal, format!("could not write CPAL: {e}")))?
        .copy_missing_tables(fontref)
        .build();
    std::fs::write(out, &new_bytes).map_err(|e| {
        Error::new(
            ErrorCode::Io,
            format!("cannot write {}: {e}", out.display()),
        )
    })?;
    describe(out, &new_bytes)
}

/// One painted layer of a colour glyph: the glyph whose outline draws it,
/// the palette colour that it is painted in, and its alpha. It also holds its
/// gradient, if the font paints one.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct ColoredLayer {
    pub glyph: String,
    pub color: Color,
    pub alpha: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gradient: Option<BuiltGradient>,
}

/// A linear gradient as the built font stores it. `color` is the colour of the
/// far end, and the layer's colour is the colour of the near end. Both ends are
/// in font units.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
pub struct BuiltGradient {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
    pub color: Color,
}

/// A glyph of a built colour font and the colours of its layers, in the order
/// in which they are painted.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct ColoredGlyph {
    pub glyph: String,
    pub layers: Vec<ColoredLayer>,
}

/// The colour a built font carries: its palette, and every colour glyph with
/// its layers. Empty for a monochrome font.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize)]
pub struct BuiltColor {
    pub palette: Vec<Color>,
    pub glyphs: Vec<ColoredGlyph>,
}

impl BuiltColor {
    /// Whether the font paints any colour at all.
    pub fn is_empty(&self) -> bool {
        self.glyphs.is_empty()
    }
}

/// Read a built font's COLR and CPAL tables back, in the font's own glyph
/// names: the palette, and what each colour glyph paints where. This reading
/// of the built file proves that a build carried the colours that it was
/// asked for. The function reads a version 1 paint list when the font has one,
/// since a reader that can show colour paints that list. Otherwise it reads the
/// v0 records.
pub fn read_color(ttf: &[u8]) -> Result<BuiltColor> {
    let font = FontRef::new(ttf).map_err(read_error)?;
    let Ok(colr) = font.colr() else {
        return Ok(BuiltColor::default());
    };
    let palette = font.cpal().map(|c| palette_of(&c)).unwrap_or_default();
    let post = font.post().ok();
    let name_of = |gid: GlyphId16| -> String {
        post.as_ref()
            .and_then(|p| p.glyph_name(gid))
            .map(str::to_owned)
            .unwrap_or_else(|| format!("glyph{}", gid.to_u32()))
    };
    if let (Some(bases), Some(layer_list)) = (colr.base_glyph_list(), colr.layer_list()) {
        let bases = bases.map_err(read_error)?;
        let layer_list = layer_list.map_err(read_error)?;
        let mut glyphs = Vec::new();
        for record in bases.base_glyph_paint_records() {
            let name = name_of(record.glyph_id());
            let (first, count) = match record.paint(bases.offset_data()).map_err(read_error)? {
                read_fonts::tables::colr::Paint::ColrLayers(p) => {
                    (p.first_layer_index() as usize, usize::from(p.num_layers()))
                }
                other => {
                    return Err(Error::new(
                        ErrorCode::Format,
                        format!(
                            "`{name}` paints with a {} at its root, which loveletter does not read; it writes a layer list",
                            paint_name(&other)
                        ),
                    ));
                }
            };
            let mut layers = Vec::with_capacity(count);
            for index in first..first + count {
                let paint = layer_list.paints().get(index).map_err(read_error)?;
                layers.push(read_layer_paint(&name, &paint, &palette, &name_of)?);
            }
            glyphs.push(ColoredGlyph {
                glyph: name,
                layers,
            });
        }
        return Ok(BuiltColor { palette, glyphs });
    }
    let Some(records) = colr.base_glyph_records() else {
        return Ok(BuiltColor {
            palette,
            glyphs: Vec::new(),
        });
    };
    let records = records.map_err(read_error)?;

    let mut glyphs = Vec::with_capacity(records.len());
    for record in records.iter() {
        let gid = record.glyph_id();
        let first = usize::from(record.first_layer_index());
        let mut layers = Vec::with_capacity(usize::from(record.num_layers()));
        for index in first..first + usize::from(record.num_layers()) {
            let (layer_gid, palette_index) = colr.v0_layer(index).ok_or_else(|| {
                Error::new(
                    ErrorCode::Format,
                    format!("the colour font names layer {index}, which its COLR table lacks"),
                )
            })?;
            let color = *palette.get(usize::from(palette_index)).ok_or_else(|| {
                Error::new(
                    ErrorCode::Format,
                    format!(
                        "layer {index} of `{}` paints palette entry {palette_index}, which the font's palette does not have",
                        name_of(gid)
                    ),
                )
            })?;
            layers.push(ColoredLayer {
                glyph: name_of(layer_gid),
                color,
                alpha: 1.0,
                gradient: None,
            });
        }
        glyphs.push(ColoredGlyph {
            glyph: name_of(gid),
            layers,
        });
    }
    Ok(BuiltColor { palette, glyphs })
}

/// One COLR v1 layer as loveletter writes it: a glyph filled with a solid
/// colour or a two-stop linear gradient. The error names anything else,
/// because this reader exists to check loveletter's own builds.
fn read_layer_paint(
    base: &str,
    paint: &read_fonts::tables::colr::Paint,
    palette: &[Color],
    name_of: &dyn Fn(GlyphId16) -> String,
) -> Result<ColoredLayer> {
    use read_fonts::tables::colr::Paint;
    let unread = |what: String| {
        Error::new(
            ErrorCode::Format,
            format!("a layer of `{base}` paints with a {what}, which loveletter does not read"),
        )
    };
    let Paint::Glyph(glyph) = paint else {
        return Err(unread(paint_name(paint)));
    };
    let entry = |index: u16| -> Result<Color> {
        palette.get(usize::from(index)).copied().ok_or_else(|| {
            Error::new(
                ErrorCode::Format,
                format!(
                    "a layer of `{base}` paints palette entry {index}, which the font's palette does not have"
                ),
            )
        })
    };
    let fill = glyph.paint().map_err(read_error)?;
    let (color, alpha, gradient) = match &fill {
        Paint::Solid(solid) => (
            entry(solid.palette_index())?,
            f64::from(solid.alpha().to_f32()),
            None,
        ),
        Paint::LinearGradient(linear) => {
            let line = linear.color_line().map_err(read_error)?;
            let stops = line.color_stops();
            let (Some(first), Some(last)) = (stops.first(), stops.last()) else {
                return Err(unread("gradient with no colour stops".into()));
            };
            (
                entry(first.palette_index())?,
                f64::from(first.alpha().to_f32()),
                Some(BuiltGradient {
                    x0: f64::from(linear.x0().to_i16()),
                    y0: f64::from(linear.y0().to_i16()),
                    x1: f64::from(linear.x1().to_i16()),
                    y1: f64::from(linear.y1().to_i16()),
                    color: entry(last.palette_index())?,
                }),
            )
        }
        other => return Err(unread(paint_name(other))),
    };
    Ok(ColoredLayer {
        glyph: name_of(glyph.glyph_id()),
        color,
        alpha,
        gradient,
    })
}

/// The kind of a paint, in the spec's words, for an error.
fn paint_name(paint: &read_fonts::tables::colr::Paint) -> String {
    use read_fonts::tables::colr::Paint;
    match paint {
        Paint::ColrLayers(_) => "layer list",
        Paint::Solid(_) | Paint::VarSolid(_) => "solid colour",
        Paint::LinearGradient(_) | Paint::VarLinearGradient(_) => "linear gradient",
        Paint::RadialGradient(_) | Paint::VarRadialGradient(_) => "radial gradient",
        Paint::SweepGradient(_) | Paint::VarSweepGradient(_) => "sweep gradient",
        Paint::Glyph(_) => "glyph",
        Paint::ColrGlyph(_) => "colour glyph reference",
        Paint::Composite(_) => "composite",
        _ => "transform",
    }
    .to_owned()
}

/// The first palette of a CPAL table, in colour order.
fn palette_of(cpal: &read_fonts::tables::cpal::Cpal) -> Vec<Color> {
    let Some(Ok(records)) = cpal.color_records_array() else {
        return Vec::new();
    };
    let start = cpal
        .color_record_indices()
        .first()
        .map(|i| usize::from(i.get()))
        .unwrap_or(0);
    records
        .iter()
        .skip(start)
        .take(usize::from(cpal.num_palette_entries()))
        .map(|r| Color {
            r: r.red(),
            g: r.green(),
            b: r.blue(),
            a: r.alpha(),
        })
        .collect()
}

/// Read the built font back and compare it with `font`.
pub fn verify(font: &Font, ttf: &[u8]) -> Result<Verification> {
    let built = FontRef::new(ttf).map_err(read_error)?;
    let glyph_count = built.maxp().map_err(read_error)?.num_glyphs();
    let post = built.post().map_err(read_error)?;
    let names: std::collections::BTreeSet<&str> = (0..post.num_names())
        .filter_map(|i| u16::try_from(i).ok())
        .filter_map(|i| post.glyph_name(GlyphId16::new(i)))
        .collect();
    let cmap = built.cmap().map_err(read_error)?;
    // A glyph whose name PostScript refuses is built under another name.
    let built_names = built_names::BuiltNames::of(font);
    let mut missing_glyphs = Vec::new();
    let mut missing_codepoints = Vec::new();
    for glyph in font.ordered_glyphs() {
        if !names.contains(built_names.built(&glyph.name)) {
            missing_glyphs.push(glyph.name.clone());
        }
        for c in &glyph.unicodes {
            if cmap.map_codepoint(*c as u32).is_none() {
                missing_codepoints.push(format!("U+{:04X}", *c as u32));
            }
        }
    }
    Ok(Verification {
        glyph_count,
        missing_glyphs,
        missing_codepoints,
    })
}

fn fontc_error(e: fontc::Error) -> Error {
    Error::new(ErrorCode::Format, format!("the font did not compile: {e}"))
        .with_hint("Run `check` and fix what it reports, then build again.")
}

fn read_error(e: read_fonts::ReadError) -> Error {
    Error::new(
        ErrorCode::Format,
        format!("the built font could not be read back: {e}"),
    )
}

/// One glyph as the shaper placed it, in font units.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct ShapedGlyph {
    /// Glyph name from the built font's `post` table, or `gid<N>` when it has none.
    pub glyph: String,
    pub id: u32,
    /// Index of the first character of the text this glyph comes from.
    pub cluster: u32,
    pub x_advance: i32,
    /// How far the glyph advances down a column, in a vertical run; zero
    /// on a line.
    #[serde(skip_serializing_if = "is_zero")]
    pub y_advance: i32,
    pub x_offset: i32,
    pub y_offset: i32,
}

fn is_zero(v: &i32) -> bool {
    *v == 0
}

/// Shape `text` with the built font the way a text engine would: kerning,
/// ligatures and marks from the font's own tables.
pub fn shape(ttf: &[u8], text: &str) -> Result<Vec<ShapedGlyph>> {
    shape_with(ttf, text, &[], None)
}

/// [`shape`] with these OpenType features switched on over the whole line
/// (`ss01`, `swsh`, `init`…), as an app does when a person turns them on.
/// The text is also tagged with an OpenType `language` (`BGR`, `TRK`), so that
/// the forms of that language (`locl`) apply.
pub fn shape_with(
    ttf: &[u8],
    text: &str,
    features: &[&str],
    language: Option<&str>,
) -> Result<Vec<ShapedGlyph>> {
    shape_in(ttf, text, features, language, false)
}

/// [`shape_with`] down a column. The run is set top to bottom, as a text
/// engine sets vertical text, so the font's `vert` forms and its vertical
/// advances (`vmtx`) apply. Each glyph's `y_advance` gives how far down the
/// next glyph sits.
pub fn shape_vertical(
    ttf: &[u8],
    text: &str,
    features: &[&str],
    language: Option<&str>,
) -> Result<Vec<ShapedGlyph>> {
    shape_in(ttf, text, features, language, true)
}

fn shape_in(
    ttf: &[u8],
    text: &str,
    features: &[&str],
    language: Option<&str>,
    vertical: bool,
) -> Result<Vec<ShapedGlyph>> {
    shape_many_in(ttf, &[text], features, language, vertical)?
        .pop()
        .ok_or_else(|| Error::new(ErrorCode::Internal, "the shaper set no line"))
}

/// [`shape`] for many texts (every item of a proof). The function reads the
/// font and builds the shaper once for all of them.
pub fn shape_many(ttf: &[u8], texts: &[&str]) -> Result<Vec<Vec<ShapedGlyph>>> {
    shape_many_in(ttf, texts, &[], None, false)
}

fn shape_many_in(
    ttf: &[u8],
    texts: &[&str],
    features: &[&str],
    language: Option<&str>,
    vertical: bool,
) -> Result<Vec<Vec<ShapedGlyph>>> {
    let features: Vec<harfrust::Feature> = features
        .iter()
        .filter_map(|tag| {
            let bytes: [u8; 4] = tag.as_bytes().try_into().ok()?;
            Some(harfrust::Feature::new(harfrust::Tag::new(&bytes), 1, ..))
        })
        .collect();
    // The first face of a collection (.ttc), or the font itself.
    let font = harfrust::Font::new(ttf.to_vec(), 0).ok_or_else(|| {
        Error::new(
            ErrorCode::Format,
            "the built font cannot be read for shaping",
        )
    })?;
    let names = FontRef::from_index(ttf, 0).map_err(read_error)?;
    let post = names.post().ok();
    let shaper = harfrust::ShaperFont::new(&font);
    let language = language
        .and_then(bcp47_of)
        .and_then(|l| l.parse::<harfrust::Language>().ok());
    // A mark, by the built font's own glyph classes, so that the runs of a
    // line split as the engine splits them (a mark stays with its letter).
    let cmap = names.cmap().ok();
    let classes = names
        .gdef()
        .ok()
        .and_then(|gdef| gdef.glyph_class_def())
        .and_then(|classes| classes.ok());
    let is_mark = |ch: char| -> bool {
        let (Some(cmap), Some(classes)) = (&cmap, &classes) else {
            return false;
        };
        cmap.map_codepoint(ch)
            .and_then(|gid| u16::try_from(gid.to_u32()).ok())
            .is_some_and(|gid| classes.get(GlyphId16::new(gid)) == 3)
    };
    // One buffer, shaped in `direction`, with each glyph's cluster counted
    // from the start of the whole line (`from`).
    let shape_run = |text: &str, from: usize, direction: harfrust::Direction| -> Vec<ShapedGlyph> {
        let mut buffer = harfrust::Buffer::new();
        buffer.push_str(text);
        if language.is_some() {
            buffer.set_language(language.clone());
        }
        buffer.guess_segment_properties();
        buffer.set_direction(direction);
        if harfrust::shape(
            &shaper,
            &mut buffer,
            harfrust::ShapeOptions::new().features(&features),
        )
        .is_err()
        {
            return Vec::new();
        }
        buffer
            .glyph_infos()
            .iter()
            .zip(buffer.glyph_positions())
            .map(|(info, pos)| {
                let name = post
                    .as_ref()
                    .and_then(|p| u16::try_from(info.glyph_id).ok().map(|id| (p, id)))
                    .and_then(|(p, id)| p.glyph_name(GlyphId16::new(id)).map(str::to_owned))
                    .unwrap_or_else(|| format!("gid{}", info.glyph_id));
                ShapedGlyph {
                    glyph: name,
                    id: info.glyph_id,
                    cluster: info.cluster + u32::try_from(from).unwrap_or(u32::MAX),
                    x_advance: pos.x_advance,
                    y_advance: pos.y_advance,
                    x_offset: pos.x_offset,
                    y_offset: pos.y_offset,
                }
            })
            .collect()
    };
    texts
        .iter()
        .map(|text| {
            if vertical {
                return Ok(shape_run(text, 0, harfrust::Direction::TopToBottom));
            }
            // A line is shaped run by run, each run in its own direction, and
            // the runs stand side by side in the order that a text engine
            // draws them: this is what the bidirectional algorithm does in
            // every engine before it shapes (see `reading_direction`).
            let chars: Vec<char> = text.chars().collect();
            let starts: Vec<usize> = text.char_indices().map(|(at, _)| at).collect();
            let runs = loveletter_font::reading_direction::directional_runs(&chars, &is_mark);
            let mut glyphs = Vec::with_capacity(chars.len());
            for index in loveletter_font::reading_direction::drawing_order(&runs) {
                let run = &runs[index];
                let from = starts[run.chars.start];
                let to = starts.get(run.chars.end).copied().unwrap_or(text.len());
                let direction = match run.direction() {
                    loveletter_font::Direction::RightToLeft => harfrust::Direction::RightToLeft,
                    loveletter_font::Direction::LeftToRight => harfrust::Direction::LeftToRight,
                };
                glyphs.extend(shape_run(&text[from..to], from, direction));
            }
            Ok(glyphs)
        })
        .collect()
}

/// The BCP 47 language that a text engine is given for an OpenType language
/// tag. The engine maps it back to the tag under which the font's `locl` is
/// registered. The lookup uses the font model's own table, so the shaper and
/// the feature code never disagree about a language.
fn bcp47_of(tag: &str) -> Option<&'static str> {
    loveletter_font::language_bcp47(tag)
}

/// A proof of `font` against a shipping font: the same text in both, with this
/// font's line over the reference's line at the same size, and a caption on
/// each. `render text --against` writes this proof, and the apps' Compare With…
/// sheet draws it under the distance table.
#[derive(Debug)]
pub struct ProofAgainst {
    pub scene: loveletter_render::Scene,
    /// The captions, this font's first: its family and style, the
    /// reference's file name.
    pub labels: [String; 2],
    /// The reference's line as laid out, in its own units.
    pub theirs: loveletter_font::Layout,
    /// The reference line's width in this font's units.
    pub their_width: f64,
    /// `layout_sha` of the reference's line, so a surface can name it.
    pub their_layout_sha: String,
}

/// A built font's name record `id` (its family is 1, its style 2): the
/// English record of that id in the name table (Windows US English, else
/// Macintosh English), else the first. A font made in China or Japan often
/// lists its own language's name first.
fn name_record(ttf: &[u8], id: u16) -> Option<String> {
    let font = FontRef::from_index(ttf, 0).ok()?;
    let name = font.name().ok()?;
    let records: Vec<_> = name
        .name_record()
        .iter()
        .filter(|r| r.name_id() == read_fonts::types::NameId::new(id))
        .collect();
    let english = |platform: u16, language: u16| {
        records
            .iter()
            .find(|r| r.platform_id() == platform && r.language_id() == language)
    };
    english(3, 0x0409)
        .or_else(|| english(1, 0))
        .into_iter()
        .chain(records.iter())
        .find_map(|r| r.string(name.string_data()).ok())
        .map(|s| s.chars().collect())
}

/// The style that a built font's name table gives it (name ID 2). It tells
/// `font proof --against` which style of the family to set beside it.
pub fn built_style_name(path: &Path) -> Result<Option<String>> {
    let ttf = std::fs::read(path).map_err(|e| cannot_read(path, &e))?;
    Ok(name_record(&ttf, 2))
}

fn cannot_read(path: &Path, e: &std::io::Error) -> Error {
    Error::new(
        ErrorCode::Io,
        format!("cannot read {}: {e}", path.display()),
    )
    .with_detail("path", path.display().to_string())
    .with_hint("Name a built font file (.ttf, .otf or .ttc) to proof against.")
}

/// Set `texts` in the built font at `path` as a text engine sets them. Each
/// text is shaped with the font's own tables (kerning, ligatures, joins), and
/// its glyphs are drawn by id. A proof can then set the same items in this
/// font and in a shipping one and compare the pictures. `font proof --against`
/// and the apps' Proof sheet read the built font with this function.
pub fn reference_setting(
    path: &Path,
    texts: &[String],
) -> Result<loveletter_render::ReferenceSetting> {
    use skrifa::MetadataProvider;
    use skrifa::instance::{LocationRef, Size};
    use skrifa::outline::DrawSettings;
    use std::collections::{BTreeSet, HashMap};

    let ttf = std::fs::read(path).map_err(|e| cannot_read(path, &e))?;
    let font = FontRef::from_index(&ttf, 0).map_err(read_error)?;
    let metrics = font.metrics(Size::unscaled(), LocationRef::default());
    let outlines = font.outline_glyphs();
    let glyph_metrics = font.glyph_metrics(Size::unscaled(), LocationRef::default());
    let upm = f64::from(metrics.units_per_em);
    let m = loveletter_font::Metrics {
        upm: metrics.units_per_em,
        ascender: f64::from(metrics.ascent),
        descender: f64::from(metrics.descent),
        x_height: metrics.x_height.map(f64::from).unwrap_or(upm * 0.5),
        cap_height: metrics.cap_height.map(f64::from).unwrap_or(upm * 0.7),
        italic_angle: f64::from(metrics.italic_angle),
    };
    let family = name_record(&ttf, 1).unwrap_or_else(|| "reference".to_owned());
    let style_name = name_record(&ttf, 2);
    let mut synth = loveletter_font::Font::new(
        family,
        style_name.clone().unwrap_or_else(|| "Regular".to_owned()),
        m,
    );
    synth.template = String::new();

    let borrowed: Vec<&str> = texts.iter().map(String::as_str).collect();
    let shaped = shape_many(&ttf, &borrowed)?;
    // Draw each glyph once, by id, however many texts use it.
    let mut drawn: HashMap<u32, Option<String>> = HashMap::new();
    let mut layouts = Vec::with_capacity(texts.len());
    for (text, glyphs) in texts.iter().zip(shaped) {
        let mut pen_x = 0.0_f64;
        let mut missing = Vec::new();
        let mut placed = Vec::with_capacity(glyphs.len());
        for g in glyphs {
            let ch = usize::try_from(g.cluster)
                .ok()
                .and_then(|at| text.get(at..))
                .and_then(|rest| rest.chars().next())
                .unwrap_or('\u{FFFD}');
            let name = drawn.entry(g.id).or_insert_with(|| {
                if g.id == 0 {
                    return None;
                }
                let gid = GlyphId::new(g.id);
                let glyph = outlines.get(gid)?;
                let mut pen = KurboPen::default();
                let settings = DrawSettings::unhinted(Size::unscaled(), LocationRef::default());
                glyph.draw(settings, &mut pen).ok()?;
                let advance = f64::from(glyph_metrics.advance_width(gid).unwrap_or(0.0));
                let name = format!("gid{}", g.id);
                let mut glyph = loveletter_font::Glyph::new(name.clone(), Vec::new(), advance);
                // Mark the glyph as designed, so that it is drawn at full ink like
                // the shipping font's glyphs. A placeholder would be greyed.
                glyph.status = GlyphStatus::Designed;
                if !pen.0.elements().is_empty() {
                    glyph.outline = vec![loveletter_font::Contour {
                        path: loveletter_font::SvgPath::from_bezpath(&pen.0),
                    }];
                }
                synth.insert_glyph(glyph);
                Some(name)
            });
            if name.is_none() && !missing.contains(&ch) {
                missing.push(ch);
            }
            placed.push(loveletter_font::LaidOutGlyph {
                ch,
                glyph: name.clone(),
                x: pen_x + f64::from(g.x_offset),
                y: f64::from(g.y_offset),
                advance: f64::from(g.x_advance),
                kern: 0.0,
            });
            pen_x += f64::from(g.x_advance);
        }
        layouts.push(loveletter_font::Layout {
            text: text.clone(),
            glyphs: placed,
            width: pen_x,
            missing,
        });
    }
    let characters: BTreeSet<char> = font
        .charmap()
        .mappings()
        .filter_map(|(cp, _)| char::from_u32(cp))
        .collect();
    Ok(loveletter_render::ReferenceSetting {
        font: synth,
        layouts,
        style_name,
        characters,
    })
}

/// The line that a text engine set (`shaped`) as a layout of `reference`. Each
/// glyph that the engine used is added to `reference` under its own name, drawn from
/// the built font, so that the line draws what the engine chose: a mark at its
/// offset, a ligature, a contextual form.
fn engine_layout(
    ttf: &[u8],
    reference: &mut Font,
    text: &str,
    shaped: &[ShapedGlyph],
) -> loveletter_font::Layout {
    let mut glyphs = Vec::with_capacity(shaped.len());
    let mut pen = 0.0;
    for g in shaped {
        // The reference's own name for the glyph (`f_f_i`), as the shaper read it.
        let name = g.glyph.clone();
        if !reference.glyphs.contains_key(&name)
            && let Some(drawn) = reference_glyph(ttf, g.id, &name)
        {
            reference.insert_glyph(drawn);
        }
        let ch = usize::try_from(g.cluster)
            .ok()
            .and_then(|at| text.get(at..))
            .and_then(|rest| rest.chars().next())
            .unwrap_or('\u{fffd}');
        let advance = f64::from(g.x_advance);
        glyphs.push(loveletter_font::LaidOutGlyph {
            ch,
            glyph: reference.glyphs.contains_key(&name).then_some(name),
            x: pen + f64::from(g.x_offset),
            y: f64::from(g.y_offset),
            advance,
            kern: 0.0,
        });
        pen += advance;
    }
    loveletter_font::Layout {
        text: text.to_owned(),
        glyphs,
        width: pen,
        missing: Vec::new(),
    }
}

/// Glyph `id` of the built font `ttf`, as a glyph of a reference font named `name`.
fn reference_glyph(ttf: &[u8], id: u32, name: &str) -> Option<loveletter_font::Glyph> {
    use skrifa::MetadataProvider;
    use skrifa::instance::{LocationRef, Size};
    use skrifa::outline::DrawSettings;
    let font = FontRef::from_index(ttf, 0).ok()?;
    let gid = skrifa::GlyphId::new(id);
    let glyph = font.outline_glyphs().get(gid)?;
    let mut pen = KurboPen::default();
    let settings = DrawSettings::unhinted(Size::unscaled(), LocationRef::default());
    glyph.draw(settings, &mut pen).ok()?;
    let advance = font
        .glyph_metrics(Size::unscaled(), LocationRef::default())
        .advance_width(gid)
        .map_or(0.0, f64::from);
    let mut g = loveletter_font::Glyph::new(name, Vec::new(), advance);
    if !pen.0.elements().is_empty() {
        g.outline = vec![loveletter_font::Contour {
            path: loveletter_font::SvgPath::from_bezpath(&pen.0),
        }];
    }
    Some(g)
}

/// Set `text` in `font` and in the built font at `path`, one line each.
/// `features` and `language` shape the lines as they do in `render text`,
/// so `--against` and a plain render agree.
pub fn proof_against(
    font: &Font,
    text: &str,
    path: &Path,
    opts: &loveletter_render::SceneOptions,
    features: &[loveletter_font::AlternateFeature],
    language: Option<&str>,
) -> Result<ProofAgainst> {
    use loveletter_render::{ProofLine, layout_sha, proof_scene};
    let ttf = std::fs::read(path).map_err(|e| {
        Error::new(
            ErrorCode::Io,
            format!("cannot read {}: {e}", path.display()),
        )
    })?;
    let ours = format!("{} {}", font.info.family, font.info.style_name);
    let theirs = path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    let mut chars: Vec<char> = text
        .chars()
        .chain(ours.chars())
        .chain(theirs.chars())
        .collect();
    chars.sort_unstable();
    chars.dedup();
    let mut reference = reference_font(&ttf, Some(&chars))?;
    // The reference line is set by the reference's own tables, as a text
    // engine sets it: its marks stack and its forms apply, whatever the
    // script. Laid out by this tool from its outlines alone, a Thai tone mark
    // stood on a dotted circle beside its consonant.
    let tags: Vec<String> = features.iter().map(|f| f.tag()).collect();
    let tags: Vec<&str> = tags.iter().map(String::as_str).collect();
    let shaped = shape_with(&ttf, text, &tags, language)?;
    let theirs_layout = engine_layout(&ttf, &mut reference, text, &shaped);
    let lines = [
        ProofLine {
            font,
            label: ours.clone(),
            layout: None,
        },
        ProofLine {
            font: &reference,
            label: theirs.clone(),
            layout: Some(theirs_layout.clone()),
        },
    ];
    let proof = proof_scene(&lines, text, &reference, opts, features, language)?;
    let scale = f64::from(font.metrics.upm) / f64::from(reference.metrics.upm.max(1));
    Ok(ProofAgainst {
        scene: proof.scene,
        labels: [ours, theirs],
        their_width: theirs_layout.width * scale,
        their_layout_sha: layout_sha(&reference, &theirs_layout),
        theirs: theirs_layout,
    })
}

/// Lines of text set in one face of a built font by the font's own tables,
/// as a text engine sets them, and the font that draws them. `render rows`
/// sets a row of a built or installed font this way.
#[derive(Debug)]
pub struct BuiltLines {
    /// The glyphs that the lines use, drawn from the built font, with its
    /// metrics. Its family and style are the ones that its name table gives.
    pub font: Font,
    /// The lines, top to bottom, in the built font's units.
    pub layouts: Vec<loveletter_font::Layout>,
    /// The characters of the text that the face does not map, in the order
    /// of the text, each once.
    pub missing: Vec<char>,
}

/// Set `text` in face `face` of the built font `bytes` (a `.ttf`, `.otf` or
/// `.ttc`). A newline starts a line, and `wrap_em` (in ems) wraps the lines
/// where the face's own advances reach it. Each line is then shaped by the
/// face's tables with `features` and `language`, as [`proof_against`] sets
/// its reference line.
pub fn set_in_built(
    bytes: &[u8],
    face: u32,
    text: &str,
    wrap_em: Option<f64>,
    features: &[loveletter_font::AlternateFeature],
    language: Option<&str>,
) -> Result<BuiltLines> {
    use read_fonts::types::NameId;
    let ttf = one_face(bytes, face)?;
    let mut chars: Vec<char> = text.chars().filter(|c| !c.is_control()).collect();
    chars.sort_unstable();
    chars.dedup();
    let mut font = reference_font(&ttf, Some(&chars))?;
    let name = |preferred: u16, plain: u16| {
        name_record(&ttf, preferred)
            .or_else(|| name_record(&ttf, plain))
            .filter(|n| !n.trim().is_empty())
    };
    if let Some(family) = name(NameId::TYPOGRAPHIC_FAMILY_NAME.to_u16(), 1) {
        font.info.family = family;
    }
    if let Some(style) = name(NameId::TYPOGRAPHIC_SUBFAMILY_NAME.to_u16(), 2) {
        font.info.style_name = style;
    }
    let drawn: std::collections::HashSet<char> = font
        .glyphs
        .values()
        .flat_map(|g| g.unicodes.iter().copied())
        .collect();
    let mut missing = Vec::new();
    for c in text.chars() {
        if !c.is_whitespace() && !c.is_control() && !drawn.contains(&c) && !missing.contains(&c) {
            missing.push(c);
        }
    }
    // The lines break where the face's own advances reach the width, then
    // each line is shaped whole.
    let upm = f64::from(font.metrics.upm.max(1));
    let texts: Vec<String> = match wrap_em {
        Some(em) => loveletter_render::break_lines(&font, text, Some(em * upm), &[], None)
            .into_iter()
            .map(|l| l.text)
            .collect(),
        None => text
            .split('\n')
            .map(|l| l.strip_suffix('\r').unwrap_or(l).to_owned())
            .collect(),
    };
    let tags: Vec<String> = features.iter().map(|f| f.tag()).collect();
    let tags: Vec<&str> = tags.iter().map(String::as_str).collect();
    let mut layouts = Vec::with_capacity(texts.len());
    for line in &texts {
        let shaped = shape_with(&ttf, line, &tags, language)?;
        layouts.push(engine_layout(&ttf, &mut font, line, &shaped));
    }
    // A shipping font's glyphs are finished drawings: they are drawn in ink,
    // not in the grey of a placeholder.
    for glyph in font.glyphs.values_mut() {
        glyph.status = GlyphStatus::Designed;
    }
    Ok(BuiltLines {
        font,
        layouts,
        missing,
    })
}

/// Face `face` of a font file as a font file of its own. A collection
/// (`.ttc`) holds several faces, and the readers here read its first. Face 0
/// and a single font come back as they are; another face is copied out
/// table by table.
pub fn one_face(bytes: &[u8], face: u32) -> Result<std::borrow::Cow<'_, [u8]>> {
    if face == 0 {
        return Ok(std::borrow::Cow::Borrowed(bytes));
    }
    let font = FontRef::from_index(bytes, face).map_err(|e| {
        Error::new(
            ErrorCode::Format,
            format!("the font file has no face {face}: {e}"),
        )
        .with_hint("Name a face that the file holds; the first is 0.")
    })?;
    let mut builder = write_fonts::FontBuilder::new();
    for record in font.table_directory().table_records() {
        let tag = record.tag();
        if let Some(data) = font.table_data(tag) {
            builder.add_raw(tag, data.as_bytes().to_vec());
        }
    }
    Ok(std::borrow::Cow::Owned(builder.build()))
}
