//! A shipping font's joining forms, read off its GSUB into the reference
//! font that loveletter measures and sets text with.
//!
//! A reference is read back as one glyph per character (see
//! `reference_font`), which is all that a Latin or Han face needs. An Arabic
//! face cannot be read that way. Each of its letters takes the form that its
//! neighbours call for (`init`, `medi`, `fina`, `isol`), and lam with alef
//! becomes one glyph (`rlig`). Set letter by letter, its words fall apart
//! into isolated letters that no reader can read. So the forms are read too,
//! as the same data that a loveletter font carries:
//! - a glyph `<letter>.init` with its `shaping` descriptor;
//! - a ligature with the forms that it replaces in `ligature_of`.
//!
//! The layout then sets the reference the way its own engine does. So
//! `render text --against`, `font legibility --against` and the distance
//! compare like with like.

use std::collections::BTreeMap;

use loveletter_font::{Font, Shaping};
use read_fonts::tables::gsub::{SingleSubst, SubstitutionSubtables};
use read_fonts::types::{GlyphId, GlyphId16, Tag};
use read_fonts::{FontRef, TableProvider};

/// Add to `synth` the joining forms of every right-to-left letter it holds,
/// and the required ligatures of those forms, from `ttf`'s GSUB. `draw`
/// returns a glyph's outline and advance by id. A font without GSUB, or a
/// table that cannot be read, adds nothing.
pub(crate) fn add(
    ttf: &[u8],
    synth: &mut Font,
    draw: &dyn Fn(GlyphId) -> Option<loveletter_font::Glyph>,
) {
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
    // The joining letters in the reference: their names, by glyph id.
    let mut name_of: BTreeMap<u16, String> = BTreeMap::new();
    for g in synth.ordered_glyphs() {
        for &c in &g.unicodes {
            if loveletter_font::reads_right_to_left(c)
                && let Some(gid) = charmap.map(c).and_then(|g| u16::try_from(g.to_u32()).ok())
            {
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
    // The forms: each letter's glyph, substituted under the feature that
    // names its position.
    let mut forms: Vec<(String, GlyphId16, Shaping)> = Vec::new();
    let mut form_of: BTreeMap<u16, String> = BTreeMap::new();
    for feature in ["isol", "init", "medi", "fina"] {
        let Some(shaping) = Shaping::of_feature(feature) else {
            continue;
        };
        for index in lookups_of(feature.as_bytes().try_into().unwrap_or(b"none")) {
            let Ok(lookup) = lookups.lookups().get(usize::from(index)) else {
                continue;
            };
            let Ok(SubstitutionSubtables::Single(subtables)) = lookup.subtables() else {
                continue;
            };
            for sub in subtables.iter().flatten() {
                for (&from, letter) in &name_of {
                    let from16 = GlyphId16::new(from);
                    let to = match &sub {
                        SingleSubst::Format1(f) => {
                            f.coverage().ok().and_then(|c| c.get(from16)).map(|_| {
                                let moved = i32::from(from) + i32::from(f.delta_glyph_id());
                                GlyphId16::new(u16::try_from(moved.rem_euclid(65536)).unwrap_or(0))
                            })
                        }
                        SingleSubst::Format2(f) => f
                            .coverage()
                            .ok()
                            .and_then(|c| c.get(from16))
                            .and_then(|i| usize::try_from(i).ok())
                            .and_then(|i| f.substitute_glyph_ids().get(i))
                            .map(|g| g.get()),
                        // Formats 3 and 4 are newer layouts; shipping faces write 1 and 2.
                        _ => None,
                    };
                    let Some(to) = to else { continue };
                    let name = format!("{letter}.{feature}");
                    if forms.iter().any(|(n, _, _)| *n == name) {
                        continue;
                    }
                    form_of.entry(to.to_u16()).or_insert_with(|| name.clone());
                    forms.push((name, to, shaping));
                }
            }
        }
    }
    for (name, gid, shaping) in &forms {
        if let Some(mut glyph) = draw(GlyphId::from(*gid)) {
            glyph.name.clone_from(name);
            glyph.unicodes.clear();
            glyph.shaping = Some(*shaping);
            synth.insert_glyph(glyph);
        }
    }
    // The required ligatures of those forms (lam-alef).
    let mut ligature = 0usize;
    for index in lookups_of(b"rlig") {
        let Ok(lookup) = lookups.lookups().get(usize::from(index)) else {
            continue;
        };
        let Ok(SubstitutionSubtables::Ligature(subtables)) = lookup.subtables() else {
            continue;
        };
        for sub in subtables.iter().flatten() {
            // Format 2 ligature substitution is a newer layout; the reference
            // faces here write format 1.
            let read_fonts::tables::gsub::LigatureSubst::Format1(sub) = sub else {
                continue;
            };
            let Ok(coverage) = sub.coverage() else {
                continue;
            };
            for (first, set) in coverage.iter().zip(sub.ligature_sets().iter()) {
                let known = |g: u16| form_of.get(&g).or_else(|| name_of.get(&g));
                let Some(first) = u16::try_from(first.to_u32()).ok().and_then(known) else {
                    continue;
                };
                let Ok(set) = set else { continue };
                for lig in set.ligatures().iter().flatten() {
                    let rest: Option<Vec<String>> = lig
                        .component_glyph_ids()
                        .iter()
                        .map(|g| known(g.get().to_u16()).cloned())
                        .collect();
                    let Some(rest) = rest else { continue };
                    let Some(mut glyph) = draw(GlyphId::from(lig.ligature_glyph())) else {
                        continue;
                    };
                    ligature += 1;
                    glyph.name = format!("ligature{ligature}");
                    glyph.unicodes.clear();
                    glyph.ligature_of = std::iter::once(first.clone()).chain(rest).collect();
                    synth.insert_glyph(glyph);
                }
            }
        }
    }
}
