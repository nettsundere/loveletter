//! The structure of a Han character. This module covers three things:
//!
//! - reading an ideographic description sequence (⿰氵每, ⿱口⿰口口) into a
//!   tree of parts;
//! - the position form that each part takes in its slot (氵 for 水 on the
//!   left);
//! - the layout that turns the tree into placements, in em units, taking the
//!   pen into account.
//!
//! The rules are the ones that a Hei face follows. The defaults are the
//! shares that an earlier hand-tuned build (readable-han) settled on:
//!
//! - **Shares.** Side by side (⿰ ⿲), each part's width follows its natural
//!   width and its vertical density (how many stems a line across it
//!   meets). A radical drawn narrow stays narrow (氵 about 0.27 of the
//!   width, 亻 0.29, 扌 0.33). Two full characters squeezed together split
//!   the width by how much ink each has to fit. Stacked parts (⿱ ⿳) work
//!   the same way, by height and horizontal density (宀 about 0.32 of the
//!   height, 艹 0.28, 心 below 0.35).
//! - **Gaps.** The slots of the parts stand a gap apart, measured in pen
//!   widths. Across, the gap is 1.25 pens plus up to 0.2 for density (110
//!   units at an 80 pen). Down, it is 1.0 plus up to 0.2 (90). The white
//!   between parts is then less than the white between characters, so a
//!   character holds together on the line.
//! - **White between the ink.** The ink reaches beyond each skeleton, so
//!   two stacked parts that both reach the edge of their slots kept only 0
//!   to 0.2 of a pen of white between their ink. The layout measures the
//!   white between the ink of each two neighbours. Where the white is short,
//!   it widens that gap by what is missing and lays the parts out again.
//!   Stacked parts keep a pen of white, plus up to 0.2 for density. Parts
//!   side by side keep a quarter of a pen, plus up to 0.2. Parts that
//!   already stand clear keep their places.
//! - **Enclosures.** The outer part fills the slot. Inside a frame whose
//!   strokes stand at the slot's edge (囗 门 凵 匚), the inner part takes a
//!   box a gap inside them, and a fixed share in from an open side (门 holds
//!   its part in the upper middle). A part wrapped from a corner (疒 广 气
//!   辶) takes the room that the outer part's drawing leaves: it stands
//!   below the outer part's bar and above its floor as a part stands in a
//!   stack, beside its wall as a part stands in a row, and reaches the
//!   slot's edge on its two open sides. A bar drawn higher in 疒 gives the
//!   part under it more room. On each closed side, the layout then
//!   measures the white between the ink of the two parts and moves the
//!   inner part in where it is short: below a bar, a pen of white, as in a
//!   stack; beside a stem, a quarter of a pen, as in a row.
//! - **Parts made of parts.** A base drawn from parts side by side (the
//!   template's 阿 is 阝 and 可) loses the white between them when it is
//!   squeezed into a slot: the gap shrinks with the part, and the pen does
//!   not. Where the squeeze takes more than a tenth of a pen of that white,
//!   the layout places those parts one by one in the part's box, each a
//!   little narrower, and widens the gap between them by what is missing.
//! - **Optical.** The centre of gravity of each part's ink, not its bounding
//!   box, goes to the centre of its slot, within the slack that the slot
//!   allows. A fully enclosed character (⿴, 国 回) is drawn 6 % smaller,
//!   because a box looks larger than an open character of the same face. The
//!   composed face stays in the 字面 band: 92 % of the em, including the
//!   pen's ink.
//! - **Forms.** A part drawn for its position (a position form) is placed
//!   at the size that it was drawn, never larger, and takes that much of the
//!   slot (the template's 氵 is 230 units wide at full height, so 海 gives
//!   it three tenths). It is made smaller only where the slot across it
//!   requires, uniformly, with up to 15 % of stretch. Beside narrow radicals
//!   only (至 beside 阝 in 郅), the form of a whole character grows across
//!   to fill its slot, up to twice its width. A base squeezed in for
//!   lack of a form is stretched to fill what the forms leave. It is never
//!   stretched more than twice as much one way as the other, so a 口 on the
//!   left stays a box, not a post, and the layout reports that a form would
//!   look better. Where the forms leave a base too little width for that
//!   (鸟 beside 行's left form in 鸻), each form gives up width, as far as
//!   its 15 % of stretch keeps its height. In a row of three parts (撤 is 扌,
//!   育 and 攵), a part may be three times taller than wide, and more where
//!   it has more bars than stems, so the middle part keeps the height of its
//!   neighbours.
//!
//! What this module measures (the centre of gravity, the density, the
//! skeleton bounds) is `pub`, so the evenness measures can read the same
//! numbers.

use kurbo::{Affine, BezPath, ParamCurve, PathEl, Point, Rect, Shape};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::model::{Component, Font, Glyph, Position, glyph_name_for};
use crate::parts::Drawing;
use crate::{Error, ErrorCode, Result};

/// The version of the layout rule, the code in this module that turns a
/// structure into placed parts. We raise it whenever a change to that code
/// moves the parts of a character composed from the same structure. Each
/// composed character keeps the version that laid it out
/// (`Glyph::layout_engine`). `font review` counts the characters laid out by
/// an older version, and `glyph compose --stale` lays them out again.
///
/// - 1: stacked parts keep a pen of white between their ink, and parts side
///   by side a quarter of a pen.
/// - 2: four changes, each of which moves parts:
///   - an enclosed part keeps a pen of white below a closed top and above a
///     closed bottom (国 区, the part under 广's bar), and a quarter of a pen
///     beside a stem (the 㐅 of 区 touched the stem of 匚);
///   - a squeezed part made of parts side by side (阿 in 啊) is drawn as
///     those parts, set apart again where the squeeze took their white;
///   - a whole character's position form grows across to fill its slot
///     beside a narrow radical (至 beside 阝 in 郅);
///   - in a row of three parts (撤 轍), a part may be stretched three times
///     taller than wide, or more where it has more bars than stems, and a
///     part in the middle of a character does not give way as a radical on
///     the left does.
/// - 3: three changes, each of which moves parts:
///   - a part wrapped from a corner (疒 广 气 辶) takes the room that the
///     outer part's drawing leaves, read from its bar, floor and wall, and
///     reaches the slot's edge on its open sides (see `room_from_ink`); the
///     white check reads a bar only where it lies over the part, so the
///     rising tail of 辶 beside 进's 井 no longer lifts it; a whole
///     character wrapping from the upper right (頃 in 潁) keeps engine 2's
///     place for its part;
///   - a whole character's position form beside narrow radicals grows to
///     twice its width, not 1.6 times (部 都);
///   - position forms give up width to a base beside them that would be
///     squeezed past its stretch (鸟 beside 行's left form in 鸻).
pub const LAYOUT_ENGINE: u32 = 3;

/// An ideographic description operator, U+2FF0 to U+2FFF.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Operator {
    /// ⿰ U+2FF0: two parts side by side.
    LeftToRight,
    /// ⿱ U+2FF1: two parts stacked.
    AboveToBelow,
    /// ⿲ U+2FF2: three parts side by side.
    LeftToMiddleAndRight,
    /// ⿳ U+2FF3: three parts stacked.
    AboveToMiddleAndBelow,
    /// ⿴ U+2FF4: a part inside another on every side (国).
    FullSurround,
    /// ⿵ U+2FF5: surrounded from above (同 问).
    SurroundFromAbove,
    /// ⿶ U+2FF6: surrounded from below (凶).
    SurroundFromBelow,
    /// ⿷ U+2FF7: surrounded from the left (区 医).
    SurroundFromLeft,
    /// ⿸ U+2FF8: surrounded from the upper left (厂 广 疒 尸).
    SurroundFromUpperLeft,
    /// ⿹ U+2FF9: surrounded from the upper right (勹 气 戈).
    SurroundFromUpperRight,
    /// ⿺ U+2FFA: surrounded from the lower left (辶 走 廴).
    SurroundFromLowerLeft,
    /// ⿻ U+2FFB: two parts overlaid.
    Overlaid,
    /// ⿼ U+2FFC: surrounded from the right.
    SurroundFromRight,
    /// ⿽ U+2FFD: surrounded from the lower right.
    SurroundFromLowerRight,
    /// ⿾ U+2FFE: one part mirrored left to right.
    HorizontalReflection,
    /// ⿿ U+2FFF: one part turned half round.
    Rotation,
}

impl Operator {
    /// Every operator, in code point order.
    pub const ALL: [Operator; 16] = [
        Operator::LeftToRight,
        Operator::AboveToBelow,
        Operator::LeftToMiddleAndRight,
        Operator::AboveToMiddleAndBelow,
        Operator::FullSurround,
        Operator::SurroundFromAbove,
        Operator::SurroundFromBelow,
        Operator::SurroundFromLeft,
        Operator::SurroundFromUpperLeft,
        Operator::SurroundFromUpperRight,
        Operator::SurroundFromLowerLeft,
        Operator::Overlaid,
        Operator::SurroundFromRight,
        Operator::SurroundFromLowerRight,
        Operator::HorizontalReflection,
        Operator::Rotation,
    ];

    /// The operator that a character stands for, if it is one.
    pub fn from_char(c: char) -> Option<Operator> {
        let i = (c as u32).checked_sub(0x2FF0)? as usize;
        Operator::ALL.get(i).copied()
    }

    /// The operator's own character.
    pub fn symbol(self) -> char {
        let i = Operator::ALL
            .iter()
            .position(|o| *o == self)
            .unwrap_or_default();
        // Every operator is one of sixteen consecutive code points.
        char::from_u32(0x2FF0 + i as u32).unwrap_or('⿰')
    }

    /// How many parts the operator takes.
    pub fn arity(self) -> usize {
        match self {
            Operator::LeftToMiddleAndRight | Operator::AboveToMiddleAndBelow => 3,
            Operator::HorizontalReflection | Operator::Rotation => 1,
            _ => 2,
        }
    }

    /// The position that each of its parts takes, in order.
    pub fn positions(self) -> &'static [Position] {
        match self {
            Operator::LeftToRight => &[Position::Left, Position::Right],
            Operator::AboveToBelow => &[Position::Top, Position::Bottom],
            Operator::LeftToMiddleAndRight => &[Position::Left, Position::Middle, Position::Right],
            Operator::AboveToMiddleAndBelow => &[Position::Top, Position::Middle, Position::Bottom],
            Operator::Overlaid => &[Position::Outer, Position::Inner],
            Operator::HorizontalReflection | Operator::Rotation => &[Position::Outer],
            _ => &[Position::Outer, Position::Inner],
        }
    }

    /// Whether the parts stand side by side, stacked, or one inside the other.
    fn arrangement(self) -> Arrangement {
        match self {
            Operator::LeftToRight | Operator::LeftToMiddleAndRight => Arrangement::Across,
            Operator::AboveToBelow | Operator::AboveToMiddleAndBelow => Arrangement::Down,
            _ => Arrangement::Nested,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Arrangement {
    Across,
    Down,
    Nested,
}

/// One node of a structure: a part, or an operator over parts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Node {
    Part(char),
    Composite {
        operator: Operator,
        parts: Vec<Node>,
    },
}

impl Node {
    /// The parts of the tree, left to right as written.
    pub fn leaves(&self) -> Vec<char> {
        match self {
            Node::Part(c) => vec![*c],
            Node::Composite { parts, .. } => parts.iter().flat_map(Node::leaves).collect(),
        }
    }

    /// The node written back as a sequence.
    pub fn to_text(&self) -> String {
        match self {
            Node::Part(c) => c.to_string(),
            Node::Composite { operator, parts } => {
                let mut s = operator.symbol().to_string();
                for p in parts {
                    s.push_str(&p.to_text());
                }
                s
            }
        }
    }
}

/// A parsed ideographic description sequence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Structure {
    /// The sequence as written, trimmed.
    pub text: String,
    pub root: Node,
}

fn bad_structure(text: &str, message: String, hint: String) -> Error {
    Error::new(ErrorCode::Validation, message)
        .with_detail("structure", text)
        .with_hint(hint)
}

/// The operators written out, for a hint.
pub fn operators_line() -> String {
    Operator::ALL
        .iter()
        .map(|o| {
            format!(
                "{} ({} part{})",
                o.symbol(),
                o.arity(),
                if o.arity() == 1 { "" } else { "s" }
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

impl Structure {
    /// Read a sequence: an operator followed by as many parts as it takes,
    /// each a character or another such sequence. Spaces are skipped. A
    /// Kangxi radical (U+2F00–U+2FD5) stands for the ideograph that it is
    /// the radical of.
    pub fn parse(text: &str) -> Result<Structure> {
        let trimmed = text.trim();
        let chars: Vec<char> = trimmed.chars().filter(|c| !c.is_whitespace()).collect();
        if chars.is_empty() {
            return Err(bad_structure(
                trimmed,
                "the structure is empty".into(),
                "Write an operator and its parts, e.g. ⿰氵每 for 海.".into(),
            ));
        }
        let mut at = 0;
        let root = parse_node(&chars, &mut at, trimmed)?;
        if at < chars.len() {
            let rest: String = chars[at..].iter().collect();
            return Err(bad_structure(
                trimmed,
                format!(
                    "`{rest}` is left over after the structure `{}` is complete",
                    Node::to_text(&root)
                ),
                "An operator takes a fixed number of parts (⿰ and ⿱ two, ⿲ and ⿳ three); \
                 nest another operator to add more, e.g. ⿱口⿰口口 for 品."
                    .into(),
            ));
        }
        if let Node::Part(c) = root {
            return Err(bad_structure(
                trimmed,
                format!("`{c}` alone is a part, not a structure"),
                format!("Begin with an operator: {}.", operators_line()),
            ));
        }
        Ok(Structure {
            text: trimmed.to_owned(),
            root,
        })
    }

    /// The parts, left to right as written.
    pub fn parts(&self) -> Vec<char> {
        self.root.leaves()
    }
}

fn parse_node(chars: &[char], at: &mut usize, text: &str) -> Result<Node> {
    let Some(&c) = chars.get(*at) else {
        return Err(bad_structure(
            text,
            "the structure ends before every operator has its parts".into(),
            format!("Give each operator all its parts: {}.", operators_line()),
        ));
    };
    *at += 1;
    match Operator::from_char(c) {
        Some(operator) => {
            let mut parts = Vec::with_capacity(operator.arity());
            for _ in 0..operator.arity() {
                if *at >= chars.len() {
                    return Err(bad_structure(
                        text,
                        format!(
                            "{} takes {} parts, but only {} follow it",
                            operator.symbol(),
                            operator.arity(),
                            parts.len()
                        ),
                        format!(
                            "Give {} all {} parts, each a character or a nested structure.",
                            operator.symbol(),
                            operator.arity()
                        ),
                    ));
                }
                parts.push(parse_node(chars, at, text)?);
            }
            Ok(Node::Composite { operator, parts })
        }
        None => {
            if (0x2FF0..=0x2FFF).contains(&(c as u32)) || c.is_control() {
                return Err(bad_structure(
                    text,
                    format!("`{}` (U+{:04X}) is not an operator", c, c as u32),
                    format!("The operators are {}.", operators_line()),
                ));
            }
            Ok(Node::Part(kangxi_to_unified(c)))
        }
    }
}

/// One position form that the tool knows from Unicode's own blocks: the
/// form's code point, the ideograph that it is a form of, and its position.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KnownForm {
    pub form: char,
    pub of: char,
    pub position: Position,
    /// The simplified script's form (钅 for 金). It counts as a form where a
    /// structure writes it, but it never replaces the traditional base, whose
    /// characters keep their own form (鏅 takes 釒, not 钅).
    pub simplified: bool,
}

const fn known(form: char, of: char, position: Position) -> KnownForm {
    KnownForm {
        form,
        of,
        position,
        simplified: false,
    }
}

const fn simplified(form: char, of: char, position: Position) -> KnownForm {
    KnownForm {
        form,
        of,
        position,
        simplified: true,
    }
}

/// The position forms Unicode encodes: the CJK Radicals Supplement
/// (U+2E80–U+2EFF) and the unified ideographs that are the same forms, each
/// with the ideograph that it stands for. These are only code point facts;
/// a font extends them with `glyph position-form`.
pub const BUILT_IN_FORMS: &[KnownForm] = &[
    // 人: 亻 U+4EBB, ⺅ U+2E85.
    known('\u{4EBB}', '\u{4EBA}', Position::Left),
    known('\u{2E85}', '\u{4EBA}', Position::Left),
    // 刀: 刂 U+5202, ⺉ U+2E89 on the right; ⺈ U+2E88 on top.
    known('\u{5202}', '\u{5200}', Position::Right),
    known('\u{2E89}', '\u{5200}', Position::Right),
    known('\u{2E88}', '\u{5200}', Position::Top),
    // 小: ⺌ U+2E8C, ⺍ U+2E8D on top.
    known('\u{2E8C}', '\u{5C0F}', Position::Top),
    known('\u{2E8D}', '\u{5C0F}', Position::Top),
    // 心: 忄 U+5FC4, ⺖ U+2E96 on the left; ⺗ U+2E97, 㣺 U+38FA below.
    known('\u{5FC4}', '\u{5FC3}', Position::Left),
    known('\u{2E96}', '\u{5FC3}', Position::Left),
    known('\u{2E97}', '\u{5FC3}', Position::Bottom),
    known('\u{38FA}', '\u{5FC3}', Position::Bottom),
    // 手: 扌 U+624C, ⺘ U+2E98 on the left; 龵 U+9FB5 on top.
    known('\u{624C}', '\u{624B}', Position::Left),
    known('\u{2E98}', '\u{624B}', Position::Left),
    known('\u{9FB5}', '\u{624B}', Position::Top),
    // 攴: 攵 U+6535, ⺙ U+2E99 on the right.
    known('\u{6535}', '\u{6534}', Position::Right),
    known('\u{2E99}', '\u{6534}', Position::Right),
    // 水: 氵 U+6C35, ⺡ U+2EA1 on the left; 氺 U+6C3A, ⺢ U+2EA2 below.
    known('\u{6C35}', '\u{6C34}', Position::Left),
    known('\u{2EA1}', '\u{6C34}', Position::Left),
    known('\u{6C3A}', '\u{6C34}', Position::Bottom),
    known('\u{2EA2}', '\u{6C34}', Position::Bottom),
    // 火: 灬 U+706C, ⺣ U+2EA3 below.
    known('\u{706C}', '\u{706B}', Position::Bottom),
    known('\u{2EA3}', '\u{706B}', Position::Bottom),
    // 爪: 爫 U+722B, ⺤ U+2EA4, ⺥ U+2EA5 on top.
    known('\u{722B}', '\u{722A}', Position::Top),
    known('\u{2EA4}', '\u{722A}', Position::Top),
    known('\u{2EA5}', '\u{722A}', Position::Top),
    // 牛: 牜 U+725C, ⺧ U+2EA7 on the left.
    known('\u{725C}', '\u{725B}', Position::Left),
    known('\u{2EA7}', '\u{725B}', Position::Left),
    // 犬: 犭 U+72AD, ⺨ U+2EA8 on the left.
    known('\u{72AD}', '\u{72AC}', Position::Left),
    known('\u{2EA8}', '\u{72AC}', Position::Left),
    // 玉: 王 U+738B, ⺩ U+2EA9 on the left.
    known('\u{738B}', '\u{7389}', Position::Left),
    known('\u{2EA9}', '\u{7389}', Position::Left),
    // 示: 礻 U+793B, ⺭ U+2EAD on the left.
    known('\u{793B}', '\u{793A}', Position::Left),
    known('\u{2EAD}', '\u{793A}', Position::Left),
    // 竹: ⺮ U+2EAE on top.
    known('\u{2EAE}', '\u{7AF9}', Position::Top),
    // 糸: 纟 U+7E9F, ⺯ U+2EAF, ⺰ U+2EB0, 糹 U+7CF9 on the left. The
    // simplified forms here and under 言, 金 and 食 are named as such.
    simplified('\u{7E9F}', '\u{7CF8}', Position::Left),
    known('\u{2EAF}', '\u{7CF8}', Position::Left),
    simplified('\u{2EB0}', '\u{7CF8}', Position::Left),
    known('\u{7CF9}', '\u{7CF8}', Position::Left),
    // 网: 罒 U+7F52, ⺫ U+2EAB on top.
    known('\u{7F52}', '\u{7F51}', Position::Top),
    known('\u{2EAB}', '\u{7F51}', Position::Top),
    // 羊: ⺶ U+2EB6 on top.
    known('\u{2EB6}', '\u{7F8A}', Position::Top),
    // 老: 耂 U+8002, ⺹ U+2EB9 on top.
    known('\u{8002}', '\u{8001}', Position::Top),
    known('\u{2EB9}', '\u{8001}', Position::Top),
    // 肉: ⺼ U+2EBC on the left.
    known('\u{2EBC}', '\u{8089}', Position::Left),
    // 艸: 艹 U+8279, ⺾ U+2EBE, ⺿ U+2EBF, ⻀ U+2EC0 on top.
    known('\u{8279}', '\u{8278}', Position::Top),
    known('\u{2EBE}', '\u{8278}', Position::Top),
    known('\u{2EBF}', '\u{8278}', Position::Top),
    known('\u{2EC0}', '\u{8278}', Position::Top),
    // 衣: 衤 U+8864, ⻂ U+2EC2 on the left.
    known('\u{8864}', '\u{8863}', Position::Left),
    known('\u{2EC2}', '\u{8863}', Position::Left),
    // 襾: 覀 U+8980, ⻃ U+2EC3 on top.
    known('\u{8980}', '\u{897E}', Position::Top),
    known('\u{2EC3}', '\u{897E}', Position::Top),
    // 言: 讠 U+8BA0, ⻈ U+2EC8, 訁 U+8A01 on the left.
    simplified('\u{8BA0}', '\u{8A00}', Position::Left),
    simplified('\u{2EC8}', '\u{8A00}', Position::Left),
    known('\u{8A01}', '\u{8A00}', Position::Left),
    // 足: ⻊ U+2ECA on the left.
    known('\u{2ECA}', '\u{8DB3}', Position::Left),
    // 辵: 辶 U+8FB6, ⻌ U+2ECC, ⻍ U+2ECD, ⻎ U+2ECE around the lower left.
    known('\u{8FB6}', '\u{8FB5}', Position::Outer),
    known('\u{2ECC}', '\u{8FB5}', Position::Outer),
    known('\u{2ECD}', '\u{8FB5}', Position::Outer),
    known('\u{2ECE}', '\u{8FB5}', Position::Outer),
    // 邑: 阝 U+961D, ⻏ U+2ECF on the right.
    known('\u{961D}', '\u{9091}', Position::Right),
    known('\u{2ECF}', '\u{9091}', Position::Right),
    // 金: 钅 U+9485, ⻐ U+2ED0, 釒 U+91D2 on the left.
    simplified('\u{9485}', '\u{91D1}', Position::Left),
    simplified('\u{2ED0}', '\u{91D1}', Position::Left),
    known('\u{91D2}', '\u{91D1}', Position::Left),
    // 阜: 阝 U+961D, ⻖ U+2ED6 on the left.
    known('\u{961D}', '\u{961C}', Position::Left),
    known('\u{2ED6}', '\u{961C}', Position::Left),
    // 雨: ⻗ U+2ED7 on top.
    known('\u{2ED7}', '\u{96E8}', Position::Top),
    // 食: 饣 U+9963, ⻠ U+2EE0, 飠 U+98E0, ⻝ U+2EDD on the left.
    simplified('\u{9963}', '\u{98DF}', Position::Left),
    simplified('\u{2EE0}', '\u{98DF}', Position::Left),
    known('\u{98E0}', '\u{98DF}', Position::Left),
    known('\u{2EDD}', '\u{98DF}', Position::Left),
];

/// The Kangxi radicals (U+2F00 + number − 1) of the ideographs that the
/// built-in forms stand for, so that a sequence written with ⽔ (U+2F54)
/// means 水.
const KANGXI: &[(u32, char)] = &[
    (9, '\u{4EBA}'),
    (18, '\u{5200}'),
    (42, '\u{5C0F}'),
    (61, '\u{5FC3}'),
    (64, '\u{624B}'),
    (66, '\u{6534}'),
    (85, '\u{6C34}'),
    (86, '\u{706B}'),
    (87, '\u{722A}'),
    (93, '\u{725B}'),
    (94, '\u{72AC}'),
    (96, '\u{7389}'),
    (113, '\u{793A}'),
    (118, '\u{7AF9}'),
    (120, '\u{7CF8}'),
    (122, '\u{7F51}'),
    (123, '\u{7F8A}'),
    (125, '\u{8001}'),
    (130, '\u{8089}'),
    (140, '\u{8278}'),
    (145, '\u{8863}'),
    (146, '\u{897E}'),
    (149, '\u{8A00}'),
    (157, '\u{8DB3}'),
    (162, '\u{8FB5}'),
    (163, '\u{9091}'),
    (167, '\u{91D1}'),
    (170, '\u{961C}'),
    (173, '\u{96E8}'),
    (184, '\u{98DF}'),
];

/// The unified ideograph a Kangxi radical character stands for, where the
/// tool knows it; any other character is itself.
pub fn kangxi_to_unified(c: char) -> char {
    let code = c as u32;
    if !(0x2F00..=0x2FD5).contains(&code) {
        return c;
    }
    KANGXI
        .iter()
        .find(|(n, _)| 0x2F00 + n - 1 == code)
        .map(|(_, u)| *u)
        .unwrap_or(c)
}

/// The built-in forms of `base` at `position`, in table order. The forms of
/// the simplified script are left out (see [`KnownForm::simplified`]).
pub fn built_in_forms_of(base: char, position: Position) -> impl Iterator<Item = char> {
    BUILT_IN_FORMS
        .iter()
        .filter(move |k| k.of == base && k.position == position && !k.simplified)
        .map(|k| k.form)
}

/// What a character is the built-in form of, if it is one: (base, position).
pub fn built_in_form(form: char) -> Option<(char, Position)> {
    BUILT_IN_FORMS
        .iter()
        .find(|k| k.form == form)
        .map(|k| (k.of, k.position))
}

/// What a batch reads once about the font's parts, instead of reading every
/// glyph for each part of each character: which glyphs state themselves a
/// position form of which base (`glyph position-form`), and which glyph
/// carries each code point, each in the glyph order. A batch that lays
/// thousands of characters out (`font even`, `font compose`, a rebuild)
/// builds it at the start of each round with [`read_parts`] and reads it
/// through [`with_parts_read`]; a lone layout reads the font as before.
#[derive(Debug, Default)]
pub(crate) struct PartIndex {
    /// The glyphs that state themselves the form of a base at a position,
    /// first in the glyph order first.
    stated: HashMap<(String, Position), Vec<String>>,
    /// The first glyph in the glyph order that carries each code point.
    by_char: HashMap<char, String>,
}

/// Read `font`'s parts once, for [`with_parts_read`].
pub(crate) fn read_parts(font: &Font) -> std::sync::Arc<PartIndex> {
    let mut index = PartIndex::default();
    for g in font.ordered_glyphs() {
        if let Some(form) = &g.position_form {
            index
                .stated
                .entry((form.of.clone(), form.position))
                .or_default()
                .push(g.name.clone());
        }
        for c in &g.unicodes {
            index.by_char.entry(*c).or_insert_with(|| g.name.clone());
        }
    }
    std::sync::Arc::new(index)
}

thread_local! {
    /// The parts of one font, read once for the batch running on this
    /// thread, with the font that they were read from. A layout of another
    /// font on the same thread reads that font as before.
    static PARTS_READ: std::cell::RefCell<Option<(*const Font, std::sync::Arc<PartIndex>)>> =
        const { std::cell::RefCell::new(None) };
}

/// Run `f` with `index`, read from `font` by [`read_parts`], standing in for
/// the reads of every layout of `font` inside `f` on this thread. `font` is
/// borrowed for the whole of `f`, so it can neither change nor give its
/// place to another font while the index stands. The index is a snapshot:
/// a batch that adds a position form builds it again for its next round.
pub(crate) fn with_parts_read<T>(
    index: &std::sync::Arc<PartIndex>,
    font: &Font,
    f: impl FnOnce() -> T,
) -> T {
    with_parts_read_in(index, font as *const Font, f)
}

/// [`with_parts_read`] for a batch that changes the font between layouts:
/// `at` names the font without borrowing it, so `f` may lay characters out
/// into it. A layout changes no statement of a form and takes no code
/// point from a glyph, so the index read before it still holds.
pub(crate) fn with_parts_read_in<T>(
    index: &std::sync::Arc<PartIndex>,
    at: *const Font,
    f: impl FnOnce() -> T,
) -> T {
    let was = PARTS_READ.with(|p| p.replace(Some((at, index.clone()))));
    struct Restore(Option<(*const Font, std::sync::Arc<PartIndex>)>);
    impl Drop for Restore {
        fn drop(&mut self) {
            PARTS_READ.with(|p| *p.borrow_mut() = self.0.take());
        }
    }
    let _restore = Restore(was);
    f()
}

/// The index read for `font` on this thread, if a batch set one.
fn parts_read(font: &Font) -> Option<std::sync::Arc<PartIndex>> {
    PARTS_READ.with(|p| {
        p.borrow()
            .as_ref()
            .filter(|(of, _)| std::ptr::eq(*of, font))
            .map(|(_, index)| index.clone())
    })
}

/// The glyph that draws `c`: one that carries its code point, else the one
/// named for it.
pub fn glyph_for_char(font: &Font, c: char) -> Option<&Glyph> {
    // Look up the glyph named for the character (`uni6D77`) by name first.
    // In a Han font nearly every character has one, and reading every
    // glyph's code points for each part of each composed character took a
    // tenth of the time of a 22,000-glyph rebuild.
    if let Some(g) = font
        .glyphs
        .get(&glyph_name_for(c))
        .filter(|g| g.unicodes.contains(&c))
    {
        return Some(g);
    }
    // A batch has read who carries what once.
    if let Some(index) = parts_read(font) {
        return index
            .by_char
            .get(&c)
            .and_then(|name| font.glyphs.get(name))
            .or_else(|| font.glyphs.get(&glyph_name_for(c)));
    }
    // The code point carried under another name: read it from the map, not
    // from the glyph order. The glyph order looks every name up again;
    // composing 19,000 characters, each asked for before it existed, cost
    // 22,000 lookups per character. Where two glyphs carry the code point,
    // the first in the glyph order wins, as before.
    let mut carrying: Vec<&Glyph> = font
        .glyphs
        .values()
        .filter(|g| g.unicodes.contains(&c))
        .collect();
    if carrying.len() > 1 {
        let order = |name: &str| font.glyph_order.iter().position(|n| n == name);
        carrying.sort_by_key(|g| order(&g.name));
    }
    carrying
        .first()
        .copied()
        .or_else(|| font.glyphs.get(&glyph_name_for(c)))
}

/// The names that a position form of `base` can have in a font, in the order
/// in which composition looks for them: `<base>.<position>`, and the template's
/// own words for a top (`.roof`) or a stacked form (`.wide`).
pub fn form_names(base: &str, position: Position) -> Vec<String> {
    let mut names = vec![format!("{base}.{}", position.name())];
    match position {
        Position::Top => names.push(format!("{base}.roof")),
        Position::Bottom => {}
        _ => {}
    }
    if matches!(position, Position::Top | Position::Bottom) {
        names.push(format!("{base}.wide"));
    }
    names
}

/// The glyph that a part takes in a slot, and where it came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chosen {
    pub glyph: String,
    /// What was taken for the slot, in a sentence (`氵 U+6C35, the left form
    /// of 水`); `None` when the base itself is placed.
    pub form: Option<String>,
    /// The base is placed and squeezed, for lack of a form.
    pub squeezed: bool,
}

/// A part that the font does not draw: its code point and the glyph to
/// create.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct MissingPart {
    #[serde(rename = "char")]
    pub ch: char,
    pub code_point: String,
    pub glyph: String,
    /// The command that adds it, so that it can be drawn afterwards.
    pub hint: String,
}

pub fn code_point(c: char) -> String {
    format!("U+{:04X}", c as u32)
}

pub fn missing_part(c: char, advance: f64) -> MissingPart {
    let glyph = glyph_name_for(c);
    MissingPart {
        ch: c,
        code_point: code_point(c),
        hint: format!(
            "loveletter glyph new {glyph} --unicode {} --advance {}, then draw it \
             (glyph set-skeleton) or compose it (glyph compose)",
            code_point(c),
            tidy(advance)
        ),
        glyph,
    }
}

fn tidy(v: f64) -> String {
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// The glyph for part `c` in `position`. The search order is:
///
/// 1. the font's own statement of a form (`glyph position-form`);
/// 2. a glyph named for the position (`uni6728.left`);
/// 3. a form that Unicode encodes and that the font draws (氵 for 水 on the
///    left);
/// 4. the base itself, squeezed.
///
/// A character that is itself a form (氵 written in the sequence) is taken
/// as it is.
pub fn choose(
    font: &Font,
    c: char,
    position: Position,
) -> std::result::Result<Chosen, MissingPart> {
    choose_for(font, c, position, false)
}

/// [`choose`] for a part of a structure. `shipped` says that the structure
/// is the one that the tool ships for its character. Those structures write
/// a form themselves wherever they mean it (刂 in 列, 灬 in 照). So where one
/// of them writes the base in a place that has such a form (刀 on the right
/// of 切, 火 under 灾), the base is meant whole, and the form is not taken
/// for it. A structure that a person writes may name the base and mean the
/// form (⿰水每 for 海), so there the form is taken.
pub(crate) fn choose_for(
    font: &Font,
    c: char,
    position: Position,
    shipped: bool,
) -> std::result::Result<Chosen, MissingPart> {
    let advance = em_width(font, None);
    let drawn =
        |g: &Glyph| !g.strokes.is_empty() || !g.components.is_empty() || !g.shapes.is_empty();
    let base = glyph_for_char(font, c).ok_or_else(|| missing_part(c, advance))?;
    let written = format!("{c} {}", code_point(c));
    // Written as the form it is.
    if let Some(form) = &base.position_form
        && let Some(of) = font.glyphs.get(&form.of)
    {
        return Ok(Chosen {
            glyph: base.name.clone(),
            form: Some(format!(
                "{written}, the {} form of {}",
                form.position.name(),
                shown(of)
            )),
            squeezed: false,
        });
    }
    if let Some((of, at)) = built_in_form(c) {
        // The font's own drawing of it for the slot comes first. 王 is the
        // left form of 玉, but drawn as the whole 王 it would take the width
        // of a whole em beside 師.
        for name in form_names(&base.name, position) {
            if font.glyphs.get(&name).is_some_and(drawn) {
                return Ok(Chosen {
                    glyph: name.clone(),
                    form: Some(format!("{name}, the {} form of {written}", position.name())),
                    squeezed: false,
                });
            }
        }
        // In its own place, and drawn as narrow as a form, it counts as a
        // form. Anywhere else, or drawn whole, it is squeezed like any whole
        // character.
        if at == position && !drawn_whole(font, base, position) {
            return Ok(Chosen {
                glyph: base.name.clone(),
                form: Some(format!(
                    "{written}, the {} form of {} {}",
                    at.name(),
                    of,
                    code_point(of)
                )),
                squeezed: false,
            });
        }
    }
    // The font's own statement. A batch has read every statement once
    // (`with_parts_read`); a lone layout reads them from the map, not from
    // the glyph order, which looks every name up again. Where two forms
    // claim the slot, the first in the glyph order wins, as it always did.
    let stated_first: Option<&Glyph> = if let Some(index) = parts_read(font) {
        index
            .stated
            .get(&(base.name.clone(), position))
            .and_then(|names| {
                names
                    .iter()
                    .filter_map(|n| font.glyphs.get(n))
                    .find(|g| drawn(g))
            })
    } else {
        let mut stated: Vec<&Glyph> = font
            .glyphs
            .values()
            .filter(|g| {
                g.position_form
                    .as_ref()
                    .is_some_and(|f| f.of == base.name && f.position == position)
                    && drawn(g)
            })
            .collect();
        if stated.len() > 1 {
            let order = |name: &str| font.glyph_order.iter().position(|n| n == name);
            stated.sort_by_key(|g| order(&g.name));
        }
        stated.first().copied()
    };
    if let Some(g) = stated_first {
        return Ok(Chosen {
            glyph: g.name.clone(),
            form: Some(format!(
                "{}, the {} form of {written} (glyph position-form)",
                g.name,
                position.name()
            )),
            squeezed: false,
        });
    }
    // Named for the position.
    for name in form_names(&base.name, position) {
        if font.glyphs.get(&name).is_some_and(drawn) {
            return Ok(Chosen {
                glyph: name.clone(),
                form: Some(format!("{name}, the {} form of {written}", position.name())),
                squeezed: false,
            });
        }
    }
    // A form that Unicode encodes, drawn in the font. A shipped structure
    // that writes the base where it writes the form elsewhere means the base
    // (see `choose_for`).
    for form in built_in_forms_of(c, position)
        .filter(|form| !(shipped && crate::han_ids::writes_in(*form, position)))
    {
        if let Some(g) =
            glyph_for_char(font, form).filter(|g| drawn(g) && !drawn_whole(font, g, position))
        {
            return Ok(Chosen {
                glyph: g.name.clone(),
                form: Some(format!(
                    "{form} {}, the {} form of {written}",
                    code_point(form),
                    position.name()
                )),
                squeezed: false,
            });
        }
    }
    Ok(Chosen {
        glyph: base.name.clone(),
        form: None,
        squeezed: true,
    })
}

/// How much of the em the drawing of a position form may span across its
/// slot (氵 0.23, 扌 0.33, 礻 0.3). Past this it counts as a whole character
/// drawn in its place (the whole 王, 0.8), which a slot must squeeze.
const FORM_AT_MOST: f64 = 0.6;

/// Whether `glyph`, written in a structure as a position form, is drawn as
/// a whole character: across the slot that it stands in, its skeleton spans
/// more of the em than a form does.
fn drawn_whole(font: &Font, glyph: &Glyph, position: Position) -> bool {
    let Some(bounds) = skeleton_paths(font, glyph)
        .ok()
        .and_then(|paths| skeleton_bounds(&paths))
    else {
        return false;
    };
    let em = em_width(font, Some(glyph));
    match position {
        Position::Left | Position::Right => bounds.width() > em * FORM_AT_MOST,
        Position::Top | Position::Bottom => bounds.height() > em * FORM_AT_MOST,
        _ => false,
    }
}

fn shown(g: &Glyph) -> String {
    match g.unicodes.first() {
        Some(c) => format!("{c} {}", code_point(*c)),
        None => g.name.clone(),
    }
}

/// The measurements of a part's skeleton, in its own em: its bounds, its ink's
/// centre of gravity, how many strokes a line across or down it meets at
/// most, and how many strokes it has.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PartMeasure {
    /// `[x0, y0, x1, y1]` of the skeleton.
    pub bounds: [f64; 4],
    /// The centre of gravity of the skeleton's ink, `[x, y]`.
    pub centre: [f64; 2],
    /// The largest number of horizontal-ish strokes that a vertical line
    /// meets.
    pub horizontal: usize,
    /// The largest number of vertical-ish strokes that a horizontal line
    /// meets.
    pub vertical: usize,
    pub strokes: usize,
}

impl PartMeasure {
    pub fn rect(&self) -> Rect {
        Rect::new(
            self.bounds[0],
            self.bounds[1],
            self.bounds[2],
            self.bounds[3],
        )
    }
}

/// The skeleton paths that a glyph draws, with its parts followed down to
/// their strokes where they are placed.
pub fn skeleton_paths(font: &Font, glyph: &Glyph) -> Result<Vec<BezPath>> {
    let drawing = Drawing::of(font, glyph);
    let mut paths = Vec::with_capacity(drawing.strokes.len());
    for s in &drawing.strokes {
        paths.push(s.skeleton.to_bezpath()?);
    }
    // Exact shapes and baked parts draw ink too: their outline takes the
    // place of a skeleton.
    for path in drawing.other_ink(font)? {
        paths.push(path);
    }
    Ok(paths)
}

/// Every path flattened to its points, each as a run of segments.
fn polylines(paths: &[BezPath], tolerance: f64) -> Vec<Vec<Point>> {
    let mut lines = Vec::new();
    for path in paths {
        let mut current: Vec<Point> = Vec::new();
        kurbo::flatten(path.iter(), tolerance, |el| match el {
            PathEl::MoveTo(p) => {
                if current.len() > 1 {
                    lines.push(std::mem::take(&mut current));
                } else {
                    current.clear();
                }
                current.push(p);
            }
            PathEl::LineTo(p) => current.push(p),
            PathEl::ClosePath => {
                if let Some(first) = current.first().copied() {
                    current.push(first);
                }
            }
            _ => {}
        });
        if current.len() > 1 {
            lines.push(current);
        }
    }
    lines
}

/// The centre of gravity of ink laid along `paths`: each piece is weighted
/// by its length. `None` when there is no length to weigh.
pub fn ink_centre(paths: &[BezPath]) -> Option<Point> {
    let mut weight = 0.0;
    let mut sum = (0.0, 0.0);
    for line in polylines(paths, 2.0) {
        for pair in line.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let len = a.distance(b);
            let mid = a.midpoint(b);
            sum.0 += mid.x * len;
            sum.1 += mid.y * len;
            weight += len;
        }
    }
    (weight > 0.0).then(|| Point::new(sum.0 / weight, sum.1 / weight))
}

/// The bounds of the skeleton paths together.
pub fn skeleton_bounds(paths: &[BezPath]) -> Option<Rect> {
    paths
        .iter()
        .filter(|p| !p.is_empty())
        .map(|p| p.bounding_box())
        .reduce(|a, b| a.union(b))
}

/// How dense the drawing is: the largest number of horizontal-ish strokes
/// that a vertical line across `bounds` meets, and the largest number of
/// vertical-ish strokes that a horizontal line meets. Two crossings closer
/// than `apart` count as one stroke. A stroke is one or the other by its
/// slope, never both and never neither: a leg of 木 counted as a bar when
/// the 木 was wide and as nothing when it was narrow, so a wide 木 asked for
/// the height of three bars over a 林 of two narrow ones.
pub fn stroke_density(paths: &[BezPath], bounds: Rect, apart: f64) -> (usize, usize) {
    let lines = polylines(paths, 2.0);
    let segments: Vec<(Point, Point)> = lines
        .iter()
        .flat_map(|l| l.windows(2).map(|w| (w[0], w[1])))
        .collect();
    const SCANS: usize = 40;
    let mut most_horizontal = 0;
    let mut most_vertical = 0;
    for i in 1..SCANS {
        let t = i as f64 / SCANS as f64;
        let x = bounds.x0 + bounds.width() * t;
        let y = bounds.y0 + bounds.height() * t;
        let mut ys = Vec::new();
        let mut xs = Vec::new();
        for (a, b) in &segments {
            let (dx, dy) = (b.x - a.x, b.y - a.y);
            if (a.x - x) * (b.x - x) <= 0.0 && dx.abs() > 1e-6 && dy.abs() <= dx.abs() {
                ys.push(a.y + (x - a.x) / dx * dy);
            }
            if (a.y - y) * (b.y - y) <= 0.0 && dy.abs() > 1e-6 && dx.abs() < dy.abs() {
                xs.push(a.x + (y - a.y) / dy * dx);
            }
        }
        most_horizontal = most_horizontal.max(distinct(ys, apart));
        most_vertical = most_vertical.max(distinct(xs, apart));
    }
    (most_horizontal, most_vertical)
}

fn distinct(mut values: Vec<f64>, apart: f64) -> usize {
    values.sort_by(|a, b| a.total_cmp(b));
    let mut n = 0;
    let mut last: Option<f64> = None;
    for v in values {
        if last.is_none_or(|l| v - l > apart) {
            n += 1;
            last = Some(v);
        }
    }
    n
}

/// Measure a glyph as a part: `None` when it draws nothing.
///
/// A part measured a moment ago is not measured again. The measure depends
/// only on what the part draws (its strokes, its parts' strokes, the outlines
/// that take the place of baked ones, its shapes) and on the em. Laying out
/// a character reads the measure of every part. So a run that lays out
/// thousands of characters over a few hundred parts asks for each part's
/// measure thousands of times (see [`measured_parts`]).
pub fn measure_part(font: &Font, glyph: &Glyph) -> Result<Option<PartMeasure>> {
    let drawing = Drawing::of(font, glyph);
    let key = measured_parts::Key::of(font, glyph, &drawing)?;
    if let Some(measure) = measured_parts::get(&key) {
        return Ok(measure);
    }
    let measure = measure_drawing(font, glyph, &drawing)?;
    measured_parts::keep(key, &measure);
    Ok(measure)
}

/// The work of [`measure_part`]: read the skeleton paths, then find their
/// bounds, their centre and their stroke counts.
fn measure_drawing(font: &Font, glyph: &Glyph, drawing: &Drawing) -> Result<Option<PartMeasure>> {
    let paths = skeleton_paths(font, glyph)?;
    let Some(bounds) = skeleton_bounds(&paths) else {
        return Ok(None);
    };
    let Some(centre) = ink_centre(&paths) else {
        return Ok(None);
    };
    let apart = f64::from(font.metrics.upm) / 40.0;
    let (horizontal, vertical) = stroke_density(&paths, bounds, apart);
    Ok(Some(PartMeasure {
        bounds: [bounds.x0, bounds.y0, bounds.x1, bounds.y1],
        centre: [centre.x, centre.y],
        horizontal: horizontal.max(1),
        vertical: vertical.max(1),
        strokes: drawing.strokes.len(),
    }))
}

/// The measures of recently measured parts, keyed by what they draw.
mod measured_parts {
    use std::collections::HashMap;
    use std::hash::{DefaultHasher, Hash, Hasher};
    use std::sync::{Mutex, OnceLock};

    use super::PartMeasure;
    use crate::Result;
    use crate::model::{Font, Glyph};
    use crate::parts::Drawing;

    /// How many measures are kept. A Han set has a few thousand parts; past
    /// this number the cache is emptied and starts again.
    const MOST: usize = 16384;

    pub(super) struct Key(String);

    impl Key {
        /// Everything the measure reads: the strokes that the drawing resolves
        /// to, the outlines that take the place of its baked parts and marks
        /// (as `Drawing::other_ink` reads them), its shapes, and the em.
        pub(super) fn of(font: &Font, glyph: &Glyph, drawing: &Drawing) -> Result<Key> {
            let mut text = format!(
                "{}|{:?}|{:?}|",
                font.metrics.upm, drawing.strokes, drawing.shapes
            );
            for c in &drawing.placed {
                text.push_str(&format!("{:?}|", c));
                if let Some(base) = font.glyphs.get(&c.base) {
                    text.push_str(&format!("{:?}|{:?}|", base.outline, base.strokes));
                }
            }
            let _ = glyph;
            Ok(Key(text))
        }

        fn hash(&self) -> u64 {
            let mut h = DefaultHasher::new();
            self.0.hash(&mut h);
            h.finish()
        }
    }

    type Kept = HashMap<u64, Vec<(String, Option<PartMeasure>)>>;

    fn memory() -> &'static Mutex<(usize, Kept)> {
        static MEMORY: OnceLock<Mutex<(usize, Kept)>> = OnceLock::new();
        MEMORY.get_or_init(|| Mutex::new((0, HashMap::new())))
    }

    pub(super) fn get(key: &Key) -> Option<Option<PartMeasure>> {
        let memory = memory().lock().ok()?;
        memory
            .1
            .get(&key.hash())?
            .iter()
            .find(|(k, _)| *k == key.0)
            .map(|(_, m)| m.clone())
    }

    pub(super) fn keep(key: Key, measure: &Option<PartMeasure>) {
        let Ok(mut memory) = memory().lock() else {
            return;
        };
        if memory.0 >= MOST {
            memory.1.clear();
            memory.0 = 0;
        }
        let hash = key.hash();
        let kept = memory.1.entry(hash).or_default();
        if kept.iter().any(|(k, _)| *k == key.0) {
            return;
        }
        kept.push((key.0, measure.clone()));
        memory.0 += 1;
    }
}

/// The width of the em that a character stands on: the glyph's advance, else
/// the font's cell, else the units per em.
pub fn em_width(font: &Font, glyph: Option<&Glyph>) -> f64 {
    glyph
        .map(|g| g.advance)
        .filter(|a| *a > 0.0)
        .or(font.monospace)
        .unwrap_or(f64::from(font.metrics.upm))
}

/// The em that a character stands in, `width` wide: a whole em deep, hanging
/// from the ascender. A font whose Latin descender reaches further than the
/// ideographic em (Sea of Love's -250 under an ascender of 880) still sets
/// its ideographs on the em that the templates draw them on (-120 to 880),
/// not on an em moved down to the descender.
pub fn ideographic_em(font: &Font, width: f64) -> Rect {
    let top = font.metrics.ascender;
    Rect::new(0.0, top - f64::from(font.metrics.upm), width, top)
}

/// The share of the em that the composed ink may fill (字面率).
pub const FACE_SHARE: f64 = 0.92;
/// How much smaller a fully enclosed character is drawn.
pub const BOXY_SCALE: f64 = 0.94;

/// Where a character is composed: its em and the face that its skeleton
/// fills.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Face {
    /// The em, from the descender up by the units per em, as wide as the
    /// advance.
    pub em: Rect,
    /// The face that the skeletons fill: the em at [`FACE_SHARE`], minus the pen
    /// (whose ink reaches half a pen beyond every skeleton).
    pub rect: Rect,
    pub pen: f64,
}

/// The face of a character drawn with `pen` on the em of `glyph` (or a
/// new one).
pub fn face_of(font: &Font, glyph: Option<&Glyph>, pen: f64) -> Face {
    let width = em_width(font, glyph);
    let upm = f64::from(font.metrics.upm);
    let em = ideographic_em(font, width);
    let w = (width * FACE_SHARE - pen).max(width * 0.5);
    let h = (upm * FACE_SHARE - pen).max(upm * 0.5);
    let centre = em.center();
    Face {
        em,
        rect: Rect::from_center_size(centre, (w, h)),
        pen,
    }
}

/// One part placed in a composed character.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PlacedPart {
    pub position: Position,
    #[serde(rename = "char")]
    pub ch: char,
    pub glyph: String,
    /// What was taken for the slot (`氵 U+6C35, the left form of 水`);
    /// `None` when the base itself is placed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub form: Option<String>,
    /// The base is placed and squeezed into the slot, for lack of a form.
    pub squeezed: bool,
    /// The part's share of its slot's axis (of the width side by side, of
    /// the height stacked); 1 for an enclosure or an overlay.
    pub share: f64,
    /// How much the skeleton was scaled across and down.
    pub scale: [f64; 2],
    /// The affine that places the part, as its component carries it.
    pub transform: [f64; 6],
    /// Why it was placed as it was, when that is worth reporting: a base
    /// squeezed for lack of a form, and how to give it one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// The measurements of a tree before it is placed: natural extents and
/// density.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Natural {
    width: f64,
    height: f64,
    vertical: f64,
    horizontal: f64,
    /// A position form, which keeps its aspect.
    form: bool,
}

struct Context<'a> {
    font: &'a Font,
    face: Face,
    /// The structure is the one that the tool ships for the character (see
    /// `choose_for`).
    shipped: bool,
    /// What the layout has read of its parts' ink, kept for every row and
    /// stack of the character.
    ink: std::cell::RefCell<InkRead>,
}

impl Context<'_> {
    /// How much further apart dense parts stand: nothing for a part that a
    /// line across meets once, up to 0.2 of a pen for one that it meets four
    /// times.
    fn denser(&self, density: f64) -> f64 {
        self.face.pen * 0.2 * ((density - 1.0) / 3.0).clamp(0.0, 1.0)
    }

    /// How far apart the slots of two parts side by side stand.
    fn gap_across(&self, density: f64) -> f64 {
        self.face.pen * 1.25 + self.denser(density)
    }

    /// How far apart the slots of two stacked parts stand.
    fn gap_down(&self, density: f64) -> f64 {
        self.face.pen + self.denser(density)
    }

    /// The least white between the ink of two parts side by side. The ink
    /// reaches half a pen beyond each skeleton, so this is what the gap
    /// leaves where both parts reach the edge of their slots.
    fn white_across(&self, density: f64) -> f64 {
        self.face.pen * 0.25 + self.denser(density)
    }

    /// The least white between the ink of two stacked parts: a pen, and more
    /// between dense parts. The gap alone leaves 0 to 0.2 of a pen where both
    /// parts reach the edge of their slots, and 苁 芾 苫 read as 夶 带 苦.
    fn white_down(&self, density: f64) -> f64 {
        self.face.pen + self.denser(density)
    }
}

/// A node that was measured, with its part chosen where it is a part.
#[derive(Debug, Clone)]
enum Measured {
    Part {
        ch: char,
        chosen: Chosen,
        measure: PartMeasure,
        natural: Natural,
    },
    Composite {
        operator: Operator,
        parts: Vec<Measured>,
        natural: Natural,
    },
}

impl Measured {
    fn natural(&self) -> Natural {
        match self {
            Measured::Part { natural, .. } | Measured::Composite { natural, .. } => *natural,
        }
    }
}

/// What stops a composition: parts the font lacks, or a part with nothing
/// drawn.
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

fn measure_node(
    ctx: &Context,
    node: &Node,
    position: Position,
    missing: &mut Vec<MissingPart>,
) -> std::result::Result<Option<Measured>, Error> {
    match node {
        Node::Part(c) => {
            let chosen = match choose_for(ctx.font, *c, position, ctx.shipped) {
                Ok(chosen) => chosen,
                Err(part) => {
                    missing.push(part);
                    return Ok(None);
                }
            };
            let glyph = ctx.font.glyph(&chosen.glyph)?;
            let Some(measure) = measure_part(ctx.font, glyph)? else {
                return Err(Error::new(
                    ErrorCode::Validation,
                    format!(
                        "part {c} ({}) has no strokes to place: `{}` draws nothing yet",
                        code_point(*c),
                        chosen.glyph
                    ),
                )
                .with_detail("part", chosen.glyph.as_str())
                .with_hint(format!(
                    "Draw it first: loveletter glyph set-skeleton {} --strokes <json>, or compose \
                     it from its own structure.",
                    chosen.glyph
                )));
            };
            let r = measure.rect();
            let natural = Natural {
                width: r.width().max(1.0),
                height: r.height().max(1.0),
                vertical: measure.vertical as f64,
                horizontal: measure.horizontal as f64,
                form: chosen.form.is_some(),
            };
            Ok(Some(Measured::Part {
                ch: *c,
                chosen,
                measure,
                natural,
            }))
        }
        Node::Composite { operator, parts } => {
            // The outer part opened up needs its own parts. A font that
            // lacks one keeps the outer part whole.
            if let Some(opened) = opened_surround(ctx, *operator, parts)
                && let Some(measured) = measure_node(ctx, &opened, position, &mut Vec::new())?
            {
                return Ok(Some(measured));
            }
            let positions = operator.positions();
            let mut measured = Vec::with_capacity(parts.len());
            for (i, part) in parts.iter().enumerate() {
                let position = positions.get(i).copied().unwrap_or(Position::Inner);
                match measure_node(ctx, part, position, missing)? {
                    Some(m) => measured.push(m),
                    None => return Ok(None),
                }
            }
            let naturals: Vec<Natural> = measured.iter().map(Measured::natural).collect();
            let natural = match operator.arrangement() {
                Arrangement::Across => {
                    let density =
                        naturals.iter().map(|n| n.vertical).sum::<f64>() / naturals.len() as f64;
                    Natural {
                        width: naturals.iter().map(|n| n.width).sum::<f64>()
                            + ctx.gap_across(density) * (naturals.len() - 1) as f64,
                        height: naturals.iter().map(|n| n.height).fold(0.0, f64::max),
                        vertical: naturals.iter().map(|n| n.vertical).sum(),
                        horizontal: naturals.iter().map(|n| n.horizontal).fold(0.0, f64::max),
                        form: false,
                    }
                }
                Arrangement::Down => {
                    let density =
                        naturals.iter().map(|n| n.horizontal).sum::<f64>() / naturals.len() as f64;
                    Natural {
                        width: naturals.iter().map(|n| n.width).fold(0.0, f64::max),
                        height: naturals.iter().map(|n| n.height).sum::<f64>()
                            + ctx.gap_down(density) * (naturals.len() - 1) as f64,
                        vertical: naturals.iter().map(|n| n.vertical).fold(0.0, f64::max),
                        horizontal: naturals.iter().map(|n| n.horizontal).sum(),
                        form: false,
                    }
                }
                Arrangement::Nested => {
                    let outer = naturals[0];
                    Natural {
                        width: naturals.iter().map(|n| n.width).fold(outer.width, f64::max),
                        height: naturals
                            .iter()
                            .map(|n| n.height)
                            .fold(outer.height, f64::max),
                        vertical: naturals.iter().map(|n| n.vertical).sum(),
                        horizontal: naturals.iter().map(|n| n.horizontal).sum(),
                        form: false,
                    }
                }
            };
            Ok(Some(Measured::Composite {
                operator: *operator,
                parts: measured,
                natural,
            }))
        }
    }
}

/// The shares of an outer part's width and height, from its lower right
/// corner, that [`fills_the_corner`] reads. The box of 户 stops above it;
/// 林 under 广 and 比 in 鹿 reach into it.
const CORNER: (f64, f64) = (0.4, 0.4);

/// A part wrapped from the upper left whose outer part is a whole
/// character rather than a frame, written again so that the inner part
/// stands where that character leaves room for it:
/// - an outer part that is itself wrapped (麻 is ⿸广𣏟) takes the inner
///   part under its own inner part (摩 as ⿸广⿱𣏟手);
/// - an outer part of parts side by side (攸 is ⿲亻丨攵) takes it under its
///   last part (倏 as ⿲亻丨⿱攵犬);
/// - any other (鹿 drawn whole) stands over it (塵 as ⿱鹿土).
///
/// `None` when the outer part is a frame (广 厂 尸 户 疒). Laid in a frame's
/// corner, the inner part of 摩 was drawn over 林 and 倏 read as 攸.
fn opened_surround(ctx: &Context, operator: Operator, parts: &[Node]) -> Option<Node> {
    if operator != Operator::SurroundFromUpperLeft {
        return None;
    }
    let [Node::Part(outer), inner] = parts else {
        return None;
    };
    if !fills_the_corner(ctx, *outer) {
        return None;
    }
    let below = |above: Node| Node::Composite {
        operator: Operator::AboveToBelow,
        parts: vec![above, inner.clone()],
    };
    let own = crate::han_ids::structure(*outer).and_then(|text| Structure::parse(text).ok());
    Some(match own.map(|s| s.root) {
        Some(Node::Composite {
            operator: operator @ Operator::SurroundFromUpperLeft,
            parts: mut own,
        })
        | Some(Node::Composite {
            operator: operator @ (Operator::LeftToRight | Operator::LeftToMiddleAndRight),
            parts: mut own,
        }) if !own.is_empty() => {
            let last = own.pop()?;
            own.push(below(last));
            Node::Composite {
                operator,
                parts: own,
            }
        }
        _ => below(Node::Part(*outer)),
    })
}

/// Whether the part that `c` stands for as an outer part draws in the lower
/// right of its own box, where a part wrapped from the upper left goes:
/// more than [`FRAME_AT_MOST`] of its skeleton lies in the [`CORNER`] of
/// its width and height there. 麻, 鹿 and 攸 do; 广, 户 and 疒
/// leave it bare.
fn fills_the_corner(ctx: &Context, c: char) -> bool {
    let Ok(chosen) = choose_for(ctx.font, c, Position::Outer, ctx.shipped) else {
        return false;
    };
    ctx.font
        .glyphs
        .get(&chosen.glyph)
        .is_some_and(|glyph| share_in_corner(ctx, glyph, false, true) > FRAME_AT_MOST)
}

/// The share of `glyph`'s skeleton, by length, that lies in the [`CORNER`]
/// of its own box on the given sides: the left or the right, the bottom or
/// the top. 0 when it draws nothing.
fn share_in_corner(ctx: &Context, glyph: &Glyph, left: bool, bottom: bool) -> f64 {
    let Ok(paths) = skeleton_paths(ctx.font, glyph) else {
        return 0.0;
    };
    let lines = polylines(&paths, 1.0);
    let Some(b) = lines
        .iter()
        .flatten()
        .map(|p| Rect::from_points(*p, *p))
        .reduce(|a, b| a.union(b))
    else {
        return 0.0;
    };
    let (w, h) = (CORNER.0 * b.width(), CORNER.1 * b.height());
    let (x0, x1) = if left {
        (b.x0, b.x0 + w)
    } else {
        (b.x1 - w, b.x1)
    };
    let (y0, y1) = if bottom {
        (b.y0, b.y0 + h)
    } else {
        (b.y1 - h, b.y1)
    };
    let room = Rect::new(x0, y0, x1, y1);
    let (mut total, mut within) = (0.0, 0.0);
    for line in &lines {
        for w in line.windows(2) {
            let length = (w[1] - w[0]).hypot();
            total += length;
            if room.contains(w[0].midpoint(w[1])) {
                within += length;
            }
        }
    }
    if total > 0.0 { within / total } else { 0.0 }
}

/// The most of an outer part's skeleton that may lie in the [`CORNER`] where
/// a part wrapped from the upper right goes, for the outer part to be a
/// frame whose room can be read (see [`room_from_ink`]). The forms of 气 勹 弋
/// and 𢦏 drawn to wrap draw nothing there. 頃 (潁) and 考 (耉) are whole
/// characters and draw 5 to 7 % of theirs there, and 𣦻 (㕡) 17 %.
const CORNER_BARE_AT_MOST: f64 = 0.02;

/// Whether the outer part of an enclosure wrapped from the upper right
/// (`outer`, as measured) is a frame that leaves its lower left bare.
fn a_frame_from_the_upper_right(ctx: &Context, outer: &Measured) -> bool {
    match outer {
        Measured::Part { chosen, .. } => ctx
            .font
            .glyphs
            .get(&chosen.glyph)
            .is_some_and(|glyph| share_in_corner(ctx, glyph, true, true) <= CORNER_BARE_AT_MOST),
        Measured::Composite { .. } => false,
    }
}

/// How far a part may move from the centre of its bounding box, as a
/// fraction of the slot in each axis, to bring its centre of gravity to the
/// centre of the slot.
const SLACK: f64 = 0.03;
/// How far a position form may be stretched one way beyond its uniform fit.
const FORM_STRETCH: f64 = 1.15;
/// How much more a squeezed base may be scaled one way than the other. A 相
/// flattened over 心 goes to half its height at nine tenths of its width,
/// and a 口 on the left stays a box, not a post.
const BASE_STRETCH: f64 = 2.0;
/// A base scaled this much further one way than the other is squeezed
/// enough that a form drawn for the slot is worth asking for.
const SQUEEZE_WORTH_A_FORM: f64 = 1.25;
/// How much taller than wide a base may be stretched in a row of three
/// parts. Held to [`BASE_STRETCH`], the 育 of 撤 (扌, 育 and 攵 side by
/// side) came out at 0.23 of its width and 0.46 of its height, and its seven
/// bars ran together. A Hei face draws it nearly three times taller than
/// wide, at the height of its neighbours. A part with more bars than stems
/// may go further, by the square root of how many more: stretched up, its
/// bars stand further apart, and squeezed across, its few stems keep their
/// white.
const CROWDED_STRETCH: f64 = 3.0;
/// How much wider than drawn a whole character's position form may grow
/// beside narrow radicals (see [`Around::grows`]). The left forms that
/// `glyph draw-left-form` draws are 200 to 330 units wide. Kept at that
/// width beside 阝, they left about 270 units of white, and 郅 郚 郸 read as
/// 邪 部 郫. Placed by hand, 郅's 至 is 1.6 times wider than drawn. Held to
/// that, 咅 in 部 and 者 in 都 reached 0.42 and 0.44 of the em, where a Hei
/// face (Hiragino Sans GB) reaches 0.52 and 0.56, and the row stood in the
/// middle of the em with white at both ends. Twice the width brings them to
/// 0.52 and 0.54. The strokes keep the pen's weight, because loveletter
/// stretches the skeleton, not the ink.
const FORM_GROWS_AT_MOST: f64 = 2.0;

/// Where a part stands in its character, as the layout of its slot needs
/// to know.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Around {
    /// The part's slot begins at the character's left edge, where a radical
    /// stands (see [`LEFT_GIVES`]). The left part of a row that itself stands
    /// right of another part (育 in 撤, ⿰扌⿰育攵) is in the middle of the
    /// character.
    at_left: bool,
    /// How many parts stand side by side at the part's height, counting the
    /// rows that hold it: 1 alone, 2 in ⿰, 3 in ⿲ and in the right of
    /// ⿰扌⿰育攵.
    across: usize,
    /// The part is a whole character's position form in a row of forms
    /// whose others are all narrow radicals (至 beside 阝). It may grow
    /// across, up to [`FORM_GROWS_AT_MOST`], to fill its slot.
    grows: bool,
}

impl Around {
    /// The character's own slot.
    const WHOLE: Around = Around {
        at_left: true,
        across: 1,
        grows: false,
    };

    /// The same place, for a part that does not grow.
    fn kept(self) -> Around {
        Around {
            grows: false,
            ..self
        }
    }
}

/// Fit a part's skeleton into `slot`. Scale it so that its bounds fit the
/// slot minus the slack, and move its centre of gravity to the centre of the
/// slot within that slack.
fn fit(measure: &PartMeasure, form: bool, slot: Rect, around: Around) -> (Affine, [f64; 2]) {
    let bounds = measure.rect();
    let slack = (slot.width() * SLACK, slot.height() * SLACK);
    let inner = Rect::new(
        slot.x0 + slack.0,
        slot.y0 + slack.1,
        slot.x1 - slack.0,
        slot.y1 - slack.1,
    );
    let mut sx = inner.width() / bounds.width().max(1.0);
    let mut sy = inner.height() / bounds.height().max(1.0);
    if form {
        // A form is drawn at the size that it takes in its slot: it is never
        // made larger, and it is squeezed only as far as the slot requires.
        // Beside narrow radicals only, a whole character's form grows across.
        let s = sx.min(sy).min(1.0);
        sx = if around.grows {
            sx.min(s * FORM_GROWS_AT_MOST)
        } else {
            sx.min(s * FORM_STRETCH).min(1.0)
        };
        sy = sy.min(s * FORM_STRETCH).min(1.0);
    } else {
        let densities = Natural {
            width: 1.0,
            height: 1.0,
            vertical: measure.vertical as f64,
            horizontal: measure.horizontal as f64,
            form: false,
        };
        let taller = taller_at_most(&densities, around.across);
        sx = sx.min(sy * BASE_STRETCH);
        sy = sy.min(sx * taller);
    }
    let scaled = Affine::scale_non_uniform(sx, sy);
    let centre = scaled * Point::new(measure.centre[0], measure.centre[1]);
    let scaled_bounds = scaled.transform_rect_bbox(bounds);
    // Move the centre of gravity to the slot's centre, as far as the bounds
    // stay inside the slot.
    let want = (inner.center().x - centre.x, inner.center().y - centre.y);
    // The scaled bounds fit the slot by construction, to within the last
    // digit: a part as wide as its slot comes out a thousandth wider, and
    // a clamp whose lower bound is above its upper bound panics. So keep the
    // value within the span, where there is one; otherwise centre it on the
    // span.
    let within = |want: f64, lo: f64, hi: f64| {
        if lo <= hi {
            want.clamp(lo, hi)
        } else {
            (lo + hi) / 2.0
        }
    };
    let dx = within(
        want.0,
        slot.x0 - scaled_bounds.x0,
        slot.x1 - scaled_bounds.x1,
    );
    let dy = within(
        want.1,
        slot.y0 - scaled_bounds.y0,
        slot.y1 - scaled_bounds.y1,
    );
    (Affine::translate((dx, dy)) * scaled, [sx, sy])
}

/// The largest share of the room that position forms side by side (or
/// stacked) may take together at their natural size, so that a base beside
/// them keeps a legible slot.
const FORMS_AT_MOST: f64 = 0.75;
/// How much a part's density (the strokes a line along the axis meets)
/// counts for in its share of the room, as the power that it is raised to.
/// A dense part needs more room than a sparse one, but not in proportion: a
/// shipping face sets 大 over 镸 (one bar over four) at 0.38 to 0.62, and
/// 林 over 疋 at 0.42 to 0.58, which this power gives; the square root gave
/// 大 a third, flattened.
const DENSITY_WEIGHT: f64 = 0.35;

/// How much of `room` each part gets along the axis that the parts are laid
/// on.
///
/// - `along` is each part's natural extent on that axis;
/// - `cross` is its extent across the axis, and `room_cross` the slot's;
/// - `density` is how many strokes a line along the axis meets.
///
/// A position form is already drawn for its slot. It takes its natural size,
/// minus what the slot across makes it give up, so a narrow 氵 stays narrow
/// at full height. The bases share what is left by their size and density,
/// each getting no less than `least` of it. In a row of forms alone, the
/// forms that `grows` marks (a whole character's form beside narrow
/// radicals) take what the radicals leave, up to [`FORM_GROWS_AT_MOST`]
/// times their natural size.
#[allow(clippy::too_many_arguments)]
fn split(
    naturals: &[Natural],
    along: &[f64],
    cross: &[f64],
    density: &[f64],
    room: f64,
    room_cross: f64,
    least: f64,
    grows: &[bool],
) -> Vec<f64> {
    let fits = 1.0 - 2.0 * SLACK;
    let mut sizes = vec![0.0; naturals.len()];
    let mut taken = 0.0;
    for (i, n) in naturals.iter().enumerate() {
        if n.form {
            let shrink = (room_cross * fits / cross[i].max(1.0)).min(1.0);
            sizes[i] = along[i] * shrink / fits;
            taken += sizes[i];
        }
    }
    let bases: Vec<usize> = (0..naturals.len()).filter(|i| !naturals[*i].form).collect();
    if bases.is_empty() {
        // A whole character's form beside narrow radicals (至 beside 阝)
        // takes the room that the radicals leave, as far as it may grow.
        let growing: f64 = (0..sizes.len())
            .filter(|i| grows.get(*i).copied().unwrap_or(false))
            .map(|i| sizes[i])
            .sum();
        if growing > 0.0 && taken < room {
            let k = ((room - (taken - growing)) / growing).min(FORM_GROWS_AT_MOST);
            for (i, size) in sizes.iter_mut().enumerate() {
                if grows.get(i).copied().unwrap_or(false) {
                    *size *= k;
                }
            }
            // A form at its limit leaves the rest of the room outside the
            // row, which stands in the middle of its slot. Shared between
            // the slots, the rest stood between 至 and 阝 as 2.5 pens of
            // white.
            return sizes;
        }
        // Forms alone (氵 beside 刂): the room is theirs to share.
        if taken > 0.0 {
            for size in &mut sizes {
                *size *= room / taken;
            }
        }
        return sizes;
    }
    let most = room * FORMS_AT_MOST;
    if taken > most {
        for (i, n) in naturals.iter().enumerate() {
            if n.form {
                sizes[i] *= most / taken;
            }
        }
        taken = most;
    }
    let rest = room - taken;
    let weights: Vec<f64> = bases
        .iter()
        .map(|i| along[*i].sqrt() * density[*i].max(1.0).powf(DENSITY_WEIGHT))
        .collect();
    for (i, share) in bases.iter().zip(shares(&weights, least)) {
        sizes[*i] = rest * share;
    }
    sizes
}

/// How much taller than wide a base may be stretched in a row of `across`
/// parts (see [`CROWDED_STRETCH`]).
fn taller_at_most(natural: &Natural, across: usize) -> f64 {
    if across >= 3 {
        let bars_per_stem = natural.horizontal / natural.vertical.max(1.0);
        CROWDED_STRETCH * bars_per_stem.max(1.0).sqrt()
    } else {
        BASE_STRETCH
    }
}

/// The widths of a row's parts (`sizes`), where the position forms in it
/// give way to a base that would be squeezed past its stretch.
///
/// A form takes the width that it was drawn at, and a base takes what the
/// forms leave. Where that is too little for the base's stretch (see
/// [`taller_at_most`]), the base comes out short as well as narrow. In 鸻,
/// 行's left form took its full width and 鸟 came out at 0.34 of the em,
/// a tenth narrower than in a Hei face and lower than 行. So each form
/// gives up width, at most as far as [`FORM_STRETCH`] lets it keep its
/// height, until the bases keep the height of the row. `height` is the
/// row's height.
fn widen_squeezed_bases(
    naturals: &[Natural],
    sizes: &[f64],
    height: f64,
    across: usize,
) -> Vec<f64> {
    let wanted: Vec<f64> = naturals
        .iter()
        .zip(sizes)
        .map(|(n, size)| {
            if n.form {
                0.0
            } else {
                let keeps_height = n.width * height / (n.height * taller_at_most(n, across));
                (keeps_height - size).max(0.0)
            }
        })
        .collect();
    let wanted_in_all: f64 = wanted.iter().sum();
    // A form keeps its height (see `fit`) in a slot down to this narrow:
    // its height's scale, less its stretch, with the slack around it.
    let fits = 1.0 - 2.0 * SLACK;
    let spares: Vec<f64> = naturals
        .iter()
        .zip(sizes)
        .map(|(n, size)| {
            if n.form {
                let tall = (fits * height / n.height).min(1.0);
                (size - n.width * tall / (FORM_STRETCH * fits)).max(0.0)
            } else {
                0.0
            }
        })
        .collect();
    let spare: f64 = spares.iter().sum();
    let given = wanted_in_all.min(spare);
    if given <= 0.0 {
        return sizes.to_vec();
    }
    sizes
        .iter()
        .zip(&wanted)
        .zip(&spares)
        .map(|((size, wants), gives)| size - gives * given / spare + wants * given / wanted_in_all)
        .collect()
}

/// How much of its weight a base keeps in a side-by-side split. A whole 糸
/// standing where the script writes it narrow (糹 in 紅, 訁 in 訂, 釒 in 銀)
/// gets the share that the form would get. As a character of its own, it
/// took two thirds of 紅 from 工.
const STANDS_FOR_A_FORM: f64 = 0.6;

/// Each part's `give` in a split (see [`STANDS_FOR_A_FORM`]). `at_left`
/// says that the row begins at the character's left edge.
fn gives(parts: &[Measured], positions: &[Position], at_left: bool) -> Vec<f64> {
    parts
        .iter()
        .zip(positions)
        .map(|(part, position)| match part {
            Measured::Part { ch, chosen, .. }
                if chosen.squeezed
                    && BUILT_IN_FORMS
                        .iter()
                        .any(|k| k.of == *ch && k.position == *position) =>
            {
                STANDS_FOR_A_FORM
            }
            Measured::Part { chosen, .. }
                if chosen.squeezed
                    && at_left
                    && *position == Position::Left
                    && parts.len() == 2 =>
            {
                LEFT_GIVES
            }
            _ => 1.0,
        })
        .collect()
}

/// How much of its weight a whole character keeps when it is squeezed onto
/// the left of two parts at the character's left edge. The left of a
/// character is the place of its radical (虫 火 魚 馬 車), drawn narrower
/// than what stands beside it. The left of a pair that stands right of
/// another part is the middle of the character: there the 育 of 撤
/// (⿰扌⿰育攵) gave up a fifth of its weight and came out a speck.
const LEFT_GIVES: f64 = 0.8;

/// Whether `ch`, in `position`, is a narrow radical: a position form that
/// Unicode encodes (阝 刂 氵 written in the structure), or a base whose
/// radical form that position takes (水 on the left is 氵).
fn is_radical(ch: char, position: Position) -> bool {
    built_in_form(ch).is_some()
        || BUILT_IN_FORMS
            .iter()
            .any(|k| k.of == ch && k.position == position)
}

/// Which parts of a row may grow across (see [`Around::grows`]): in a row
/// of position forms alone, with at least one narrow radical among them,
/// each form of a whole character (至 beside 阝, 歹 beside 刂).
fn growing_forms(parts: &[Measured], positions: &[Position]) -> Vec<bool> {
    let radical: Vec<Option<bool>> = parts
        .iter()
        .zip(positions)
        .map(|(part, position)| match part {
            Measured::Part { ch, natural, .. } if natural.form => Some(is_radical(*ch, *position)),
            _ => None,
        })
        .collect();
    let forms_alone = radical.iter().all(Option::is_some);
    let beside_a_radical = radical.contains(&Some(true));
    radical
        .iter()
        .map(|r| forms_alone && beside_a_radical && *r == Some(false))
        .collect()
}

/// Split `total` among parts by the given weights, each part getting no
/// less than `least` of it.
fn shares(weights: &[f64], least: f64) -> Vec<f64> {
    let sum: f64 = weights.iter().sum();
    let mut shares: Vec<f64> = weights
        .iter()
        .map(|w| {
            if sum > 0.0 {
                w / sum
            } else {
                1.0 / weights.len() as f64
            }
        })
        .collect();
    for _ in 0..4 {
        let low: Vec<usize> = (0..shares.len()).filter(|i| shares[*i] < least).collect();
        if low.is_empty() {
            break;
        }
        let deficit: f64 = low.iter().map(|i| least - shares[*i]).sum();
        let free: f64 = (0..shares.len())
            .filter(|i| !low.contains(i))
            .map(|i| shares[i] - least)
            .sum();
        for (i, share) in shares.iter_mut().enumerate() {
            if low.contains(&i) {
                *share = least;
            } else if free > 0.0 {
                *share -= deficit * (*share - least) / free;
            }
        }
    }
    shares
}

/// The largest share of a slot that the gaps between its parts may take. A
/// heavy pen's gaps in a small slot deep in a character (the 丨丨 of 欳) once
/// left the parts less than no room, and they were drawn turned inside out.
const GAPS_AT_MOST: f64 = 0.4;
/// The smallest share of a slot that an enclosure leaves its inner part.
const INNER_AT_LEAST: f64 = 0.3;

/// Where the inner part of an enclosure goes, as insets of the slot. Inside
/// a frame (囗 门 凵 匚), whose strokes stand at the slot's edge, a closed
/// side is inset by a gap and an open side by a share: a part inside 门 or
/// 冂 sits in the upper middle of the counter, well in from the sides (问,
/// 同); one in 凵 stands on its floor; one in 匚 leaves the open side nearly
/// bare. A part wrapped from a corner (疒 辶 气) gets a first guess, which
/// decides whether a tail from the lower left wraps it (see
/// [`beside_instead`]); [`room_from_ink`] then reads its room from the outer
/// part's strokes.
fn inner_slot(ctx: &Context, operator: Operator, slot: Rect, density: f64) -> Rect {
    let gx = ctx.gap_across(density) + ctx.face.pen * 0.25;
    let gy = ctx.gap_down(density) + ctx.face.pen * 0.25;
    let (w, h) = (slot.width(), slot.height());
    // (left, bottom, right, top) insets.
    let (l, b, r, t) = match operator {
        Operator::FullSurround => (gx, gy, gx, gy),
        Operator::SurroundFromAbove => (gx.max(0.22 * w), 0.14 * h, gx.max(0.22 * w), 0.26 * h),
        Operator::SurroundFromBelow => (gx, gy, gx, 0.02 * h),
        Operator::SurroundFromLeft => (gx, gy, 0.10 * w, gy),
        Operator::SurroundFromRight => (0.10 * w, gy, gx, gy),
        Operator::SurroundFromUpperLeft => (0.30 * w, 0.02 * h, 0.02 * w, 0.28 * h),
        Operator::SurroundFromUpperRight => (0.04 * w, 0.06 * h, 0.30 * w, 0.28 * h),
        Operator::SurroundFromLowerLeft => (0.36 * w, 0.26 * h, 0.0, 0.02 * h),
        Operator::SurroundFromLowerRight => (0.02 * w, 0.28 * h, 0.30 * w, 0.02 * h),
        _ => (0.0, 0.0, 0.0, 0.0),
    };
    // A slot too small for its insets (deep in 欳, at a heavy pen) keeps
    // its middle rather than turning inside out.
    let (l, r) = fit_insets(l, r, w);
    let (b, t) = fit_insets(b, t, h);
    Rect::new(slot.x0 + l, slot.y0 + b, slot.x1 - r, slot.y1 - t)
}

/// The sides on which the outer part of an enclosure wrapped from a corner
/// stands: left, bottom, right and top. `None` for an operator that does not
/// wrap from a corner. 疒 stands over and left of its part, 气 over and
/// right of it, 辶 under and left of it.
fn wraps_from(operator: Operator) -> Option<[bool; 4]> {
    match operator {
        Operator::SurroundFromUpperLeft => Some([true, false, false, true]),
        Operator::SurroundFromUpperRight => Some([false, false, true, true]),
        Operator::SurroundFromLowerLeft => Some([true, true, false, false]),
        Operator::SurroundFromLowerRight => Some([false, true, true, false]),
        _ => None,
    }
}

/// The inner slot of a part inside 門, moved down below the bottom bars of
/// the two windows, which stand on each side of the part's middle above it.
/// A part laid at the usual height (閅 閆 閒) ran into those bars. A bar
/// across the middle of an outer part surrounding from above (the 一 of 戌,
/// the box in 冎) is part of what the inner part fits under, as it is, and a
/// level stroke in the lower half (the hook at the foot of 几 in 风) stands
/// beside the part, not over it. The slot keeps at least [`INNER_AT_LEAST`]
/// of the outer slot.
fn below_the_windows(
    ctx: &Context,
    outer: &[PlacedPart],
    slot: Rect,
    inner: Rect,
    density: f64,
) -> Rect {
    let middle = (inner.x0 + inner.x1) / 2.0;
    let mut segments = Vec::new();
    for part in outer {
        let Ok(glyph) = ctx.font.glyph(&part.glyph) else {
            continue;
        };
        let Ok(paths) = skeleton_paths(ctx.font, glyph) else {
            continue;
        };
        let placed = Affine::new(part.transform);
        for path in &paths {
            segments.extend(
                path.segments()
                    .map(|seg| (placed * seg.start(), placed * seg.end())),
            );
        }
    }
    let lowest = segments
        .into_iter()
        .filter_map(|(a, b)| {
            let dy = (b.y - a.y).abs();
            let over = b.x.max(a.x).min(inner.x1) - b.x.min(a.x).max(inner.x0);
            let to_one_side = a.x.max(b.x) < middle || a.x.min(b.x) > middle;
            let above = (a.y + b.y) / 2.0 > (inner.y0 + inner.y1) / 2.0;
            let counts = over > 0.1 * slot.width() && to_one_side && above;
            (dy < 0.2 * (b.x - a.x).abs() && counts).then_some((a.y + b.y) / 2.0)
        })
        .fold(f64::INFINITY, f64::min);
    if !lowest.is_finite() {
        return inner;
    }
    // As far below the bar as a closed side of an enclosure keeps its inner
    // part, and a quarter of a pen more: the bar spans the whole inner part.
    let top = (lowest - ctx.gap_down(density) - ctx.face.pen * 0.5).min(inner.y1);
    // A bar too low for that keeps the part at its least height, crossing
    // the bar a little rather than standing over all of it.
    let top = top.max(inner.y0 + INNER_AT_LEAST * slot.height());
    Rect::new(inner.x0, inner.y0, inner.x1, top.min(inner.y1))
}

/// The skeletons of placed parts, each flattened to a run of points in the
/// character's em.
fn placed_lines(ctx: &Context, placed: &[PlacedPart]) -> Vec<Vec<Point>> {
    let mut paths = Vec::new();
    for part in placed {
        let Ok(glyph) = ctx.font.glyph(&part.glyph) else {
            continue;
        };
        let Ok(own) = skeleton_paths(ctx.font, glyph) else {
            continue;
        };
        let affine = Affine::new(part.transform);
        paths.extend(own.into_iter().map(|p| affine * p));
    }
    polylines(&paths, 2.0)
}

/// The part of the segment from `a` to `b` that lies in `r`, edges
/// included. `r` may reach to infinity on any side.
fn clipped(a: Point, b: Point, r: Rect) -> Option<(Point, Point)> {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let (mut t0, mut t1) = (0.0_f64, 1.0_f64);
    for (p, q) in [
        (-dx, a.x - r.x0),
        (dx, r.x1 - a.x),
        (-dy, a.y - r.y0),
        (dy, r.y1 - a.y),
    ] {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
        } else if p < 0.0 {
            t0 = t0.max(q / p);
        } else {
            t1 = t1.min(q / p);
        }
        if t0 > t1 {
            return None;
        }
    }
    Some((a + (b - a) * t0, a + (b - a) * t1))
}

/// The outer part's bars over and under `room`: the skeleton of the lowest
/// bar above `middle` and of the highest one below it, read where they lie
/// over the room. A bar is a run of nearly level skeleton that lies over
/// more than `least` of the room's width: the bar of 疒 and 广, the box of
/// 户, the top of 气's 乙, the tail of 辶.
fn bars_over(
    lines: &[Vec<Point>],
    room: Rect,
    middle: f64,
    least: f64,
) -> (Option<f64>, Option<f64>) {
    let over = Rect::new(room.x0, f64::NEG_INFINITY, room.x1, f64::INFINITY);
    let (mut above, mut below): (Option<f64>, Option<f64>) = (None, None);
    for line in lines {
        let pieces: Vec<(Point, Point, bool)> = line
            .windows(2)
            .filter(|w| (w[1] - w[0]).hypot() >= 1e-9)
            .map(|w| {
                let level = (w[1].y - w[0].y).abs() <= (w[1].x - w[0].x).abs();
                (w[0], w[1], level)
            })
            .collect();
        for run in pieces.chunk_by(|p, q| p.2 == q.2) {
            if !run[0].2 {
                continue;
            }
            let (x0, x1) = run
                .iter()
                .flat_map(|p| [p.0.x, p.1.x])
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), x| {
                    (lo.min(x), hi.max(x))
                });
            if x1.min(room.x1) - x0.max(room.x0) <= least {
                continue;
            }
            for (a, b, _) in run {
                let Some((p, q)) = clipped(*a, *b, over) else {
                    continue;
                };
                for y in [p.y, q.y] {
                    if y > middle {
                        above = Some(above.map_or(y, |v| v.min(y)));
                    } else {
                        below = Some(below.map_or(y, |v| v.max(y)));
                    }
                }
            }
        }
    }
    (above, below)
}

/// The outer part's walls beside `room`: the skeleton nearest the room on
/// its left and on its right, read in the room's height. A wall is any
/// stroke that stands there wholly on one side of `middle`,
/// upright or aslant: the stem of 辶, the 丿 of 疒 广 and 勹, the hook of 气.
/// A stroke that crosses the middle runs through the room rather than
/// beside it: the 丿 of 戈 crosses its hook under 武's 止, and read as a
/// wall it left 止 no room at all.
fn walls_beside(lines: &[Vec<Point>], room: Rect, middle: f64) -> (Option<f64>, Option<f64>) {
    let band = Rect::new(f64::NEG_INFINITY, room.y0, f64::INFINITY, room.y1);
    let (mut on_left, mut on_right): (Option<f64>, Option<f64>) = (None, None);
    for line in lines {
        let (lo, hi) = line
            .windows(2)
            .filter_map(|w| clipped(w[0], w[1], band))
            .flat_map(|(p, q)| [p.x, q.x])
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), x| {
                (lo.min(x), hi.max(x))
            });
        if lo > hi {
            // Nothing of this stroke stands in the room's height.
            continue;
        }
        if hi < middle {
            on_left = Some(on_left.map_or(hi, |v| v.max(hi)));
        } else if lo > middle {
            on_right = Some(on_right.map_or(lo, |v| v.min(lo)));
        }
    }
    (on_left, on_right)
}

/// How many times at most [`room_from_ink`] reads the bars and the walls.
const ROOM_PASSES: usize = 3;

/// The room that the outer part of an enclosure wrapped from a corner
/// (`wraps`, see [`wraps_from`]) leaves its inner part, read from the outer
/// part's strokes as placed (`outer`), starting from `seed`
/// ([`inner_slot`]).
///
/// The inner part stands as far from the outer part's skeleton as a
/// neighbour does. Below a bar and above a floor (see [`bars_over`]), it
/// stands the gap of a stack and half a pen more, as below the bar of 𠂇
/// before; [`place_inside`] then makes the white between their ink a pen.
/// Beside a wall (see [`walls_beside`]), it stands the gap of two parts side
/// by side. On its two open sides the part reaches the slot's edge, unless
/// a stroke stands there: the 丿 of 勹 runs down the open left side of 句.
///
/// The sides depend on each other: a lower bar shortens the band that the
/// walls are read in, and a wall further in narrows the span that the bars
/// are read over. So loveletter reads the bars, then the walls, and again,
/// until the room stays put. An axis on which the strokes would leave less
/// than [`INNER_AT_LEAST`] of the slot keeps the room that it had.
///
/// Fixed shares of the slot stood in for this room before. They took no
/// account of the drawing: raising the bar of 疒 bought its inner part
/// nothing, and 羊 in 氧 kept a twentieth of the slot free under it.
fn room_from_ink(
    ctx: &Context,
    wraps: [bool; 4],
    outer: &[PlacedPart],
    slot: Rect,
    seed: Rect,
    inner: Natural,
) -> Rect {
    let lines = placed_lines(ctx, outer);
    if lines.is_empty() {
        return seed;
    }
    let beside = ctx.gap_across(inner.vertical);
    let under = ctx.gap_down(inner.horizontal) + ctx.face.pen * 0.5;
    let edge = [slot.x0, slot.y0, slot.x1, slot.y1];
    let seeded = [seed.x0, seed.y0, seed.x1, seed.y1];
    // Where a side goes without a stroke to read: to the slot's edge on an
    // open side, where the seed put it on the outer part's side.
    let unread = |side: usize| {
        if wraps[side] {
            seeded[side]
        } else {
            edge[side]
        }
    };
    let (w, h) = (slot.width(), slot.height());
    // Which side of the room a stroke stands on is read against the
    // seed's middle, which stays put while the room's sides move.
    let middle = seed.center();
    let mut room = seed;
    for _ in 0..ROOM_PASSES {
        let before = room;
        let (bar, floor) = bars_over(&lines, room, middle.y, 0.25 * w);
        let top = bar.map_or(unread(3), |y| (y - under).min(slot.y1));
        let bottom = floor.map_or(unread(1), |y| (y + under).max(slot.y0));
        if top - bottom >= INNER_AT_LEAST * h {
            room = Rect::new(room.x0, bottom, room.x1, top);
        }
        let (on_left, on_right) = walls_beside(&lines, room, middle.x);
        let left = on_left.map_or(unread(0), |x| (x + beside).max(slot.x0));
        let right = on_right.map_or(unread(2), |x| (x - beside).min(slot.x1));
        if right - left >= INNER_AT_LEAST * w {
            room = Rect::new(left, room.y0, right, room.y1);
        }
        let moved = (room.x0 - before.x0).abs()
            + (room.y0 - before.y0).abs()
            + (room.x1 - before.x1).abs()
            + (room.y1 - before.y1).abs();
        if moved < 0.5 {
            break;
        }
    }
    room
}

/// The inner slot of a part wrapped from the upper right by a whole
/// character, moved down below the lowest bar of the outer part as it was
/// placed: a nearly level stroke that covers a quarter of the slot over the
/// inner part. This is the rule of layout engine 2, kept for an outer part
/// that is not a frame (see [`room_from_ink`]). The slot keeps at least
/// [`INNER_AT_LEAST`] of the outer slot.
fn below_the_bar(ctx: &Context, outer: &PlacedPart, slot: Rect, inner: Rect, density: f64) -> Rect {
    let Ok(glyph) = ctx.font.glyph(&outer.glyph) else {
        return inner;
    };
    let Ok(paths) = skeleton_paths(ctx.font, glyph) else {
        return inner;
    };
    let placed = Affine::new(outer.transform);
    let lowest = paths
        .iter()
        .flat_map(|path| path.segments().collect::<Vec<_>>())
        .filter_map(|seg| {
            let (a, b) = (placed * seg.start(), placed * seg.end());
            let dy = (b.y - a.y).abs();
            // A bar: nearly level, and long enough over the inner part to
            // cover it. The top bar of 殳 in 𣪊 (彀 穀) is level and long,
            // but it stands beside the inner part, not over it.
            let over = b.x.max(a.x).min(inner.x1) - b.x.min(a.x).max(inner.x0);
            let counts = over > 0.25 * slot.width();
            (dy < 0.2 * (b.x - a.x).abs() && counts).then_some((a.y + b.y) / 2.0)
        })
        .fold(f64::INFINITY, f64::min);
    if !lowest.is_finite() {
        return inner;
    }
    // As far below the bar as a closed side of an enclosure keeps its inner
    // part, and a quarter of a pen more: the bar spans the whole inner part.
    let top = (lowest - ctx.gap_down(density) - ctx.face.pen * 0.5).min(inner.y1);
    // A bar too low for that keeps the part at its least height, crossing
    // the bar a little rather than standing over all of it.
    let top = top.max(inner.y0 + INNER_AT_LEAST * slot.height());
    Rect::new(inner.x0, inner.y0, inner.x1, top.min(inner.y1))
}

/// The inner slot of a part wrapped from the upper right by a whole
/// character (see [`a_frame_from_the_upper_right`]), moved right of any
/// stroke of the outer part that comes down its left side, as layout engine
/// 2 did. The slot keeps at least [`INNER_AT_LEAST`] of the outer slot.
fn right_of_the_stroke(
    ctx: &Context,
    outer: &PlacedPart,
    slot: Rect,
    inner: Rect,
    density: f64,
) -> Rect {
    let Ok(glyph) = ctx.font.glyph(&outer.glyph) else {
        return inner;
    };
    let Ok(paths) = skeleton_paths(ctx.font, glyph) else {
        return inner;
    };
    let placed = Affine::new(outer.transform);
    let middle = (inner.x0 + inner.x1) / 2.0;
    let paths: Vec<BezPath> = paths.iter().map(|p| placed * p.clone()).collect();
    let rightmost = polylines(&paths, 2.0)
        .into_iter()
        .flatten()
        .filter(|p| p.y > inner.y0 && p.y < inner.y1 && p.x < middle)
        .map(|p| p.x)
        .fold(f64::NEG_INFINITY, f64::max);
    if !rightmost.is_finite() {
        return inner;
    }
    let left = (rightmost + ctx.gap_across(density) + ctx.face.pen * 0.5).max(inner.x0);
    if inner.x1 - left < INNER_AT_LEAST * slot.width() {
        return inner;
    }
    Rect::new(left, inner.y0, inner.x1, inner.y1)
}

/// The inner slot of a part wrapped from the upper right by a whole
/// character (see [`a_frame_from_the_upper_right`]), moved left of any
/// stroke of the outer part that stands wholly in the right half beside it,
/// as layout engine 2 did. Only the length of a stroke beside the inner
/// part counts, and a stroke that crosses the middle beside the part leaves
/// the slot alone. The slot keeps at least [`INNER_AT_LEAST`] of the outer
/// slot.
fn left_of_the_strokes(
    ctx: &Context,
    outer: &PlacedPart,
    slot: Rect,
    inner: Rect,
    density: f64,
) -> Rect {
    let Ok(glyph) = ctx.font.glyph(&outer.glyph) else {
        return inner;
    };
    let Ok(paths) = skeleton_paths(ctx.font, glyph) else {
        return inner;
    };
    let placed = Affine::new(outer.transform);
    let middle = (inner.x0 + inner.x1) / 2.0;
    let paths: Vec<BezPath> = paths.iter().map(|p| placed * p.clone()).collect();
    let leftmost = polylines(&paths, 2.0)
        .into_iter()
        .map(|line| {
            line.into_iter()
                .filter(|p| p.y > inner.y0 && p.y < inner.y1)
                .collect::<Vec<_>>()
        })
        .filter(|beside| beside.iter().all(|p| p.x > middle))
        .flatten()
        .filter(|p| p.x < inner.x1)
        .map(|p| p.x)
        .fold(f64::INFINITY, f64::min);
    if !leftmost.is_finite() {
        return inner;
    }
    let right = (leftmost - ctx.gap_across(density) - ctx.face.pen * 0.5).min(inner.x1);
    if right - inner.x0 < INNER_AT_LEAST * slot.width() {
        return inner;
    }
    Rect::new(inner.x0, inner.y0, right, inner.y1)
}

/// Insets `a` and `b` from the two sides of a span `size` long, scaled down
/// together so that the span keeps at least [`INNER_AT_LEAST`] of itself.
fn fit_insets(a: f64, b: f64, size: f64) -> (f64, f64) {
    let most = size * (1.0 - INNER_AT_LEAST);
    if a + b <= most || a + b <= 0.0 {
        (a, b)
    } else {
        let k = most / (a + b);
        (a * k, b * k)
    }
}

/// Which way the parts of a row or a stack follow each other.
#[derive(Clone, Copy, PartialEq)]
enum Line {
    /// Side by side, from left to right (⿰ ⿲).
    Across,
    /// Stacked, from top to bottom (⿱ ⿳).
    Down,
}

/// How many times at most a row or a stack is laid out: once, then again
/// while its parts lack white. The second layout nearly always gives
/// enough; the third catches a part that its new slot moved.
const WHITE_PASSES: usize = 3;

/// Place the parts of a row or a stack in `slot`, their slots a gap apart.
///
/// The ink of a part reaches beyond its skeleton: half a pen across a bar,
/// and as far as the terminal reaches past a stroke's end. Two parts that
/// both reach the edge of their slots then keep less white between their
/// ink than the gap. After each layout, loveletter measures the white
/// between each two neighbours (see [`InkRead`]). A gap whose white is short
/// of the least white grows by what is missing, and the parts are laid out
/// again. Parts that already stand clear keep the gap as it was.
fn place_in_line(
    ctx: &Context,
    parts: &[Measured],
    positions: &[Position],
    slot: Rect,
    line: Line,
    around: Around,
    out: &mut Vec<PlacedPart>,
) {
    let naturals: Vec<Natural> = parts.iter().map(Measured::natural).collect();
    let across = line == Line::Across;
    let density = naturals
        .iter()
        .map(|n| if across { n.vertical } else { n.horizontal })
        .sum::<f64>()
        / naturals.len() as f64;
    let length = if across { slot.width() } else { slot.height() };
    let most = length * GAPS_AT_MOST / (parts.len() - 1).max(1) as f64;
    let (gap, white) = if across {
        (ctx.gap_across(density), ctx.white_across(density))
    } else {
        (ctx.gap_down(density), ctx.white_down(density))
    };
    let mut gaps = vec![gap.min(most); parts.len().saturating_sub(1)];
    let before = out.len();
    for pass in 1..=WHITE_PASSES {
        out.truncate(before);
        let placed = lay_line(
            ctx, parts, &naturals, positions, slot, line, &gaps, around, out,
        );
        if pass == WHITE_PASSES {
            break;
        }
        let mut widened = false;
        for (i, gap) in gaps.iter_mut().enumerate() {
            if *gap >= most {
                continue;
            }
            let mut read = ctx.ink.borrow_mut();
            let (Some(a), Some(b)) = (
                read.ink(ctx, &out[placed[i].clone()]),
                read.ink(ctx, &out[placed[i + 1].clone()]),
            ) else {
                continue;
            };
            let between = if across { b.x0 - a.x1 } else { a.y0 - b.y1 };
            let missing = white - between;
            // Less than half a unit is rounding, not a lack of white.
            if missing > 0.5 {
                *gap = (*gap + missing).min(most);
                widened = true;
            }
        }
        if !widened {
            break;
        }
    }
}

/// Lay the parts of a row or a stack out once, their slots `gaps` apart,
/// and say which of the placed parts in `out` each part became.
#[allow(clippy::too_many_arguments)]
fn lay_line(
    ctx: &Context,
    parts: &[Measured],
    naturals: &[Natural],
    positions: &[Position],
    slot: Rect,
    line: Line,
    gaps: &[f64],
    around: Around,
    out: &mut Vec<PlacedPart>,
) -> Vec<std::ops::Range<usize>> {
    let least = if parts.len() == 2 { 0.2 } else { 0.15 };
    let widths: Vec<f64> = naturals.iter().map(|n| n.width).collect();
    let heights: Vec<f64> = naturals.iter().map(|n| n.height).collect();
    let mut placed = Vec::with_capacity(parts.len());
    match line {
        Line::Across => {
            let room = slot.width() - gaps.iter().sum::<f64>();
            let stems: Vec<f64> = naturals.iter().map(|n| n.vertical).collect();
            // A part's share of the row follows its weight, which is the
            // square root of width times density. Multiplying the width by
            // the square of `give` therefore multiplies the weight by
            // `give`: a whole 糸 that stands for 糹 weighs what its give
            // allows.
            let weighed: Vec<f64> = widths
                .iter()
                .zip(gives(parts, positions, around.at_left))
                .map(|(w, give)| w * give * give)
                .collect();
            let grows = growing_forms(parts, positions);
            let sizes = split(
                naturals,
                &weighed,
                &heights,
                &stems,
                room,
                slot.height(),
                least,
                &grows,
            );
            let across = around.across + parts.len() - 1;
            let sizes = widen_squeezed_bases(naturals, &sizes, slot.height(), across);
            // What a form at its limit leaves (see `split`) goes to both
            // ends of the row.
            let spare = (room - sizes.iter().sum::<f64>()).max(0.0);
            let mut x = slot.x0 + spare / 2.0;
            for (i, (part, w)) in parts.iter().zip(sizes).enumerate() {
                let sub = Rect::new(x, slot.y0, x + w, slot.y1);
                let first = out.len();
                let beside = Around {
                    at_left: around.at_left && i == 0,
                    across: around.across + parts.len() - 1,
                    grows: grows[i],
                };
                place(ctx, part, sub, positions[i], w / room, beside, out);
                placed.push(first..out.len());
                x += w + gaps.get(i).copied().unwrap_or(0.0);
            }
        }
        Line::Down => {
            let room = slot.height() - gaps.iter().sum::<f64>();
            let bars: Vec<f64> = naturals.iter().map(|n| n.horizontal).collect();
            let sizes = split(
                naturals,
                &heights,
                &widths,
                &bars,
                room,
                slot.width(),
                least,
                &[],
            );
            let mut top = slot.y1;
            for (i, (part, h)) in parts.iter().zip(sizes).enumerate() {
                let sub = Rect::new(slot.x0, top - h, slot.x1, top);
                let first = out.len();
                place(ctx, part, sub, positions[i], h / room, around.kept(), out);
                placed.push(first..out.len());
                top -= h + gaps.get(i).copied().unwrap_or(0.0);
            }
        }
    }
    placed
}

/// The ink of placed parts, as a line of parts reads it from their
/// skeletons, without drawing them.
///
/// Each placed skeleton segment reaches half a pen to each side, as a pen
/// drawn along it with flat ends: a bar reaches half a pen past its
/// skeleton, and a stem ends at its skeleton. This measure follows the
/// part's scale exactly, but a real stroke ends otherwise. A round end
/// reaches further, and a tapered 撇 reaches less. So the same measure is
/// taken once on the part as the font drew it, and on each side the
/// difference from the part's own outline corrects the placed measure. The
/// correction follows the pen, not the part's scale, because the character
/// draws the part from its skeleton with the character's pen.
///
/// The read keeps each part's skeleton paths, bounds and corrections for
/// every row and stack of the character, and for each time one is laid out
/// again.
#[derive(Default)]
struct InkRead {
    parts: HashMap<String, Option<PartInk>>,
    bounds: HashMap<String, Option<Rect>>,
}

/// What [`InkRead`] keeps of a part: its skeleton paths, and how much
/// further its outline reaches than the flat-ended measure on the left,
/// bottom, right and top, at the part's own pen.
struct PartInk {
    paths: Vec<BezPath>,
    beyond: [f64; 4],
    pen: f64,
}

/// Where a pen of half-width `half`, drawn with flat ends along `paths`,
/// reaches. `None` when the paths draw nothing.
fn flat_ended_ink(paths: &[BezPath], half: f64) -> Option<Rect> {
    let mut extent: Option<Rect> = None;
    for line in polylines(paths, 2.0) {
        for pair in line.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let length = (b - a).hypot();
            if length < 1e-9 {
                continue;
            }
            let across = half * ((b.y - a.y) / length).abs();
            let down = half * ((b.x - a.x) / length).abs();
            let r = Rect::new(
                a.x.min(b.x) - across,
                a.y.min(b.y) - down,
                a.x.max(b.x) + across,
                a.y.max(b.y) + down,
            );
            extent = Some(extent.map_or(r, |e| e.union(r)));
        }
    }
    extent
}

impl InkRead {
    /// The skeleton bounds of the glyph `name`, read once. `None` when it
    /// draws nothing or cannot be read.
    fn skeleton(&mut self, font: &Font, name: &str) -> Option<Rect> {
        *self.bounds.entry(name.to_owned()).or_insert_with(|| {
            let glyph = font.glyph(name).ok()?;
            measure_part(font, glyph).ok().flatten().map(|m| m.rect())
        })
    }

    /// Where the ink of `placed` reaches, together. A part whose skeleton or
    /// outline cannot be read reaches half a pen past its skeleton bounds on
    /// every side. `None` when a part's skeleton bounds are not known.
    fn ink(&mut self, ctx: &Context, placed: &[PlacedPart]) -> Option<Rect> {
        let half = ctx.face.pen / 2.0;
        let mut extent: Option<Rect> = None;
        for p in placed {
            let affine = Affine::new(p.transform);
            let skeleton = affine.transform_rect_bbox(self.skeleton(ctx.font, &p.glyph)?);
            let [a, b, c, d, _, _] = p.transform;
            let part = self
                .parts
                .entry(p.glyph.clone())
                .or_insert_with(|| PartInk::read(ctx.font, &p.glyph));
            let ink = match part {
                Some(part) if b == 0.0 && c == 0.0 => {
                    let placed_paths: Vec<BezPath> = part
                        .paths
                        .iter()
                        .map(|path| affine * path.clone())
                        .collect();
                    let flat = flat_ended_ink(&placed_paths, half).unwrap_or(skeleton);
                    let k = ctx.face.pen / part.pen;
                    let [mut l, mut bottom, mut r, mut top] = part.beyond.map(|v| v * k);
                    // A part mirrored across an axis reaches on the other side.
                    if a < 0.0 {
                        std::mem::swap(&mut l, &mut r);
                    }
                    if d < 0.0 {
                        std::mem::swap(&mut bottom, &mut top);
                    }
                    // A tapered end reaches less far than a flat one, but
                    // the ink still reaches the skeleton.
                    Rect::new(
                        (flat.x0 - l).min(skeleton.x0),
                        (flat.y0 - bottom).min(skeleton.y0),
                        (flat.x1 + r).max(skeleton.x1),
                        (flat.y1 + top).max(skeleton.y1),
                    )
                }
                _ => skeleton.inflate(half, half),
            };
            extent = Some(extent.map_or(ink, |e| e.union(ink)));
        }
        extent
    }
}

impl PartInk {
    /// Read `name`'s skeleton paths and outline. `None` when it has no
    /// outline to compare with, or its paths cannot be read.
    fn read(font: &Font, name: &str) -> Option<PartInk> {
        let glyph = font.glyph(name).ok()?;
        let paths = skeleton_paths(font, glyph).ok()?;
        let pen = font.pen_of(glyph).width;
        if pen <= 0.0 {
            return None;
        }
        let flat = flat_ended_ink(&paths, pen / 2.0)?;
        let mut outline: Option<Rect> = None;
        for contour in &glyph.outline {
            let r = contour.path.to_bezpath().ok()?.bounding_box();
            outline = Some(outline.map_or(r, |o| o.union(r)));
        }
        let outline = outline?;
        Some(PartInk {
            paths,
            beyond: [
                flat.x0 - outline.x0,
                flat.y0 - outline.y0,
                outline.x1 - flat.x1,
                outline.y1 - flat.y1,
            ],
            pen,
        })
    }
}

fn place(
    ctx: &Context,
    node: &Measured,
    slot: Rect,
    position: Position,
    share: f64,
    around: Around,
    out: &mut Vec<PlacedPart>,
) {
    match node {
        Measured::Part {
            ch,
            chosen,
            measure,
            natural,
        } => {
            let (affine, scale) = fit(measure, natural.form, slot, around);
            // A base made smaller evenly is only smaller. A base scaled more
            // than a quarter further one way than the other is squeezed, and
            // a form drawn for the slot would look better.
            let aspect = scale[0].max(scale[1]) / scale[0].min(scale[1]).max(1e-6);
            let note = (chosen.squeezed
                && !matches!(
                    position,
                    Position::Inner | Position::Middle | Position::Outer
                )
                && aspect > SQUEEZE_WORTH_A_FORM)
                .then(|| {
                    format!(
                        "no {} form of {ch} in the font: {ch} squeezed to {} × {}; draw one as \
                         `{}.{}` (or say which glyph is one with `glyph position-form`) and \
                         compose again",
                        position.name(),
                        tidy(scale[0]),
                        tidy(scale[1]),
                        chosen.glyph,
                        position.name()
                    )
                });
            let share = (share * 100.0).round() / 100.0;
            // A squeezed base drawn from parts side by side keeps the white
            // between those parts (see `drawn_apart`). An enclosure's outer
            // part is a frame: its parts stay as they are drawn.
            if chosen.squeezed
                && position != Position::Outer
                && let Some(apart) = drawn_apart(ctx, &chosen.glyph, affine)
            {
                let of = format!("{ch} {}", code_point(*ch));
                for (i, (glyph, placed)) in apart.into_iter().enumerate() {
                    let coeffs = placed.as_coeffs();
                    let own = ctx
                        .font
                        .glyphs
                        .get(&glyph)
                        .and_then(|g| g.unicodes.first().copied());
                    out.push(PlacedPart {
                        position,
                        ch: own.unwrap_or(*ch),
                        form: Some(format!(
                            "{glyph}, a part of {of}, set apart from its neighbour to keep \
                             the white between them"
                        )),
                        glyph,
                        squeezed: true,
                        share,
                        scale: [coeffs[0], coeffs[3]].map(|v| (v * 1000.0).round() / 1000.0),
                        transform: coeffs.map(|v| (v * 1000.0).round() / 1000.0),
                        note: if i == 0 { note.clone() } else { None },
                    });
                }
                return;
            }
            out.push(PlacedPart {
                position,
                ch: *ch,
                glyph: chosen.glyph.clone(),
                form: chosen.form.clone(),
                squeezed: chosen.squeezed,
                share,
                scale: [
                    (scale[0] * 1000.0).round() / 1000.0,
                    (scale[1] * 1000.0).round() / 1000.0,
                ],
                transform: affine.as_coeffs().map(|v| (v * 1000.0).round() / 1000.0),
                note,
            });
        }
        Measured::Composite {
            operator, parts, ..
        } => {
            let positions = operator.positions();
            let naturals: Vec<Natural> = parts.iter().map(Measured::natural).collect();
            let around = around.kept();
            match operator.arrangement() {
                Arrangement::Across => {
                    place_in_line(ctx, parts, positions, slot, Line::Across, around, out);
                }
                Arrangement::Down => {
                    place_in_line(ctx, parts, positions, slot, Line::Down, around, out);
                }
                Arrangement::Nested => match operator {
                    Operator::HorizontalReflection => {
                        let before = out.len();
                        place(ctx, &parts[0], slot, Position::Outer, 1.0, around, out);
                        mirror(
                            out,
                            before,
                            slot,
                            Affine::new([-1.0, 0.0, 0.0, 1.0, slot.x0 + slot.x1, 0.0]),
                        );
                    }
                    Operator::Rotation => {
                        let before = out.len();
                        place(ctx, &parts[0], slot, Position::Outer, 1.0, around, out);
                        mirror(
                            out,
                            before,
                            slot,
                            Affine::new([
                                -1.0,
                                0.0,
                                0.0,
                                -1.0,
                                slot.x0 + slot.x1,
                                slot.y0 + slot.y1,
                            ]),
                        );
                    }
                    Operator::Overlaid => {
                        place(ctx, &parts[0], slot, Position::Outer, 1.0, around, out);
                        place(ctx, &parts[1], slot, Position::Inner, 1.0, around, out);
                    }
                    _ => {
                        let density = naturals.iter().map(|n| n.vertical).fold(0.0, f64::max);
                        let inner = inner_slot(ctx, *operator, slot, density);
                        if let Some(beside) = beside_instead(ctx, *operator, parts, slot, inner) {
                            place(ctx, &beside, slot, position, share, around, out);
                        } else {
                            let outer_from = out.len();
                            place(ctx, &parts[0], slot, Position::Outer, 1.0, around, out);
                            let outer = &out[outer_from..];
                            let natural = parts[1].natural();
                            let below = if *operator == Operator::SurroundFromAbove {
                                below_the_windows(ctx, outer, slot, inner, density)
                            } else {
                                inner
                            };
                            let inner = if below.y1 < inner.y1 {
                                // Below the windows of 門 nothing stands
                                // beside the part, so it takes the counter's
                                // width and comes down nearly to its foot, as
                                // inside a closed box. Kept at the usual size,
                                // 开 in 開 shrank to a speck and 開 read as 閑.
                                let gx = ctx.gap_across(density) + ctx.face.pen * 0.25;
                                let gy = ctx.gap_down(density) + ctx.face.pen * 0.25;
                                Rect::new(
                                    slot.x0 + gx,
                                    (slot.y0 + gy).min(below.y0),
                                    slot.x1 - gx,
                                    below.y1,
                                )
                            } else if *operator == Operator::SurroundFromUpperRight
                                && !a_frame_from_the_upper_right(ctx, &parts[0])
                            {
                                // A whole character wrapping from the upper
                                // right (頃 in 潁) leaves no room of its own:
                                // the part keeps engine 2's place.
                                let below = outer
                                    .last()
                                    .map_or(inner, |o| below_the_bar(ctx, o, slot, inner, density));
                                let right = outer.last().map_or(below, |o| {
                                    right_of_the_stroke(ctx, o, slot, below, density)
                                });
                                outer.last().map_or(right, |o| {
                                    left_of_the_strokes(ctx, o, slot, right, density)
                                })
                            } else if let Some(wraps) = wraps_from(*operator) {
                                room_from_ink(ctx, wraps, outer, slot, inner, natural)
                            } else {
                                inner
                            };
                            place_inside(
                                ctx, *operator, &parts[1], slot, inner, outer_from, around, out,
                            );
                        }
                    }
                },
            }
        }
    }
}

/// The sides of an enclosure that its outer part closes: left, bottom,
/// right and top. A closed top or bottom is a bar. A closed left or right
/// counts only where it is a stem from top to bottom (囗 匚 门 凵). The 丿 of
/// 广 and 𠂇 and the hook of 勹 run aslant beside the part, and the box of
/// their ink says nothing of the white beside them. The room keeps the
/// part clear of them instead (see [`walls_beside`]).
fn closed_sides(operator: Operator) -> [bool; 4] {
    match operator {
        Operator::FullSurround => [true, true, true, true],
        Operator::SurroundFromAbove => [true, false, true, true],
        Operator::SurroundFromBelow => [true, true, true, false],
        Operator::SurroundFromLeft => [true, true, false, true],
        Operator::SurroundFromRight => [false, true, true, true],
        Operator::SurroundFromUpperLeft | Operator::SurroundFromUpperRight => {
            [false, false, false, true]
        }
        Operator::SurroundFromLowerLeft | Operator::SurroundFromLowerRight => {
            [false, true, false, false]
        }
        _ => [false; 4],
    }
}

/// Place the inner part of an enclosure in `inner`, whose outer part was
/// placed in `out` from `outer_from` on. The inner part keeps white from the
/// outer part's ink on every closed side: a pen below a closed top and above
/// a closed bottom, as a stack does (see [`Context::white_down`]), and a
/// quarter of a pen beside a stem, as a row does. The insets of
/// [`inner_slot`] count from the skeletons, so 国 区 and the part under 广's
/// bar kept only 0.25 to 0.45 of a pen above and below, and the 㐅 of 区
/// touched the stem of 匚. After each layout, loveletter measures that
/// white, moves each short side of the slot in by what is missing, and lays
/// the part out again. The slot keeps at least [`INNER_AT_LEAST`] of the
/// outer slot.
#[allow(clippy::too_many_arguments)]
fn place_inside(
    ctx: &Context,
    operator: Operator,
    inside: &Measured,
    slot: Rect,
    inner: Rect,
    outer_from: usize,
    around: Around,
    out: &mut Vec<PlacedPart>,
) {
    let closed = closed_sides(operator);
    let natural = inside.natural();
    let (across, down) = (
        ctx.white_across(natural.vertical),
        ctx.white_down(natural.horizontal),
    );
    let from = out.len();
    let mut room = inner;
    for pass in 1..=WHITE_PASSES {
        out.truncate(from);
        place(ctx, inside, room, Position::Inner, 1.0, around.kept(), out);
        if pass == WHITE_PASSES || !closed.contains(&true) {
            break;
        }
        let Some(ink) = ctx.ink.borrow_mut().ink(ctx, &out[from..]) else {
            break;
        };
        let facing = facing_ink(ctx, &out[outer_from..from], ink);
        let between = [
            facing[0].map(|x| ink.x0 - x),
            facing[1].map(|y| ink.y0 - y),
            facing[2].map(|x| x - ink.x1),
            facing[3].map(|y| y - ink.y1),
        ];
        // How far each side of the slot moves in. Less than half a unit is
        // rounding, not a lack of white.
        let mut moves = [0.0; 4];
        for side in 0..4 {
            let least = if side % 2 == 0 { across } else { down };
            if let (true, Some(between)) = (closed[side], between[side]) {
                let missing = least - between;
                if missing > 0.5 {
                    moves[side] = missing;
                }
            }
        }
        // The slot keeps its least width and height; two opposite sides give
        // way together.
        for (a, b, size, least) in [
            (0, 2, room.width(), INNER_AT_LEAST * slot.width()),
            (1, 3, room.height(), INNER_AT_LEAST * slot.height()),
        ] {
            let free = (size - least).max(0.0);
            if moves[a] + moves[b] > free {
                let k = free / (moves[a] + moves[b]);
                moves[a] *= k;
                moves[b] *= k;
            }
        }
        if moves.iter().sum::<f64>() <= 0.5 {
            break;
        }
        room = Rect::new(
            room.x0 + moves[0],
            room.y0 + moves[1],
            room.x1 - moves[2],
            room.y1 - moves[3],
        );
    }
}

/// How much of the inner part's width a bar of the outer part must lie
/// over (or of its height a stem must lie beside) to count as closing that
/// side (see [`facing_ink`]).
const FACES_AT_LEAST: f64 = 0.5;

/// The outer part's ink nearest to `inner`, the inner part's ink, on each
/// side: left, bottom, right and top. Below and above, it is the edge of the
/// nearest bar: a run of nearly level skeleton that lies over at least
/// [`FACES_AT_LEAST`] of the inner part's width. Beside it, it is the edge
/// of the nearest stem: a run of nearly upright skeleton beside as much of
/// its height. The bars of 囗 匚 and 广 lie over the whole part. The middle
/// bar of 方 in 𭤨 (斿 is ⿸𭤨子) reaches over only the edge of 子, and
/// counted as a bar it pushed 子 down to a third of its height. A bar's edge
/// is read where it lies over the part, and a stem's where it stands beside
/// it. A stroke's ink reaches half a pen to each side of its skeleton.
fn facing_ink(ctx: &Context, outer: &[PlacedPart], inner: Rect) -> [Option<f64>; 4] {
    let half = ctx.face.pen / 2.0;
    let middle = inner.center();
    let over_the_part = Rect::new(inner.x0, f64::NEG_INFINITY, inner.x1, f64::INFINITY);
    let beside_the_part = Rect::new(f64::NEG_INFINITY, inner.y0, f64::INFINITY, inner.y1);
    let mut facing: [Option<f64>; 4] = [None; 4];
    let mut keep = |side: usize, edge: f64| {
        // The nearest: the largest edge on the left and below, the smallest
        // on the right and above.
        let nearer = |e: f64| if side < 2 { e.max(edge) } else { e.min(edge) };
        facing[side] = Some(facing[side].map_or(edge, nearer));
    };
    for part in outer {
        let Ok(glyph) = ctx.font.glyph(&part.glyph) else {
            continue;
        };
        let Ok(paths) = skeleton_paths(ctx.font, glyph) else {
            continue;
        };
        let placed = Affine::new(part.transform);
        let paths: Vec<BezPath> = paths.iter().map(|p| placed * p.clone()).collect();
        for line in polylines(&paths, 2.0) {
            // Each piece: its ends, whether it is level, and how far its ink
            // reaches past its skeleton across it.
            let pieces: Vec<(Point, Point, bool, f64)> = line
                .windows(2)
                .filter_map(|w| {
                    let (a, b) = (w[0], w[1]);
                    let (dx, dy) = (b.x - a.x, b.y - a.y);
                    let length = dx.hypot(dy);
                    (length >= 1e-9).then(|| {
                        let level = dy.abs() <= dx.abs();
                        let across = if level { dx.abs() } else { dy.abs() };
                        (a, b, level, half * across / length)
                    })
                })
                .collect();
            // Runs of pieces that are all level or all upright.
            for run in pieces.chunk_by(|p, q| p.2 == q.2) {
                let level = run[0].2;
                let points = run.iter().flat_map(|p| [p.0, p.1]);
                let (x0, x1, y0, y1) = points.fold(
                    (
                        f64::INFINITY,
                        f64::NEG_INFINITY,
                        f64::INFINITY,
                        f64::NEG_INFINITY,
                    ),
                    |(x0, x1, y0, y1), p| (x0.min(p.x), x1.max(p.x), y0.min(p.y), y1.max(p.y)),
                );
                if level {
                    let over = x1.min(inner.x1) - x0.max(inner.x0);
                    if over < FACES_AT_LEAST * inner.width() {
                        continue;
                    }
                    // Read where the bar lies over the part: the tail of
                    // 辶 rises beside 进's 井, not under it.
                    let over = run
                        .iter()
                        .filter_map(|p| clipped(p.0, p.1, over_the_part).map(|(a, b)| (a, b, p.3)));
                    if y0 > middle.y {
                        let edge = over.map(|(a, b, reach)| a.y.min(b.y) - reach);
                        keep(3, edge.fold(f64::INFINITY, f64::min));
                    } else if y1 < middle.y {
                        let edge = over.map(|(a, b, reach)| a.y.max(b.y) + reach);
                        keep(1, edge.fold(f64::NEG_INFINITY, f64::max));
                    }
                } else {
                    let beside = y1.min(inner.y1) - y0.max(inner.y0);
                    if beside < FACES_AT_LEAST * inner.height() {
                        continue;
                    }
                    let beside = run.iter().filter_map(|p| {
                        clipped(p.0, p.1, beside_the_part).map(|(a, b)| (a, b, p.3))
                    });
                    if x1 < middle.x {
                        let edge = beside.map(|(a, b, reach)| a.x.max(b.x) + reach);
                        keep(0, edge.fold(f64::NEG_INFINITY, f64::max));
                    } else if x0 > middle.x {
                        let edge = beside.map(|(a, b, reach)| a.x.min(b.x) - reach);
                        keep(2, edge.fold(f64::INFINITY, f64::min));
                    }
                }
            }
        }
    }
    facing
}

/// The least share of its own width (or height) that a part keeps when it
/// is drawn apart (see [`drawn_apart`]): the gaps never take more than this
/// from the parts.
const APART_KEEPS_AT_LEAST: f64 = 0.8;

/// A squeezed base drawn from parts side by side, placed by `placed`, as
/// those parts drawn one by one where the squeeze took the white between
/// them. `None` when the base is drawn otherwise, or keeps its white.
///
/// The template's 阿 is 阝 and 可 a pen apart. Squeezed into the right of 啊
/// to 0.58 of its width, its gap shrank with it, the pen did not, and 阝 and
/// 可 came out 1 unit apart. So loveletter measures the white between the
/// ink of the parts as placed, as a row does (see [`place_in_line`]). The
/// least white is what the part keeps at its own size, up to what a row
/// keeps (a quarter of a pen). Where it falls short by more than a tenth of
/// a pen, the parts keep the part's box, and each is made a little narrower
/// so that the gap grows by what is missing. Each part keeps its own height
/// and place. A part drawn from stacked parts stays whole: its parts are
/// set as the font's drawing of it sets them (早 in 草 keeps its 十 close
/// under 日).
fn drawn_apart(ctx: &Context, name: &str, placed: Affine) -> Option<Vec<(String, Affine)>> {
    let glyph = ctx.font.glyphs.get(name)?;
    if !glyph.strokes.is_empty()
        || !glyph.shapes.is_empty()
        || glyph.baked
        || glyph.components.len() < 2
    {
        return None;
    }
    let [_, b, c, _, _, _] = placed.as_coeffs();
    if b != 0.0 || c != 0.0 {
        return None;
    }
    let mut read = ctx.ink.borrow_mut();
    let mut parts: Vec<(String, Affine, Rect)> = Vec::with_capacity(glyph.components.len());
    for component in &glyph.components {
        let own = Affine::new(component.transform);
        let [_, b, c, _, _, _] = own.as_coeffs();
        if b != 0.0 || c != 0.0 {
            return None;
        }
        let bounds = read.skeleton(ctx.font, &component.base)?;
        parts.push((component.base.clone(), own, own.transform_rect_bbox(bounds)));
    }
    // Side by side, as the part draws them: each part's box clear of the
    // next one's.
    parts.sort_by(|p, q| p.2.x0.total_cmp(&q.2.x0));
    if !parts.windows(2).all(|w| w[1].2.x0 >= w[0].2.x1 - 1.0) {
        return None;
    }
    // The white between neighbours, at the part's own size and as placed.
    let as_placed = |by: Affine, of: &(String, Affine, Rect)| PlacedPart {
        position: Position::Inner,
        ch: ' ',
        glyph: of.0.clone(),
        form: None,
        squeezed: false,
        share: 1.0,
        scale: [1.0, 1.0],
        transform: (by * of.1).as_coeffs(),
        note: None,
    };
    let whites = |read: &mut InkRead, by: Affine| -> Option<Vec<f64>> {
        let inks: Vec<Rect> = parts
            .iter()
            .map(|p| read.ink(ctx, &[as_placed(by, p)]))
            .collect::<Option<_>>()?;
        Some(inks.windows(2).map(|w| w[1].x0 - w[0].x1).collect())
    };
    let own = whites(&mut read, Affine::IDENTITY)?;
    let now = whites(&mut read, placed)?;
    let mut stems = 0.0;
    for p in &parts {
        stems += measure_part(ctx.font, ctx.font.glyphs.get(&p.0)?)
            .ok()??
            .vertical as f64;
    }
    let least = ctx.white_across(stems / parts.len() as f64);
    // A part scaled a little loses a unit or two of white, which nobody
    // sees. So only a loss of a tenth of a pen counts.
    let worth = ctx.face.pen * 0.1;
    let missing: Vec<f64> = own
        .iter()
        .zip(&now)
        .map(|(own, now)| {
            let m = own.min(least) - now;
            if m > worth { m } else { 0.0 }
        })
        .collect();
    let total: f64 = missing.iter().sum();
    if total <= 0.0 {
        return None;
    }
    // The parts' boxes as placed, from left to right: they keep the part's
    // outer edges, give up `total` of their width together, and keep their
    // order.
    let boxes: Vec<(f64, f64)> = parts
        .iter()
        .map(|p| {
            let r = placed.transform_rect_bbox(p.2);
            (r.x0, r.x1)
        })
        .collect();
    let widths: f64 = boxes.iter().map(|(x0, x1)| x1 - x0).sum();
    if widths <= 0.0 {
        return None;
    }
    let k = ((widths - total) / widths).max(APART_KEEPS_AT_LEAST);
    let given = widths * (1.0 - k);
    let mut out = Vec::with_capacity(parts.len());
    let mut at = boxes[0].0;
    for (i, (p, (x0, x1))) in parts.iter().zip(&boxes).enumerate() {
        // Narrow the part about its left edge, then move it to where it
        // begins now.
        let narrowed = Affine::translate((at - x0 * k, 0.0)) * Affine::scale_non_uniform(k, 1.0);
        out.push((p.0.clone(), narrowed * placed * p.1));
        let widened = missing.get(i).map_or(0.0, |m| m * given / total);
        let gap = boxes.get(i + 1).map_or(0.0, |(next, _)| next - x1);
        at += (x1 - x0) * k + gap + widened;
    }
    Some(out)
}

/// How much of an outer part's skeleton may lie where its inner part goes
/// before the outer part counts as a whole character rather than a frame.
/// 辶 and 走 leave the corner bare; 鼠 (鼫), 瓦 and 毛 fill it.
const FRAME_AT_MOST: f64 = 0.12;

/// A part wrapped from the lower left, whose outer part fills the room that
/// the inner part needs, laid out instead with the two side by side (⿺鼠石
/// as ⿰鼠石). `None` when the outer part is a frame and the inner part fits
/// inside it.
fn beside_instead(
    ctx: &Context,
    operator: Operator,
    parts: &[Measured],
    slot: Rect,
    inner: Rect,
) -> Option<Measured> {
    // Only a tail from the lower left (辶 走 鼠) is drawn either as a frame
    // or as a whole character; the frames from above and the upper left
    // (門 广 虍) reach into their corner by design.
    if operator != Operator::SurroundFromLowerLeft {
        return None;
    }
    let [outer, inside] = parts else {
        return None;
    };
    let Measured::Part {
        chosen, measure, ..
    } = outer
    else {
        return None;
    };
    let glyph = ctx.font.glyphs.get(&chosen.glyph)?;
    let paths = skeleton_paths(ctx.font, glyph).ok()?;
    // The inner slot in the outer part's own drawing.
    let b = measure.rect();
    let at = |x: f64, y: f64| {
        Point::new(
            b.x0 + (x - slot.x0) / slot.width().max(1.0) * b.width(),
            b.y0 + (y - slot.y0) / slot.height().max(1.0) * b.height(),
        )
    };
    let room = Rect::from_points(at(inner.x0, inner.y0), at(inner.x1, inner.y1));
    let (mut total, mut within) = (0.0, 0.0);
    for line in polylines(&paths, 1.0) {
        for w in line.windows(2) {
            let length = (w[1] - w[0]).hypot();
            total += length;
            if room.contains(w[0].midpoint(w[1])) {
                within += length;
            }
        }
    }
    if total <= 0.0 || within / total <= FRAME_AT_MOST {
        return None;
    }
    let parts = vec![outer.clone(), inside.clone()];
    let natural = outer.natural();
    Some(Measured::Composite {
        operator: Operator::LeftToRight,
        parts,
        natural,
    })
}

/// Turn the parts placed since `from` by `by` (a mirror or a half turn
/// about the slot).
fn mirror(out: &mut [PlacedPart], from: usize, _slot: Rect, by: Affine) {
    for part in &mut out[from..] {
        let placed = by * Affine::new(part.transform);
        part.transform = placed.as_coeffs().map(|v| (v * 1000.0).round() / 1000.0);
    }
}

/// A structure laid out on a face: every part placed, and what the layout
/// did to the whole.
#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    pub parts: Vec<PlacedPart>,
    /// Fully enclosed (⿴): drawn [`BOXY_SCALE`] smaller.
    pub boxy: bool,
    /// The face the skeletons were laid in.
    pub face: Rect,
}

impl Layout {
    /// The parts as the glyph places them: live components, each drawn from
    /// its skeleton with the glyph's pen.
    pub fn components(&self) -> Vec<Component> {
        self.parts
            .iter()
            .map(|p| Component {
                base: p.glyph.clone(),
                transform: p.transform,
            })
            .collect()
    }

    /// The layout's notes: the squeezed bases, one line each.
    pub fn notes(&self) -> Vec<String> {
        self.parts.iter().filter_map(|p| p.note.clone()).collect()
    }
}

/// Lay `structure` out for a character drawn with `pen` on the em of
/// `host` (or a new one). Parts the font lacks stop the layout and are
/// listed; a part that draws nothing is an error.
pub fn lay_out(
    font: &Font,
    host: Option<&Glyph>,
    pen: f64,
    structure: &Structure,
) -> std::result::Result<Layout, Stopped> {
    let face = face_of(font, host, pen);
    let written: String = structure.text.split_whitespace().collect();
    let shipped = host
        .and_then(|g| g.unicodes.first())
        .and_then(|c| crate::han_ids::structure(*c))
        .is_some_and(|s| s.split_whitespace().collect::<String>() == written);
    let ctx = Context {
        font,
        face,
        shipped,
        ink: Default::default(),
    };
    let mut missing = Vec::new();
    let measured = measure_node(&ctx, &structure.root, Position::Outer, &mut missing)?;
    let Some(measured) = measured else {
        return Err(Stopped::Missing(missing));
    };
    let boxy = matches!(
        &structure.root,
        Node::Composite {
            operator: Operator::FullSurround,
            ..
        }
    );
    let rect = if boxy {
        Rect::from_center_size(
            face.rect.center(),
            (
                face.rect.width() * BOXY_SCALE,
                face.rect.height() * BOXY_SCALE,
            ),
        )
    } else {
        face.rect
    };
    let mut parts = Vec::new();
    place(
        &ctx,
        &measured,
        rect,
        Position::Outer,
        1.0,
        Around::WHOLE,
        &mut parts,
    );
    Ok(Layout {
        parts,
        boxy,
        face: rect,
    })
}

// Why not the CLI or the UI: no reply shows the share arithmetic, the Kangxi radicals or
// the layout's private index, and the CLI tests check everything that is placed. The
// parser's refusals could move up to `font compose --ids-file`.
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    // Why here: the index is private to the layout, and a CLI run shows only
    // that the batch is faster, not that it chose the same forms.
    #[test]
    fn a_batch_reads_the_same_forms_from_its_index_as_a_lone_layout_reads() {
        let mut font = Font::new("Demo", "Regular", crate::model::Metrics::default());
        let mut base = Glyph::new("uni6C34", vec!['水'], 1000.0);
        base.strokes = vec![crate::model::Stroke {
            flourish: None,
            id: "shu1".into(),
            role: crate::model::StrokeRole::Shu,
            skeleton: crate::model::SvgPath::new("M 500 800 L 500 100"),
            start: None,
            end: None,
            width: Default::default(),
        }];
        font.insert_glyph(base.clone());
        let mut left = Glyph::new("uni6C34.left", vec![], 400.0);
        left.strokes = base.strokes.clone();
        left.position_form = Some(crate::model::PositionForm {
            of: "uni6C34".into(),
            position: Position::Left,
        });
        font.insert_glyph(left);
        let mut other = Glyph::new("water", vec!['水'], 1000.0);
        other.strokes = base.strokes.clone();
        font.insert_glyph(other);

        let lone = choose(&font, '水', Position::Left).unwrap_or_else(|e| panic!("{e:?}"));
        let index = read_parts(&font);
        let read = with_parts_read(&index, &font, || choose(&font, '水', Position::Left))
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(read, lone, "the index chooses what a lone layout chooses");
        assert_eq!(read.glyph, "uni6C34.left");
        // The glyph named for the character wins over another that carries
        // the code point, index or not.
        let lone = glyph_for_char(&font, '水').map(|g| g.name.clone());
        let read = with_parts_read(&index, &font, || {
            glyph_for_char(&font, '水').map(|g| g.name.clone())
        });
        assert_eq!(read, lone);
        // Another font on the same thread reads itself, not the index.
        let empty = Font::new("Other", "Regular", crate::model::Metrics::default());
        assert!(with_parts_read(&index, &font, || glyph_for_char(&empty, '水')).is_none());
    }

    #[test]
    fn parses_nested_sequences() {
        let s = Structure::parse("⿱口⿰口口").unwrap();
        assert_eq!(s.parts(), vec!['口', '口', '口']);
        assert_eq!(s.root.to_text(), "⿱口⿰口口");
        let s = Structure::parse(" ⿲ 彳 圭 亍 ").unwrap();
        assert_eq!(s.parts().len(), 3);
    }

    #[test]
    fn refuses_what_is_not_a_structure() {
        assert!(Structure::parse("").is_err());
        assert!(Structure::parse("海").is_err());
        assert!(Structure::parse("⿰氵").is_err());
        assert!(Structure::parse("⿰氵每日").is_err());
    }

    #[test]
    fn kangxi_radicals_mean_their_ideographs() {
        assert_eq!(kangxi_to_unified('\u{2F54}'), '水');
        assert_eq!(kangxi_to_unified('水'), '水');
        assert_eq!(
            Structure::parse("⿰⽔每").unwrap().parts(),
            vec!['水', '每']
        );
    }

    #[test]
    fn shares_hold_a_least_share() {
        let s = shares(&[1.0, 9.0], 0.2);
        assert!((s[0] - 0.2).abs() < 1e-9 && (s[0] + s[1] - 1.0).abs() < 1e-9);
        let s = shares(&[1.0, 1.0], 0.2);
        assert!((s[0] - 0.5).abs() < 1e-9);
    }
}
