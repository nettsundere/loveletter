//! Hangul syllables composed from their jamo: `font compose --hangul`.
//!
//! Each of the 11,172 syllables (U+AC00 to U+D7A3) is an initial consonant
//! and a vowel, and 10,773 of them also have a final. Unicode's own
//! arithmetic gives this, so the structure of a syllable is a fact, not data
//! to ship: 한 is ᄒ ᅡ ᆫ. The position of each jamo follows from the vowel
//! and the final alone, which gives six layouts:
//!
//! - **beside**: a vertical vowel (ㅏ ㅐ ㅓ ㅣ …) on the right, and the
//!   initial beside it at the middle of the vowel (가). **beside_final** is
//!   the same over a final (각), with the initial and the vowel shortened to
//!   make room.
//! - **above**: a horizontal vowel (ㅗ ㅜ ㅡ …) under the initial (고).
//!   **above_final** stacks the three (곡).
//! - **corner**: a mixed vowel (ㅘ ㅝ ㅢ …) around the initial, which takes
//!   the upper left corner that the vowel leaves free (과). **corner_final**
//!   is the same over a final (곽).
//!
//! The vowel takes the width (or height) that its own drawing needs, so ㅐ
//! gets more room beside the initial than ㅏ. The initial takes what the
//! vowel leaves, at a distance of a pen and a quarter. A final takes the foot
//! of the face. In a corner, the room for the initial is read off the vowel
//! as placed: left of its long stem, and above its low stroke. So a mixed
//! vowel drawn another way still leaves the initial its corner.
//!
//! Each jamo is a live part drawn from its skeleton with the pen of the
//! syllable ([`crate::parts`]). Squeezing it into its slot therefore keeps
//! the weight of the font, and editing ㅎ reaches every syllable with ㅎ in
//! the same change.
//!
//! Where the shape of a jamo (not only its size) changes with the layout, a
//! form drawn for that layout is used. The lookup order is:
//!
//! - `<jamo>.<layout>` (`uni1100.beside_final`);
//! - `<jamo>.<beside|above|corner>`, for the layouts both with and without a
//!   final;
//! - for a vowel over a final, `<jamo>.final`;
//! - otherwise the jamo itself, squeezed.
//!
//! The template draws these forms: the forms that ㄱ ㅋ ㅅ ㅈ ㅊ (and their
//! doubles) take beside a vertical vowel, where their legs sweep or shorten;
//! the wide ㅎ over a level vowel and in a corner; and the mixed vowels over
//! a final, with their level part flatter.
//!
//! A syllable remembers its jamo (`structure`), so it is laid out again
//! whenever a jamo, its pen or its em changes. This works exactly as it does
//! for a Han character composed from its structure ([`crate::han_compose`]).

use std::collections::{BTreeMap, HashMap};

use kurbo::{Affine, PathEl, Point, Rect};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::han_compose::{ComposeStatus, drawn_by_hand};
use crate::han_structure::{
    MissingPart, PartMeasure, code_point, em_width, face_of, glyph_for_char, measure_part,
    missing_part, skeleton_paths,
};
use crate::model::{Component, Font, Glyph, GlyphStatus, glyph_name_for};
use crate::ops::Op;
use crate::{Error, ErrorCode, Result};

/// The first and the last precomposed syllable.
pub const FIRST: char = '\u{AC00}';
pub const LAST: char = '\u{D7A3}';

const L_BASE: u32 = 0x1100;
const V_BASE: u32 = 0x1161;
const T_BASE: u32 = 0x11A7;
const L_COUNT: u32 = 19;
const V_COUNT: u32 = 21;
const T_COUNT: u32 = 28;
const N_COUNT: u32 = V_COUNT * T_COUNT;

/// The old Hangul leading consonants (Hangul Jamo Extended-A) and vowels
/// (Hangul Jamo Extended-B): the jamo that `font compose --hangul old` forms
/// into blocks. Old Hangul has no precomposed syllables, so a block is a
/// glyph named after its jamo, with no code point of its own.
pub const OLD_L_FIRST: u32 = 0xA960;
pub const OLD_L_LAST: u32 = 0xA97C;
pub const OLD_V_FIRST: u32 = 0xD7B0;
pub const OLD_V_LAST: u32 = 0xD7C6;

/// The 2,350 syllables of KS X 1001, which are the syllables that Korean text uses.
const KS_X_1001: &str = include_str!("hangul_ks_x_1001.txt");

/// The jamo of a syllable: the conjoining initial, vowel and final that it is
/// composed of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Jamo {
    pub initial: char,
    pub vowel: char,
    pub last: Option<char>,
}

impl Jamo {
    /// The jamo as one string, initial first: what the `structure` of a
    /// syllable holds (한 is ᄒ ᅡ ᆫ).
    pub fn text(&self) -> String {
        let mut s = String::with_capacity(9);
        s.push(self.initial);
        s.push(self.vowel);
        if let Some(t) = self.last {
            s.push(t);
        }
        s
    }

    /// The syllable that they compose.
    pub fn syllable(&self) -> Option<char> {
        let l = u32::from(self.initial).checked_sub(L_BASE)?;
        let v = u32::from(self.vowel).checked_sub(V_BASE)?;
        let t = match self.last {
            Some(t) => u32::from(t).checked_sub(T_BASE)?,
            None => 0,
        };
        (l < L_COUNT && v < V_COUNT && t < T_COUNT)
            .then(|| char::from_u32(u32::from(FIRST) + l * N_COUNT + v * T_COUNT + t))?
    }
}

/// Whether `c` is a precomposed Hangul syllable.
pub fn is_syllable(c: char) -> bool {
    (FIRST..=LAST).contains(&c)
}

/// The jamo of a precomposed syllable (the decomposition that Unicode defines).
pub fn decompose(c: char) -> Option<Jamo> {
    let s = u32::from(c).checked_sub(u32::from(FIRST))?;
    if s >= L_COUNT * N_COUNT {
        return None;
    }
    let l = s / N_COUNT;
    let v = (s % N_COUNT) / T_COUNT;
    let t = s % T_COUNT;
    Some(Jamo {
        initial: char::from_u32(L_BASE + l)?,
        vowel: char::from_u32(V_BASE + v)?,
        last: (t > 0).then(|| char::from_u32(T_BASE + t)).flatten(),
    })
}

/// Read the structure of a syllable back: two or three conjoining jamo
/// (initial, vowel and final). Returns `None` for anything else, such as an
/// ideographic description sequence. A structure is a Hangul syllable when
/// its jamo compose a precomposed syllable, or when they are an old Hangul
/// block: a leading consonant of Hangul Jamo Extended-A and a vowel of Hangul
/// Jamo Extended-B, with no final.
pub fn parse_structure(text: &str) -> Option<Jamo> {
    let chars: Vec<char> = text.trim().chars().collect();
    let (initial, vowel, last) = match chars.as_slice() {
        [l, v] => (*l, *v, None),
        [l, v, t] => (*l, *v, Some(*t)),
        _ => return None,
    };
    let jamo = Jamo {
        initial,
        vowel,
        last,
    };
    (jamo.syllable().is_some() || is_old_block(&jamo)).then_some(jamo)
}

/// Whether `jamo` is an old Hangul block: a leading consonant of Hangul Jamo
/// Extended-A and a vowel of Hangul Jamo Extended-B, with no final.
pub fn is_old_block(jamo: &Jamo) -> bool {
    jamo.last.is_none()
        && (OLD_L_FIRST..=OLD_L_LAST).contains(&u32::from(jamo.initial))
        && (OLD_V_FIRST..=OLD_V_LAST).contains(&u32::from(jamo.vowel))
}

/// How a vowel stands: with its long stroke upright, level, or both.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum VowelShape {
    Vertical,
    Horizontal,
    Mixed,
}

fn vowel_shape(vowel: char) -> VowelShape {
    match vowel {
        // ㅗ ㅛ ㅜ ㅠ ㅡ
        '\u{1169}' | '\u{116D}' | '\u{116E}' | '\u{1172}' | '\u{1173}' => VowelShape::Horizontal,
        // ㅘ ㅙ ㅚ ㅝ ㅞ ㅟ ㅢ
        '\u{116A}' | '\u{116B}' | '\u{116C}' | '\u{116F}' | '\u{1170}' | '\u{1171}'
        | '\u{1174}' => VowelShape::Mixed,
        // The old vowels that start on a level element (ㅗ ㅜ ㅡ ㅛ ㅠ) wrap
        // around the initial, as the modern mixed vowels do. The ones that
        // start on ㅣ or ㆍ stand beside it, as ㅐ and ㅔ do.
        '\u{D7B0}'..='\u{D7BC}' => VowelShape::Mixed,
        _ => VowelShape::Vertical,
    }
}

/// Where the jamo of a syllable stand: the six layouts that the module
/// documentation describes.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Layout {
    /// A vertical vowel on the right, the initial beside it (가).
    Beside,
    /// The same over a final (각).
    BesideFinal,
    /// A horizontal vowel under the initial (고).
    Above,
    /// Initial, horizontal vowel and final stacked (곡).
    AboveFinal,
    /// A mixed vowel around the initial in the upper left (과).
    Corner,
    /// The same over a final (곽).
    CornerFinal,
}

impl Layout {
    /// The layout of a syllable of these jamo.
    pub fn of(jamo: &Jamo) -> Layout {
        let last = jamo.last.is_some();
        match (vowel_shape(jamo.vowel), last) {
            (VowelShape::Vertical, false) => Layout::Beside,
            (VowelShape::Vertical, true) => Layout::BesideFinal,
            (VowelShape::Horizontal, false) => Layout::Above,
            (VowelShape::Horizontal, true) => Layout::AboveFinal,
            (VowelShape::Mixed, false) => Layout::Corner,
            (VowelShape::Mixed, true) => Layout::CornerFinal,
        }
    }

    /// Its name, which is the suffix of a form drawn for it (`uni1100.beside_final`).
    pub fn name(self) -> &'static str {
        match self {
            Layout::Beside => "beside",
            Layout::BesideFinal => "beside_final",
            Layout::Above => "above",
            Layout::AboveFinal => "above_final",
            Layout::Corner => "corner",
            Layout::CornerFinal => "corner_final",
        }
    }

    /// The name that the layouts with and without a final share (`beside`).
    pub fn family(self) -> &'static str {
        match self {
            Layout::Beside | Layout::BesideFinal => "beside",
            Layout::Above | Layout::AboveFinal => "above",
            Layout::Corner | Layout::CornerFinal => "corner",
        }
    }

    fn has_final(self) -> bool {
        matches!(
            self,
            Layout::BesideFinal | Layout::AboveFinal | Layout::CornerFinal
        )
    }
}

/// Which jamo of the syllable a part is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum JamoRole {
    Initial,
    Vowel,
    Final,
}

/// Which syllables `font compose --hangul` composes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SyllableSet {
    /// The 2,350 of KS X 1001, which are the syllables that Korean text uses.
    #[default]
    Common,
    /// All 11,172, including the old and rare ones.
    All,
    /// The old Hangul blocks: every leading consonant of Hangul Jamo
    /// Extended-A with every vowel of Hangul Jamo Extended-B.
    Old,
}

impl SyllableSet {
    /// Read `common`, `all` or `old`.
    pub fn parse(text: &str) -> Result<SyllableSet> {
        match text.trim() {
            "common" | "" => Ok(SyllableSet::Common),
            "all" => Ok(SyllableSet::All),
            "old" => Ok(SyllableSet::Old),
            other => Err(Error::new(
                ErrorCode::Validation,
                format!("`{other}` is not a set of Hangul syllables"),
            )
            .with_detail("set", other)
            .with_hint(
                "Use common (the 2,350 syllables of KS X 1001 that Korean text uses), all \
                 (every one of the 11,172) or old (the old-Hangul blocks of the Extended-A \
                 leading consonants and Extended-B vowels).",
            )),
        }
    }

    /// The syllables of the set, in code point order.
    pub fn syllables(self) -> Vec<char> {
        match self {
            SyllableSet::Common => common_syllables(),
            SyllableSet::All => (u32::from(FIRST)..=u32::from(LAST))
                .filter_map(char::from_u32)
                .collect(),
            SyllableSet::Old => Vec::new(),
        }
    }

    /// Every row of the set: the jamo of the syllable, the glyph to compose it
    /// into, and the code point of the syllable when it has one (an old Hangul
    /// block has none). Modern syllables are named by their code point; an old
    /// block is named after its jamo.
    pub fn rows(self) -> Vec<(Jamo, String, Option<char>)> {
        match self {
            SyllableSet::Common => common_syllables()
                .into_iter()
                .filter_map(|ch| decompose(ch).map(|jamo| (jamo, glyph_name_for(ch), Some(ch))))
                .collect(),
            SyllableSet::All => (u32::from(FIRST)..=u32::from(LAST))
                .filter_map(char::from_u32)
                .filter_map(|ch| decompose(ch).map(|jamo| (jamo, glyph_name_for(ch), Some(ch))))
                .collect(),
            SyllableSet::Old => old_blocks(),
        }
    }
}

/// The old Hangul blocks: a leading consonant of Hangul Jamo Extended-A and a
/// vowel of Hangul Jamo Extended-B, with no final. Each block is a glyph named
/// after its jamo (`hangul-A960-D7B0`), because old Hangul has no precomposed
/// syllable to name it after.
pub fn old_blocks() -> Vec<(Jamo, String, Option<char>)> {
    let mut out = Vec::with_capacity(
        (OLD_L_LAST - OLD_L_FIRST + 1) as usize * (OLD_V_LAST - OLD_V_FIRST + 1) as usize,
    );
    for l in OLD_L_FIRST..=OLD_L_LAST {
        let Some(initial) = char::from_u32(l) else {
            continue;
        };
        for v in OLD_V_FIRST..=OLD_V_LAST {
            let Some(vowel) = char::from_u32(v) else {
                continue;
            };
            let jamo = Jamo {
                initial,
                vowel,
                last: None,
            };
            out.push((jamo, format!("hangul-{l:04X}-{v:04X}"), None));
        }
    }
    out
}

/// The 2,350 syllables of KS X 1001, in code point order.
pub fn common_syllables() -> Vec<char> {
    KS_X_1001
        .lines()
        .filter(|l| !l.starts_with('#'))
        .flat_map(str::chars)
        .filter(|c| is_syllable(*c))
        .collect()
}

/// One jamo placed in a syllable.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PlacedJamo {
    pub role: JamoRole,
    /// The conjoining jamo (ᄒ U+1112).
    pub jamo: char,
    pub code_point: String,
    /// The glyph placed: the jamo's own glyph, or a form drawn for the layout.
    pub glyph: String,
    /// Whether a form drawn for the layout was used (`uni1100.beside`), instead
    /// of the squeezed jamo.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub form: bool,
    /// How much the skeleton was scaled across and down.
    pub scale: [f64; 2],
    /// The affine that places the part, as its component stores it.
    pub transform: [f64; 6],
}

/// One syllable that was composed, or not, and why: a row of `font compose --hangul`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Syllable {
    pub glyph: String,
    /// The character of the syllable; an old Hangul block has none.
    #[serde(rename = "char", default, skip_serializing_if = "Option::is_none")]
    pub ch: Option<char>,
    /// Its code point, as `U+D55C`; an old Hangul block has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code_point: Option<String>,
    /// Its jamo, initial first (한: ᄒ ᅡ ᆫ), as `structure` stores them.
    pub structure: String,
    pub layout: Layout,
    pub status: ComposeStatus,
    /// The glyph was not in the font, and the same change adds it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub added: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<PlacedJamo>,
    /// The jamo that the font lacks, each with the command that adds it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub missing: Vec<MissingPart>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

/// What is measured on a jamo glyph and kept for a run: the measure of its
/// skeleton, and its ink as points (to read the corner of a mixed vowel).
#[derive(Debug, Clone)]
struct Measured {
    measure: PartMeasure,
    lines: Vec<Vec<Point>>,
}

/// The jamo measured so far, by glyph name, so that a run over thousands of
/// syllables measures each jamo once.
#[derive(Debug, Default)]
pub struct Measures {
    by_glyph: HashMap<String, Option<Measured>>,
    chosen: HashMap<(char, JamoRole, Layout), Chosen>,
}

type Chosen = std::result::Result<(String, bool), MissingPart>;

impl Measures {
    fn get(&mut self, font: &Font, name: &str) -> Result<Option<&Measured>> {
        if !self.by_glyph.contains_key(name) {
            let measured = match font.glyphs.get(name) {
                Some(g) => measure(font, g)?,
                None => None,
            };
            self.by_glyph.insert(name.to_owned(), measured);
        }
        Ok(self.by_glyph.get(name).and_then(Option::as_ref))
    }

    fn choose(&mut self, font: &Font, jamo: char, role: JamoRole, layout: Layout) -> Chosen {
        self.chosen
            .entry((jamo, role, layout))
            .or_insert_with(|| choose(font, jamo, role, layout))
            .clone()
    }
}

fn measure(font: &Font, glyph: &Glyph) -> Result<Option<Measured>> {
    let Some(measure) = measure_part(font, glyph)? else {
        return Ok(None);
    };
    let mut lines = Vec::new();
    for path in skeleton_paths(font, glyph)? {
        let mut line: Vec<Point> = Vec::new();
        kurbo::flatten(path.iter(), 2.0, |el| match el {
            PathEl::MoveTo(p) => {
                if line.len() > 1 {
                    lines.push(std::mem::take(&mut line));
                }
                line.clear();
                line.push(p);
            }
            PathEl::LineTo(p) => line.push(p),
            PathEl::ClosePath => {
                if let Some(first) = line.first().copied() {
                    line.push(first);
                }
            }
            _ => {}
        });
        if line.len() > 1 {
            lines.push(line);
        }
    }
    Ok(Some(Measured { measure, lines }))
}

/// Whether a glyph draws anything.
fn drawn(g: &Glyph) -> bool {
    !g.strokes.is_empty() || !g.components.is_empty() || !g.shapes.is_empty()
}

/// Whether `name` is a form of a jamo drawn for a layout (`uni1100.beside`,
/// `uni116A.final`). Such a form is reached by composing syllables (see
/// [`choose`]), not by a code point of its own.
pub(crate) fn is_layout_form(font: &Font, name: &str) -> bool {
    let Some((base, layout)) = name.rsplit_once('.') else {
        return false;
    };
    let layouts = [
        Layout::Beside,
        Layout::BesideFinal,
        Layout::Above,
        Layout::AboveFinal,
        Layout::Corner,
        Layout::CornerFinal,
    ];
    (layout == "final" || layouts.iter().any(|l| l.name() == layout))
        && font.glyphs.get(base).is_some_and(|g| {
            g.unicodes
                .iter()
                .any(|c| ('\u{1100}'..='\u{11FF}').contains(c))
        })
}

/// The glyph that a jamo takes in `layout` as `role`, and whether it is a
/// form drawn for that layout.
fn choose(
    font: &Font,
    jamo: char,
    role: JamoRole,
    layout: Layout,
) -> std::result::Result<(String, bool), MissingPart> {
    let base = glyph_for_char(font, jamo)
        .filter(|g| drawn(g))
        .ok_or_else(|| missing_part(jamo, em_width(font, None)))?;
    let names: Vec<String> = match role {
        JamoRole::Initial => vec![
            format!("{}.{}", base.name, layout.name()),
            format!("{}.{}", base.name, layout.family()),
        ],
        JamoRole::Vowel if layout.has_final() => vec![format!("{}.final", base.name)],
        _ => Vec::new(),
    };
    for name in names {
        if font.glyphs.get(&name).is_some_and(drawn) {
            return Ok((name, true));
        }
    }
    Ok((base.name.clone(), false))
}

/// How much more a jamo may be scaled one way than the other. A final ㅇ
/// flattens to an oval more than twice as wide as tall, which is how a final
/// looks, and the strokes of a vowel stretch freely. An initial stays nearer
/// to its own shape, so ㅇ over ㅢ stays round.
const STRETCH: f64 = 2.6;
const INITIAL_STRETCH: f64 = 1.25;
/// Over a horizontal vowel, an initial lies wide and low, as the ㄱ of 곡 does.
const ABOVE_STRETCH: f64 = 2.0;

/// Fit the bounds of a skeleton into `slot`, centred, filling the slot as far
/// as `stretch` allows. A jamo with no width (ㅣ) or no height (ㅡ) keeps its
/// other scale.
fn fit(measure: &PartMeasure, slot: Rect, stretch: f64) -> (Affine, [f64; 2]) {
    let b = measure.rect();
    let thin_x = b.width() < 1.0;
    let thin_y = b.height() < 1.0;
    let mut sx = slot.width() / b.width().max(1.0);
    let mut sy = slot.height() / b.height().max(1.0);
    if thin_x {
        sx = sy;
    }
    if thin_y {
        sy = sx;
    }
    sx = sx.min(sy * stretch);
    sy = sy.min(sx * stretch);
    let scaled = Affine::scale_non_uniform(sx, sy);
    let bounds = scaled.transform_rect_bbox(b);
    let (dx, dy) = (
        slot.center().x - bounds.center().x,
        slot.center().y - bounds.center().y,
    );
    (Affine::translate((dx, dy)) * scaled, [sx, sy])
}

/// The fraction of the height of the face that a final of two stacked bars
/// (ㅁ ㄷ ㅇ) takes at the foot. One more bar (ㅎ ㄹ ㅌ) adds to it, and one
/// fewer bar (ㄱ ㄴ) takes away from it.
/// The share of the room above the final that the initial keeps under a
/// horizontal vowel, whatever the pen.
const ABOVE_INITIAL_SHARE: f64 = 0.4;
/// The white between a horizontal vowel's stem and the initial over it, in
/// pens, beside [`GAP_OVER_STEM`]: the two inks' half widths, a little less.
const ABOVE_GAP_PEN: f64 = 0.7;
const FINAL_SHARE: f64 = 0.25;
const FINAL_PER_BAR: f64 = 0.035;
/// How far in from each side of the face a final stands, as a fraction of
/// the width.
const FINAL_INSET: f64 = 0.06;
/// Beside a vertical vowel with no final, the initial stands this far up from
/// the foot of the face and this far down from its top (as fractions of the
/// height). This puts it at the middle of the vowel, a little high, as in 가.
const BESIDE_FOOT: f64 = 0.16;
const BESIDE_HEAD: f64 = 0.04;
/// The white space between two jamo, side by side and stacked, as fractions
/// of the em: about the width of a stem at a regular weight.
const GAP_ACROSS: f64 = 0.085;
const GAP_DOWN: f64 = 0.06;
/// Over a horizontal vowel, the initial meets the end of the short stem of the
/// vowel, not a stroke along it, so less white space is needed.
const GAP_OVER_STEM: f64 = 0.035;
/// Above a horizontal vowel, the initial stands this far in from each side,
/// and the vowel this far (as fractions of the width).
const ABOVE_INSET: f64 = 0.17;
const VOWEL_INSET: f64 = 0.03;

/// A syllable laid out, with each jamo placed.
#[derive(Debug, Clone, PartialEq)]
pub struct SyllableLayout {
    pub layout: Layout,
    pub parts: Vec<PlacedJamo>,
}

impl SyllableLayout {
    /// The parts as the syllable places them: live components.
    pub fn components(&self) -> Vec<Component> {
        self.parts
            .iter()
            .map(|p| Component {
                base: p.glyph.clone(),
                transform: p.transform,
            })
            .collect()
    }
}

/// What stops a layout: jamo that the font lacks, or an error.
#[derive(Debug, Clone)]
pub enum Stopped {
    Missing(Vec<MissingPart>),
    Error(Error),
}

impl From<Error> for Stopped {
    fn from(e: Error) -> Self {
        Stopped::Error(e)
    }
}

fn rounded(v: [f64; 6]) -> [f64; 6] {
    v.map(|v| (v * 1000.0).round() / 1000.0)
}

/// Lay out a syllable of `jamo` for a glyph drawn with `pen` on the em of
/// `host` (or of a new glyph).
pub fn lay_out(
    font: &Font,
    host: Option<&Glyph>,
    pen: f64,
    jamo: &Jamo,
    measures: &mut Measures,
) -> std::result::Result<SyllableLayout, Stopped> {
    let layout = Layout::of(jamo);
    let mut missing = Vec::new();
    let mut take = |c: char, role: JamoRole| match measures.choose(font, c, role, layout) {
        Ok(chosen) => Some(chosen),
        Err(m) => {
            missing.push(m);
            None
        }
    };
    let initial = take(jamo.initial, JamoRole::Initial);
    let vowel = take(jamo.vowel, JamoRole::Vowel);
    let last = jamo.last.map(|t| take(t, JamoRole::Final));
    let (Some(initial), Some(vowel), Some(last)) =
        (initial, vowel, last.map_or(Some(None), |t| t.map(Some)))
    else {
        return Err(Stopped::Missing(missing));
    };

    let face = face_of(font, host, pen).rect;
    let (w, h) = (face.width(), face.height());
    // Skeletons one pen apart would touch. The white space between jamo is a
    // pen more than that, a little less vertically than horizontally.
    let upm = f64::from(font.metrics.upm);
    let gap_x = pen + GAP_ACROSS * upm;
    let gap_y = pen + GAP_DOWN * upm;
    let mut parts = Vec::with_capacity(3);
    let mut place = |role: JamoRole,
                     c: char,
                     (glyph, form): &(String, bool),
                     slot: Rect,
                     measures: &mut Measures|
     -> std::result::Result<Option<Affine>, Stopped> {
        let Some(m) = measures.get(font, glyph)? else {
            return Err(Stopped::Error(nothing_drawn(c, glyph)));
        };
        let stretch = match (role, layout.family()) {
            (JamoRole::Initial, "above") => ABOVE_STRETCH,
            (JamoRole::Initial, _) => INITIAL_STRETCH,
            _ => STRETCH,
        };
        let (affine, scale) = fit(&m.measure, slot, stretch);
        parts.push(PlacedJamo {
            role,
            jamo: c,
            code_point: code_point(c),
            glyph: glyph.clone(),
            form: *form,
            scale: [
                (scale[0] * 1000.0).round() / 1000.0,
                (scale[1] * 1000.0).round() / 1000.0,
            ],
            transform: rounded(affine.as_coeffs()),
        });
        Ok(Some(affine))
    };

    // The final takes the foot of the face, and the rest stands above it.
    let mut upper = face;
    // A final with more stacked bars (ㅎ ㄹ ㅌ ㄻ) stands taller than one with
    // a single bar (ㄱ ㄴ), so that its bars keep their white space.
    let bars = match &last {
        Some((glyph, _)) => measures
            .get(font, glyph)?
            .map_or(1, |m| m.measure.horizontal),
        None => 1,
    };
    let final_share = (FINAL_SHARE + FINAL_PER_BAR * (bars.clamp(1, 4) as f64 - 2.0))
        .clamp(FINAL_SHARE - FINAL_PER_BAR, FINAL_SHARE + FINAL_PER_BAR);
    let final_slot = Rect::new(
        face.x0 + FINAL_INSET * w,
        face.y0,
        face.x1 - FINAL_INSET * w,
        face.y0 + final_share * h,
    );
    if last.is_some() {
        upper.y0 = final_slot.y1 + gap_y;
    }
    let vowel_measure = measures
        .get(font, &vowel.0)?
        .map(|m| m.measure.rect())
        .ok_or_else(|| Stopped::Error(nothing_drawn(jamo.vowel, &vowel.0)))?;
    let initial_slot = match vowel_shape(jamo.vowel) {
        VowelShape::Vertical => {
            // Make the vowel as wide as its drawing needs at the height of the room.
            let aspect = vowel_measure.width() / vowel_measure.height().max(1.0);
            let width = (aspect * upper.height()).clamp(0.14 * w, 0.42 * w);
            let slot = Rect::new(upper.x1 - width, upper.y0, upper.x1, upper.y1);
            place(JamoRole::Vowel, jamo.vowel, &vowel, slot, measures)?;
            let (foot, head) = if last.is_some() {
                (0.0, 0.0)
            } else {
                (BESIDE_FOOT, BESIDE_HEAD)
            };
            Rect::new(
                upper.x0,
                upper.y0 + foot * h,
                slot.x0 - gap_x,
                upper.y1 - head * h,
            )
        }
        VowelShape::Horizontal => {
            // Make the vowel as tall as its drawing needs across the room, and
            // less tall over a final.
            let aspect = vowel_measure.height() / vowel_measure.width().max(1.0);
            let room = upper.height() / h;
            // Never so flat that the short stem of the vowel stops showing past
            // its bar: ㅗ read as ㅡ is another syllable.
            let least = (0.06 * h).max(1.8 * pen);
            let height =
                (0.75 * aspect * upper.width() * room * room).clamp(least, (0.3 * h).max(least));
            // The initial keeps its share of the room above the final. The
            // vowel's least height and the white over its stem are both a
            // pen's worth, so under a heavy pen they would press the initial
            // into a blob (Bold 골 read as 올, 꼴 as 골).
            let gap = ABOVE_GAP_PEN * pen + GAP_OVER_STEM * upm;
            let height = height.min(upper.height() - ABOVE_INITIAL_SHARE * upper.height() - gap);
            let slot = Rect::new(
                upper.x0 + VOWEL_INSET * w,
                upper.y0,
                upper.x1 - VOWEL_INSET * w,
                upper.y0 + height,
            );
            place(JamoRole::Vowel, jamo.vowel, &vowel, slot, measures)?;
            Rect::new(
                upper.x0 + ABOVE_INSET * w,
                slot.y1 + gap,
                upper.x1 - ABOVE_INSET * w,
                upper.y1,
            )
        }
        VowelShape::Mixed => {
            let affine = place(JamoRole::Vowel, jamo.vowel, &vowel, upper, measures)?
                .unwrap_or(Affine::IDENTITY);
            let lines: Vec<Vec<Point>> = measures
                .get(font, &vowel.0)?
                .map(|m| {
                    m.lines
                        .iter()
                        .map(|l| l.iter().map(|p| affine * *p).collect())
                        .collect()
                })
                .unwrap_or_default();
            corner(&lines, upper, gap_x, gap_y, pen)
        }
    };
    place(
        JamoRole::Initial,
        jamo.initial,
        &initial,
        initial_slot,
        measures,
    )?;
    if let (Some(t), Some(chosen)) = (jamo.last, last.as_ref()) {
        place(JamoRole::Final, t, chosen, final_slot, measures)?;
    }
    // Initial, vowel, final: the order in which the syllable is read.
    parts.sort_by_key(|p| p.role as u8);
    Ok(SyllableLayout { layout, parts })
}

/// The corner that a mixed vowel placed as `lines` leaves for the initial in
/// `room`: left of its long stem (the leftmost stroke that runs most of the
/// height), and above its low strokes (whatever stands left of that stem).
fn corner(lines: &[Vec<Point>], room: Rect, gap_x: f64, gap_y: f64, pen: f64) -> Rect {
    let fallback = Rect::new(
        room.x0,
        room.y0 + 0.45 * room.height(),
        room.x0 + 0.6 * room.width(),
        room.y1,
    );
    // The long stem: the leftmost stroke that runs most of the height.
    let mut stem: Option<(f64, f64, f64)> = None;
    for line in lines {
        for pair in line.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let (dx, dy) = ((b.x - a.x).abs(), (b.y - a.y).abs());
            if dy > 0.45 * room.height() && dx < 0.2 * dy {
                let x = a.x.min(b.x);
                if stem.is_none_or(|(s, _, _)| x < s) {
                    stem = Some((x, a.y.min(b.y), a.y.max(b.y)));
                }
            }
        }
    }
    let Some((stem, foot, head)) = stem else {
        return fallback;
    };
    // The vertical part is every stroke that touches the stem (the bar of ㅓ
    // in ㅝ). The level part is the rest, and it stands below the initial.
    let touches = |line: &Vec<Point>| {
        line.iter()
            .any(|p| (p.x - stem).abs() <= pen && p.y >= foot - pen && p.y <= head + pen)
    };
    let low_top = lines
        .iter()
        .filter(|l| !touches(l))
        .flatten()
        .filter(|p| p.x < stem - pen * 0.5)
        .map(|p| p.y)
        .fold(f64::NEG_INFINITY, f64::max);
    if !low_top.is_finite() {
        return fallback;
    }
    let bottom = low_top + gap_y;
    // When a bar of the vertical part reaches left above that line, the
    // initial is kept clear of it.
    let right = lines
        .iter()
        .filter(|l| touches(l))
        .flatten()
        .filter(|p| p.y > bottom - pen)
        .map(|p| p.x)
        .fold(stem, f64::min)
        - gap_x;
    let slot = Rect::new(room.x0, bottom, right, room.y1);
    if slot.width() < 0.25 * room.width() || slot.height() < 0.2 * room.height() {
        return fallback;
    }
    slot
}

fn nothing_drawn(c: char, glyph: &str) -> Error {
    Error::new(
        ErrorCode::Validation,
        format!(
            "jamo {c} ({}) has nothing to place: `{glyph}` draws nothing yet",
            code_point(c)
        ),
    )
    .with_detail("part", glyph)
    .with_hint(format!(
        "Draw it first: loveletter glyph set-skeleton {glyph} --strokes <json>."
    ))
}

/// Compose `name` from `structure` (its jamo) on `font`. This is what
/// `Op::SetStructure` does with a Hangul structure.
pub(crate) fn compose_into(font: &mut Font, name: &str, structure: &str) -> Result<()> {
    let Some(jamo) = parse_structure(structure) else {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("`{structure}` is not the jamo of a Hangul syllable"),
        )
        .with_hint("Write the initial, vowel and final conjoining jamo, as 한 for 한."));
    };
    let host = font.glyph(name)?.clone();
    if host.baked {
        return Err(Error::new(
            ErrorCode::Validation,
            format!("glyph `{name}` is baked; its outline is the truth"),
        )
        .with_hint(format!("Run `glyph unbake {name}` first, then compose it.")));
    }
    let pen = font.pen_of(&host).width;
    let layout = match lay_out(font, Some(&host), pen, &jamo, &mut Measures::default()) {
        Ok(layout) => layout,
        Err(Stopped::Missing(missing)) => {
            return Err(Error::new(
                ErrorCode::Validation,
                format!(
                    "`{name}` cannot be composed: the font lacks {}",
                    missing_list(&missing)
                ),
            )
            .with_hint(missing.first().map(|m| m.hint.clone()).unwrap_or_default()));
        }
        Err(Stopped::Error(e)) => return Err(e),
    };
    let components = layout.components();
    let g = font.glyph_mut(name)?;
    g.strokes.clear();
    g.shapes.clear();
    g.components = components;
    g.structure = Some(jamo.text());
    if g.status == GlyphStatus::Placeholder {
        g.status = GlyphStatus::Designed;
    }
    crate::ops::reexpand(font, name)
}

/// The components that a layout would give a composed syllable now.
pub(crate) fn components_now(font: &Font, glyph: &Glyph, jamo: &Jamo) -> Option<Vec<Component>> {
    let pen = font.pen_of(glyph).width;
    lay_out(font, Some(glyph), pen, jamo, &mut Measures::default())
        .ok()
        .map(|l| l.components())
}

/// Compose one syllable `name` from `jamo`. This is what
/// `glyph compose <name> --ids 한` does, and also the Compose from Structure
/// sheet of the apps, which proposes the jamo that the syllable remembers. The
/// row is the Han row, with no parts listed: `glyph show` lists them.
pub(crate) fn compose_glyph(
    font: &Font,
    name: &str,
    jamo: &Jamo,
    redraw: bool,
) -> Result<crate::han_compose::Composition> {
    use crate::han_compose::{Composed, Composition};
    let ch = jamo.syllable();
    let text = jamo.text();
    let existing = font.glyphs.get(name);
    let mut composed = Composed {
        glyph: name.to_owned(),
        ch,
        code_point: ch.map(code_point),
        structure: text.clone(),
        status: ComposeStatus::Composed,
        added: false,
        boxy: false,
        parts: Vec::new(),
        missing: Vec::new(),
        notes: Vec::new(),
        hint: None,
    };
    if let Some(g) = existing {
        if g.baked {
            return Err(Error::new(
                ErrorCode::Validation,
                format!("glyph `{name}` is baked; its outline is the truth"),
            )
            .with_hint(format!("Run `glyph unbake {name}` first, then compose it.")));
        }
        if drawn_by_hand(g) && !redraw {
            composed.status = ComposeStatus::DrawnByHand;
            composed.hint = Some(format!(
                "`{name}` is drawn by hand and was left alone; pass --redraw to compose it from \
                 its jamo instead (undo brings the drawing back)."
            ));
            return Ok(Composition { composed, op: None });
        }
    }
    let advance = em_width(font, None);
    let host = existing
        .cloned()
        .unwrap_or_else(|| Glyph::new(name, ch.into_iter().collect(), advance));
    let pen = font.pen_of(&host).width;
    let layout = match lay_out(font, Some(&host), pen, jamo, &mut Measures::default()) {
        Ok(layout) => layout,
        Err(Stopped::Missing(missing)) => {
            composed.status = ComposeStatus::MissingParts;
            composed.hint = Some(format!(
                "`{name}` was not composed: the font lacks {}; add each (`missing` says how), \
                 then compose again.",
                missing_list(&missing)
            ));
            composed.missing = missing;
            return Ok(Composition { composed, op: None });
        }
        Err(Stopped::Error(e)) => return Err(e),
    };
    let components = layout.components();
    if let Some(g) = existing
        && g.structure.as_deref() == Some(text.as_str())
        && g.components == components
        && g.strokes.is_empty()
    {
        composed.status = ComposeStatus::Unchanged;
        return Ok(Composition { composed, op: None });
    }
    composed.added = existing.is_none();
    let set = Op::SetStructure {
        glyph: name.to_owned(),
        structure: Some(text.clone()),
    };
    let op = if existing.is_some() {
        set
    } else {
        Op::Batch {
            label: Some(format!("compose {name} from its jamo")),
            ops: vec![
                Op::AddGlyph {
                    name: name.to_owned(),
                    unicodes: ch.into_iter().collect(),
                    advance,
                },
                set,
            ],
        }
    };
    Ok(Composition {
        composed,
        op: Some(op),
    })
}

fn missing_list(missing: &[MissingPart]) -> String {
    missing
        .iter()
        .map(|m| format!("{} ({})", m.ch, m.code_point))
        .collect::<Vec<_>>()
        .join(", ")
}

/// What `font compose --hangul` would do: one batch for every syllable that it
/// composes (one undo step) and a row for each syllable.
#[derive(Debug, Clone, PartialEq)]
pub struct HangulComposition {
    pub set: SyllableSet,
    pub op: Option<Op>,
    pub syllables: Vec<Syllable>,
}

impl HangulComposition {
    /// How many rows have `status`.
    pub fn count(&self, status: ComposeStatus) -> usize {
        self.syllables.iter().filter(|s| s.status == status).count()
    }

    /// How many syllables were laid out in each layout, composed or unchanged.
    pub fn layouts(&self) -> BTreeMap<&'static str, usize> {
        let mut out = BTreeMap::new();
        for s in self
            .syllables
            .iter()
            .filter(|s| matches!(s.status, ComposeStatus::Composed | ComposeStatus::Unchanged))
        {
            *out.entry(s.layout.name()).or_insert(0) += 1;
        }
        out
    }

    /// The forms drawn for a layout that were used, with how many syllables
    /// used each.
    pub fn forms(&self) -> BTreeMap<String, usize> {
        let mut out = BTreeMap::new();
        for p in self
            .syllables
            .iter()
            .flat_map(|s| &s.parts)
            .filter(|p| p.form)
        {
            *out.entry(p.glyph.clone()).or_insert(0) += 1;
        }
        out
    }

    /// The jamo that the font lacks, each listed once.
    pub fn missing(&self) -> Vec<MissingPart> {
        let mut out: Vec<MissingPart> = Vec::new();
        for m in self.syllables.iter().flat_map(|s| &s.missing) {
            if !out.iter().any(|o| o.ch == m.ch) {
                out.push(m.clone());
            }
        }
        out.sort_by_key(|m| m.ch);
        out
    }
}

/// Compose every syllable of `set` on `font`. Each syllable is added where the
/// font lacks it, and composed from its jamo. A syllable already composed the
/// same way is left as it is. A syllable drawn by hand is left alone unless
/// `redraw` is set. The syllables do not depend on each other, so each one is
/// laid out on the font as it is.
pub fn compose_hangul(font: &Font, set: SyllableSet, redraw: bool) -> Result<HangulComposition> {
    let advance = em_width(font, None);
    let mut measures = Measures::default();
    let mut composed: Vec<Glyph> = Vec::new();
    let mut syllables = Vec::new();
    // Find the glyph of each syllable once, instead of walking the font for each syllable.
    let mut by_char: HashMap<char, &Glyph> = HashMap::new();
    for g in font.ordered_glyphs() {
        for c in g.unicodes.iter().filter(|c| is_syllable(**c)) {
            by_char.entry(*c).or_insert(g);
        }
    }
    for (jamo, name, ch) in set.rows() {
        let existing = match ch {
            Some(ch) => by_char.get(&ch).copied().or_else(|| font.glyphs.get(&name)),
            None => font.glyphs.get(&name),
        };
        let mut row = Syllable {
            glyph: name.clone(),
            ch,
            code_point: ch.map(code_point),
            structure: jamo.text(),
            layout: Layout::of(&jamo),
            status: ComposeStatus::Composed,
            added: existing.is_none(),
            parts: Vec::new(),
            missing: Vec::new(),
            hint: None,
        };
        if let Some(g) = existing {
            if g.baked {
                row.status = ComposeStatus::DrawnByHand;
                row.hint = Some(format!(
                    "`{name}` is baked; run `glyph unbake {name}` to compose it."
                ));
                syllables.push(row);
                continue;
            }
            if drawn_by_hand(g) && !redraw {
                row.status = ComposeStatus::DrawnByHand;
                row.hint = Some(format!(
                    "`{name}` is drawn by hand and was left alone; pass --redraw to compose it \
                     from its jamo (undo brings the drawing back)."
                ));
                syllables.push(row);
                continue;
            }
        }
        let host = existing
            .cloned()
            .unwrap_or_else(|| Glyph::new(name.as_str(), ch.into_iter().collect(), advance));
        let pen = font.pen_of(&host).width;
        let layout = match lay_out(font, Some(&host), pen, &jamo, &mut measures) {
            Ok(layout) => layout,
            Err(Stopped::Missing(missing)) => {
                row.status = ComposeStatus::MissingParts;
                row.added = false;
                row.hint = Some(format!(
                    "{} was not composed: the font lacks {}; add each (`missing` says how), \
                     then compose again.",
                    ch.map_or_else(|| name.clone(), String::from),
                    missing_list(&missing)
                ));
                row.missing = missing;
                syllables.push(row);
                continue;
            }
            Err(Stopped::Error(e)) => return Err(e),
        };
        let components = layout.components();
        row.parts = layout.parts;
        if let Some(g) = existing
            && g.structure.as_deref() == Some(row.structure.as_str())
            && g.components == components
            && g.strokes.is_empty()
        {
            row.status = ComposeStatus::Unchanged;
            syllables.push(row);
            continue;
        }
        // The syllable as composing leaves it; it is drawn below, all at once.
        let mut glyph = host;
        glyph.strokes.clear();
        glyph.shapes.clear();
        glyph.components = components;
        glyph.structure = Some(row.structure.clone());
        if glyph.status == GlyphStatus::Placeholder {
            glyph.status = GlyphStatus::Designed;
        }
        composed.push(glyph);
        syllables.push(row);
    }
    // The outline of each syllable depends only on its jamo, so the outlines
    // are drawn in parallel. The change then places each one whole.
    let drawn: Vec<Glyph> = {
        use rayon::prelude::*;
        composed
            .into_par_iter()
            .map(|mut g| {
                g.outline =
                    crate::expand::expand_in(font, &g, &crate::expand::ExpandOptions::default())?;
                Ok(g)
            })
            .collect::<Result<Vec<_>>>()?
    };
    let op = (!drawn.is_empty()).then(|| Op::Batch {
        label: Some(format!("compose {} Hangul syllables", drawn.len())),
        ops: drawn
            .into_iter()
            .map(|glyph| Op::RestoreGlyph { glyph })
            .collect(),
    });
    Ok(HangulComposition { set, op, syllables })
}

// Why not the CLI or the UI: Unicode's syllable arithmetic and the KS X 1001 list are facts
// that hold without a font. The CLI tests check everything that is composed from them.
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn syllables_decompose_by_unicode_arithmetic() {
        let han = decompose('한').unwrap();
        assert_eq!(han.text(), "\u{1112}\u{1161}\u{11AB}");
        assert_eq!(han.syllable(), Some('한'));
        assert_eq!(decompose('가').unwrap().last, None);
        assert_eq!(decompose('힣').unwrap().syllable(), Some('힣'));
        assert!(decompose('a').is_none());
        assert_eq!(parse_structure("\u{1112}\u{1161}\u{11AB}"), Some(han));
        assert!(parse_structure("⿰日月").is_none());
        assert_eq!(Layout::of(&decompose('과').unwrap()), Layout::Corner);
        assert_eq!(Layout::of(&decompose('곡').unwrap()), Layout::AboveFinal);
    }

    #[test]
    fn the_common_set_is_ks_x_1001() {
        let common = common_syllables();
        assert_eq!(common.len(), 2350);
        assert!(common.windows(2).all(|w| w[0] < w[1]));
        // 똠 is famously left out of KS X 1001; `all` has it.
        assert!(common.contains(&'한') && !common.contains(&'똠'));
        assert_eq!(SyllableSet::All.syllables().len(), 11172);
    }
}
