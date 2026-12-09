//! A shipping font read in as a loveletter font. Its outlines come in baked:
//! each outline is the glyph's whole drawing, with no strokes behind it. Its
//! metrics, code points and glyph names are kept, and its kerning comes in as
//! pairs set by hand. One reader serves two uses. A person opens any font to
//! study and measure it. The kerning benchmark predicts a font's own table
//! from its own shapes. The tool does nothing with the outlines except show
//! and measure them. What may be done with the font is a matter for its
//! licence, not for the tool.

use std::collections::{BTreeMap, BTreeSet};

use kurbo::{BezPath, PathEl, Shape};
use loveletter_font::{
    Contour, Error, ErrorCode, Font, Glyph, GlyphStatus, Metrics, Result, SvgPath,
};
use read_fonts::types::{GlyphId, GlyphId16, NameId};
use read_fonts::{FontRef, TableProvider};

use crate::KurboPen;

/// What `import_ttf` read.
#[derive(Debug)]
pub struct Imported {
    pub font: Font,
    /// The font's own family and style names, from its name table.
    pub family: String,
    pub style: String,
    /// Glyphs with a code point, imported.
    pub glyphs: usize,
    /// Glyphs without a code point (ligatures, alternates), left out.
    pub uncoded: usize,
    /// Kerning pairs brought in, as pairs set by hand.
    pub pairs: usize,
    /// The note that every reply carries about what the import is for.
    pub note: &'static str,
}

/// Why an import is limited to showing and measuring.
pub const IMPORT_NOTE: &str =
    "The outlines are the font's own, under its licence; loveletter only shows and measures them.";

/// The glyph names that the project gives code points, from every template.
/// So an imported `д` is named `de-cy` here, as in a font drawn here.
fn template_names() -> &'static BTreeMap<char, String> {
    // Read them once per process. Every import reads them, and reading the
    // templates costs more than reading a few letters of a font.
    static NAMES: std::sync::OnceLock<BTreeMap<char, String>> = std::sync::OnceLock::new();
    NAMES.get_or_init(read_template_names)
}

fn read_template_names() -> BTreeMap<char, String> {
    let mut names = BTreeMap::new();
    for name in loveletter_font::template::NAMES {
        let Ok(t) = loveletter_font::template::builtin(name) else {
            continue;
        };
        for g in t.glyphs {
            if let Some(&c) = g.unicodes.first() {
                names.entry(c).or_insert(g.name);
            }
        }
    }
    names
}

fn name_of(font: &FontRef<'_>, id: NameId) -> String {
    let Ok(table) = font.name() else {
        return String::new();
    };
    table
        .name_record()
        .iter()
        .filter(|r| r.name_id() == id)
        .find_map(|r| r.string(table.string_data()).ok().map(|s| s.to_string()))
        .unwrap_or_default()
}

/// One subpath for each contour, so that the editor and the review see the
/// glyph's own contours rather than one path.
fn contours(path: &BezPath) -> Vec<Contour> {
    let mut out = Vec::new();
    let mut current = BezPath::new();
    for el in path.elements() {
        if matches!(el, PathEl::MoveTo(_)) && !current.elements().is_empty() {
            out.push(Contour {
                path: SvgPath::from_bezpath(&current),
            });
            current = BezPath::new();
        }
        current.push(*el);
    }
    if !current.elements().is_empty() {
        out.push(Contour {
            path: SvgPath::from_bezpath(&current),
        });
    }
    out
}

/// Read face `face` of the font `bytes` as a loveletter font. `chars`
/// restricts the glyphs to those characters; `None` takes every character
/// that the font maps. `family` and `style` override the font's own names.
pub fn import_ttf(
    bytes: &[u8],
    face: u32,
    chars: Option<&[char]>,
    family: Option<&str>,
    style: Option<&str>,
) -> Result<Imported> {
    use skrifa::MetadataProvider;
    use skrifa::instance::{LocationRef, Size};
    use skrifa::outline::DrawSettings;

    let font = FontRef::from_index(bytes, face).map_err(|e| {
        Error::new(
            ErrorCode::Validation,
            format!("not a font this reader can open: {e}"),
        )
        .with_hint("Pass a .ttf, .otf or .ttc file; for a .ttc, --face picks the face (0 first).")
    })?;
    let own_family = {
        let f = name_of(&font, NameId::TYPOGRAPHIC_FAMILY_NAME);
        if f.is_empty() {
            name_of(&font, NameId::FAMILY_NAME)
        } else {
            f
        }
    };
    let own_style = {
        let s = name_of(&font, NameId::TYPOGRAPHIC_SUBFAMILY_NAME);
        if s.is_empty() {
            name_of(&font, NameId::SUBFAMILY_NAME)
        } else {
            s
        }
    };
    let family_name = family
        .map(str::to_owned)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| {
            if own_family.is_empty() {
                "Imported".into()
            } else {
                own_family.clone()
            }
        });
    let style_name = style
        .map(str::to_owned)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| {
            if own_style.is_empty() {
                "Regular".into()
            } else {
                own_style.clone()
            }
        });

    let metrics = font.metrics(Size::unscaled(), LocationRef::default());
    let outlines = font.outline_glyphs();
    let glyph_metrics = font.glyph_metrics(Size::unscaled(), LocationRef::default());
    let charmap = font.charmap();
    let upm = f64::from(metrics.units_per_em);

    // Every character that the font maps, grouped by glyph, because one glyph
    // may carry several code points.
    let wanted: Option<BTreeSet<char>> = chars.map(|c| c.iter().copied().collect());
    let mut by_glyph: BTreeMap<u32, Vec<char>> = BTreeMap::new();
    for (cp, gid) in charmap.mappings() {
        let Some(ch) = char::from_u32(cp) else {
            continue;
        };
        if wanted.as_ref().is_some_and(|w| !w.contains(&ch)) {
            continue;
        }
        by_glyph.entry(gid.to_u32()).or_default().push(ch);
    }
    let total_glyphs = font
        .maxp()
        .map(|m| usize::from(m.num_glyphs()))
        .unwrap_or(0);
    let uncoded = total_glyphs
        .saturating_sub(by_glyph.len())
        .saturating_sub(1);

    let names = template_names();
    let post = font.post().ok();
    let mut m = Metrics {
        upm: metrics.units_per_em,
        ascender: f64::from(metrics.ascent),
        descender: f64::from(metrics.descent),
        x_height: metrics.x_height.map(f64::from).unwrap_or(0.0),
        cap_height: metrics.cap_height.map(f64::from).unwrap_or(0.0),
        italic_angle: f64::from(metrics.italic_angle),
    };
    let mut out = Font::new(family_name, style_name, m.clone());
    out.template = String::new();

    let mut taken: BTreeSet<String> = BTreeSet::new();
    let mut gid_name: BTreeMap<u32, String> = BTreeMap::new();
    let mut heights: BTreeMap<char, f64> = BTreeMap::new();
    for (gid, mut cps) in by_glyph {
        cps.sort();
        let Some(glyph) = outlines.get(GlyphId::new(gid)) else {
            continue;
        };
        let mut pen = KurboPen::default();
        let settings = DrawSettings::unhinted(Size::unscaled(), LocationRef::default());
        if glyph.draw(settings, &mut pen).is_err() {
            continue;
        }
        let advance = f64::from(
            glyph_metrics
                .advance_width(GlyphId::new(gid))
                .unwrap_or(0.0),
        );
        let first = cps[0];
        let mut name = cps
            .iter()
            .find_map(|c| names.get(c).cloned())
            .or_else(|| {
                post.as_ref()
                    .and_then(|p| {
                        u16::try_from(gid)
                            .ok()
                            .and_then(|g| p.glyph_name(GlyphId16::new(g)))
                    })
                    .filter(|n| !n.is_empty() && *n != ".notdef")
                    .filter(|n| loveletter_font::validate_glyph_name(n).is_ok())
                    .map(str::to_owned)
            })
            .unwrap_or_else(|| {
                if first == ' ' {
                    "space".into()
                } else if (first as u32) <= 0xFFFF {
                    format!("uni{:04X}", first as u32)
                } else {
                    format!("u{:X}", first as u32)
                }
            });
        let base = name.clone();
        let mut n = 1;
        while !taken.insert(name.clone()) {
            n += 1;
            name = format!("{base}.{n}");
        }
        let mut g = Glyph::new(name.clone(), cps.clone(), advance);
        g.baked = true;
        g.status = GlyphStatus::Designed;
        if !pen.0.elements().is_empty() {
            let b = pen.0.bounding_box();
            for c in &cps {
                heights.insert(*c, b.y1);
            }
            g.outline = contours(&pen.0);
        }
        gid_name.insert(gid, name);
        out.insert_glyph(g);
    }
    let glyphs = gid_name.len();
    if glyphs == 0 {
        return Err(Error::new(
            ErrorCode::Validation,
            "the font maps none of the characters asked for",
        )
        .with_hint("Import without a character set, or name characters the font has."));
    }

    // Lines that the tables did not give are read off the letters that sit on
    // them.
    if m.x_height <= 0.0 {
        m.x_height = ['x', 'о', 'о', 'z']
            .iter()
            .find_map(|c| heights.get(c).copied())
            .unwrap_or(upm * 0.5);
    }
    if m.cap_height <= 0.0 {
        m.cap_height = ['H', 'Н', 'I', 'E']
            .iter()
            .find_map(|c| heights.get(c).copied())
            .unwrap_or(upm * 0.7);
    }
    if m.ascender <= m.cap_height {
        m.ascender = heights.values().copied().fold(m.cap_height, f64::max);
    }
    out.metrics = m;

    // The pen width that the stem filter uses: the font's own stem, measured
    // on a stem letter.
    let stem_of = |ch: char| -> Option<f64> {
        let g = out.ordered_glyphs().find(|g| g.unicodes.contains(&ch))?;
        let mut path = BezPath::new();
        for c in &g.outline {
            path.extend(c.path.to_bezpath().ok()?);
        }
        if path.elements().is_empty() {
            return None;
        }
        let bbox = path.bounding_box();
        let y = bbox.y0 + bbox.height() * 0.5;
        loveletter_font::measure::ink_runs_at_y(&path, y)
            .iter()
            .map(|(a, b)| b - a)
            .filter(|w| *w > 0.0)
            .reduce(f64::min)
    };
    out.style.pen.width = ['l', 'I', 'i', '1', 'H', 'n', 'н', 'Н']
        .iter()
        .find_map(|c| stem_of(*c))
        .unwrap_or(upm * 0.08);

    // Kerning: first the `kern` feature (pair and class), then a legacy `kern`
    // table where a font still carries one. Each pair comes in as set by hand.
    let mut pairs = 0usize;
    fn set(out: &mut Font, pairs: &mut usize, l: &str, r: &str, v: f64) {
        if v == 0.0 || !out.glyphs.contains_key(l) || !out.glyphs.contains_key(r) {
            return;
        }
        out.kerning
            .entry(l.to_owned())
            .or_default()
            .insert(r.to_owned(), v);
        out.hand_kerning
            .entry(l.to_owned())
            .or_default()
            .insert(r.to_owned());
        *pairs += 1;
    }
    let name_of_char = |out: &Font, c: char| -> Option<String> {
        out.ordered_glyphs()
            .find(|g| g.unicodes.contains(&c))
            .map(|g| g.name.clone())
    };
    if let Ok(gpos) = crate::kern_pairs_among(bytes, face, wanted.as_ref()) {
        for (left, right, value) in gpos {
            let (Some(l), Some(r)) = (name_of_char(&out, left), name_of_char(&out, right)) else {
                continue;
            };
            set(&mut out, &mut pairs, &l, &r, value);
        }
    }
    if pairs == 0
        && let Ok(kern) = font.kern()
    {
        use read_fonts::tables::kern::SubtableKind;
        for subtable in kern.subtables().flatten() {
            if !subtable.is_horizontal() || subtable.is_cross_stream() {
                continue;
            }
            if let Ok(SubtableKind::Format0(st)) = subtable.kind() {
                for pair in st.pairs() {
                    let (Some(l), Some(r)) = (
                        gid_name.get(&u32::from(pair.left().to_u16())),
                        gid_name.get(&u32::from(pair.right().to_u16())),
                    ) else {
                        continue;
                    };
                    let (l, r) = (l.clone(), r.clone());
                    set(&mut out, &mut pairs, &l, &r, f64::from(pair.value()));
                }
            }
        }
    }
    Ok(Imported {
        font: out,
        family: own_family,
        style: own_style,
        glyphs,
        uncoded,
        pairs,
        note: IMPORT_NOTE,
    })
}

/// The voice that reproduces a shipping font's own kerning from its own
/// shapes, over the characters that `font` also has. This is the voice that
/// `kern auto --like` kerns in. Returns the voice, how many of the reference's
/// pairs it read, and what it leaves unexplained.
pub fn voice_like(bytes: &[u8], face: u32, font: &Font) -> Result<loveletter_font::VoiceFit> {
    let chars: Vec<char> = font
        .ordered_glyphs()
        .flat_map(|g| g.unicodes.iter().copied())
        .collect();
    let imported = import_ttf(bytes, face, Some(&chars), None, None)?;
    let targets = loveletter_font::hand_pair_values(&imported.font);
    if targets.is_empty() {
        return Err(Error::new(
            ErrorCode::Validation,
            "the reference font kerns none of the characters this font has",
        )
        .with_hint("Choose a reference with kerning for the same letters, or set the voice by hand with `kern voice set`."));
    }
    loveletter_font::fit_voice_report(&imported.font, &targets, None)
}

/// Whether a pair could stand in running text of one script: two letters
/// of the same script, or a letter beside punctuation. A Latin letter next
/// to a Cyrillic one never occurs in a word, and no designer kerns it. A
/// measure that kerns it is not wrong about anything that a reader sees. So
/// fidelity counts only pairs of one script.
pub fn same_script(font: &loveletter_font::Font, left: &str, right: &str) -> bool {
    let script = |name: &str| {
        font.glyphs
            .get(name)
            .and_then(|g| font.script_of_glyph(g).map(str::to_owned))
    };
    match (script(left), script(right)) {
        (Some(a), Some(b)) => a == b,
        _ => true,
    }
}

/// What an import left on disk: the new font, and what went into it.
#[derive(Debug, Clone, PartialEq)]
pub struct ImportedTo {
    pub designspace: std::path::PathBuf,
    pub glyphs: usize,
    pub pairs: usize,
}

/// Read the shipping font at `path` and write it as a new loveletter font
/// in the folder `out`. This is what `font import-ttf` does, in one piece that
/// an app can run off its main thread. Once `cancelled` is set, nothing is
/// written, and the result is `None`.
pub fn import_ttf_to(
    path: &std::path::Path,
    out: &std::path::Path,
    family: Option<&str>,
    style: Option<&str>,
    face: u32,
    cancelled: &std::sync::atomic::AtomicBool,
) -> Result<Option<ImportedTo>> {
    let bytes = std::fs::read(path).map_err(|e| {
        Error::new(
            ErrorCode::Io,
            format!("cannot read {}: {e}", path.display()),
        )
        .with_hint("Name a built font file to import: .ttf, .otf or .ttc.")
    })?;
    let imported = import_ttf(&bytes, face, None, family, style)?;
    if cancelled.load(std::sync::atomic::Ordering::Relaxed) {
        return Ok(None);
    }
    let store = loveletter_format::UfoStore::create(out, &imported.font)?;
    let Some(designspace) = store.designspace_path().map(std::path::Path::to_path_buf) else {
        return Err(Error::new(
            ErrorCode::Internal,
            "the imported font was written without a designspace",
        ));
    };
    Ok(Some(ImportedTo {
        designspace,
        glyphs: imported.glyphs,
        pairs: imported.pairs,
    }))
}

/// [`voice_like`] for the font file at `path`. This is what
/// `kern voice fit --like` reads, in one piece that an app can run off its
/// main thread.
pub fn voice_like_file(
    path: &std::path::Path,
    face: u32,
    font: &Font,
) -> Result<loveletter_font::VoiceFit> {
    let bytes = std::fs::read(path).map_err(|e| {
        Error::new(
            ErrorCode::Io,
            format!("cannot read {}: {e}", path.display()),
        )
        .with_hint("Name a built font file to fit the voice from: .ttf, .otf or .ttc.")
    })?;
    voice_like(&bytes, face, font)
}
