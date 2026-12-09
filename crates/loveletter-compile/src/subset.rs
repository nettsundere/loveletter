//! A built font cut down to the characters that a page needs. `font
//! release-web` writes its web fonts through this module.
//!
//! The cut keeps every glyph that a kept character can reach, so the font's
//! features keep working on the text that it can still set:
//!
//! - the glyph that the character map gives each kept character, and
//!   `.notdef`;
//! - every glyph that a substitution can put in their place (GSUB): local
//!   forms, vertical forms, small capitals, figures, ligatures, the forms of
//!   joined letters and every alternate. A ligature is kept when all of its
//!   parts are kept. A substitution that applies only in some context is
//!   followed as if it applied everywhere, so the cut may keep a glyph
//!   that no text reaches, but it never drops one that a text reaches;
//! - every glyph that a kept glyph is built from (the components of a
//!   composite glyph, such as the parts of a Han character).
//!
//! The glyphs keep their order and are numbered again from 0. Every table
//! that names glyphs is rewritten for the new numbers: the outlines and
//! their places (`glyf`, `loca`), the advances (`hmtx`, `vmtx`), the
//! character map, the glyph classes (`GDEF`), the substitutions (`GSUB`) and
//! the positions (`GPOS`). A rule that names a glyph that is gone is
//! dropped, and a lookup or feature that has nothing left is dropped with
//! it. So kerning, mark positions and contextual spacing stay for every
//! pair of kept glyphs. The names, the licence, the line metrics and the
//! hinting (`name`, `OS/2`, `hhea`, `vhea`, `cvt `, `fpgm`, `prep`,
//! `gasp`) are carried over as they are, except for the counts and the
//! first and last character that the cut changes. The glyph names are
//! left out (`post` version 3), as web fonts leave them out: no browser reads
//! them.

use std::collections::{BTreeMap, BTreeSet};

use loveletter_font::{Error, ErrorCode, Result};
use read_fonts::types::{GlyphId, GlyphId16, Tag};
use read_fonts::{FontRef, TableProvider};
use skrifa::MetadataProvider;
use write_fonts::from_obj::ToOwnedTable;
use write_fonts::tables::cmap::Cmap;
use write_fonts::tables::gdef::Gdef;
use write_fonts::tables::gpos::{self, Gpos, PositionLookup};
use write_fonts::tables::gsub::{self, Gsub, SubstitutionLookup};
use write_fonts::tables::layout::{
    ChainedSequenceContext, ChainedSequenceContextFormat1, ChainedSequenceRule,
    ChainedSequenceRuleSet, ClassDef, CoverageTable, FeatureList, LangSys, Lookup, ScriptList,
    SequenceContext, SequenceContextFormat1, SequenceLookupRecord, SequenceRule, SequenceRuleSet,
};
use write_fonts::{FontBuilder, NullableOffsetMarker, OffsetMarker};

/// The tables that the cut writes again for the new glyph numbers.
const REWRITTEN: [&[u8; 4]; 15] = [
    b"glyf", b"loca", b"hmtx", b"hhea", b"vmtx", b"vhea", b"cmap", b"maxp", b"head", b"post",
    b"OS/2", b"GDEF", b"GSUB", b"GPOS", b"DSIG",
];

/// The tables that name no glyph, carried over byte for byte.
const CARRIED: [&[u8; 4]; 9] = [
    b"name", b"cvt ", b"fpgm", b"prep", b"gasp", b"STAT", b"meta", b"BASE", b"PCLT",
];

/// A built font read once, ready to be cut down to any set of characters.
/// Reading it once lets a release cut one style into several slices without
/// reading the style again for each.
pub struct Subsetter<'a> {
    font: FontRef<'a>,
    /// The font's characters and the glyph that draws each.
    cmap: BTreeMap<u32, u16>,
    /// Each glyph's bytes in `glyf`.
    outlines: Vec<&'a [u8]>,
    /// Each glyph's advance and side bearing across a line.
    horizontal: Vec<(u16, i16)>,
    /// The same down a column, when the font sets vertical text.
    vertical: Option<Vec<(u16, i16)>>,
    gsub: Option<Gsub>,
    gpos: Option<Gpos>,
    gdef: Option<Gdef>,
    /// Tables that name glyphs in a way that the cut does not rewrite.
    /// They are left out of the cut, and each reply names them.
    dropped: Vec<String>,
}

impl std::fmt::Debug for Subsetter<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Subsetter")
            .field("characters", &self.cmap.len())
            .field("glyphs", &self.outlines.len())
            .field("dropped", &self.dropped)
            .finish_non_exhaustive()
    }
}

/// A font cut down to some characters.
#[derive(Debug, Clone)]
pub struct Subset {
    /// The TrueType font.
    pub ttf: Vec<u8>,
    /// How many characters its character map holds.
    pub characters: usize,
    /// How many glyphs it holds, `.notdef` included.
    pub glyphs: usize,
    /// The characters that were asked for and that the font does not draw.
    pub missing: Vec<char>,
}

impl<'a> Subsetter<'a> {
    /// Read the built TrueType font `ttf`. A font that the cut cannot keep
    /// whole is refused in plain words: outlines that are not TrueType
    /// (CFF), a variable font, a colour font, or bitmap glyphs.
    pub fn new(ttf: &'a [u8]) -> Result<Self> {
        let font = FontRef::new(ttf).map_err(read_error)?;
        for (tag, what) in [
            (
                b"CFF ",
                "its outlines are CFF, and the cut keeps only TrueType outlines",
            ),
            (
                b"CFF2",
                "its outlines are CFF2, and the cut keeps only TrueType outlines",
            ),
            (b"fvar", "it is a variable font"),
            (b"COLR", "it is a colour font (COLR)"),
            (b"SVG ", "it draws glyphs as SVG"),
            (b"sbix", "it draws glyphs as bitmaps (sbix)"),
            (b"CBDT", "it draws glyphs as bitmaps (CBDT)"),
            (b"EBDT", "it draws glyphs as bitmaps (EBDT)"),
        ] {
            if font.table_data(Tag::new(tag)).is_some() {
                return Err(Error::new(
                    ErrorCode::Validation,
                    format!("the font cannot be cut down for the web: {what}"),
                )
                .with_hint(
                    "`font release` writes the whole font as WOFF2; serve that file instead.",
                ));
            }
        }
        let table = |tag: &[u8; 4]| -> Result<&'a [u8]> {
            font.table_data(Tag::new(tag))
                .map(|d| d.as_bytes())
                .ok_or_else(|| {
                    bad(&format!(
                        "it has no `{}` table",
                        String::from_utf8_lossy(tag)
                    ))
                })
        };
        let head = table(b"head")?;
        let maxp = table(b"maxp")?;
        let glyf = table(b"glyf")?;
        let loca = table(b"loca")?;
        let hhea = table(b"hhea")?;
        let hmtx = table(b"hmtx")?;
        let count = usize::from(u16_at(maxp, 4)?);
        let long = i16_at(head, 50)? != 0;
        let mut offsets = Vec::with_capacity(count + 1);
        for i in 0..=count {
            offsets.push(if long {
                u32_at(loca, 4 * i)? as usize
            } else {
                usize::from(u16_at(loca, 2 * i)?) * 2
            });
        }
        let mut outlines = Vec::with_capacity(count);
        for pair in offsets.windows(2) {
            let (start, end) = (pair[0], pair[1]);
            outlines.push(
                glyf.get(start..end)
                    .ok_or_else(|| bad("a glyph's place in `loca` lies outside `glyf`"))?,
            );
        }
        let horizontal = metrics(hmtx, usize::from(u16_at(hhea, 34)?), count)?;
        let vertical = match (
            font.table_data(Tag::new(b"vhea")),
            font.table_data(Tag::new(b"vmtx")),
        ) {
            (Some(vhea), Some(vmtx)) => Some(metrics(
                vmtx.as_bytes(),
                usize::from(u16_at(vhea.as_bytes(), 34)?),
                count,
            )?),
            _ => None,
        };
        let cmap = font
            .charmap()
            .mappings()
            .filter_map(|(c, g)| Some((c, u16::try_from(g.to_u32()).ok()?)))
            .filter(|(_, g)| usize::from(*g) < count)
            .collect();
        let gsub: Option<Gsub> = font.gsub().ok().map(|t| t.to_owned_table());
        let gpos: Option<Gpos> = font.gpos().ok().map(|t| t.to_owned_table());
        let gdef: Option<Gdef> = font.gdef().ok().map(|t| t.to_owned_table());
        for table in [
            gsub.as_ref().map(|t| t.feature_variations.is_some()),
            gpos.as_ref().map(|t| t.feature_variations.is_some()),
        ] {
            if table == Some(true) {
                return Err(Error::new(
                    ErrorCode::Validation,
                    "the font cannot be cut down for the web: its features vary along an axis",
                )
                .with_hint(
                    "`font release` writes the whole font as WOFF2; serve that file instead.",
                ));
            }
        }
        let dropped = font
            .table_directory
            .table_records()
            .iter()
            .map(|r| r.tag())
            .filter(|t| {
                !REWRITTEN
                    .iter()
                    .chain(CARRIED.iter())
                    .any(|k| Tag::new(k) == *t)
            })
            .map(|t| t.to_string())
            .collect();
        Ok(Subsetter {
            font,
            cmap,
            outlines,
            horizontal,
            vertical,
            gsub,
            gpos,
            gdef,
            dropped,
        })
    }

    /// The characters that the font draws, in order.
    pub fn characters(&self) -> impl Iterator<Item = char> + '_ {
        self.cmap.keys().filter_map(|c| char::from_u32(*c))
    }

    /// Whether the font draws `c`.
    pub fn draws(&self, c: char) -> bool {
        self.cmap.contains_key(&u32::from(c))
    }

    /// How many glyphs the whole font holds.
    pub fn glyph_count(&self) -> usize {
        self.outlines.len()
    }

    /// The tables of the font that the cut leaves out, because they name
    /// glyphs in a way that it does not rewrite (`kern`, `hdmx`, `LTSH`).
    /// No font that loveletter builds has one.
    pub fn dropped_tables(&self) -> &[String] {
        &self.dropped
    }

    /// The font cut down to `characters` and every glyph that they reach.
    pub fn subset(&self, characters: &BTreeSet<char>) -> Result<Subset> {
        let mut kept: BTreeSet<u16> = BTreeSet::from([0]);
        let mut mapped = Vec::new();
        let mut missing = Vec::new();
        for &c in characters {
            match self.cmap.get(&u32::from(c)) {
                Some(&g) => {
                    kept.insert(g);
                    mapped.push((c, g));
                }
                None => missing.push(c),
            }
        }
        if let Some(gsub) = &self.gsub {
            substitution_closure(gsub, &mut kept)?;
        }
        // The components of every kept glyph, and theirs.
        let mut work: Vec<u16> = kept.iter().copied().collect();
        while let Some(g) = work.pop() {
            let outline = self.outlines.get(usize::from(g)).copied().unwrap_or(&[]);
            for (_, component) in components(outline) {
                if usize::from(component) < self.outlines.len() && kept.insert(component) {
                    work.push(component);
                }
            }
        }
        let order: Vec<u16> = kept.into_iter().collect();
        let map = GlyphMap::new(self.outlines.len(), &order);
        let ttf = self.write(&order, &map, &mapped)?;
        Ok(Subset {
            ttf,
            characters: mapped.len(),
            glyphs: order.len(),
            missing,
        })
    }

    /// Write the cut font: the kept glyphs in `order`, numbered by `map`,
    /// and the character map `mapped` (each character with its old glyph).
    fn write(&self, order: &[u16], map: &GlyphMap, mapped: &[(char, u16)]) -> Result<Vec<u8>> {
        let mut builder = FontBuilder::new();
        let table = |tag: &[u8; 4]| self.font.table_data(Tag::new(tag)).map(|d| d.as_bytes());

        // Outlines and their places.
        let mut glyf = Vec::new();
        let mut offsets = Vec::with_capacity(order.len() + 1);
        offsets.push(0usize);
        for &old in order {
            let outline = self.outlines.get(usize::from(old)).copied().unwrap_or(&[]);
            let start = glyf.len();
            glyf.extend_from_slice(outline);
            for (at, component) in components(outline) {
                let new = map
                    .get(u32::from(component))
                    .ok_or_else(|| bad("a component of a kept glyph was not kept"))?;
                glyf[start + at..start + at + 2].copy_from_slice(&new.to_u16().to_be_bytes());
            }
            if glyf.len() % 2 == 1 {
                glyf.push(0);
            }
            offsets.push(glyf.len());
        }
        let long = glyf.len() > 0x1FFFE;
        let mut loca = Vec::with_capacity(offsets.len() * if long { 4 } else { 2 });
        for o in &offsets {
            if long {
                loca.extend_from_slice(&u32::try_from(*o).map_err(|_| too_big())?.to_be_bytes());
            } else {
                loca.extend_from_slice(&u16::try_from(o / 2).map_err(|_| too_big())?.to_be_bytes());
            }
        }
        builder.add_raw(Tag::new(b"glyf"), glyf);
        builder.add_raw(Tag::new(b"loca"), loca);

        let count = u16::try_from(order.len()).map_err(|_| too_big())?;
        if let Some(head) = table(b"head") {
            let mut head = head.to_vec();
            put_u16(&mut head, 50, u16::from(long))?;
            builder.add_raw(Tag::new(b"head"), head);
        }
        if let Some(maxp) = table(b"maxp") {
            let mut maxp = maxp.to_vec();
            put_u16(&mut maxp, 4, count)?;
            builder.add_raw(Tag::new(b"maxp"), maxp);
        }

        // Advances across a line and down a column.
        let (hmtx, long_metrics) = write_metrics(order, &self.horizontal);
        if let Some(hhea) = table(b"hhea") {
            let mut hhea = hhea.to_vec();
            put_u16(&mut hhea, 34, long_metrics)?;
            builder.add_raw(Tag::new(b"hhea"), hhea);
        }
        builder.add_raw(Tag::new(b"hmtx"), hmtx);
        if let (Some(vertical), Some(vhea)) = (&self.vertical, table(b"vhea")) {
            let (vmtx, long_metrics) = write_metrics(order, vertical);
            let mut vhea = vhea.to_vec();
            put_u16(&mut vhea, 34, long_metrics)?;
            builder.add_raw(Tag::new(b"vhea"), vhea);
            builder.add_raw(Tag::new(b"vmtx"), vmtx);
        }

        // The character map, and the first and last character in OS/2.
        let cmap = Cmap::from_mappings(mapped.iter().filter_map(|(c, g)| {
            Some((
                *c,
                GlyphId::new(u32::from(map.get(u32::from(*g))?.to_u16())),
            ))
        }))
        .map_err(|e| {
            Error::new(
                ErrorCode::Internal,
                format!("could not write the character map: {e}"),
            )
        })?;
        builder
            .add_table(&cmap)
            .map_err(|e| write_error("cmap", e))?;
        if let Some(os2) = table(b"OS/2") {
            let mut os2 = os2.to_vec();
            let first = mapped.iter().map(|(c, _)| u32::from(*c)).min().unwrap_or(0);
            let last = mapped.iter().map(|(c, _)| u32::from(*c)).max().unwrap_or(0);
            put_u16(&mut os2, 64, first.min(0xFFFF) as u16)?;
            put_u16(&mut os2, 66, last.min(0xFFFF) as u16)?;
            builder.add_raw(Tag::new(b"OS/2"), os2);
        }
        // No glyph names: version 3 keeps the header alone.
        if let Some(post) = table(b"post")
            && let Some(header) = post.get(..32)
        {
            let mut post = header.to_vec();
            post[..4].copy_from_slice(&0x0003_0000u32.to_be_bytes());
            builder.add_raw(Tag::new(b"post"), post);
        }

        // The layout tables.
        if let Some(gdef) = &self.gdef {
            let gdef = cut_gdef(gdef.clone(), map)?;
            builder
                .add_table(&gdef)
                .map_err(|e| write_error("GDEF", e))?;
        }
        if let Some(gsub) = &self.gsub {
            let gsub = cut_gsub(gsub.clone(), map)?;
            builder
                .add_table(&gsub)
                .map_err(|e| write_error("GSUB", e))?;
        }
        if let Some(gpos) = &self.gpos {
            let gpos = cut_gpos(gpos.clone(), map)?;
            builder
                .add_table(&gpos)
                .map_err(|e| write_error("GPOS", e))?;
        }

        for tag in CARRIED {
            if let Some(data) = table(tag) {
                builder.add_raw(Tag::new(tag), data.to_vec());
            }
        }
        Ok(builder.build())
    }
}

/// Each glyph's advance and side bearing from `hmtx` or `vmtx`: `long` full
/// records, then side bearings alone, which take the last record's advance.
fn metrics(data: &[u8], long: usize, count: usize) -> Result<Vec<(u16, i16)>> {
    let long = long.clamp(1, count.max(1));
    let mut out = Vec::with_capacity(count);
    let mut advance = 0u16;
    for i in 0..count {
        if i < long {
            advance = u16_at(data, 4 * i)?;
            out.push((advance, i16_at(data, 4 * i + 2)?));
        } else {
            out.push((advance, i16_at(data, 4 * long + 2 * (i - long))?));
        }
    }
    Ok(out)
}

/// `hmtx` or `vmtx` for the glyphs in `order`, and how many full records it
/// holds: the glyphs at the end that share the last advance give only their
/// side bearings.
fn write_metrics(order: &[u16], metrics: &[(u16, i16)]) -> (Vec<u8>, u16) {
    let kept: Vec<(u16, i16)> = order
        .iter()
        .map(|g| metrics.get(usize::from(*g)).copied().unwrap_or((0, 0)))
        .collect();
    let mut long = kept.len();
    while long > 1 && kept[long - 1].0 == kept[long - 2].0 {
        long -= 1;
    }
    let mut out = Vec::with_capacity(4 * long + 2 * (kept.len() - long));
    for (i, (advance, bearing)) in kept.iter().enumerate() {
        if i < long {
            out.extend_from_slice(&advance.to_be_bytes());
        }
        out.extend_from_slice(&bearing.to_be_bytes());
    }
    (out, u16::try_from(long).unwrap_or(u16::MAX))
}

/// The components of a composite glyph: where each component's glyph number
/// sits in the glyph's bytes, and the number. A simple or empty glyph has
/// none.
fn components(glyph: &[u8]) -> Vec<(usize, u16)> {
    const ARGS_ARE_WORDS: u16 = 0x0001;
    const HAS_SCALE: u16 = 0x0008;
    const MORE: u16 = 0x0020;
    const HAS_X_AND_Y_SCALE: u16 = 0x0040;
    const HAS_TWO_BY_TWO: u16 = 0x0080;
    let mut out = Vec::new();
    let Some(contours) = glyph.get(..2) else {
        return out;
    };
    if i16::from_be_bytes([contours[0], contours[1]]) >= 0 {
        return out;
    }
    let mut at = 10;
    while let (Ok(flags), Ok(index)) = (u16_at(glyph, at), u16_at(glyph, at + 2)) {
        out.push((at + 2, index));
        at += 4;
        at += if flags & ARGS_ARE_WORDS != 0 { 4 } else { 2 };
        at += if flags & HAS_SCALE != 0 {
            2
        } else if flags & HAS_X_AND_Y_SCALE != 0 {
            4
        } else if flags & HAS_TWO_BY_TWO != 0 {
            8
        } else {
            0
        };
        if flags & MORE == 0 {
            break;
        }
    }
    out
}

/// The new number of each kept glyph.
struct GlyphMap {
    new: Vec<Option<u16>>,
}

impl GlyphMap {
    /// Number the glyphs of `order` (sorted, old numbers) from 0, in a font
    /// of `count` glyphs.
    fn new(count: usize, order: &[u16]) -> Self {
        let mut new = vec![None; count];
        for (i, old) in order.iter().enumerate() {
            if let Some(slot) = new.get_mut(usize::from(*old)) {
                *slot = u16::try_from(i).ok();
            }
        }
        GlyphMap { new }
    }

    /// The new number of the old glyph `g`, or `None` when it was not kept.
    fn get(&self, g: u32) -> Option<GlyphId16> {
        self.new
            .get(usize::try_from(g).ok()?)
            .copied()
            .flatten()
            .map(GlyphId16::new)
    }
}

// ---------------------------------------------------------------------------
// Which glyphs the substitutions reach.

/// Add to `kept` every glyph that a substitution can put in place of a kept
/// glyph, until nothing more is added. Only the lookups that a feature
/// reaches count, directly or through a contextual rule.
fn substitution_closure(gsub: &Gsub, kept: &mut BTreeSet<u16>) -> Result<()> {
    let Some(list) = gsub.lookup_list.as_ref() else {
        return Ok(());
    };
    let lookups: Vec<&SubstitutionLookup> = list.lookups.iter().map(|l| &**l).collect();
    let reached = reached_lookups(gsub.feature_list.as_ref(), lookups.len(), |i, out| {
        if let Some(lookup) = lookups.get(i) {
            substitution_nested(lookup, out);
        }
    });
    loop {
        let before = kept.len();
        let mut added = Vec::new();
        for (i, lookup) in lookups.iter().enumerate() {
            if reached.get(i).copied().unwrap_or(false) {
                substitutions_of(lookup, kept, &mut added)?;
            }
        }
        kept.extend(added);
        if kept.len() == before {
            return Ok(());
        }
    }
}

/// Which lookups are reached: those that a feature lists, and those that a
/// reached contextual rule calls. `nested(i, out)` adds the lookups that
/// lookup `i` calls.
fn reached_lookups(
    features: Option<&FeatureList>,
    count: usize,
    nested: impl Fn(usize, &mut Vec<u16>),
) -> Vec<bool> {
    let mut reached = vec![false; count];
    let mut work: Vec<u16> = features
        .map(|f| {
            f.feature_records
                .iter()
                .flat_map(|r| r.feature.lookup_list_indices.iter().copied())
                .collect()
        })
        .unwrap_or_default();
    while let Some(i) = work.pop() {
        let i = usize::from(i);
        if i >= count || reached[i] {
            continue;
        }
        reached[i] = true;
        nested(i, &mut work);
    }
    reached
}

fn substitution_nested(lookup: &SubstitutionLookup, out: &mut Vec<u16>) {
    match lookup {
        SubstitutionLookup::Contextual(l) => {
            for s in &l.subtables {
                context_nested(s, out);
            }
        }
        SubstitutionLookup::ChainContextual(l) => {
            for s in &l.subtables {
                chain_nested(s, out);
            }
        }
        SubstitutionLookup::Extension(l) => {
            for s in &l.subtables {
                match &**s {
                    gsub::ExtensionSubtable::Contextual(e) => context_nested(&e.extension, out),
                    gsub::ExtensionSubtable::ChainContextual(e) => chain_nested(&e.extension, out),
                    _ => {}
                }
            }
        }
        _ => {}
    }
}

fn context_nested(c: &SequenceContext, out: &mut Vec<u16>) {
    let mut add = |records: &[SequenceLookupRecord]| {
        out.extend(records.iter().map(|r| r.lookup_list_index));
    };
    match c {
        SequenceContext::Format1(f) => {
            for set in f.seq_rule_sets.iter().filter_map(|s| s.as_ref()) {
                for rule in &set.seq_rules {
                    add(&rule.seq_lookup_records);
                }
            }
        }
        SequenceContext::Format2(f) => {
            for set in f.class_seq_rule_sets.iter().filter_map(|s| s.as_ref()) {
                for rule in &set.class_seq_rules {
                    add(&rule.seq_lookup_records);
                }
            }
        }
        SequenceContext::Format3(f) => add(&f.seq_lookup_records),
        _ => {}
    }
}

fn chain_nested(c: &ChainedSequenceContext, out: &mut Vec<u16>) {
    let mut add = |records: &[SequenceLookupRecord]| {
        out.extend(records.iter().map(|r| r.lookup_list_index));
    };
    match c {
        ChainedSequenceContext::Format1(f) => {
            for set in f.chained_seq_rule_sets.iter().filter_map(|s| s.as_ref()) {
                for rule in &set.chained_seq_rules {
                    add(&rule.seq_lookup_records);
                }
            }
        }
        ChainedSequenceContext::Format2(f) => {
            for set in f
                .chained_class_seq_rule_sets
                .iter()
                .filter_map(|s| s.as_ref())
            {
                for rule in &set.chained_class_seq_rules {
                    add(&rule.seq_lookup_records);
                }
            }
        }
        ChainedSequenceContext::Format3(f) => add(&f.seq_lookup_records),
        _ => {}
    }
}

/// The glyphs that `lookup` can put in place of the glyphs in `kept`.
fn substitutions_of(
    lookup: &SubstitutionLookup,
    kept: &BTreeSet<u16>,
    out: &mut Vec<u16>,
) -> Result<()> {
    match lookup {
        SubstitutionLookup::Single(l) => {
            for s in &l.subtables {
                single_closure(s, kept, out)?;
            }
        }
        SubstitutionLookup::Multiple(l) => {
            for s in &l.subtables {
                multiple_closure(s, kept, out)?;
            }
        }
        SubstitutionLookup::Alternate(l) => {
            for s in &l.subtables {
                alternate_closure(s, kept, out)?;
            }
        }
        SubstitutionLookup::Ligature(l) => {
            for s in &l.subtables {
                ligature_closure(s, kept, out)?;
            }
        }
        SubstitutionLookup::Reverse(l) => {
            for s in &l.subtables {
                reverse_closure(s, kept, out)?;
            }
        }
        SubstitutionLookup::Extension(l) => {
            for s in &l.subtables {
                match &**s {
                    gsub::ExtensionSubtable::Single(e) => single_closure(&e.extension, kept, out)?,
                    gsub::ExtensionSubtable::Multiple(e) => {
                        multiple_closure(&e.extension, kept, out)?
                    }
                    gsub::ExtensionSubtable::Alternate(e) => {
                        alternate_closure(&e.extension, kept, out)?
                    }
                    gsub::ExtensionSubtable::Ligature(e) => {
                        ligature_closure(&e.extension, kept, out)?
                    }
                    gsub::ExtensionSubtable::Reverse(e) => {
                        reverse_closure(&e.extension, kept, out)?
                    }
                    _ => {}
                }
            }
        }
        // A contextual rule substitutes through the lookups that it calls,
        // and those are followed on their own.
        SubstitutionLookup::Contextual(_) | SubstitutionLookup::ChainContextual(_) => {}
    }
    Ok(())
}

fn has(kept: &BTreeSet<u16>, g: u32) -> bool {
    u16::try_from(g).is_ok_and(|g| kept.contains(&g))
}

fn push(out: &mut Vec<u16>, g: u32) {
    if let Ok(g) = u16::try_from(g) {
        out.push(g);
    }
}

fn single_closure(s: &gsub::SingleSubst, kept: &BTreeSet<u16>, out: &mut Vec<u16>) -> Result<()> {
    match s {
        gsub::SingleSubst::Format1(f) => {
            let delta = i32::from(f.delta_glyph_id);
            for g in f.coverage.iter() {
                if has(kept, g.to_u32()) {
                    push(out, (g.to_u32() as i32 + delta).rem_euclid(0x1_0000) as u32);
                }
            }
        }
        gsub::SingleSubst::Format2(f) => {
            for (g, s) in f.coverage.iter().zip(&f.substitute_glyph_ids) {
                if has(kept, g.to_u32()) {
                    push(out, s.to_u32());
                }
            }
        }
        _ => {
            return Err(unsupported(
                "a single substitution with 24-bit glyph numbers",
            ));
        }
    }
    Ok(())
}

fn multiple_closure(
    s: &gsub::MultipleSubst,
    kept: &BTreeSet<u16>,
    out: &mut Vec<u16>,
) -> Result<()> {
    let gsub::MultipleSubst::Format1(f) = s else {
        return Err(unsupported(
            "a multiple substitution with 24-bit glyph numbers",
        ));
    };
    for (g, sequence) in f.coverage.iter().zip(&f.sequences) {
        if has(kept, g.to_u32()) {
            for s in &sequence.substitute_glyph_ids {
                push(out, s.to_u32());
            }
        }
    }
    Ok(())
}

fn alternate_closure(
    s: &gsub::AlternateSubst,
    kept: &BTreeSet<u16>,
    out: &mut Vec<u16>,
) -> Result<()> {
    let gsub::AlternateSubst::Format1(f) = s else {
        return Err(unsupported(
            "an alternate substitution with 24-bit glyph numbers",
        ));
    };
    for (g, set) in f.coverage.iter().zip(&f.alternate_sets) {
        if has(kept, g.to_u32()) {
            for a in &set.alternate_glyph_ids {
                push(out, a.to_u32());
            }
        }
    }
    Ok(())
}

fn ligature_closure(
    s: &gsub::LigatureSubst,
    kept: &BTreeSet<u16>,
    out: &mut Vec<u16>,
) -> Result<()> {
    let gsub::LigatureSubst::Format1(f) = s else {
        return Err(unsupported(
            "a ligature substitution with 24-bit glyph numbers",
        ));
    };
    for (g, set) in f.coverage.iter().zip(&f.ligature_sets) {
        if !has(kept, g.to_u32()) {
            continue;
        }
        for ligature in &set.ligatures {
            if ligature
                .component_glyph_ids
                .iter()
                .all(|c| has(kept, c.to_u32()))
            {
                push(out, ligature.ligature_glyph.to_u32());
            }
        }
    }
    Ok(())
}

fn reverse_closure(
    s: &gsub::ReverseChainSingleSubst,
    kept: &BTreeSet<u16>,
    out: &mut Vec<u16>,
) -> Result<()> {
    let gsub::ReverseChainSingleSubst::Format1(f) = s else {
        return Err(unsupported(
            "a reverse substitution with 24-bit glyph numbers",
        ));
    };
    for (g, s) in f.coverage.iter().zip(&f.substitute_glyph_ids) {
        if has(kept, g.to_u32()) {
            push(out, s.to_u32());
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// The layout tables rewritten for the kept glyphs.

/// The kept glyphs of a coverage table, numbered again, and the places in
/// the old coverage that they came from (for the arrays that follow a
/// coverage's order).
fn kept_coverage(c: &CoverageTable, map: &GlyphMap) -> (Vec<GlyphId16>, Vec<usize>) {
    let mut glyphs = Vec::new();
    let mut places = Vec::new();
    for (i, g) in c.iter().enumerate() {
        if let Some(n) = map.get(g.to_u32()) {
            glyphs.push(n);
            places.push(i);
        }
    }
    (glyphs, places)
}

/// A coverage table cut down to the kept glyphs; `None` when none is kept.
fn cut_coverage(c: &CoverageTable, map: &GlyphMap) -> Option<CoverageTable> {
    let (glyphs, _) = kept_coverage(c, map);
    (!glyphs.is_empty()).then(|| glyphs.into())
}

/// A class definition cut down to the kept glyphs. Every kept glyph keeps
/// its class, so the rules that name classes stay as they are.
fn cut_class_def(c: &ClassDef, map: &GlyphMap) -> ClassDef {
    c.iter()
        .filter_map(|(g, class)| Some((map.get(g.to_u32())?, u16::try_from(class).ok()?)))
        .collect()
}

/// A class definition cut down to the kept glyphs, with its classes
/// numbered again without gaps: class 0 stays 0, and the classes that kept
/// glyphs use follow in their old order. Returns the new definition and,
/// for each new class, its old number. A table whose records follow the
/// classes (a kerning matrix) keeps the records of those old numbers.
fn compact_class_def(c: &ClassDef, map: &GlyphMap) -> (ClassDef, Vec<u16>) {
    let kept: Vec<(GlyphId16, u16)> = c
        .iter()
        .filter_map(|(g, class)| Some((map.get(g.to_u32())?, u16::try_from(class).ok()?)))
        .collect();
    let mut old: Vec<u16> = kept.iter().map(|(_, class)| *class).collect();
    old.push(0);
    old.sort_unstable();
    old.dedup();
    let new_of = |class: u16| {
        old.binary_search(&class)
            .ok()
            .and_then(|i| u16::try_from(i).ok())
    };
    let def = kept
        .iter()
        .filter_map(|(g, class)| Some((*g, new_of(*class)?)))
        .filter(|(_, class)| *class != 0)
        .collect();
    (def, old)
}

/// The mark classes that kept marks use, numbered again without gaps in
/// their old order: the new class of each old one, and the old number of
/// each new class.
fn compact_mark_classes(classes: impl Iterator<Item = u16>) -> (BTreeMap<u16, u16>, Vec<u16>) {
    let old: Vec<u16> = classes.collect::<BTreeSet<_>>().into_iter().collect();
    let new = old
        .iter()
        .enumerate()
        .filter_map(|(i, c)| Some((*c, u16::try_from(i).ok()?)))
        .collect();
    (new, old)
}

/// The items of `items` at `places`, in order.
fn at_places<T: Clone>(items: &[T], places: &[usize]) -> Result<Vec<T>> {
    places
        .iter()
        .map(|i| {
            items
                .get(*i)
                .cloned()
                .ok_or_else(|| bad("a layout table has fewer records than its coverage"))
        })
        .collect()
}

/// Keep the items for which `keep` says so, and stop at the first error.
fn retain<T>(items: &mut Vec<T>, mut keep: impl FnMut(&mut T) -> Result<bool>) -> Result<()> {
    let mut error = None;
    items.retain_mut(|item| match keep(item) {
        Ok(k) => k,
        Err(e) => {
            error.get_or_insert(e);
            false
        }
    });
    error.map_or(Ok(()), Err)
}

/// Cut a lookup's subtables with `cut`; whether any subtable is left.
fn cut_lookup<T>(
    lookup: &mut Lookup<T>,
    mut cut: impl FnMut(&mut T) -> Result<bool>,
) -> Result<bool> {
    retain(&mut lookup.subtables, |s| cut(&mut **s))?;
    Ok(!lookup.subtables.is_empty())
}

/// The new number of each lookup that is left, by its old number.
fn lookup_numbers(left: &[bool]) -> Vec<Option<u16>> {
    let mut next = 0u16;
    left.iter()
        .map(|l| {
            l.then(|| {
                let n = next;
                next = next.saturating_add(1);
                n
            })
        })
        .collect()
}

/// Point the lookups that a contextual rule calls at their new numbers,
/// and drop the calls of lookups that are gone.
fn renumber_calls(records: &mut Vec<SequenceLookupRecord>, numbers: &[Option<u16>]) {
    records.retain_mut(|r| {
        match numbers
            .get(usize::from(r.lookup_list_index))
            .copied()
            .flatten()
        {
            Some(n) => {
                r.lookup_list_index = n;
                true
            }
            None => false,
        }
    });
}

fn renumber_context(c: &mut SequenceContext, numbers: &[Option<u16>]) {
    match c {
        SequenceContext::Format1(f) => {
            for set in f.seq_rule_sets.iter_mut().filter_map(|s| s.as_mut()) {
                for rule in set.seq_rules.iter_mut() {
                    renumber_calls(&mut rule.seq_lookup_records, numbers);
                }
            }
        }
        SequenceContext::Format2(f) => {
            for set in f.class_seq_rule_sets.iter_mut().filter_map(|s| s.as_mut()) {
                for rule in set.class_seq_rules.iter_mut() {
                    renumber_calls(&mut rule.seq_lookup_records, numbers);
                }
            }
        }
        SequenceContext::Format3(f) => renumber_calls(&mut f.seq_lookup_records, numbers),
        _ => {}
    }
}

fn renumber_chain(c: &mut ChainedSequenceContext, numbers: &[Option<u16>]) {
    match c {
        ChainedSequenceContext::Format1(f) => {
            for set in f
                .chained_seq_rule_sets
                .iter_mut()
                .filter_map(|s| s.as_mut())
            {
                for rule in set.chained_seq_rules.iter_mut() {
                    renumber_calls(&mut rule.seq_lookup_records, numbers);
                }
            }
        }
        ChainedSequenceContext::Format2(f) => {
            for set in f
                .chained_class_seq_rule_sets
                .iter_mut()
                .filter_map(|s| s.as_mut())
            {
                for rule in set.chained_class_seq_rules.iter_mut() {
                    renumber_calls(&mut rule.seq_lookup_records, numbers);
                }
            }
        }
        ChainedSequenceContext::Format3(f) => renumber_calls(&mut f.seq_lookup_records, numbers),
        _ => {}
    }
}

/// Point the features at the lookups' new numbers, drop the features that
/// are left with no lookup, and point the scripts' languages at the
/// features' new numbers.
fn renumber_features(
    features: &mut NullableOffsetMarker<FeatureList>,
    scripts: &mut NullableOffsetMarker<ScriptList>,
    numbers: &[Option<u16>],
) {
    let Some(list) = features.as_mut() else {
        return;
    };
    let mut feature_numbers = Vec::with_capacity(list.feature_records.len());
    let mut next = 0u16;
    retain(&mut list.feature_records, |record| {
        let feature = &mut *record.feature;
        feature.lookup_list_indices = feature
            .lookup_list_indices
            .iter()
            .filter_map(|i| numbers.get(usize::from(*i)).copied().flatten())
            .collect();
        let keep = !feature.lookup_list_indices.is_empty() || feature.feature_params.is_some();
        feature_numbers.push(keep.then(|| {
            let n = next;
            next = next.saturating_add(1);
            n
        }));
        Ok(keep)
    })
    .unwrap_or(());
    let Some(scripts) = scripts.as_mut() else {
        return;
    };
    let renumber = |lang: &mut LangSys| {
        lang.required_feature_index = match lang.required_feature_index {
            0xFFFF => 0xFFFF,
            i => feature_numbers
                .get(usize::from(i))
                .copied()
                .flatten()
                .unwrap_or(0xFFFF),
        };
        lang.feature_indices = lang
            .feature_indices
            .iter()
            .filter_map(|i| feature_numbers.get(usize::from(*i)).copied().flatten())
            .collect();
    };
    for record in scripts.script_records.iter_mut() {
        let script = &mut *record.script;
        if let Some(lang) = script.default_lang_sys.as_mut() {
            renumber(lang);
        }
        for record in script.lang_sys_records.iter_mut() {
            renumber(&mut record.lang_sys);
        }
    }
}

fn cut_gsub(mut gsub: Gsub, map: &GlyphMap) -> Result<Gsub> {
    if gsub.lookup_list2.is_some() || gsub.feature_list2.is_some() || gsub.script_list2.is_some() {
        return Err(unsupported("GSUB lists with 24-bit offsets"));
    }
    let Some(list) = gsub.lookup_list.as_mut() else {
        return Ok(gsub);
    };
    let mut left = Vec::with_capacity(list.lookups.len());
    for lookup in list.lookups.iter_mut() {
        left.push(cut_substitution(lookup, map)?);
    }
    let numbers = lookup_numbers(&left);
    let mut i = 0;
    list.lookups.retain_mut(|lookup| {
        let keep = left.get(i).copied().unwrap_or(false);
        i += 1;
        if keep {
            match &mut **lookup {
                SubstitutionLookup::Contextual(l) => l
                    .subtables
                    .iter_mut()
                    .for_each(|s| renumber_context(s, &numbers)),
                SubstitutionLookup::ChainContextual(l) => l
                    .subtables
                    .iter_mut()
                    .for_each(|s| renumber_chain(s, &numbers)),
                SubstitutionLookup::Extension(l) => {
                    for s in l.subtables.iter_mut() {
                        match &mut **s {
                            gsub::ExtensionSubtable::Contextual(e) => {
                                renumber_context(&mut e.extension, &numbers)
                            }
                            gsub::ExtensionSubtable::ChainContextual(e) => {
                                renumber_chain(&mut e.extension, &numbers)
                            }
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
        keep
    });
    renumber_features(&mut gsub.feature_list, &mut gsub.script_list, &numbers);
    Ok(gsub)
}

fn cut_substitution(lookup: &mut SubstitutionLookup, map: &GlyphMap) -> Result<bool> {
    match lookup {
        SubstitutionLookup::Single(l) => cut_lookup(l, |s| cut_single_subst(s, map)),
        SubstitutionLookup::Multiple(l) => cut_lookup(l, |s| cut_multiple_subst(s, map)),
        SubstitutionLookup::Alternate(l) => cut_lookup(l, |s| cut_alternate_subst(s, map)),
        SubstitutionLookup::Ligature(l) => cut_lookup(l, |s| cut_ligature_subst(s, map)),
        SubstitutionLookup::Contextual(l) => cut_lookup(l, |s| cut_context(s, map)),
        SubstitutionLookup::ChainContextual(l) => cut_lookup(l, |s| cut_chain(s, map)),
        SubstitutionLookup::Reverse(l) => cut_lookup(l, |s| cut_reverse_subst(s, map)),
        SubstitutionLookup::Extension(l) => cut_lookup(l, |s| match s {
            gsub::ExtensionSubtable::Single(e) => cut_single_subst(&mut e.extension, map),
            gsub::ExtensionSubtable::Multiple(e) => cut_multiple_subst(&mut e.extension, map),
            gsub::ExtensionSubtable::Alternate(e) => cut_alternate_subst(&mut e.extension, map),
            gsub::ExtensionSubtable::Ligature(e) => cut_ligature_subst(&mut e.extension, map),
            gsub::ExtensionSubtable::Contextual(e) => cut_context(&mut e.extension, map),
            gsub::ExtensionSubtable::ChainContextual(e) => cut_chain(&mut e.extension, map),
            gsub::ExtensionSubtable::Reverse(e) => cut_reverse_subst(&mut e.extension, map),
        }),
    }
}

fn cut_single_subst(s: &mut gsub::SingleSubst, map: &GlyphMap) -> Result<bool> {
    let pairs: Vec<(GlyphId16, GlyphId16)> = match s {
        gsub::SingleSubst::Format1(f) => {
            let delta = i32::from(f.delta_glyph_id);
            f.coverage
                .iter()
                .filter_map(|g| {
                    let to = (g.to_u32() as i32 + delta).rem_euclid(0x1_0000) as u32;
                    Some((map.get(g.to_u32())?, map.get(to)?))
                })
                .collect()
        }
        gsub::SingleSubst::Format2(f) => f
            .coverage
            .iter()
            .zip(&f.substitute_glyph_ids)
            .filter_map(|(g, to)| Some((map.get(g.to_u32())?, map.get(to.to_u32())?)))
            .collect(),
        _ => {
            return Err(unsupported(
                "a single substitution with 24-bit glyph numbers",
            ));
        }
    };
    let Some(first) = pairs.first() else {
        return Ok(false);
    };
    let delta = |(from, to): &(GlyphId16, GlyphId16)| to.to_u16().wrapping_sub(from.to_u16());
    let shared = delta(first);
    let coverage: CoverageTable = pairs.iter().map(|p| p.0).collect::<Vec<_>>().into();
    *s = if pairs.iter().all(|p| delta(p) == shared) {
        gsub::SingleSubst::Format1(gsub::SingleSubstFormat1::new(coverage, shared as i16))
    } else {
        gsub::SingleSubst::Format2(gsub::SingleSubstFormat2::new(
            coverage,
            pairs.iter().map(|p| p.1).collect(),
        ))
    };
    Ok(true)
}

fn cut_multiple_subst(s: &mut gsub::MultipleSubst, map: &GlyphMap) -> Result<bool> {
    let gsub::MultipleSubst::Format1(f) = s else {
        return Err(unsupported(
            "a multiple substitution with 24-bit glyph numbers",
        ));
    };
    let mut glyphs = Vec::new();
    let mut sequences = Vec::new();
    for (g, sequence) in f.coverage.iter().zip(&f.sequences) {
        let Some(n) = map.get(g.to_u32()) else {
            continue;
        };
        let Some(to) = sequence
            .substitute_glyph_ids
            .iter()
            .map(|s| map.get(s.to_u32()))
            .collect::<Option<Vec<_>>>()
        else {
            continue;
        };
        glyphs.push(n);
        sequences.push(gsub::Sequence::new(to));
    }
    if glyphs.is_empty() {
        return Ok(false);
    }
    *f = gsub::MultipleSubstFormat1::new(glyphs.into(), sequences);
    Ok(true)
}

fn cut_alternate_subst(s: &mut gsub::AlternateSubst, map: &GlyphMap) -> Result<bool> {
    let gsub::AlternateSubst::Format1(f) = s else {
        return Err(unsupported(
            "an alternate substitution with 24-bit glyph numbers",
        ));
    };
    let mut glyphs = Vec::new();
    let mut sets = Vec::new();
    for (g, set) in f.coverage.iter().zip(&f.alternate_sets) {
        let Some(n) = map.get(g.to_u32()) else {
            continue;
        };
        let alternates: Vec<GlyphId16> = set
            .alternate_glyph_ids
            .iter()
            .filter_map(|a| map.get(a.to_u32()))
            .collect();
        if alternates.is_empty() {
            continue;
        }
        glyphs.push(n);
        sets.push(gsub::AlternateSet::new(alternates));
    }
    if glyphs.is_empty() {
        return Ok(false);
    }
    *f = gsub::AlternateSubstFormat1::new(glyphs.into(), sets);
    Ok(true)
}

fn cut_ligature_subst(s: &mut gsub::LigatureSubst, map: &GlyphMap) -> Result<bool> {
    let gsub::LigatureSubst::Format1(f) = s else {
        return Err(unsupported(
            "a ligature substitution with 24-bit glyph numbers",
        ));
    };
    let mut glyphs = Vec::new();
    let mut sets = Vec::new();
    for (g, set) in f.coverage.iter().zip(&f.ligature_sets) {
        let Some(n) = map.get(g.to_u32()) else {
            continue;
        };
        let ligatures: Vec<gsub::Ligature> = set
            .ligatures
            .iter()
            .filter_map(|l| {
                let glyph = map.get(l.ligature_glyph.to_u32())?;
                let parts = l
                    .component_glyph_ids
                    .iter()
                    .map(|c| map.get(c.to_u32()))
                    .collect::<Option<Vec<_>>>()?;
                Some(gsub::Ligature::new(glyph, parts))
            })
            .collect();
        if ligatures.is_empty() {
            continue;
        }
        glyphs.push(n);
        sets.push(gsub::LigatureSet::new(ligatures));
    }
    if glyphs.is_empty() {
        return Ok(false);
    }
    *f = gsub::LigatureSubstFormat1::new(glyphs.into(), sets);
    Ok(true)
}

fn cut_reverse_subst(s: &mut gsub::ReverseChainSingleSubst, map: &GlyphMap) -> Result<bool> {
    let gsub::ReverseChainSingleSubst::Format1(f) = s else {
        return Err(unsupported(
            "a reverse substitution with 24-bit glyph numbers",
        ));
    };
    let pairs: Vec<(GlyphId16, GlyphId16)> = f
        .coverage
        .iter()
        .zip(&f.substitute_glyph_ids)
        .filter_map(|(g, to)| Some((map.get(g.to_u32())?, map.get(to.to_u32())?)))
        .collect();
    if pairs.is_empty() {
        return Ok(false);
    }
    for c in f
        .backtrack_coverages
        .iter_mut()
        .chain(f.lookahead_coverages.iter_mut())
    {
        let Some(cut) = cut_coverage(c, map) else {
            return Ok(false);
        };
        c.set(cut);
    }
    let glyphs: Vec<GlyphId16> = pairs.iter().map(|p| p.0).collect();
    f.coverage.set(CoverageTable::from(glyphs));
    f.substitute_glyph_ids = pairs.iter().map(|p| p.1).collect();
    Ok(true)
}

fn glyphs_kept(glyphs: &[GlyphId16], map: &GlyphMap) -> Option<Vec<GlyphId16>> {
    glyphs.iter().map(|g| map.get(g.to_u32())).collect()
}

fn cut_context(c: &mut SequenceContext, map: &GlyphMap) -> Result<bool> {
    match c {
        SequenceContext::Format1(f) => {
            let mut glyphs = Vec::new();
            let mut sets = Vec::new();
            for (g, set) in f.coverage.iter().zip(&f.seq_rule_sets) {
                let (Some(n), Some(set)) = (map.get(g.to_u32()), set.as_ref()) else {
                    continue;
                };
                let rules: Vec<SequenceRule> = set
                    .seq_rules
                    .iter()
                    .filter_map(|r| {
                        Some(SequenceRule::new(
                            glyphs_kept(&r.input_sequence, map)?,
                            r.seq_lookup_records.clone(),
                        ))
                    })
                    .collect();
                if rules.is_empty() {
                    continue;
                }
                glyphs.push(n);
                sets.push(Some(SequenceRuleSet::new(rules)));
            }
            if glyphs.is_empty() {
                return Ok(false);
            }
            *f = SequenceContextFormat1::new(glyphs.into(), sets);
            Ok(true)
        }
        SequenceContext::Format2(f) => {
            let Some(coverage) = cut_coverage(&f.coverage, map) else {
                return Ok(false);
            };
            f.coverage.set(coverage);
            let classes = cut_class_def(&f.class_def, map);
            f.class_def.set(classes);
            Ok(true)
        }
        SequenceContext::Format3(f) => {
            for c in f.coverages.iter_mut() {
                let Some(cut) = cut_coverage(c, map) else {
                    return Ok(false);
                };
                c.set(cut);
            }
            Ok(true)
        }
        _ => Err(unsupported("a contextual rule with 24-bit glyph numbers")),
    }
}

fn cut_chain(c: &mut ChainedSequenceContext, map: &GlyphMap) -> Result<bool> {
    match c {
        ChainedSequenceContext::Format1(f) => {
            let mut glyphs = Vec::new();
            let mut sets = Vec::new();
            for (g, set) in f.coverage.iter().zip(&f.chained_seq_rule_sets) {
                let (Some(n), Some(set)) = (map.get(g.to_u32()), set.as_ref()) else {
                    continue;
                };
                let rules: Vec<ChainedSequenceRule> = set
                    .chained_seq_rules
                    .iter()
                    .filter_map(|r| {
                        Some(ChainedSequenceRule::new(
                            glyphs_kept(&r.backtrack_sequence, map)?,
                            glyphs_kept(&r.input_sequence, map)?,
                            glyphs_kept(&r.lookahead_sequence, map)?,
                            r.seq_lookup_records.clone(),
                        ))
                    })
                    .collect();
                if rules.is_empty() {
                    continue;
                }
                glyphs.push(n);
                sets.push(Some(ChainedSequenceRuleSet::new(rules)));
            }
            if glyphs.is_empty() {
                return Ok(false);
            }
            *f = ChainedSequenceContextFormat1::new(glyphs.into(), sets);
            Ok(true)
        }
        ChainedSequenceContext::Format2(f) => {
            let Some(coverage) = cut_coverage(&f.coverage, map) else {
                return Ok(false);
            };
            f.coverage.set(coverage);
            let backtrack = cut_class_def(&f.backtrack_class_def, map);
            let input = cut_class_def(&f.input_class_def, map);
            let lookahead = cut_class_def(&f.lookahead_class_def, map);
            f.backtrack_class_def.set(backtrack);
            f.input_class_def.set(input);
            f.lookahead_class_def.set(lookahead);
            // The rule sets stay: they name classes, and every kept glyph
            // keeps its class.
            Ok(true)
        }
        ChainedSequenceContext::Format3(f) => {
            for c in f
                .backtrack_coverages
                .iter_mut()
                .chain(f.input_coverages.iter_mut())
                .chain(f.lookahead_coverages.iter_mut())
            {
                let Some(cut) = cut_coverage(c, map) else {
                    return Ok(false);
                };
                c.set(cut);
            }
            Ok(true)
        }
        _ => Err(unsupported(
            "a chained contextual rule with 24-bit glyph numbers",
        )),
    }
}

fn cut_gpos(mut gpos: Gpos, map: &GlyphMap) -> Result<Gpos> {
    if gpos.lookup_list2.is_some() || gpos.feature_list2.is_some() || gpos.script_list2.is_some() {
        return Err(unsupported("GPOS lists with 24-bit offsets"));
    }
    let Some(list) = gpos.lookup_list.as_mut() else {
        return Ok(gpos);
    };
    let mut left = Vec::with_capacity(list.lookups.len());
    for lookup in list.lookups.iter_mut() {
        left.push(cut_position(lookup, map)?);
    }
    let numbers = lookup_numbers(&left);
    let mut i = 0;
    list.lookups.retain_mut(|lookup| {
        let keep = left.get(i).copied().unwrap_or(false);
        i += 1;
        if keep {
            match &mut **lookup {
                PositionLookup::Contextual(l) => l
                    .subtables
                    .iter_mut()
                    .for_each(|s| renumber_context(s, &numbers)),
                PositionLookup::ChainContextual(l) => l
                    .subtables
                    .iter_mut()
                    .for_each(|s| renumber_chain(s, &numbers)),
                PositionLookup::Extension(l) => {
                    for s in l.subtables.iter_mut() {
                        match &mut **s {
                            gpos::ExtensionSubtable::Contextual(e) => {
                                renumber_context(&mut e.extension, &numbers)
                            }
                            gpos::ExtensionSubtable::ChainContextual(e) => {
                                renumber_chain(&mut e.extension, &numbers)
                            }
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
        keep
    });
    renumber_features(&mut gpos.feature_list, &mut gpos.script_list, &numbers);
    Ok(gpos)
}

fn cut_position(lookup: &mut PositionLookup, map: &GlyphMap) -> Result<bool> {
    match lookup {
        PositionLookup::Single(l) => cut_lookup(l, |s| cut_single_pos(s, map)),
        PositionLookup::Pair(l) => cut_lookup(l, |s| cut_pair_pos(s, map)),
        PositionLookup::Cursive(l) => cut_lookup(l, |s| cut_cursive_pos(s, map)),
        PositionLookup::MarkToBase(l) => cut_lookup(l, |s| cut_mark_base(s, map)),
        PositionLookup::MarkToLig(l) => cut_lookup(l, |s| cut_mark_ligature(s, map)),
        PositionLookup::MarkToMark(l) => cut_lookup(l, |s| cut_mark_mark(s, map)),
        PositionLookup::Contextual(l) => cut_lookup(l, |s| cut_context(s, map)),
        PositionLookup::ChainContextual(l) => cut_lookup(l, |s| cut_chain(s, map)),
        PositionLookup::Extension(l) => cut_lookup(l, |s| match s {
            gpos::ExtensionSubtable::Single(e) => cut_single_pos(&mut e.extension, map),
            gpos::ExtensionSubtable::Pair(e) => cut_pair_pos(&mut e.extension, map),
            gpos::ExtensionSubtable::Cursive(e) => cut_cursive_pos(&mut e.extension, map),
            gpos::ExtensionSubtable::MarkToBase(e) => cut_mark_base(&mut e.extension, map),
            gpos::ExtensionSubtable::MarkToLig(e) => cut_mark_ligature(&mut e.extension, map),
            gpos::ExtensionSubtable::MarkToMark(e) => cut_mark_mark(&mut e.extension, map),
            gpos::ExtensionSubtable::Contextual(e) => cut_context(&mut e.extension, map),
            gpos::ExtensionSubtable::ChainContextual(e) => cut_chain(&mut e.extension, map),
        }),
    }
}

fn cut_single_pos(s: &mut gpos::SinglePos, map: &GlyphMap) -> Result<bool> {
    match s {
        gpos::SinglePos::Format1(f) => {
            let Some(coverage) = cut_coverage(&f.coverage, map) else {
                return Ok(false);
            };
            f.coverage.set(coverage);
            Ok(true)
        }
        gpos::SinglePos::Format2(f) => {
            let (glyphs, places) = kept_coverage(&f.coverage, map);
            if glyphs.is_empty() {
                return Ok(false);
            }
            let values = at_places(&f.value_records, &places)?;
            f.coverage.set(CoverageTable::from(glyphs));
            f.value_records = values;
            Ok(true)
        }
        _ => Err(unsupported("a single position with 24-bit glyph numbers")),
    }
}

fn cut_pair_pos(s: &mut gpos::PairPos, map: &GlyphMap) -> Result<bool> {
    match s {
        gpos::PairPos::Format1(f) => {
            let mut glyphs = Vec::new();
            let mut sets = Vec::new();
            for (g, set) in f.coverage.iter().zip(&f.pair_sets) {
                let Some(n) = map.get(g.to_u32()) else {
                    continue;
                };
                let records: Vec<gpos::PairValueRecord> = set
                    .pair_value_records
                    .iter()
                    .filter_map(|r| {
                        let second = map.get(r.second_glyph.to_u32())?;
                        let mut r = r.clone();
                        r.second_glyph = second;
                        Some(r)
                    })
                    .collect();
                if records.is_empty() {
                    continue;
                }
                glyphs.push(n);
                sets.push(gpos::PairSet::new(records));
            }
            if glyphs.is_empty() {
                return Ok(false);
            }
            f.coverage.set(CoverageTable::from(glyphs));
            f.pair_sets = sets.into_iter().map(OffsetMarker::new).collect();
            Ok(true)
        }
        gpos::PairPos::Format2(f) => {
            let Some(coverage) = cut_coverage(&f.coverage, map) else {
                return Ok(false);
            };
            let (first, first_old) = compact_class_def(&f.class_def1, map);
            let (second, second_old) = compact_class_def(&f.class_def2, map);
            let mut records = Vec::with_capacity(first_old.len());
            for old in &first_old {
                let row = f
                    .class1_records
                    .get(usize::from(*old))
                    .ok_or_else(|| bad("a kerning matrix has fewer rows than its classes"))?;
                let places: Vec<usize> = second_old.iter().map(|c| usize::from(*c)).collect();
                records.push(gpos::Class1Record::new(at_places(
                    &row.class2_records,
                    &places,
                )?));
            }
            f.coverage.set(coverage);
            f.class_def1.set(first);
            f.class_def2.set(second);
            f.class1_records = records;
            Ok(true)
        }
        _ => Err(unsupported("a pair position with 24-bit glyph numbers")),
    }
}

fn cut_cursive_pos(s: &mut gpos::CursivePos, map: &GlyphMap) -> Result<bool> {
    let gpos::CursivePos::Format1(f) = s else {
        return Err(unsupported("a cursive position with 24-bit glyph numbers"));
    };
    let (glyphs, places) = kept_coverage(&f.coverage, map);
    if glyphs.is_empty() {
        return Ok(false);
    }
    let records = at_places(&f.entry_exit_record, &places)?;
    f.coverage.set(CoverageTable::from(glyphs));
    f.entry_exit_record = records;
    Ok(true)
}

fn cut_mark_base(s: &mut gpos::MarkBasePos, map: &GlyphMap) -> Result<bool> {
    let gpos::MarkBasePos::Format1(f) = s else {
        return Err(unsupported("a mark position with 24-bit glyph numbers"));
    };
    let (marks, mark_places) = kept_coverage(&f.mark_coverage, map);
    let (bases, base_places) = kept_coverage(&f.base_coverage, map);
    if marks.is_empty() || bases.is_empty() {
        return Ok(false);
    }
    let (mark_records, classes) = cut_marks(&f.mark_array.mark_records, &mark_places)?;
    let base_records = at_places(&f.base_array.base_records, &base_places)?
        .into_iter()
        .map(|mut r| {
            r.base_anchors = by_class(&r.base_anchors, &classes)?;
            Ok(r)
        })
        .collect::<Result<Vec<_>>>()?;
    f.mark_coverage.set(CoverageTable::from(marks));
    f.base_coverage.set(CoverageTable::from(bases));
    f.mark_array.mark_records = mark_records;
    f.base_array.base_records = base_records;
    Ok(true)
}

/// The kept marks' records, their classes numbered again without gaps, and
/// the old number of each new class.
fn cut_marks(
    records: &[gpos::MarkRecord],
    places: &[usize],
) -> Result<(Vec<gpos::MarkRecord>, Vec<u16>)> {
    let kept = at_places(records, places)?;
    let (new, old) = compact_mark_classes(kept.iter().map(|r| r.mark_class));
    let kept = kept
        .into_iter()
        .map(|mut r| {
            r.mark_class = new.get(&r.mark_class).copied().unwrap_or(0);
            r
        })
        .collect();
    Ok((kept, old))
}

/// The anchors of the classes in `classes` (old numbers), in that order.
fn by_class<T: Clone>(anchors: &[T], classes: &[u16]) -> Result<Vec<T>> {
    let places: Vec<usize> = classes.iter().map(|c| usize::from(*c)).collect();
    at_places(anchors, &places)
}

fn cut_mark_ligature(s: &mut gpos::MarkLigPos, map: &GlyphMap) -> Result<bool> {
    let gpos::MarkLigPos::Format1(f) = s else {
        return Err(unsupported("a mark position with 24-bit glyph numbers"));
    };
    let (marks, mark_places) = kept_coverage(&f.mark_coverage, map);
    let (ligatures, ligature_places) = kept_coverage(&f.ligature_coverage, map);
    if marks.is_empty() || ligatures.is_empty() {
        return Ok(false);
    }
    let (mark_records, classes) = cut_marks(&f.mark_array.mark_records, &mark_places)?;
    let attaches = at_places(&f.ligature_array.ligature_attaches, &ligature_places)?
        .into_iter()
        .map(|attach| {
            let components = attach
                .component_records
                .iter()
                .map(|c| {
                    let mut c = c.clone();
                    c.ligature_anchors = by_class(&c.ligature_anchors, &classes)?;
                    Ok(c)
                })
                .collect::<Result<Vec<_>>>()?;
            Ok(gpos::LigatureAttach::new(components))
        })
        .collect::<Result<Vec<_>>>()?;
    f.mark_coverage.set(CoverageTable::from(marks));
    f.ligature_coverage.set(CoverageTable::from(ligatures));
    f.mark_array.mark_records = mark_records;
    f.ligature_array.ligature_attaches = attaches.into_iter().map(OffsetMarker::new).collect();
    Ok(true)
}

fn cut_mark_mark(s: &mut gpos::MarkMarkPos, map: &GlyphMap) -> Result<bool> {
    let gpos::MarkMarkPos::Format1(f) = s else {
        return Err(unsupported("a mark position with 24-bit glyph numbers"));
    };
    let (marks, mark_places) = kept_coverage(&f.mark1_coverage, map);
    let (bases, base_places) = kept_coverage(&f.mark2_coverage, map);
    if marks.is_empty() || bases.is_empty() {
        return Ok(false);
    }
    let (mark_records, classes) = cut_marks(&f.mark1_array.mark_records, &mark_places)?;
    let base_records = at_places(&f.mark2_array.mark2_records, &base_places)?
        .into_iter()
        .map(|mut r| {
            r.mark2_anchors = by_class(&r.mark2_anchors, &classes)?;
            Ok(r)
        })
        .collect::<Result<Vec<_>>>()?;
    f.mark1_coverage.set(CoverageTable::from(marks));
    f.mark2_coverage.set(CoverageTable::from(bases));
    f.mark1_array.mark_records = mark_records;
    f.mark2_array.mark2_records = base_records;
    Ok(true)
}

fn cut_gdef(mut gdef: Gdef, map: &GlyphMap) -> Result<Gdef> {
    if gdef.glyph_class_def2.is_some()
        || gdef.attach_list2.is_some()
        || gdef.lig_caret_list2.is_some()
        || gdef.mark_attach_class_def2.is_some()
        || gdef.mark_glyph_sets_def2.is_some()
    {
        return Err(unsupported("GDEF with 24-bit offsets"));
    }
    if let Some(classes) = gdef.glyph_class_def.as_mut() {
        *classes = cut_class_def(classes, map);
    }
    if let Some(classes) = gdef.mark_attach_class_def.as_mut() {
        *classes = cut_class_def(classes, map);
    }
    let attach = match gdef.attach_list.as_mut() {
        Some(list) => {
            let (glyphs, places) = kept_coverage(&list.coverage, map);
            if glyphs.is_empty() {
                false
            } else {
                list.attach_points = at_places(&list.attach_points, &places)?;
                list.coverage.set(CoverageTable::from(glyphs));
                true
            }
        }
        None => true,
    };
    if !attach {
        gdef.attach_list.clear();
    }
    let carets = match gdef.lig_caret_list.as_mut() {
        Some(list) => {
            let (glyphs, places) = kept_coverage(&list.coverage, map);
            if glyphs.is_empty() {
                false
            } else {
                list.lig_glyphs = at_places(&list.lig_glyphs, &places)?;
                list.coverage.set(CoverageTable::from(glyphs));
                true
            }
        }
        None => true,
    };
    if !carets {
        gdef.lig_caret_list.clear();
    }
    if let Some(sets) = gdef.mark_glyph_sets_def.as_mut() {
        // Every set stays, so the lookups that name a set by its number
        // still find it, even when none of its marks is kept.
        for c in sets.coverages.iter_mut() {
            let (glyphs, _) = kept_coverage(c, map);
            c.set(CoverageTable::from(glyphs));
        }
    }
    Ok(gdef)
}

// ---------------------------------------------------------------------------
// Bytes.

fn u16_at(data: &[u8], at: usize) -> Result<u16> {
    data.get(at..at + 2)
        .map(|b| u16::from_be_bytes([b[0], b[1]]))
        .ok_or_else(|| bad("a table is shorter than its fields"))
}

fn i16_at(data: &[u8], at: usize) -> Result<i16> {
    u16_at(data, at).map(|v| v as i16)
}

fn u32_at(data: &[u8], at: usize) -> Result<u32> {
    data.get(at..at + 4)
        .map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
        .ok_or_else(|| bad("a table is shorter than its fields"))
}

fn put_u16(data: &mut [u8], at: usize, value: u16) -> Result<()> {
    data.get_mut(at..at + 2)
        .ok_or_else(|| bad("a table is shorter than its fields"))?
        .copy_from_slice(&value.to_be_bytes());
    Ok(())
}

fn bad(what: &str) -> Error {
    Error::new(
        ErrorCode::Format,
        format!("the built font could not be cut down: {what}"),
    )
}

fn unsupported(what: &str) -> Error {
    Error::new(
        ErrorCode::Validation,
        format!("the font cannot be cut down for the web: it holds {what}, which the cut does not rewrite"),
    )
    .with_hint("`font release` writes the whole font as WOFF2; serve that file instead.")
}

fn too_big() -> Error {
    Error::new(
        ErrorCode::Format,
        "the cut font is too big for a TrueType font",
    )
}

fn read_error(e: read_fonts::ReadError) -> Error {
    Error::new(
        ErrorCode::Format,
        format!("could not read the built font: {e}"),
    )
}

fn write_error(table: &str, e: impl std::fmt::Display) -> Error {
    Error::new(ErrorCode::Internal, format!("could not write {table}: {e}"))
}
