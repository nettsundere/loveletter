//! The style that the brief and the classification call for, with reasons.
//! The result is deterministic: the same words give the same pen every time,
//! so an agent (or a person) can read the reasoning and disagree with any
//! step of it. The model that reads the brief stays outside; this is what it
//! starts from.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::model::{
    Category, Font, Join, Metrics, Pen, PenShape, RemarkTolerance, StrokeRules, Style, Target,
    Terminal, VoxClass, Weights,
};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Suggestion {
    pub style: Style,
    /// A fixed advance when the brief or classification asks for monospace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub monospace: Option<f64>,
    /// A slant when the brief asks for an italic or oblique (by the UFO sign
    /// convention, a negative value slants right).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub italic_angle: Option<f64>,
    /// Vertical metrics that hold the ink that the proposed pen draws, when the
    /// current ascender or descender would cut it. `--apply` sets them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metrics: Option<Metrics>,
    /// What the brief marks as important when distance to a reference is
    /// measured: the axes that it names weigh 2, and the ones that it rules out
    /// weigh 0.
    #[serde(default)]
    pub distance_weights: Weights,
    /// What "done" would mean for this brief. `font set-target` writes it, and
    /// `--apply` writes it the first time.
    #[serde(default)]
    pub target: Target,
    /// One line per decision, in the order that the decisions were taken.
    pub reasons: Vec<String>,
    /// Words of the brief that the pens actually used for drawing contradict.
    /// The proposal above follows the brief, so either the proposal or the
    /// brief is out of date.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub disagreements: Vec<BriefDisagreement>,
}

/// The words that a brief uses for each distance axis.
const AXIS_WORDS: &[(&str, &[&str])] = &[
    (
        "proportions",
        &[
            "proportion",
            "proportions",
            "x-height",
            "xheight",
            "tall",
            "short",
            "cap",
        ],
    ),
    (
        "stem_weight",
        &[
            "weight", "colour", "color", "bold", "heavy", "light", "thin", "dark", "black",
        ],
    ),
    ("contrast", &["contrast", "hairline", "thick", "thin"]),
    (
        "set_width",
        &[
            "width",
            "wide",
            "narrow",
            "condensed",
            "extended",
            "compact",
        ],
    ),
    (
        "sidebearings",
        &["spacing", "rhythm", "loose", "tight", "airy", "fit"],
    ),
    ("overshoot", &["overshoot"]),
    (
        "stress",
        &["stress", "italic", "oblique", "slant", "cursive", "angle"],
    ),
    (
        "terminals",
        &[
            "terminal",
            "terminals",
            "serif",
            "serifs",
            "slab",
            "rounded",
            "ball",
            "ends",
        ],
    ),
    ("joins", &["join", "joins", "junction", "junctions"]),
    ("kerning", &["kerning", "kern", "kerned", "pairs"]),
];

/// Weights for the distance axes from the words of the brief. An axis that the
/// brief names weighs 2, one that it names after "not" or "no" weighs 0, and
/// the rest weigh 1. The result is deterministic, so an agent gets a sensible
/// default without writing JSON.
pub fn weights_from_brief(brief: &str) -> Weights {
    let words: Vec<String> = brief
        .to_lowercase()
        .split(|c: char| !(c.is_alphanumeric() || c == '-'))
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect();
    let mut weights = Weights::new();
    for (i, word) in words.iter().enumerate() {
        let negates = |w: &str| matches!(w, "not" | "no" | "without");
        let article = |w: &str| matches!(w, "the" | "a" | "an" | "any" | "its" | "their");
        let negated = (i > 0 && negates(&words[i - 1]))
            || (i > 1 && article(&words[i - 1]) && negates(&words[i - 2]));
        for (axis, names) in AXIS_WORDS {
            if names.contains(&word.as_str()) {
                let entry = weights.entry((*axis).to_owned()).or_insert(1.0);
                *entry = if negated { 0.0 } else { entry.max(2.0) };
            }
        }
    }
    weights
}

/// The scripts that a brief names, in the vocabulary of the templates, plus
/// the script that the font was seeded with.
fn scripts_from_brief(font: &Font) -> Vec<String> {
    let brief = font.brief.to_lowercase();
    let mut scripts: Vec<String> = crate::template::script_of_template(&font.template)
        .map(|s| vec![s])
        .unwrap_or_default();
    let words: &[(&str, &[&str])] = &[
        ("latin", &["latin"]),
        (
            "cyrillic",
            &["cyrillic", "russian", "ukrainian", "bulgarian", "serbian"],
        ),
        ("arabic", &["arabic", "persian", "urdu"]),
        ("devanagari", &["devanagari", "hindi", "marathi", "nepali"]),
        ("bengali", &["bengali", "bangla", "assamese"]),
        ("gurmukhi", &["gurmukhi", "punjabi"]),
        ("gujarati", &["gujarati"]),
        ("tamil", &["tamil"]),
        ("telugu", &["telugu"]),
        ("kannada", &["kannada"]),
        ("malayalam", &["malayalam"]),
        ("han", &["han", "cjk", "chinese", "hanzi", "kanji"]),
        ("emoji", &["emoji"]),
    ];
    for (script, names) in words {
        if brief
            .split(|c: char| !c.is_alphanumeric())
            .any(|w| names.contains(&w))
            && !scripts.iter().any(|s| s == script)
        {
            scripts.push((*script).to_owned());
        }
    }
    scripts
}

/// The target that a brief implies: the scripts that it names, no remark
/// tolerated when it asks for a finished or polished font, and a distance
/// limit only once a reference is named.
pub fn target_from_brief(font: &Font) -> Target {
    let brief = font.brief.to_lowercase();
    let has = |word: &str| brief_says(&brief, word);
    let review = if has("polished") || has("finished") || has("perfect") || has("release") {
        RemarkTolerance::None
    } else {
        RemarkTolerance::Medium
    };
    let reference = font.target.as_ref().and_then(|t| t.reference.clone());
    Target {
        distance: reference.as_ref().map(|_| 0.15),
        reference,
        weights: weights_from_brief(&font.brief),
        review,
        rhythm: None,
        scripts: scripts_from_brief(font),
    }
}

/// Which part of the style a word of the brief moves. One word moves one axis,
/// so its reason names the thing that changed. Two words that pull one axis in
/// opposite directions are a conflict, and the reply names it instead of
/// picking a side.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum StyleAxis {
    /// The width of the pen.
    Weight,
    /// How much thinner the thins are than the thicks.
    Contrast,
    /// The angle of the pen, which decides where the thicks fall.
    Stress,
    /// How strokes end and how they meet: round or cut.
    Ends,
    /// How far rounds pass the guide lines.
    Overshoot,
    /// How wide the letters are. Width is held in the skeletons, which the
    /// style does not hold, so a width word moves nothing, and its reason says
    /// so.
    Width,
}

impl StyleAxis {
    /// The word a person reads.
    pub fn word(self) -> &'static str {
        match self {
            StyleAxis::Weight => "weight",
            StyleAxis::Contrast => "contrast",
            StyleAxis::Stress => "stress",
            StyleAxis::Ends => "ends",
            StyleAxis::Overshoot => "overshoot",
            StyleAxis::Width => "width",
        }
    }
}

/// The move that a word of the brief makes, as data that an agent can read off the table.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum StyleMove {
    /// Multiply the pen width.
    Weight { times: f64 },
    /// Add to the pen contrast, kept between 0 and 1.
    Contrast { add: f64 },
    /// Add to the pen angle in degrees, kept between 0 and 45.
    Stress { add_degrees: f64 },
    /// Set how strokes join, and how they end when a terminal is given. With no
    /// terminal, the font keeps its own (a slab keeps its serifs).
    Ends {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        terminal: Option<Terminal>,
        join: Join,
    },
    /// Multiply the overshoot.
    Overshoot { times: f64 },
    /// Nothing in the style moves; the reason states where the word belongs.
    None,
}

impl StyleMove {
    fn apply(self, pen: &mut Pen, rules: &mut StrokeRules) {
        match self {
            StyleMove::Weight { times } => pen.width *= times,
            StyleMove::Contrast { add } => pen.contrast = (pen.contrast + add).clamp(0.0, 1.0),
            StyleMove::Stress { add_degrees } => {
                pen.angle_deg = (pen.angle_deg + add_degrees).clamp(0.0, 45.0);
            }
            StyleMove::Ends { terminal, join } => {
                if let Some(terminal) = terminal {
                    rules.terminal_default = terminal;
                }
                pen.join = join;
            }
            StyleMove::Overshoot { times } => rules.overshoot *= times,
            StyleMove::None => {}
        }
    }
}

/// One word of the vocabulary of the brief: what it moves, in which direction,
/// and why. `font suggest --vocabulary` prints the whole table.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, JsonSchema)]
pub struct BriefWord {
    pub word: &'static str,
    pub axis: StyleAxis,
    /// `1` pushes the axis up (heavier, more contrast, more stress, softer ends,
    /// more bounce, wider), and `-1` pushes it down. Two words on one axis with
    /// opposite signs conflict, and neither is taken.
    pub direction: i8,
    #[serde(rename = "move")]
    pub style_move: StyleMove,
    /// The line that the reply prints, after "Brief says <word>:".
    pub reason: &'static str,
}

const fn word(
    word: &'static str,
    axis: StyleAxis,
    direction: i8,
    style_move: StyleMove,
    reason: &'static str,
) -> BriefWord {
    BriefWord {
        word,
        axis,
        direction,
        style_move,
        reason,
    }
}

const ROUND_ENDS: StyleMove = StyleMove::Ends {
    terminal: Some(Terminal::Round),
    join: Join::Round,
};
const CUT_ENDS: StyleMove = StyleMove::Ends {
    terminal: None,
    join: Join::Miter,
};
const WIDTH_LIVES_IN_THE_SKELETONS: &str = "width lives in the skeletons, not the pen; the style is left alone and the letters need \
     redrawing with `glyph set-skeleton`";

/// The words that a brief may use for the style, each with its one move and the
/// reason that the reply prints. Several words add up. Two words that pull one
/// axis in opposite directions cancel, and the reply names them.
pub const VOCABULARY: &[BriefWord] = &[
    // Weight.
    word(
        "bold",
        StyleAxis::Weight,
        1,
        StyleMove::Weight { times: 1.6 },
        "the pen is 1.6 times wider",
    ),
    word(
        "heavy",
        StyleAxis::Weight,
        1,
        StyleMove::Weight { times: 1.6 },
        "the pen is 1.6 times wider",
    ),
    word(
        "black",
        StyleAxis::Weight,
        1,
        StyleMove::Weight { times: 1.6 },
        "the pen is 1.6 times wider",
    ),
    word(
        "fat",
        StyleAxis::Weight,
        1,
        StyleMove::Weight { times: 1.6 },
        "the pen is 1.6 times wider",
    ),
    word(
        "sturdy",
        StyleAxis::Weight,
        1,
        StyleMove::Weight { times: 1.25 },
        "a quarter more weight, so it stands up to rough printing",
    ),
    word(
        "loud",
        StyleAxis::Weight,
        1,
        StyleMove::Weight { times: 1.3 },
        "heavier, it wants to be seen before it is read",
    ),
    word(
        "light",
        StyleAxis::Weight,
        -1,
        StyleMove::Weight { times: 0.6 },
        "the pen is 0.6 times as wide",
    ),
    word(
        "thin",
        StyleAxis::Weight,
        -1,
        StyleMove::Weight { times: 0.6 },
        "the pen is 0.6 times as wide",
    ),
    word(
        "hairline",
        StyleAxis::Weight,
        -1,
        StyleMove::Weight { times: 0.6 },
        "the pen is 0.6 times as wide",
    ),
    word(
        "delicate",
        StyleAxis::Weight,
        -1,
        StyleMove::Weight { times: 0.8 },
        "a fifth less weight, the strokes fine",
    ),
    word(
        "quiet",
        StyleAxis::Weight,
        -1,
        StyleMove::Weight { times: 0.85 },
        "a little lighter, it wants to be read, not seen",
    ),
    // Contrast.
    word(
        "formal",
        StyleAxis::Contrast,
        1,
        StyleMove::Contrast { add: 0.15 },
        "more contrast, the stress a formal face shows",
    ),
    word(
        "elegant",
        StyleAxis::Contrast,
        1,
        StyleMove::Contrast { add: 0.2 },
        "thins well below the thicks, the mark of an elegant cut",
    ),
    word(
        "geometric",
        StyleAxis::Contrast,
        -1,
        StyleMove::Contrast { add: -0.3 },
        "near-monoline, so circles stay circles",
    ),
    // Stress.
    word(
        "warm",
        StyleAxis::Stress,
        1,
        StyleMove::Stress { add_degrees: 15.0 },
        "the pen turns a little, the way a hand holds it",
    ),
    word(
        "humanist",
        StyleAxis::Stress,
        1,
        StyleMove::Stress { add_degrees: 25.0 },
        "the broad nib held at an angle, as the first romans were written",
    ),
    word(
        "classic",
        StyleAxis::Stress,
        1,
        StyleMove::Stress { add_degrees: 15.0 },
        "the pen turned, the old broad-nib stress",
    ),
    word(
        "cold",
        StyleAxis::Stress,
        -1,
        StyleMove::Stress { add_degrees: -15.0 },
        "the pen held level, the stress upright",
    ),
    word(
        "modern",
        StyleAxis::Stress,
        -1,
        StyleMove::Stress { add_degrees: -15.0 },
        "the stress upright, as the moderns cut it",
    ),
    // Ends.
    word(
        "friendly",
        StyleAxis::Ends,
        1,
        ROUND_ENDS,
        "round ends and joins, nothing sharp to the eye",
    ),
    word(
        "rounded",
        StyleAxis::Ends,
        1,
        ROUND_ENDS,
        "round ends and joins",
    ),
    word(
        "soft",
        StyleAxis::Ends,
        1,
        ROUND_ENDS,
        "round ends and joins",
    ),
    word(
        "serious",
        StyleAxis::Ends,
        -1,
        CUT_ENDS,
        "mitred joins, no softness at the corners",
    ),
    word(
        "technical",
        StyleAxis::Ends,
        -1,
        CUT_ENDS,
        "mitred joins, drawn with a ruler",
    ),
    word("sharp", StyleAxis::Ends, -1, CUT_ENDS, "mitred joins"),
    word("crisp", StyleAxis::Ends, -1, CUT_ENDS, "mitred joins"),
    // Overshoot.
    word(
        "playful",
        StyleAxis::Overshoot,
        1,
        StyleMove::Overshoot { times: 1.5 },
        "rounds overshoot the lines more, so the letters bounce",
    ),
    // Width.
    word(
        "condensed",
        StyleAxis::Width,
        -1,
        StyleMove::None,
        WIDTH_LIVES_IN_THE_SKELETONS,
    ),
    word(
        "narrow",
        StyleAxis::Width,
        -1,
        StyleMove::None,
        WIDTH_LIVES_IN_THE_SKELETONS,
    ),
    word(
        "wide",
        StyleAxis::Width,
        1,
        StyleMove::None,
        WIDTH_LIVES_IN_THE_SKELETONS,
    ),
    word(
        "extended",
        StyleAxis::Width,
        1,
        StyleMove::None,
        WIDTH_LIVES_IN_THE_SKELETONS,
    ),
];

/// The words of the table that the brief uses, in the order of the table.
fn words_said(brief: &str) -> Vec<&'static BriefWord> {
    VOCABULARY
        .iter()
        .filter(|w| brief_says(brief, w.word))
        .collect()
}

/// Whether the brief asks for `word` for the whole face. The word must be
/// used, not denied ("not formal", "rather than formal", "without serifs"),
/// and not used about one part of a letter ("thin upstrokes" asks for
/// contrast, not a thin face).
pub(crate) fn brief_says(brief: &str, word: &str) -> bool {
    let words: Vec<String> = brief
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect();
    let at = |i: usize| words.get(i).map(String::as_str);
    let article = |w: Option<&str>| matches!(w, Some("a" | "an" | "the" | "any" | "its"));
    let denies = |i: usize| {
        let before = |back: usize| i.checked_sub(back).and_then(at);
        let (one, two) = if article(before(1)) {
            (before(2), before(3))
        } else {
            (before(1), before(2))
        };
        matches!(
            one,
            Some("not" | "no" | "without" | "never" | "less" | "nor")
        ) || matches!(
            (two, one),
            (Some("rather" | "instead" | "other"), Some("than" | "of"))
        )
    };
    let of_a_part = |i: usize| {
        at(i + 1).is_some_and(|next| {
            LETTER_PARTS
                .iter()
                .any(|part| next == *part || next.strip_suffix('s') == Some(*part))
        })
    };
    words
        .iter()
        .enumerate()
        .any(|(i, w)| w == word && !denies(i) && !of_a_part(i))
}

/// Parts of a letter that a brief may describe on their own, in the singular.
const LETTER_PARTS: &[&str] = &[
    "upstroke",
    "downstroke",
    "hairline",
    "serif",
    "stroke",
    "stem",
    "join",
    "terminal",
    "bowl",
    "counter",
    "ascender",
    "descender",
    "bar",
    "line",
    "curve",
    "tail",
    "dot",
];

/// Take every word that the brief uses from the table, adding their moves up.
/// Where two words pull one axis in opposite directions, that axis is left
/// alone, and the reasons state which words cancelled.
fn apply_vocabulary(
    brief: &str,
    pen: &mut Pen,
    rules: &mut StrokeRules,
    reasons: &mut Vec<String>,
) {
    let said = words_said(brief);
    let mut cancelled: Vec<StyleAxis> = Vec::new();
    for w in &said {
        let on_axis = |direction: i8| -> Vec<&str> {
            said.iter()
                .filter(|o| o.axis == w.axis && o.direction == direction)
                .map(|o| o.word)
                .collect()
        };
        let (up, down) = (on_axis(1), on_axis(-1));
        if !up.is_empty() && !down.is_empty() && !cancelled.contains(&w.axis) {
            cancelled.push(w.axis);
            reasons.push(format!(
                "Brief says {} and {}, which pull the {} opposite ways: neither is taken",
                up.join(", "),
                down.join(", "),
                w.axis.word()
            ));
        }
    }
    for w in &said {
        if cancelled.contains(&w.axis) {
            continue;
        }
        w.style_move.apply(pen, rules);
        reasons.push(format!("Brief says {}: {}", w.word, w.reason));
    }
}

/// A word of the brief that the pens actually used for drawing contradict:
/// for example, the brief said heavy and the letters were drawn regular.
/// Either the brief is out of date or the pens are, and each has its command.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BriefDisagreement {
    pub word: String,
    /// `weight` or `contrast`.
    pub axis: String,
    pub message: String,
    /// Bring the pens to the brief.
    pub fix_pens: String,
    /// Bring the brief to the pens.
    pub fix_brief: String,
}

/// The pen width, as a fraction of the em, above which the letters look heavy,
/// and below which they look light. Between the two, they look regular.
const HEAVY_PEN_EM: f64 = 0.105;
const LIGHT_PEN_EM: f64 = 0.065;
/// The pen contrast above which the letters look contrasted, and below which they look monoline.
const CONTRASTED: f64 = 0.15;
const MONOLINE: f64 = 0.3;

/// Where the weight and contrast words of the brief disagree with the pens that
/// the drawn glyphs use (placeholders keep the pen of the template and are left
/// out). Empty when nothing is drawn yet or nothing disagrees.
pub fn brief_disagreements(font: &Font) -> Vec<BriefDisagreement> {
    let pens: Vec<Pen> = font
        .ordered_glyphs()
        .filter(|g| {
            g.status != crate::model::GlyphStatus::Placeholder
                && !g.strokes.is_empty()
                && !g.outline.is_empty()
        })
        .map(|g| font.pen_of(g))
        .collect();
    if pens.is_empty() {
        return Vec::new();
    }
    let n = pens.len() as f64;
    let width = pens.iter().map(|p| p.width).sum::<f64>() / n;
    let contrast = pens.iter().map(|p| p.contrast).sum::<f64>() / n;
    let upm = f64::from(font.metrics.upm.max(1));
    let tidy = |v: f64| (v * 100.0).round() / 100.0;
    let without = |word: &str| -> String {
        let kept: Vec<&str> = font
            .brief
            .split_whitespace()
            .filter(|w| {
                w.trim_matches(|c: char| !c.is_alphanumeric())
                    .to_lowercase()
                    != word
            })
            .collect();
        format!("font set-brief \"{}\"", kept.join(" "))
    };
    let pen_with = |change: &dyn Fn(&mut Pen)| -> String {
        let mut pen = font.style.pen.clone();
        change(&mut pen);
        format!(
            "font set-style --pen '{}' (glyphs with a pen of their own: glyph set-pen)",
            serde_json::to_string(&pen).unwrap_or_default()
        )
    };
    let brief = font.brief.to_lowercase();
    let mut out = Vec::new();
    for w in words_said(&brief) {
        match (w.axis, w.direction) {
            (StyleAxis::Weight, 1) if width / upm < HEAVY_PEN_EM => {
                let target = (HEAVY_PEN_EM * upm * 1.2).round();
                out.push(BriefDisagreement {
                    word: w.word.into(),
                    axis: "weight".into(),
                    message: format!(
                        "the brief says `{}` but the drawn glyphs' pens are {} units wide on average",
                        w.word,
                        width.round()
                    ),
                    fix_pens: pen_with(&|p: &mut Pen| p.width = target),
                    fix_brief: without(w.word),
                });
            }
            (StyleAxis::Weight, -1) if width / upm > LIGHT_PEN_EM => {
                let target = (LIGHT_PEN_EM * upm * 0.8).round();
                out.push(BriefDisagreement {
                    word: w.word.into(),
                    axis: "weight".into(),
                    message: format!(
                        "the brief says `{}` but the drawn glyphs' pens are {} units wide on average",
                        w.word,
                        width.round()
                    ),
                    fix_pens: pen_with(&|p: &mut Pen| p.width = target),
                    fix_brief: without(w.word),
                });
            }
            (StyleAxis::Contrast, 1) if contrast < CONTRASTED => {
                out.push(BriefDisagreement {
                    word: w.word.into(),
                    axis: "contrast".into(),
                    message: format!(
                        "the brief says `{}` but the drawn glyphs' pens have a contrast of {} on average",
                        w.word,
                        tidy(contrast)
                    ),
                    fix_pens: pen_with(&|p: &mut Pen| p.contrast = 0.4),
                    fix_brief: without(w.word),
                });
            }
            (StyleAxis::Contrast, -1) if contrast > MONOLINE => {
                out.push(BriefDisagreement {
                    word: w.word.into(),
                    axis: "contrast".into(),
                    message: format!(
                        "the brief says `{}` but the drawn glyphs' pens have a contrast of {} on average",
                        w.word,
                        tidy(contrast)
                    ),
                    fix_pens: pen_with(&|p: &mut Pen| p.contrast = 0.1),
                    fix_brief: without(w.word),
                });
            }
            _ => {}
        }
    }
    out
}

/// The display cut. At poster size the thicks and the thins must differ
/// sharply, but the contrast that achieves this thins every stroke, including
/// the stems. The model already tells a stem from the rest, so the pen takes
/// the contrast, and the stems take their weight back through `stem_scale`.
fn display_cut(pen: &mut Pen, rules: &mut StrokeRules) {
    pen.contrast = pen.contrast.max(0.5);
    rules.stem_scale = rules.stem_scale.max(1.2);
}

/// Read the classification and the brief of the font, and propose a style.
pub fn suggest(font: &Font) -> Suggestion {
    let brief = font.brief.to_lowercase();
    let has = |word: &str| brief_says(&brief, word);
    let mut reasons = Vec::new();
    let mut pen = Pen::default();
    let mut rules = font.style.rules.clone();
    let mut monospace = None;

    let class = font.classification.class;
    let category = font.classification.category;
    match (category, class) {
        (_, Some(VoxClass::Didone)) => {
            pen.shape = PenShape::Ellipse;
            pen.contrast = 0.85;
            pen.angle_deg = 0.0;
            reasons.push("Didone: vertical stress and the highest contrast".into());
        }
        (_, Some(VoxClass::Garalde)) | (_, Some(VoxClass::Humanist)) => {
            pen.shape = PenShape::Ellipse;
            pen.contrast = 0.45;
            pen.angle_deg = 30.0;
            reasons.push("Garalde or humanist: a broad nib held at about 30 degrees".into());
        }
        (_, Some(VoxClass::Transitional)) => {
            pen.shape = PenShape::Ellipse;
            pen.contrast = 0.6;
            pen.angle_deg = 15.0;
            reasons
                .push("Transitional: more contrast than a Garalde, stress nearer vertical".into());
        }
        (_, Some(VoxClass::HumanistSans)) => {
            pen.shape = PenShape::Ellipse;
            pen.contrast = 0.3;
            pen.angle_deg = 25.0;
            reasons.push("Humanist sans: a little pen stress keeps the letters lively".into());
        }
        (_, Some(VoxClass::Geometric)) => {
            pen.shape = PenShape::Ellipse;
            pen.contrast = 0.08;
            pen.angle_deg = 0.0;
            reasons.push("Geometric: near-monoline, circles stay circles".into());
        }
        (_, Some(VoxClass::Grotesque)) | (_, Some(VoxClass::NeoGrotesque)) => {
            pen.shape = PenShape::Ellipse;
            pen.contrast = 0.15;
            pen.angle_deg = 0.0;
            reasons.push("Grotesque: low contrast, vertical stress".into());
        }
        (_, Some(VoxClass::Slab)) | (Category::Slab, _) => {
            pen.shape = PenShape::Rect;
            pen.contrast = 0.2;
            pen.angle_deg = 0.0;
            pen.join = Join::Miter;
            rules.terminal_default = Terminal::Serif {
                reach: 1.0,
                depth: 0.5,
            };
            reasons.push("Slab: a chisel pen with square joins and square serifs".into());
        }
        (_, Some(VoxClass::Script)) | (Category::Script, _) => {
            pen.shape = PenShape::Ellipse;
            pen.contrast = 0.5;
            pen.angle_deg = 40.0;
            rules.terminal_default = Terminal::Round;
            reasons.push("Script: a steep pen and round ends, as a hand would leave them".into());
        }
        (_, Some(VoxClass::Blackletter)) => {
            pen.shape = PenShape::Rect;
            pen.contrast = 0.6;
            pen.angle_deg = 40.0;
            pen.join = Join::Miter;
            reasons.push("Blackletter: a broad chisel at a steep angle".into());
        }
        (_, Some(VoxClass::Glyphic)) => {
            pen.shape = PenShape::Ellipse;
            pen.contrast = 0.35;
            pen.angle_deg = 10.0;
            reasons.push("Glyphic: modest contrast, as if cut in stone".into());
        }
        (_, Some(VoxClass::Graphic)) | (Category::Display, _) => {
            pen.width = 130.0;
            pen.shape = PenShape::Ellipse;
            display_cut(&mut pen, &mut rules);
            reasons.push(
                "Display: a high-contrast cut with the stems held, heavier than a text weight"
                    .into(),
            );
        }
        (Category::Serif, None) => {
            pen.shape = PenShape::Ellipse;
            pen.contrast = 0.4;
            pen.angle_deg = 25.0;
            reasons.push("Serif with no class named: a moderate broad-nib contrast".into());
            rules.terminal_default = Terminal::Serif {
                reach: 0.9,
                depth: 0.35,
            };
            reasons.push("Serif: level slabs on stems, upright ones on arms".into());
        }
        (Category::Monospace, _) => {
            pen.shape = PenShape::Ellipse;
            pen.contrast = 0.1;
            reasons.push("Monospace: near-monoline reads best at code sizes".into());
        }
        (Category::SansSerif, None) => {
            reasons.push("Sans with no class named: the default pen, a tenth of contrast".into());
        }
    }
    let mut italic_angle = None;
    // A display cut: the brief asks for the size, and the cut is what delivers it.
    if has("display") || has("poster") || has("headline") || has("cut") {
        pen.width *= 1.4;
        display_cut(&mut pen, &mut rules);
        reasons.push(
            "Brief says display, poster, headline or cut: a display cut, 1.4 times the weight, \
             high contrast, and the stems held at weight for the size it is set at"
                .into(),
        );
    }
    if has("italic") || has("oblique") || has("cursive") {
        italic_angle = Some(-12.0);
        reasons.push("Italic asked for: every stroke leans 12 degrees".into());
    }
    if category == Category::Monospace || has("monospace") || has("mono") || has("code") {
        monospace = Some(600.0);
        reasons.push("Monospace asked for: every glyph advances 600".into());
    }
    apply_vocabulary(&brief, &mut pen, &mut rules, &mut reasons);
    if let Some(word) = ["calligraphic", "brush", "handwritten"]
        .into_iter()
        .find(|w| has(w))
    {
        pen.angle_deg = pen.angle_deg.max(30.0);
        pen.contrast = pen.contrast.max(0.4);
        // A brush presses down at each stroke end and lifts in the middle.
        rules.terminal_default = Terminal::Ball { scale: 1.15 };
        reasons.push(format!(
            "Brief says {word}: a held pen, angled, with heavier stroke ends"
        ));
    }
    // A hand speeds up on upstrokes and long runs, and slows in turns and at
    // its ends. A brief that asks for a hand asks for that rhythm too.
    if let Some(word) = [
        "handwriting",
        "handwritten",
        "cursive",
        "script",
        "connected",
    ]
    .into_iter()
    .find(|w| has(w))
    {
        pen.speed = pen.speed.max(0.4);
        reasons.push(format!(
            "Brief says {word}: a pen that moves like a hand (speed 0.4), lighter on \
             upstrokes and long runs, heavier in tight turns and at stroke ends"
        ));
    }
    // Copperplate, Spencerian and brush script are drawn with a pointed nib or
    // a brush. The width comes from pressure on the downstrokes, not from the
    // angle of a broad nib, so the swell follows the movement of the letter.
    if let Some(word) = [
        "script",
        "copperplate",
        "spencerian",
        "brush",
        "calligraphy",
    ]
    .into_iter()
    .find(|w| has(w))
    {
        pen.shape = PenShape::Pointed;
        pen.contrast = 0.0;
        pen.angle_deg = 0.0;
        pen.hairline = Some(crate::model::DEFAULT_HAIRLINE);
        pen.shade = Some(crate::model::DEFAULT_SHADE);
        reasons.push(format!(
            "Brief says {word}: a pointed pen that swells on the downstrokes and runs to a \
             hairline on upstrokes and joins (hairline {}, shade {})",
            crate::model::DEFAULT_HAIRLINE,
            crate::model::DEFAULT_SHADE
        ));
    }
    if pen.contrast > 0.0 && pen.shape == PenShape::Round {
        pen.shape = PenShape::Ellipse;
    }
    let distance_weights = weights_from_brief(&font.brief);
    let target = target_from_brief(font);
    if !distance_weights.is_empty() {
        let named: Vec<String> = distance_weights
            .iter()
            .map(|(axis, w)| format!("{axis} {w}"))
            .collect();
        reasons.push(format!(
            "Brief names what matters in a comparison: distance weights {}",
            named.join(", ")
        ));
    }
    reasons.push(format!(
        "Done means: {}",
        crate::score::describe_target(&target)
    ));
    let style = Style { pen, rules };
    let metrics = metrics_for_pen(font, &style, italic_angle);
    if let Some(m) = &metrics {
        reasons.push(format!(
            "This pen draws past the lines: {}",
            crate::lint::set_metrics_command(&font.metrics, m)
        ));
    }
    let disagreements = brief_disagreements(font);
    for d in &disagreements {
        reasons.push(format!(
            "The drawn letters disagree: {}. Bring the pens to the brief with {}, or the brief to the pens with {}",
            d.message, d.fix_pens, d.fix_brief
        ));
    }
    Suggestion {
        style,
        monospace,
        italic_angle,
        metrics,
        distance_weights,
        target,
        reasons,
        disagreements,
    }
}

/// The metrics that hold the ink of every glyph once it is drawn with `style`:
/// a heavier pen reaches further below the descender. Baked glyphs keep the
/// outline that they have.
fn metrics_for_pen(font: &Font, style: &Style, italic_angle: Option<f64>) -> Option<Metrics> {
    let mut metrics = font.metrics.clone();
    if let Some(angle) = italic_angle {
        metrics.italic_angle = angle;
    }
    let opts = crate::expand::ExpandOptions::default();
    let ink = font.ordered_glyphs().filter_map(|g| {
        if g.baked || g.strokes.is_empty() {
            return crate::lint::outline_bounds(&g.outline);
        }
        let drawn = crate::expand::expand_glyph(g, style, &metrics, &opts).ok()?;
        crate::lint::outline_bounds(&drawn)
    });
    let fitted = crate::lint::metrics_covering(&metrics, style.rules.overshoot_most(), ink)?;
    Some(fitted)
}

impl Suggestion {
    /// The ops that apply this suggestion to `font`, in one batch. These are
    /// what `font suggest --apply` and the Apply Suggested Style item of the
    /// apps run.
    pub fn ops(&self, font: &Font) -> Vec<crate::Op> {
        use crate::Op;
        let mut ops = vec![Op::SetStyle {
            style: self.style.clone(),
        }];
        if let Some(width) = self.monospace {
            ops.push(Op::SetMonospace {
                advance: Some(width),
            });
        }
        let mut metrics = self.metrics.clone().unwrap_or_else(|| font.metrics.clone());
        if let Some(angle) = self.italic_angle {
            metrics.italic_angle = angle;
        }
        if metrics != font.metrics {
            ops.push(Op::SetMetrics { metrics });
        }
        if font.target.is_none() {
            ops.push(Op::SetTarget {
                target: Some(self.target.clone()),
            });
        }
        ops
    }
}

/// What the tool is and how it replies: the first thing that an agent reads,
/// with or without a font.
const INTRODUCTION: &str = "You are editing a font through the `loveletter` CLI. Every command replies with JSON: `{\"ok\":true,\"result\":...}` or `{\"ok\":false,\"error\":{code,message,hint}}`. Run `loveletter schema` once for the full command table and the JSON Schema of every op.\n\n";

/// How a font is drawn, saved and undone.
const MODEL: &str = "## The model\n\nA glyph is a skeleton of strokes plus a pen. The font-wide style (pen and rules) draws every designed or derived glyph without a pen of its own, and a script style (`font set-script-style`) can stand in for it within one script; `font set-style` restyles them all. A placeholder keeps the template's pen and never changes until it is drawn (`glyph set-skeleton`) or accepted (`glyph derive`). `glyph bake` freezes an outline for hand edits. Every change is saved at once and recorded with who made it; `batch` makes several ops one undo step. The person and other agents may be editing the same font: read `history` and undo by id (`undo --id <N>`), which refuses when the change on top is not the one you name, so you never take back someone else's work.\n\n";

/// The briefing before any font exists (`loveletter prompt` without
/// `--font`): what the tool is, how a font is drawn, and how to start one from
/// the template for its script.
pub fn first_briefing(templates: &[crate::template::TemplateSummary]) -> String {
    let mut out = String::new();
    out.push_str("# loveletter: how to start a font\n\n");
    out.push_str(INTRODUCTION);
    out.push_str(MODEL);
    out.push_str("## Start from a template\n\nA new font starts from the placeholder skeletons of a template, one per script (`loveletter template list`, `loveletter template show <name>` for every glyph's strokes):\n\n");
    for t in templates {
        out.push_str(&format!(
            "- `{}`: {}, {} glyphs\n",
            t.name, t.script, t.glyphs
        ));
    }
    out.push_str("\nCreate the font with `loveletter font new <dir> --family <Name> --template <name>` (`--template none` for an empty font; `font add-template <name>` adds another script later), then point every command at it with `--font <dir>/<Name>.designspace` or `export LOVELETTER_FONT=<dir>/<Name>.designspace`, and read `loveletter prompt` again: with a font it says where the font stands and what to do next.\n");
    out
}

/// The briefing that an agent should read before it touches a font: what the
/// tool is, how the loop closes, and where this font stands.
pub fn briefing(font: &Font) -> String {
    let counts =
        |s: crate::model::GlyphStatus| font.glyphs.values().filter(|g| g.status == s).count();
    let suggestion = suggest(font);
    let mut out = String::new();
    out.push_str("# loveletter: how to work on this font\n\n");
    out.push_str(INTRODUCTION);
    out.push_str(MODEL);
    out.push_str("## Notes come first\n\nThe person steers you with notes pinned in the app to a glyph, a region or a point of it, or a run of text (`note list --open`). Read them before anything else and answer each with a change; then `note resolve <id> --by <history id> --text \"what you did\"`, so the person sees which change answered it and can undo exactly that. Write a note yourself (`note add`) when you want the person to look at something.\n\n");
    out.push_str("## The loop\n\n1. Look with numbers first: `font review` (what a designer would say, worst first, each remark with its fix), `glyph review <name>`, `glyph measure <name>`, `font measure`, `layout <text>`, `kern explain <left> <right>` (why a pair is kerned as it is), `check`.\n2. Change: `font set-style`, `glyph set-skeleton`, `font space`, `kern auto`, `kern set`.\n3. Verify: `check` must be empty, `font review` must run out of high and medium findings, `render text <words> --out <png>` to look, `font build --out <ttf> --check` to prove the file.\n4. Say what you changed and why; the person is watching the same font in the app and sees every change live.\n\n");
    out.push_str(&format!(
        "## This font\n\n- Family: {} {}\n- Template: {}\n- Glyphs: {} ({} placeholder, {} derived, {} designed)\n- Category: {:?}, class: {:?}, tags: {}\n- Brief: {}\n- Monospace: {}\n- Pen: {:?} width {} contrast {} angle {}\n",
        font.info.family,
        font.info.style_name,
        if font.template.is_empty() { "none" } else { &font.template },
        font.glyphs.len(),
        counts(crate::model::GlyphStatus::Placeholder),
        counts(crate::model::GlyphStatus::Derived),
        counts(crate::model::GlyphStatus::Designed),
        font.classification.category,
        font.classification.class,
        if font.classification.tags.is_empty() { "none".to_owned() } else { font.classification.tags.join(", ") },
        if font.brief.is_empty() { "none yet; ask for one or write it with `font set-brief`" } else { &font.brief },
        font.monospace.map_or("no".to_owned(), |w| format!("yes, advance {w}")),
        font.style.pen.shape,
        font.style.pen.width,
        font.style.pen.contrast,
        font.style.pen.angle_deg,
    ));
    let open: Vec<String> = crate::notes::open(font)
        .map(|n| format!("#{} {}", n.id, crate::notes::short(&n.text)))
        .collect();
    out.push_str(&format!(
        "- Open notes: {}\n",
        if open.is_empty() {
            "none".to_owned()
        } else {
            format!("{} ({})", open.len(), open.join("; "))
        }
    ));
    out.push_str(&format!(
        "- Target: {}\n",
        match &font.target {
            Some(t) => crate::score::describe_target(t),
            None => "none yet; `font suggest` proposes one, `font set-target` writes it".to_owned(),
        }
    ));
    out.push_str("\n## Suggested style from the brief and classification\n\n");
    for r in &suggestion.reasons {
        out.push_str(&format!("- {r}\n"));
    }
    out.push_str(
        "\nApply it with `font suggest --apply`, or set your own with `font set-style`. `font score` says whether the font is done; `font distance --against <ttf>` says how far it is from a reference and which command moves each axis.\n",
    );
    out
}

// Why not the CLI or the UI: the CLI drives this engine end to end, but one CLI test per word
// of the brief would be a slow copy of the vocabulary table. So the words, their numbers and
// what those numbers do to a stem are checked here.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::expand::effective_pen;
    use crate::model::{Classification, Glyph, Metrics, Stroke, StrokeRole, SvgPath};

    fn font_with(brief: &str, category: Category, class: Option<VoxClass>) -> Font {
        let mut font = Font::new("Test", "Regular", Metrics::default());
        font.brief = brief.into();
        font.classification = Classification {
            category,
            class,
            tags: Vec::new(),
        };
        font
    }

    #[test]
    fn a_display_brief_asks_for_a_contrast_and_stem_scale_move() {
        for brief in [
            "display cut",
            "poster face",
            "condensed headline",
            "a display cut for posters",
        ] {
            let font = font_with(brief, Category::SansSerif, None);
            let cut = suggest(&font);
            assert!(
                cut.style.pen.contrast >= 0.5,
                "`{brief}`: contrast {}",
                cut.style.pen.contrast
            );
            assert!(
                cut.style.rules.stem_scale > 1.0,
                "`{brief}`: stem_scale {}",
                cut.style.rules.stem_scale
            );
            assert!(
                cut.reasons.iter().any(|r| r.contains("stems")),
                "`{brief}` says what it did: {:?}",
                cut.reasons
            );
            // The same words give the same pen every time.
            assert_eq!(cut, suggest(&font), "`{brief}`");
        }
    }

    #[test]
    fn the_cut_holds_the_stems_while_the_rest_takes_the_contrast() {
        let cut = suggest(&font_with("a display cut", Category::SansSerif, None));
        let stroke = |role| Stroke {
            flourish: None,
            id: "s".into(),
            role,
            skeleton: SvgPath::new("M 100 0 L 100 500"),
            start: None,
            end: None,
            width: Default::default(),
        };
        let glyph = Glyph::new("l", vec![], 300.0);
        let stem = effective_pen(&glyph, &stroke(StrokeRole::Stem), &cut.style);
        let bar = effective_pen(&glyph, &stroke(StrokeRole::Crossbar), &cut.style);
        assert!(
            stem.width > cut.style.pen.width,
            "the stems keep their weight: {} against a pen of {}",
            stem.width,
            cut.style.pen.width
        );
        assert_eq!(bar.width, cut.style.pen.width, "the rest takes the pen");
    }

    #[test]
    fn a_text_brief_leaves_the_pen_and_the_stems_alone() {
        // "condensed" asks for a width that the style model has no rule for
        // (the reply says so), and a brief for small sizes must not turn a
        // text face into a display cut.
        for brief in ["a book sans", "condensed, for small sizes"] {
            let plain = suggest(&font_with(brief, Category::SansSerif, None));
            assert_eq!(plain.style, Style::default(), "`{brief}`");
        }
    }

    #[test]
    fn a_classified_display_font_gets_the_same_cut_as_the_brief() {
        let by_class = suggest(&font_with("", Category::Display, None));
        let by_brief = suggest(&font_with("a display cut", Category::SansSerif, None));
        assert_eq!(by_class.style.pen.contrast, by_brief.style.pen.contrast);
        assert_eq!(
            by_class.style.rules.stem_scale,
            by_brief.style.rules.stem_scale
        );
    }

    /// The axes on which a style differs from another, by the field that moved.
    fn axes_moved(base: &Style, style: &Style) -> Vec<StyleAxis> {
        let mut axes = Vec::new();
        if style.pen.width != base.pen.width {
            axes.push(StyleAxis::Weight);
        }
        if style.pen.contrast != base.pen.contrast || style.pen.shape != base.pen.shape {
            axes.push(StyleAxis::Contrast);
        }
        if style.pen.angle_deg != base.pen.angle_deg {
            axes.push(StyleAxis::Stress);
        }
        if style.pen.join != base.pen.join
            || style.rules.terminal_default != base.rules.terminal_default
        {
            axes.push(StyleAxis::Ends);
        }
        if style.rules.overshoot != base.rules.overshoot {
            axes.push(StyleAxis::Overshoot);
        }
        assert_eq!(style.rules.stem_scale, base.rules.stem_scale);
        assert_eq!(style.rules.hairline_ratio, base.rules.hairline_ratio);
        assert_eq!(style.rules.join_thinning, base.rules.join_thinning);
        axes
    }

    #[test]
    fn each_word_moves_the_axis_its_reason_names_and_no_other() {
        // A Garalde base has room on every axis in both directions: stress 30,
        // contrast 0.45, round joins, butt ends.
        let base = suggest(&font_with("", Category::Serif, Some(VoxClass::Garalde))).style;
        for w in VOCABULARY {
            let font = font_with(w.word, Category::Serif, Some(VoxClass::Garalde));
            let moved = suggest(&font);
            let expected: Vec<StyleAxis> = match w.style_move {
                StyleMove::None => Vec::new(),
                _ => vec![w.axis],
            };
            assert_eq!(axes_moved(&base, &moved.style), expected, "`{}`", w.word);
            let up = w.direction > 0;
            let went_up = match w.axis {
                StyleAxis::Weight => moved.style.pen.width > base.pen.width,
                StyleAxis::Contrast => moved.style.pen.contrast > base.pen.contrast,
                StyleAxis::Stress => moved.style.pen.angle_deg > base.pen.angle_deg,
                StyleAxis::Ends => moved.style.pen.join == Join::Round,
                StyleAxis::Overshoot => moved.style.rules.overshoot > base.rules.overshoot,
                StyleAxis::Width => up,
            };
            assert_eq!(went_up, up, "`{}` goes the way its direction says", w.word);
            assert!(
                moved
                    .reasons
                    .iter()
                    .any(|r| r == &format!("Brief says {}: {}", w.word, w.reason)),
                "`{}` is explained: {:?}",
                w.word,
                moved.reasons
            );
        }
    }

    #[test]
    fn words_add_up_and_a_conflicting_pair_cancels_with_a_reason() {
        let plain = suggest(&font_with("", Category::SansSerif, None));
        let both = suggest(&font_with("bold and sturdy", Category::SansSerif, None));
        assert_eq!(both.style.pen.width, plain.style.pen.width * 1.6 * 1.25);

        let torn = suggest(&font_with("delicate but sturdy", Category::SansSerif, None));
        assert_eq!(torn.style, plain.style, "neither word is taken");
        assert!(
            torn.reasons.iter().any(|r| r
                == "Brief says sturdy and delicate, which pull the weight opposite ways: neither is taken"),
            "{:?}",
            torn.reasons
        );
        assert!(
            !torn
                .reasons
                .iter()
                .any(|r| r.starts_with("Brief says delicate:")
                    || r.starts_with("Brief says sturdy:")),
            "{:?}",
            torn.reasons
        );

        // A conflict on one axis leaves the other axes to their words.
        let mixed = suggest(&font_with(
            "delicate, sturdy and friendly",
            Category::SansSerif,
            None,
        ));
        assert_eq!(mixed.style.pen.width, plain.style.pen.width);
        assert_eq!(mixed.style.rules.terminal_default, Terminal::Round);
    }

    #[test]
    fn the_vocabulary_lists_every_word_once() {
        let mut words: Vec<&str> = VOCABULARY.iter().map(|w| w.word).collect();
        let count = words.len();
        words.sort_unstable();
        words.dedup();
        assert_eq!(words.len(), count, "a word appears twice");
        for wanted in [
            "friendly",
            "serious",
            "formal",
            "playful",
            "warm",
            "cold",
            "technical",
            "elegant",
            "sturdy",
            "delicate",
            "modern",
            "classic",
            "humanist",
            "geometric",
            "condensed",
            "wide",
            "light",
            "bold",
            "loud",
            "quiet",
        ] {
            assert!(words.contains(&wanted), "`{wanted}` is missing");
        }
        for w in VOCABULARY {
            assert!(w.direction == 1 || w.direction == -1, "`{}`", w.word);
            assert!(!w.reason.is_empty(), "`{}`", w.word);
        }
    }
}
