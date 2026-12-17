//! Lay a line of text out in font units: which glyph each character maps to,
//! where that glyph is placed, and how far kerning moved it. The layout uses no
//! pixels, so an agent can reason about spacing from the numbers alone. The
//! render crate draws the result.
//!
//! This placement follows the text engine, so for the same font and text
//! `layout` reports what `shape` reports. In a joining script (Arabic and its
//! relatives), each letter takes its `init`/`medi`/`fina`/`isol` form from the
//! letters around it. A right-to-left line comes back in visual order. The
//! placement reads both facts off the glyphs' own `shaping` descriptors, which
//! are the same data that the compiler writes the feature code from. So the
//! two commands show one source of truth in two ways, and the test that
//! compares them keeps the two in agreement. A line that reads both ways (an
//! Arabic word in a Latin sentence, a Latin name in an Arabic one) is set run
//! by run, each run in its own direction, and the runs stand side by side in
//! the order that the bidirectional algorithm gives them (see
//! `reading_direction`).
//!
//! The two disagree in one case: a letter that carries some of its four forms
//! and not the rest. Whether a letter joins at all is a fact of the script, not
//! of the font. So the engine still joins a neighbour to a letter whose form
//! the font never drew. This placement can report only what the font's feature
//! code does.
//!
//! A mark is a glyph with a `_top` or `_bottom` anchor: the Thai and Lao vowels
//! and tone marks, and every combining accent. The layout places a mark on the
//! anchor of the glyph before it, not on the line. This is how the `mark` and
//! `mkmk` lookups place it, which the compiler writes from the same anchors. A
//! tone mark over an above vowel stacks on the vowel. A tone mark straight
//! after the consonant goes on the consonant. A mark takes no room of its own,
//! since the engine sets a mark's advance to zero. The layout kerns the pair on
//! either side of the mark as if the mark were not there. A mark with no glyph
//! to attach to stands alone on a carrier, which is as wide as the mark's own
//! advance, or half an em when it has none. So a specimen row of unattached
//! marks does not stack into one blob.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::cursive::{ENTRY, EXIT};
use crate::model::{Font, Glyph, LigatureKind, Shaping, joining_base};
use crate::reading_direction::{Direction, directional_runs, drawing_order, reads_right_to_left};

/// Prefixes UFO uses for kerning groups on the left and right side of a pair.
pub const KERN_GROUP_LEFT: &str = "public.kern1.";
pub const KERN_GROUP_RIGHT: &str = "public.kern2.";

/// One character placed on the line.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct LaidOutGlyph {
    /// The character this position stands for: the first one, for a ligature.
    #[serde(rename = "char")]
    pub ch: char,
    /// The glyph drawn here, or `None` when the font has none for the character.
    pub glyph: Option<String>,
    /// Left edge of the glyph's advance box (its origin), measured from the
    /// start of the line. A mark's origin is wherever its anchor meets the
    /// anchor that it attaches to.
    pub x: f64,
    /// Height of the glyph's origin above the baseline. It is zero for a glyph
    /// on the line. For a mark, it is the lift that puts its anchor on the
    /// anchor of its base.
    #[serde(default)]
    pub y: f64,
    /// The room that the glyph takes on the line. It is zero for a mark,
    /// whatever the mark's own advance is, because the engine sets it to zero.
    pub advance: f64,
    /// Kerning applied between the previous glyph and this one.
    pub kern: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Layout {
    pub text: String,
    pub glyphs: Vec<LaidOutGlyph>,
    /// Total advance of the line.
    pub width: f64,
    /// Characters the font has no glyph for, in order of first appearance.
    pub missing: Vec<char>,
}

/// The kerning between two glyphs, with kerning groups taken into account. A
/// pair of glyph names takes precedence over a glyph and a group. A glyph and a
/// group take precedence over two groups. Zero when no value is set.
pub fn kern_value(font: &Font, left: &str, right: &str) -> f64 {
    kern_entry(font, left, right).map_or(0.0, |(_, _, value)| value)
}

/// The entry of the kerning table that a text engine reads a pair's kern from,
/// as `(left side, right side, value)`. It is the pair's own entry, else the
/// glyph with the other's class, else the two classes (see [`kern_value`]).
/// `None` when none of them holds a value.
pub fn kern_entry<'a>(
    font: &'a Font,
    left: &'a str,
    right: &'a str,
) -> Option<(&'a str, &'a str, f64)> {
    let group_of = |prefix: &str, glyph: &str| {
        font.groups
            .iter()
            .find(|(name, members)| name.starts_with(prefix) && members.iter().any(|m| m == glyph))
            .map(|(name, _)| name.as_str())
    };
    // A variant kerns as the glyph that it varies.
    let left = crate::natural_variation::unvaried(font, left);
    let right = crate::natural_variation::unvaried(font, right);
    // An alternate kerns as the glyph that it stands in for, unless it has
    // kerning of its own on that side.
    let left = crate::alternates::kerns_as(font, left, true);
    let right = crate::alternates::kerns_as(font, right, false);
    let left_group = group_of(KERN_GROUP_LEFT, left);
    let right_group = group_of(KERN_GROUP_RIGHT, right);
    let lookup = |l: &'a str, r: &'a str| {
        font.kerning
            .get(l)
            .and_then(|m| m.get(r))
            .map(|value| (l, r, *value))
    };
    lookup(left, right)
        .or_else(|| right_group.and_then(|rg| lookup(left, rg)))
        .or_else(|| left_group.and_then(|lg| lookup(lg, right)))
        .or_else(|| match (left_group, right_group) {
            (Some(lg), Some(rg)) => lookup(lg, rg),
            _ => None,
        })
}

/// The sides on which each letter joins, read from its own forms. A letter
/// joins on a side when any one of its forms declares that join. `beh` carries
/// `beh.init`, `beh.medi` and `beh.fina`, so it joins both ways. `alef` carries
/// only `alef.fina`, so it joins the letter before it and not the one after.
/// That is why a run that starts with an alef joins nowhere.
fn joining_classes(font: &Font) -> BTreeMap<&str, Shaping> {
    let mut classes: BTreeMap<&str, Shaping> = BTreeMap::new();
    for g in font.ordered_glyphs() {
        let (Some(shaping), Some(base)) = (g.shaping, joining_base(&g.name)) else {
            continue;
        };
        // A form whose letter the font does not carry never reaches the
        // feature code, so it declares no join here either.
        if !font.glyphs.contains_key(base) {
            continue;
        }
        let class = classes.entry(base).or_default();
        class.join_left |= shaping.join_left;
        class.join_right |= shaping.join_right;
    }
    classes
}

/// The glyph that a character takes in the run around it: the letter itself
/// when it does not join, else the form that its neighbours require. A join
/// runs between two letters only when both sides of the pair carry it. So a
/// letter that does not join (a space, a Latin letter, an alef with nothing
/// before it) breaks the run, as it does in the shaping state machine.
///
/// A name that carries a dot is a form already. A character that does not read
/// right to left is not a letter of a joining script. Both take the glyph as
/// it stands.
fn joined_form<'a>(
    font: &'a Font,
    classes: &BTreeMap<&str, Shaping>,
    letters: &[(char, Option<&'a str>)],
    index: usize,
) -> Option<&'a str> {
    let (ch, name) = letters[index];
    let name = name?;
    if name.contains('.') || !reads_right_to_left(ch) {
        return Some(name);
    }
    // A letter with no forms does not join, and is drawn as it is: a Hebrew
    // letter, a mark, or an Arabic letter that the font drew in one shape only.
    let Some(class) = classes.get(name) else {
        return Some(name);
    };
    let class_at = |i: usize| -> Option<Shaping> {
        let (other_ch, other_name) = *letters.get(i)?;
        if !reads_right_to_left(other_ch) {
            return None;
        }
        classes.get(other_name?).copied()
    };
    // A mark is transparent: the engine looks past it to the letter on the
    // other side (see `joining_script`).
    let transparent = |i: &usize| {
        let (ch, name) = letters[*i];
        crate::joining_script::is_transparent(font, ch, name)
    };
    let next = (index + 1..letters.len()).find(|i| !transparent(i));
    let previous = (0..index).rev().find(|i| !transparent(i));
    let joins_next = class.join_left && next.and_then(class_at).is_some_and(|n| n.join_right);
    let joins_previous =
        class.join_right && previous.and_then(class_at).is_some_and(|p| p.join_left);
    let form = Shaping {
        join_left: joins_next,
        join_right: joins_previous,
    };
    let wanted = format!("{name}.{}", form.feature());
    // Only a glyph that declares itself that form counts. A glyph that merely
    // carries the name is not in the feature code, so the engine draws the letter.
    Some(
        font.glyphs
            .get(&wanted)
            .filter(|g| g.shaping == Some(form))
            .map_or(name, |g| g.name.as_str()),
    )
}

/// Which glyph each character takes: the first glyph in display order that
/// carries the code point owns it.
pub(crate) fn glyphs_by_char(font: &Font) -> BTreeMap<char, &str> {
    let mut by_char: BTreeMap<char, &str> = BTreeMap::new();
    for g in font.ordered_glyphs() {
        for u in &g.unicodes {
            by_char.entry(*u).or_insert(g.name.as_str());
        }
    }
    by_char
}

/// A ligature as it applies to text: the glyphs that it replaces, its own
/// glyph, and its kind. The kind sets where the ligature applies:
/// - an emoticon only at the start of a token;
/// - a whole-word ligature only where the word stands alone;
/// - a `calt` or `liga` ligature everywhere.
pub(crate) type LigatureRule<'a> = (&'a [String], &'a str, LigatureKind);

/// The font's ligatures in the order that the generated features apply them:
/// whole-word ones first (their `calt` lookup comes before every plain one),
/// then longest first.
pub(crate) fn ligatures_in_order(font: &Font) -> Vec<LigatureRule<'_>> {
    let mut ligatures: Vec<LigatureRule<'_>> = font
        .ordered_glyphs()
        .filter(|g| g.ligature_of.len() >= 2)
        // Coding ligatures keep one glyph per cell: `code_ligatures` sets them.
        .filter(|g| g.ligature_kind != LigatureKind::Code)
        // So does a ligature of a word in a monospace font.
        .filter(|g| !crate::code_ligatures::is_word_on_grid(font, g))
        .map(|g| {
            (
                g.ligature_of.as_slice(),
                g.name.as_str(),
                g.effective_ligature_kind(),
            )
        })
        .collect();
    ligatures.sort_by_key(|(of, _, kind)| {
        (
            *kind != LigatureKind::WholeWord,
            std::cmp::Reverse(of.len()),
        )
    });
    ligatures
}

/// The ligature, if any, that the run of glyphs `named` spells from position
/// `i` on: its glyph and how many glyphs it replaces. A whole-word ligature
/// counts only where no letter touches the run on either side. An emoticon
/// counts only where no word character precedes its first glyph (`letters` are
/// the characters that the glyphs stand for). A `calt` or `liga` ligature
/// counts everywhere.
pub(crate) fn ligature_at<'a>(
    ligatures: &[LigatureRule<'a>],
    named: &[Option<&str>],
    letters: &[(char, Option<&str>)],
    i: usize,
) -> Option<(&'a str, usize)> {
    ligatures
        .iter()
        .find(|(of, _, kind)| {
            let spelled = named.get(i..i + of.len()).is_some_and(|run| {
                run.iter()
                    .zip(of.iter())
                    .all(|(n, c)| *n == Some(c.as_str()))
            });
            let before = || {
                i.checked_sub(1)
                    .and_then(|j| letters.get(j))
                    .is_some_and(|(c, _)| LigatureKind::is_word_char(*c))
            };
            let after = || {
                letters
                    .get(i + of.len())
                    .is_some_and(|(c, _)| LigatureKind::is_word_char(*c))
            };
            let applies = match kind {
                // An emoticon (`:)`) starts a token. Whatever follows it, no
                // word character may precede it, so `34:)` keeps its digits.
                LigatureKind::Emoticon => !before(),
                // A whole-word ligature stands alone on both sides.
                LigatureKind::WholeWord => !before() && !after(),
                // `liga` and `calt` ligatures (the arrows) apply everywhere,
                // and so does `code`, which never reaches this list.
                _ => true,
            };
            spelled && applies
        })
        .map(|(of, lig, _)| (*lig, of.len()))
}

/// Place each character of `text` on one line. The first glyph in display
/// order that carries a code point owns it. Characters without a glyph use
/// `.notdef` when the font has one, else an empty half-em box.
///
/// The line is one run. The first character whose script has a direction sets
/// the direction of the run, which is how a shaping engine splits a buffer
/// into runs. A right-to-left line takes its joining forms and comes back as it
/// is drawn, leftmost first.
pub fn layout_text(font: &Font, text: &str) -> Layout {
    Typesetter::of(font).layout(text)
}

/// [`layout_text`] with the alternates of `features` switched on (`ss01`,
/// `swsh`, `init`, `smcp`, `frac`…), as a text engine sets the compiled
/// font with those features on. Each feature applies before the ligatures, in
/// the order that the compiled lookups use. `init` and `fina` apply only at the
/// start and the end of a word.
pub fn layout_text_with(
    font: &Font,
    text: &str,
    features: &[crate::model::AlternateFeature],
) -> Layout {
    Typesetter::with_features(font, features, None).layout(text)
}

/// [`layout_text_with`] for text in `language` (an OpenType language tag,
/// `BGR`, `SRB`, `TRK`): its own forms (`locl`) apply as well.
pub fn layout_text_in(
    font: &Font,
    text: &str,
    features: &[crate::model::AlternateFeature],
    language: Option<&str>,
) -> Layout {
    Typesetter::with_features(font, features, language).layout(text)
}

/// Two glyphs, given by name, side by side with `kern` between them. This is
/// what a trial of a kerning pair draws (`kern try`, the apps' Set Kern Pair
/// preview), the same on every surface. No ligature, join or alternate applies:
/// the pair is shown as it stands in the kerning table. A glyph that the font
/// lacks counts as a missing character, as [`layout_text`] marks one.
pub fn layout_pair(font: &Font, left: &str, right: &str, kern: f64) -> Layout {
    let spelled = |name: &str| -> char {
        font.glyphs
            .get(name)
            .and_then(|g| g.unicodes.first().copied())
            .unwrap_or('\u{fffd}')
    };
    let mut glyphs = Vec::new();
    let mut missing = Vec::new();
    let mut x = 0.0;
    for (i, name) in [left, right].into_iter().enumerate() {
        let ch = spelled(name);
        let kern = if i == 0 { 0.0 } else { kern };
        x += kern;
        match font.glyphs.get(name) {
            Some(glyph) => {
                glyphs.push(LaidOutGlyph {
                    ch,
                    glyph: Some(glyph.name.clone()),
                    x,
                    y: 0.0,
                    advance: glyph.advance,
                    kern,
                });
                x += glyph.advance;
            }
            None => {
                missing.push(ch);
                let advance = f64::from(font.metrics.upm) / 2.0;
                glyphs.push(LaidOutGlyph {
                    ch,
                    glyph: None,
                    x,
                    y: 0.0,
                    advance,
                    kern,
                });
                x += advance;
            }
        }
    }
    Layout {
        text: format!("{}{}", spelled(left), spelled(right)),
        glyphs,
        width: x,
        missing,
    }
}

/// The two parts that a two-part Indic vowel sign canonically decomposes
/// into: Bengali ো is ে and া. A sign that is not two-part has none.
fn two_part_vowel(c: char) -> Option<(char, char)> {
    let (a, b) = match u32::from(c) {
        // Bengali
        0x09CB => (0x09C7, 0x09BE),
        0x09CC => (0x09C7, 0x09D7),
        // Tamil
        0x0BCA => (0x0BC6, 0x0BBE),
        0x0BCB => (0x0BC7, 0x0BBE),
        0x0BCC => (0x0BC6, 0x0BD7),
        // Telugu
        0x0C48 => (0x0C46, 0x0C56),
        // Kannada
        0x0CC0 => (0x0CBF, 0x0CD5),
        0x0CC7 => (0x0CC6, 0x0CD5),
        0x0CC8 => (0x0CC6, 0x0CD6),
        0x0CCA => (0x0CC6, 0x0CC2),
        0x0CCB => (0x0CCA, 0x0CD5),
        // Malayalam
        0x0D4A => (0x0D46, 0x0D3E),
        0x0D4B => (0x0D47, 0x0D3E),
        0x0D4C => (0x0D46, 0x0D57),
        _ => return None,
    };
    Some((char::from_u32(a)?, char::from_u32(b)?))
}

/// The characters that a text engine may look for in the place of `c`: the
/// parts of a two-part vowel sign, of Thai ำ and Lao ຳ, and the letter and
/// the nukta of an Indic letter with a dot (ড় is ড and ়). Core Text splits
/// them even when the font lacks a part, and then draws an empty box for it.
/// So a cut of a font keeps these parts beside `c`. A character that no
/// engine splits has none.
pub fn parts_engines_look_for(c: char) -> Vec<char> {
    let split = two_part_vowel(c).or_else(|| {
        let (a, b) = match u32::from(c) {
            // Devanagari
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
            // Bengali
            0x09DC => (0x09A1, 0x09BC),
            0x09DD => (0x09A2, 0x09BC),
            0x09DF => (0x09AF, 0x09BC),
            // Gurmukhi
            0x0A33 => (0x0A32, 0x0A3C),
            0x0A36 => (0x0A38, 0x0A3C),
            0x0A59 => (0x0A16, 0x0A3C),
            0x0A5A => (0x0A17, 0x0A3C),
            0x0A5B => (0x0A1C, 0x0A3C),
            0x0A5E => (0x0A2B, 0x0A3C),
            // Thai and Lao
            0x0E33 => (0x0E4D, 0x0E32),
            0x0EB3 => (0x0ECD, 0x0EB2),
            _ => return None,
        };
        Some((char::from_u32(a)?, char::from_u32(b)?))
    });
    let Some((a, b)) = split else {
        return Vec::new();
    };
    let mut parts = vec![a, b];
    parts.extend(parts_engines_look_for(a));
    parts
}

/// A two-part vowel sign as a text engine sets it: its parts, when the font
/// draws them. The engine decomposes the sign before it shapes the cluster
/// and never composes it again, so a font that draws both parts sets the
/// parts, and its own drawing of the whole sign is never reached. A part
/// that is itself two-part (Kannada ೋ is ೊ and ೕ) is split in turn. A font
/// that lacks a part keeps the sign whole. The parts go to `out`; `false`
/// when the sign stays whole.
fn push_vowel_parts(c: char, by_char: &BTreeMap<char, &str>, out: &mut Vec<char>) -> bool {
    let Some((a, b)) = two_part_vowel(c) else {
        return false;
    };
    if !by_char.contains_key(&b) {
        return false;
    }
    let at = out.len();
    if !push_vowel_parts(a, by_char, out) {
        if !by_char.contains_key(&a) {
            out.truncate(at);
            return false;
        }
        out.push(a);
    }
    out.push(b);
    true
}

/// The text with every two-part vowel sign that the font can set in parts
/// replaced by its parts (see [`push_vowel_parts`]). The cluster rules then
/// move a pre-base part before its consonant, as they move the sign typed
/// in parts.
fn split_two_part_vowels<'t>(
    text: &'t str,
    by_char: &BTreeMap<char, &str>,
) -> std::borrow::Cow<'t, str> {
    if !text.chars().any(|c| two_part_vowel(c).is_some()) {
        return std::borrow::Cow::Borrowed(text);
    }
    let mut out: Vec<char> = Vec::with_capacity(text.len() + 2);
    for c in text.chars() {
        if !push_vowel_parts(c, by_char, &mut out) {
            out.push(c);
        }
    }
    std::borrow::Cow::Owned(out.into_iter().collect())
}

/// Thai ำ and Lao ຳ as a text engine sets them: the ring over the consonant
/// (ํ, ໍ) and the vowel after it (า, າ). The ring moves before the tone marks
/// that come before it, so that the tone stacks on it. A font that lacks
/// either part keeps the vowel whole.
fn split_sara_am<'t>(text: &'t str, by_char: &BTreeMap<char, &str>) -> std::borrow::Cow<'t, str> {
    const SPLITS: [(char, char, char, std::ops::RangeInclusive<char>); 2] = [
        ('\u{0E33}', '\u{0E4D}', '\u{0E32}', '\u{0E48}'..='\u{0E4B}'),
        ('\u{0EB3}', '\u{0ECD}', '\u{0EB2}', '\u{0EC8}'..='\u{0ECB}'),
    ];
    let splits = |c: char| {
        SPLITS.iter().find(|(am, ring, aa, _)| {
            *am == c && by_char.contains_key(ring) && by_char.contains_key(aa)
        })
    };
    if !text.chars().any(|c| splits(c).is_some()) {
        return std::borrow::Cow::Borrowed(text);
    }
    let mut out: Vec<char> = Vec::with_capacity(text.len() + 1);
    for c in text.chars() {
        match splits(c) {
            Some((_, ring, aa, tones)) => {
                let mut at = out.len();
                while at > 0 && tones.contains(&out[at - 1]) {
                    at -= 1;
                }
                out.insert(at, *ring);
                out.push(*aa);
            }
            None => out.push(c),
        }
    }
    std::borrow::Cow::Owned(out.into_iter().collect())
}

/// [`layout_text`] for many lines (every item of a proof, every word of
/// a list). It reads the font once for all of them.
pub fn layout_texts<S: AsRef<str>>(font: &Font, texts: &[S]) -> Vec<Layout> {
    let typesetter = Typesetter::of(font);
    texts
        .iter()
        .map(|t| typesetter.layout(t.as_ref()))
        .collect()
}

/// What the layout of a line reads off the font: which glyph each character
/// takes, the ligatures in the order that the features apply them, and the
/// joining forms. It is read once, so that many lines (every word of a list)
/// can be laid out without reading the font again for each. Reading it scans
/// every glyph, so a caller that sets thousands of lines, one character
/// each, makes one and keeps it.
pub struct Typesetter<'a> {
    font: &'a Font,
    by_char: BTreeMap<char, &'a str>,
    ligatures: Vec<LigatureRule<'a>>,
    required: Vec<&'a Glyph>,
    classes: BTreeMap<&'a str, Shaping>,
    joined: Vec<crate::cursive::JoinedLetter<'a>>,
    varied: crate::natural_variation::Rotation<'a>,
    alternates: crate::alternates::Chosen<'a>,
    code: crate::code_ligatures::CodeRules<'a>,
    clusters: crate::indic_clusters::ClusterRules<'a>,
    short: crate::short_forms::ShortForms<'a>,
}

impl std::fmt::Debug for Typesetter<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Typesetter").finish_non_exhaustive()
    }
}

impl<'a> Typesetter<'a> {
    pub(crate) fn of(font: &'a Font) -> Self {
        Self::with_features(font, &[], None)
    }

    /// The typesetter with the alternates of `features` switched on, and
    /// `language`'s own forms.
    pub fn with_features(
        font: &'a Font,
        features: &[crate::model::AlternateFeature],
        language: Option<&str>,
    ) -> Self {
        Typesetter {
            alternates: crate::alternates::Chosen::of(font, features, language),
            font,
            by_char: glyphs_by_char(font),
            ligatures: ligatures_in_order(font),
            required: crate::joining_script::required_ligatures(font),
            code: crate::code_ligatures::CodeRules::of(font),
            clusters: crate::indic_clusters::ClusterRules::of(font),
            short: crate::short_forms::ShortForms::of(font),
            classes: joining_classes(font),
            joined: crate::cursive::joined_letters(font),
            varied: crate::natural_variation::Rotation::of(font),
        }
    }

    /// [`layout_text`] for one line.
    pub fn layout(&self, text: &str) -> Layout {
        lay_out(self, text)
    }
}

fn lay_out(typesetter: &Typesetter<'_>, text: &str) -> Layout {
    let font = typesetter.font;
    // The text as written stays the layout's own; the glyphs follow the split.
    let written = text;
    let split = split_sara_am(text, &typesetter.by_char);
    let split = split_two_part_vowels(&split, &typesetter.by_char);
    let chars: Vec<char> = split.chars().collect();
    let is_mark = |ch: char| {
        typesetter
            .by_char
            .get(&ch)
            .and_then(|name| font.glyphs.get(*name))
            .is_some_and(Glyph::is_mark)
    };
    let runs = directional_runs(&chars, &is_mark);
    if let [run] = runs.as_slice() {
        return lay_out_run(typesetter, written, &split, run.direction());
    }
    // A line that reads both ways: each run is set on its own, in its own
    // direction, and the runs stand side by side in the order that a text
    // engine draws them. No kern and no join crosses a run's edge, as none
    // does in the engine.
    let parts: Vec<Layout> = runs
        .iter()
        .map(|run| {
            let run_text: String = chars[run.chars.clone()].iter().collect();
            lay_out_run(typesetter, &run_text, &run_text, run.direction())
        })
        .collect();
    let mut missing: Vec<char> = Vec::new();
    for ch in parts.iter().flat_map(|part| part.missing.iter()) {
        if !missing.contains(ch) {
            missing.push(*ch);
        }
    }
    let mut glyphs = Vec::with_capacity(chars.len());
    let mut width = 0.0;
    for index in drawing_order(&runs) {
        let part = &parts[index];
        glyphs.extend(part.glyphs.iter().cloned().map(|mut g| {
            g.x += width;
            g
        }));
        width += part.width;
    }
    Layout {
        text: written.to_owned(),
        glyphs,
        width,
        missing,
    }
}

/// One run of a line, set in `direction`. `text` is the run as the glyphs
/// follow it (Thai ำ split in two); `written` is what the layout reports as
/// its text.
fn lay_out_run(
    typesetter: &Typesetter<'_>,
    written: &str,
    text: &str,
    direction: Direction,
) -> Layout {
    let Typesetter {
        font,
        by_char,
        ligatures,
        required,
        code,
        classes,
        joined,
        varied,
        alternates,
        clusters,
        short,
    } = typesetter;
    let font: &Font = font;
    let notdef = font.glyphs.get(".notdef").map(|g| g.name.as_str());
    let fallback_advance = f64::from(font.metrics.upm) / 2.0;

    let mut missing = Vec::new();
    let letters: Vec<(char, Option<&str>)> = text
        .chars()
        .map(|ch| {
            let name = by_char.get(&ch).copied().or_else(|| {
                if !missing.contains(&ch) {
                    missing.push(ch);
                }
                notdef
            });
            (ch, name)
        })
        .collect();
    // Before any glyph is picked, a run of Arabic vowel marks is put in the
    // order that the engine draws it (shadda first, so that a vowel stacks on it).
    let letters = crate::joining_script::marks_in_drawing_order(letters);
    let right_to_left = direction == Direction::RightToLeft;
    let mut named: Vec<Option<&str>> = (0..letters.len())
        .map(|i| {
            if right_to_left {
                joined_form(font, classes, &letters, i)
            } else {
                letters[i].1
            }
        })
        .collect();
    // A letter with a mark below it takes its short form (Thai ญ ฐ without
    // their tails), as `ccmp` does first in the compiled font.
    short.apply(&mut named);
    // Alternates switched on replace their glyphs before the ligatures, as
    // their lookups come first in the compiled font.
    if !alternates.is_empty() {
        alternates.apply(text, &mut named);
    }
    // Coding ligatures keep one glyph per character: the ligature, then
    // spacers, or the pieces of a run. A ligature of a word in a monospace
    // font does the same, where the word stands as a word.
    if !code.is_empty() {
        code.apply(&mut named);
    }

    // A run of glyphs that spells a ligature is drawn as that ligature. A
    // whole-word ligature is drawn only where no letter touches the run on
    // either side. Each entry holds where the glyph starts in the text, the
    // glyph, and how many characters it stands for.
    let mut spans: Vec<(usize, Option<&str>, usize)> = Vec::with_capacity(named.len());
    let mut i = 0;
    while i < named.len() {
        let (name, span) = match ligature_at(ligatures, &named, &letters, i) {
            Some((lig, replaced)) => (Some(lig), replaced),
            None => (named[i], 1),
        };
        // A required ligature (lam-alef) forms across the marks between its
        // parts, because its `rlig` lookup ignores marks. The marks follow it.
        if span == 1
            && right_to_left
            && let Some((lig, taken)) =
                crate::joining_script::required_across_marks(font, required, &named, &letters, i)
        {
            spans.push((i, Some(lig), 1));
            let last = taken.last().copied().unwrap_or(i);
            for j in (i + 1..=last).filter(|j| !taken.contains(j)) {
                spans.push((j, named[j], 1));
            }
            i = last + 1;
            continue;
        }
        spans.push((i, name, span));
        i += span;
    }
    // An Indic cluster takes its forms and its order (a vowel sign drawn
    // before its consonant, the reph after its base). The engine does this
    // before any other lookup, and so does this layout.
    let mut spans = clusters.shape(&letters, spans);
    // After the ligatures, joined letters take the form that the next letter
    // requires, as they do in the `calt` code that the compiler receives.
    if !right_to_left && !joined.is_empty() {
        let run: Vec<Option<&str>> = spans.iter().map(|(_, n, _)| *n).collect();
        for (span, form) in spans
            .iter_mut()
            .zip(crate::cursive::joined_run(font, joined, &run))
        {
            if let Some((name, _)) = form.and_then(|f| font.glyphs.get_key_value(&f)) {
                span.1 = Some(name.as_str());
            }
        }
    }
    // After the joins, letters that vary take their form by position, as they
    // do in the `calt` code that the compiler receives.
    if !right_to_left && !varied.is_empty() {
        let run: Vec<Option<&str>> = spans.iter().map(|(_, n, _)| *n).collect();
        for (span, form) in spans
            .iter_mut()
            .zip(crate::natural_variation::varied_run(font, varied, &run))
        {
            if let Some((name, _)) = form.and_then(|f| font.glyphs.get_key_value(&f)) {
                span.1 = Some(name.as_str());
            }
        }
    }

    let mut glyphs = Vec::with_capacity(named.len());
    // For each placed glyph, the index of the glyph that a mark attached to.
    let mut attached: Vec<Option<usize>> = Vec::with_capacity(named.len());
    let mut x = 0.0; // the origin of the glyph being placed
    let mut pen = 0.0; // where the line stands after the last placed glyph
    let mut previous: Option<&str> = None;
    let mut previous_advance = 0.0;
    let mut previous_exit: Option<(f64, f64)> = None;
    for (i, name, _) in spans {
        let ch = letters[i].0;
        let glyph = name.and_then(|n| font.glyphs.get(n));
        if let Some(mark) = glyph.filter(|g| g.is_mark()) {
            // A mark goes on an anchor, not on the line. It takes no room and
            // no kern, and the pair around it kerns as if the mark were not
            // there. A mark with no base glyph in the line stands alone on a
            // carrier, as wide as its own advance, or half an em when it has
            // none. So a specimen row of unattached marks does not stack into
            // one blob.
            let attach = if previous.is_some() {
                attachment(font, &glyphs, mark)
            } else {
                None
            };
            if let Some((target, mark_x, mark_y)) = attach {
                glyphs.push(LaidOutGlyph {
                    ch,
                    glyph: name.map(str::to_owned),
                    x: mark_x,
                    y: mark_y,
                    advance: 0.0,
                    kern: 0.0,
                });
                attached.push(Some(target));
                continue;
            }
            // No base: the mark stands on a carrier of its own. The carrier is
            // the dotted circle when the font draws one, else a space as wide
            // as the mark's ink. The next glyph starts past it, with no kern
            // and no join.
            let lone = alone_on_carrier(font, by_char, mark, pen, fallback_advance);
            if let Some(circle) = &lone.circle {
                glyphs.push(circle.clone());
                attached.push(None);
            }
            glyphs.push(LaidOutGlyph {
                ch,
                glyph: name.map(str::to_owned),
                x: lone.x,
                y: lone.y,
                advance: lone.room,
                kern: 0.0,
            });
            attached.push(lone.circle.as_ref().map(|_| glyphs.len() - 2));
            pen += lone.circle.as_ref().map_or(lone.room, |c| c.advance);
            x = pen;
            previous = None;
            previous_advance = 0.0;
            previous_exit = None;
            continue;
        }
        let advance = glyph.map_or(fallback_advance, |g| g.advance);
        let kern = match (previous, name) {
            (Some(l), Some(r)) => kern_value(font, l, r),
            _ => 0.0,
        };
        // A joined neighbour is placed where its `entry` anchor meets the
        // `exit` anchor of the left glyph (`curs`), not at the left glyph's
        // advance. This holds when the two anchors lie in one band: an exit a
        // few units off its plug still joins, because the built font snaps it
        // (see `cursive::JoinBands`). The anchor and the advance differ. A
        // letter's exit anchor lies on its exit ink. A flat-cut taper ends
        // that ink short of the advance, and a round cap carries it past the
        // advance. So placing by the advance would open or crowd the join.
        // Every other glyph moves by the left glyph's advance, as a shaper
        // sets it.
        let step = match (previous_exit, glyph.and_then(|g| anchor_at(g, ENTRY))) {
            (Some((exit_x, exit_y)), Some((entry_x, entry_y)))
                if !right_to_left
                    && crate::cursive::meet_in_one_band(exit_y, entry_y, font.metrics.x_height) =>
            {
                exit_x - entry_x
            }
            _ => previous_advance,
        };
        x += step + kern;
        glyphs.push(LaidOutGlyph {
            ch,
            glyph: name.map(str::to_owned),
            x,
            y: 0.0,
            advance,
            kern,
        });
        attached.push(None);
        pen = x + advance;
        previous = name;
        previous_advance = advance;
        previous_exit = glyph.and_then(|g| anchor_at(g, EXIT));
    }
    let layout = Layout {
        text: written.to_owned(),
        glyphs,
        width: pen,
        missing,
    };
    if right_to_left {
        as_drawn(layout, &attached)
    } else {
        layout
    }
}

/// The position of a glyph's `name` anchor, as the compiler reads it into
/// `curs`: the point where a joining neighbour's `entry` meets the left
/// glyph's `exit`. The compiler rounds every anchor to a whole unit in the
/// built font (fontc writes `i16`). A shaper sets the glyphs by those rounded
/// anchors. So the layout rounds them the same way, and both place the glyphs
/// alike.
fn anchor_at(glyph: &Glyph, name: &str) -> Option<(f64, f64)> {
    glyph
        .anchors
        .iter()
        .find(|a| a.name == name)
        .map(|a| (a.x.round(), a.y.round()))
}

/// Where a mark's origin goes, and the index of the glyph that it goes on. A
/// mark attaches to the nearest glyph before it that has the anchor named by
/// the mark's own `_` anchor. That glyph can be a mark already placed, so that
/// a tone mark stacks on the vowel under it (what `mkmk` does). Otherwise it is
/// the base under the run of marks (what `mark` does). The search ends at a
/// base without such an anchor, or at a character that the font has no glyph
/// for. The mark is then left unattached.
fn attachment(font: &Font, placed: &[LaidOutGlyph], mark: &Glyph) -> Option<(usize, f64, f64)> {
    for (index, p) in placed.iter().enumerate().rev() {
        let target = font.glyphs.get(p.glyph.as_deref()?)?;
        // A combining accent goes where the anchors of the built font put it.
        // Those anchors are read off the ink of a letter, or of the accent
        // under it.
        let landing = crate::mark_seating::offered_place(font, target, mark)
            .ok()
            .flatten()
            .map(|(on, own)| (p.x + on.x - own.x, p.y + on.y - own.y));
        if let Some((x, y)) = landing {
            return Some((index, x, y));
        }
        if !target.is_mark() {
            return None;
        }
    }
    None
}

/// The dotted circle, the carrier a mark is shown on when it has no base.
pub const MARK_CARRIER: char = '\u{25CC}';

/// Where a mark with no base stands, starting at `pen`.
struct Lone {
    /// The dotted circle placed under it, when the font draws one.
    circle: Option<LaidOutGlyph>,
    x: f64,
    y: f64,
    /// The room that the mark takes itself: zero on a circle (the circle takes
    /// the room), else its ink and a gap on either side.
    room: f64,
}

/// A mark with no base, placed on a carrier. The carrier is the font's dotted
/// circle (U+25CC) when the font draws one. The mark goes on the circle's
/// anchors when the circle has them, else it is centred on the circle's ink at
/// its top (or its foot, for a mark below). With no circle, the mark gets room
/// as wide as its own ink, plus a gap on either side. In both cases, a mark
/// that is drawn around its anchor, rather than at the height that it is set
/// at, is lifted to the x-height (a mark below stays on the baseline). So an
/// accent shown alone stands where it would stand over a letter, not on the
/// line.
fn alone_on_carrier(
    font: &Font,
    by_char: &BTreeMap<char, &str>,
    mark: &Glyph,
    pen: f64,
    fallback_advance: f64,
) -> Lone {
    let ink = crate::lint::outline_bounds(&mark.outline);
    let below = mark
        .mark_anchors()
        .next()
        .is_some_and(|(group, _)| group.contains("bottom"));
    let own = mark.mark_anchors().next().map(|(_, a)| (a.x, a.y));
    let circle = by_char
        .get(&MARK_CARRIER)
        .and_then(|n| font.glyphs.get(*n))
        .filter(|g| !g.is_mark());
    if let Some(circle) = circle {
        let placed = LaidOutGlyph {
            ch: MARK_CARRIER,
            glyph: Some(circle.name.clone()),
            x: pen,
            y: 0.0,
            advance: circle.advance,
            kern: 0.0,
        };
        let (x, y) = match crate::mark_seating::offered_place(font, circle, mark)
            .ok()
            .flatten()
        {
            Some((on, own)) => (pen + on.x - own.x, on.y - own.y),
            None => {
                let circle_ink = crate::lint::outline_bounds(&circle.outline);
                let centre = circle_ink.map_or(circle.advance / 2.0, |r| r.center().x);
                let mark_centre = ink.map(|r| r.center().x).or(own.map(|o| o.0));
                let x = pen + centre - mark_centre.unwrap_or(0.0);
                let y = match (circle_ink, own) {
                    (Some(r), Some((_, oy))) if below => r.y0 - oy,
                    (Some(r), Some((_, oy))) => r.y1 - oy,
                    _ => 0.0,
                };
                (x, y)
            }
        };
        return Lone {
            circle: Some(placed),
            x,
            y,
            room: 0.0,
        };
    }
    // Lifted to the x-height, where the top of a letter would have its anchor,
    // unless the mark is drawn there already (a Thai vowel set at 600).
    let y = match own {
        Some((_, oy)) if !below => (font.metrics.x_height - oy).max(0.0),
        Some((_, oy)) => (0.0 - oy).min(0.0),
        None => 0.0,
    };
    match ink.filter(|r| r.width() > 0.0) {
        Some(r) => {
            let gap = f64::from(font.metrics.upm) * 0.06;
            Lone {
                circle: None,
                x: pen + gap - r.x0,
                y,
                room: r.width() + 2.0 * gap,
            }
        }
        // Nothing drawn to measure: its own advance, or half an em.
        None => Lone {
            circle: None,
            x: pen,
            y,
            room: if mark.advance > 0.0 {
                mark.advance
            } else {
                fallback_advance
            },
        },
    }
}

/// The run as it is drawn. A right-to-left run stands with its last character
/// leftmost, so the glyphs come back in visual order. A kerning value moves
/// with its pair. In visual order, that is the value that the font names for
/// the glyph that follows in logical order. It is the pair that `shape` places
/// between the same two glyphs. A number inside the line is a run of its own
/// (see `reading_direction::directional_runs`), so it never comes this way.
///
/// A mark moves with the glyph that it attached to (`attached` gives that
/// glyph's logical index). The anchors set the mark's offset from that glyph's
/// origin, so the offset does not change with the order.
fn as_drawn(layout: Layout, attached: &[Option<usize>]) -> Layout {
    let Layout {
        text,
        glyphs,
        missing,
        ..
    } = layout;
    let count = glyphs.len();
    let kerns: Vec<f64> = glyphs.iter().map(|g| g.kern).collect();
    let origins: Vec<f64> = glyphs.iter().map(|g| g.x).collect();
    let mut drawn: Vec<LaidOutGlyph> = glyphs.into_iter().rev().collect();
    let mut x = 0.0;
    for (position, g) in drawn.iter_mut().enumerate() {
        g.kern = if position == 0 {
            0.0
        } else {
            kerns[count - position]
        };
        x += g.kern;
        g.x = x;
        x += g.advance;
    }
    // In logical order, so that a mark stacked on another mark finds that mark
    // already placed.
    for (logical, target) in attached.iter().enumerate() {
        let Some(target) = *target else {
            continue;
        };
        let (mark_at, target_at) = (count - 1 - logical, count - 1 - target);
        drawn[mark_at].x = drawn[target_at].x + origins[logical] - origins[target];
    }
    Layout {
        text,
        glyphs: drawn,
        width: x,
        missing,
    }
}

// Why not the CLI or the UI: moves up to the CLI: `glyph add`, `glyph set-anchors`, `kern
// set` and `layout` can build these small fonts and show the same places, but no CLI test
// does yet; the emoticon test repeats `ligature_kinds.rs`.
#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::model::{Anchor, Metrics};

    fn anchor(name: &str, x: f64, y: f64) -> Anchor {
        Anchor {
            name: name.into(),
            x,
            y,
        }
    }

    fn glyph(font: &mut Font, name: &str, ch: char, advance: f64, anchors: Vec<Anchor>) {
        let mut g = Glyph::new(name, vec![ch], advance);
        g.anchors = anchors;
        font.insert_glyph(g);
    }

    /// A Thai font reduced to what placement reads: a consonant with an anchor
    /// above and below, an above vowel that has an anchor on top of itself, a
    /// below vowel, and a tone mark.
    fn thai() -> Font {
        let mut font = Font::new("Demo", "Regular", Metrics::default());
        glyph(
            &mut font,
            "ko_kai",
            'ก',
            600.0,
            vec![anchor("top", 300.0, 640.0), anchor("bottom", 300.0, -40.0)],
        );
        glyph(
            &mut font,
            "sara_i",
            'ิ',
            0.0,
            vec![anchor("_top", 0.0, 600.0), anchor("top", 0.0, 800.0)],
        );
        glyph(
            &mut font,
            "sara_u",
            'ุ',
            0.0,
            vec![anchor("_bottom", 0.0, -40.0)],
        );
        glyph(
            &mut font,
            "mai_ek",
            '่',
            0.0,
            vec![anchor("_top", 0.0, 600.0)],
        );
        glyph(&mut font, "A", 'A', 500.0, Vec::new());
        font
    }

    fn placed(layout: &Layout, i: usize) -> (&str, f64, f64, f64, f64) {
        let g = &layout.glyphs[i];
        (
            g.glyph.as_deref().unwrap_or("-"),
            g.x,
            g.y,
            g.advance,
            g.kern,
        )
    }

    // The CLI end-to-end test proves that this placement agrees with harfbuzz
    // on the built template. These tests check the attachment rule on runs that
    // the template cannot spell, and on a font that the shaper never sees.
    #[test]
    fn a_mark_lands_on_its_base_and_a_tone_stacks_on_the_vowel() {
        let font = thai();
        let layout = layout_text(&font, "กิ่");
        assert_eq!(placed(&layout, 0), ("ko_kai", 0.0, 0.0, 600.0, 0.0));
        // `_top` (0, 600) meets `top` (300, 640): the vowel lifts by 40.
        assert_eq!(placed(&layout, 1), ("sara_i", 300.0, 40.0, 0.0, 0.0));
        // The tone stacks on the vowel's own `top` (0, 800), already lifted.
        assert_eq!(placed(&layout, 2), ("mai_ek", 300.0, 240.0, 0.0, 0.0));
        // The marks take no room: the line is the consonant's width.
        assert_eq!(layout.width, 600.0);
    }

    #[test]
    fn a_tone_after_a_below_vowel_sits_on_the_consonant() {
        let font = thai();
        let layout = layout_text(&font, "กุ่");
        assert_eq!(placed(&layout, 1), ("sara_u", 300.0, 0.0, 0.0, 0.0));
        // The below vowel has no `top`, so the search passes it and finds the
        // consonant. `mark` does the same after `mkmk` finds nothing to stack on.
        assert_eq!(placed(&layout, 2), ("mai_ek", 300.0, 40.0, 0.0, 0.0));
    }

    #[test]
    fn kerning_bridges_a_mark_and_never_touches_it() {
        let mut font = thai();
        font.kerning
            .entry("ko_kai".into())
            .or_default()
            .insert("ko_kai".into(), -50.0);
        let layout = layout_text(&font, "กิก");
        assert_eq!(placed(&layout, 1), ("sara_i", 300.0, 40.0, 0.0, 0.0));
        // The pair kerns across the mark, as a kern lookup that ignores marks
        // does.
        assert_eq!(placed(&layout, 2), ("ko_kai", 550.0, 0.0, 600.0, -50.0));
        assert_eq!(layout.width, 1150.0);
    }

    #[test]
    fn a_mark_with_nothing_to_attach_to_takes_a_carriers_room() {
        let font = thai();
        let carrier = f64::from(font.metrics.upm) / 2.0;
        // Nothing before it: the mark stands alone, half an em wide, so a
        // specimen row of marks does not stack on one spot.
        let alone = layout_text(&font, "ิ");
        assert_eq!(placed(&alone, 0), ("sara_i", 0.0, 0.0, carrier, 0.0));
        assert_eq!(alone.width, carrier);
        // A row of marks with no base between them stands side by side, not
        // stacked one on the other: each takes a carrier's room.
        let row = layout_text(&font, "ิิิ");
        assert_eq!(placed(&row, 0), ("sara_i", 0.0, 0.0, carrier, 0.0));
        assert_eq!(placed(&row, 1), ("sara_i", carrier, 0.0, carrier, 0.0));
        assert_eq!(
            placed(&row, 2),
            ("sara_i", 2.0 * carrier, 0.0, carrier, 0.0)
        );
        assert_eq!(row.width, 3.0 * carrier);
        // A base that offers no anchor ends the search.
        let on_latin = layout_text(&font, "Aิ");
        assert_eq!(placed(&on_latin, 1), ("sara_i", 500.0, 0.0, carrier, 0.0));
        // A character the font lacks ends it too.
        let after_missing = layout_text(&font, "ก☃ิ");
        assert_eq!(after_missing.glyphs[1].glyph, None);
        assert_eq!(placed(&after_missing, 2).0, "sara_i");
        assert_eq!(after_missing.glyphs[2].y, 0.0);
        assert_eq!(after_missing.glyphs[2].advance, carrier);
        // A letter after a lone mark starts past the mark's room, not on it.
        let then_base = layout_text(&font, "ิก");
        assert_eq!(placed(&then_base, 1), ("ko_kai", carrier, 0.0, 600.0, 0.0));
        assert_eq!(then_base.width, carrier + 600.0);
    }

    // Below the CLI, because the template draws no dotted circle. So these
    // tests check the circle's anchors, and the circle that the layout inserts
    // before each lone mark.
    #[test]
    fn a_lone_mark_stands_on_the_dotted_circle_when_the_font_draws_one() {
        let mut font = thai();
        glyph(
            &mut font,
            "uni25CC",
            MARK_CARRIER,
            700.0,
            vec![anchor("top", 350.0, 650.0)],
        );
        let row = layout_text(&font, "ิิ");
        // Each mark gets a circle of its own, and sits on its anchor.
        assert_eq!(row.glyphs.len(), 4);
        assert_eq!(placed(&row, 0), ("uni25CC", 0.0, 0.0, 700.0, 0.0));
        assert_eq!(placed(&row, 1), ("sara_i", 350.0, 50.0, 0.0, 0.0));
        assert_eq!(placed(&row, 2), ("uni25CC", 700.0, 0.0, 700.0, 0.0));
        assert_eq!(placed(&row, 3), ("sara_i", 1050.0, 50.0, 0.0, 0.0));
        assert_eq!(row.width, 1400.0);
        // A mark on a base is untouched: no circle.
        let text = layout_text(&font, "กิ");
        assert_eq!(text.glyphs.len(), 2);
        assert_eq!(placed(&text, 1), ("sara_i", 300.0, 40.0, 0.0, 0.0));
    }

    // A right-to-left line comes back in visual order, and a mark's place is
    // relative to its base, not to the line, so it must move with the base.
    #[test]
    fn a_mark_keeps_its_place_on_its_base_in_a_right_to_left_line() {
        let mut font = Font::new("Demo", "Regular", Metrics::default());
        glyph(
            &mut font,
            "alef",
            '\u{05D0}',
            500.0,
            vec![anchor("top", 250.0, 700.0)],
        );
        glyph(&mut font, "bet", '\u{05D1}', 400.0, Vec::new());
        glyph(
            &mut font,
            "holam",
            '\u{05B9}',
            0.0,
            vec![anchor("_top", 0.0, 650.0)],
        );
        // Typed alef, holam, bet; drawn bet, then alef with its holam.
        let layout = layout_text(&font, "\u{05D0}\u{05B9}\u{05D1}");
        assert_eq!(placed(&layout, 0), ("bet", 0.0, 0.0, 400.0, 0.0));
        assert_eq!(placed(&layout, 2), ("alef", 400.0, 0.0, 500.0, 0.0));
        assert_eq!(placed(&layout, 1), ("holam", 650.0, 50.0, 0.0, 0.0));
        assert_eq!(layout.width, 900.0);
    }

    // An emoticon starts a token, so `:)` ligates and `34:)` does not; the
    // arrows keep their old unconditional substitution, so `a->b` ligates.
    #[test]
    fn emoticons_open_a_token_and_arrows_ligate_everywhere() {
        let mut font = Font::new("Demo", "Regular", Metrics::default());
        glyph(&mut font, "colon", ':', 300.0, Vec::new());
        glyph(&mut font, "parenright", ')', 300.0, Vec::new());
        glyph(&mut font, "hyphen", '-', 300.0, Vec::new());
        glyph(&mut font, "greater", '>', 300.0, Vec::new());
        glyph(&mut font, "three", '3', 600.0, Vec::new());
        glyph(&mut font, "four", '4', 600.0, Vec::new());
        glyph(&mut font, "a", 'a', 600.0, Vec::new());
        glyph(&mut font, "b", 'b', 600.0, Vec::new());

        let mut ligature = |name: &str, parts: &[&str]| {
            let mut g = Glyph::new(name, Vec::new(), 600.0);
            g.ligature_of = parts.iter().map(|p| (*p).to_owned()).collect();
            g.ligature_kind = LigatureKind::Calt;
            font.insert_glyph(g);
        };
        ligature("colon_parenright", &["colon", "parenright"]);
        ligature("hyphen_greater", &["hyphen", "greater"]);

        // `:)` ligates after nothing.
        let smile = layout_text(&font, ":)");
        assert_eq!(smile.glyphs[0].glyph.as_deref(), Some("colon_parenright"));

        // `34:)` keeps its digits: the colon does not start a token.
        let digits = layout_text(&font, "34:)");
        let names: Vec<&str> = digits
            .glyphs
            .iter()
            .map(|g| g.glyph.as_deref().unwrap_or("-"))
            .collect();
        assert_eq!(names, vec!["three", "four", "colon", "parenright"]);

        // `a->b` still ligates the arrow in the middle of a token.
        let arrow = layout_text(&font, "a->b");
        let names: Vec<&str> = arrow
            .glyphs
            .iter()
            .map(|g| g.glyph.as_deref().unwrap_or("-"))
            .collect();
        assert_eq!(names, vec!["a", "hyphen_greater", "b"]);
    }
}
