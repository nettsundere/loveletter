//! The stop condition: one report that an agent reads once per iteration. Its
//! status line reads `done`, or it names the first thing in the way and the
//! command that removes it. The font's own target decides what counts as
//! done. The pieces of the report (lints, review, shaping proofs, coverage,
//! distance) already exist elsewhere.
//!
//! Shaping proofs need a built font, which this crate cannot make. This
//! module plans the proofs from the font's descriptors. A caller that can
//! build the font runs them, and this module then checks the results.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::distance::Distance;
use crate::han_evenness::HanEvenness;
use crate::lint::{Problem, check};
use crate::model::{Font, GlyphStatus, HalfForm, IndicScript, RemarkTolerance, Target};
use crate::review::{Finding, GlyphReview, Severity};
use crate::template;
use crate::{Error, ErrorCode, Result};

/// One line of text and the glyphs that its shaping must produce, taken from
/// a descriptor that the font carries.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Proof {
    pub script: String,
    pub text: String,
    pub expected: Vec<String>,
}

/// A proof after shaping: what came out, and what did not.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ProofResult {
    pub text: String,
    pub expected: Vec<String>,
    pub shaped: Vec<String>,
    pub missing: Vec<String>,
    pub pass: bool,
}

/// Every proof of one script, and whether they all passed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ScriptProofs {
    pub script: String,
    pub proofs: usize,
    pub passed: usize,
    pub pass: bool,
    pub failed: Vec<ProofResult>,
}

/// The glyphs that the font has, against the glyphs that the script's
/// template names.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Coverage {
    pub script: String,
    pub template: String,
    pub present: usize,
    pub named: usize,
    pub complete: bool,
    /// The first few glyphs of the template that the font lacks.
    pub missing: Vec<String>,
    /// Of the glyphs present, how many are still the template's
    /// placeholders: named, but not yet drawn or accepted.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub placeholders: usize,
    /// Some scripts need marks in their text that the template does not name
    /// (Han: ，。、；：？！“”《》（）). This lists the ones that the font does
    /// not draw yet. A font without them cannot set one sentence, so the
    /// script is not complete.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub punctuation_missing: Vec<char>,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

/// The full-width punctuation that Chinese text is set with. A Han font needs
/// these marks, beyond its ideographs, before it can set a sentence.
pub const HAN_PUNCTUATION: [char; 13] = [
    '，', '。', '、', '；', '：', '？', '！', '“', '”', '《', '》', '（', '）',
];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CheckSummary {
    pub problems: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first: Option<Problem>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ReviewSummary {
    pub high: usize,
    pub medium: usize,
    pub low: usize,
    pub tolerated: RemarkTolerance,
    /// Remarks that the target does not tolerate.
    pub blocking: usize,
}

/// One letter of the specimen word that stands out from the rest.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RhythmOutlier {
    pub glyph: String,
    #[serde(rename = "char")]
    pub ch: char,
    /// Which kind of evenness the letter breaks: `gap` (the white after it),
    /// `ink` (its colour) or `counter` (its enclosed white).
    pub part: String,
    pub value: f64,
    pub mean: f64,
}

/// What a reader sees in a rendered specimen word, as `font rhythm` reports
/// it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RhythmSummary {
    pub text: String,
    /// The overall evenness, from 0 to 1: the average of colour, spacing and
    /// counters.
    pub rhythm: f64,
    pub colour: f64,
    pub spacing: f64,
    pub counters: f64,
    /// The letter furthest from the mean of the least even part.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outlier: Option<RhythmOutlier>,
}

/// The first thing that keeps the font from being done, and the command that
/// fixes it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Blocker {
    pub what: String,
    pub fix: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Score {
    pub done: bool,
    /// `Done`, or `Not done: <what>. Next: <command>`. The status line.
    pub line: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocker: Option<Blocker>,
    pub check: CheckSummary,
    pub review: ReviewSummary,
    pub shaping: Vec<ScriptProofs>,
    pub coverage: Vec<Coverage>,
    /// The specimen word as a reader sees it. `None` when the font has too few
    /// of its letters to set the word.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rhythm: Option<RhythmSummary>,
    /// How even the Han set looks: its faces and colour, against the range
    /// that the brief sets. `None` for a font without a set of ideographs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evenness: Option<HanEvenness>,
    /// How much of everyday Han text the font can set. It counts the 500, 1000
    /// and 2500 most frequent characters and the levels of 通用规范汉字表
    /// (`font coverage` lists the missing ones). `None` for a font that
    /// neither targets Han nor draws an ideograph.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frequency: Option<crate::han_frequency::HanFrequency>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub distance: Option<Distance>,
    /// The target that the verdict was checked against.
    pub target: Target,
}

/// The word that a specimen is set in, as much of it as the font has.
pub const SPECIMEN_WORD: &str = "hamburgefonstiv";

/// The specimen word in the letters that the font carries. `None` when fewer
/// than three of them are drawn.
pub fn specimen_text(font: &Font) -> Option<String> {
    let text: String = SPECIMEN_WORD
        .chars()
        .filter(|c| {
            font.ordered_glyphs()
                .any(|g| g.unicodes.contains(c) && drawn(g))
        })
        .collect();
    (text.chars().count() >= 3).then_some(text)
}

/// The line that a status bar shows.
pub fn line(blocker: Option<&Blocker>) -> String {
    match blocker {
        None => "Done".into(),
        Some(b) => format!("Not done: {}. Next: {}", b.what, b.fix),
    }
}

/// Every script that [`script_of_char`] names.
pub const SCRIPTS: [&str; 21] = [
    "latin",
    "greek",
    "cyrillic",
    "armenian",
    "hebrew",
    "georgian",
    "arabic",
    "devanagari",
    "bengali",
    "gurmukhi",
    "gujarati",
    "tamil",
    "telugu",
    "kannada",
    "malayalam",
    "thai",
    "lao",
    "kana",
    "hangul",
    "han",
    "emoji",
];

/// The script a character is written in, by Unicode block, in the template
/// vocabulary; `None` for punctuation and symbols every script shares.
pub fn script_of_char(c: char) -> Option<&'static str> {
    match u32::from(c) {
        // Basic and extended Latin, the phonetic letters and the Latin
        // ligatures (ﬁ ﬂ).
        0x41..=0x5A
        | 0x61..=0x7A
        | 0xC0..=0x24F
        | 0x250..=0x2AF
        | 0x1E00..=0x1EFF
        | 0x2C60..=0x2C7F
        | 0xA720..=0xA7FF
        | 0xAB30..=0xAB6F
        | 0xFB00..=0xFB06 => Some("latin"),
        0x370..=0x3FF | 0x1F00..=0x1FFF => Some("greek"),
        0x400..=0x52F | 0x1C80..=0x1C8F | 0x2DE0..=0x2DFF | 0xA640..=0xA69F => Some("cyrillic"),
        0x530..=0x58F | 0xFB13..=0xFB17 => Some("armenian"),
        0x590..=0x5FF | 0xFB1D..=0xFB4F => Some("hebrew"),
        0x10A0..=0x10FF | 0x1C90..=0x1CBF | 0x2D00..=0x2D2F => Some("georgian"),
        0x600..=0x6FF | 0x750..=0x77F => Some("arabic"),
        // The Indic blocks, each in its own script's vocabulary.
        0x900..=0x97F => Some("devanagari"),
        0x980..=0x9FF => Some("bengali"),
        0xA00..=0xA7F => Some("gurmukhi"),
        0xA80..=0xAFF => Some("gujarati"),
        0xB80..=0xBFF => Some("tamil"),
        0xC00..=0xC7F => Some("telugu"),
        0xC80..=0xCFF => Some("kannada"),
        0xD00..=0xD7F => Some("malayalam"),
        0xE00..=0xE7F => Some("thai"),
        0xE80..=0xEFF => Some("lao"),
        // Hiragana and katakana, the phonetic extensions and the half-width
        // forms: the kana of Japanese, with their voicing marks.
        0x3041..=0x30FF | 0x31F0..=0x31FF | 0xFF66..=0xFF9F => Some("kana"),
        // Hangul: the syllables, the conjoining and compatibility jamo and
        // their extensions, and the half-width jamo.
        0x1100..=0x11FF | 0x3131..=0x318E | 0xA960..=0xA97F | 0xAC00..=0xD7FF | 0xFFA0..=0xFFDC => {
            Some("hangul")
        }
        // The ideographs, their extensions and compatibility forms, and the
        // radicals they are built from.
        0x2E80..=0x2FDF
        | 0x3400..=0x4DBF
        | 0x4E00..=0x9FFF
        | 0xF900..=0xFAFF
        | 0x20000..=0x3FFFD => Some("han"),
        0x1F300..=0x1FAFF | 0x2600..=0x27BF => Some("emoji"),
        // A script that the ConScript registry places in the Private Use Area
        // (Tengwar). Any other Private Use code point is a symbol.
        _ => crate::private_use_scripts::private_use_char(c).map(|p| p.script),
    }
}

/// The target that the font is checked against. This is the font's own
/// target, or the plain one when the brief does not set one. The plain target
/// has no reference, tolerates low remarks, and covers the script that the
/// font was seeded with.
pub fn effective_target(font: &Font) -> Target {
    font.target.clone().unwrap_or_else(|| Target {
        scripts: template::script_of_template(&font.template)
            .map(|s| vec![s])
            .unwrap_or_default(),
        ..Target::default()
    })
}

fn first_char(font: &Font, name: &str) -> Option<char> {
    font.glyphs.get(name)?.unicodes.first().copied()
}

/// The proofs that the font's own descriptors promise:
///
/// - each ligature from its parts;
/// - each joining form from a run of its letter;
/// - each reordering form from the cluster that it is written with.
pub fn proofs(font: &Font) -> Vec<Proof> {
    let mut out = Vec::new();
    for g in font.ordered_glyphs() {
        // A ligature: its parts, typed in order, come out as the one glyph.
        if !g.ligature_of.is_empty() {
            // A part that is a joining form (lam-alef is `lam.init alef.fina`)
            // is typed as its letter. When the form is entered from the right
            // (`lam.medi`), the proof types a letter that joins into it first:
            // here another lam.
            let typed = |p: &str| {
                first_char(font, p).or_else(|| {
                    font.glyphs
                        .get(p)
                        .filter(|form| form.shaping.is_some())
                        .and(crate::model::joining_base(p))
                        .and_then(|base| first_char(font, base))
                })
            };
            let entered = g
                .ligature_of
                .first()
                .and_then(|p| font.glyphs.get(p))
                .and_then(|form| form.shaping)
                .is_some_and(|s| s.join_right);
            let text: Option<String> = g
                .ligature_of
                .first()
                .filter(|_| entered)
                .map(|p| typed(p))
                .into_iter()
                .chain(g.ligature_of.iter().map(|p| typed(p)))
                .collect();
            if let Some(text) = text
                && let Some(script) = text.chars().find_map(script_of_char)
            {
                out.push(Proof {
                    script: script.into(),
                    text,
                    expected: vec![g.name.clone()],
                });
            }
        }
        // A joining form: a run of its letter fills every position that the
        // letter's forms cover. A letter that has only a final form is proved
        // after a letter that joins forward.
        if let (Some(shaping), Some(base)) = (g.shaping, crate::model::joining_base(&g.name))
            && let Some(letter) = first_char(font, base)
            && let Some(script) = script_of_char(letter)
        {
            let text = match shaping.feature() {
                "init" | "medi" => letter.to_string().repeat(4),
                "fina" => {
                    let forward = font.ordered_glyphs().find(|other| {
                        other.shaping.is_some_and(|s| s.join_left)
                            && crate::model::joining_base(&other.name)
                                .and_then(|b| first_char(font, b))
                                .is_some()
                    });
                    match forward
                        .and_then(|o| crate::model::joining_base(&o.name))
                        .and_then(|b| first_char(font, b))
                    {
                        Some(before) => format!("{before}{letter}"),
                        None => continue,
                    }
                }
                _ => continue,
            };
            out.push(Proof {
                script: script.into(),
                text,
                expected: vec![g.name.clone()],
            });
        }
        // A reordering form: the cluster that it is written with, joined by
        // the script's own virama.
        if let Some(reordering) = &g.reordering
            && let Some(script) = font.reordering_script(&g.name, reordering)
            && let Some(virama) = font.virama(script)
            && let Some(virama_char) = first_char(font, virama)
        {
            let script_name = match script {
                IndicScript::Devanagari => "devanagari",
                IndicScript::Bengali => "bengali",
                IndicScript::Gurmukhi => "gurmukhi",
                IndicScript::Gujarati => "gujarati",
                IndicScript::Tamil => "tamil",
                IndicScript::Telugu => "telugu",
                IndicScript::Kannada => "kannada",
                IndicScript::Malayalam => "malayalam",
            };
            let text = if !reordering.conjunct_of.is_empty() {
                let parts: Option<Vec<char>> = reordering
                    .conjunct_of
                    .iter()
                    .map(|p| first_char(font, p))
                    .collect();
                match parts {
                    Some(parts) => {
                        let mut s = String::new();
                        for (i, c) in parts.iter().enumerate() {
                            if i > 0 {
                                s.push(virama_char);
                            }
                            s.push(*c);
                        }
                        s
                    }
                    None => continue,
                }
            } else {
                let Some(letter) =
                    crate::model::joining_base(&g.name).and_then(|b| first_char(font, b))
                else {
                    continue;
                };
                // Another consonant of the script to be the base of the cluster.
                let other = font
                    .ordered_glyphs()
                    .filter(|o| o.reordering.is_none() && o.ligature_of.is_empty())
                    .flat_map(|o| o.unicodes.iter().copied())
                    .find(|c| {
                        *c != letter
                            && *c != virama_char
                            && IndicScript::of_char(*c) == Some(script)
                            && c.is_alphabetic()
                    });
                let Some(other) = other else { continue };
                match reordering.half_form {
                    Some(HalfForm::Pre) => format!("{other}{virama_char}{letter}"),
                    _ => format!("{letter}{virama_char}{other}"),
                }
            };
            out.push(Proof {
                script: script_name.into(),
                text,
                expected: vec![g.name.clone()],
            });
        }
    }
    out
}

/// Check the shaped output of every proof, grouped by script.
pub fn judge(proofs: &[Proof], shaped: &[Vec<String>]) -> Vec<ScriptProofs> {
    let mut scripts: Vec<ScriptProofs> = Vec::new();
    for (proof, names) in proofs.iter().zip(shaped) {
        let missing: Vec<String> = proof
            .expected
            .iter()
            .filter(|e| !names.contains(e))
            .cloned()
            .collect();
        let pass = missing.is_empty();
        let entry = match scripts.iter_mut().find(|s| s.script == proof.script) {
            Some(e) => e,
            None => {
                scripts.push(ScriptProofs {
                    script: proof.script.clone(),
                    proofs: 0,
                    passed: 0,
                    pass: true,
                    failed: Vec::new(),
                });
                scripts
                    .last_mut()
                    .unwrap_or_else(|| unreachable!("just pushed"))
            }
        };
        entry.proofs += 1;
        if pass {
            entry.passed += 1;
        } else {
            entry.pass = false;
            entry.failed.push(ProofResult {
                text: proof.text.clone(),
                expected: proof.expected.clone(),
                shaped: names.clone(),
                missing,
                pass,
            });
        }
    }
    scripts
}

pub(crate) fn drawn(g: &crate::model::Glyph) -> bool {
    // A space (the Latin one, the ideographic U+3000) counts as drawn when it
    // is empty.
    g.name == "space"
        || (!g.unicodes.is_empty() && g.unicodes.iter().all(|c| c.is_whitespace()))
        || !g.outline.is_empty()
        || !g.strokes.is_empty()
        || !g.layers.is_empty()
        || !g.components.is_empty()
}

/// How much of each script the font has, against what its template names.
pub fn coverage(font: &Font, scripts: &[String]) -> Result<Vec<Coverage>> {
    scripts
        .iter()
        .map(|script| {
            let name = template::template_for_script(script).ok_or_else(|| {
                Error::new(
                    ErrorCode::Validation,
                    format!("no template covers the script `{script}`"),
                )
                .with_hint(format!("Use one of: {}.", template::scripts().join(", ")))
            })?;
            let t = template::builtin(name)?;
            // A template glyph counts as present when the font draws it. It
            // also counts when the font draws every character of the glyph
            // under another name. A Han font that got Latin first holds “ ” … —
            // in the Latin glyphs, and adding cjk-basic leaves out its own
            // copies on purpose.
            let drawn_chars: std::collections::HashSet<char> = font
                .ordered_glyphs()
                .filter(|g| drawn(g))
                .flat_map(|g| g.unicodes.iter().copied())
                .collect();
            let missing: Vec<String> = t
                .glyphs
                .iter()
                .filter(|tg| !font.glyphs.get(&tg.name).is_some_and(drawn))
                .filter(|tg| {
                    tg.unicodes.is_empty() || !tg.unicodes.iter().all(|c| drawn_chars.contains(c))
                })
                .map(|tg| tg.name.clone())
                .collect();
            let named = t.glyphs.len();
            let present = named - missing.len();
            let placeholders = t
                .glyphs
                .iter()
                .filter_map(|tg| font.glyphs.get(&tg.name))
                .filter(|g| g.status == GlyphStatus::Placeholder)
                .count();
            // Han text is made of ideographs and the full-width marks between
            // them, but the template names only the ideographs.
            let punctuation_missing: Vec<char> = if script == "han" {
                HAN_PUNCTUATION
                    .into_iter()
                    .filter(|c| {
                        !font
                            .ordered_glyphs()
                            .any(|g| g.unicodes.contains(c) && drawn(g))
                    })
                    .collect()
            } else {
                Vec::new()
            };
            Ok(Coverage {
                script: script.clone(),
                template: name.to_owned(),
                present,
                named,
                complete: missing.is_empty() && punctuation_missing.is_empty(),
                missing: missing.into_iter().take(5).collect(),
                placeholders,
                punctuation_missing,
            })
        })
        .collect()
}

/// Combine the pieces into the verdict.
///
/// - `reviews` is the review of the whole font (the caller may pass a
///   remembered one).
/// - `shaping` holds the checked proofs.
/// - `distance` is measured when the target (or the caller) names a
///   reference.
pub fn assemble(
    font: &Font,
    target: &Target,
    reviews: Vec<GlyphReview>,
    shaping: Vec<ScriptProofs>,
    rhythm: Option<RhythmSummary>,
    distance: Option<Distance>,
) -> Result<Score> {
    let problems = check(font);
    let count = |s: Severity| {
        reviews
            .iter()
            .flat_map(|r| &r.findings)
            .filter(|f| f.severity == s)
            .count()
    };
    let blocking: Vec<(&str, &Finding)> = reviews
        .iter()
        .flat_map(|r| r.findings.iter().map(move |f| (r.glyph.as_str(), f)))
        .filter(|(_, f)| target.review.blocks(f.severity))
        .collect();
    let coverage = coverage(font, &target.scripts)?;
    let evenness = HanEvenness::of(font)?;

    let mut blocker = None;
    if let Some(first) = problems.first() {
        blocker = Some(Blocker {
            what: format!(
                "check finds {} problem{} ({}: {})",
                problems.len(),
                if problems.len() == 1 { "" } else { "s" },
                first.glyph,
                first.message
            ),
            fix: first.fix.clone(),
        });
    } else if let Some((glyph, finding)) = blocking
        .iter()
        // A letter that nobody has accepted comes before any number measured
        // on it. So the placeholders are the first thing in the way. After
        // them comes the first remark on the worst glyph.
        .find(|(_, f)| f.code == "placeholder")
        .or_else(|| blocking.first())
    {
        let placeholders = font
            .glyphs
            .values()
            .filter(|g| g.status == GlyphStatus::Placeholder)
            .count();
        let fix = if finding.code == "placeholder" && placeholders > 1 {
            "glyph derive --all".to_owned()
        } else {
            finding.fix.clone()
        };
        blocker = Some(Blocker {
            what: format!(
                "review has {} remark{} above {} ({glyph}: {})",
                blocking.len(),
                if blocking.len() == 1 { "" } else { "s" },
                target.review.word(),
                finding.message
            ),
            fix,
        });
    } else if let Some(script) = shaping.iter().find(|s| !s.pass) {
        let failed = script
            .failed
            .first()
            .unwrap_or_else(|| unreachable!("a failed script has a failed proof"));
        let form = failed.missing.first().cloned().unwrap_or_default();
        blocker = Some(Blocker {
            what: format!(
                "{} shaping: `{}` does not produce {}",
                script.script,
                failed.text,
                failed.missing.join(", ")
            ),
            fix: format!(
                "glyph show {form} and check its descriptor (glyph set-shaping, glyph set-ligature, or glyph restore)"
            ),
        });
    } else if let Some(c) = coverage
        .iter()
        .find(|c| c.missing.is_empty() && !c.punctuation_missing.is_empty())
    {
        let first = c.punctuation_missing[0];
        let name = format!("uni{:04X}", u32::from(first));
        blocker = Some(Blocker {
            what: format!(
                "{} has {} of the {} characters the {} template names, but not the punctuation its text is set with: {} of {} marks missing ({})",
                c.script,
                c.present,
                c.named,
                c.template,
                c.punctuation_missing.len(),
                HAN_PUNCTUATION.len(),
                c.punctuation_missing
                    .iter()
                    .map(char::to_string)
                    .collect::<Vec<_>>()
                    .join(" ")
            ),
            fix: format!(
                "glyph new {name} --unicode U+{:04X} --advance {}, then glyph set-skeleton {name} (each mark full width, on the em)",
                u32::from(first),
                font.metrics.upm
            ),
        });
    } else if let Some(c) = coverage.iter().find(|c| !c.complete) {
        blocker = Some(Blocker {
            what: format!(
                "{} has {} of the {} glyphs the {} template names (missing {})",
                c.script,
                c.present,
                c.named,
                c.template,
                c.missing.join(", ")
            ),
            fix: format!("font add-template {}", c.template),
        });
    } else if let Some(e) = evenness.as_ref().filter(|e| e.colour_far_off()) {
        // The colour of the set spreads far past the limit for an even set.
        // The message names the darkest and the lightest cells, and one
        // command evens them out.
        blocker = Some(Blocker {
            what: format!(
                "the colour of the han set is uneven: spread {} against {} ({} sets {} of its cell in ink, {} only {})",
                e.colour_spread,
                e.colour_spread_limit,
                named(&e.darkest),
                e.darkest.value,
                named(&e.lightest),
                e.lightest.value
            ),
            fix: "font even".into(),
        });
    } else if let Some(e) = evenness.as_ref().filter(|e| e.face_far_off()) {
        blocker = Some(Blocker {
            what: format!(
                "the faces of the han set are uneven: spread {} against {} ({} covers {} of the em, {} only {})",
                e.face_spread,
                e.face_spread_limit,
                named(&e.largest),
                e.largest.value,
                named(&e.smallest),
                e.smallest.value
            ),
            fix: format!(
                "glyph review {} and {} (face_off says how far to scale each)",
                e.largest.glyph, e.smallest.glyph
            ),
        });
    } else if let (Some(least), Some(r)) = (target.rhythm, rhythm.as_ref())
        && r.rhythm < least
    {
        let (what, fix) = match &r.outlier {
            Some(o) => (
                format!(
                    "rhythm of `{}` is {} against a target of {least} ({} `{}` is {} where the mean is {})",
                    r.text,
                    r.rhythm,
                    match o.part.as_str() {
                        "gap" => "the gap after",
                        "ink" => "the colour of",
                        _ => "the counter of",
                    },
                    o.ch,
                    o.value,
                    o.mean
                ),
                match o.part.as_str() {
                    // A gap that is several times the mean comes from the
                    // advance, not from the pair.
                    "gap" if o.mean > 0.0 && o.value > o.mean * 3.0 => {
                        format!(
                            "glyph set-advance {} --advance <a smaller advance>",
                            o.glyph
                        )
                    }
                    "gap" => {
                        let next = r
                            .text
                            .chars()
                            .skip_while(|c| *c != o.ch)
                            .nth(1)
                            .map(|c| c.to_string())
                            .unwrap_or_default();
                        format!(
                            "kern auto --pairs \"{}{next}\" (or font space {})",
                            o.ch, o.glyph
                        )
                    }
                    "ink" => format!("glyph set-pen {} (or font set-style --pen)", o.glyph),
                    _ => format!("glyph set-skeleton {}", o.glyph),
                },
            ),
            None => (
                format!(
                    "rhythm of `{}` is {} against a target of {least}",
                    r.text, r.rhythm
                ),
                "font space, then kern auto".to_owned(),
            ),
        };
        blocker = Some(Blocker { what, fix });
    } else if let (Some(limit), Some(d)) = (target.distance, distance.as_ref())
        && d.total > limit
    {
        let largest = d.largest.first();
        blocker = Some(Blocker {
            what: format!(
                "distance to {} is {} against a target of {limit}{}",
                target.reference.as_deref().unwrap_or("the reference"),
                d.total,
                largest
                    .map(|l| format!(" (largest: {} at {})", l.quality, l.weighted))
                    .unwrap_or_default()
            ),
            fix: largest
                .map(|l| l.lever.clone())
                .unwrap_or_else(|| "font distance --against the reference".into()),
        });
    }

    Ok(Score {
        done: blocker.is_none(),
        line: line(blocker.as_ref()),
        blocker,
        check: CheckSummary {
            problems: problems.len(),
            first: problems.first().cloned(),
        },
        review: ReviewSummary {
            high: count(Severity::High),
            medium: count(Severity::Medium),
            low: count(Severity::Low),
            tolerated: target.review,
            blocking: blocking.len(),
        },
        shaping,
        coverage,
        rhythm,
        evenness,
        frequency: crate::han_frequency::applies(font, &target.scripts)
            .then(|| crate::han_frequency::HanFrequency::of(font, None, 0)),
        distance,
        target: target.clone(),
    })
}

/// An ideograph at one end of its set, named with its character.
fn named(e: &crate::han_evenness::Extreme) -> String {
    match e.ch {
        Some(c) => format!("`{c}` ({})", e.glyph),
        None => e.glyph.clone(),
    }
}

/// The score, as the last part of the agent's briefing.
pub fn prompt_section(score: &Score) -> String {
    let mut out = String::new();
    out.push_str("\n## Score\n\n");
    out.push_str(&format!("- Target: {}\n", describe_target(&score.target)));
    out.push_str(&format!("- Check: {} problems\n", score.check.problems));
    out.push_str(&format!(
        "- Review: {} high, {} medium, {} low ({} above {})\n",
        score.review.high,
        score.review.medium,
        score.review.low,
        score.review.blocking,
        score.review.tolerated.word()
    ));
    for s in &score.shaping {
        out.push_str(&format!(
            "- Shaping {}: {} of {} proofs pass\n",
            s.script, s.passed, s.proofs
        ));
    }
    for c in &score.coverage {
        out.push_str(&format!(
            "- Coverage {}: {} of {} glyphs",
            c.script, c.present, c.named
        ));
        if c.placeholders > 0 {
            out.push_str(&format!(
                " ({} still the template's placeholders)",
                c.placeholders
            ));
        }
        if c.script == "han" {
            out.push_str(&format!(
                "; punctuation {} of {}",
                HAN_PUNCTUATION.len() - c.punctuation_missing.len(),
                HAN_PUNCTUATION.len()
            ));
        }
        out.push('\n');
    }
    if let Some(r) = &score.rhythm {
        out.push_str(&format!(
            "- Rhythm of `{}`: {} (colour {}, spacing {}, counters {})\n",
            r.text, r.rhythm, r.colour, r.spacing, r.counters
        ));
    }
    if let Some(e) = &score.evenness {
        out.push_str(&format!("- {}\n", e.line()));
    }
    if let Some(f) = &score.frequency {
        out.push_str(&format!("- {}\n", f.line()));
    }
    if let Some(d) = &score.distance {
        out.push_str(&format!(
            "- Distance: {} over {} characters",
            d.total, d.characters
        ));
        if let Some(l) = d.largest.first() {
            out.push_str(&format!(
                " (largest: {} at {}: `{}`)",
                l.quality, l.weighted, l.lever
            ));
        }
        out.push('\n');
    }
    out.push_str(&format!("\n{}\n", score.line));
    out
}

/// The target in one line, for the briefing.
pub fn describe_target(target: &Target) -> String {
    let mut parts = Vec::new();
    match (target.distance, &target.reference) {
        (Some(d), Some(r)) => parts.push(format!("distance to {r} at most {d}")),
        (Some(d), None) => parts.push(format!("distance at most {d} (no reference named)")),
        (None, Some(r)) => parts.push(format!("reference {r} (no distance limit)")),
        (None, None) => {}
    }
    parts.push(format!(
        "review remarks above {} block",
        target.review.word()
    ));
    if let Some(r) = target.rhythm {
        parts.push(format!("rhythm at least {r}"));
    }
    if target.scripts.is_empty() {
        parts.push("no script required".into());
    } else {
        parts.push(format!("scripts {}", target.scripts.join(", ")));
    }
    parts.join("; ")
}
