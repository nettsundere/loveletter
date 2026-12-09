//! One feature set for every language system of a built font.
//!
//! A text engine finds a feature through the script of the run that it shapes.
//! It looks up that script's entry in GSUB and in GPOS and applies what the
//! entry lists. It falls back to `DFLT` only when the font has no entry for
//! the script at all. The feature code declares every script that the font
//! writes (`languagesystem`), and every feature that it writes reaches each of
//! them. The compiler's own kerning writer does not keep to that rule. It splits
//! the kerning by script, so `latn` and `cyrl` each apply a different set of
//! `kern` lookups. It also registers a script under every tag that the script
//! has. A Devanagari font whose code declared `deva` alone would therefore get a
//! `dev2` entry beside it, which holds nothing but kerning.
//!
//! Both habits break shaping. Core Text sets a word in one run only while each
//! script applies the same lookups. When `latn` and `cyrl` are kerned apart, Core
//! Text cuts a word where Latin meets Cyrillic, and the letters on either side
//! of the cut stop joining. A text engine prefers `dev2` to `deva` when the
//! font has both. A `dev2` entry that the kerning added would hide `abvm`, `blwm`
//! and `mark` from a Devanagari run. (The feature code declares both `dev2` and
//! `deva`, so each is an entry of its own with every feature.)
//!
//! So after the build, loveletter makes the script list of the built font from
//! one source: the language systems that the feature code declares. Each of them
//! gets every feature that any script's default entry reaches, with the lookups
//! of a tag merged across the scripts. A language keeps its own features
//! (`locl`) on top. An entry that the code never declared is dropped, because
//! the declared entries reach whatever it held too. Merging costs nothing: a
//! kerning lookup for one script's letters does nothing in a run of another script.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use loveletter_font::{Error, ErrorCode, Result};
use read_fonts::types::Tag;
use read_fonts::{FontRef, TableProvider};
use write_fonts::from_obj::ToOwnedTable;
use write_fonts::tables::layout::{
    Feature, FeatureList, FeatureRecord, LangSys, LangSysRecord, Script, ScriptList, ScriptRecord,
};

/// The script that every engine falls back to, and the language that a script's
/// own default entry stands for.
const DFLT_SCRIPT: Tag = Tag::new(b"DFLT");
const DFLT_LANGUAGE: Tag = Tag::new(b"dflt");

/// A language system: a script and a language, `dflt` for the script's own
/// default entry.
pub(crate) type LanguageSystem = (Tag, Tag);

/// The language systems that `fea` declares with `languagesystem`, in any order.
pub(crate) fn declared_in(fea: &str) -> BTreeSet<LanguageSystem> {
    let code: String = fea
        .lines()
        .map(|line| line.split('#').next().unwrap_or(""))
        .collect::<Vec<_>>()
        .join("\n");
    code.split(';')
        .filter_map(|statement| {
            let mut words = statement.split_whitespace();
            if words.next()? != "languagesystem" {
                return None;
            }
            let script = Tag::new_checked(words.next()?.as_bytes()).ok()?;
            let language = Tag::new_checked(words.next()?.as_bytes()).ok()?;
            Some((script, language))
        })
        .collect()
}

/// The language systems that the feature code of `source` declares. The source
/// is a `.ufo`, or a `.designspace` and each UFO that it names.
pub(crate) fn declared_by(source: &Path) -> Result<BTreeSet<LanguageSystem>> {
    let ufos: Vec<PathBuf> = match source.extension().and_then(|e| e.to_str()) {
        Some("designspace") => {
            let ds = norad::designspace::DesignSpaceDocument::load(source).map_err(|e| {
                Error::new(
                    ErrorCode::Format,
                    format!("cannot read {}: {e}", source.display()),
                )
            })?;
            let dir = source.parent().unwrap_or(Path::new("."));
            ds.sources.iter().map(|s| dir.join(&s.filename)).collect()
        }
        _ => vec![source.to_path_buf()],
    };
    let mut declared = BTreeSet::new();
    for ufo in ufos {
        let fea = ufo.join("features.fea");
        if let Ok(code) = std::fs::read_to_string(&fea) {
            declared.extend(declared_in(&code));
        }
    }
    Ok(declared)
}

/// `ttf` with GSUB and GPOS that list exactly the `declared` language
/// systems, each of which reaches every feature (see the module's notes).
/// Feature code that declares nothing has the one implicit system, `DFLT dflt`.
/// A table with feature variations is left as it is: their substitutions name
/// features by index, and loveletter writes no feature variations.
pub(crate) fn complete(ttf: &[u8], declared: &BTreeSet<LanguageSystem>) -> Result<Vec<u8>> {
    let font = FontRef::new(ttf).map_err(read_error)?;
    let mut declared = declared.clone();
    // Feature code may also reach a language inside a feature block. Every
    // GSUB entry comes from the feature code itself, so each of those counts too.
    if let Ok(gsub) = font.gsub()
        && let Ok(scripts) = gsub.script_list()
    {
        for record in scripts.script_records() {
            let Ok(script) = record.script(scripts.offset_data()) else {
                continue;
            };
            if script.default_lang_sys().is_some() {
                declared.insert((record.script_tag(), DFLT_LANGUAGE));
            }
            for language in script.lang_sys_records() {
                declared.insert((record.script_tag(), language.lang_sys_tag()));
            }
        }
    }
    if declared.is_empty() {
        declared.insert((DFLT_SCRIPT, DFLT_LANGUAGE));
    }

    let mut builder = write_fonts::FontBuilder::new();
    if let Ok(gsub) = font.gsub() {
        let mut gsub: write_fonts::tables::gsub::Gsub = gsub.to_owned_table();
        if gsub.feature_variations.is_none()
            && let (Some(script_list), Some(feature_list)) =
                (gsub.script_list.as_ref(), gsub.feature_list.as_ref())
            && let Some((scripts, features)) = one_feature_set(script_list, feature_list, &declared)
        {
            gsub.script_list.set(scripts);
            gsub.feature_list.set(features);
            builder
                .add_table(&gsub)
                .map_err(|e| write_error("GSUB", e))?;
        }
    }
    if let Ok(gpos) = font.gpos() {
        let mut gpos: write_fonts::tables::gpos::Gpos = gpos.to_owned_table();
        if gpos.feature_variations.is_none()
            && let (Some(script_list), Some(feature_list)) =
                (gpos.script_list.as_ref(), gpos.feature_list.as_ref())
            && let Some((scripts, features)) = one_feature_set(script_list, feature_list, &declared)
        {
            gpos.script_list.set(scripts);
            gpos.feature_list.set(features);
            builder
                .add_table(&gpos)
                .map_err(|e| write_error("GPOS", e))?;
        }
    }
    Ok(builder.copy_missing_tables(font).build())
}

/// The script and feature lists of one table, rebuilt so that each `declared`
/// language system lists every feature that a default entry reaches. `None` when
/// the table lists no feature at all, so there is nothing to share.
fn one_feature_set(
    scripts: &ScriptList,
    features: &FeatureList,
    declared: &BTreeSet<LanguageSystem>,
) -> Option<(ScriptList, FeatureList)> {
    let record = |i: u16| features.feature_records.get(usize::from(i));
    // The features of each language system as tag -> feature. When a system
    // lists a tag twice, the lookups of that tag are merged.
    let features_of = |system: &LangSys| -> BTreeMap<Tag, Feature> {
        let mut own = BTreeMap::new();
        for &i in &system.feature_indices {
            if let Some(r) = record(i) {
                merge(&mut own, r.feature_tag, &r.feature);
            }
        }
        own
    };
    // What every entry gets: each feature that any script's default entry
    // reaches, declared or not. That way an entry that is about to be dropped
    // loses nothing that it held.
    let mut shared: BTreeMap<Tag, Feature> = BTreeMap::new();
    let mut languages: BTreeMap<LanguageSystem, (&LangSys, BTreeMap<Tag, Feature>)> =
        BTreeMap::new();
    for script in &scripts.script_records {
        if let Some(system) = script.script.default_lang_sys.as_ref() {
            for (tag, feature) in features_of(system) {
                merge(&mut shared, tag, &feature);
            }
            languages.insert(
                (script.script_tag, DFLT_LANGUAGE),
                (system, BTreeMap::new()),
            );
        }
        for language in &script.script.lang_sys_records {
            let system: &LangSys = &language.lang_sys;
            languages.insert(
                (script.script_tag, language.lang_sys_tag),
                (system, features_of(system)),
            );
        }
    }
    if shared.is_empty() && languages.values().all(|(_, own)| own.is_empty()) {
        return None;
    }

    // Each declared system's features, and the required feature it had.
    let mut systems: BTreeMap<Tag, BTreeMap<Tag, System>> = BTreeMap::new();
    for &(script, language) in declared {
        let mut all = shared.clone();
        let mut required = None;
        if let Some((system, own)) = languages.get(&(script, language)) {
            for (tag, feature) in own {
                merge(&mut all, *tag, feature);
            }
            required = record(system.required_feature_index)
                .map(|r| (r.feature_tag, (*r.feature).clone()));
        }
        systems.entry(script).or_default().insert(
            language,
            System {
                required,
                features: all.into_iter().collect(),
            },
        );
    }

    // One record per distinct feature, in tag order, as the format asks.
    let distinct: BTreeSet<(Tag, Feature)> = systems
        .values()
        .flat_map(|languages| languages.values())
        .flat_map(|system| system.required.iter().chain(system.features.iter()))
        .cloned()
        .collect();
    let index: BTreeMap<&(Tag, Feature), u16> = distinct
        .iter()
        .enumerate()
        .map(|(i, f)| (f, u16::try_from(i).unwrap_or(u16::MAX)))
        .collect();
    let lang_sys = |system: &System| {
        let mut indices: Vec<u16> = system
            .features
            .iter()
            .filter_map(|f| index.get(f).copied())
            .collect();
        indices.sort_unstable();
        LangSys {
            required_feature_index: system
                .required
                .as_ref()
                .and_then(|f| index.get(f).copied())
                .unwrap_or(0xFFFF),
            feature_indices: indices,
        }
    };
    let script_records = systems
        .iter()
        .map(|(script, languages)| {
            // A declared script always has a default entry. When the language
            // of a run has no entry, the engine finds every feature there.
            let default = match languages.get(&DFLT_LANGUAGE) {
                Some(system) => lang_sys(system),
                None => lang_sys(&System {
                    required: None,
                    features: shared.clone().into_iter().collect(),
                }),
            };
            let records = languages
                .iter()
                .filter(|(language, _)| **language != DFLT_LANGUAGE)
                .map(|(language, system)| LangSysRecord::new(*language, lang_sys(system)))
                .collect();
            ScriptRecord::new(*script, Script::new(Some(default), records))
        })
        .collect();
    let feature_records = distinct
        .iter()
        .map(|(tag, feature)| FeatureRecord::new(*tag, feature.clone()))
        .collect();
    Some((
        ScriptList::new(script_records),
        FeatureList::new(feature_records),
    ))
}

/// One language system as rebuilt: the feature it requires, if any, and
/// every feature it lists, each with its tag.
struct System {
    required: Option<(Tag, Feature)>,
    features: Vec<(Tag, Feature)>,
}

/// Add the lookups of `feature` to what `features` holds under `tag`. The
/// lookups stay in lookup-list order (the order in which an engine applies
/// them), and each appears once. The first feature under a tag gives the
/// merged feature its parameters (a stylistic set's name).
fn merge(features: &mut BTreeMap<Tag, Feature>, tag: Tag, feature: &Feature) {
    let merged = features.entry(tag).or_insert_with(|| Feature {
        feature_params: feature.feature_params.clone(),
        lookup_list_indices: Vec::new(),
    });
    merged
        .lookup_list_indices
        .extend(feature.lookup_list_indices.iter().copied());
    merged.lookup_list_indices.sort_unstable();
    merged.lookup_list_indices.dedup();
}

fn read_error(e: read_fonts::ReadError) -> Error {
    Error::new(
        ErrorCode::Internal,
        format!("could not read the built font: {e}"),
    )
}

fn write_error(table: &str, e: impl std::fmt::Display) -> Error {
    Error::new(ErrorCode::Internal, format!("could not write {table}: {e}"))
}

// Why not the CLI or the UI: `features_from` never writes a `languagesystem` line with a
// comment, or two statements on one line. Only hand-written feature code has those, so no
// font that a command builds reaches this parse.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn declarations_are_read_past_comments_and_shared_lines() {
        let fea = "# languagesystem grek dflt;\nlanguagesystem DFLT dflt; languagesystem lao dflt;\nlanguagesystem cyrl BGR; # Bulgarian\nfeature kern { pos a b -10; } kern;\n";
        let declared = declared_in(fea);
        let expected: BTreeSet<LanguageSystem> = [
            (DFLT_SCRIPT, DFLT_LANGUAGE),
            (Tag::new(b"lao "), DFLT_LANGUAGE),
            (Tag::new(b"cyrl"), Tag::new(b"BGR ")),
        ]
        .into_iter()
        .collect();
        assert_eq!(declared, expected);
    }
}
