//! One cursive lookup per join height.
//!
//! A joined font meets at two heights (`loveletter_font::cursive::JoinStyle`,
//! low and high). Every glyph that joins carries an `entry` anchor at the
//! height where it is entered, and an `exit` anchor at the height where it
//! leaves. The compiler writes `curs` from those anchors as one lookup. A
//! cursive lookup attaches the exit of one glyph to the entry of the next,
//! whatever their heights: the text engine moves the second glyph up or
//! down until the two meet. With `calt` on, that never happens, because
//! `calt` picks each letter's form so that it is entered at the height where
//! the letter before it leaves. But a reader can switch `calt` off (an app's
//! typography panel, CSS `font-feature-settings`). Then the letters stand in
//! their plain forms. Take a letter drawn to join, entered low and leaving
//! high, followed by another such letter. The second letter is lifted by the
//! difference between the two heights, and every letter after it is lifted
//! with it.
//!
//! So the built font's `curs` is split by height. Each cursive lookup
//! becomes one lookup for each height that its anchors are at, and holds
//! the entries and the exits at that height. An exit and an entry attach
//! only when they are in the same lookup, at the same height. That is the
//! only join that the font draws. With `calt` on, every pair that attached
//! still attaches, in the lookup of its height, to the same place. Either
//! way, a glyph is attached to the one before it once, and its advance comes
//! to its exit less its entry in either order. With `calt` off, the letters
//! whose heights do not meet are simply set side by side on the baseline.
//!
//! A joined font's anchors are grouped by level, not by exact height. Each
//! anchor falls in the band of its level (low, middle, high; see
//! `loveletter_font::cursive::JoinBands`) and is set on that level's
//! height. Take an exit a few units off its plug: a letter whose exit ink is
//! drawn a little high, or an anchor moved by hand. That exit is still in
//! its level's lookup and attaches. The letter after it is not lifted by the
//! few units either. A font that this tool does not join keeps its anchors
//! where they are drawn, and is grouped by exact height.
//!
//! In a variable font, the heights are compared at the default location.
//! Each master's interface moves every anchor at a given height together.

use std::collections::{BTreeMap, BTreeSet};

use loveletter_font::cursive::JoinBands;
use loveletter_font::{Error, ErrorCode, Result};
use read_fonts::types::GlyphId16;
use read_fonts::{FontRef, TableProvider};
use write_fonts::from_obj::ToOwnedTable;
use write_fonts::tables::gpos::{
    AnchorTable, CursivePos, CursivePosFormat1, EntryExitRecord, ExtensionPosFormat1,
    ExtensionSubtable, Gpos, PositionLookup,
};
use write_fonts::tables::layout::{
    ChainedSequenceContext, CoverageTable, Lookup, SequenceContext, SequenceLookupRecord,
};
use write_fonts::{NullableOffsetMarker, OffsetMarker};

/// The cursive lookup type: the number that an extension lookup uses to name
/// what it wraps.
const CURSIVE_LOOKUP_TYPE: u16 = 3;

/// `ttf` with each cursive lookup that attaches at more than one height
/// split into one lookup per height. Every lookup index that pointed at it
/// then points at all of its parts, in order. With `bands` (a joined font),
/// the heights are the bands' heights, and every anchor is set on its band's
/// height. A font with no lookup to split and no anchor to move is returned
/// as it is.
pub(crate) fn split(ttf: &[u8], bands: Option<&JoinBands>) -> Result<Vec<u8>> {
    let font = FontRef::new(ttf).map_err(read_error)?;
    let Ok(gpos) = font.gpos() else {
        return Ok(ttf.to_vec());
    };
    let mut gpos: Gpos = gpos.to_owned_table();
    let Some(lookup_list) = gpos.lookup_list.as_mut() else {
        return Ok(ttf.to_vec());
    };

    // Each old lookup index -> the indices of the lookups that it became.
    let old = std::mem::take(&mut lookup_list.lookups);
    let mut became: Vec<Vec<u16>> = Vec::with_capacity(old.len());
    let mut lookups: Vec<OffsetMarker<PositionLookup>> = Vec::with_capacity(old.len());
    let mut any_split = false;
    for lookup in old {
        let (parts, changed) = by_height(lookup.into_inner(), bands);
        any_split |= changed;
        let first = lookups.len();
        lookups.extend(parts.into_iter().map(OffsetMarker::new));
        let indices = (first..lookups.len())
            .map(u16::try_from)
            .collect::<std::result::Result<Vec<u16>, _>>()
            .map_err(|_| {
                Error::new(
                    ErrorCode::Internal,
                    "splitting the cursive joins by height makes more lookups than GPOS can hold",
                )
            })?;
        became.push(indices);
    }
    if !any_split {
        return Ok(ttf.to_vec());
    }
    lookup_list.lookups = lookups;

    let remap = |indices: &mut Vec<u16>| {
        *indices = indices
            .iter()
            .flat_map(|&i| {
                became
                    .get(usize::from(i))
                    .cloned()
                    .unwrap_or_else(|| vec![i])
            })
            .collect();
    };
    let remap_records = |records: &mut Vec<SequenceLookupRecord>| {
        *records = records
            .iter()
            .flat_map(|r| {
                became
                    .get(usize::from(r.lookup_list_index))
                    .cloned()
                    .unwrap_or_else(|| vec![r.lookup_list_index])
                    .into_iter()
                    .map(|i| SequenceLookupRecord::new(r.sequence_index, i))
            })
            .collect();
    };
    if let Some(feature_list) = gpos.feature_list.as_mut() {
        for record in &mut feature_list.feature_records {
            remap(&mut record.feature.lookup_list_indices);
        }
    }
    if let Some(variations) = gpos.feature_variations.as_mut() {
        for record in &mut variations.feature_variation_records {
            if let Some(substitution) = record.feature_table_substitution.as_mut() {
                for s in &mut substitution.substitutions {
                    remap(&mut s.alternate_feature.lookup_list_indices);
                }
            }
        }
    }
    for lookup in gpos
        .lookup_list
        .as_mut()
        .map(|l| l.lookups.iter_mut())
        .into_iter()
        .flatten()
    {
        match &mut **lookup {
            PositionLookup::Contextual(l) => {
                for sub in &mut l.subtables {
                    remap_sequence(sub, &remap_records);
                }
            }
            PositionLookup::ChainContextual(l) => {
                for sub in &mut l.subtables {
                    remap_chained(sub, &remap_records);
                }
            }
            PositionLookup::Extension(l) => {
                for sub in &mut l.subtables {
                    match &mut **sub {
                        ExtensionSubtable::Contextual(e) => {
                            remap_sequence(&mut e.extension, &remap_records);
                        }
                        ExtensionSubtable::ChainContextual(e) => {
                            remap_chained(&mut e.extension, &remap_records);
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }

    let mut builder = write_fonts::FontBuilder::new();
    builder
        .add_table(&gpos)
        .map_err(|e| Error::new(ErrorCode::Internal, format!("could not write GPOS: {e}")))?;
    Ok(builder.copy_missing_tables(font).build())
}

/// The lookups that `lookup` becomes, and whether that changed it. A lookup
/// stays itself, unless it is a cursive lookup whose anchors are at more
/// than one height (or off their band's height). Such a lookup becomes one
/// lookup per height, lowest first. An extension lookup that wraps cursive
/// subtables stays an extension.
fn by_height(lookup: PositionLookup, bands: Option<&JoinBands>) -> (Vec<PositionLookup>, bool) {
    match lookup {
        PositionLookup::Cursive(l) => {
            let tables: Option<Vec<&CursivePosFormat1>> = l
                .subtables
                .iter()
                .map(|s| match &**s {
                    CursivePos::Format1(table) => Some(table),
                    CursivePos::Format2(_) => None,
                })
                .collect();
            let Some(parts) = tables
                .as_deref()
                .and_then(|tables| parts_by_height(tables, bands))
            else {
                return (vec![PositionLookup::Cursive(l)], false);
            };
            let parts = parts
                .into_iter()
                .map(|part| PositionLookup::Cursive(lookup_of(&l, CursivePos::Format1(part))))
                .collect();
            (parts, true)
        }
        PositionLookup::Extension(l) => {
            let tables: Option<Vec<&CursivePosFormat1>> = l
                .subtables
                .iter()
                .map(|s| match &**s {
                    ExtensionSubtable::Cursive(e) => match &*e.extension {
                        CursivePos::Format1(table) => Some(table),
                        CursivePos::Format2(_) => None,
                    },
                    _ => None,
                })
                .collect();
            let Some(parts) = tables
                .as_deref()
                .and_then(|tables| parts_by_height(tables, bands))
            else {
                return (vec![PositionLookup::Extension(l)], false);
            };
            let parts = parts
                .into_iter()
                .map(|part| {
                    PositionLookup::Extension(lookup_of(
                        &l,
                        ExtensionSubtable::Cursive(ExtensionPosFormat1::new(
                            CURSIVE_LOOKUP_TYPE,
                            CursivePos::Format1(part),
                        )),
                    ))
                })
                .collect();
            (parts, true)
        }
        other => (vec![other], false),
    }
}

/// A lookup holding `subtable` alone, with `like`'s flags.
fn lookup_of<T: Default, U>(like: &Lookup<U>, subtable: T) -> Lookup<T> {
    let mut lookup = Lookup::new(like.lookup_flag, vec![subtable]);
    lookup.mark_filtering_set = like.mark_filtering_set;
    lookup
}

/// The anchors of one lookup's cursive subtables, one subtable for each
/// height that they are at, lowest first. `None` when they are all at one
/// height (or there are none) and none moves onto its band's height, so the
/// lookup stays as it is. With `bands`, an anchor's height is its band's
/// height, and the anchor is set there. A glyph that two subtables cover
/// takes its anchors from the first, as a text engine does.
fn parts_by_height(
    tables: &[&CursivePosFormat1],
    bands: Option<&JoinBands>,
) -> Option<Vec<CursivePosFormat1>> {
    type Anchors = (Option<AnchorTable>, Option<AnchorTable>);
    let mut seen: BTreeSet<GlyphId16> = BTreeSet::new();
    let mut by_height: BTreeMap<i16, BTreeMap<GlyphId16, Anchors>> = BTreeMap::new();
    let mut moved = false;
    let mut on_band = |anchor: &AnchorTable| -> (i16, AnchorTable) {
        let snapped = on_band(anchor, bands);
        moved |= height(&snapped) != height(anchor);
        (height(&snapped), snapped)
    };
    for table in tables {
        for (gid, record) in table.coverage.iter().zip(&table.entry_exit_record) {
            // A cursive subtable covers 16-bit glyph ids; a wider id cannot be in it.
            let Ok(gid) = u16::try_from(gid.to_u32()).map(GlyphId16::new) else {
                continue;
            };
            if !seen.insert(gid) {
                continue;
            }
            if let Some(entry) = record.entry_anchor.as_ref() {
                let (at, entry) = on_band(entry);
                let at = by_height.entry(at).or_default();
                at.entry(gid).or_default().0 = Some(entry);
            }
            if let Some(exit) = record.exit_anchor.as_ref() {
                let (at, exit) = on_band(exit);
                let at = by_height.entry(at).or_default();
                at.entry(gid).or_default().1 = Some(exit);
            }
        }
    }
    if by_height.len() < 2 && !moved {
        return None;
    }
    Some(
        by_height
            .into_values()
            .map(|glyphs| {
                let coverage: CoverageTable = glyphs.keys().copied().collect();
                let records = glyphs
                    .into_values()
                    .map(|(entry, exit)| EntryExitRecord {
                        entry_anchor: NullableOffsetMarker::new(entry),
                        exit_anchor: NullableOffsetMarker::new(exit),
                    })
                    .collect();
                CursivePosFormat1::new(coverage, records)
            })
            .collect(),
    )
}

/// `anchor` set on its band's height, with `bands`; as it is without.
fn on_band(anchor: &AnchorTable, bands: Option<&JoinBands>) -> AnchorTable {
    let Some(bands) = bands else {
        return anchor.clone();
    };
    let snapped = bands.snapped(f64::from(height(anchor))).round();
    // A band's height is a height in the font, well inside `i16`.
    let y = snapped.clamp(f64::from(i16::MIN), f64::from(i16::MAX)) as i16;
    let mut anchor = anchor.clone();
    match &mut anchor {
        AnchorTable::Format1(a) => a.y_coordinate = y,
        AnchorTable::Format2(a) => a.y_coordinate = y,
        AnchorTable::Format3(a) => a.y_coordinate = y,
    }
    anchor
}

/// The height an anchor is at, at the default location.
fn height(anchor: &AnchorTable) -> i16 {
    match anchor {
        AnchorTable::Format1(a) => a.y_coordinate,
        AnchorTable::Format2(a) => a.y_coordinate,
        AnchorTable::Format3(a) => a.y_coordinate,
    }
}

fn remap_sequence(context: &mut SequenceContext, remap: &dyn Fn(&mut Vec<SequenceLookupRecord>)) {
    match context {
        SequenceContext::Format1(f) => {
            for set in f.seq_rule_sets.iter_mut().filter_map(|s| s.as_mut()) {
                for rule in &mut set.seq_rules {
                    remap(&mut rule.seq_lookup_records);
                }
            }
        }
        SequenceContext::Format2(f) => {
            for set in f.class_seq_rule_sets.iter_mut().filter_map(|s| s.as_mut()) {
                for rule in &mut set.class_seq_rules {
                    remap(&mut rule.seq_lookup_records);
                }
            }
        }
        SequenceContext::Format3(f) => remap(&mut f.seq_lookup_records),
        // Formats 4 to 6 are the newer, larger layouts; fontc writes 1 to 3.
        _ => {}
    }
}

fn remap_chained(
    context: &mut ChainedSequenceContext,
    remap: &dyn Fn(&mut Vec<SequenceLookupRecord>),
) {
    match context {
        ChainedSequenceContext::Format1(f) => {
            for set in f
                .chained_seq_rule_sets
                .iter_mut()
                .filter_map(|s| s.as_mut())
            {
                for rule in &mut set.chained_seq_rules {
                    remap(&mut rule.seq_lookup_records);
                }
            }
        }
        ChainedSequenceContext::Format2(f) => {
            for set in f
                .chained_class_seq_rule_sets
                .iter_mut()
                .filter_map(|s| s.as_mut())
            {
                for rule in &mut set.chained_class_seq_rules {
                    remap(&mut rule.seq_lookup_records);
                }
            }
        }
        ChainedSequenceContext::Format3(f) => remap(&mut f.seq_lookup_records),
        _ => {}
    }
}

fn read_error(e: read_fonts::ReadError) -> Error {
    Error::new(
        ErrorCode::Internal,
        format!("could not read the built font: {e}"),
    )
}

// Why not the CLI or the UI: loveletter's feature code writes no positioning rules. So no
// font that a command builds holds a contextual GPOS lookup, or an extension lookup whose
// indices the split must follow; these tests build such tables by hand.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]
    use super::*;
    use read_fonts::types::Tag;
    use write_fonts::tables::gpos::{
        PositionChainContext, PositionLookupList, SinglePos, ValueRecord,
    };
    use write_fonts::tables::layout::{
        ChainedSequenceRule, ChainedSequenceRuleSet, Feature, FeatureList, FeatureRecord,
        LookupFlag, ScriptList,
    };

    fn gid(n: u16) -> GlyphId16 {
        GlyphId16::new(n)
    }

    fn at(x: i16, y: i16) -> Option<AnchorTable> {
        Some(AnchorTable::format_1(x, y))
    }

    /// Glyph 1 entered low and leaving high, 2 low through, 3 entered high.
    fn two_heights() -> CursivePosFormat1 {
        CursivePosFormat1::new(
            [gid(1), gid(2), gid(3)].into_iter().collect(),
            vec![
                EntryExitRecord::new(at(0, 30), at(300, 470)),
                EntryExitRecord::new(at(0, 30), at(300, 30)),
                EntryExitRecord::new(at(0, 470), None),
            ],
        )
    }

    fn built(gpos: &Gpos) -> Vec<u8> {
        let mut builder = write_fonts::FontBuilder::new();
        builder.add_table(gpos).unwrap();
        builder.build()
    }

    fn read_back(ttf: &[u8]) -> Gpos {
        FontRef::new(ttf).unwrap().gpos().unwrap().to_owned_table()
    }

    fn records(records: &[SequenceLookupRecord]) -> Vec<(u16, u16)> {
        records
            .iter()
            .map(|r| (r.sequence_index, r.lookup_list_index))
            .collect()
    }

    #[test]
    fn each_height_gets_its_own_lookup_and_every_index_follows() {
        let flag = LookupFlag::IGNORE_MARKS;
        let lookups = vec![
            // 0: cursive at two heights.
            PositionLookup::Cursive(Lookup::new(flag, vec![CursivePos::Format1(two_heights())])),
            // 1: the same, wrapped in an extension.
            PositionLookup::Extension(Lookup::new(
                flag,
                vec![ExtensionSubtable::Cursive(ExtensionPosFormat1::new(
                    CURSIVE_LOOKUP_TYPE,
                    CursivePos::Format1(two_heights()),
                ))],
            )),
            // 2: a lookup that the contextual ones call.
            PositionLookup::Single(Lookup::new(
                LookupFlag::empty(),
                vec![SinglePos::format_1(
                    [gid(1)].into_iter().collect(),
                    ValueRecord::new().with_x_advance(10),
                )],
            )),
            // 3: calls 2, then 0.
            PositionLookup::Contextual(Lookup::new(
                LookupFlag::empty(),
                vec![
                    SequenceContext::format_3(
                        vec![[gid(1)].into_iter().collect()],
                        vec![
                            SequenceLookupRecord::new(0, 2),
                            SequenceLookupRecord::new(0, 0),
                        ],
                    )
                    .into(),
                ],
            )),
            // 4: calls 1.
            PositionLookup::ChainContextual(Lookup::new(
                LookupFlag::empty(),
                vec![PositionChainContext::from(
                    ChainedSequenceContext::format_1(
                        [gid(1)].into_iter().collect(),
                        vec![Some(ChainedSequenceRuleSet::new(vec![
                            ChainedSequenceRule::new(
                                vec![],
                                vec![],
                                vec![],
                                vec![SequenceLookupRecord::new(0, 1)],
                            ),
                        ]))],
                    ),
                )],
            )),
        ];
        let features = FeatureList::new(vec![
            FeatureRecord::new(Tag::new(b"curs"), Feature::new(None, vec![0, 1])),
            FeatureRecord::new(Tag::new(b"kern"), Feature::new(None, vec![2, 3, 4])),
        ]);
        let gpos = Gpos::new(
            ScriptList::default(),
            features,
            PositionLookupList::new(lookups),
        );

        let gpos = read_back(&split(&built(&gpos), None).unwrap());
        let lookups: Vec<&PositionLookup> = gpos
            .lookup_list
            .as_ref()
            .unwrap()
            .lookups
            .iter()
            .map(|l| &**l)
            .collect();
        assert_eq!(lookups.len(), 7);
        let indices: Vec<Vec<u16>> = gpos
            .feature_list
            .as_ref()
            .unwrap()
            .feature_records
            .iter()
            .map(|r| r.feature.lookup_list_indices.clone())
            .collect();
        assert_eq!(indices, [vec![0, 1, 2, 3], vec![4, 5, 6]]);

        // The low lookup holds the low entries and exits, and the high one
        // holds the high ones: glyph 1 enters in the first and leaves in the
        // second.
        let PositionLookup::Cursive(low) = lookups[0] else {
            panic!("lookup 0 is cursive: {:?}", lookups[0]);
        };
        let PositionLookup::Cursive(high) = lookups[1] else {
            panic!("lookup 1 is cursive: {:?}", lookups[1]);
        };
        let heights = |l: &Lookup<CursivePos>| -> Vec<(u16, Option<i16>, Option<i16>)> {
            let CursivePos::Format1(sub) = &*l.subtables[0] else {
                panic!("a format 1 cursive subtable");
            };
            sub.coverage
                .iter()
                .zip(&sub.entry_exit_record)
                .map(|(g, r)| {
                    (
                        u16::try_from(g.to_u32()).unwrap(),
                        r.entry_anchor.as_ref().map(height),
                        r.exit_anchor.as_ref().map(height),
                    )
                })
                .collect()
        };
        assert_eq!(heights(low), [(1, Some(30), None), (2, Some(30), Some(30))]);
        assert_eq!(heights(high), [(1, None, Some(470)), (3, Some(470), None)]);
        assert_eq!(low.lookup_flag, flag);
        assert!(matches!(lookups[2], PositionLookup::Extension(_)));
        assert!(matches!(lookups[3], PositionLookup::Extension(_)));

        // A contextual lookup that called a split lookup calls every part.
        let PositionLookup::Contextual(context) = lookups[5] else {
            panic!("lookup 5 is contextual: {:?}", lookups[5]);
        };
        let SequenceContext::Format3(f) = &**context.subtables[0] else {
            panic!("format 3");
        };
        assert_eq!(records(&f.seq_lookup_records), [(0, 4), (0, 0), (0, 1)]);
        let PositionLookup::ChainContextual(chain) = lookups[6] else {
            panic!("lookup 6 is chained: {:?}", lookups[6]);
        };
        let ChainedSequenceContext::Format1(f) = &**chain.subtables[0] else {
            panic!("format 1");
        };
        let rule = &f.chained_seq_rule_sets[0]
            .as_ref()
            .unwrap()
            .chained_seq_rules[0];
        assert_eq!(records(&rule.seq_lookup_records), [(0, 2), (0, 3)]);
    }

    #[test]
    fn a_font_joined_at_one_height_is_left_as_it_is() {
        let one_height = CursivePosFormat1::new(
            [gid(1), gid(2)].into_iter().collect(),
            vec![
                EntryExitRecord::new(at(0, 30), at(300, 30)),
                EntryExitRecord::new(at(0, 30), None),
            ],
        );
        let gpos = Gpos::new(
            ScriptList::default(),
            FeatureList::new(vec![FeatureRecord::new(
                Tag::new(b"curs"),
                Feature::new(None, vec![0]),
            )]),
            PositionLookupList::new(vec![PositionLookup::Cursive(Lookup::new(
                LookupFlag::IGNORE_MARKS,
                vec![CursivePos::Format1(one_height)],
            ))]),
        );
        let ttf = built(&gpos);
        assert_eq!(split(&ttf, None).unwrap(), ttf);
    }
}
