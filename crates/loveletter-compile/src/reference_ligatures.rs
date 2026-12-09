//! The ligatures of a shipping font, read off its GSUB into the reference font
//! that loveletter measures it as and sets it as.
//!
//! A reference is read back as one glyph per character (see
//! `reference_font`), which is all that a face that never ligates needs. A
//! font whose letters become one glyph is not read that way. It sets `f` `f`
//! `i` as `f_f_i`, and a whole word as its one glyph. Set letter by letter,
//! the reference line falls apart where its own build does not. So the
//! ligatures are read too, as the same data that a loveletter font carries: a
//! glyph named as its `post` entry, with the glyphs that it replaces in
//! `ligature_of`, and the kind that says which feature it ships in. The
//! layout then sets the reference the way its own engine does, and
//! `render text --against` compares like with like.

use std::collections::BTreeMap;

use loveletter_font::{Font, Glyph, LigatureKind};
use read_fonts::tables::gsub::{ChainedSequenceContext, SubstitutionSubtables};
use read_fonts::types::{GlyphId, Tag};
use read_fonts::{FontRef, TableProvider};

/// Add to `synth` every ligature that the GSUB of `ttf` forms: the `liga` and
/// `calt` ligatures, and the whole-word ligatures that `calt` reaches through
/// a chained context. The reference line then ligates as the built font does.
/// `draw` gives the outline and advance of a glyph by id. A font without
/// GSUB, or a table that cannot be read, adds nothing.
pub(crate) fn add(ttf: &[u8], synth: &mut Font, draw: &dyn Fn(GlyphId) -> Option<Glyph>) {
    let Ok(font) = FontRef::from_index(ttf, 0) else {
        return;
    };
    let Ok(gsub) = font.gsub() else {
        return;
    };
    let (Ok(features), Ok(lookups)) = (gsub.feature_list(), gsub.lookup_list()) else {
        return;
    };
    use skrifa::MetadataProvider;
    let charmap = font.charmap();
    let post = font.post().ok();

    // The glyph that each character stands for, by id. The reference names one
    // glyph per character, and the components of a ligature are read off those
    // names, so that the layout matches them back to the letters.
    let mut name_of: BTreeMap<u16, String> = BTreeMap::new();
    for g in synth.ordered_glyphs() {
        for &c in &g.unicodes {
            if let Some(gid) = charmap.map(c).and_then(|g| u16::try_from(g.to_u32()).ok()) {
                name_of.entry(gid).or_insert_with(|| g.name.clone());
            }
        }
    }
    if name_of.is_empty() {
        return;
    }

    let lookups_of = |tag: &[u8; 4]| -> Vec<u16> {
        let mut out = Vec::new();
        for record in features.feature_records() {
            if record.feature_tag() != Tag::new(tag) {
                continue;
            }
            if let Ok(feature) = record.feature(features.offset_data()) {
                out.extend(feature.lookup_list_indices().iter().map(|i| i.get()));
            }
        }
        out.sort_unstable();
        out.dedup();
        out
    };

    // A whole-word ligature ships as a standalone ligature lookup, called from
    // a chained context in `calt`. Follow those contexts to their lookups
    // first, so that they read as `WholeWord` and not as plain `calt`.
    let mut whole_word: Vec<u16> = Vec::new();
    for index in lookups_of(b"calt") {
        let Ok(lookup) = lookups.lookups().get(usize::from(index)) else {
            continue;
        };
        let Ok(SubstitutionSubtables::ChainContextual(subtables)) = lookup.subtables() else {
            continue;
        };
        for sub in subtables.iter().flatten() {
            if let ChainedSequenceContext::Format3(sub) = sub {
                whole_word.extend(
                    sub.seq_lookup_records()
                        .iter()
                        .map(|r| r.lookup_list_index()),
                );
            }
        }
    }
    whole_word.sort_unstable();
    whole_word.dedup();

    let mut add = |indices: &[u16], kind: LigatureKind| {
        for &index in indices {
            let Ok(lookup) = lookups.lookups().get(usize::from(index)) else {
                continue;
            };
            let Ok(SubstitutionSubtables::Ligature(subtables)) = lookup.subtables() else {
                continue;
            };
            for sub in subtables.iter().flatten() {
                // Format 2 ligature substitution is a newer layout; the
                // reference faces here write format 1.
                let read_fonts::tables::gsub::LigatureSubst::Format1(sub) = sub else {
                    continue;
                };
                let Ok(coverage) = sub.coverage() else {
                    continue;
                };
                for (first, set) in coverage.iter().zip(sub.ligature_sets().iter()) {
                    let Some(first) = u16::try_from(first.to_u32())
                        .ok()
                        .and_then(|g| name_of.get(&g).cloned())
                    else {
                        continue;
                    };
                    let Ok(set) = set else { continue };
                    for lig in set.ligatures().iter().flatten() {
                        let rest: Option<Vec<String>> = lig
                            .component_glyph_ids()
                            .iter()
                            .map(|g| name_of.get(&g.get().to_u16()).cloned())
                            .collect();
                        let Some(rest) = rest else { continue };
                        let gid = lig.ligature_glyph();
                        let Some(mut glyph) = draw(GlyphId::from(gid)) else {
                            continue;
                        };
                        glyph.name = post
                            .as_ref()
                            .and_then(|p| p.glyph_name(gid))
                            .map(str::to_owned)
                            .unwrap_or_else(|| format!("gid{}", gid.to_u32()));
                        glyph.unicodes.clear();
                        glyph.ligature_of = std::iter::once(first.clone()).chain(rest).collect();
                        glyph.ligature_kind = kind;
                        synth.insert_glyph(glyph);
                    }
                }
            }
        }
    };
    add(&lookups_of(b"liga"), LigatureKind::Liga);
    add(&lookups_of(b"calt"), LigatureKind::Calt);
    add(&whole_word, LigatureKind::WholeWord);
}
