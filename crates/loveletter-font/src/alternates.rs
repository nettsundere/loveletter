//! Alternates in use. This module covers:
//! - which glyph each feature switches in;
//! - the OpenType code that the compiler gets for the alternates;
//! - the same choice, made on a laid-out line;
//! - the one change that makes a glyph an alternate.
//!
//! A glyph records that it is an alternate of another glyph under a
//! feature ([`crate::model::Alternate`]). Everything here is read from that
//! record.
//!
//! Most features replace the glyph wherever they are on (`salt`,
//! `ss01`–`ss20`, `swsh`, `case`, `zero`, `numr`, `dnom`, `sups`, `subs`,
//! `tnum`, `pnum`, `smcp`, `c2sc`). `locl` replaces it in text of its
//! language. `init` and `fina` replace it only at the start or the end of a
//! word, through a chained context. A text engine never passes a Latin run
//! through the joining state machine that picks those forms for Arabic. So
//! the font itself has to find where a word starts.
//!
//! Two features are rules built on the others. `frac` sets numerators up to
//! the fraction slash and denominators after it. `ordn` raises the letters
//! after a figure to their superiors. `aalt` lists every alternate of every
//! glyph, for the glyph pickers of the apps that use the font.
//!
//! The alternates apply before the ligatures, because their lookups are
//! written first. So a small capital, a Turkish i or a superior letter
//! takes no part in a ligature of the plain letters. The layout walks the
//! same lookups in the same order. So `render text --features` shows what
//! a text engine shows with those features on.

use std::collections::{BTreeMap, BTreeSet};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::model::{
    Alternate, AlternateFeature, Font, Glyph, LigatureKind, feature_order, language_bcp47,
    language_script, language_scripts, parse_language, validate_language,
};
use crate::ops::Op;
use crate::{Error, ErrorCode, Result};

/// The alternates of one feature, base to alternate, in the font's order.
pub type FeatureMap<'a> = BTreeMap<&'a str, &'a str>;

/// The alternates of one feature (and, for `locl`, one language).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Substitution<'a> {
    pub feature: AlternateFeature,
    pub language: Option<&'a str>,
    pub map: FeatureMap<'a>,
}

/// Every feature that the font has alternates under, in the order that the
/// features apply, each with its map from base to alternate. `locl` comes
/// once for each language. Only alternates whose base is in the font count,
/// because text can never reach an alternate whose base is gone.
pub fn substitutions(font: &Font) -> Vec<Substitution<'_>> {
    let mut by_feature: BTreeMap<(AlternateFeature, Option<&str>), FeatureMap<'_>> =
        BTreeMap::new();
    for g in font.ordered_glyphs() {
        let Some(alt) = &g.alternate else { continue };
        let Some((base, _)) = font.glyphs.get_key_value(&alt.of) else {
            continue;
        };
        by_feature
            .entry((alt.feature, alt.language.as_deref()))
            .or_default()
            .entry(base.as_str())
            .or_insert(g.name.as_str());
    }
    let mut out = Vec::new();
    for feature in feature_order() {
        let keys: Vec<_> = by_feature
            .keys()
            .filter(|(f, _)| *f == feature)
            .copied()
            .collect();
        for key in keys {
            if let Some(map) = by_feature.remove(&key) {
                out.push(Substitution {
                    feature,
                    language: key.1,
                    map,
                });
            }
        }
    }
    out
}

/// The glyphs that the characters in `chars` map to, matched by each
/// glyph's first code point.
fn glyphs_of_chars(font: &Font, chars: impl Fn(char) -> bool) -> Vec<&str> {
    let mut seen = BTreeSet::new();
    font.ordered_glyphs()
        .filter(|g| g.alternate.is_none() && g.unicodes.iter().any(|c| chars(*c)))
        .filter(|g| seen.insert(g.name.as_str()))
        .map(|g| g.name.as_str())
        .collect()
}

/// The figures `zero` to `nine`: the glyphs that carry `0`–`9`.
pub fn figures(font: &Font) -> Vec<&str> {
    let mut out: Vec<&str> = Vec::new();
    for d in '0'..='9' {
        if let Some(g) = font
            .ordered_glyphs()
            .find(|g| g.alternate.is_none() && g.unicodes.contains(&d))
        {
            out.push(g.name.as_str());
        }
    }
    out
}

/// `frac`: a rule built on the numerators and denominators that the font's
/// figures have, and on the fraction slash. A `/` between figures is set
/// as `⁄` when the font has one. Only the figures that touch the slash take
/// part. The run of figures before it become numerators, and the run after
/// it become denominators. Every other figure stays as it is. So a person
/// can switch fractions on over a whole line (`1st`, `H2O` and `10` are left
/// alone).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FracRule<'a> {
    pub slash: Option<(&'a str, &'a str)>,
    pub fraction: Option<&'a str>,
    /// Each figure with its numerator.
    pub numr: Vec<(&'a str, &'a str)>,
    /// Each figure with its denominator.
    pub dnom: Vec<(&'a str, &'a str)>,
}

/// The largest number of numerator figures that may stand before the slash.
/// The compiled rule spells out the lookahead, with one rule for each
/// length.
pub const FRACTION_DIGITS: usize = 9;

/// The fraction rule. It exists when every figure that has a numerator
/// also has a denominator, and at least one figure has both.
pub fn frac_rule<'a>(font: &'a Font, subs: &[Substitution<'a>]) -> Option<FracRule<'a>> {
    let map_of = |f: AlternateFeature| subs.iter().find(|s| s.feature == f).map(|s| &s.map);
    let (numr, dnom) = (
        map_of(AlternateFeature::Numr)?,
        map_of(AlternateFeature::Dnom)?,
    );
    let figs = figures(font);
    let pairs: Vec<(&str, &str, &str)> = figs
        .iter()
        .filter_map(|f| Some((*f, *numr.get(f)?, *dnom.get(f)?)))
        .collect();
    if pairs.is_empty() {
        return None;
    }
    let by_char = |c: char| {
        font.ordered_glyphs()
            .find(|g| g.alternate.is_none() && g.unicodes.contains(&c))
            .map(|g| g.name.as_str())
    };
    let fraction = by_char('\u{2044}');
    let slash = by_char('/').zip(fraction);
    Some(FracRule {
        slash,
        fraction: fraction.or(by_char('/')),
        numr: pairs.iter().map(|(f, n, _)| (*f, *n)).collect(),
        dnom: pairs.iter().map(|(f, _, d)| (*f, *d)).collect(),
    })
}

/// `ordn`: after a figure, a letter that has a superior form is set in
/// that form. So is each letter after that one (`1st`, `2nd`, `1º`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrdnRule<'a> {
    pub figures: Vec<&'a str>,
    pub letters: Vec<(&'a str, &'a str)>,
}

/// The ordinal rule. It exists when the font's lowercase letters have
/// superiors.
pub fn ordn_rule<'a>(font: &'a Font, subs: &[Substitution<'a>]) -> Option<OrdnRule<'a>> {
    let sups = &subs
        .iter()
        .find(|s| s.feature == AlternateFeature::Sups)?
        .map;
    let letters: Vec<(&str, &str)> = glyphs_of_chars(font, |c| c.is_lowercase())
        .into_iter()
        .filter_map(|l| Some((l, *sups.get(l)?)))
        .collect();
    let figures = figures(font);
    (!letters.is_empty() && !figures.is_empty()).then_some(OrdnRule { figures, letters })
}

/// The glyphs that belong to a word, for `init` and `fina`. These are:
/// - a glyph whose character is a letter, a digit or a mark;
/// - a ligature;
/// - a mark;
/// - every form of such a glyph (an alternate, a joined form, a variant).
///
/// A word starts where the glyph before it is none of these.
pub fn word_glyphs(font: &Font) -> BTreeSet<&str> {
    let is_word = |g: &Glyph| {
        g.unicodes.iter().any(|c| LigatureKind::is_word_char(*c))
            || g.ligature_of.len() >= 2
            || g.is_mark()
    };
    font.ordered_glyphs()
        .filter(|g| {
            is_word(g)
                || g.alternate
                    .as_ref()
                    .and_then(|a| font.glyphs.get(&a.of))
                    .is_some_and(is_word)
                || (g.unicodes.is_empty()
                    && crate::model::joining_base(&g.name)
                        .and_then(|b| font.glyphs.get(b))
                        .is_some_and(is_word))
        })
        .map(|g| g.name.as_str())
        .collect()
}

/// Whether the forms for a word's start and end (`init`, `fina`) are on by
/// default. They are on in a font whose letters join, and in a font made
/// from a script or cursive template. In those fonts, a word's first and
/// last letters are drawn to be seen. In other fonts the forms are off
/// until a person switches them on.
pub fn edge_forms_on_by_default(font: &Font) -> bool {
    font.template.contains("cursive")
        || font.template.contains("script")
        || crate::cursive::is_joined(font)
}

/// One step of setting a line with alternates. The steps run in the order
/// that the features apply.
enum Step<'a> {
    Single(FeatureMap<'a>),
    /// A language's own forms, which apply in a run of the language's
    /// script.
    Language(&'static str, FeatureMap<'a>),
    Edge(AlternateFeature, FeatureMap<'a>),
    Frac(FracRule<'a>),
    Ordn(OrdnRule<'a>),
}

/// The alternates that a line is set with: the features switched on, in
/// order, and the glyphs that count as part of a word. It is read once for
/// each font, set of features and language.
pub(crate) struct Chosen<'a> {
    steps: Vec<Step<'a>>,
    words: BTreeSet<&'a str>,
}

impl<'a> Chosen<'a> {
    /// `features` switched on, and `language`'s own forms (`locl`). A text
    /// engine applies those forms wherever the text is tagged with the
    /// language.
    pub(crate) fn of(
        font: &'a Font,
        features: &[AlternateFeature],
        language: Option<&str>,
    ) -> Self {
        let mut chosen = Chosen {
            steps: Vec::new(),
            words: BTreeSet::new(),
        };
        let edges_on = edge_forms_on_by_default(font);
        if features.is_empty() && language.is_none() && !edges_on {
            return chosen;
        }
        let subs = substitutions(font);
        for feature in feature_order() {
            let on = features.contains(&feature)
                || (edges_on && matches!(feature, AlternateFeature::Init | AlternateFeature::Fina));
            match feature {
                AlternateFeature::Locl => {
                    if let Some(s) = subs.iter().find(|s| {
                        s.feature == AlternateFeature::Locl
                            && s.language.is_some()
                            && s.language == language
                    }) && let Some(script) = s.language.and_then(language_script)
                    {
                        chosen.steps.push(Step::Language(script, s.map.clone()));
                    }
                }
                AlternateFeature::Frac if on => {
                    if let Some(rule) = frac_rule(font, &subs) {
                        chosen.steps.push(Step::Frac(rule));
                    }
                }
                AlternateFeature::Ordn if on => {
                    if let Some(rule) = ordn_rule(font, &subs) {
                        chosen.steps.push(Step::Ordn(rule));
                    }
                }
                AlternateFeature::Init | AlternateFeature::Fina if on => {
                    if let Some(s) = subs.iter().find(|s| s.feature == feature) {
                        chosen.steps.push(Step::Edge(feature, s.map.clone()));
                    }
                }
                _ if on => {
                    if let Some(s) = subs.iter().find(|s| s.feature == feature) {
                        chosen.steps.push(Step::Single(s.map.clone()));
                    }
                }
                _ => {}
            }
        }
        if chosen.steps.iter().any(|s| matches!(s, Step::Edge(..))) {
            chosen.words = word_glyphs(font);
        }
        chosen
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.steps.is_empty()
    }

    /// The run with the features applied in order. Each feature applies to
    /// the run that the one before it left, as the lookups of the compiled
    /// font do. `text` is what the run spells, one character per slot. A
    /// text engine cuts a line into runs by script. A language's forms
    /// apply only to the characters of that language's script, such as the
    /// Japanese form of an ideograph in a line that starts with Latin.
    pub(crate) fn apply(&self, text: &str, run: &mut [Option<&'a str>]) {
        for step in &self.steps {
            match step {
                Step::Language(script, map) => {
                    for (ch, slot) in text.chars().zip(run.iter_mut()) {
                        if char_script(ch) == Some(*script)
                            && let Some(alt) = slot.and_then(|n| map.get(n))
                        {
                            *slot = Some(alt);
                        }
                    }
                }
                Step::Single(map) => {
                    for slot in run.iter_mut() {
                        if let Some(alt) = slot.and_then(|n| map.get(n)) {
                            *slot = Some(alt);
                        }
                    }
                }
                Step::Edge(feature, map) => {
                    let before = run.to_vec();
                    let in_word = |i: Option<usize>| {
                        i.and_then(|i| before.get(i).copied().flatten())
                            .is_some_and(|n| self.words.contains(n))
                    };
                    for (i, slot) in run.iter_mut().enumerate() {
                        let Some(alt) = slot.and_then(|n| map.get(n)) else {
                            continue;
                        };
                        let neighbour = if *feature == AlternateFeature::Init {
                            i.checked_sub(1)
                        } else {
                            Some(i + 1)
                        };
                        if !in_word(neighbour) {
                            *slot = Some(alt);
                        }
                    }
                }
                Step::Frac(rule) => {
                    let numr: BTreeMap<&str, &str> = rule.numr.iter().copied().collect();
                    let is_figure = |n: Option<&str>| n.is_some_and(|n| numr.contains_key(n));
                    // The slash between two figures is the fraction slash.
                    if let Some((slash, fraction)) = rule.slash {
                        for i in 1..run.len().saturating_sub(1) {
                            if run[i] == Some(slash)
                                && is_figure(run[i - 1])
                                && is_figure(run[i + 1])
                            {
                                run[i] = Some(fraction);
                            }
                        }
                    }
                    // A figure is a numerator when an unbroken run of
                    // figures leads from it to the slash.
                    for i in 0..run.len() {
                        if !is_figure(run[i]) {
                            continue;
                        }
                        let mut j = i + 1;
                        while j < run.len() && j - i - 1 < FRACTION_DIGITS && is_figure(run[j]) {
                            j += 1;
                        }
                        if j - i - 1 < FRACTION_DIGITS
                            && j < run.len()
                            && run[j].is_some()
                            && run[j] == rule.fraction
                            && let Some(n) = run[i].and_then(|n| numr.get(n))
                        {
                            run[i] = Some(n);
                        }
                    }
                    // A figure after the slash, or after a denominator, is
                    // a denominator.
                    let dnom: BTreeMap<&str, &str> = rule.dnom.iter().copied().collect();
                    let dnoms: BTreeSet<&str> = rule.dnom.iter().map(|(_, d)| *d).collect();
                    for i in 1..run.len() {
                        let after = run[i - 1]
                            .is_some_and(|p| Some(p) == rule.fraction || dnoms.contains(p));
                        if let (true, Some(d)) = (after, run[i].and_then(|n| dnom.get(n))) {
                            run[i] = Some(d);
                        }
                    }
                }
                Step::Ordn(rule) => {
                    let sups: BTreeMap<&str, &str> = rule.letters.iter().copied().collect();
                    let raised: BTreeSet<&str> = rule.letters.iter().map(|(_, s)| *s).collect();
                    for i in 1..run.len() {
                        let after = run[i - 1]
                            .is_some_and(|p| rule.figures.contains(&p) || raised.contains(p));
                        if let (true, Some(s)) = (after, run[i].and_then(|n| sups.get(n))) {
                            run[i] = Some(s);
                        }
                    }
                }
            }
        }
    }
}

/// The OpenType script that a character is written in. It is `latn`,
/// `cyrl`, `hani`, `arab` or `dev2` for the scripts that `locl` serves
/// here, and `None` for any other script.
fn char_script(c: char) -> Option<&'static str> {
    match crate::score::script_of_char(c)? {
        "latin" => Some("latn"),
        "cyrillic" => Some("cyrl"),
        "han" => Some("hani"),
        "arabic" => Some("arab"),
        "devanagari" => Some("dev2"),
        "bengali" => Some("bng2"),
        "gurmukhi" => Some("gur2"),
        "gujarati" => Some("guj2"),
        "tamil" => Some("tml2"),
        "telugu" => Some("tel2"),
        "kannada" => Some("knd2"),
        "malayalam" => Some("mlm2"),
        _ => None,
    }
}

/// Read a list of feature tags (`ss01,swsh`), in the form that `render
/// text --features` and the apps' features popover pass them. Empty items
/// are skipped. `locl` cannot be switched on by name, because it follows
/// the text's language.
pub fn parse_features(tags: &[String]) -> Result<Vec<AlternateFeature>> {
    let mut out = Vec::new();
    for tag in tags.iter().map(|t| t.trim()).filter(|t| !t.is_empty()) {
        let f = AlternateFeature::parse(tag).map_err(|e| {
            e.with_hint("Name features the font's alternates ship in (`font features` lists them): salt, ss01 to ss20, swsh, init, fina, case, zero, frac, numr, dnom, sups, subs, ordn, tnum, pnum, smcp or c2sc.")
        })?;
        if f == AlternateFeature::Locl {
            return Err(Error::new(
                ErrorCode::Usage,
                "`locl` follows the language of the text rather than a switch",
            )
            .with_hint("Pass the language instead, as in --language BGR."));
        }
        if !out.contains(&f) {
            out.push(f);
        }
    }
    Ok(out)
}

/// One feature that the font has alternates under, as `font features` and
/// the apps' features popover list it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct FeatureSummary {
    /// The OpenType tag: `salt`, `ss01`, `swsh`, `init`, `smcp`, `frac`…
    pub tag: String,
    /// For `locl`, the OpenType language whose text uses the forms (`JAN`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    /// For `locl`, the same language as a BCP 47 tag (`ja`). Text is tagged
    /// with this spelling.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locale: Option<String>,
    /// The name that a person sees: a stylistic set's own name when the
    /// font gives one, else the plain name of the feature.
    pub name: String,
    /// Whether the name comes from the font (as a stylistic set's name
    /// does).
    pub named: bool,
    /// Where the alternates apply:
    /// - `everywhere`;
    /// - `word_start` or `word_end`;
    /// - `language`: in text tagged with the language;
    /// - `fraction`: numerators up to the slash, denominators after it;
    /// - `after_figures`.
    pub applies: String,
    /// The alternates, each with the glyph that it stands in for. A rule
    /// lists the alternates that it picks from.
    pub alternates: Vec<AlternatePair>,
}

/// One alternate and the glyph that it stands in for.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AlternatePair {
    pub glyph: String,
    pub of: String,
}

/// The feature's name as a person sees it.
pub fn feature_name(font: &Font, feature: AlternateFeature) -> String {
    font.feature_names
        .get(&feature.tag())
        .cloned()
        .unwrap_or_else(|| feature.plain_name())
}

fn pairs<'a>(map: impl IntoIterator<Item = (&'a str, &'a str)>) -> Vec<AlternatePair> {
    map.into_iter()
        .map(|(of, glyph)| AlternatePair {
            glyph: glyph.to_owned(),
            of: of.to_owned(),
        })
        .collect()
}

/// Every feature that the font has alternates under, in the order that the
/// features apply. The rules (`frac`, `ordn`) are included when the font
/// has the glyphs that they need.
pub fn features(font: &Font) -> Vec<FeatureSummary> {
    let subs = substitutions(font);
    let summary = |feature: AlternateFeature, language: Option<&str>, alternates| FeatureSummary {
        tag: feature.tag(),
        language: language.map(str::to_owned),
        locale: language.and_then(language_bcp47).map(str::to_owned),
        name: feature_name(font, feature),
        named: font.feature_names.contains_key(&feature.tag()),
        applies: match feature {
            AlternateFeature::Init => "word_start",
            AlternateFeature::Fina => "word_end",
            AlternateFeature::Locl => "language",
            AlternateFeature::Frac => "fraction",
            AlternateFeature::Ordn => "after_figures",
            _ => "everywhere",
        }
        .into(),
        alternates,
    };
    let mut out = Vec::new();
    for feature in feature_order() {
        match feature {
            AlternateFeature::Frac => {
                if let Some(rule) = frac_rule(font, &subs) {
                    let mut alts = pairs(rule.numr.iter().copied());
                    alts.extend(pairs(rule.dnom.iter().copied()));
                    alts.extend(pairs(rule.slash));
                    out.push(summary(feature, None, alts));
                }
            }
            AlternateFeature::Ordn => {
                if let Some(rule) = ordn_rule(font, &subs) {
                    out.push(summary(feature, None, pairs(rule.letters.iter().copied())));
                }
            }
            _ => {
                for s in subs.iter().filter(|s| s.feature == feature) {
                    out.push(summary(feature, s.language, pairs(s.map.clone())));
                }
            }
        }
    }
    out
}

/// The alternates of `base`, in the order that their features apply.
pub fn alternates_of<'a>(font: &'a Font, base: &str) -> Vec<&'a Glyph> {
    let mut out: Vec<&Glyph> = font
        .ordered_glyphs()
        .filter(|g| g.alternate.as_ref().is_some_and(|a| a.of == base))
        .collect();
    let order = feature_order();
    out.sort_by_key(|g| {
        g.alternate.as_ref().map(|a| {
            (
                order.iter().position(|f| *f == a.feature),
                a.language.clone(),
            )
        })
    });
    out
}

/// Every alternate, grouped by the glyph that it stands in for. Each group
/// is in the order that its features apply, as [`alternates_of`] gives
/// them. This takes one pass over the font, so a grid of thousands of
/// glyphs reads its alternates once instead of once for each glyph.
pub fn alternates_by_base(font: &Font) -> BTreeMap<&str, Vec<&Glyph>> {
    let order = feature_order();
    let mut by_base: BTreeMap<&str, Vec<&Glyph>> = BTreeMap::new();
    for g in font.ordered_glyphs() {
        if let Some(alternate) = &g.alternate {
            by_base.entry(alternate.of.as_str()).or_default().push(g);
        }
    }
    for group in by_base.values_mut() {
        group.sort_by_key(|g| {
            g.alternate.as_ref().map(|a| {
                (
                    order.iter().position(|f| *f == a.feature),
                    a.language.clone(),
                )
            })
        });
    }
    by_base
}

/// The feature code for the font's alternates. It has three parts:
/// - the language systems that `locl` needs;
/// - `aalt`, which must come before every other feature;
/// - the lookups and features themselves, written before the ligatures.
///
/// All parts are empty when the font has no alternates.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FeatureCode {
    /// The `(script, language)` pairs that `locl` registers under.
    pub languages: Vec<(&'static str, String)>,
    pub aalt: String,
    pub body: String,
}

fn class(names: &[&str]) -> String {
    format!("[{}]", names.join(" "))
}

/// Feature code for every alternate (see the module docs).
pub fn feature_code(font: &Font) -> FeatureCode {
    let subs = substitutions(font);
    if subs.is_empty() {
        return FeatureCode::default();
    }
    // aalt: every alternate of every glyph, including a language's own
    // forms, in the order that the features apply. The regional forms
    // matter for more than the glyph palette. Core Text applies a
    // language's entry (`hani`/`JAN`) only in a font where some default
    // entry lists a feature. A Han font set solid has no other such
    // feature. So `aalt` under each script's default entry is the only
    // thing that lets Core Text apply the font's `locl` at all.
    let mut all: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for s in &subs {
        for (base, alt) in &s.map {
            let alts = all.entry(base).or_default();
            if !alts.contains(alt) {
                alts.push(alt);
            }
        }
    }
    let mut aalt = String::new();
    if !all.is_empty() {
        aalt.push_str("feature aalt {\n");
        for (base, alts) in &all {
            aalt.push_str(&format!("    sub {base} from [{}];\n", alts.join(" ")));
        }
        aalt.push_str("} aalt;\n");
    }

    let mut languages: Vec<(&'static str, String)> = Vec::new();
    let mut body = String::from("# Alternates, from each glyph's `alternate`.\n");
    if subs.iter().any(|s| s.feature.is_contextual()) {
        let words: Vec<&str> = word_glyphs(font).into_iter().collect();
        body.push_str(&format!(
            "@loveletter_alternate_word = {};\n",
            class(&words)
        ));
    }
    let lookup_of = |name: &str, map: &FeatureMap<'_>| {
        let (from, to): (Vec<&str>, Vec<&str>) = map.iter().map(|(b, a)| (*b, *a)).unzip();
        format!(
            "lookup {name} {{\n    sub {} by {};\n}} {name};\n",
            class(&from),
            class(&to)
        )
    };
    for feature in feature_order() {
        let tag = feature.tag();
        match feature {
            AlternateFeature::Locl => {
                let locl: Vec<&Substitution<'_>> = subs
                    .iter()
                    .filter(|s| s.feature == AlternateFeature::Locl)
                    .collect();
                let mut block = String::new();
                let mut by_script: BTreeMap<&str, Vec<(&str, String)>> = BTreeMap::new();
                for s in locl {
                    let Some(language) = s.language else { continue };
                    let Some(scripts) = language_scripts(language) else {
                        continue;
                    };
                    let name = format!("loveletter_alternate_locl_{language}");
                    body.push_str(&lookup_of(&name, &s.map));
                    // Register under every script that a text engine uses
                    // to look the language up: `hani` for a Han run in
                    // HarfBuzz, and the language's own script (`kana`,
                    // `hang`) in Core Text.
                    for script in scripts {
                        by_script
                            .entry(script)
                            .or_default()
                            .push((language, name.clone()));
                        languages.push((script, language.to_owned()));
                    }
                }
                for (script, langs) in by_script {
                    block.push_str(&format!("    script {script};\n"));
                    for (language, name) in langs {
                        block.push_str(&format!(
                            "    language {language} exclude_dflt;\n    lookup {name};\n"
                        ));
                    }
                }
                if !block.is_empty() {
                    body.push_str(&format!("feature locl {{\n{block}}} locl;\n"));
                }
            }
            AlternateFeature::Frac => {
                let Some(rule) = frac_rule(font, &subs) else {
                    continue;
                };
                let Some(fraction) = rule.fraction else {
                    continue;
                };
                let (figs, numr): (Vec<&str>, Vec<&str>) = rule.numr.iter().copied().unzip();
                let dnom: Vec<&str> = rule.dnom.iter().map(|(_, d)| *d).collect();
                let (figs, numr, dnom) = (class(&figs), class(&numr), class(&dnom));
                body.push_str("feature frac {\n");
                // The slash between two figures becomes the fraction slash.
                if let Some((slash, fraction)) = rule.slash {
                    body.push_str(&format!(
                        "    lookup loveletter_alternate_frac_slash {{\n        sub {figs} {slash}' {figs} by {fraction};\n    }} loveletter_alternate_frac_slash;\n"
                    ));
                }
                // Figures up to the slash become numerators. There is one
                // rule for each run length, and each rule looks ahead over
                // the figures in between.
                body.push_str("    lookup loveletter_alternate_frac_numr {\n");
                for between in 0..FRACTION_DIGITS {
                    let ahead = vec![figs.as_str(); between].join(" ");
                    let ahead = if ahead.is_empty() {
                        String::new()
                    } else {
                        format!("{ahead} ")
                    };
                    body.push_str(&format!(
                        "        sub {figs}' {ahead}{fraction} by {numr};\n"
                    ));
                }
                body.push_str("    } loveletter_alternate_frac_numr;\n");
                // Figures after the slash, or after a denominator, become
                // denominators.
                let dnoms = dnom.trim_start_matches('[').trim_end_matches(']');
                body.push_str(&format!(
                    "    lookup loveletter_alternate_frac_dnom {{\n        sub [{fraction} {dnoms}] {figs}' by {dnom};\n    }} loveletter_alternate_frac_dnom;\n"
                ));
                body.push_str("} frac;\n");
            }
            AlternateFeature::Ordn => {
                let Some(rule) = ordn_rule(font, &subs) else {
                    continue;
                };
                let (letters, raised): (Vec<&str>, Vec<&str>) =
                    rule.letters.iter().copied().unzip();
                body.push_str(&format!(
                    "lookup loveletter_alternate_ordn_raise {{\n    sub {} by {};\n}} loveletter_alternate_ordn_raise;\n",
                    class(&letters),
                    class(&raised)
                ));
                body.push_str(&format!(
                    "feature ordn {{\n    lookup loveletter_alternate_ordn {{\n        sub [{} {}] {}' lookup loveletter_alternate_ordn_raise;\n    }} loveletter_alternate_ordn;\n}} ordn;\n",
                    rule.figures.join(" "),
                    raised.join(" "),
                    class(&letters)
                ));
            }
            _ => {
                let Some(s) = subs.iter().find(|s| s.feature == feature) else {
                    continue;
                };
                let name = format!("loveletter_alternate_{tag}");
                body.push_str(&lookup_of(&name, &s.map));
                body.push_str(&format!("feature {tag} {{\n"));
                if let Some(set_name) = font.feature_names.get(&tag).filter(|_| feature.is_set()) {
                    body.push_str(&format!(
                        "    featureNames {{\n        name \"{}\";\n    }};\n",
                        fea_string(set_name)
                    ));
                }
                let from: Vec<&str> = s.map.keys().copied().collect();
                let from = class(&from);
                match feature {
                    AlternateFeature::Init => body.push_str(&format!(
                        "    lookup {name}_context {{\n        ignore sub @loveletter_alternate_word {from}';\n        sub {from}' lookup {name};\n    }} {name}_context;\n"
                    )),
                    AlternateFeature::Fina => body.push_str(&format!(
                        "    lookup {name}_context {{\n        ignore sub {from}' @loveletter_alternate_word;\n        sub {from}' lookup {name};\n    }} {name}_context;\n"
                    )),
                    _ => body.push_str(&format!("    lookup {name};\n")),
                }
                body.push_str(&format!("}} {tag};\n"));
            }
        }
    }
    // In a script face, the forms for a word's ends are on by default. A
    // text engine never turns `init` and `fina` on by itself for a Latin
    // run, so the font ships them in `calt` as well.
    if edge_forms_on_by_default(font) {
        let edges: Vec<String> = subs
            .iter()
            .filter(|s| s.feature.is_contextual())
            .map(|s| {
                format!(
                    "    lookup loveletter_alternate_{}_context;\n",
                    s.feature.tag()
                )
            })
            .collect();
        if !edges.is_empty() {
            body.push_str(&format!("feature calt {{\n{}}} calt;\n", edges.concat()));
        }
    }
    FeatureCode {
        languages,
        aalt,
        body,
    }
}

/// A name written as a string in a feature file, which cannot hold a
/// double quote.
fn fea_string(name: &str) -> String {
    name.replace('"', "\u{201D}")
}

/// Check a stylistic set's name before it is stored.
pub fn validate_feature_name(feature: AlternateFeature, name: &str) -> Result<()> {
    if !feature.is_set() {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("only a stylistic set carries a name of its own, and `{feature}` is not one"),
        )
        .with_detail("feature", feature.tag())
        .with_hint("Name a set ss01 to ss20, or leave --name out."));
    }
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 64 || trimmed.chars().any(char::is_control) {
        return Err(Error::new(
            ErrorCode::Validation,
            "a stylistic set's name is a short line of text",
        )
        .with_detail("name", name)
        .with_hint("Use one to 64 characters on one line, as in \"Swash capitals\"."));
    }
    Ok(())
}

/// Check that `glyph` may become the alternate that `alternate` describes.
pub(crate) fn validate_alternate(font: &Font, glyph: &str, alternate: &Alternate) -> Result<()> {
    font.glyph(glyph)?;
    font.glyph(&alternate.of)?;
    let feature = alternate.feature;
    if feature.is_rule() {
        let made_of = if feature == AlternateFeature::Frac {
            "numerators and denominators (numr, dnom)"
        } else {
            "superior letters (sups)"
        };
        return Err(Error::new(
            ErrorCode::Validation,
            format!("`{feature}` is a rule over {made_of}, so no glyph is an alternate under it"),
        )
        .with_detail("feature", feature.tag())
        .with_hint(format!(
            "`font features add {feature}` makes what it needs from the font's own glyphs."
        )));
    }
    match (&alternate.language, feature) {
        (None, AlternateFeature::Locl) => {
            return Err(Error::new(
                ErrorCode::Validation,
                "a language's own form needs the language",
            )
            .with_detail("glyph", glyph)
            .with_hint(format!(
                "Pass it, as in `glyph alternate {glyph} --of {} --feature locl --language BGR`.",
                alternate.of
            )));
        }
        (Some(language), AlternateFeature::Locl) => validate_language(language)?,
        (Some(_), _) => {
            return Err(Error::new(
                ErrorCode::Validation,
                format!("only `locl` takes a language, and `{feature}` is not it"),
            )
            .with_detail("feature", feature.tag())
            .with_hint("Leave --language out, or use --feature locl."));
        }
        (None, _) => {}
    }
    if alternate.of == glyph {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("glyph `{glyph}` cannot be an alternate of itself"),
        )
        .with_detail("glyph", glyph)
        .with_hint("Name the glyph it stands in for with --of."));
    }
    // An alternate may have an alternate of its own only under a feature
    // that applies after its own feature (as with the tabular form of the
    // slashed zero). The text engine reaches it when both features are on.
    let order = feature_order();
    let applies_before = |a: AlternateFeature, b: AlternateFeature| {
        order.iter().position(|f| *f == a) < order.iter().position(|f| *f == b)
    };
    if let Some(of_alt) = &font.glyph(&alternate.of)?.alternate
        && !applies_before(of_alt.feature, feature)
    {
        return Err(Error::new(
            ErrorCode::Validation,
            format!(
                "`{}` is an alternate itself, so it cannot have one",
                alternate.of
            ),
        )
        .with_detail("of", alternate.of.as_str())
        .with_hint(
            "Make the glyph an alternate of the glyph the text types, under another feature.",
        ));
    }
    if let Some(user) = font.ordered_glyphs().find(|g| {
        g.alternate
            .as_ref()
            .is_some_and(|a| a.of == glyph && !applies_before(feature, a.feature))
    }) {
        return Err(Error::new(
            ErrorCode::Validation,
            format!(
                "`{glyph}` has an alternate of its own (`{}`), so it cannot be one",
                user.name
            ),
        )
        .with_detail("glyph", glyph)
        .with_hint(format!(
            "Remove that first: `glyph alternate {} --remove`.",
            user.name
        )));
    }
    if let Some(taken) = font.ordered_glyphs().find(|g| {
        g.name != glyph
            && g.alternate.as_ref().is_some_and(|a| {
                a.of == alternate.of && a.feature == feature && a.language == alternate.language
            })
    }) {
        return Err(Error::new(
            ErrorCode::Validation,
            format!(
                "`{}` already has an alternate under {feature}: `{}`",
                alternate.of, taken.name
            ),
        )
        .with_detail("glyph", taken.name.as_str())
        .with_hint("A feature switches one glyph in for each glyph: put this one in a stylistic set (ss01 to ss20) instead."));
    }
    Ok(())
}

/// The name of an accented letter's alternate: the accented name with the
/// alternate's suffix (`Uacute.salt` beside `U.salt`). When the alternate's
/// name has no suffix, the feature's tag is used instead.
fn accented_name(accented: &str, base: &str, alternate: &str, feature: AlternateFeature) -> String {
    let suffix = alternate
        .strip_prefix(base)
        .and_then(|s| s.strip_prefix('.'))
        .filter(|s| !s.is_empty())
        .map_or_else(|| feature.tag(), str::to_owned);
    format!("{accented}.{suffix}")
}

/// The accented letters built on `base`: those whose first component that
/// is not a mark is `base`.
fn built_on<'a>(font: &'a Font, base: &str) -> Vec<&'a Glyph> {
    font.ordered_glyphs()
        .filter(|g| g.alternate.is_none() && g.name != base)
        .filter(|g| {
            g.components
                .iter()
                .find(|c| font.glyphs.get(&c.base).is_none_or(|b| !b.is_mark()))
                .is_some_and(|c| c.base == base)
        })
        .collect()
}

/// The accented letters' alternates for `glyph`. `glyph` is already in
/// `scratch` as the alternate of `of` under `alternate`'s feature. Each
/// accented letter built on `of` gets an alternate built on `glyph`, with
/// its marks placed on `glyph` by their anchors. So the new alternate
/// follows every change to `glyph`. Each one is inserted into `scratch`,
/// drawn, and returned. Names that are already taken are left alone.
pub(crate) fn accented_alternates(
    scratch: &mut Font,
    original: &Font,
    glyph: &str,
    alternate: &Alternate,
) -> Result<Vec<Glyph>> {
    let of = alternate.of.as_str();
    let alt_advance = scratch.glyph(glyph)?.advance;
    let base_advance = scratch.glyph(of)?.advance;
    let mut made_all = Vec::new();
    for user in built_on(original, of) {
        // Only a letter that has two cases gets a small capital. ª is built
        // on `a` but has no capital, so it gets none.
        let cased = |c: &char| {
            c.to_uppercase().ne(std::iter::once(*c)) || c.to_lowercase().ne(std::iter::once(*c))
        };
        if matches!(
            alternate.feature,
            AlternateFeature::Smcp | AlternateFeature::C2sc
        ) && !user.unicodes.is_empty()
            && !user.unicodes.iter().any(cased)
        {
            continue;
        }
        let new_name = accented_name(&user.name, of, glyph, alternate.feature);
        let taken = scratch.glyphs.contains_key(&new_name)
            || scratch.ordered_glyphs().any(|g| {
                g.alternate.as_ref().is_some_and(|a| {
                    a.of == user.name
                        && a.feature == alternate.feature
                        && a.language == alternate.language
                })
            });
        if taken {
            continue;
        }
        let mut made = user.clone();
        made.name = new_name.clone();
        made.unicodes.clear();
        made.alternate = Some(Alternate {
            of: user.name.clone(),
            ..alternate.clone()
        });
        for c in &mut made.components {
            if c.base == of {
                c.base = glyph.to_owned();
            }
        }
        made.advance = match scratch.monospace {
            Some(width) => width,
            None => (user.advance - base_advance + alt_advance).max(0.0),
        };
        scratch.insert_glyph(made);
        crate::ops::reexpand(scratch, &new_name)?;
        made_all.push(scratch.glyph(&new_name)?.clone());
    }
    Ok(made_all)
}

/// What making a glyph an alternate changed, for a reply: the accented
/// alternates that were made (or removed) along with it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AlternateChange {
    pub glyph: String,
    pub alternate: Option<Alternate>,
    /// The accented letters' alternates that were made with it
    /// (`Uacute.salt` for `U.salt`).
    pub accented: Vec<String>,
    /// The accented letters' alternates that were removed with it.
    pub removed: Vec<String>,
}

/// Make `glyph` the alternate of `of` under `feature`, as one change. The
/// change does three things:
/// - it records on the glyph that it is an alternate;
/// - it gives every accented letter built on `of` a matching alternate
///   built on `glyph`, with its marks placed on `glyph` by their anchors,
///   so the alternate follows every change to `glyph`;
/// - it gives a stylistic set the name `name`, when one is given.
pub fn alternate_op(
    font: &Font,
    glyph: &str,
    of: &str,
    feature: AlternateFeature,
    name: Option<&str>,
) -> Result<(Op, AlternateChange)> {
    alternate_op_in(font, glyph, of, feature, None, name)
}

/// [`alternate_op`] for a language's own form. For `locl`, `language` is
/// the language as an OpenType tag (`JAN`, `BGR`) or a BCP 47 tag (`ja`,
/// `bg`), and it is stored as the OpenType tag. It is `None` for every
/// other feature.
pub fn alternate_op_in(
    font: &Font,
    glyph: &str,
    of: &str,
    feature: AlternateFeature,
    language: Option<&str>,
    name: Option<&str>,
) -> Result<(Op, AlternateChange)> {
    let language = match language {
        Some(l) if feature == AlternateFeature::Locl => Some(parse_language(l)?.to_owned()),
        Some(l) => Some(l.trim().to_owned()),
        None => None,
    };
    let alternate = Alternate {
        of: of.to_owned(),
        feature,
        language,
    };
    if let Some(name) = name {
        validate_feature_name(feature, name)?;
    }
    validate_alternate(font, glyph, &alternate)?;
    let mut ops = Vec::new();
    let mut scratch = font.clone();
    // When the glyph becomes an alternate again under another feature, the
    // old accented alternates are removed first.
    let (removal, removed) = removal_ops(font, glyph);
    for op in &removal {
        crate::ops::apply(&mut scratch, op)?;
    }
    ops.extend(removal);
    let set = Op::SetAlternate {
        glyph: glyph.to_owned(),
        alternate: Some(alternate.clone()),
    };
    crate::ops::apply(&mut scratch, &set)?;
    ops.push(set);
    let accented: Vec<String> = accented_alternates(&mut scratch, font, glyph, &alternate)?
        .into_iter()
        .map(|g| {
            let name = g.name.clone();
            ops.push(Op::RestoreGlyph { glyph: g });
            name
        })
        .collect();
    if let Some(name) = name {
        ops.push(Op::SetFeatureName {
            feature,
            name: Some(name.trim().to_owned()),
        });
    }
    let label = format!("{glyph} is the {feature} alternate of {of}");
    Ok((
        Op::Batch {
            label: Some(label),
            ops,
        },
        AlternateChange {
            glyph: glyph.to_owned(),
            alternate: Some(alternate),
            accented,
            removed,
        },
    ))
}

/// The accented alternates that were made for `glyph`'s alternate, and the
/// ops that remove them.
fn removal_ops(font: &Font, glyph: &str) -> (Vec<Op>, Vec<String>) {
    let Some(Some(alt)) = font.glyphs.get(glyph).map(|g| g.alternate.as_ref()) else {
        return (Vec::new(), Vec::new());
    };
    let users = built_on(font, &alt.of);
    let names: Vec<String> = font
        .ordered_glyphs()
        .filter(|g| {
            g.alternate.as_ref().is_some_and(|a| {
                a.feature == alt.feature
                    && a.language == alt.language
                    && users.iter().any(|u| a.of == u.name)
            }) && g.components.iter().any(|c| c.base == glyph)
        })
        .map(|g| g.name.clone())
        .collect();
    let ops = names
        .iter()
        .map(|n| Op::DeleteGlyph { name: n.clone() })
        .collect();
    (ops, names)
}

/// Make `glyph` an ordinary glyph again, as one change. The accented
/// alternates that were made with it are removed too. Undo brings them all
/// back.
pub fn remove_alternate_op(font: &Font, glyph: &str) -> Result<(Op, AlternateChange)> {
    let g = font.glyph(glyph)?;
    let Some(alt) = &g.alternate else {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("`{glyph}` is not an alternate"),
        )
        .with_detail("glyph", glyph)
        .with_hint("`font features` lists the alternates the font has."));
    };
    let (mut ops, removed) = removal_ops(font, glyph);
    ops.push(Op::SetAlternate {
        glyph: glyph.to_owned(),
        alternate: None,
    });
    Ok((
        Op::Batch {
            label: Some(format!("{glyph} is no alternate of {}", alt.of)),
            ops,
        },
        AlternateChange {
            glyph: glyph.to_owned(),
            alternate: None,
            accented: Vec::new(),
            removed,
        },
    ))
}

/// Whether `glyph` has its own kerning on one side: either it is in a
/// kerning class of that side, or a pair names it on that side.
fn kerns_own_way(font: &Font, glyph: &str, left: bool) -> bool {
    let prefix = if left {
        crate::layout::KERN_GROUP_LEFT
    } else {
        crate::layout::KERN_GROUP_RIGHT
    };
    let in_class = font
        .groups
        .iter()
        .any(|(name, members)| name.starts_with(prefix) && members.iter().any(|m| m == glyph));
    let in_pair = if left {
        font.kerning.contains_key(glyph)
    } else {
        font.kerning.values().any(|row| row.contains_key(glyph))
    };
    in_class || in_pair
}

/// The glyph whose kerning `name` uses on one side (`left` for the left of
/// a pair). An alternate kerns as the glyph that it stands in for, unless
/// it has pairs or a class of its own on that side. Any other glyph kerns
/// as itself.
pub fn kerns_as<'a>(font: &'a Font, name: &'a str, left: bool) -> &'a str {
    let mut current = name;
    for _ in 0..4 {
        let Some(alt) = font.glyphs.get(current).and_then(|g| g.alternate.as_ref()) else {
            break;
        };
        if kerns_own_way(font, current, left) || !font.glyphs.contains_key(&alt.of) {
            break;
        }
        current = alt.of.as_str();
    }
    current
}

/// The font's classes and pairs, with every alternate kerning as the glyph
/// that it stands in for. On each side where an alternate has no kerning of
/// its own, it joins its base's classes and takes its base's pairs. The
/// compiler is given this, so the built font kerns as [`kerns_as`]
/// describes.
pub fn kerning_with_alternates(
    font: &Font,
    groups: crate::model::Groups,
    kerning: crate::model::Kerning,
) -> (crate::model::Groups, crate::model::Kerning) {
    let mut groups = groups;
    let mut kerning = kerning;
    let alternates: Vec<(&str, &str, &str)> = font
        .ordered_glyphs()
        .filter(|g| g.alternate.is_some())
        .map(|g| {
            (
                g.name.as_str(),
                kerns_as(font, &g.name, true),
                kerns_as(font, &g.name, false),
            )
        })
        .collect();
    if alternates.is_empty() {
        return (groups, kerning);
    }
    let mut by_left: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut by_right: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (alt, left, right) in &alternates {
        if left != alt {
            by_left.entry(left).or_default().push(alt);
        }
        if right != alt {
            by_right.entry(right).or_default().push(alt);
        }
    }
    for (name, members) in groups.iter_mut() {
        let of = if name.starts_with(crate::layout::KERN_GROUP_LEFT) {
            &by_left
        } else if name.starts_with(crate::layout::KERN_GROUP_RIGHT) {
            &by_right
        } else {
            continue;
        };
        let extra: Vec<String> = members
            .iter()
            .filter_map(|m| of.get(m.as_str()))
            .flatten()
            .map(|a| (*a).to_owned())
            .collect();
        for e in extra {
            if !members.contains(&e) {
                members.push(e);
            }
        }
    }
    let mut add: Vec<(String, String, f64)> = Vec::new();
    for (left, row) in &kerning {
        let lefts: Vec<&str> = std::iter::once(left.as_str())
            .chain(by_left.get(left.as_str()).into_iter().flatten().copied())
            .collect();
        for (right, value) in row {
            let rights: Vec<&str> = std::iter::once(right.as_str())
                .chain(by_right.get(right.as_str()).into_iter().flatten().copied())
                .collect();
            for l in &lefts {
                for r in &rights {
                    if (*l, *r) != (left.as_str(), right.as_str()) {
                        add.push(((*l).to_owned(), (*r).to_owned(), *value));
                    }
                }
            }
        }
    }
    for (l, r, value) in add {
        kerning.entry(l).or_default().entry(r).or_insert(value);
    }
    (groups, kerning)
}
