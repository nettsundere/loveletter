//! Indic clusters: how a typed run of consonants, viramas and vowel signs
//! becomes the glyphs that a text engine draws. The rules are read off the
//! font's own glyphs.
//!
//! The module works from three facts, and none of them is feature code
//! written by hand:
//!
//! - each glyph's `reordering` descriptor: a conjunct (`akhn`), a reduced
//!   form (`half`, `blwf`, `abvf`, `pstf`, `pref`) or the reph (`rphf`);
//! - a nukta letter's code point: its canonical decomposition names the
//!   consonant and the nukta it stands for (क़ is क and ़), so a font that
//!   draws क़ gets the `nukt` lookup that forms it from the two;
//! - the reach of a pre-base vowel sign (ि): glyphs named after the sign
//!   (`i_matra.long`) are the same sign drawn to reach further. Before each
//!   base, the `pres` lookup draws the one whose hook lands nearest the
//!   base's `top` anchor. When a letter is redrawn, the lookup picks again
//!   the sign that reaches it.
//!
//! A text engine (HarfBuzz, Core Text) reorders a cluster before it applies
//! the font's lookups. This module's [`ClusterRules`] does the same, in the
//! same order, for the layout, so `layout` and `shape` report the same line.
//! The lookups are written for both of the script's OpenType tags. The old
//! Indic specification (`deva`) moves the virama after the consonant, and the
//! new one (`dev2`) leaves it in front. So a post-base form is reached with
//! its virama on either side.

use std::collections::BTreeMap;

use crate::model::{AlternateFeature, Font, Glyph, HalfForm, IndicScript, joining_base};

/// The reordering features, in the order in which a text engine applies them.
pub const FEATURES: [&str; 8] = [
    "nukt", "akhn", "rphf", "pref", "blwf", "abvf", "half", "pstf",
];

/// One lookup line: in `feature`, for `script`, the glyphs `from` become the
/// glyph `to`. The glyphs of `from` are in the order that the engine holds
/// them at that point.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Substitution<'a> {
    pub feature: &'static str,
    pub script: IndicScript,
    pub from: Vec<&'a str>,
    pub to: &'a str,
}

/// The consonant and nukta a nukta letter decomposes into, by Unicode's
/// canonical decomposition: क़ (U+0958) is क (U+0915) and ़ (U+093C).
pub fn nukta_parts(c: char) -> Option<(char, char)> {
    let (base, nukta) = match u32::from(c) {
        0x0929 => (0x0928, 0x093C),
        0x0931 => (0x0930, 0x093C),
        0x0934 => (0x0933, 0x093C),
        0x0958 => (0x0915, 0x093C),
        0x0959 => (0x0916, 0x093C),
        0x095A => (0x0917, 0x093C),
        0x095B => (0x091C, 0x093C),
        0x095C => (0x0921, 0x093C),
        0x095D => (0x0922, 0x093C),
        0x095E => (0x092B, 0x093C),
        0x095F => (0x092F, 0x093C),
        0x09DC => (0x09A1, 0x09BC),
        0x09DD => (0x09A2, 0x09BC),
        0x09DF => (0x09AF, 0x09BC),
        _ => return None,
    };
    Some((char::from_u32(base)?, char::from_u32(nukta)?))
}

/// The role that a character plays in a cluster.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Class {
    Consonant,
    Nukta,
    Virama,
    /// A vowel sign drawn before its consonant (ि).
    PreBaseMatra,
    /// Any other vowel sign.
    Matra,
    /// Anusvara, candrabindu, visarga: they close a cluster.
    Modifier,
    /// An independent vowel.
    Vowel,
    /// A form made by a lookup (a half form, a reph), or anything else.
    Other,
}

fn block_start(script: IndicScript) -> u32 {
    match script {
        IndicScript::Devanagari => 0x0900,
        IndicScript::Bengali => 0x0980,
        IndicScript::Gurmukhi => 0x0A00,
        IndicScript::Gujarati => 0x0A80,
        IndicScript::Tamil => 0x0B80,
        IndicScript::Telugu => 0x0C00,
        IndicScript::Kannada => 0x0C80,
        IndicScript::Malayalam => 0x0D00,
    }
}

fn class_of(c: char) -> Class {
    let Some(script) = IndicScript::of_char(c) else {
        return Class::Other;
    };
    let offset = u32::from(c) - block_start(script);
    // The vowel signs that a text engine moves in front of their base, as the
    // engine's own matra table lists them: the i-matra in Devanagari, Gurmukhi
    // and Gujarati; the i, e and ai matras in Bengali; the e, ee and ai matras
    // in Tamil and Malayalam. Telugu and Kannada have none: there every matra
    // sits before the below forms but after its base. Devanagari also counts
    // 0x4E, which the new Indic specification moves before the base.
    let pre_base = match script {
        IndicScript::Devanagari => matches!(offset, 0x3F | 0x4E),
        IndicScript::Bengali => matches!(offset, 0x3F | 0x47 | 0x48),
        IndicScript::Gurmukhi | IndicScript::Gujarati => matches!(offset, 0x3F),
        IndicScript::Tamil | IndicScript::Malayalam => matches!(offset, 0x46..=0x48),
        IndicScript::Telugu | IndicScript::Kannada => false,
    };
    if pre_base {
        return Class::PreBaseMatra;
    }
    match offset {
        // Some scripts put a letter at an offset that the other scripts use for
        // another class. Bengali's khanda ta (ৎ) at 0x4E is a consonant.
        // Gurmukhi's tippi and addak (0x70, 0x71) close a cluster rather than
        // start one. (The Malayalam chillu letters ൺ ൻ ർ ൽ ൾ ൿ sit at
        // 0x7A..0x7F, which the arms below already count as consonants. In
        // Malayalam, 0x72..0x77 are the fraction signs ൲ ൳ ൴ ൵ ൶ ൷, not letters.)
        0x4E if script == IndicScript::Bengali => Class::Consonant,
        0x72..=0x77 if script == IndicScript::Malayalam => Class::Other,
        0x70 | 0x71 if script == IndicScript::Gurmukhi => Class::Modifier,
        0x00..=0x03 | 0x51..=0x54 => Class::Modifier,
        0x04..=0x14 | 0x60 | 0x61 | 0x72..=0x77 => Class::Vowel,
        0x15..=0x39 | 0x58..=0x5F | 0x70 | 0x71 | 0x78..=0x7F => Class::Consonant,
        0x3C => Class::Nukta,
        0x4D => Class::Virama,
        0x3A | 0x3B | 0x3E..=0x4C | 0x4E | 0x4F | 0x55..=0x57 | 0x62 | 0x63 => Class::Matra,
        _ => Class::Other,
    }
}

/// Whether `c` is a vowel sign drawn before its consonant.
pub fn is_pre_base_matra(c: char) -> bool {
    class_of(c) == Class::PreBaseMatra
}

/// Whether `c` is a vowel sign of an Indic script, before or after its
/// consonant.
pub fn is_vowel_sign(c: char) -> bool {
    matches!(class_of(c), Class::Matra | Class::PreBaseMatra)
}

/// Every reordering lookup line that the font's glyphs imply, in feature
/// order. When the font lacks a form's letters or its virama, no text can
/// reach the form. Such a form is left out, and `check` names it instead.
pub fn substitutions<'a>(font: &'a Font) -> Vec<Substitution<'a>> {
    let by_char: BTreeMap<char, &str> = font
        .ordered_glyphs()
        .flat_map(|g| g.unicodes.iter().map(move |c| (*c, g.name.as_str())))
        .collect();
    let mut out = Vec::new();
    // Each script's virama, found once for the whole set.
    let mut viramas: Vec<(crate::model::IndicScript, Option<&'a str>)> = Vec::new();
    for glyph in font.ordered_glyphs() {
        // A nukta letter: the consonant and the nukta, typed apart or
        // decomposed by the engine, become the letter.
        for c in &glyph.unicodes {
            let Some((base, nukta)) = nukta_parts(*c) else {
                continue;
            };
            let (Some(script), Some(base), Some(nukta)) = (
                IndicScript::of_char(*c),
                by_char.get(&base),
                by_char.get(&nukta),
            ) else {
                continue;
            };
            out.push(Substitution {
                feature: "nukt",
                script,
                from: vec![*base, *nukta],
                to: glyph.name.as_str(),
            });
        }
        let Some(reordering) = &glyph.reordering else {
            continue;
        };
        let Some(script) = font.reordering_script(&glyph.name, reordering) else {
            continue;
        };
        let found = match viramas.iter().find(|(s, _)| *s == script) {
            Some((_, found)) => *found,
            None => {
                let found = font.virama(script);
                viramas.push((script, found));
                found
            }
        };
        let Some(halant) = found else {
            continue;
        };
        if !reordering.conjunct_of.is_empty() {
            if reordering
                .conjunct_of
                .iter()
                .any(|c| !font.glyphs.contains_key(c))
            {
                continue;
            }
            let mut from = Vec::new();
            for (i, c) in reordering.conjunct_of.iter().enumerate() {
                if i > 0 {
                    from.push(halant);
                }
                from.push(c.as_str());
            }
            out.push(Substitution {
                feature: "akhn",
                script,
                from,
                to: glyph.name.as_str(),
            });
            continue;
        }
        // The name of a reduced form or a reph gives its letter before the
        // first dot, and that letter is in the font: the script was read off it.
        let Some(letter) = reordering.letters(&glyph.name).first().copied() else {
            continue;
        };
        let line = |feature: &'static str, from: Vec<&'a str>| Substitution {
            feature,
            script,
            from,
            to: glyph.name.as_str(),
        };
        match (reordering.half_form, reordering.reph) {
            (Some(HalfForm::Half), _) => out.push(line("half", vec![letter, halant])),
            // A form after the base (and the pre-base form, which the engine
            // moves). The new specification keeps the virama in front of its
            // consonant, and the old one moves it behind, so both lines are
            // written.
            (Some(form), _) => {
                let (first, second) = if form.virama_first() {
                    (vec![halant, letter], vec![letter, halant])
                } else {
                    (vec![letter, halant], vec![halant, letter])
                };
                out.push(line(form.feature(), first));
                out.push(line(form.feature(), second));
            }
            (None, true) => out.push(line("rphf", vec![letter, halant])),
            (None, false) => {}
        }
    }
    out.extend(through_language_forms(font, &out));
    // Sort by feature order, and within a feature put the longer sequences
    // first. Then a three-letter conjunct comes before a two-letter one that
    // starts it, and the engine applies the longer one.
    out.sort_by_key(|s| {
        (
            FEATURES.iter().position(|f| *f == s.feature),
            std::cmp::Reverse(s.from.len()),
        )
    });
    out
}

/// A pre-base vowel sign and the drawings of it that reach different
/// lengths: the sign itself first, then each glyph named after it.
#[derive(Debug, Clone)]
struct Reach<'a> {
    matra: &'a str,
    /// Each drawing and how far its hook reaches past its own advance, to
    /// the middle of the stroke.
    ladder: Vec<(&'a str, f64)>,
}

impl<'a> Reach<'a> {
    /// The drawing whose hook lands nearest `target`; the sign itself on a
    /// tie.
    fn best(&self, target: f64) -> &'a str {
        let mut best = (self.matra, f64::INFINITY);
        for (name, reach) in &self.ladder {
            let off = (reach - target).abs();
            if off < best.1 - 0.5 {
                best = (name, off);
            }
        }
        best.0
    }
}

/// A language's own form of a consonant (the Marathi ल, `la.loclMAR`), for
/// each consonant that it stands for, by language. The `locl` feature comes
/// before every reordering lookup. So in text tagged with the language, the
/// cluster holds the form, and only lines that name the form can still make
/// the letter's half form or conjunct.
fn language_forms(font: &Font) -> BTreeMap<&str, BTreeMap<&str, &str>> {
    let mut forms: BTreeMap<&str, BTreeMap<&str, &str>> = BTreeMap::new();
    for glyph in font.ordered_glyphs() {
        let Some(alternate) = &glyph.alternate else {
            continue;
        };
        let (AlternateFeature::Locl, Some(language)) =
            (alternate.feature, alternate.language.as_deref())
        else {
            continue;
        };
        let consonant = font.glyphs.get(&alternate.of).is_some_and(|letter| {
            letter
                .unicodes
                .iter()
                .any(|c| class_of(*c) == Class::Consonant)
        });
        if consonant {
            forms
                .entry(language)
                .or_default()
                .insert(alternate.of.as_str(), glyph.name.as_str());
        }
    }
    forms
}

/// The lines of `lines` again, with each language's forms in place of their
/// letters. Every letter of a line that has a form in the language is
/// replaced at once, because the text is tagged with one language. So the
/// Marathi ल and a virama still make the half ल, as Marathi fonts draw it.
fn through_language_forms<'a>(font: &'a Font, lines: &[Substitution<'a>]) -> Vec<Substitution<'a>> {
    let mut out = Vec::new();
    for forms in language_forms(font).values() {
        for line in lines {
            if !line.from.iter().any(|g| forms.contains_key(g)) {
                continue;
            }
            let from = line
                .from
                .iter()
                .map(|g| forms.get(g).copied().unwrap_or(g))
                .collect();
            out.push(Substitution {
                from,
                ..line.clone()
            });
        }
    }
    out
}

/// Every language's own forms of the consonants.
fn forms_of_consonants(font: &Font) -> std::collections::BTreeSet<&str> {
    language_forms(font)
        .into_values()
        .flat_map(|forms| forms.into_values())
        .collect()
}

/// Half of a glyph's pen width: how far a stroke's ink reaches past its
/// skeleton.
fn half_pen(font: &Font, glyph: &Glyph) -> f64 {
    glyph.pen_under(&font.style_of(glyph).pen).width / 2.0
}

/// How far a sign's hook reaches past its advance, to the middle of the
/// stroke. This is where the hook lands on the glyph after it.
fn reach_of(font: &Font, glyph: &Glyph) -> Option<f64> {
    let ink = crate::lint::outline_bounds(&glyph.outline)?;
    Some(ink.x1 - half_pen(font, glyph) - glyph.advance)
}

/// Where the hook of a pre-base sign lands on a base. This is the base's `top`
/// anchor, where a vowel sign above sits, or else the middle of its rightmost
/// stroke.
fn landing(font: &Font, glyph: &Glyph) -> Option<f64> {
    glyph.base_anchor("top").map(|a| a.x).or_else(|| {
        crate::lint::outline_bounds(&glyph.outline).map(|ink| ink.x1 - half_pen(font, glyph))
    })
}

/// Every pre-base sign the font draws in more than one reach.
fn reaches(font: &Font) -> Vec<Reach<'_>> {
    let mut out = Vec::new();
    for sign in font
        .ordered_glyphs()
        .filter(|g| g.unicodes.iter().any(|c| is_pre_base_matra(*c)))
    {
        let Some(own) = reach_of(font, sign) else {
            continue;
        };
        let mut ladder = vec![(sign.name.as_str(), own)];
        for variant in font.ordered_glyphs().filter(|g| {
            joining_base(&g.name) == Some(sign.name.as_str())
                && g.unicodes.is_empty()
                && g.reordering.is_none()
                && g.alternate.is_none()
                && g.shaping.is_none()
                && g.ligature_of.is_empty()
        }) {
            if let Some(reach) = reach_of(font, variant) {
                ladder.push((variant.name.as_str(), reach));
            }
        }
        if ladder.len() > 1 {
            out.push(Reach {
                matra: sign.name.as_str(),
                ladder,
            });
        }
    }
    out
}

/// The glyphs that a pre-base sign can stand before: the consonants, their
/// nukta letters, a language's own forms of them and the conjuncts.
fn bases(font: &Font) -> Vec<&Glyph> {
    let forms = forms_of_consonants(font);
    font.ordered_glyphs()
        .filter(|g| !g.is_mark())
        .filter(|g| {
            g.unicodes.iter().any(|c| class_of(*c) == Class::Consonant)
                || forms.contains(g.name.as_str())
                || g.reordering
                    .as_ref()
                    .is_some_and(|r| !r.conjunct_of.is_empty())
        })
        .collect()
}

/// The half forms that a text can reach: those that the `half` lookup makes.
fn half_forms(font: &Font) -> Vec<&Glyph> {
    let made: Vec<&str> = substitutions(font)
        .into_iter()
        .filter(|s| s.feature == "half")
        .map(|s| s.to)
        .collect();
    font.ordered_glyphs()
        .filter(|g| made.contains(&g.name.as_str()))
        .collect()
}

/// The `pres` code that picks the reach of each pre-base sign from the glyphs
/// after it: a half form and its base, or a base alone. The code is empty
/// when no sign is drawn in more than one reach.
pub fn reach_feature_code(font: &Font) -> String {
    let reaches = reaches(font);
    if reaches.is_empty() {
        return String::new();
    }
    let bases = bases(font);
    let halves = half_forms(font);
    let mut rules = String::new();
    for reach in &reaches {
        // A half form and its base come first, so that the engine applies the
        // longer context.
        for half in &halves {
            let mut picked: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
            for base in &bases {
                let Some(land) = landing(font, base) else {
                    continue;
                };
                let best = reach.best(half.advance + land);
                if best != reach.matra {
                    picked.entry(best).or_default().push(base.name.as_str());
                }
            }
            for (variant, on) in picked {
                rules.push_str(&format!(
                    "    sub {}' {} [{}] by {variant};\n",
                    reach.matra,
                    half.name,
                    on.join(" ")
                ));
            }
        }
        let mut picked: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for base in &bases {
            let Some(land) = landing(font, base) else {
                continue;
            };
            let best = reach.best(land);
            if best != reach.matra {
                picked.entry(best).or_default().push(base.name.as_str());
            }
        }
        for (variant, on) in picked {
            rules.push_str(&format!(
                "    sub {}' [{}] by {variant};\n",
                reach.matra,
                on.join(" ")
            ));
        }
    }
    if rules.is_empty() {
        return String::new();
    }
    format!("feature pres {{\n{rules}}} pres;\n")
}

/// One glyph of a run that is being shaped. It holds:
///
/// - where its characters start in the text;
/// - the glyph;
/// - how many characters it stands for;
/// - the role that it plays in a cluster.
#[derive(Debug, Clone, Copy)]
struct Item<'a> {
    start: usize,
    name: Option<&'a str>,
    len: usize,
    class: Class,
}

/// What the layout needs from a font to shape its Indic clusters. It is read
/// off the font once.
pub(crate) struct ClusterRules<'a> {
    font: &'a Font,
    substitutions: Vec<Substitution<'a>>,
    reaches: Vec<Reach<'a>>,
    bases: std::collections::BTreeSet<&'a str>,
}

impl<'a> ClusterRules<'a> {
    pub(crate) fn of(font: &'a Font) -> Self {
        ClusterRules {
            font,
            substitutions: substitutions(font),
            reaches: reaches(font),
            bases: bases(font).into_iter().map(|g| g.name.as_str()).collect(),
        }
    }

    /// Whether the line holds any Indic letter at all.
    fn writes_clusters(letters: &[(char, Option<&'a str>)]) -> bool {
        letters
            .iter()
            .any(|(c, _)| IndicScript::of_char(*c).is_some())
    }

    /// The run `spans` as a text engine draws it, with each cluster's lookups
    /// applied and its glyphs reordered. Each span, in text order, holds a
    /// start in `letters`, a glyph, and how many characters it stands for.
    pub(crate) fn shape(
        &self,
        letters: &[(char, Option<&'a str>)],
        spans: Vec<(usize, Option<&'a str>, usize)>,
    ) -> Vec<(usize, Option<&'a str>, usize)> {
        if !Self::writes_clusters(letters) {
            return spans;
        }
        let items: Vec<Item<'a>> = spans
            .into_iter()
            .map(|(start, name, len)| Item {
                start,
                name,
                len,
                class: if len == 1 {
                    class_of(letters[start].0)
                } else {
                    Class::Other
                },
            })
            .collect();
        let mut out = Vec::with_capacity(items.len());
        let mut i = 0;
        while i < items.len() {
            let end = cluster_end(&items, i);
            out.extend(self.cluster(items[i..end].to_vec()));
            i = end;
        }
        out.into_iter()
            .map(|it| (it.start, it.name, it.len))
            .collect()
    }

    /// Replace the run at `at` that spells a line of `feature` with that
    /// line's glyph. The run ends by `until`, exclusive. Returns how many
    /// glyphs the run lost, or `None` when no line spells the run.
    fn substitute_at(
        &self,
        items: &mut Vec<Item<'a>>,
        feature: &str,
        at: usize,
        until: usize,
    ) -> Option<usize> {
        let until = until.min(items.len());
        for s in self.substitutions.iter().filter(|s| s.feature == feature) {
            let n = s.from.len();
            if at + n > until {
                continue;
            }
            let spelled = items[at..at + n]
                .iter()
                .zip(&s.from)
                .all(|(item, want)| item.name == Some(*want));
            if !spelled {
                continue;
            }
            let start = items[at..at + n]
                .iter()
                .map(|it| it.start)
                .min()
                .unwrap_or(0);
            let len = items[at..at + n].iter().map(|it| it.len).sum();
            let class = match feature {
                "nukt" | "akhn" => Class::Consonant,
                _ => Class::Other,
            };
            items.splice(
                at..at + n,
                [Item {
                    start,
                    name: Some(s.to),
                    len,
                    class,
                }],
            );
            return Some(n - 1);
        }
        None
    }

    /// Apply the lines of `feature` left to right over `from..until`;
    /// returns how many glyphs the run lost.
    fn substitute(
        &self,
        items: &mut Vec<Item<'a>>,
        feature: &str,
        from: usize,
        until: usize,
    ) -> usize {
        let mut lost = 0;
        let mut until = until;
        let mut at = from;
        while at < until.min(items.len()) {
            if let Some(n) = self.substitute_at(items, feature, at, until) {
                lost += n;
                until -= n;
            }
            at += 1;
        }
        lost
    }

    /// Whether `name` has a form after the base (below, above, after, or
    /// moved before it). When a virama stands before such a consonant, the
    /// consonant is not the cluster's base.
    fn has_post_base_form(&self, name: Option<&str>) -> bool {
        let Some(name) = name else {
            return false;
        };
        self.substitutions.iter().any(|s| {
            matches!(s.feature, "pref" | "blwf" | "abvf" | "pstf") && s.from.contains(&name)
        })
    }

    /// One cluster, in text order, as the engine draws it.
    fn cluster(&self, mut items: Vec<Item<'a>>) -> Vec<Item<'a>> {
        if !items.iter().any(|it| it.class == Class::Consonant) {
            return items;
        }
        let all = items.len();
        self.substitute(&mut items, "nukt", 0, all);
        // The ra and virama that head a cluster with another consonant in
        // it become the reph, drawn after the base.
        let mut reph = None;
        if items.len() >= 3
            && items[0].class == Class::Consonant
            && items[1].class == Class::Virama
            && items[2..].iter().any(|it| it.class == Class::Consonant)
        {
            let mut head = items[..2].to_vec();
            if self.substitute_at(&mut head, "rphf", 0, 2).is_some() {
                reph = head.first().copied();
                items.drain(..2);
            }
        }
        let all = items.len();
        self.substitute(&mut items, "akhn", 0, all);
        // The base is the last consonant. The exception is a consonant that
        // has a virama before it and a form after the base: it takes that form
        // instead.
        let consonants: Vec<usize> = (0..items.len())
            .filter(|&j| items[j].class == Class::Consonant)
            .collect();
        let mut base = consonants.last().copied().unwrap_or(0);
        for &j in consonants.iter().rev() {
            base = j;
            let after_virama = j > 0 && items[j - 1].class == Class::Virama;
            let first = consonants.first() == Some(&j);
            if first || !(after_virama && self.has_post_base_form(items[j].name)) {
                break;
            }
        }
        for feature in ["pref", "blwf", "abvf", "pstf"] {
            let all = items.len();
            self.substitute(&mut items, feature, base + 1, all);
        }
        base -= self.substitute(&mut items, "half", 0, base);
        // A pre-base sign goes in front of the cluster, or just after the
        // last virama before the base that no form took up.
        if let Some(at) = items.iter().position(|it| it.class == Class::PreBaseMatra) {
            let sign = items.remove(at);
            if at < base {
                base -= 1;
            }
            let to = (0..base)
                .rev()
                .find(|&j| items[j].class == Class::Virama)
                .map_or(0, |j| j + 1);
            let then = items.get(to..=base).unwrap_or_default();
            let sign = Item {
                name: self.reached(sign.name, then),
                ..sign
            };
            items.insert(to, sign);
            base += 1;
        }
        // The reph goes after the base and its vowel signs, before the
        // anusvara, candrabindu or visarga that close the cluster.
        if let Some(reph) = reph {
            let mut to = items.len();
            while to > base + 1 && items[to - 1].class == Class::Modifier {
                to -= 1;
            }
            items.insert(to.min(items.len()), reph);
        }
        items
    }

    /// The drawing of the pre-base sign `sign` that reaches over `then` (the
    /// glyphs after it, up to its base) to the base's stem.
    fn reached(&self, sign: Option<&'a str>, then: &[Item<'a>]) -> Option<&'a str> {
        let name = sign?;
        let Some(reach) = self.reaches.iter().find(|r| r.matra == name) else {
            return sign;
        };
        let glyphs: Vec<&Glyph> = then
            .iter()
            .map(|it| it.name.and_then(|n| self.font.glyphs.get(n)))
            .collect::<Option<Vec<_>>>()
            .unwrap_or_default();
        let Some((base, before)) = glyphs.split_last() else {
            return sign;
        };
        // The rules in the compiled font match a half form and its base, or a
        // base alone. In any other context the sign stays as it is drawn.
        let is_half = |g: &Glyph| {
            g.reordering
                .as_ref()
                .is_some_and(|r| r.half_form == Some(HalfForm::Half))
        };
        let context_known = match before {
            [] => true,
            [half] => is_half(half),
            _ => false,
        };
        if !context_known || !self.bases.contains(base.name.as_str()) {
            return sign;
        }
        let Some(land) = landing(self.font, base) else {
            return sign;
        };
        let target = before.iter().map(|g| g.advance).sum::<f64>() + land;
        Some(reach.best(target))
    }
}

/// Where the cluster that starts at `i` ends: a consonant with its nukta,
/// each virama and consonant after it, and the vowel signs and modifiers
/// that close it; an independent vowel and its signs; or one glyph.
fn cluster_end(items: &[Item<'_>], i: usize) -> usize {
    let class = |j: usize| items.get(j).map(|it| it.class);
    let mut j = i + 1;
    match items[i].class {
        Class::Consonant => loop {
            if class(j) == Some(Class::Nukta) {
                j += 1;
            }
            if class(j) == Some(Class::Virama) {
                j += 1;
                if class(j) == Some(Class::Consonant) {
                    j += 1;
                    continue;
                }
            }
            break;
        },
        Class::Vowel => {
            if class(j) == Some(Class::Nukta) {
                j += 1;
            }
        }
        _ => return j,
    }
    while matches!(
        class(j),
        Some(Class::Matra | Class::PreBaseMatra | Class::Modifier | Class::Nukta)
    ) {
        j += 1;
    }
    j
}

// Why not the CLI or the UI: which letters carry a nukta and which vowel signs go before
// the base are facts of Unicode. The CLI tests reach them only through whole words.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_nukta_letter_names_its_consonant_and_nukta() {
        assert_eq!(nukta_parts('\u{0958}'), Some(('\u{0915}', '\u{093C}')));
        assert_eq!(nukta_parts('क'), None);
        assert!(is_pre_base_matra('ि'));
        assert!(!is_pre_base_matra('ी'));
    }
}
