//! Regional forms of one code point. The Japanese 直, 骨 or 海 is drawn
//! differently from the Simplified Chinese one, and Traditional Chinese
//! and Korean differ again. OpenType serves them all from one font. The
//! font has one default glyph per code point, and `locl` substitutes a form
//! for each language wherever the text is tagged with that language.
//!
//! A form is an alternate ([`crate::model::Alternate`]) of its base under
//! `locl`, with the language that it is for. It has the same data shape as
//! a swash or a small capital. So the feature code, the layout, the
//! previews and the apps all read it the way they read every other
//! alternate. This module adds the vocabulary of regional forms on top of
//! that shape:
//! - the locale that a person names (`ja`, `zh-Hant`);
//! - which base a glyph is the form of;
//! - which forms a base has;
//! - what the font covers for each locale.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::alternates::{AlternateChange, AlternatePair, alternate_op_in, remove_alternate_op};
use crate::model::{AlternateFeature, Font, Glyph, Locale, locale, locales, parse_language};
use crate::ops::Op;
use crate::{Error, ErrorCode, Result};

/// One regional form: the glyph, the base that it is the form of, and the
/// locale that it is for. The locale is given as a BCP 47 tag (`ja`), an
/// OpenType tag (`JAN`) and a name (`Japanese`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct LocaleForm {
    pub glyph: String,
    pub of: String,
    pub locale: String,
    pub language: String,
    pub name: String,
}

fn form(glyph: &Glyph, of: &str, l: &Locale) -> LocaleForm {
    LocaleForm {
        glyph: glyph.name.clone(),
        of: of.to_owned(),
        locale: l.bcp47.to_owned(),
        language: l.tag.to_owned(),
        name: l.name.to_owned(),
    }
}

/// The locale that a glyph is a form for, read from its `alternate`. A
/// glyph is a regional form when it is a `locl` alternate of a known
/// language.
fn locale_of(glyph: &Glyph) -> Option<(&str, &'static Locale)> {
    let alt = glyph.alternate.as_ref()?;
    if alt.feature != AlternateFeature::Locl {
        return None;
    }
    Some((alt.of.as_str(), locale(alt.language.as_deref()?)?))
}

/// The base that `glyph` is the regional form of, if it is one.
pub fn form_of(font: &Font, glyph: &str) -> Option<LocaleForm> {
    let g = font.glyphs.get(glyph)?;
    let (of, l) = locale_of(g)?;
    Some(form(g, of, l))
}

/// The regional forms that `base` has, in the order in which the locales
/// are listed.
pub fn forms_of(font: &Font, base: &str) -> Vec<LocaleForm> {
    let mut forms: Vec<LocaleForm> = font
        .ordered_glyphs()
        .filter_map(|g| {
            let (of, l) = locale_of(g)?;
            (of == base).then(|| form(g, of, l))
        })
        .collect();
    forms.sort_by_key(|f| locales().iter().position(|l| l.tag == f.language));
    forms
}

/// Every base that has regional forms, each with the OpenType languages
/// that its forms are for, in the order in which the locales are listed.
/// It takes one pass over the font, so that a grid can mark every cell at
/// once.
pub fn bases_with_forms(font: &Font) -> BTreeMap<&str, Vec<&'static str>> {
    let mut bases: BTreeMap<&str, Vec<&'static str>> = BTreeMap::new();
    for g in font.ordered_glyphs() {
        if let Some((of, l)) = locale_of(g) {
            bases.entry(of).or_default().push(l.tag);
        }
    }
    for languages in bases.values_mut() {
        languages.sort_by_key(|tag| locales().iter().position(|l| l.tag == *tag));
    }
    bases
}

/// What the font covers for one locale: how many bases have a form for
/// it, and which ones.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct LocaleCoverage {
    /// The BCP 47 tag that text is tagged with: `ja`.
    pub locale: String,
    /// The OpenType language that the forms are filed under: `JAN`.
    pub language: String,
    pub name: String,
    /// The OpenType script that the language is written in: `hani`.
    pub script: String,
    /// How many glyphs have a form for this locale.
    pub bases: usize,
    pub forms: Vec<AlternatePair>,
}

/// Every locale that the font has forms for, in the order in which the
/// locales are listed. A locale with no form is left out.
pub fn coverage(font: &Font) -> Vec<LocaleCoverage> {
    locales()
        .iter()
        .filter_map(|l| {
            let forms: Vec<AlternatePair> = font
                .ordered_glyphs()
                .filter_map(|g| {
                    let (of, found) = locale_of(g)?;
                    (found.tag == l.tag).then(|| AlternatePair {
                        glyph: g.name.clone(),
                        of: of.to_owned(),
                    })
                })
                .collect();
            (!forms.is_empty()).then(|| LocaleCoverage {
                locale: l.bcp47.to_owned(),
                language: l.tag.to_owned(),
                name: l.name.to_owned(),
                script: l.script().to_owned(),
                bases: forms.len(),
                forms,
            })
        })
        .collect()
}

/// Every locale that a form can be for, whether or not the font has one
/// yet: the values that `--locale` accepts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct KnownLocale {
    pub locale: String,
    pub language: String,
    pub name: String,
    pub script: String,
}

pub fn known() -> Vec<KnownLocale> {
    locales()
        .iter()
        .map(|l| KnownLocale {
            locale: l.bcp47.to_owned(),
            language: l.tag.to_owned(),
            name: l.name.to_owned(),
            script: l.script().to_owned(),
        })
        .collect()
}

/// Make `glyph` the form of `of` for `locale` (`ja`, `zh-Hant`, or the
/// OpenType tag), as one change. It uses the same op that makes any
/// alternate, so undo takes it back the same way. The call is refused in
/// plain words in three cases:
/// - the glyph would be its own base;
/// - the base is itself a form (a form stands in for the glyph that the
///   text contains);
/// - the locale is not one that the font can register.
pub fn set_locale_form_op(
    font: &Font,
    glyph: &str,
    of: &str,
    locale_tag: &str,
) -> Result<(Op, AlternateChange)> {
    let language = parse_language(locale_tag)?;
    let l = locale(language)
        .ok_or_else(|| Error::new(ErrorCode::Internal, format!("`{language}` has no locale")))?;
    font.glyph(glyph)?;
    font.glyph(of)?;
    if glyph == of {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("`{glyph}` cannot be the {} form of itself", l.name),
        )
        .with_detail("glyph", glyph)
        .with_hint(format!(
            "Name the glyph it is a form of with --of, as in `glyph set-locale-form {glyph} --of <base> --locale {}`.",
            l.bcp47
        )));
    }
    if let Some(base_form) = form_of(font, of) {
        return Err(Error::new(
            ErrorCode::Validation,
            format!(
                "`{of}` is itself the {} form of `{}`, so it cannot be a base",
                base_form.name, base_form.of
            ),
        )
        .with_detail("of", of)
        .with_hint(format!(
            "Make `{glyph}` a form of the glyph the text types: `glyph set-locale-form {glyph} --of {} --locale {}`.",
            base_form.of, l.bcp47
        )));
    }
    alternate_op_in(
        font,
        glyph,
        of,
        AlternateFeature::Locl,
        Some(language),
        None,
    )
}

/// Make `glyph` an ordinary glyph again, when it is a regional form.
pub fn remove_locale_form_op(font: &Font, glyph: &str) -> Result<(Op, AlternateChange)> {
    font.glyph(glyph)?;
    if form_of(font, glyph).is_none() {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("`{glyph}` is not a regional form"),
        )
        .with_detail("glyph", glyph)
        .with_hint(
            "`font locales` lists the forms the font has; `glyph show <name>` says what a glyph is a form of.",
        ));
    }
    remove_alternate_op(font, glyph)
}

// Why not the CLI or the UI: the locale table must agree with itself (every spelling leads
// back to one tag, and no two locales share a tag), and no command shows the whole table.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_locale_is_read_in_both_spellings_and_names_one_tag() {
        let mut seen = std::collections::BTreeSet::new();
        for l in locales() {
            assert_eq!(parse_language(l.tag).ok(), Some(l.tag));
            assert_eq!(parse_language(l.bcp47).ok(), Some(l.tag));
            assert_eq!(parse_language(&l.bcp47.to_uppercase()).ok(), Some(l.tag));
            assert!(seen.insert(l.tag), "{} twice", l.tag);
            assert!(seen.insert(l.bcp47), "{} twice", l.bcp47);
            assert_eq!(crate::model::language_script(l.tag), Some(l.script()));
            assert_eq!(crate::model::language_scripts(l.tag), Some(l.scripts));
        }
        let Err(err) = parse_language("jp") else {
            panic!("jp is not a tag");
        };
        assert!(
            err.hint.as_deref().unwrap_or("").contains("ja (JAN)"),
            "{err}"
        );
    }
}
