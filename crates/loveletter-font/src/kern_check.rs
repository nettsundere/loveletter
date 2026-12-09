//! The Kerning Check: the pairs that most deserve a person's look, the most
//! telling first.
//!
//! Nobody can check three thousand pairs by eye, and no measure can read a
//! designer's taste from the shapes. The lab in loveletter-compile tested
//! this on 120 Latin and 27 Cyrillic shipping fonts against their own
//! kerning tables. In that test a simulated designer, who answers from the
//! font's own table, stands in for the person who looks. These are the
//! shares of the kerning error in text that each approach removes (Latin,
//! then Cyrillic):
//! - the measure alone: 32 % and 19 %;
//! - twenty looks that this module chooses, once answered: 55 % and 46 %;
//! - forty such looks: 67 % and 54 %.
//!
//! So the tool chooses what to look at. A pair's worth is how often text
//! sets it times how hard the measure pulls at it. The lab found that this
//! product ranks better than frequency alone or than the kern in force. It
//! comes within a few points of an oracle that knows the designer's whole
//! table.
//!
//! Each answer is a pair set by hand, and it does three things. It fixes
//! its own pair. When it is set on the classes of its two sides, it reaches
//! every pair whose two sides match. It also teaches the font's voice
//! through the text that it decides (see `voice_learning`). So loveletter
//! kerns the kinds of pair that the designer corrects in the designer's way
//! everywhere.
//!
//! An answer goes on the sides by default. On those fonts this never did
//! worse than setting it on the pair alone, and it often did a little
//! better. After forty looks, the sides came out ahead in 43 of the Latin
//! fonts and behind in 4. They came out ahead in 17 of the Cyrillic fonts
//! and behind in none. The difference was about one point of the text's
//! error.
//!
//! The classes hold look-alikes from two scripts (Latin T beside Cyrillic
//! Г), and an answer on the sides crosses that boundary on purpose. After
//! forty looks at a font's Cyrillic, 36 % of the error in its Latin text is
//! removed. With answers on pairs alone, 29 % is removed, and before any
//! look 32 % is.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use schemars::JsonSchema;
use serde::Serialize;

use crate::Result;
use crate::layout::{
    KERN_GROUP_LEFT, KERN_GROUP_RIGHT, LigatureRule, glyphs_by_char, ligature_at,
    ligatures_in_order,
};
use crate::model::{Font, Glyph};
use crate::spacing::{
    KernModel, PairKind, effective_model, is_kerned, kern_pairs_with, pull_pairs, representative,
};
use crate::word_spacing::{CAPITALISED_SHARE, CAPITALS_SHARE};
use crate::words::{self, WordList};

/// A punctuation mark that prose sets directly beside a word, and how often
/// it does. The word lists hold words without their punctuation. So the
/// reader adds each mark before a word's first letter and after its last
/// letter, at these shares of the word's count. This is how `r.`, `y,` and
/// `«Т` become pairs that text holds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MarkRate {
    /// The mark as prose sets it, then the marks that replace it in a font
    /// that does not draw it (a straight quote for a curly one).
    pub marks: &'static [char],
    /// How often it stands directly before a word's first letter, per word.
    pub before: f64,
    /// How often it stands directly after a word's last letter, per word.
    pub after: f64,
}

const fn after(marks: &'static [char], after: f64) -> MarkRate {
    MarkRate {
        marks,
        before: 0.0,
        after,
    }
}

const fn before(marks: &'static [char], before: f64) -> MarkRate {
    MarkRate {
        marks,
        before,
        after: 0.0,
    }
}

/// The marks of English prose, counted in the seven books that the English
/// list was counted from (Project Gutenberg #1342 #11 #2701 #98 #1661 #84
/// #1080, 692,703 words). In a hundred words:
/// - directly after a word's last letter stand 8.3 commas, 4.4 full stops,
///   1.2 semicolons, 0.6 exclamation marks, 0.5 question marks and 0.15
///   colons;
/// - directly before a first letter stand 1.5 opening double quotes and 0.1
///   single ones;
/// - a hyphen joins two words 0.7 times;
/// - a parenthesis opens or closes at a letter 0.05 times.
///
/// In English a closing quote follows a comma or a full stop, and hardly
/// ever a letter (0.03 and 0.04 times). The count leaves out dashes and the
/// ellipsis, because English sets most of them between spaces.
pub const LATIN_MARKS: [MarkRate; 13] = [
    after(&[','], 0.0826),
    after(&['.'], 0.0442),
    after(&[';'], 0.0120),
    after(&['!'], 0.0060),
    after(&['?'], 0.0051),
    after(&[':'], 0.0015),
    MarkRate {
        marks: &['-'],
        before: 0.0070,
        after: 0.0070,
    },
    before(&['“', '"'], 0.0148),
    after(&['”', '"'], 0.0003),
    before(&['‘', '\''], 0.0011),
    after(&['’', '\''], 0.0004),
    before(&['('], 0.0005),
    after(&[')'], 0.0005),
];

/// The marks of Russian prose, counted in the texts that the Russian list
/// was counted from (103,633 words, from ru.wikisource.org): Gogol's
/// «Мёртвые души» (vol. I) and «Невский проспект», and Chekhov's
/// «Дама с собачкой», «Ионыч» and «Каштанка». In a hundred words:
/// - directly after a word's last letter stand 14.9 commas, 4.3 full stops,
///   1.1 exclamation marks, 1.0 colons, 0.75 semicolons and 0.7 question
///   marks;
/// - opening guillemets stand at a letter 0.4 times, closing ones 0.2 times;
/// - opening and closing parentheses stand at a letter 0.04 and 0.03 times.
///
/// There is no hyphen, because the Russian list writes its compounds
/// (`что-то`) with their hyphens. Russian sets the dashes of speech between
/// spaces, so they stand beside no letter.
pub const CYRILLIC_MARKS: [MarkRate; 10] = [
    after(&[','], 0.1491),
    after(&['.'], 0.0431),
    after(&['!'], 0.0114),
    after(&[':'], 0.0096),
    after(&[';'], 0.0075),
    after(&['?'], 0.0070),
    before(&['«', '"'], 0.0043),
    after(&['»', '"'], 0.0021),
    before(&['('], 0.0004),
    after(&[')'], 0.0003),
];

/// The marks that the prose of a script sets beside its words. None for
/// Chinese, whose list already holds its punctuation, and none for a script
/// without a list.
pub fn marks_of(script: &str) -> &'static [MarkRate] {
    match script {
        "latin" => &LATIN_MARKS,
        "cyrillic" => &CYRILLIC_MARKS,
        _ => &[],
    }
}
/// The number of proof words shown for a pair.
pub const PROOF_WORDS: usize = 3;
/// How many of the other pairs that an answer reaches the reply names (it
/// only counts the rest).
pub const ALIKE_MOST: usize = 8;
/// A script without a word list is ranked by pull alone, over every pair of
/// its letters. A script with more letters than this (Hangul syllables)
/// gives more pairs than one look can rank, so the check reports it as
/// unranked.
pub const LISTLESS_MOST: usize = 120;

/// How the words of a list are set when their pairs are counted. The first
/// three fields are the shares of each word's count that are read in three
/// ways: as the list writes the word, with a capital first letter, and in
/// capitals. `marks` is true when the marks of the script's prose stand
/// beside the words (see [`marks_of`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reading {
    pub as_written: f64,
    pub capitalised: f64,
    pub capitals: f64,
    pub marks: bool,
}

impl Reading {
    /// Text as a font meets it. This is prose as the lists hold it, with
    /// the commas and periods of prose. Every word is also read capitalised
    /// and in capitals, at the shares that `kern auto --words` uses
    /// (sentence starts, names, titles, headings). The Kerning Check ranks
    /// pairs on this reading.
    pub const MIXED: Reading = Reading {
        as_written: 1.0,
        capitalised: CAPITALISED_SHARE,
        capitals: CAPITALS_SHARE,
        marks: true,
    };
    /// Running text: the words as the lists write them, case kept.
    pub const AS_WRITTEN: Reading = Reading {
        as_written: 1.0,
        capitalised: 0.0,
        capitals: 0.0,
        marks: true,
    };
    /// A title: every word with a capital first letter.
    pub const TITLE_CASE: Reading = Reading {
        as_written: 0.0,
        capitalised: 1.0,
        capitals: 0.0,
        marks: true,
    };
    /// A heading in capitals.
    pub const CAPITALS: Reading = Reading {
        as_written: 0.0,
        capitalised: 0.0,
        capitals: 1.0,
        marks: true,
    };
}

/// How often each pair of glyphs stands together in the text of one script.
/// The counts come from its word list, set as the font sets it (with
/// ligatures).
#[derive(Debug, Clone, PartialEq)]
pub struct TextPairs {
    /// The script, as `Font::script_of_glyph` names it.
    pub script: &'static str,
    /// The list that was read: `en`, `ru`, `zh`.
    pub list: &'static str,
    /// The number of words that put at least one pair of drawn glyphs
    /// together.
    pub words: usize,
    /// Each pair of glyphs (left, right) that text puts together, with its
    /// share of the gaps between drawn glyphs in the text. The shares sum
    /// to 1.
    pub share: HashMap<(String, String), f64>,
    /// Up to [`PROOF_WORDS`] words that hold the pair, the most frequent
    /// first, as they were set (`To`, `TO`, `to.`). Each word is spelled
    /// only with glyphs that the font has drawn.
    pub proof: HashMap<(String, String), Vec<String>>,
}

/// Finds the glyphs that a word is set in, as the font's own features set
/// it.
struct Reader<'a> {
    font: &'a Font,
    by_char: BTreeMap<char, &'a str>,
    ligatures: Vec<LigatureRule<'a>>,
}

impl<'a> Reader<'a> {
    fn of(font: &'a Font) -> Self {
        Reader {
            font,
            by_char: glyphs_by_char(font),
            ligatures: ligatures_in_order(font),
        }
    }

    /// The glyphs of `text` in order, with ligatures applied by the same
    /// rule that `layout_text` uses. `None` stands for a character that the
    /// font has no glyph for. Marks are left out: a mark sits on an anchor,
    /// and the pair around it kerns as if the mark were not there. The
    /// scripts that have word lists do not join, so the reader looks for no
    /// joining form.
    fn glyphs(&self, text: &str) -> Vec<Option<&'a Glyph>> {
        let letters: Vec<(char, Option<&str>)> = text
            .chars()
            .map(|c| (c, self.by_char.get(&c).copied()))
            .collect();
        let named: Vec<Option<&str>> = letters.iter().map(|(_, name)| *name).collect();
        let mut out = Vec::with_capacity(named.len());
        let mut i = 0;
        while i < named.len() {
            let (name, span) = match ligature_at(&self.ligatures, &named, &letters, i) {
                Some((ligature, replaced)) => (Some(ligature), replaced.max(1)),
                None => (named[i], 1),
            };
            match name.and_then(|n| self.font.glyphs.get(n)) {
                Some(mark) if mark.is_mark() => {}
                glyph => out.push(glyph),
            }
            i += span;
        }
        out
    }
}

fn capitalised(word: &str) -> String {
    let mut chars = word.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// Offers a word that holds `pair` as one of the pair's proof words. The
/// word is kept when it is among the [`PROOF_WORDS`] most frequent so far.
/// Only then is `text` called.
fn propose<'a>(
    proof: &mut HashMap<(&'a str, &'a str), Vec<(f64, String)>>,
    pair: (&'a str, &'a str),
    w: f64,
    text: &dyn Fn() -> String,
) {
    let held = proof.entry(pair).or_default();
    if held.len() == PROOF_WORDS && held.last().is_some_and(|(least, _)| *least >= w) {
        return;
    }
    // One word, one proof: `Have` adds nothing beside `have`.
    let text = text();
    let folded = text.to_lowercase();
    if held.iter().any(|(_, t)| t.to_lowercase() == folded) {
        return;
    }
    let at = held.partition_point(|(have, _)| *have >= w);
    held.insert(at, (w, text));
    held.truncate(PROOF_WORDS);
}

/// Reads one list in the way that `reading` describes.
fn read_list<'a>(
    reader: &Reader<'a>,
    script: &'static str,
    list: &WordList,
    reading: &Reading,
) -> Option<TextPairs> {
    let name = words::list_name(script)?;
    // The marks of the script's prose, each as the font draws it: the mark
    // itself, else the first of its replacements that the font has.
    let marks: Vec<(char, &'a str, &MarkRate)> = if reading.marks {
        marks_of(script)
            .iter()
            .filter_map(|rate| {
                rate.marks.iter().find_map(|ch| {
                    let glyph = reader.font.glyphs.get(*reader.by_char.get(ch)?)?;
                    (!glyph.outline.is_empty()).then_some((*ch, glyph.name.as_str(), rate))
                })
            })
            .collect()
    } else {
        Vec::new()
    };
    let mut weight: HashMap<(&'a str, &'a str), f64> = HashMap::new();
    let mut proof: HashMap<(&'a str, &'a str), Vec<(f64, String)>> = HashMap::new();
    let mut total = 0.0;
    let mut words_read = 0usize;
    for (word, count) in &list.entries {
        // The ways the word is set. Two settings that give the same text
        // share one entry (as for a word that the list already writes with
        // a capital).
        let mut settings: Vec<(String, f64)> = Vec::with_capacity(3);
        for (text, share) in [
            (word.clone(), reading.as_written),
            (capitalised(word), reading.capitalised),
            (word.to_uppercase(), reading.capitals),
        ] {
            if share <= 0.0 {
                continue;
            }
            match settings.iter_mut().find(|(t, _)| *t == text) {
                Some((_, s)) => *s += share,
                None => settings.push((text, share)),
            }
        }
        let mut any = false;
        for (text, share) in &settings {
            let w = f64::from(*count) * share;
            let drawn: Vec<Option<&'a str>> = reader
                .glyphs(text)
                .into_iter()
                .map(|g| g.filter(|g| !g.outline.is_empty()).map(|g| g.name.as_str()))
                .collect();
            let whole = drawn.iter().all(Option::is_some);
            for pair in drawn.windows(2) {
                let [Some(left), Some(right)] = pair else {
                    continue;
                };
                *weight.entry((*left, *right)).or_insert(0.0) += w;
                total += w;
                any = true;
                if whole {
                    propose(&mut proof, (*left, *right), w, &|| text.clone());
                }
            }
            if let Some(Some(last)) = drawn.last() {
                for (ch, mark, rate) in marks.iter().filter(|(_, _, rate)| rate.after > 0.0) {
                    let w = w * rate.after;
                    *weight.entry((*last, *mark)).or_insert(0.0) += w;
                    total += w;
                    if whole {
                        propose(&mut proof, (*last, *mark), w, &|| format!("{text}{ch}"));
                    }
                }
            }
            if let Some(Some(first)) = drawn.first() {
                for (ch, mark, rate) in marks.iter().filter(|(_, _, rate)| rate.before > 0.0) {
                    let w = w * rate.before;
                    *weight.entry((*mark, *first)).or_insert(0.0) += w;
                    total += w;
                    if whole {
                        propose(&mut proof, (*mark, *first), w, &|| format!("{ch}{text}"));
                    }
                }
            }
        }
        if any {
            words_read += 1;
        }
    }
    if total <= 0.0 {
        return None;
    }
    let owned = |(l, r): (&str, &str)| (l.to_owned(), r.to_owned());
    Some(TextPairs {
        script,
        list: name,
        words: words_read,
        share: weight
            .into_iter()
            .map(|(pair, w)| (owned(pair), w / total))
            .collect(),
        proof: proof
            .into_iter()
            .map(|(pair, held)| (owned(pair), held.into_iter().map(|(_, t)| t).collect()))
            .collect(),
    })
}

/// How often each pair of glyphs stands together in text. There is one
/// entry for each script that the font draws and that has a word list, in
/// the order of [`words::SCRIPTS_WITH_LISTS`]. Each list is read in the way
/// that `reading` describes and normalised on its own. So two scripts have
/// the same weight, however long their lists are. Empty for a font that
/// draws no script with a list.
pub fn text_pairs(font: &Font, reading: &Reading) -> Vec<TextPairs> {
    text_pairs_kept(font, reading).as_ref().clone()
}

/// The text read for a font in its current state, kept for the life of the
/// process. Setting a few thousand words is the slow part of reading text.
/// Every request for kerning in the font's voice needs that text, because
/// the voice learns from it. Entries are found by [`text_key`], so a font
/// that sets its words differently gets its text read again.
static TEXT_KEPT: std::sync::OnceLock<std::sync::Mutex<TextsKept>> = std::sync::OnceLock::new();

/// The texts kept, each with the time when it was last requested.
#[derive(Default)]
struct TextsKept {
    texts: HashMap<u64, (u64, std::sync::Arc<Vec<TextPairs>>)>,
    clock: u64,
}

/// The largest number of texts kept. A font needs one to four of them: the
/// mixed text that the voice and the Check read, and the three settings
/// that a judge reads. A lab reads many fonts at once. Past this number,
/// the text that was requested longest ago is dropped to make room.
const TEXTS_KEPT_MOST: usize = 48;

/// [`text_pairs`], shared rather than copied. The voice fit reads this.
pub(crate) fn text_pairs_kept(font: &Font, reading: &Reading) -> std::sync::Arc<Vec<TextPairs>> {
    let key = text_key(font, reading);
    let store = TEXT_KEPT.get_or_init(|| std::sync::Mutex::new(TextsKept::default()));
    if let Ok(mut kept) = store.lock() {
        kept.clock += 1;
        let now = kept.clock;
        if let Some((asked, texts)) = kept.texts.get_mut(&key) {
            *asked = now;
            return std::sync::Arc::clone(texts);
        }
    }
    let texts = std::sync::Arc::new(read_text_pairs(font, reading));
    if let Ok(mut kept) = store.lock() {
        if kept.texts.len() >= TEXTS_KEPT_MOST
            && let Some(oldest) = kept
                .texts
                .iter()
                .min_by_key(|(_, (asked, _))| *asked)
                .map(|(key, _)| *key)
        {
            kept.texts.remove(&oldest);
        }
        let now = kept.clock;
        kept.texts.insert(key, (now, std::sync::Arc::clone(&texts)));
    }
    texts
}

/// One number for everything that reading text in a font depends on. It
/// covers the reading itself and, for each glyph in order:
/// - its name and code points;
/// - what it is a ligature of, and of which kind;
/// - its parts;
/// - whether it is drawn, and whether it is a mark.
///
/// Two fonts with the same number set every word the same way.
fn text_key(font: &Font, reading: &Reading) -> u64 {
    let mut mix = crate::kern_pairs::Mix::default();
    for share in [reading.as_written, reading.capitalised, reading.capitals] {
        mix.number(share);
    }
    mix.word(u64::from(reading.marks));
    for glyph in font.ordered_glyphs() {
        mix.text(&glyph.name);
        mix.word(glyph.unicodes.len() as u64);
        for c in &glyph.unicodes {
            mix.word(u64::from(*c));
        }
        mix.word(glyph.ligature_of.len() as u64);
        for part in &glyph.ligature_of {
            mix.text(part);
        }
        mix.text(&format!("{:?}", glyph.ligature_kind));
        mix.word(glyph.components.len() as u64);
        for component in &glyph.components {
            mix.text(&component.base);
        }
        mix.word(u64::from(glyph.outline.is_empty()));
        mix.word(u64::from(glyph.is_mark()));
    }
    mix.finish()
}

/// [`text_pairs`], read now rather than taken from the kept texts.
fn read_text_pairs(font: &Font, reading: &Reading) -> Vec<TextPairs> {
    let drawn: BTreeSet<&str> = font
        .glyphs
        .values()
        .filter(|g| !g.outline.is_empty())
        .filter_map(|g| font.script_of_glyph(g))
        .collect();
    let reader = Reader::of(font);
    words::SCRIPTS_WITH_LISTS
        .into_iter()
        .filter(|script| drawn.contains(script))
        .filter_map(|script| read_list(&reader, script, words::frequent(script)?, reading))
        .collect()
}

/// The kind of pair, named after the voice number that an answer teaches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CheckKind {
    Capitals,
    CapitalLower,
    Lowercase,
    LowerCapital,
    Punctuation,
}

impl From<PairKind> for CheckKind {
    fn from(kind: PairKind) -> Self {
        match kind {
            PairKind::Capitals => CheckKind::Capitals,
            PairKind::CapitalLower => CheckKind::CapitalLower,
            PairKind::Lowercase => CheckKind::Lowercase,
            PairKind::LowerCapital => CheckKind::LowerCapital,
            PairKind::MarkLow | PairKind::MarkMid | PairKind::MarkHigh => CheckKind::Punctuation,
        }
    }
}

/// Another pair that an answer reaches.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct AlikePair {
    pub left: String,
    pub right: String,
    /// The two glyphs as text.
    pub text: String,
    /// Its share of the gaps in text.
    pub share: f64,
}

/// The sides that an answer to a pair is set on, and the pairs that it
/// reaches.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct Answer {
    /// The sides that the answer is set on. Each side is the glyph's
    /// kerning class when it has one (its side matches the other members'),
    /// else the glyph itself.
    pub left: String,
    pub right: String,
    /// How many pairs of glyphs a value set on those sides reaches. That is
    /// every member of one side beside every member of the other, less the
    /// pairs that keep a nearer value of their own.
    pub pairs: usize,
    /// The share of the gaps in text that the answer decides: the pair's
    /// own gaps and those of the other pairs that it reaches. Absent for a
    /// script without a word list.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub share: Option<f64>,
    /// The other pairs that it reaches and that words hold, the most
    /// frequent first, at most [`ALIKE_MOST`].
    pub alike: Vec<AlikePair>,
    /// The command that sets the answer for every pair that matches.
    pub set_alike: String,
    /// The command that sets the answer for this pair only.
    pub set_this_pair: String,
}

/// One pair to look at: the most telling of the pairs that its answer
/// reaches.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct CheckPair {
    pub left: String,
    pub right: String,
    /// The two glyphs as text.
    pub text: String,
    pub kind: CheckKind,
    /// The kern that text set in the font has for the pair now, including
    /// the kern that it takes from its classes.
    pub kern: f64,
    /// The value that the measure gives the pair in the font's voice: what
    /// `kern auto` writes for it. 0 when it leaves the pair alone.
    pub measured: f64,
    /// How hard the measure pulls at the pair before any voice, in font
    /// units. The pair is ranked by this together with `share`.
    pub pull: f64,
    /// The pair's share of the gaps in its script's text (0.012 is 1.2 %).
    /// Absent for a script without a word list, which is ranked by pull.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub share: Option<f64>,
    /// Up to [`PROOF_WORDS`] words that hold the pair, the most frequent
    /// first.
    pub words: Vec<String>,
    pub answer: Answer,
}

/// The queue of the Kerning Check and how far the checking has come.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct KernCheck {
    /// The pairs to look at, most telling first.
    pub pairs: Vec<CheckPair>,
    /// The number of looks still waiting. These are pairs that text holds
    /// and the measure pulls, and that no hand pair has answered yet. It is
    /// the length of the queue before the pairs with no pull begin.
    pub waiting: usize,
    /// Pairs set by hand so far (a class pair counts once).
    pub checked: usize,
    /// The share of the gaps in text whose kern a hand pair decides, either
    /// directly or through the classes of its sides.
    pub covered: f64,
    /// The share of the gaps in text that the measure pulls at all: what
    /// there is to check. The measure leaves the other pairs to their
    /// sidebearings.
    pub pulled: f64,
    /// The word lists that the ranking read: `en`, `ru`, `zh`.
    pub lists: Vec<String>,
    /// Scripts with too many letters to rank without a word list.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unranked: Vec<String>,
    /// Whether the font has automatic kerning yet. Without it the sides
    /// have no classes, so an answer reaches only its own pair.
    pub kerned: bool,
}

/// Each glyph's kerning class on either side, read once.
/// `layout::kern_value` finds the same classes by walking the groups for
/// every pair.
struct Sides<'a> {
    font: &'a Font,
    left: HashMap<&'a str, &'a str>,
    right: HashMap<&'a str, &'a str>,
}

impl<'a> Sides<'a> {
    fn of(font: &'a Font) -> Self {
        let (mut left, mut right) = (HashMap::new(), HashMap::new());
        for (name, members) in &font.groups {
            let side = if name.starts_with(KERN_GROUP_LEFT) {
                &mut left
            } else if name.starts_with(KERN_GROUP_RIGHT) {
                &mut right
            } else {
                continue;
            };
            for member in members {
                side.entry(member.as_str()).or_insert(name.as_str());
            }
        }
        Sides { font, left, right }
    }

    /// The side that a value is set on when `glyph` stands on the left (or
    /// right) of a pair: the glyph's class, else the glyph itself.
    fn of_left<'b>(&self, glyph: &'b str) -> &'b str
    where
        'a: 'b,
    {
        self.left.get(glyph).copied().unwrap_or(glyph)
    }

    fn of_right<'b>(&self, glyph: &'b str) -> &'b str
    where
        'a: 'b,
    {
        self.right.get(glyph).copied().unwrap_or(glyph)
    }

    /// The table entry that text takes the pair's kern from, named by the
    /// sides that it is stored under. The lookup follows the same order as
    /// `layout::kern_value`: the pair's own entry, else the left glyph with
    /// the right class, else the left class with the right glyph, else the
    /// two classes.
    fn entry(&self, left: &str, right: &str) -> Option<(String, String, f64)> {
        let (lg, rg) = (self.left.get(left).copied(), self.right.get(right).copied());
        let lookup = |l: &str, r: &str| {
            self.font
                .kerning
                .get(l)
                .and_then(|row| row.get(r))
                .map(|v| (l.to_owned(), r.to_owned(), *v))
        };
        lookup(left, right)
            .or_else(|| rg.and_then(|rg| lookup(left, rg)))
            .or_else(|| lg.and_then(|lg| lookup(lg, right)))
            .or_else(|| lg.zip(rg).and_then(|(lg, rg)| lookup(lg, rg)))
    }

    /// Whether the kern that text has for the pair was set by hand.
    fn by_hand(&self, left: &str, right: &str) -> bool {
        self.entry(left, right)
            .is_some_and(|(l, r, _)| self.font.kerned_by_hand(&l, &r))
    }

    fn members(&self, side: &'a str) -> Vec<&'a str> {
        if side.starts_with(KERN_GROUP_LEFT) || side.starts_with(KERN_GROUP_RIGHT) {
            self.font
                .groups
                .get(side)
                .map(|m| m.iter().map(String::as_str).collect())
                .unwrap_or_default()
        } else {
            vec![side]
        }
    }
}

/// A share rounded as it is reported: to a thousandth of a percent.
fn reported(share: f64) -> f64 {
    (share * 1e5).round() / 1e5
}

/// A glyph spelled as text: its character, or a ligature's letters, else
/// its name.
fn spelled(font: &Font, name: &str) -> String {
    let Some(glyph) = font.glyphs.get(name) else {
        return name.to_owned();
    };
    if let Some(c) = glyph.unicodes.first() {
        return c.to_string();
    }
    let parts: String = glyph
        .ligature_of
        .iter()
        .filter(|part| *part != name)
        .filter_map(|part| font.glyphs.get(part)?.unicodes.first().copied())
        .collect();
    if parts.is_empty() {
        name.to_owned()
    } else {
        parts
    }
}

/// The pairs that deserve a look, the `most` most telling first. They are
/// ranked on text as a font meets it (see [`Reading::MIXED`]).
pub fn kern_check(font: &Font, most: usize) -> Result<KernCheck> {
    kern_check_in(font, &text_pairs(font, &Reading::MIXED), most)
}

/// [`kern_check`] on text that was already read. The lists do not change
/// while a font is being checked. So a sheet that asks again after every
/// answer reads them only once.
///
/// A pair's weight is how often text sets it × (its pull in thousandths of
/// the em + 1). The weight uses the pull, not the kern in force, so a kind
/// of pair that the voice leaves alone still gets a look. The added 1 lets
/// the commonest pairs that the measure does not pull follow the pairs that
/// it does pull.
///
/// One answer decides every pair that stands on the same two sides, so
/// those pairs make one look. The heaviest of them stands for the look. The
/// look is ranked by the sum of frequency × pull over its pairs, plus the 1
/// of its commonest pair alone. So a large class of pairs with no pull does
/// not earn more looks just for being large.
///
/// A script without a word list is ranked by pull alone, and every pair of
/// its letters counts as often as any other. Two kinds of pair are not
/// queued:
/// - a pair that `kern auto` never kerns (the per-script policy, figures,
///   marks);
/// - a pair whose kern a hand pair already decides, either directly or
///   through the classes of its sides.
pub fn kern_check_in(font: &Font, texts: &[TextPairs], most: usize) -> Result<KernCheck> {
    let tightness = font.auto_kerning.as_ref().and_then(|run| run.tightness);
    let sides = Sides::of(font);
    let upm = f64::from(font.metrics.upm).max(1.0);
    let kerned = |name: &str| font.glyphs.get(name).is_some_and(|g| is_kerned(font, g));

    // The pairs that text holds, each pair once. When two lists hold the
    // same glyphs, their shares for the pair are added.
    let mut shares: BTreeMap<(&str, &str), f64> = BTreeMap::new();
    for text in texts {
        for ((l, r), share) in &text.share {
            *shares.entry((l.as_str(), r.as_str())).or_insert(0.0) += share;
        }
    }
    // The candidates: the pairs that text holds, then every pair of letters
    // of a script without a list.
    let mut candidates: Vec<(&str, &str, Option<f64>)> = shares
        .iter()
        .filter(|((l, r), _)| kerned(l) && kerned(r))
        .map(|((l, r), share)| (*l, *r, Some(*share)))
        .collect();
    let listed = candidates.len();
    let mut pools: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for glyph in font.ordered_glyphs() {
        let script = font.script_of_glyph(glyph);
        if script.is_some_and(|s| words::frequent(s).is_some())
            || !glyph
                .unicodes
                .iter()
                .any(|c| crate::private_use_scripts::is_letter(*c))
            || glyph.is_mark()
            || !is_kerned(font, glyph)
        {
            continue;
        }
        pools
            .entry(script.unwrap_or("other"))
            .or_default()
            .push(glyph.name.as_str());
    }
    let mut unranked = Vec::new();
    let mut uniform: Vec<f64> = Vec::new();
    for (script, letters) in &pools {
        if letters.len() > LISTLESS_MOST {
            unranked.push((*script).to_owned());
            continue;
        }
        let each = 1.0 / (letters.len() * letters.len()) as f64;
        for l in letters {
            for r in letters {
                candidates.push((l, r, None));
                uniform.push(each);
            }
        }
    }

    let named: Vec<(String, String)> = candidates
        .iter()
        .map(|(l, r, _)| ((*l).to_owned(), (*r).to_owned()))
        .collect();
    let plain = KernModel::default();
    let pulls = pull_pairs(&plain, font, &named, tightness)?;

    let lists = texts.len().max(1) as f64;
    let (mut covered, mut pulled) = (0.0, 0.0);
    // One look for each pair of sides. A look records the total pull on
    // its pairs and how often the commonest of them stands in text. It also
    // records the heaviest pair, which it shows, and whether the measure
    // pulls any of its pairs.
    struct Look {
        pulled_by: f64,
        commonest: f64,
        shown: (f64, usize, CheckKind, f64),
        pulled: bool,
    }
    let mut looks: BTreeMap<(&str, &str), Look> = BTreeMap::new();
    for (i, (l, r, share)) in candidates.iter().enumerate() {
        let (kind, pull) = match pulls[i] {
            Some((kind, pull)) => (CheckKind::from(kind), pull),
            None => continue,
        };
        // Without a word list, only the pull counts for a pair.
        if share.is_none() && pull <= 0.0 {
            continue;
        }
        let by_hand = sides.by_hand(l, r);
        if let Some(share) = share {
            if by_hand {
                covered += share / lists;
            }
            if pull > 0.0 {
                pulled += share / lists;
            }
        }
        if by_hand {
            continue;
        }
        let often = share.unwrap_or_else(|| uniform[i - listed]);
        let pulled_by = often * pull / upm * 1000.0;
        let look = looks
            .entry((sides.of_left(l), sides.of_right(r)))
            .or_insert(Look {
                pulled_by: 0.0,
                commonest: 0.0,
                shown: (f64::NEG_INFINITY, i, kind, pull),
                pulled: false,
            });
        look.pulled_by += pulled_by;
        look.commonest = look.commonest.max(often);
        look.pulled |= pull > 0.0;
        if pulled_by + often > look.shown.0 {
            look.shown = (pulled_by + often, i, kind, pull);
        }
    }
    let waiting = looks.values().filter(|look| look.pulled).count();
    let mut queue: Vec<(f64, usize, CheckKind, f64)> = looks
        .into_values()
        .map(|look| {
            (
                look.pulled_by + look.commonest,
                look.shown.1,
                look.shown.2,
                look.shown.3,
            )
        })
        .collect();
    queue.sort_by(|a, b| {
        b.0.total_cmp(&a.0)
            .then_with(|| named[a.1].cmp(&named[b.1]))
    });
    queue.truncate(most);

    // The values that the measure gives the pairs shown, in the font's
    // voice. Each side is measured on the glyph that represents it.
    let (model, _, _) = effective_model(font)?;
    let measured_on: Vec<(String, String)> = queue
        .iter()
        .map(|(_, i, _, _)| {
            let (l, r, _) = candidates[*i];
            let on = |side: &str, glyph: &str| {
                representative(font, side).unwrap_or_else(|| glyph.to_owned())
            };
            (on(sides.of_left(l), l), on(sides.of_right(r), r))
        })
        .collect();
    let measured = kern_pairs_with(&model, font, &measured_on, tightness)?;
    let proof_of = |l: &str, r: &str| -> Vec<String> {
        let key = (l.to_owned(), r.to_owned());
        texts
            .iter()
            .find_map(|t| t.proof.get(&key))
            .cloned()
            .unwrap_or_default()
    };
    let pairs = queue
        .iter()
        .zip(measured)
        .map(|((_, i, kind, pull), measured)| {
            let (l, r, share) = candidates[*i];
            let (side_l, side_r) = (sides.of_left(l), sides.of_right(r));
            let mut reached = 0usize;
            let mut decided = share;
            let mut alike: Vec<AlikePair> = Vec::new();
            for a in sides.members(side_l) {
                for b in sides.members(side_r) {
                    // A pair with a nearer entry of its own keeps it.
                    if sides
                        .entry(a, b)
                        .is_some_and(|(ea, eb, _)| ea != side_l || eb != side_r)
                    {
                        continue;
                    }
                    reached += 1;
                    if (a, b) != (l, r)
                        && let Some(share) = shares.get(&(a, b))
                    {
                        decided = Some(decided.unwrap_or(0.0) + share);
                        alike.push(AlikePair {
                            left: a.to_owned(),
                            right: b.to_owned(),
                            text: format!("{}{}", spelled(font, a), spelled(font, b)),
                            share: reported(*share),
                        });
                    }
                }
            }
            alike.sort_by(|a, b| {
                b.share
                    .total_cmp(&a.share)
                    .then_with(|| (&a.left, &a.right).cmp(&(&b.left, &b.right)))
            });
            alike.truncate(ALIKE_MOST);
            CheckPair {
                left: l.to_owned(),
                right: r.to_owned(),
                text: format!("{}{}", spelled(font, l), spelled(font, r)),
                kind: *kind,
                kern: sides.entry(l, r).map_or(0.0, |(_, _, v)| v),
                measured: measured.unwrap_or(0.0),
                pull: pull.round(),
                share: share.map(reported),
                words: proof_of(l, r),
                answer: Answer {
                    left: side_l.to_owned(),
                    right: side_r.to_owned(),
                    pairs: reached,
                    share: decided.map(reported),
                    alike,
                    set_alike: format!("loveletter kern set {side_l} {side_r} <value>"),
                    set_this_pair: format!("loveletter kern set {l} {r} <value>"),
                },
            }
        })
        .collect();
    Ok(KernCheck {
        pairs,
        waiting,
        checked: font.hand_kerning.values().map(BTreeSet::len).sum(),
        covered: reported(covered),
        pulled: reported(pulled),
        lists: texts.iter().map(|t| t.list.to_owned()).collect(),
        unranked,
        kerned: font
            .kerning
            .iter()
            .any(|(left, rights)| rights.keys().any(|right| !font.kerned_by_hand(left, right))),
    })
}

// Why not the CLI or the UI: no reply shows the share of text that a word list gives each
// pair, or the table entry that a pair's kern comes from; replies show only the order and
// the values that follow from them.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::layout::kern_value;
    use crate::model::Metrics;
    use crate::ops::{Op, apply};
    use crate::template;

    fn latin() -> Font {
        let t = template::builtin("latin-basic").unwrap();
        let mut font =
            Font::from_template("Test", "Regular", Metrics::default(), Some(&t)).unwrap();
        let op = crate::ops::derive_all_op(&font).unwrap();
        apply(&mut font, &op).unwrap();
        font
    }

    // A word is set three ways, with a comma and a period after it, and
    // the shares sum to 1.
    #[test]
    fn a_word_is_read_as_written_capitalised_and_in_capitals_with_its_marks() {
        let font = latin();
        let reader = Reader::of(&font);
        let list = WordList {
            about: String::new(),
            sources: Vec::new(),
            licence: String::new(),
            total_tokens: 15,
            entries: vec![("to".to_owned(), 10), ("The".to_owned(), 5)],
        };
        let text = read_list(&reader, "latin", &list, &Reading::MIXED).unwrap();
        assert_eq!((text.list, text.script, text.words), ("en", "latin", 2));
        let share = |l: &str, r: &str| text.share[&(l.to_owned(), r.to_owned())];
        let total: f64 = text.share.values().sum();
        assert!((total - 1.0).abs() < 1e-9, "{total}");
        let near = |a: f64, b: f64| (a - b).abs() < 1e-9;
        // `to` ten times; `To` at three tenths of that; `TO` at one tenth.
        assert!(near(share("T", "o") / share("t", "o"), CAPITALISED_SHARE));
        assert!(near(share("T", "O") / share("t", "o"), CAPITALS_SHARE));
        // A comma after `to` and after `To`: both end in o.
        let rate = |mark: char| {
            LATIN_MARKS
                .iter()
                .find(|rate| rate.marks[0] == mark)
                .unwrap()
        };
        assert!(near(
            share("o", "comma") / share("t", "o"),
            (1.0 + CAPITALISED_SHARE) * rate(',').after
        ));
        assert!(near(
            share("O", "period") / share("t", "o"),
            CAPITALS_SHARE * rate('.').after
        ));
        // A hyphen joins words on either side. An opening quote stands
        // before a first letter, and it is a straight quote when the font
        // has no curly one.
        assert!(near(
            share("hyphen", "t") / share("t", "o"),
            rate('-').before
        ));
        assert!(near(
            share("o", "hyphen") / share("t", "o"),
            (1.0 + CAPITALISED_SHARE) * rate('-').after
        ));
        let opening = font
            .glyphs
            .values()
            .find(|g| g.unicodes.contains(&'“') && !g.outline.is_empty())
            .or_else(|| font.glyphs.values().find(|g| g.unicodes.contains(&'"')))
            .map(|g| g.name.clone())
            .unwrap();
        assert!(near(
            share(&opening, "T") / share("t", "o"),
            (CAPITALISED_SHARE
                + CAPITALS_SHARE
                + 5.0 * (1.0 + CAPITALISED_SHARE + CAPITALS_SHARE) / 10.0)
                * rate('“').before
        ));
        // The list writes `The` with its capital, so the settings "as
        // written" and "capitalised" are one setting, counted for both.
        assert!(near(
            share("T", "h") / share("t", "o"),
            5.0 * (1.0 + CAPITALISED_SHARE) / 10.0
        ));
        assert!(!text.share.contains_key(&("t".to_owned(), "h".to_owned())));
        let proof = |l: &str, r: &str| text.proof[&(l.to_owned(), r.to_owned())].clone();
        assert_eq!(proof("t", "o"), vec!["to"]);
        assert_eq!(proof("T", "o"), vec!["To"]);
        assert_eq!(proof("T", "O"), vec!["TO"]);
        // One word, one proof: `To,` adds nothing beside `to,`.
        assert_eq!(proof("o", "comma"), vec!["to,"]);

        // Running text sets no word in capitals; a heading sets nothing else.
        let written = read_list(&reader, "latin", &list, &Reading::AS_WRITTEN).unwrap();
        assert!(
            !written
                .share
                .contains_key(&("T".to_owned(), "O".to_owned()))
        );
        assert!(
            !written
                .share
                .contains_key(&("T".to_owned(), "o".to_owned()))
        );
        let capitals = read_list(&reader, "latin", &list, &Reading::CAPITALS).unwrap();
        assert!(
            !capitals
                .share
                .contains_key(&("t".to_owned(), "o".to_owned()))
        );
        assert!(
            capitals
                .share
                .contains_key(&("T".to_owned(), "H".to_owned()))
        );
    }

    // The table entry that a pair's kern is read from must be the one that
    // text is set by.
    #[test]
    fn the_entry_a_pair_is_read_from_is_the_one_text_is_set_by() {
        let mut font = latin();
        let auto = crate::spacing::auto_kern(&font, None, None).unwrap();
        for op in &auto.ops {
            apply(&mut font, op).unwrap();
        }
        // An exception under a class, by hand.
        apply(
            &mut font,
            &Op::SetKern {
                left: "T".into(),
                right: "o".into(),
                value: Some(-200.0),
                by_hand: true,
            },
        )
        .unwrap();
        let sides = Sides::of(&font);
        let names: Vec<&str> = font
            .ordered_glyphs()
            .filter(|g| !g.outline.is_empty())
            .map(|g| g.name.as_str())
            .collect();
        let mut through_classes = 0;
        for l in &names {
            for r in &names {
                let entry = sides.entry(l, r);
                assert_eq!(
                    entry.as_ref().map_or(0.0, |(_, _, v)| *v),
                    kern_value(&font, l, r),
                    "{l} {r}"
                );
                through_classes +=
                    usize::from(entry.is_some_and(|(el, er, _)| el != *l || er != *r));
            }
        }
        assert!(through_classes > 100, "{through_classes}");
        assert!(sides.by_hand("T", "o"));
        assert!(!sides.by_hand("T", "e"));
    }
}
